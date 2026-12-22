// SPDX-License-Identifier: Apache-2.0

//! Runs fix steps. It runs inside the person's session (the desktop app or the CLI), so
//! when an admin step goes to the root helper, polkit can show the password box there.
//!
//! User-level steps run here, as the person. Admin steps are sent to `deecure-helper`,
//! which checks them again. Steps run in order and stop at the first failure.

use std::path::{Path, PathBuf};
use std::time::Duration;

use deecure_core::Timestamp;
use deecure_core::fix::{
    Call, FixRun, Plan, RunStatus, StepResult, idle_words, is_docker_id, is_image_id, is_image_ref,
    is_volume_name,
};
use deecure_core::output::{self, Lines, Output};
use serde_json::Value;
use tokio::io::AsyncReadExt;
use zbus::export::futures_core::Stream;
use zbus::{OwnedVariant, Variant};

const HELPER: &str = "io.github.krisskad0.DeeCure.Helper";
const HELPER_OBJECT: &str = "/io/github/krisskad0/DeeCure/Helper";
const HELPER_INTERFACE: &str = "io.github.krisskad0.DeeCure.Helper1";

/// Where live output goes while a step runs.
pub type OutputSink<'a> = &'a (dyn Fn(Output) + Send + Sync);

/// Runs the chosen steps of a plan and returns what happened. `progress` is called after
/// each step, so a window can tick steps off as they finish. `output` gets the lines a
/// step's command prints while it runs, with the step's ID.
pub async fn apply(
    plan: &Plan,
    chosen: &[String],
    mut progress: impl FnMut(&StepResult),
    output: &(dyn Fn(&str, Output) + Send + Sync),
) -> FixRun {
    let started_at = Timestamp::now();
    let mut steps = Vec::new();
    let mut status = RunStatus::Succeeded;
    for step in plan.steps.iter().filter(|s| chosen.contains(&s.id)) {
        let id = step.id.as_str();
        let result = match run_call_live(&step.call, &|o| output(id, o)).await {
            Ok((message, undo)) => StepResult {
                id: step.id.clone(),
                title: step.title.clone(),
                ok: true,
                message,
                undo,
            },
            Err(message) => StepResult {
                id: step.id.clone(),
                title: step.title.clone(),
                ok: false,
                message,
                undo: None,
            },
        };
        progress(&result);
        let failed = !result.ok;
        steps.push(result);
        if failed {
            status = RunStatus::Failed;
            break;
        }
    }
    FixRun {
        id: 0,
        action: plan.action.clone(),
        title: plan.title.clone(),
        rule: plan.rule.clone(),
        subject: plan.subject.clone(),
        started_at,
        finished_at: Timestamp::now(),
        status,
        steps,
    }
}

/// Takes a run back: runs each undo call, last step first. Stops at the first failure.
pub async fn undo(run: &FixRun) -> Result<Vec<String>, String> {
    let calls = run.undo_calls();
    if calls.is_empty() {
        return Err("this fix cannot be undone".into());
    }
    let mut done = Vec::new();
    for call in calls {
        let (message, _) = run_call(&call).await?;
        done.push(message);
    }
    Ok(done)
}

/// The inverse of a call DeeCure can always compute itself.
pub fn inverse(call: &Call) -> Option<Call> {
    match call {
        Call::SetFirewall { on } => Some(Call::SetFirewall { on: !on }),
        Call::SetServiceEnabled { unit, enabled } => Some(Call::SetServiceEnabled {
            unit: unit.clone(),
            enabled: !enabled,
        }),
        Call::SetStartupApp { id, enabled } => Some(Call::SetStartupApp {
            id: id.clone(),
            enabled: !enabled,
        }),
        Call::StartContainer { id, name } => Some(Call::StopContainer {
            id: id.clone(),
            name: name.clone(),
        }),
        Call::StopContainer { id, name } => Some(Call::StartContainer {
            id: id.clone(),
            name: name.clone(),
        }),
        // Back to how it ran and started before. A start change without `before` has no
        // exact undo. Without `was_running`, the step changed whether Docker runs.
        Call::SetDocker {
            running,
            start,
            before,
            was_running,
        } => (start.is_none() || before.is_some()).then(|| Call::SetDocker {
            running: was_running.unwrap_or(!running),
            start: *before,
            before: *start,
            was_running: Some(*running),
        }),
        _ => None,
    }
}

/// Runs one call. Returns a message and, when it can be taken back, the undo call.
pub async fn run_call(call: &Call) -> Result<(String, Option<Call>), String> {
    run_call_live(call, &|_| ()).await
}

