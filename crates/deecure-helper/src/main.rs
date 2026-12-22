// SPDX-License-Identifier: Apache-2.0

//! The DeeCure admin helper. It runs as root, started by D-Bus only when needed, and
//! offers a fixed list of actions (docs/02-architecture/helper.md):
//!
//! - `Run(call)`: one admin fix step, a JSON [`Call`]. Unknown operations cannot even be read.
//! - `Read(what, arg)`: an admin read-out from a fixed list (`READS`): drive health, memory
//!   slots, BIOS settings, power meters, wake-ups, and more. Read-outs change nothing.
//!
//! Every call: polkit asks the person (each action has its own polkit ID), inputs are
//! checked against strict patterns and the live system, programs run with a fixed argument
//! list and a clean environment (never a shell), and a line goes to the audit log.
//! The helper exits after 2 minutes without calls.

mod actions;
mod lid;
mod measure;
mod power;
mod reads;
mod repair;
mod saved;
mod stream;
mod tuning;
mod update;

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use deecure_core::VERSION;
use deecure_core::fix::Call;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use zbus::Variant;
use zbus::fdo;

use actions::{Command, Probe};

const BUS_NAME: &str = "io.github.krisskad0.DeeCure.Helper";
const OBJECT: &str = "/io/github/krisskad0/DeeCure/Helper";
const INTERFACE: &str = "io.github.krisskad0.DeeCure.Helper1";
const AUDIT_LOG: &str = "/var/log/deecure/helper.log";
const UPOWER_CONF: &str = "/etc/UPower/UPower.conf";
const IDLE: Duration = Duration::from_secs(120);
/// Programs see only this PATH, so a changed environment cannot swap them.
const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";
/// The admin read-outs `Read` offers (docs/02-architecture/helper.md).
const READS: &[&str] = &[
    "smart",
    "self_tests",
    "nvme",
    "firewall_rules",
    "crontabs",
    "accounts",
    "memory_slots",
    "slots_ports",
    "bios_settings",
    "serial",
    "power_meters",
    "low_power",
    "wakeups",
    "sudo_rules",
    "ssh_server",
];
/// How long `wakeups` counts.
const WAKEUP_SECONDS: u64 = 5;

/// The polkit action for a call: `io.github.krisskad0.deecure.<operation>`. The charge limits
/// and the charge mode share one action, `set-battery-charging`: polkit keeps a password per
/// action, and a Dell needs both for one limit, so one password covers the two steps.
fn polkit_action(call: &Call) -> String {
    if matches!(
        call,
        Call::SetChargeLimits { .. } | Call::SetChargeMode { .. }
    ) {
        return "io.github.krisskad0.deecure.set-battery-charging".into();
    }
    let op = serde_json::to_value(call)
        .ok()
        .and_then(|v| v.get("op")?.as_str().map(str::to_owned))
        .unwrap_or_default();
    format!("io.github.krisskad0.deecure.{}", op.replace('_', "-"))
}

struct State {
    last_call: std::sync::Mutex<Instant>,
    /// One write at a time: apt and systemctl must not race.
    writing: Mutex<()>,
}

struct Helper {
    state: Arc<State>,
}

/// Asks the live system, for input checks.
struct Live;

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", PATH)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Exit status and all output (stdout, then stderr), for checks such as `visudo -c` that say
/// what is wrong on stderr and fail.
fn output_all(program: &str, args: &[&str]) -> Option<(bool, String)> {
    let out = std::process::Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", PATH)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    ))
}

/// Like [`output`], for programs that print binary data.
fn output_bytes(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = std::process::Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", PATH)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// `smartctl -j <args> /dev/<disk>`. It exits non-zero for some drive warnings but still
/// prints JSON, so any JSON answer counts.
fn smartctl(args: &[&str], disk: &str) -> Result<String, String> {
    let dev = format!("/dev/{disk}");
    let out = std::process::Command::new("/usr/sbin/smartctl")
        .args(args)
        .arg(&dev)
        .env_clear()
        .env("PATH", PATH)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "smartctl is not installed (package smartmontools)".to_owned())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if text.trim_start().starts_with('{') {
        Ok(text)
    } else {
        Err("smartctl gave no answer for this drive".into())
    }
}

/// Every rule in `/etc/sudoers` and the files sudo reads from `/etc/sudoers.d`.
fn sudo_rules() -> Vec<reads::SudoRule> {
    let mut files = vec!["/etc/sudoers".to_owned()];
    if let Ok(dir) = std::fs::read_dir("/etc/sudoers.d") {
        let names = dir
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned());
        files.extend(
            reads::sudoers_d_names(names)
                .into_iter()
                .map(|n| format!("/etc/sudoers.d/{n}")),
        );
    }
    files
        .iter()
        .filter_map(|f| Some(reads::sudo_rules(f, &std::fs::read_to_string(f).ok()?)))
        .flatten()
        .collect()
}

/// The SSH server's real settings (`sshd -T`) and the weak ones.
fn ssh_server() -> Result<Value, String> {
    if !Path::new("/usr/sbin/sshd").exists() {
        return Ok(json!({ "installed": false }));
    }
    let out = std::process::Command::new("/usr/sbin/sshd")
        .arg("-T")
        .env_clear()
        .env("PATH", PATH)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "sshd could not check its settings: {}",
            why.lines().next().unwrap_or("no reason given")
        ));
    }
    let settings = reads::sshd_settings(&String::from_utf8_lossy(&out.stdout));
    let weak: Vec<Value> = reads::sshd_weak(&settings)
        .into_iter()
        .map(|(level, text)| json!({ "level": level, "text": text }))
        .collect();
    Ok(json!({ "installed": true, "settings": settings, "weak": weak }))
}

/// The NVMe details for one disk: controller, namespace, and firmware slots (`nvme-cli`).
fn nvme_details(disk: &str) -> Result<String, String> {
    let ctrl = reads::nvme_controller(disk).ok_or("not an NVMe drive")?;
    let nvme = |args: &[&str]| output_bytes("/usr/sbin/nvme", args);
    if !Path::new("/usr/sbin/nvme").exists() {
        return Err("nvme-cli is not installed (package nvme-cli)".into());
    }
    let (c, n) = (format!("/dev/{ctrl}"), format!("/dev/{disk}"));
    let controller = nvme(&["id-ctrl", &c, "--output-format=binary"])
        .and_then(|b| reads::nvme_identify_controller(&b));
    let namespace = nvme(&["id-ns", &n, "--output-format=binary"])
        .and_then(|b| reads::nvme_identify_namespace(&b));
    let firmware =
        nvme(&["fw-log", &c, "--output-format=binary"]).and_then(|b| reads::nvme_firmware_log(&b));
    if controller.is_none() && namespace.is_none() && firmware.is_none() {
        return Err("the drive gave no NVMe details".into());
    }
    Ok(
        json!({ "controller": controller, "namespace": namespace, "firmware": firmware })
            .to_string(),
    )
}

impl Probe for Live {
    fn unit_loaded(&self, unit: &str) -> bool {
        output(
            "/usr/bin/systemctl",
            &["show", "-p", "LoadState", "--value", "--", unit],
        )
        .is_some_and(|s| s.trim() == "loaded")
    }
    fn package_state(&self, name: &str) -> Option<String> {
        output(
            "/usr/bin/dpkg-query",
            &["-W", "-f=${db:Status-Abbrev}", "--", name],
        )
        .map(|s| s.trim().to_owned())
    }
    fn disabled_snaps(&self) -> Vec<(String, String)> {
        deecure_core::cleanup::old_snap_revisions(
            &output("/usr/bin/snap", &["list", "--all"]).unwrap_or_default(),
        )
    }
    fn purge_risk(&self, package: &str) -> Option<String> {
        // The removal script a purge still runs, from dpkg's supported interface.
        let script = output(
            "/usr/bin/dpkg-query",
            &["--control-show", "--", package, "postrm"],
        )
        .unwrap_or_default();
        deecure_core::cleanup::purge_risk(&script, |unit| {
            [
                "/etc/systemd/system",
                "/usr/lib/systemd/system",
                "/lib/systemd/system",
            ]
            .iter()
            .any(|dir| Path::new(dir).join(unit).exists())
        })
    }
    fn running_kernel(&self) -> String {
        std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim()
            .to_owned()
    }
    fn installed_kernels(&self) -> Vec<String> {
        let key = |v: &str| {
            v.split(|c: char| !c.is_ascii_digit())
                .filter_map(|n| n.parse::<u64>().ok())
                .collect::<Vec<_>>()
        };
        let mut list: Vec<String> = std::fs::read_dir("/lib/modules")
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|v| Path::new(&format!("/boot/vmlinuz-{v}")).exists())
                    .collect()
            })
            .unwrap_or_default();
        list.sort_by_key(|v| std::cmp::Reverse(key(v)));
        list
    }
    fn has(&self, program: &str) -> bool {
        Path::new(program).exists()
    }
    fn package_priority(&self, package: &str) -> Option<String> {
        output(
            "/usr/bin/apt-cache",
            &["show", "--no-all-versions", "--", package],
        )?
        .lines()
        .find_map(|l| l.strip_prefix("Priority: "))
        .map(|p| p.trim().to_owned())
    }
    fn fix_broken_removals(&self) -> Vec<String> {
        // A dry run: lines such as "Remv libfoo1 [1.0]".
        output("/usr/bin/apt-get", &["-s", "-f", "install"])
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.strip_prefix("Remv "))
            .filter_map(|l| l.split_whitespace().next())
            .map(|p| p.split(':').next().unwrap_or(p).to_owned())
            .collect()
    }
    fn autoremove_list(&self) -> Vec<String> {
        // A dry run: lines such as "Remv gnome-shell [46.0-0ubuntu6]".
        output("/usr/bin/apt-get", &["-s", "autoremove"])
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.strip_prefix("Remv "))
            .filter_map(|l| l.split_whitespace().next())
            .map(str::to_owned)
            .collect()
    }
    fn offered_drivers(&self) -> Vec<String> {
        // Lines such as "nvidia-driver-550, (kernel modules provided by …)".
        output("/usr/bin/ubuntu-drivers", &["list"])
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split([',', ' ']).next())
            .filter(|p| actions::is_package(p))
            .map(str::to_owned)
            .collect()
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// One line per call: time, caller, method, inputs, and result. Never secrets.
fn audit(uid: u32, method: &str, input: &Value, ok: bool, message: &str) {
    let line = json!({"time": now_ms(), "uid": uid, "method": method, "input": input, "ok": ok, "message": message});
    let _ = std::fs::create_dir_all("/var/log/deecure");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(AUDIT_LOG)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Runs the commands in order with a clean environment; stops at the first failure. When a
/// window listens (`stream`), each command and every line it prints go there as they come,
/// and apt adds its progress (`APT::Status-Fd`).
fn run_all(commands: &[Command]) -> Result<String, String> {
    let tx = stream::sink();
    let mut last = String::new();
    for c in commands {
        let mut args = c.args.clone();
        if tx.is_some() && c.program == "/usr/bin/apt-get" {
            args.splice(0..0, ["-o".to_owned(), "APT::Status-Fd=1".to_owned()]);
        }
        stream::say(&format!("$ {} {}", c.program, c.args.join(" ")));
        let mut child = std::process::Command::new(c.program)
            .args(&args)
            .env_clear()
            .env("PATH", PATH)
            .env("LC_ALL", "C")
            .env("DEBIAN_FRONTEND", "noninteractive")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not run {}: {e}", c.program))?;
        // Both pipes at once, so a full stderr pipe never blocks the program.
        let stderr = child.stderr.take();
        let err_tx = tx.clone();
        let errors = std::thread::spawn(move || stream::read_pipe(stderr, err_tx.as_ref()));
        let out_text = stream::read_pipe(child.stdout.take(), tx.as_ref());
        let err_text = errors.join().unwrap_or_default();
        let status = child
            .wait()
            .map_err(|e| format!("could not run {}: {e}", c.program))?;
        // The last lines are what a person needs; whole apt logs are too long.
        last = out_text
            .lines()
            .chain(err_text.lines())
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        if !status.success() {
            return Err(format!("{} failed ({status}): {last}", c.program));
        }
    }
    Ok(last)
}

/// Replaces a file in one step, so a crash never leaves it half written.
fn write_atomically(path: &str, text: &str) -> Result<(), String> {
    let tmp = format!("{path}.deecure-tmp");
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| format!("could not write {path}: {e}"))
}