/// Runs one call and sends what its command prints to `out` while it runs.
pub async fn run_call_live(
    call: &Call,
    out: OutputSink<'_>,
) -> Result<(String, Option<Call>), String> {
    if call.admin() {
        return helper_run(call, out).await;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME is not set")?;
    match call {
        Call::EmptyTrash => {
            let trash = home.join(".local/share/Trash");
            let (removed, failed) = clear_folder(&trash.join("files"));
            clear_folder(&trash.join("info"));
            clear_folder(&trash.join("expunged"));
            if failed > 0 {
                Err(format!("{failed} items in the Trash could not be removed"))
            } else {
                Ok((format!("Trash emptied ({removed} items)"), None))
            }
        }
        Call::ClearThumbnails => {
            let (removed, _) = clear_folder(&home.join(".cache/thumbnails"));
            Ok((format!("Thumbnail cache cleared ({removed} folders)"), None))
        }
        Call::DockerPruneImages => {
            program_live("docker", &["image", "prune", "--all", "--force"], out)
                .await
                .map(|m| (m, None))
        }
        Call::DockerPruneBuildCache => {
            program_live("docker", &["builder", "prune", "--force"], out)
                .await
                .map(|m| (m, None))
        }
        Call::StartContainer { id, name }
        | Call::StopContainer { id, name }
        | Call::RestartContainer { id, name }
        | Call::RemoveContainer { id, name } => {
            if !is_docker_id(id) {
                return Err("not a Docker container ID".into());
            }
            let (verb, done) = match call {
                Call::StartContainer { .. } => ("start", "started"),
                Call::StopContainer { .. } => ("stop", "stopped"),
                Call::RestartContainer { .. } => ("restart", "restarted"),
                _ => ("rm", "removed"),
            };
            program_live("docker", &[verb, id], out)
                .await
                .map(|_| (format!("{name} {done}"), inverse(call)))
        }
        Call::RemoveImage { id, tag } => remove_image(id, tag.as_deref()).await.map(|m| (m, None)),
        Call::RemoveVolume { name } => {
            if !is_volume_name(name) {
                return Err("not a Docker volume name".into());
            }
            program("docker", &["volume", "rm", name])
                .await
                .map(|_| (format!("Volume {name} removed"), None))
        }
        Call::RemoveNetwork { id, name } => {
            if !is_docker_id(id) {
                return Err("not a Docker network ID".into());
            }
            program("docker", &["network", "rm", id])
                .await
                .map(|_| (format!("Network {name} removed"), None))
        }
        Call::DockerPruneNetworks => program_live("docker", &["network", "prune", "--force"], out)
            .await
            .map(|m| (m, None)),
        Call::SetStartupApp { id, enabled } => {
            set_startup_app(&home, id, *enabled).map(|m| (m, inverse(call)))
        }
        Call::EndProcess { pid, name } => end_process(*pid, name).map(|m| (m, None)),
        Call::SetPowerProfile { profile } => set_power_profile(profile).await,
        Call::SetBatterySaver { on } => set_battery_saver(*on),
        Call::SetScreenIdle { seconds } => set_screen_idle(*seconds).await,
        Call::SetBatteryIdleSleep { action, seconds } => {
            set_battery_idle_sleep(action, *seconds).await
        }
        Call::SetKeyboardBacklight { level } => set_keyboard_backlight(*level).await,
        Call::SetRadio { kind, on } => set_radio(kind, *on).await,
        Call::SetWifiPowerSave { uuid, value } => set_wifi_power_save(uuid, *value).await,
        Call::RemoveUnusedFlatpaks { system: false } => program_live(
            "flatpak",
            &["uninstall", "--unused", "--user", "-y", "--noninteractive"],
            out,
        )
        .await
        .map(|m| (m, None)),
        Call::InstallFlatpakRuntime {
            runtime,
            system: false,
        } => {
            if !deecure_core::fix::is_flatpak_ref(runtime) {
                return Err("not a Flatpak runtime".into());
            }
            program_live(
                "flatpak",
                &["install", "--user", "-y", "--noninteractive", "--", runtime],
                out,
            )
            .await
            .map(|m| (m, None))
        }
        Call::UpdateFirmware { device } => {
            if !is_fwupd_id(device) {
                return Err("not a fwupd device ID".into());
            }
            // fwupd asks for the password itself, and says when a restart finishes the update.
            program_live(
                "fwupdmgr",
                &["update", "--assume-yes", "--no-reboot-check", device],
                out,
            )
            .await
            .map(|m| (m, None))
        }
        _ => Err("not a user-level call".into()),
    }
}

/// `docker rmi`, never with `--force`. With a name, the name must still point at this image
/// ID, so a name moved to another image in the meantime is left alone.
async fn remove_image(id: &str, tag: Option<&str>) -> Result<String, String> {
    if !is_image_id(id) {
        return Err("not a Docker image ID".into());
    }
    let Some(tag) = tag else {
        return program("docker", &["rmi", id])
            .await
            .map(|_| "Image removed".to_owned());
    };
    if !is_image_ref(tag) {
        return Err("not a Docker image name".into());
    }
    let now = program("docker", &["image", "inspect", "--format", "{{.Id}}", tag]).await?;
    if now.trim() != id {
        return Err(format!(
            "{tag} now names another image, so nothing was removed"
        ));
    }
    program("docker", &["rmi", tag])
        .await
        .map(|_| format!("{tag} removed"))
}

/// fwupd's device IDs are SHA-1 hashes: 40 lowercase hex characters, so never an option.
fn is_fwupd_id(s: &str) -> bool {
    s.len() == 40
        && s.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Removes everything inside `dir` (not `dir` itself). Returns (removed, failed).
fn clear_folder(dir: &Path) -> (usize, usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let (mut removed, mut failed) = (0, 0);
    for e in entries.flatten() {
        let path = e.path();
        // Never follow a link out of the folder: remove the link itself.
        let result = match e.file_type() {
            Ok(t) if t.is_dir() => std::fs::remove_dir_all(&path),
            _ => std::fs::remove_file(&path),
        };
        if result.is_ok() {
            removed += 1
        } else {
            failed += 1
        }
    }
    (removed, failed)
}

async fn program(name: &str, args: &[&str]) -> Result<String, String> {
    let out = tokio::time::timeout(
        Duration::from_secs(600),
        tokio::process::Command::new(name)
            .args(args)
            .env("LC_ALL", "C")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| format!("{name} took too long"))?
    .map_err(|e| format!("could not run {name}: {e}"))?;
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("done")
        .to_owned();
    if out.status.success() {
        Ok(last)
    } else {
        Err(format!("{name} failed: {last}"))
    }
}

/// Like [`program`], and sends each line the program prints to `out` as it comes.
async fn program_live(name: &str, args: &[&str], out: OutputSink<'_>) -> Result<String, String> {
    out(Output::Line {
        text: output::clip(&format!("$ {name} {}", args.join(" "))),
    });
    let run = async {
        let mut child = tokio::process::Command::new(name)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("could not run {name}: {e}"))?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let (last_out, last_err) = tokio::join!(read_live(stdout, out), read_live(stderr, out));
        let status = child
            .wait()
            .await
            .map_err(|e| format!("could not run {name}: {e}"))?;
        Ok::<_, String>((status, last_err.or(last_out)))
    };
    let (status, last) = tokio::time::timeout(Duration::from_secs(600), run)
        .await
        .map_err(|_| format!("{name} took too long"))??;
    let last = last.unwrap_or_else(|| "done".to_owned());
    if status.success() {
        Ok(last)
    } else {
        Err(format!("{name} failed: {last}"))
    }
}

/// Reads a pipe to its end, sending each line to `out`. Returns the last line.
async fn read_live<R: tokio::io::AsyncRead + Unpin>(
    pipe: Option<R>,
    out: OutputSink<'_>,
) -> Option<String> {
    let mut pipe = pipe?;
    let mut lines = Lines::default();
    let mut buf = [0u8; 4096];
    let mut last = None;
    loop {
        let n = match pipe.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for line in lines.feed(&buf[..n]) {
            out(output::classify(&line));
            last = Some(line);
        }
    }
    if let Some(line) = lines.finish() {
        out(output::classify(&line));
        last = Some(line);
    }
    last
}

type Signals = Option<std::pin::Pin<Box<zbus::MessageStream>>>;

/// The next `Output` signal. Waits forever when there is no stream or it has ended.
async fn next_signal(signals: &mut Signals) -> zbus::Message {
    while let Some(stream) = signals.as_mut() {
        match std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            Some(Ok(msg)) => return msg,
            Some(Err(_)) => {}
            None => *signals = None,
        }
    }
    std::future::pending().await
}

/// Shows the lines of one `Output` signal (one or more lines), if the helper sent it: any
/// program on the bus can send a signal, but only the helper's lines are shown.
async fn forward_output(
    bus: &zbus::Connection,
    helper: &mut Option<String>,
    msg: &zbus::Message,
    out: OutputSink<'_>,
) {
    if helper.is_none() {
        *helper = name_owner(bus, HELPER).await;
    }
    let header = msg.header();
    let sender = header.sender().map(|s| s.as_str());
    if sender.is_none() || sender != helper.as_deref() {
        return;
    }
    if let Ok(text) = msg.body().deserialize::<String>() {
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            out(output::classify(&output::clip(line)));
        }
    }
}

/// The unique name of the process that owns a bus name now.
async fn name_owner(bus: &zbus::Connection, name: &str) -> Option<String> {
    let reply = bus
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(name,),
        )
        .await
        .ok()?;
    reply.body().deserialize::<String>().ok()
}

/// A `.desktop` file name with no path in it.
fn is_desktop_id(id: &str) -> bool {
    id.ends_with(".desktop")
        && id.len() <= 200
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._@-+".contains(c))
}

/// Sets `X-GNOME-Autostart-enabled` in the `[Desktop Entry]` group, keeping everything else.
pub fn set_autostart_flag(text: &str, enabled: bool) -> String {
    let mut out = Vec::new();
    let mut in_entry = false;
    let mut written = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_entry && !written {
                out.push(format!("X-GNOME-Autostart-enabled={enabled}"));
                written = true;
            }
            in_entry = trimmed == "[Desktop Entry]";
        } else if in_entry && trimmed.starts_with("X-GNOME-Autostart-enabled=") {
            out.push(format!("X-GNOME-Autostart-enabled={enabled}"));
            written = true;
            continue;
        } else if in_entry && trimmed.starts_with("Hidden=") {
            // Hidden=true would win over the flag; drop it so the flag decides.
            continue;
        }
        out.push(line.to_owned());
    }
    if !written {
        out.push(format!("X-GNOME-Autostart-enabled={enabled}"));
    }
    out.join("\n") + "\n"
}