impl Helper {
    fn touch(&self) {
        if let Ok(mut t) = self.state.last_call.lock() {
            *t = Instant::now();
        }
    }
}

async fn caller_uid(conn: &zbus::Connection, sender: &str) -> fdo::Result<u32> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixUser",
            &(sender,),
        )
        .await?;
    Ok(reply.body().deserialize()?)
}

/// Sends a `Run` call's live output to the caller only (a unicast `Output` signal, a few
/// lines at a time) until the call's thread is done. A caller that is gone or does not listen
/// only misses the lines; the call goes on.
async fn send_output(
    conn: &zbus::Connection,
    to: &str,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<String>,
) {
    while let Some(mut text) = rx.recv().await {
        while text.len() < 8192 {
            match rx.try_recv() {
                Ok(line) => {
                    text.push('\n');
                    text.push_str(&line);
                }
                Err(_) => break,
            }
        }
        let _ = conn
            .emit_signal(Some(to), OBJECT, INTERFACE, "Output", &(text,))
            .await;
    }
}

/// Asks polkit whether the caller may do this. polkit shows the password box if needed.
async fn authorize(conn: &zbus::Connection, sender: &str, action: &str) -> fdo::Result<()> {
    let mut details = HashMap::new();
    details.insert("name", Variant::from(sender));
    let subject = ("system-bus-name", details);
    let reply = conn
        .call_method(
            Some("org.freedesktop.PolicyKit1"),
            "/org/freedesktop/PolicyKit1/Authority",
            Some("org.freedesktop.PolicyKit1.Authority"),
            "CheckAuthorization",
            &(subject, action, HashMap::<&str, &str>::new(), 1u32, ""),
        )
        .await?;
    let (authorized, _, _): (bool, bool, HashMap<String, String>) = reply.body().deserialize()?;
    if authorized {
        Ok(())
    } else {
        Err(fdo::Error::AccessDenied("not authorized".into()))
    }
}