fn set_startup_app(home: &Path, id: &str, enabled: bool) -> Result<String, String> {
    if !is_desktop_id(id) {
        return Err("not a startup app ID".into());
    }
    let dir = home.join(".config/autostart");
    let user = dir.join(id);
    let source = if user.exists() {
        user.clone()
    } else {
        PathBuf::from("/etc/xdg/autostart").join(id)
    };
    let text = std::fs::read_to_string(&source)
        .map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(&user, set_autostart_flag(&text, enabled))
        .map_err(|e| format!("cannot write {}: {e}", user.display()))?;
    Ok(format!(
        "{id} {} at login",
        if enabled {
            "starts"
        } else {
            "no longer starts"
        }
    ))
}

/// Processes that hold the desktop session together: ending one signs the user out at once,
/// and unsaved work in every app is lost. Names as Linux keeps them (cut at 15 characters).
const SESSION_PROCESSES: &[&str] = &[
    "gnome-shell",
    "gnome-session-b",
    "gnome-session-c",
    "gnome-session-s",
    "gdm-wayland-ses",
    "gdm-x-session",
    "Xwayland",
    "Xorg",
    "systemd",
    "dbus-daemon",
    "dbus-broker",
    "dbus-broker-lau",
    "pipewire",
    "wireplumber",
    "plasmashell",
    "kwin_wayland",
    "kwin_x11",
    "ksmserver",
    "xfce4-session",
    "xfwm4",
    "cinnamon",
    "cinnamon-sessio",
    "mate-session",
    "lxqt-session",
];

/// True for a process whose end would end the whole session.
pub fn holds_the_session(comm: &str) -> bool {
    SESSION_PROCESSES.contains(&comm)
}

fn end_process(pid: u32, name: &str) -> Result<String, String> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status"))
        .map_err(|_| format!("process {pid} has already ended"))?;
    let field = |k: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(k))
            .map(str::trim)
            .unwrap_or("")
    };
    let comm = field("Name:");
    // Linux cuts names at 15 characters; a reused PID with another program is refused.
    if comm != name && !(comm.len() == 15 && name.starts_with(comm)) {
        return Err(format!(
            "process {pid} is now {comm}, not {name}; nothing was done"
        ));
    }
    if holds_the_session(comm) {
        return Err(format!(
            "{name} holds your desktop session together; ending it signs you out and unsaved work is lost. Sign out or restart instead"
        ));
    }
    let uid: u32 = field("Uid:")
        .split_whitespace()
        .next()
        .and_then(|u| u.parse().ok())
        .unwrap_or(u32::MAX);
    if uid != rustix::process::getuid().as_raw() {
        return Err(format!(
            "{name} belongs to another user; ending it needs admin rights"
        ));
    }
    let pid = rustix::process::Pid::from_raw(i32::try_from(pid).map_err(|_| "bad process ID")?)
        .ok_or("bad process ID")?;
    rustix::process::kill_process(pid, rustix::process::Signal::TERM)
        .map_err(|e| format!("could not end {name}: {e}"))?;
    Ok(format!("asked {name} to quit"))
}

async fn set_power_profile(profile: &str) -> Result<(String, Option<Call>), String> {
    let bus = zbus::Connection::system()
        .await
        .map_err(|e| e.to_string())?;
    for (service, object) in [
        (
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
        ),
        ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ] {
        let Ok(reply) = bus
            .call_method(
                Some(service),
                object,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(service, "ActiveProfile"),
            )
            .await
        else {
            continue;
        };
        let old: Option<String> = reply
            .body()
            .deserialize::<OwnedVariant>()
            .ok()
            .and_then(|v| String::try_from(v).ok());
        bus.call_method(
            Some(service),
            object,
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(service, "ActiveProfile", Variant::from(profile)),
        )
        .await
        .map_err(|e| format!("could not change the power mode: {e}"))?;
        return Ok((
            format!("power mode is now {profile}"),
            old.map(|p| Call::SetPowerProfile { profile: p }),
        ));
    }
    Err("the power profiles service is not running".into())
}

const SESSION: &str = "org.gnome.desktop.session";
const GNOME_POWER: &str = "org.gnome.settings-daemon.plugins.power";

/// A GNOME setting now, without its type word and quotes (`uint32 300` gives `300`).
async fn gsetting(schema: &str, key: &str) -> Result<String, String> {
    let raw = program("gsettings", &["get", schema, key]).await?;
    Ok(gsetting_value(&raw))
}

/// `uint32 300` to `300`, `'suspend'` to `suspend`.
pub fn gsetting_value(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("uint32 ")
        .trim_start_matches("int32 ")
        .trim_matches('\'')
        .to_owned()
}

/// Sets how long the screen stays on without use. The old value is the undo. Any value GNOME
/// takes is allowed, so the undo can put back whatever was there (for example 2 hours).
async fn set_screen_idle(seconds: u32) -> Result<(String, Option<Call>), String> {
    let old: u32 = gsetting(SESSION, "idle-delay")
        .await?
        .parse()
        .map_err(|_| "the screen setting is not a number")?;
    program(
        "gsettings",
        &["set", SESSION, "idle-delay", &seconds.to_string()],
    )
    .await?;
    Ok((
        if seconds == 0 {
            "the screen no longer turns off by itself".into()
        } else {
            format!(
                "the screen turns off after {} without use",
                idle_words(seconds)
            )
        },
        Some(Call::SetScreenIdle { seconds: old }),
    ))
}

/// What a battery idle setting does, in words, for the fix result.
pub fn idle_sleep_words(action: &str, seconds: u32) -> String {
    match action {
        _ if seconds == 0 || action == "nothing" => {
            "on battery, the laptop no longer sleeps by itself".into()
        }
        "suspend" => format!(
            "on battery, the laptop sleeps after {} without use",
            idle_words(seconds)
        ),
        "hibernate" => format!(
            "on battery, the laptop hibernates after {} without use",
            idle_words(seconds)
        ),
        "shutdown" => format!(
            "on battery, the laptop shuts down after {} without use",
            idle_words(seconds)
        ),
        other => format!(
            "on battery, after {} without use the laptop does: {other}",
            idle_words(seconds)
        ),
    }
}

/// Sets what the laptop does after some time without use on battery. The old values are the
/// undo, exactly as they were: a timeout of 0 stays 0 (GNOME then never acts), so an undo never
/// turns "never" into "after 1 minute". If the second setting cannot be written, the first is
/// put back, so nothing is left half changed.
async fn set_battery_idle_sleep(
    action: &str,
    seconds: u32,
) -> Result<(String, Option<Call>), String> {
    if !deecure_core::fix::IDLE_ACTIONS.contains(&action) {
        return Err(format!("{action} is not an idle action"));
    }
    if i32::try_from(seconds).is_err() {
        return Err("the time is too long for GNOME".into());
    }
    let old_action = gsetting(GNOME_POWER, "sleep-inactive-battery-type").await?;
    let old_seconds: u32 = gsetting(GNOME_POWER, "sleep-inactive-battery-timeout")
        .await?
        .parse()
        .map_err(|_| "the sleep time is not a number")?;
    let set_timeout = |s: u32| async move {
        program(
            "gsettings",
            &[
                "set",
                GNOME_POWER,
                "sleep-inactive-battery-timeout",
                &s.to_string(),
            ],
        )
        .await
    };
    set_timeout(seconds).await?;
    if let Err(e) = program(
        "gsettings",
        &["set", GNOME_POWER, "sleep-inactive-battery-type", action],
    )
    .await
    {
        let back = match set_timeout(old_seconds).await {
            Ok(_) => "the sleep time was put back".to_owned(),
            Err(b) => format!("the sleep time could not be put back to {old_seconds} s: {b}"),
        };
        return Err(format!("{e} ({back})"));
    }
    Ok((
        idle_sleep_words(action, seconds),
        Some(Call::SetBatteryIdleSleep {
            action: old_action,
            seconds: old_seconds,
        }),
    ))
}

/// Keeps "Power saver on battery" on or off for this user. The agent reads the file and does
/// the switching when the charger is plugged in or out.
fn set_battery_saver(on: bool) -> Result<(String, Option<Call>), String> {
    let file = deecure_core::fix::battery_saver_file().ok_or("HOME is not set")?;
    let was = deecure_core::fix::battery_saver_on(&file);
    write_battery_saver(&file, on)?;
    Ok((
        if on {
            "Power saver turns on when the charger is unplugged".into()
        } else {
            "Power saver no longer turns on by itself".into()
        },
        Some(Call::SetBatterySaver { on: was }),
    ))
}

/// Writes the setting through a temporary file, so the agent never reads half a file.
fn write_battery_saver(file: &Path, on: bool) -> Result<(), String> {
    let dir = file.parent().ok_or("no folder for the setting")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::json!({ "on": on }).to_string())
        .and_then(|()| std::fs::rename(&tmp, file))
        .map_err(|e| format!("could not save {}: {e}", file.display()))
}

/// Sets the keyboard backlight through UPower, after checking the level is in range.
async fn set_keyboard_backlight(level: u32) -> Result<(String, Option<Call>), String> {
    const SERVICE: &str = "org.freedesktop.UPower";
    const OBJECT: &str = "/org/freedesktop/UPower/KbdBacklight";
    const INTERFACE: &str = "org.freedesktop.UPower.KbdBacklight";
    let bus = zbus::Connection::system()
        .await
        .map_err(|e| e.to_string())?;
    let get = |method: &'static str| {
        let bus = bus.clone();
        async move {
            bus.call_method(Some(SERVICE), OBJECT, Some(INTERFACE), method, &())
                .await
                .ok()
                .and_then(|r| r.body().deserialize::<i32>().ok())
        }
    };
    let max = get("GetMaxBrightness")
        .await
        .ok_or("this keyboard has no backlight")?;
    let old = get("GetBrightness").await;
    if level > max.max(0) as u32 {
        return Err(format!("the keyboard backlight goes up to {max}"));
    }
    bus.call_method(
        Some(SERVICE),
        OBJECT,
        Some(INTERFACE),
        "SetBrightness",
        &(level as i32),
    )
    .await
    .map_err(|e| format!("could not change the keyboard backlight: {e}"))?;
    Ok((
        format!("keyboard backlight is now {level} of {max}"),
        old.map(|o| Call::SetKeyboardBacklight {
            level: o.max(0) as u32,
        }),
    ))
}