#[zbus::interface(name = "io.github.krisskad0.DeeCure.Helper1")]
impl Helper {
    /// Runs one admin fix step. Returns JSON `{"message": …, "undo": Call?}`.
    async fn run(
        &self,
        call: String,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> fdo::Result<String> {
        self.touch();
        let sender = hdr
            .sender()
            .map(|s| s.to_string())
            .ok_or_else(|| fdo::Error::AccessDenied("no sender".into()))?;
        let uid = caller_uid(conn, &sender).await?;
        let input: Value = serde_json::from_str(&call).unwrap_or(Value::Null);
        let parsed: Call = match serde_json::from_str(&call) {
            Ok(c) => c,
            Err(e) => {
                audit(uid, "Run", &input, false, "unknown call");
                return Err(fdo::Error::InvalidArgs(format!("unknown call: {e}")));
            }
        };
        if !parsed.admin() {
            audit(uid, "Run", &input, false, "not an admin call");
            return Err(fdo::Error::InvalidArgs("not an admin call".into()));
        }
        if let Err(e) = authorize(conn, &sender, &polkit_action(&parsed)).await {
            audit(uid, "Run", &input, false, "not authorized");
            return Err(e);
        }
        let _guard = self.state.writing.lock().await;
        let task = parsed.clone();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let job = tokio::task::spawn_blocking(move || -> Result<(String, Option<Call>), String> {
            // What the commands print goes to the caller while they run.
            let _live = stream::attach(tx);
            // DeeCure's own update: downloaded, checked, then installed with apt (update.rs).
            if let Call::InstallUpdate { version } = &task {
                return update::install(version).map(|m| (m, None));
            }
            if let Call::SetAutoUpdate { on, check, channel } = &task {
                return update::set_auto(Path::new("/"), *on, *check, *channel)
                    .map(|(m, undo)| (m, Some(undo)));
            }
            // System repairs that edit or rename one fixed file (repair.rs).
            if let Some(done) = repair::apply(&task, Path::new("/"), uid) {
                return done;
            }
            // A settings file, then its commands; the file is put back if they fail.
            if let Some(plan) = tuning::plan(&task, Path::new("/")) {
                let p = plan?;
                let before = std::fs::read_to_string(&p.path).ok();
                tuning::write(&p.path, p.text.as_deref())?;
                return match run_all(&p.commands) {
                    Ok(m) => Ok((format!("{m}{}", p.note).trim().to_owned(), Some(p.undo))),
                    Err(e) => {
                        let back = tuning::write(&p.path, before.as_deref());
                        Err(match back {
                            Ok(()) => format!("{e}; {} was put back", p.path.display()),
                            Err(again) => format!("{e}; putting the file back failed: {again}"),
                        })
                    }
                };
            }
            // The lid action is one logind drop-in; logind is never restarted.
            if let Some(plan) = lid::plan(&task, Path::new("/")) {
                let (text, undo) = plan?;
                return lid::apply(Path::new("/"), text.as_deref()).map(|m| (m, Some(undo)));
            }
            // Power settings are single writes to checked files in /sys, not programs.
            // They are also saved, so they come back after a restart (saved.rs).
            if let Some(plan) = power::plan(&task, Path::new("/")) {
                let (writes, undo) = plan?;
                let message = power::apply(&writes)?;
                // The firmware may keep other numbers than asked: keep and say what it keeps.
                let (kept, message) = match power::as_stored(&task, Path::new("/")) {
                    Some((stored, note)) => (stored, format!("{message}. {note}")),
                    None => (task.clone(), message),
                };
                let message = match saved::remember(Path::new("/"), &kept, &undo) {
                    Ok(()) => message,
                    Err(e) => format!("{message} (only until the next restart: {e})"),
                };
                return Ok((message, Some(undo)));
            }
            let commands = actions::prepare(&task, &Live)?;
            let mut undo = None;
            if let Call::SetSnapRetain { .. } = &task {
                // Only root can read the setting; without one, snapd keeps what it keeps now.
                let set = output("/usr/bin/snap", &["get", "system", "refresh.retain"]);
                let list = output("/usr/bin/snap", &["list", "--all"]).unwrap_or_default();
                undo = Some(Call::SetSnapRetain {
                    keep: tuning::snap_retain_before(set.as_deref(), &list),
                });
            }
            if let Call::SetPackageHold { package, held } = &task {
                undo = Some(Call::SetPackageHold {
                    package: package.clone(),
                    held: !held,
                });
            }
            if let Call::SetDefaultTarget { target } = &task {
                let before = output("/usr/bin/systemctl", &["get-default"])
                    .map(|s| s.trim().to_owned())
                    .filter(|b| b != target)
                    .filter(|b| ["graphical.target", "multi-user.target"].contains(&b.as_str()));
                undo = before.map(|target| Call::SetDefaultTarget { target });
            }
            // The file as it was, put back if anything after the edit fails.
            let mut restore: Option<Option<String>> = None;
            if let Call::SetBatteryAction { action, percent } = &task {
                let before = std::fs::read_to_string(UPOWER_CONF).ok();
                let (new, old_action, old_percent) = actions::edit_upower(
                    before.as_deref().unwrap_or("[UPower]\n"),
                    action,
                    *percent,
                );
                write_atomically(UPOWER_CONF, &new)?;
                restore = Some(before);
                undo = Some(Call::SetBatteryAction {
                    action: old_action.unwrap_or_else(|| "HybridSleep".into()),
                    percent: old_percent.unwrap_or(2),
                });
            }
            match run_all(&commands) {
                Ok(message) => Ok((message, undo)),
                Err(e) => match restore {
                    Some(before) => {
                        let put_back = match before {
                            Some(text) => write_atomically(UPOWER_CONF, &text),
                            None => std::fs::remove_file(UPOWER_CONF).map_err(|e| e.to_string()),
                        };
                        match put_back {
                            Ok(()) => Err(format!("{e}; {UPOWER_CONF} was put back as it was")),
                            Err(again) => {
                                Err(format!("{e}; restoring {UPOWER_CONF} also failed: {again}"))
                            }
                        }
                    }
                    None => Err(e),
                },
            }
        });
        let (result, ()) = tokio::join!(job, send_output(conn, &sender, rx));
        let result = result.map_err(|e| fdo::Error::Failed(e.to_string()))?;
        self.touch();
        match result {
            Ok((message, undo)) => {
                audit(uid, "Run", &input, true, &message);
                Ok(json!({"message": message, "undo": undo}).to_string())
            }
            Err(message) => {
                audit(uid, "Run", &input, false, &message);
                Err(fdo::Error::Failed(message))
            }
        }
    }

    /// An admin read-out: one of [`READS`]. `smart`, `self_tests`, and `nvme` take a disk
    /// such as `nvme0n1`; the others take no argument.
    async fn read(
        &self,
        what: String,
        arg: String,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> fdo::Result<String> {
        self.touch();
        let sender = hdr
            .sender()
            .map(|s| s.to_string())
            .ok_or_else(|| fdo::Error::AccessDenied("no sender".into()))?;
        let uid = caller_uid(conn, &sender).await?;
        let input = json!({"what": what, "arg": arg});
        let disk = ["smart", "self_tests", "nvme"].contains(&what.as_str());
        if !READS.contains(&what.as_str())
            || (disk && !reads::is_disk(&arg))
            || (!disk && !arg.is_empty())
            || (what == "nvme" && reads::nvme_controller(&arg).is_none())
        {
            audit(uid, "Read", &input, false, "unknown read-out");
            return Err(fdo::Error::InvalidArgs("unknown read-out".into()));
        }
        authorize(conn, &sender, "io.github.krisskad0.deecure.read")
            .await
            .inspect_err(|_| audit(uid, "Read", &input, false, "not authorized"))?;
        let result = tokio::task::spawn_blocking(move || -> Result<String, String> {
            match what.as_str() {
                "smart" => smartctl(&["-j", "-a"], &arg),
                "self_tests" => smartctl(&["-j", "-l", "selftest"], &arg)
                    .map(|j| reads::self_tests(&j).to_string()),
                "nvme" => nvme_details(&arg),
                "memory_slots" => output("/usr/sbin/dmidecode", &["-t", "16", "-t", "17"])
                    .map(|t| reads::memory_slots(&t).to_string())
                    .ok_or_else(|| "dmidecode gave no answer".into()),
                "slots_ports" => output("/usr/sbin/dmidecode", &["-t", "8", "-t", "9"])
                    .map(|t| reads::slots_and_ports(&t).to_string())
                    .ok_or_else(|| "dmidecode gave no answer".into()),
                "bios_settings" => serde_json::to_string(&reads::bios_settings(Path::new("/")))
                    .map_err(|e| e.to_string()),
                "power_meters" => {
                    serde_json::to_string(&measure::power_meters(Path::new("/"), 1.0, || {
                        std::thread::sleep(Duration::from_secs(1))
                    }))
                    .map_err(|e| e.to_string())
                }
                "low_power" => serde_json::to_string(&measure::low_power(Path::new("/")))
                    .map_err(|e| e.to_string()),
                "sudo_rules" => serde_json::to_string(&sudo_rules()).map_err(|e| e.to_string()),
                "ssh_server" => ssh_server().map(|v| v.to_string()),
                "wakeups" => {
                    let dir = measure::tracing_dir(Path::new("/"))
                        .ok_or("kernel tracing is not available")?;
                    let hist = measure::trace_wakeups(&dir, std::process::id(), || {
                        std::thread::sleep(Duration::from_secs(WAKEUP_SECONDS));
                    })?;
                    let lines = measure::hist_lines(&hist);
                    serde_json::to_string(&measure::per_process(
                        &lines,
                        WAKEUP_SECONDS as f64,
                        |tid| measure::thread_owner(Path::new("/"), tid),
                    ))
                    .map_err(|e| e.to_string())
                }
                "firewall_rules" => output("/usr/sbin/ufw", &["status", "verbose"])
                    .ok_or_else(|| "ufw is not installed".into()),
                "crontabs" => serde_json::to_string(&reads::all_crontabs(Path::new(
                    "/var/spool/cron/crontabs",
                )))
                .map_err(|e| e.to_string()),
                "accounts" => {
                    let users = reads::human_users(
                        &std::fs::read_to_string("/etc/passwd").unwrap_or_default(),
                    );
                    serde_json::to_string(&reads::shadow_status(
                        &std::fs::read_to_string("/etc/shadow").unwrap_or_default(),
                        &users,
                    ))
                    .map_err(|e| e.to_string())
                }
                _ => Ok(std::fs::read_to_string("/sys/class/dmi/id/product_serial")
                    .unwrap_or_default()
                    .trim()
                    .to_owned()),
            }
        })
        .await
        .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        audit(
            uid,
            "Read",
            &input,
            result.is_ok(),
            result.as_ref().map_or_else(|e| e.as_str(), |_| "ok"),
        );
        result.map_err(fdo::Error::Failed)
    }

    /// The helper's version.
    #[zbus(property)]
    fn version(&self) -> String {
        VERSION.to_owned()
    }
}

fn main() -> ExitCode {
    if let Some(arg) = std::env::args().nth(1) {
        if arg == "--version" || arg == "-V" {
            println!("deecure-helper {VERSION}");
            return ExitCode::SUCCESS;
        }
        if arg == "--apply-saved" && std::env::args().len() == 2 {
            return apply_saved();
        }
        if arg == "--power-stopped" && std::env::args().len() == 2 {
            if !rustix::process::geteuid().is_root() {
                eprintln!("deecure-helper: must run as root");
                return ExitCode::FAILURE;
            }
            saved::stopped(Path::new("/"));
            return ExitCode::SUCCESS;
        }
        if arg == "--power-source-changed" && std::env::args().len() == 2 {
            return power_source_changed();
        }
        if arg == "--auto-update" && std::env::args().len() == 2 {
            return auto_update();
        }
        if arg == "--health-reads" && std::env::args().len() == 2 {
            return health_reads();
        }
        eprintln!(
            "deecure-helper: D-Bus starts this program; it takes no arguments except --version \
             (and --apply-saved, which deecure-power.service runs at boot, and \
             --power-source-changed, which a udev rule runs when a charger is plugged in or out, and \
             --auto-update, which deecure-update.timer runs, and \
             --health-reads, which deecure-health.timer runs)"
        );
        return ExitCode::from(2);
    }
    if !rustix::process::geteuid().is_root() {
        eprintln!("deecure-helper: must run as root (D-Bus starts it as root)");
        return ExitCode::FAILURE;
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("deecure-helper: {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("deecure-helper: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Puts back the kept power settings at boot (deecure-power.service).
fn apply_saved() -> ExitCode {
    if !rustix::process::geteuid().is_root() {
        eprintln!("deecure-helper: must run as root");
        return ExitCode::FAILURE;
    }
    let root = Path::new("/");
    if let Err(e) = saved::trusted(&root.join(saved::SAVED)) {
        eprintln!("deecure-helper: {e}");
        audit(0, "ApplySaved", &Value::Null, false, &e);
        return ExitCode::FAILURE;
    }
    let outcomes = saved::apply_saved(root, Duration::from_secs(1));
    for o in &outcomes {
        eprintln!(
            "deecure-helper: {}: {}{}",
            o.setting,
            if o.ok { "" } else { "not applied: " },
            o.message
        );
        audit(
            0,
            "ApplySaved",
            &json!({"setting": o.setting}),
            o.ok,
            &o.message,
        );
    }
    if let Err(e) = saved::write_results(root, now_ms(), &outcomes) {
        eprintln!("deecure-helper: {e}");
    }
    // Settings that could not be applied are in the results; the boot itself is fine.
    ExitCode::SUCCESS
}

/// Sets the kept highest CPU speed and turbo for the new power source, and a kept charge limit
/// or charge mode the firmware lost (90-deecure-power.rules).
/// Quiet and quick when nothing is kept, because udev runs it on every charger change.
fn power_source_changed() -> ExitCode {
    let root = Path::new("/");
    let path = root.join(saved::SAVED);
    if !path.exists() || !rustix::process::geteuid().is_root() {
        return ExitCode::SUCCESS;
    }
    if let Err(e) = saved::trusted(&path) {
        audit(0, "PowerSourceChanged", &Value::Null, false, &e);
        return ExitCode::FAILURE;
    }
    let on = if power::on_mains(root) {
        "mains"
    } else {
        "battery"
    };
    for key in ["battery_cpu_limit", "battery_turbo"] {
        if let Some(o) = saved::apply_setting(root, key) {
            let input = json!({"on": on, "setting": key});
            audit(0, "PowerSourceChanged", &input, o.ok, &o.message);
        }
    }
    // Some firmware forgets a charge limit or switches the charge mode: set a kept one again,
    // only when it is no longer there, so nothing is written on a normal plug in.
    for key in saved::charge_keys(root) {
        if let Some(o) = saved::apply_if_lost(root, &key) {
            let input = json!({"on": on, "setting": key});
            audit(0, "PowerSourceChanged", &input, o.ok, &o.message);
        }
    }
    ExitCode::SUCCESS
}

/// Where `--health-reads` writes: readable by everyone, writable by root only.
const HEALTH_FILE: &str = "/run/deecure/admin-health.json";

/// The admin reads behind some health warnings (deecure-health.timer, daily): each internal
/// drive's wear and failure signs, whether SSH lets root sign in with a password, and for the
/// system-breakage checks: `visudo -c` errors, how many admin accounts have a password, a
/// `netplan get` error, and kernel files the boot menu names that are missing. Only these
/// messages and sums go to `/run/deecure/admin-health.json`, for the agent; no settings, no
/// sudo rules, no names of people, no password hashes.
fn health_reads() -> ExitCode {
    if !rustix::process::geteuid().is_root() {
        eprintln!("deecure-helper: must run as root");
        return ExitCode::FAILURE;
    }
    let mut disks: Vec<String> = std::fs::read_dir("/sys/block")
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| reads::is_disk(n))
                .filter(|n| {
                    std::fs::read_to_string(format!("/sys/block/{n}/removable"))
                        .is_ok_and(|r| r.trim() == "0")
                })
                .collect()
        })
        .unwrap_or_default();
    disks.sort();
    let drives: Vec<Value> = disks
        .iter()
        .filter_map(|d| reads::drive_health(d, &smartctl(&["-j", "-a"], d).ok()?))
        .collect();
    let ssh = ssh_server();
    let root_password = ssh.as_ref().ok().map(|v| {
        v.get("weak").and_then(Value::as_array).is_some_and(|w| {
            w.iter()
                .any(|x| x["text"] == "root can sign in with a password")
        })
    });
    // The system-breakage checks (docs/01-product/system-breakage/05-admin-rights.md):
    // only error messages and sums, never rules, names, or password hashes.
    let sudoers = output_all("/usr/sbin/visudo", &["-c"])
        .and_then(|(ok, text)| reads::sudoers_errors(ok, &text))
        .map(|errors| json!({ "errors": errors }));
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let admins = std::fs::read_to_string("/etc/shadow").ok().map(|shadow| {
        let (with_password, root_locked) =
            reads::admins(&read("/etc/group"), &read("/etc/passwd"), &shadow);
        json!({ "with_password": with_password, "root_locked": root_locked })
    });
    let netplan_error = Path::new("/usr/sbin/netplan")
        .exists()
        .then(|| output_all("/usr/sbin/netplan", &["get"]))
        .flatten()
        .filter(|(ok, _)| !ok)
        .map(|(_, text)| {
            text.lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("netplan get failed")
                .trim()
                .to_owned()
        });
    let grub_missing: Option<Vec<String>> = std::fs::read_to_string("/boot/grub/grub.cfg")
        .ok()
        .map(|cfg| {
            reads::grub_kernels(&cfg)
                .into_iter()
                .filter(|k| !Path::new(k).exists())
                .collect()
        });
    let text = json!({
        "time": now_ms(),
        "drives": drives,
        "ssh_installed": ssh.as_ref().ok().and_then(|v| v["installed"].as_bool()),
        "ssh_root_password": root_password,
        "sudoers": sudoers,
        "admins": admins,
        "netplan_error": netplan_error,
        "grub_missing": grub_missing,
    })
    .to_string();
    let message = format!("{} drives read", drives.len());
    match saved::store(Path::new(HEALTH_FILE), &text) {
        Ok(()) => {
            audit(0, "HealthReads", &Value::Null, true, &message);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("deecure-helper: {e}");
            audit(0, "HealthReads", &Value::Null, false, &e);
            ExitCode::FAILURE
        }
    }
}

/// Installs a new DeeCure release when the user turned automatic updates on
/// (deecure-update.timer). The result goes to the audit log and `/run/deecure`.
fn auto_update() -> ExitCode {
    if !rustix::process::geteuid().is_root() {
        eprintln!("deecure-helper: must run as root");
        return ExitCode::FAILURE;
    }
    let root = Path::new("/");
    let result = update::auto_run(root, now_ms() as i64);
    let (ok, message) = match &result {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(m)) => (true, m.clone()),
        Err(e) => (false, e.clone()),
    };
    eprintln!("deecure-helper: automatic update: {message}");
    audit(0, "AutoUpdate", &Value::Null, ok, &message);
    let text = json!({"time": now_ms(), "ok": ok, "message": message}).to_string();
    if let Err(e) = tuning::write(&root.join(update::RESULT_FILE), Some(&text)) {
        eprintln!("deecure-helper: {e}");
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

async fn serve() -> zbus::Result<()> {
    let state = Arc::new(State {
        last_call: std::sync::Mutex::new(Instant::now()),
        writing: Mutex::new(()),
    });
    // zbus 6: the builder steps never fail; any error (no system bus, the name taken) comes
    // from build().
    let _conn = zbus::connection::Builder::system()
        .name(BUS_NAME)
        .serve_at(
            OBJECT,
            Helper {
                state: state.clone(),
            },
        )
        .build()
        .await?;
    eprintln!("deecure-helper {VERSION}: ready");
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let idle = state
            .last_call
            .lock()
            .map(|t| t.elapsed())
            .unwrap_or_default();
        // Never exit in the middle of a write.
        if idle >= IDLE && state.writing.try_lock().is_ok() {
            eprintln!("deecure-helper: idle, exiting");
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_all_sends_each_line_while_it_runs() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sh = |script: &str| Command {
            program: "/bin/sh",
            args: vec!["-c".into(), script.into()],
        };
        let result = {
            let _live = stream::attach(tx);
            run_all(&[
                sh("echo one; echo two >&2"),
                sh("printf 'three\\r4'; exit 3"),
            ])
        };
        let mut sent = Vec::new();
        while let Ok(line) = rx.try_recv() {
            sent.push(line);
        }
        // Each command, then its lines; the failed one stops the run.
        assert_eq!(sent[0], "$ /bin/sh -c echo one; echo two >&2");
        assert!(sent.contains(&"one".to_owned()) && sent.contains(&"two".to_owned()));
        assert_eq!(sent[sent.len() - 2..], ["three".to_owned(), "4".to_owned()]);
        let err = result.err().unwrap_or_default();
        assert!(
            err.starts_with("/bin/sh failed (exit status: 3): three\n4"),
            "{err}"
        );
        // Without a listener it works the same and sends nothing.
        assert_eq!(run_all(&[sh("echo quiet")]).ok().as_deref(), Some("quiet"));
    }

    #[test]
    fn each_call_has_its_own_polkit_action() {
        assert_eq!(
            polkit_action(&Call::CleanAptCache),
            "io.github.krisskad0.deecure.clean-apt-cache"
        );
        assert_eq!(
            polkit_action(&Call::SetServiceEnabled {
                unit: "x.service".into(),
                enabled: true
            }),
            "io.github.krisskad0.deecure.set-service-enabled"
        );
        // One action for both charge calls, so one password covers a limit and its mode.
        let charging = "io.github.krisskad0.deecure.set-battery-charging";
        assert_eq!(
            polkit_action(&Call::SetChargeLimits {
                battery: "BAT0".into(),
                start: Some(75),
                stop: 80
            }),
            charging
        );
        assert_eq!(
            polkit_action(&Call::SetChargeMode {
                battery: "BAT0".into(),
                mode: "Custom".into()
            }),
            charging
        );
    }

    #[test]
    fn every_admin_call_is_in_the_polkit_policy() {
        let policy = include_str!("../../../packaging/helper/io.github.krisskad0.deecure.policy");
        let calls = [
            Call::CleanAptCache,
            Call::Autoremove,
            Call::VacuumJournal { keep_mb: 100 },
            Call::RemoveSnapRevision {
                name: "x".into(),
                revision: "1".into(),
            },
            Call::PurgeResidual { packages: vec![] },
            Call::UpgradePackages { packages: vec![] },
            Call::SetFirewall { on: true },
            Call::RestartService {
                unit: "x.service".into(),
            },
            Call::SetServiceEnabled {
                unit: "x.service".into(),
                enabled: true,
            },
            Call::RemoveKernels { versions: vec![] },
            Call::SetDocker {
                running: false,
                start: None,
                before: None,
                was_running: None,
            },
            Call::SetBatteryAction {
                action: "PowerOff".into(),
                percent: 5,
            },
            Call::SetChargeLimits {
                battery: "BAT0".into(),
                start: None,
                stop: 80,
            },
            Call::SetChargeMode {
                battery: "BAT0".into(),
                mode: "Standard".into(),
            },
            Call::SetTurbo { on: true },
            Call::SetDeviceWakeup {
                device: "x".into(),
                enabled: true,
            },
            Call::SetDevicePowerSaving {
                device: "x".into(),
                on: true,
            },
            Call::SetBatteryCpuLimit { percent: Some(60) },
            Call::SetBatteryTurbo { on: false },
            Call::SetJournalCap { mb: Some(500) },
            Call::SetSnapRetain { keep: 2 },
            Call::RemoveUnusedFlatpaks { system: true },
            Call::SetFileWatchLimit {
                value: 524_288,
                keep: true,
            },
            Call::SetZswap { on: true },
            Call::SetDiskScheduler {
                disk: "sda".into(),
                scheduler: "mq-deadline".into(),
            },
            Call::FinishPackageSetup,
            Call::InstallUpdate {
                version: "0.1.0-alpha.4".into(),
            },
            Call::SetAutoUpdate {
                on: true,
                check: deecure_core::update::CheckEvery::Daily,
                channel: deecure_core::update::Channel::Prerelease,
            },
            Call::InstallPackages {
                packages: vec!["mesa-va-drivers".into()],
            },
            Call::RebuildDkms {
                kernel: "6.8.0-47-generic".into(),
            },
            Call::SetLidAction {
                on_battery: "suspend".into(),
                on_power: "lock".into(),
            },
            Call::SetAspmPolicy {
                policy: "powersave".into(),
                keep: false,
            },
            Call::SetSuspendMode {
                mode: "deep".into(),
                keep: false,
            },
            Call::RestorePackages {
                packages: vec!["python3".into()],
            },
            Call::FixBrokenDependencies,
            Call::RefreshPackageLists,
            Call::SetPackageHold {
                package: "htop".into(),
                held: false,
            },
            Call::SetAptSource {
                file: "x.list".into(),
                enabled: false,
            },
            Call::SetFstabNofail {
                target: "/mnt/usb".into(),
            },
            Call::BuildInitramfs {
                kernel: "6.8.0-47-generic".into(),
            },
            Call::SetDefaultTarget {
                target: "graphical.target".into(),
            },
            Call::UnmaskUnit {
                unit: "NetworkManager.service".into(),
            },
            Call::UpdateGrub,
            Call::ResetEnvironmentPath,
            Call::SetAlternativeAuto {
                name: "editor".into(),
            },
            Call::FixHomeOwnership,
            Call::ResetShell,
            Call::SetSudoersFile {
                file: "x".into(),
                enabled: false,
            },
            Call::ResetPermissions {
                path: "/tmp".into(),
            },
            Call::ResetResolvConf,
            Call::AddHostsName,
            Call::RestoreBackup {
                file: "/etc/hosts".into(),
            },
            Call::InstallSnap {
                name: "core22".into(),
            },
            Call::InstallFlatpakRuntime {
                runtime: "org.gnome.Platform/x86_64/46".into(),
                system: true,
            },
        ];
        for call in calls {
            assert!(call.admin(), "{call:?}");
            let action = polkit_action(&call);
            assert!(
                policy.contains(&format!("<action id=\"{action}\">")),
                "{action} is missing from the polkit policy"
            );
        }
    }

    #[test]
    fn runs_commands_without_a_shell_and_stops_on_failure() {
        let ok = run_all(&[Command {
            program: "/bin/echo",
            args: vec!["a;".into(), "$(reboot)".into()],
        }])
        .unwrap();
        assert_eq!(ok, "a; $(reboot)", "arguments are passed literally");
        let err = run_all(&[
            Command {
                program: "/bin/false",
                args: vec![],
            },
            Command {
                program: "/bin/echo",
                args: vec!["never".into()],
            },
        ])
        .unwrap_err();
        assert!(err.contains("/bin/false failed"));
    }
}