/// Whether a radio of this kind is turned off in software, from `rfkill list`.
fn soft_blocked(list: &str) -> Option<bool> {
    list.lines().find_map(|l| {
        l.trim()
            .strip_prefix("Soft blocked:")
            .map(|v| v.trim() == "yes")
    })
}

/// Turns a radio on or off with rfkill. A radio switched off by a hardware switch stays off.
async fn set_radio(kind: &str, on: bool) -> Result<(String, Option<Call>), String> {
    if !["wlan", "bluetooth", "wwan"].contains(&kind) {
        return Err(format!("unknown radio '{kind}'"));
    }
    let before = program("rfkill", &["list", kind]).await.ok();
    if before
        .as_deref()
        .is_some_and(|l| l.contains("Hard blocked: yes"))
        && on
    {
        return Err("this radio is switched off by a hardware switch or key".into());
    }
    let was_on = before
        .as_deref()
        .and_then(soft_blocked)
        .map(|blocked| !blocked);
    program("rfkill", &[if on { "unblock" } else { "block" }, kind]).await?;
    Ok((
        format!("{kind} is now {}", if on { "on" } else { "off" }),
        was_on.map(|w| Call::SetRadio {
            kind: kind.to_owned(),
            on: w,
        }),
    ))
}

/// A NetworkManager connection UUID, such as `0a1b2c3d-…`.
fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Sets Wi-Fi power saving for one connection. It applies the next time Wi-Fi connects, so the
/// connection is not dropped now.
async fn set_wifi_power_save(uuid: &str, value: u32) -> Result<(String, Option<Call>), String> {
    if !is_uuid(uuid) || ![0, 2, 3].contains(&value) {
        return Err("not a connection and a power saving value".into());
    }
    let old = program(
        "nmcli",
        &[
            "-g",
            "802-11-wireless.powersave",
            "connection",
            "show",
            uuid,
        ],
    )
    .await
    .ok()
    .and_then(|v| {
        v.split_whitespace()
            .next()
            .and_then(|n| n.parse::<u32>().ok())
    });
    program(
        "nmcli",
        &[
            "connection",
            "modify",
            uuid,
            "802-11-wireless.powersave",
            &value.to_string(),
        ],
    )
    .await?;
    Ok((
        "Wi-Fi power saving changed; it applies the next time Wi-Fi connects".into(),
        old.map(|o| Call::SetWifiPowerSave {
            uuid: uuid.to_owned(),
            value: o,
        }),
    ))
}

/// Sends an admin call to the root helper. polkit may show the password box. While it runs,
/// the helper sends what its commands print as `Output` signals to this connection only; an
/// older helper sends none, and the step works the same.
async fn helper_run(call: &Call, out: OutputSink<'_>) -> Result<(String, Option<Call>), String> {
    let bus = zbus::Connection::system()
        .await
        .map_err(|e| e.to_string())?;
    let json = serde_json::to_string(call).map_err(|e| e.to_string())?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(HELPER_OBJECT)
        .interface(HELPER_INTERFACE)
        .member("Output")
        .build()
        .map_err(|e| e.to_string())?;
    let mut signals = zbus::MessageStream::for_match_rule(rule, &bus, None)
        .await
        .ok()
        .map(Box::pin);
    // Only lines from the process that owns the helper's name are shown.
    let mut helper: Option<String> = None;
    let body = (json,);
    let answer = bus.call_method(
        Some(HELPER),
        HELPER_OBJECT,
        Some(HELPER_INTERFACE),
        "Run",
        &body,
    );
    tokio::pin!(answer);
    let reply = loop {
        tokio::select! {
            reply = &mut answer => break reply,
            msg = next_signal(&mut signals) => forward_output(&bus, &mut helper, &msg, out).await,
        }
    };
    // Lines sent just before the answer can still be waiting in the stream.
    while let Ok(msg) =
        tokio::time::timeout(Duration::from_millis(50), next_signal(&mut signals)).await
    {
        forward_output(&bus, &mut helper, &msg, out).await;
    }
    let reply = reply.map_err(|e| helper_error(&e))?;
    let text: String = reply.body().deserialize().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let message = v
        .get("message")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .unwrap_or("done")
        .to_owned();
    let undo = v
        .get("undo")
        .and_then(|u| serde_json::from_value::<Call>(u.clone()).ok())
        .or_else(|| inverse(call));
    Ok((message, undo))
}

/// Asks the helper for an admin read-out (see `deecure-helper`'s `Read`).
pub async fn helper_read(what: &str, arg: &str) -> Result<String, String> {
    let bus = zbus::Connection::system()
        .await
        .map_err(|e| e.to_string())?;
    let reply = bus
        .call_method(
            Some(HELPER),
            HELPER_OBJECT,
            Some(HELPER_INTERFACE),
            "Read",
            &(what, arg),
        )
        .await
        .map_err(|e| helper_error(&e))?;
    reply
        .body()
        .deserialize::<String>()
        .map_err(|e| e.to_string())
}

/// True when the helper is installed (its D-Bus service can be started).
pub async fn helper_installed() -> bool {
    let Ok(bus) = zbus::Connection::system().await else {
        return false;
    };
    let Ok(reply) = bus
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListActivatableNames",
            &(),
        )
        .await
    else {
        return false;
    };
    reply
        .body()
        .deserialize::<Vec<String>>()
        .is_ok_and(|names| names.iter().any(|n| n == HELPER))
}

/// Plain words for helper errors.
fn helper_error(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(name, message, _) => {
            let name = name.as_str();
            if name.ends_with("AccessDenied") {
                "Not approved: the password box was closed or the password was wrong.".into()
            } else if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") {
                "The DeeCure admin helper is not installed, so admin fixes are not available."
                    .into()
            } else {
                message.clone().unwrap_or_else(|| name.to_owned())
            }
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_program_sends_its_lines_while_it_runs() {
        let seen = std::sync::Mutex::new(Vec::new());
        let out = |o: Output| {
            if let Ok(mut s) = seen.lock() {
                s.push(o);
            }
        };
        let script = "echo one; echo two >&2; echo dlstatus:1:40:Retrieving; printf '50%%\\r60%%'";
        let last = program_live("sh", &["-c", script], &out).await;
        assert_eq!(last.ok().as_deref(), Some("two"));
        let seen = seen.into_inner().unwrap_or_default();
        let lines: Vec<&str> = seen
            .iter()
            .filter_map(|o| match o {
                Output::Line { text } => Some(text.as_str()),
                Output::Progress { .. } => None,
            })
            .collect();
        assert!(matches!(&seen[0], Output::Line { text } if text.starts_with("$ sh -c echo one")));
        for want in ["one", "two", "50%", "60%"] {
            assert!(lines.contains(&want), "{want} in {lines:?}");
        }
        assert!(
            seen.iter()
                .any(|o| matches!(o, Output::Progress { percent, .. } if *percent == 40.0))
        );
        let failed = program_live("sh", &["-c", "echo why >&2; exit 2"], &|_| ()).await;
        assert_eq!(failed.err().as_deref(), Some("sh failed: why"));
    }
    use deecure_core::fix::DockerStart;

    #[test]
    fn the_desktop_session_is_never_ended() {
        for name in [
            "gnome-shell",
            "Xwayland",
            "gnome-session-b",
            "plasmashell",
            "pipewire",
        ] {
            assert!(holds_the_session(name), "{name}");
        }
        for name in ["chrome", "code", "python3", "gnome-terminal-"] {
            assert!(!holds_the_session(name), "{name}");
        }
    }

    #[test]
    fn only_real_fwupd_ids_reach_fwupdmgr() {
        assert!(is_fwupd_id("362301da643102b9f38477387e2193e57abaa590"));
        for bad in [
            "--force",
            "362301DA643102B9F38477387E2193E57ABAA590",
            "abc",
            "",
        ] {
            assert!(!is_fwupd_id(bad), "{bad}");
        }
    }

    #[test]
    fn toggles_the_autostart_flag_and_keeps_the_rest() {
        let text = "[Desktop Entry]\nName=Telegram\nExec=telegram -startintray\nHidden=true\n[Desktop Action x]\nName=Other\n";
        let off = set_autostart_flag(text, false);
        assert_eq!(
            off,
            "[Desktop Entry]\nName=Telegram\nExec=telegram -startintray\nX-GNOME-Autostart-enabled=false\n[Desktop Action x]\nName=Other\n"
        );
        let on = set_autostart_flag(&off, true);
        assert!(on.contains("X-GNOME-Autostart-enabled=true") && !on.contains("=false"));
        assert!(
            set_autostart_flag("[Desktop Entry]\nName=A\n", false)
                .ends_with("X-GNOME-Autostart-enabled=false\n")
        );
    }

    #[test]
    fn refuses_bad_ids_and_other_processes() {
        assert!(!is_desktop_id("../../.bashrc"));
        assert!(!is_desktop_id("x.desktop/../y"));
        assert!(is_desktop_id("org.telegram.desktop.desktop"));
        // PID 1 belongs to root and is not "chrome".
        assert!(end_process(1, "chrome").is_err());
        assert!(end_process(u32::MAX, "x").is_err());
    }

    #[test]
    fn knows_simple_inverses() {
        assert_eq!(
            inverse(&Call::SetFirewall { on: true }),
            Some(Call::SetFirewall { on: false })
        );
        assert_eq!(inverse(&Call::CleanAptCache), None);
        let (id, name) = ("b".repeat(64), "pg".to_owned());
        assert_eq!(
            inverse(&Call::StopContainer {
                id: id.clone(),
                name: name.clone()
            }),
            Some(Call::StartContainer {
                id: id.clone(),
                name: name.clone()
            })
        );
        assert_eq!(
            inverse(&Call::RestartContainer {
                id: id.clone(),
                name: name.clone()
            }),
            None
        );
        assert_eq!(inverse(&Call::RemoveContainer { id, name }), None);
        assert_eq!(
            inverse(&Call::SetDocker {
                running: false,
                start: Some(DockerStart::Off),
                before: Some(DockerStart::OnUse),
                was_running: Some(true),
            }),
            Some(Call::SetDocker {
                running: true,
                start: Some(DockerStart::OnUse),
                before: Some(DockerStart::Off),
                was_running: Some(false),
            })
        );
        // "Do not start by itself" while Docker was already stopped: the undo keeps it stopped.
        assert_eq!(
            inverse(&Call::SetDocker {
                running: false,
                start: Some(DockerStart::Off),
                before: Some(DockerStart::AtBoot),
                was_running: Some(false),
            }),
            Some(Call::SetDocker {
                running: false,
                start: Some(DockerStart::AtBoot),
                before: Some(DockerStart::Off),
                was_running: Some(false),
            })
        );
        // "Start at boot" while Docker already ran: the undo keeps it running.
        assert_eq!(
            inverse(&Call::SetDocker {
                running: true,
                start: Some(DockerStart::AtBoot),
                before: Some(DockerStart::Off),
                was_running: Some(true),
            }),
            Some(Call::SetDocker {
                running: true,
                start: Some(DockerStart::Off),
                before: Some(DockerStart::AtBoot),
                was_running: Some(true),
            })
        );
        assert_eq!(
            inverse(&Call::SetDocker {
                running: true,
                start: None,
                before: None,
                was_running: None,
            }),
            Some(Call::SetDocker {
                running: false,
                start: None,
                before: None,
                was_running: Some(true),
            })
        );
        assert_eq!(
            inverse(&Call::SetDocker {
                running: true,
                start: Some(DockerStart::AtBoot),
                before: None,
                was_running: None,
            }),
            None
        );
    }

    #[tokio::test]
    async fn image_volume_and_network_calls_check_their_input_first() {
        let image = format!("sha256:{}", "c".repeat(64));
        let refused = [
            (
                Call::RemoveImage {
                    id: "postgres".into(),
                    tag: None,
                },
                "not a Docker image ID",
            ),
            (
                Call::RemoveImage {
                    id: image,
                    tag: Some("--force".into()),
                },
                "not a Docker image name",
            ),
            (
                Call::RemoveVolume {
                    name: "../etc".into(),
                },
                "not a Docker volume name",
            ),
            (
                Call::RemoveNetwork {
                    id: "bridge".into(),
                    name: "bridge".into(),
                },
                "not a Docker network ID",
            ),
        ];
        for (call, why) in refused {
            assert_eq!(run_call(&call).await.unwrap_err(), why, "{call:?}");
        }
    }

    #[tokio::test]
    async fn a_container_call_needs_a_full_id() {
        for id in ["pg", "-a", "--all"] {
            let call = Call::RemoveContainer {
                id: id.into(),
                name: "pg".into(),
            };
            assert_eq!(
                run_call(&call).await.unwrap_err(),
                "not a Docker container ID",
                "{id}"
            );
        }
    }

    #[test]
    fn clears_a_folder_without_following_links() {
        let dir = std::env::temp_dir().join(format!("deecure-fix-{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("deecure-fix-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), "x").unwrap();
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
        assert_eq!(clear_folder(&dir), (3, 0));
        assert!(
            outside.join("keep.txt").exists(),
            "the link's target is untouched"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn radio_and_wifi_inputs() {
        assert_eq!(
            soft_blocked("1: hci0: Bluetooth\n\tSoft blocked: yes\n\tHard blocked: no\n"),
            Some(true)
        );
        assert_eq!(soft_blocked("nothing"), None);
        assert!(is_uuid("0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d"));
        assert!(!is_uuid("Home; rm -rf /"));
        assert!(!is_uuid("0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5"));
    }

    #[test]
    fn gsetting_values_lose_their_type_and_quotes() {
        assert_eq!(gsetting_value("uint32 300\n"), "300");
        assert_eq!(gsetting_value("'nothing'"), "nothing");
        assert_eq!(gsetting_value("900"), "900");
    }

    #[test]
    fn idle_times_and_actions_read_well() {
        assert_eq!(idle_words(60), "1 minute");
        assert_eq!(idle_words(900), "15 minutes");
        assert_eq!(idle_words(7200), "120 minutes");
        assert_eq!(idle_words(30), "30 seconds");
        assert_eq!(
            idle_sleep_words("suspend", 900),
            "on battery, the laptop sleeps after 15 minutes without use"
        );
        // A timeout of 0 means GNOME never acts, whatever the action says.
        assert_eq!(
            idle_sleep_words("suspend", 0),
            "on battery, the laptop no longer sleeps by itself"
        );
        assert_eq!(
            idle_sleep_words("blank", 1200),
            "on battery, after 20 minutes without use the laptop does: blank"
        );
    }
}
