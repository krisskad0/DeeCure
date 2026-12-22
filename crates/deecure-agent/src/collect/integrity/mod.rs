// SPDX-License-Identifier: Apache-2.0

//! System integrity: software that was removed, replaced, or set up wrong, the other big cause
//! of a broken Ubuntu besides hardware (docs/01-product/system-breakage/README.md).
//!
//! Every 15 minutes it reads files and runs read-only programs, never as root, and saves one
//! inventory ([`SnapshotKind::Integrity`]): a list of problems, each
//! `{check, subject, detail, ...}`. Rules go through it with `for_each: integrity` and pick
//! their own check by `item.check`. An empty list means "checked, nothing wrong".
//!
//! Checks follow the catalog's rules: broken, not different (a part that was never installed
//! is a choice); evidence in `detail`; read only.

pub mod parse;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use deecure_core::fix::{HOME_PATHS, SYSTEM_MODES};
use deecure_core::{Snapshot, SnapshotKind, Timestamp};
use serde::Serialize;
use serde_json::Value;

use super::{Sample, SystemRoot};
use crate::inventory::{command, kernel_detail};
use parse::Pkg;

/// One problem found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    /// Which check found it, such as `python_missing`.
    pub check: &'static str,
    /// What it is about: a package, a file, a mount point.
    pub subject: String,
    /// The evidence, in plain words.
    pub detail: String,
    /// More values rules can use as `item.<name>`.
    #[serde(flatten)]
    pub fields: BTreeMap<&'static str, Value>,
}

fn problem(check: &'static str, subject: impl Into<String>, detail: impl Into<String>) -> Problem {
    Problem {
        check,
        subject: subject.into(),
        detail: detail.into(),
        fields: BTreeMap::new(),
    }
}

impl Problem {
    fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.fields.insert(name, value.into());
        self
    }
}

/// Parts the desktop and the system need. The part is fine while any package of its group is
/// installed; it is "removed" when none is, and one of them was installed before.
const CORE_GROUPS: &[(&str, &[&str])] = &[
    (
        "the sign-in screen",
        &["gdm3", "lightdm", "sddm", "lxdm", "slim", "greetd"],
    ),
    (
        "the desktop",
        &[
            "gnome-shell",
            "plasma-workspace",
            "xfce4-session",
            "cinnamon",
            "mate-session-manager",
            "budgie-desktop",
            "lxqt-session",
        ],
    ),
    (
        "the desktop session",
        &[
            "gnome-session-bin",
            "plasma-workspace",
            "xfce4-session",
            "cinnamon-session",
            "mate-session-manager",
            "lxqt-session",
        ],
    ),
    ("the network", &["network-manager"]),
    ("the password box (polkit)", &["polkitd", "policykit-1"]),
    ("D-Bus", &["dbus", "dbus-daemon", "dbus-broker"]),
    ("sudo", &["sudo", "sudo-rs"]),
];

/// Core packages whose installed version must come from Ubuntu.
const CORE_LIBRARIES: &[&str] = &[
    "libc6",
    "libstdc++6",
    "libssl3",
    "libssl3t64",
    "systemd",
    "libgl1-mesa-dri",
    "python3",
];

/// Core packages `dpkg --verify` checks once a day.
const VERIFIED: &[&str] = &[
    "sudo",
    "systemd",
    "libc6",
    "bash",
    "dash",
    "python3-minimal",
    "gnome-shell",
];

/// Commands that matter most when a copy in `/usr/local` hides Ubuntu's.
const IMPORTANT_COMMANDS: &[&str] = &[
    "python3",
    "pip3",
    "apt",
    "apt-get",
    "dpkg",
    "sudo",
    "systemctl",
    "bash",
    "sh",
];

/// System parts that must never be masked, when installed.
const NEVER_MASKED: &[&str] = &[
    "systemd-logind.service",
    "dbus.service",
    "NetworkManager.service",
    "systemd-resolved.service",
    "display-manager.service",
    "gdm.service",
    "gdm3.service",
];

/// Reads the system for broken software, every 15 minutes.
///
/// A run takes a second or two on a desktop, and much longer on a cold disk with many packages
/// (11 s on a CI runner), so it goes on in its own task: the minute's collection, and the first
/// result after start, never wait for it. The caller saves the answer as soon as the task ends
/// ([`Integrity::ready`]). After a fix, [`Integrity::collect`] waits a little for a fresh run,
/// so a repaired problem clears at once.
#[derive(Debug, Default)]
pub struct Integrity {
    /// When the newest run started.
    last: Option<Timestamp>,
    /// The last daily `dpkg --verify` result and when it ran. It moves into a run while one
    /// goes on, and comes back with its answer.
    verified: Option<(Timestamp, Vec<Problem>)>,
    /// Whether this user was an admin at the last check. The caller keeps it in the database,
    /// so "you are no longer an admin" survives a restart.
    pub was_admin: Option<bool>,
    /// The run in progress.
    running: Option<tokio::task::JoinHandle<Done>>,
    /// A run that ended and whose answer is not used yet.
    done: Option<Done>,
}

/// What one run gives back: its inventory, and the state the next run needs.
#[derive(Debug)]
struct Done {
    sample: io::Result<Sample>,
    verified: Option<(Timestamp, Vec<Problem>)>,
    was_admin: Option<bool>,
}

impl Integrity {
    /// The name used in logs.
    pub const NAME: &'static str = "integrity";
    /// 15 minutes, a little early so timer jitter never skips a run.
    const EVERY_MS: i64 = 15 * 60_000 - 5_000;
    const DAY_MS: i64 = 86_400_000;
    /// How long the check after a fix waits for a fresh run. A slower run goes on, and its
    /// answer is saved when it ends.
    const WAIT: Duration = Duration::from_secs(15);

    /// True when a run is due.
    pub fn due(&self, now: Timestamp) -> bool {
        self.last
            .is_none_or(|l| now.as_millis() - l.as_millis() >= Self::EVERY_MS)
    }

    /// Starts a run when one is due, and gives the answer of a run that has ended, if any.
    /// With `fresh` (right after a fix), it starts a new run even when none is due and waits
    /// up to [`Self::WAIT`] for it; a run that started before the fix ends first, as it may
    /// have missed the change. Never waits otherwise.
    pub async fn collect(
        &mut self,
        root: &SystemRoot,
        now: Timestamp,
        fresh: bool,
    ) -> Option<io::Result<Sample>> {
        let until = tokio::time::Instant::now() + Self::WAIT;
        let mut older = None;
        if fresh {
            self.wait(until).await;
            older = self.finish().await;
        }
        if (fresh || self.due(now)) && self.running.is_none() {
            self.start(root, now);
            if fresh {
                self.wait(until).await;
            }
        }
        self.finish().await.or(older)
    }

    /// Ends when the run in progress ends (never while none runs), keeping its answer for the
    /// next [`Self::collect`]. Safe to use in `tokio::select!`: if another branch wins, the run
    /// goes on.
    pub async fn ready(&mut self) {
        let Some(running) = self.running.as_mut() else {
            return std::future::pending().await;
        };
        let ended = running.await;
        self.running = None;
        self.done = Some(self.ended(ended));
    }

    fn start(&mut self, root: &SystemRoot, now: Timestamp) {
        self.last = Some(now);
        let (root, verified, was_admin) = (root.clone(), self.verified.take(), self.was_admin);
        self.running = Some(tokio::spawn(check_all(root, now, verified, was_admin)));
    }

    async fn wait(&self, until: tokio::time::Instant) {
        while self.running.as_ref().is_some_and(|r| !r.is_finished())
            && tokio::time::Instant::now() < until
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Takes the answer of a run that has ended, and keeps its state for the next run.
    async fn finish(&mut self) -> Option<io::Result<Sample>> {
        if self.running.as_ref().is_some_and(|r| r.is_finished())
            && let Some(running) = self.running.take()
        {
            let ended = running.await;
            self.done = Some(self.ended(ended));
        }
        let done = self.done.take()?;
        self.verified = done.verified;
        self.was_admin = done.was_admin;
        Some(done.sample)
    }

    /// A run that stopped by a panic gives an error and keeps the admin state as it was.
    fn ended(&self, ended: Result<Done, tokio::task::JoinError>) -> Done {
        ended.unwrap_or_else(|e| Done {
            sample: Err(io::Error::other(e)),
            verified: None,
            was_admin: self.was_admin,
        })
    }
}

/// One run of every check, as one inventory.
async fn check_all(
    root: SystemRoot,
    now: Timestamp,
    mut verified: Option<(Timestamp, Vec<Problem>)>,
    mut was_admin: Option<bool>,
) -> Done {
    let ctx = Ctx::load(&root, now);
    let mut out = Vec::new();
    out.extend(core_packages(&ctx).await);
    out.extend(package_system(&ctx).await);
    out.extend(boot(&ctx).await);
    out.extend(sign_in(&ctx).await);
    out.extend(admin_rights(&ctx, &mut was_admin));
    out.extend(system_files(&ctx).await);
    out.extend(network(&ctx).await);
    out.extend(versions(&ctx));
    out.extend(snaps_and_flatpaks(&ctx).await);
    out.extend(admin_reads(&ctx));
    let fresh = verified
        .as_ref()
        .is_some_and(|(at, _)| now.as_millis() - at.as_millis() < Integrity::DAY_MS);
    if !fresh {
        verified = Some((now, verify(&ctx).await));
    }
    if let Some((_, found)) = &verified {
        out.extend(found.iter().cloned());
    }
    out.sort_by(|a, b| (a.check, &a.subject).cmp(&(b.check, &b.subject)));
    out.dedup_by(|a, b| a.check == b.check && a.subject == b.subject);
    let sample = serde_json::to_value(&out)
        .map_err(io::Error::other)
        .map(|data| Sample {
            metrics: Vec::new(),
            snapshots: vec![Snapshot {
                kind: SnapshotKind::Integrity,
                taken_at: now,
                data,
            }],
        });
    Done {
        sample,
        verified,
        was_admin,
    }
}

/// Admin rights that need no password: `sudo` itself, and "you are no longer an admin".
fn admin_rights(c: &Ctx, was_admin: &mut Option<bool>) -> Vec<Problem> {
    let mut out = Vec::new();
    if let Ok(m) = std::fs::metadata(c.root.path("/usr/bin/sudo")) {
        let mode = m.permissions().mode();
        if m.uid() != 0 || mode & 0o4000 == 0 || mode & 0o022 != 0 {
            let package = ["sudo-rs", "sudo"]
                .into_iter()
                .find(|p| c.installed(p))
                .unwrap_or("sudo");
            out.push(
                problem(
                    "sudo_setuid",
                    package,
                    format!(
                        "/usr/bin/sudo is owned by UID {} with mode {:o}; it must be owned by root with mode 4755.",
                        m.uid(),
                        mode & 0o7777
                    ),
                )
                .with("package", package),
            );
        }
    }
    if let (Some(me), Some(groups)) = (&c.me, c.read("/etc/group")) {
        let member = |g: &str| {
            parse::group(&groups, g)
                .is_some_and(|(gid, members)| gid == me.gid || members.contains(&me.name))
        };
        let admin = member("sudo") || member("admin");
        if !admin && *was_admin == Some(true) {
            out.push(problem(
                "lost_admin",
                me.name.clone(),
                format!("{} was in the sudo group before and is not now.", me.name),
            ));
        }
        if admin || was_admin.is_none() {
            *was_admin = Some(admin);
        }
    }
    out
}

/// What every check reads once.
struct Ctx<'a> {
    root: &'a SystemRoot,
    now_ms: i64,
    pkgs: BTreeMap<String, Pkg>,
    removed: BTreeMap<String, String>,
    /// `VERSION_CODENAME` and `VERSION_ID` from `/etc/os-release`.
    codename: String,
    version_id: String,
    /// A display manager is set up (`display-manager.service`).
    desktop: bool,
    /// This user's account, unless the agent runs as root.
    me: Option<parse::Account>,
}

impl<'a> Ctx<'a> {
    fn load(root: &'a SystemRoot, now: Timestamp) -> Self {
        let pkgs = root
            .read("/var/lib/dpkg/status")
            .map(|t| parse::dpkg_status(&t))
            .unwrap_or_default();
        let logs: Vec<String> = ["/var/log/dpkg.log.1", "/var/log/dpkg.log"]
            .iter()
            .filter_map(|p| root.read(p).ok())
            .collect();
        let os = root.read("/etc/os-release").unwrap_or_default();
        let field = |k: &str| {
            os.lines()
                .find_map(|l| l.strip_prefix(k))
                .map(|v| v.trim_matches('"').to_owned())
                .unwrap_or_default()
        };
        let uid = rustix::process::getuid().as_raw();
        let me = (uid != 0)
            .then(|| root.read("/etc/passwd").ok())
            .flatten()
            .and_then(|p| parse::account(&p, uid));
        Ctx {
            root,
            now_ms: now.as_millis(),
            removed: parse::removed_in_logs(&logs),
            pkgs,
            codename: field("VERSION_CODENAME="),
            version_id: field("VERSION_ID="),
            desktop: std::fs::symlink_metadata(
                root.path("/etc/systemd/system/display-manager.service"),
            )
            .is_ok(),
            me,
        }
    }

    fn installed(&self, name: &str) -> bool {
        self.pkgs.get(name).is_some_and(|p| p.installed)
    }

    /// Installed before and not now (its settings are left, or the dpkg log says removed).
    fn was_installed(&self, name: &str) -> bool {
        !self.installed(name)
            && (self.pkgs.get(name).is_some_and(|p| p.config_left)
                || self.removed.contains_key(name))
    }

    /// " on <date>" when the dpkg log says when it was removed.
    fn when(&self, name: &str) -> String {
        self.removed
            .get(name)
            .map(|d| format!(" on {d}"))
            .unwrap_or_default()
    }

    fn read(&self, path: &str) -> Option<String> {
        self.root.read(path).ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.root.path(path).exists()
    }

    fn is_link(&self, path: &str) -> bool {
        std::fs::symlink_metadata(self.root.path(path)).is_ok_and(|m| m.file_type().is_symlink())
    }

    fn names(&self, dir: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.root.path(dir))
            .map(|d| {
                d.flatten()
                    .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// The unit is installed (its unit file is in the system folders).
    fn unit_installed(&self, unit: &str) -> bool {
        [
            "/usr/lib/systemd/system/",
            "/lib/systemd/system/",
            "/etc/systemd/system/",
        ]
        .iter()
        .any(|d| std::fs::symlink_metadata(self.root.path(&format!("{d}{unit}"))).is_ok())
    }

    /// The unit is masked: a link to `/dev/null` in `/etc` or `/run`.
    fn masked(&self, unit: &str) -> bool {
        ["/etc/systemd/system/", "/run/systemd/system/"]
            .iter()
            .any(|d| {
                std::fs::read_link(self.root.path(&format!("{d}{unit}")))
                    .is_ok_and(|t| t == std::path::Path::new("/dev/null"))
            })
    }

    /// The kernels with a `/boot/vmlinuz-*` file, oldest first.
    fn boot_kernels(&self) -> Vec<String> {
        let mut k: Vec<String> = self
            .names("/boot")
            .into_iter()
            .filter_map(|n| n.strip_prefix("vmlinuz-").map(str::to_owned))
            .filter(|k| !k.ends_with(".old") && !k.is_empty())
            .collect();
        k.sort_by(|a, b| parse::kernel_cmp(a, b));
        k
    }
}

const LIMIT: Duration = Duration::from_secs(20);

/// Runs a read-only program: `(exit ok, stdout, stderr)`, or `None` if it is missing or slow.
async fn run(program: &str, args: &[&str]) -> Option<(bool, String, String)> {
    let child = tokio::process::Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let out = tokio::time::timeout(LIMIT, child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// The package that owns a file (`dpkg -S`), if any.
async fn owner(path: &str) -> Option<String> {
    let out = command::output("dpkg", &["-S", path], LIMIT).await?;
    let line = out.lines().find(|l| !l.starts_with("diversion "))?;
    line.split_once(": ")
        .map(|(p, _)| p.split(',').next().unwrap_or(p).trim().to_owned())
}

/// Python, the desktop, and other core parts removed or replaced.
async fn core_packages(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();

    // The system Python.
    let real = c.root.path("/usr/bin/python3");
    let link = std::fs::canonicalize(&real).ok();
    let mut python_owner = None;
    if let Some(l) = &link
        && c.real()
    {
        python_owner = owner(&l.to_string_lossy()).await;
    }
    out.extend(python(c, link.as_ref(), python_owner.as_deref(), c.real()));

    for file in ["/usr/local/bin/python3", "/usr/local/bin/pip3"] {
        if c.exists(file) {
            out.push(problem(
                "local_python",
                file,
                format!("{file} comes before Ubuntu's own in the terminal's PATH."),
            ));
        }
    }

    // The desktop meta packages: removing one lets `apt autoremove` take most of the desktop.
    if c.installed("gnome-shell") {
        for meta in ["ubuntu-desktop", "ubuntu-desktop-minimal"] {
            if c.was_installed(meta) {
                out.push(problem(
                    "desktop_removed",
                    meta,
                    format!(
                        "{meta} was removed{}, while the desktop still runs.",
                        c.when(meta)
                    ),
                ));
            }
        }
    }

    for (part, group) in CORE_GROUPS {
        if group.iter().any(|p| c.installed(p)) {
            continue;
        }
        let Some(gone) = group.iter().find(|p| c.was_installed(p)) else {
            continue;
        };
        // A server that moved to systemd-networkd on purpose.
        if *gone == "network-manager" && networkd_on(c) {
            continue;
        }
        out.push(
            problem(
                "core_removed",
                *gone,
                format!(
                    "{gone} was removed{}, so {part} stops working, mostly after a restart.",
                    c.when(gone)
                ),
            )
            .with("part", *part),
        );
    }

    // Core libraries from outside Ubuntu: no source offers the installed version, or a PPA does.
    let installed: Vec<&str> = CORE_LIBRARIES
        .iter()
        .copied()
        .filter(|p| c.installed(p))
        .collect();
    let mut args = vec!["policy"];
    args.extend(&installed);
    if !installed.is_empty()
        && let Some(text) = command::output("apt-cache", &args, LIMIT).await
    {
        let policy = parse::apt_policy(&text);
        let mut found = Vec::new();
        for name in &installed {
            let Some(sources) = policy.get(*name).and_then(|p| p.installed_sources()) else {
                continue;
            };
            if sources.is_empty() {
                found.push((
                    *name,
                    "no software source offers the installed version".to_owned(),
                    true,
                ));
            } else if let Some(ppa) = sources.iter().find(|s| s.contains("ppa.launchpad")) {
                let url = ppa.split_whitespace().next().unwrap_or(ppa);
                found.push((
                    *name,
                    format!("the installed version comes from a PPA ({url})"),
                    false,
                ));
            }
        }
        // With empty package lists nothing has a source: that is not this problem.
        if found.len() < installed.len() || installed.len() == 1 {
            // From no source at all, it can never be updated: a Warning. From a PPA, it is
            // most often a choice (such as a newer graphics driver for games): Info.
            for (name, why, no_source) in found {
                let version = c
                    .pkgs
                    .get(name)
                    .map(|p| p.version.clone())
                    .unwrap_or_default();
                out.push(
                    problem("core_foreign", name, format!("{name} {version}: {why}."))
                        .with("version", version)
                        .with("no_source", no_source),
                );
            }
        }
    }

    // Packages Ubuntu marks as required, that were installed and are gone.
    for name in required_packages(c) {
        if c.was_installed(&name) {
            out.push(problem(
                "required_missing",
                name.clone(),
                format!(
                    "{name} has Priority: required in this release and was removed{}.",
                    c.when(&name)
                ),
            ));
        }
    }
    out
}

/// The system Python: removed, its command missing, or swapped for another version.
/// `link` is where `/usr/bin/python3` leads; `owner` is the package that owns that file.
fn python(c: &Ctx<'_>, link: Option<&PathBuf>, owner: Option<&str>, real: bool) -> Vec<Problem> {
    let mut out = Vec::new();
    if !c.installed("python3") {
        if c.was_installed("python3") || c.was_installed("python3-minimal") {
            let gone = if c.was_installed("python3") {
                "python3"
            } else {
                "python3-minimal"
            };
            out.push(problem(
                "python_missing",
                "python3",
                format!("The {gone} package was removed{}.", c.when(gone)),
            ));
        }
        return out;
    }
    let Some(link) = link else {
        out.push(problem(
            "python_missing",
            "python3-minimal",
            "/usr/bin/python3 is missing, but the python3 package is installed.",
        ));
        return out;
    };
    let name = link
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let expected = c
        .pkgs
        .get("python3")
        .and_then(|p| parse::python_version(&p.depends));
    if let Some(expected) = expected
        && name != expected
    {
        out.push(
            problem(
                "python_swapped",
                "python3-minimal",
                format!("/usr/bin/python3 runs {name}, but this Ubuntu's python3 package is built for {expected}."),
            )
            .with("found", name)
            .with("expected", expected),
        );
    } else if real && owner.is_none() {
        out.push(problem(
            "python_swapped",
            "python3-minimal",
            format!(
                "/usr/bin/python3 leads to {}, which no installed package owns.",
                link.display()
            ),
        ));
    }
    out
}

/// systemd-networkd runs the network instead of NetworkManager (a server choice).
fn networkd_on(c: &Ctx<'_>) -> bool {
    c.exists("/etc/systemd/system/multi-user.target.wants/systemd-networkd.service")
}

/// Packages with `Priority: required` in this release's main list for this architecture.
fn required_packages(c: &Ctx<'_>) -> Vec<String> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "arm" => "armhf",
        "powerpc64" => "ppc64el",
        "s390x" => "s390x",
        "riscv64" => "riscv64",
        other => other,
    };
    if c.codename.is_empty() {
        return Vec::new();
    }
    let end = format!("_dists_{}_main_binary-{arch}_Packages", c.codename);
    let mut out = BTreeSet::new();
    for file in c.names("/var/lib/apt/lists") {
        if !file.ends_with(&end) {
            continue;
        }
        let Some(text) = c.read(&format!("/var/lib/apt/lists/{file}")) else {
            continue;
        };
        let mut name = "";
        for line in text.lines() {
            if let Some(n) = line.strip_prefix("Package: ") {
                name = n.trim();
            } else if line.trim() == "Priority: required" && !name.is_empty() {
                out.insert(name.to_owned());
            }
        }
    }
    out.into_iter().collect()
}

/// apt and dpkg: broken dependencies, sources, keys, holds, old lists, pip.
async fn package_system(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();

    if let Some((ok, stdout, stderr)) = run("apt-get", &["-s", "check"]).await {
        let text = format!("{stdout}\n{stderr}");
        let broken = parse::unmet(&text);
        if !ok && text.contains("nmet dependencies") {
            let first = text
                .lines()
                .find(|l| l.contains(" : "))
                .unwrap_or("")
                .trim()
                .to_owned();
            out.push(
                problem("broken_deps", "apt", format!("apt-get check: {first}"))
                    .with("packages", broken.join(", ")),
            );
        }
    }

    // Errors apt prints while reading the sources.
    if let Some((_, _, stderr)) = run("apt-cache", &["policy"]).await {
        let mut by_file: BTreeMap<String, String> = BTreeMap::new();
        for line in stderr.lines() {
            let line = line.trim();
            let bad = line.starts_with("E: ")
                || (line.starts_with("W: ") && !line.contains("configured multiple times"));
            if !bad {
                continue;
            }
            let file = line
                .split_whitespace()
                .find(|w| w.starts_with("/etc/apt/sources.list"))
                .map(|w| {
                    w.trim_end_matches([',', ')', '.'])
                        .split(':')
                        .next()
                        .unwrap_or(w)
                        .to_owned()
                })
                .unwrap_or_else(|| "apt".into());
            by_file.entry(file).or_insert_with(|| line.to_owned());
        }
        for (file, line) in by_file {
            out.push(problem("source_error", file, line));
        }
    }

    // Sources for another release, a stopped release upgrade, and keys.
    let sources = read_sources(c);
    let releases = c
        .read("/usr/share/distro-info/ubuntu.csv")
        .map(|t| parse::releases(&t))
        .unwrap_or_default();
    let this = releases.iter().find(|r| r.series == c.codename);
    let ubuntu_archive = |s: &parse::Source| {
        s.uris
            .iter()
            .any(|u| u.contains("ubuntu.com/ubuntu") || u.contains("ports.ubuntu.com"))
    };
    let archive_releases: BTreeSet<&str> = sources
        .iter()
        .filter(|s| ubuntu_archive(s))
        .flat_map(|s| s.suites.iter().map(|x| parse::suite_release(x)))
        .collect();
    let newer = |series: &str| {
        let r = releases.iter().find(|r| r.series == series);
        matches!((r.and_then(|r| r.released), this.and_then(|t| t.released)), (Some(a), Some(b)) if a > b)
    };
    let upgrade_to = (archive_releases.len() == 1)
        .then(|| archive_releases.iter().next().copied())
        .flatten()
        .filter(|r| *r != c.codename && newer(r));
    if let Some(to) = upgrade_to {
        out.push(
            problem(
                "upgrade_stopped",
                to,
                format!("Ubuntu's software sources name {to}, but /etc/os-release still says {}: the release upgrade did not finish.", c.codename),
            )
            .with("release", to),
        );
    }
    if this.is_some() {
        let mut seen = BTreeSet::new();
        for s in &sources {
            if upgrade_to.is_some() && ubuntu_archive(s) {
                continue;
            }
            for suite in &s.suites {
                let rel = parse::suite_release(suite);
                let known = releases.iter().find(|r| r.series == rel);
                if rel == c.codename || known.is_none() || !seen.insert(s.file.clone()) {
                    continue;
                }
                let version = known.map(|r| r.version.clone()).unwrap_or_default();
                let fixable = s.file.starts_with("/etc/apt/sources.list.d/")
                    && (s.file.ends_with(".list") || s.file.ends_with(".sources"));
                out.push(
                    problem(
                        "source_other_release",
                        s.file.clone(),
                        format!(
                            "{} line {} names {rel} (Ubuntu {version}), but this computer runs {} ({}).",
                            s.file, s.line, c.codename, c.version_id
                        ),
                    )
                    .with("release", rel)
                    .with("fixable", fixable)
                    // Ubuntu's own source must name this release (a Warning). An outside maker
                    // may have no source for this release yet, so it is often a choice (Info).
                    .with("ubuntu", ubuntu_archive(s)),
                );
            }
        }
    }
    out.extend(keys(c, &sources).await);

    // Package lists older than 7 days.
    if let Ok(m) = std::fs::metadata(c.root.path("/var/lib/apt/periodic/update-success-stamp")) {
        let age_ms = c.now_ms - m.mtime() * 1000;
        let days = age_ms / 86_400_000;
        if days >= 7 {
            out.push(
                problem(
                    "lists_old",
                    "apt",
                    format!("apt last refreshed its package lists {days} days ago."),
                )
                .with("days", days),
            );
        }
    }

    // A hold that keeps a security update out.
    if let Some(held) = command::output("apt-mark", &["showhold"], LIMIT).await {
        let held: Vec<&str> = held
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let mut args = vec!["policy"];
        args.extend(&held);
        if !held.is_empty()
            && let Some(text) = command::output("apt-cache", &args, LIMIT).await
        {
            for (name, p) in parse::apt_policy(&text) {
                let (Some(inst), Some(cand)) = (&p.installed, &p.candidate) else {
                    continue;
                };
                let security = p
                    .versions
                    .iter()
                    .find(|(v, _)| v == cand)
                    .is_some_and(|(_, s)| s.iter().any(|x| x.contains("-security")));
                if inst != cand && security {
                    out.push(
                        problem(
                            "held_security",
                            name.clone(),
                            format!("{name} is held at {inst}; security update {cand} is waiting."),
                        )
                        .with("candidate", cand.clone()),
                    );
                }
            }
        }
    }

    // pip in the system Python.
    if let Some(py) = c
        .pkgs
        .get("python3")
        .and_then(|p| parse::python_version(&p.depends))
    {
        let marker = format!("/usr/lib/{py}/EXTERNALLY-MANAGED");
        if c.exists(&format!("/usr/lib/{py}")) && !c.exists(&marker) {
            out.push(problem(
                "pip_system",
                marker.clone(),
                format!("{marker} was removed, so pip may change modules Ubuntu's own tools need."),
            ));
        }
        let local = format!("/usr/local/lib/{py}/dist-packages");
        let system: BTreeSet<String> = c
            .names("/usr/lib/python3/dist-packages")
            .into_iter()
            .collect();
        let same: Vec<String> = c
            .names(&local)
            .into_iter()
            .filter(|n| !n.ends_with("-info") && !n.starts_with('_') && !n.ends_with(".pth"))
            .filter(|n| system.contains(n))
            .collect();
        if !same.is_empty() {
            out.push(
                problem(
                    "pip_system",
                    local.clone(),
                    format!(
                        "pip installed {} into {local}, which Ubuntu also ships: {}.",
                        same.len(),
                        same.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
                    ),
                )
                .with("count", same.len()),
            );
        }
    }
    out
}

fn read_sources(c: &Ctx<'_>) -> Vec<parse::Source> {
    let mut out = Vec::new();
    if let Some(t) = c.read("/etc/apt/sources.list") {
        out.extend(parse::sources_one_line("/etc/apt/sources.list", &t));
    }
    for name in c.names("/etc/apt/sources.list.d") {
        let path = format!("/etc/apt/sources.list.d/{name}");
        let Some(t) = c.read(&path) else { continue };
        if name.ends_with(".list") {
            out.extend(parse::sources_one_line(&path, &t));
        } else if name.ends_with(".sources") {
            out.extend(parse::sources_deb822(&path, &t));
        }
    }
    out
}

/// Keys named by `signed-by` that are missing or can no longer sign.
async fn keys(c: &Ctx<'_>, sources: &[parse::Source]) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut checked: BTreeMap<String, Option<bool>> = BTreeMap::new();
    let home = std::env::temp_dir().join(format!(
        "deecure-gpg-{}",
        rustix::process::getuid().as_raw()
    ));
    let gpg = std::fs::create_dir_all(&home).is_ok()
        && std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).is_ok();
    let now_s = c.now_ms / 1000;
    let mut seen = BTreeSet::new();
    for s in sources {
        let Some(key) = &s.signed_by else { continue };
        if !seen.insert((s.file.clone(), key.clone())) {
            continue;
        }
        if !c.exists(key) {
            out.push(
                problem(
                    "source_key",
                    s.file.clone(),
                    format!("{} names the key {key}, which is missing.", s.file),
                )
                .with("key", key.clone()),
            );
            continue;
        }
        if !gpg {
            continue;
        }
        if !checked.contains_key(key) {
            let home = home.to_string_lossy().into_owned();
            let path = c.root.path(key).to_string_lossy().into_owned();
            let usable = run(
                "gpg",
                &[
                    "--homedir",
                    &home,
                    "--batch",
                    "--show-keys",
                    "--with-colons",
                    "--fixed-list-mode",
                    &path,
                ],
            )
            .await
            .and_then(|(_, o, _)| parse::keyring_usable(&o, now_s));
            checked.insert(key.clone(), usable);
        }
        if checked.get(key) == Some(&Some(false)) {
            out.push(
                problem(
                    "source_key",
                    s.file.clone(),
                    format!(
                        "Every key in {key}, used by {}, has expired or was revoked.",
                        s.file
                    ),
                )
                .with("key", key.clone()),
            );
        }
    }
    out
}

/// fstab, start-up files, drivers for the next kernel, start-up target, masked units, GRUB.
async fn boot(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();

    if c.real()
        && let Some((_, stdout, stderr)) = run("findmnt", &["--verify", "--fstab"]).await
    {
        let skip = parse::fstab_may_fail(&c.read("/etc/fstab").unwrap_or_default());
        let protected = ["/", "/usr", "/var", "/boot", "/boot/efi", "/home"];
        for (target, msg) in parse::fstab_errors(&stdout, &skip) {
            let missing_disk = msg.contains("required source");
            out.push(
                problem(
                    "fstab_error",
                    target.clone(),
                    format!("/etc/fstab, {target}: {msg}"),
                )
                .with(
                    "fixable",
                    missing_disk
                        && !protected.contains(&target.as_str())
                        && target.starts_with('/'),
                ),
            );
        }
        for line in stderr.lines().filter(|l| l.contains("parse error at line")) {
            let at = line.split("parse error at line ").nth(1).unwrap_or("");
            let n = at.split_whitespace().next().unwrap_or("?");
            out.push(
                problem(
                    "fstab_error",
                    format!("line {n}"),
                    format!("/etc/fstab line {n} cannot be read, so it is skipped at start."),
                )
                .with("fixable", false),
            );
        }
    }

    let kernels = c.boot_kernels();
    if let Some(newest) = kernels.last() {
        for k in &kernels {
            if !c.exists(&format!("/boot/initrd.img-{k}")) {
                out.push(
                    problem(
                        "initrd_missing",
                        k.clone(),
                        format!("/boot/vmlinuz-{k} has no /boot/initrd.img-{k}."),
                    )
                    .with("newest", k == newest),
                );
            }
        }
        let running = c
            .read("/proc/sys/kernel/osrelease")
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if !running.is_empty()
            && !c.exists(&format!("/lib/modules/{running}"))
            && c.exists("/lib/modules")
        {
            out.push(problem(
                "modules_missing",
                running.clone(),
                format!("The running kernel {running} has no /lib/modules/{running}: its package was removed."),
            ));
        }
        if kernels.len() == 1 {
            out.push(problem(
                "one_kernel",
                newest.clone(),
                format!("Only kernel {newest} is installed."),
            ));
        }
        if !running.is_empty()
            && parse::kernel_cmp(newest, &running).is_gt()
            && let Some(status) = command::output("dkms", &["status"], LIMIT).await
        {
            for m in kernel_detail::parse_dkms(&status) {
                if m.kernels.contains(&running) && !m.kernels.contains(newest) {
                    out.push(
                        problem(
                            "dkms_next",
                            m.module.clone(),
                            format!("{} {} is built for {running} but not for {newest}, which starts next.", m.module, m.version),
                        )
                        .with("kernel", newest.clone()),
                    );
                }
            }
        }
    }

    if c.desktop
        && let Some(target) = command::output("systemctl", &["get-default"], LIMIT).await
    {
        let target = target.trim();
        if !target.is_empty() && target != "graphical.target" {
            out.push(problem(
                "default_target",
                target,
                format!("The computer starts into {target}, while a sign-in screen is installed."),
            ));
        }
    }

    for unit in NEVER_MASKED {
        if c.masked(unit) && c.unit_installed_beyond_mask(unit) {
            out.push(problem(
                "masked",
                *unit,
                format!("{unit} is masked, so it can never start."),
            ));
        }
    }
    out
}

impl Ctx<'_> {
    /// The running system, not a test folder: only then are programs asked.
    fn real(&self) -> bool {
        self.root.path("/") == Path::new("/")
    }

    /// The unit has a real unit file besides a mask.
    fn unit_installed_beyond_mask(&self, unit: &str) -> bool {
        if unit == "display-manager.service" {
            return self.desktop;
        }
        ["/usr/lib/systemd/system/", "/lib/systemd/system/"]
            .iter()
            .any(|d| self.root.path(&format!("{d}{unit}")).exists())
    }
}

/// Home files owned by root, a missing shell, a broken PATH, `/etc/environment`, sign-in files.
async fn sign_in(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    if let Some(me) = &c.me {
        let root_owned: Vec<String> = HOME_PATHS
            .iter()
            .filter(|p| {
                let path = if p.is_empty() {
                    me.home.clone()
                } else {
                    format!("{}/{p}", me.home)
                };
                std::fs::symlink_metadata(c.root.path(&path))
                    .is_ok_and(|m| m.uid() == 0 && !m.file_type().is_symlink())
            })
            .map(|p| {
                if p.is_empty() {
                    "~".to_owned()
                } else {
                    format!("~/{p}")
                }
            })
            .collect();
        if !root_owned.is_empty() {
            out.push(
                problem(
                    "home_root_owned",
                    me.home.clone(),
                    format!("These belong to root: {}.", root_owned.join(", ")),
                )
                .with("paths", root_owned.join(", ")),
            );
        }
        let shells: Vec<String> = c
            .read("/etc/shells")
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
            .collect();
        let exists = c.exists(&me.shell);
        if !exists || !shells.contains(&me.shell) {
            let why = if exists {
                "is not listed in /etc/shells"
            } else {
                "does not exist"
            };
            out.push(
                problem(
                    "shell_missing",
                    me.name.clone(),
                    format!("Your shell {} {why}.", me.shell),
                )
                .with("shell", me.shell.clone()),
            );
        }
        for file in [".profile", ".bashrc", ".bash_profile"] {
            let path = format!("{}/{file}", me.home);
            if !c.real() || !c.exists(&path) {
                continue;
            }
            if let Some((false, _, err)) = run("bash", &["-n", &path]).await {
                let first = err
                    .lines()
                    .next()
                    .unwrap_or("")
                    .replace(&format!("{path}: "), "");
                out.push(problem(
                    "login_file",
                    format!("~/{file}"),
                    format!("~/{file}: {}", first.trim()),
                ));
            }
        }
    }
    if let Some(env) = command::output("systemctl", &["--user", "show-environment"], LIMIT).await
        && let Some(path) = env.lines().find_map(|l| l.strip_prefix("PATH="))
        && !path.split(':').any(|p| p == "/usr/bin" || p == "/bin")
    {
        out.push(
            problem(
                "path_broken",
                "PATH",
                format!("Your session's PATH has no /usr/bin: {path}"),
            )
            .with("path", path.to_owned()),
        );
    }
    if let Some(text) = c.read("/etc/environment") {
        let bad = parse::environment_problems(&text);
        if let Some((n, line, why)) = bad.first() {
            out.push(
                problem(
                    "environment_file",
                    "/etc/environment",
                    format!("/etc/environment line {n}: {line} ({why})."),
                )
                .with("lines", bad.len()),
            );
        }
    }
    out
}

/// Permissions of system folders, `/usr/local` copies, `ld.so.preload`, broken alternatives.
async fn system_files(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    let shadow_gid = c
        .read("/etc/group")
        .and_then(|g| parse::group(&g, "shadow"))
        .map(|(gid, _)| gid);
    for (path, mode, user, group) in SYSTEM_MODES {
        let Ok(m) = std::fs::symlink_metadata(c.root.path(path)) else {
            continue;
        };
        let have = m.permissions().mode() & 0o7777;
        let gid = match *group {
            "shadow" => shadow_gid,
            _ => Some(0),
        };
        let wrong = if m.file_type().is_symlink() {
            Some("is a link".to_owned())
        } else if *user == "root" && m.uid() != 0 {
            Some(format!("belongs to UID {}", m.uid()))
        } else if ["/", "/usr", "/etc", "/var"].contains(path) {
            (have & 0o022 != 0).then(|| format!("has mode {have:o}, which lets others write"))
        } else if have != *mode {
            Some(format!("has mode {have:o}, not {mode:o}"))
        } else if gid.is_some_and(|g| g != m.gid()) {
            Some(format!("has group {}, not {group}", m.gid()))
        } else {
            None
        };
        if let Some(why) = wrong {
            out.push(
                problem("permissions", *path, format!("{path} {why}."))
                    .with("fixable", !m.file_type().is_symlink()),
            );
        }
    }

    for dir in ["/usr/local/bin", "/usr/local/sbin"] {
        for name in c.names(dir) {
            if name == "python3" || name == "pip3" {
                continue; // local_python says it
            }
            let local = format!("{dir}/{name}");
            let system = ["/usr/bin", "/usr/sbin"]
                .iter()
                .map(|d| format!("{d}/{name}"))
                .find(|p| c.exists(p));
            let Some(system) = system else { continue };
            let same = std::fs::canonicalize(c.root.path(&local)).ok()
                == std::fs::canonicalize(c.root.path(&system)).ok();
            if !same {
                out.push(
                    problem(
                        "local_shadow",
                        local.clone(),
                        format!("{local} comes before {system} in PATH."),
                    )
                    .with("important", IMPORTANT_COMMANDS.contains(&name.as_str())),
                );
            }
        }
    }

    if c.real()
        && let Some(text) = command::output("ldconfig", &["-p"], LIMIT).await
    {
        for (local, system) in parse::shadowed_libraries(&text) {
            out.push(
                problem(
                    "local_library",
                    local.clone(),
                    format!("{local} is loaded instead of {system}."),
                )
                .with("system", system),
            );
        }
    }

    if let Some(text) = c.read("/etc/ld.so.preload") {
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        if !lines.is_empty() {
            let package = match c.real() {
                true => owner(lines[0]).await,
                false => None,
            };
            out.push(
                problem(
                    "ld_preload",
                    "/etc/ld.so.preload",
                    format!("Every program loads first: {}.", lines.join(", ")),
                )
                .with("package", package.unwrap_or_else(|| "no package".into())),
            );
        }
    }

    for name in c.names("/var/lib/dpkg/alternatives") {
        let link = format!("/etc/alternatives/{name}");
        let Ok(target) = std::fs::read_link(c.root.path(&link)) else {
            continue;
        };
        let target = target.to_string_lossy().into_owned();
        if !target.starts_with("/usr/share/man") && !c.exists(&target) {
            out.push(
                problem(
                    "alternative_broken",
                    name.clone(),
                    format!("{link} points to {target}, which does not exist."),
                )
                .with("target", target),
            );
        }
    }
    out
}

/// NetworkManager, DNS, and `/etc/hosts`.
async fn network(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    let nm = "NetworkManager.service";
    if c.desktop && c.installed("network-manager") && !networkd_on(c) {
        let masked = c.masked(nm);
        let enabled = command::output_any("systemctl", &["is-enabled", nm], LIMIT)
            .await
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        let active = command::output_any("systemctl", &["is-active", nm], LIMIT)
            .await
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if masked
            || (enabled == "disabled")
            || (!active.is_empty() && active != "active" && active != "activating")
        {
            let state = if masked {
                "masked".to_owned()
            } else {
                format!("{enabled}, {active}")
            };
            out.push(
                problem("nm_off", nm, format!("NetworkManager is {state}.")).with("masked", masked),
            );
        }
    }

    let resolv = "/etc/resolv.conf";
    let resolved = c.unit_installed("systemd-resolved.service")
        && command::output_any(
            "systemctl",
            &["is-active", "systemd-resolved.service"],
            LIMIT,
        )
        .await
        .is_some_and(|s| s.trim() == "active");
    let broken = if c.is_link(resolv) && !c.exists(resolv) {
        let to = std::fs::read_link(c.root.path(resolv))
            .map(|t| t.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some(format!(
            "/etc/resolv.conf points to {to}, which does not exist."
        ))
    } else {
        match c.read(resolv) {
            Some(t) if !t.lines().any(|l| l.trim_start().starts_with("nameserver")) => {
                Some("/etc/resolv.conf has no nameserver line.".to_owned())
            }
            None if c.exists("/etc") && !c.is_link(resolv) => {
                Some("/etc/resolv.conf is missing.".to_owned())
            }
            _ => None,
        }
    };
    if let Some(why) = broken {
        out.push(problem("dns_broken", resolv, why).with("resolved", resolved));
    }

    let hostname = c
        .read("/proc/sys/kernel/hostname")
        .map(|h| h.trim().to_owned())
        .unwrap_or_default();
    if !hostname.is_empty()
        && let Some(hosts) = c.read("/etc/hosts")
    {
        let (name, localhost) = parse::hosts_names(&hosts, &hostname);
        let resolves = name
            || (c.real()
                && command::output("getent", &["hosts", &hostname], LIMIT)
                    .await
                    .is_some());
        if !localhost || !resolves {
            let missing = match (localhost, resolves) {
                (false, false) => format!("localhost and {hostname}"),
                (false, true) => "localhost".to_owned(),
                _ => hostname.clone(),
            };
            out.push(
                problem(
                    "hosts_name",
                    hostname.clone(),
                    format!("/etc/hosts has no line for {missing}."),
                )
                .with("localhost", localhost),
            );
        }
    }
    out
}

/// The release's support end.
fn versions(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    let Some(csv) = c.read("/usr/share/distro-info/ubuntu.csv") else {
        return out;
    };
    let releases = parse::releases(&csv);
    let today = c.now_ms.div_euclid(86_400_000);
    let Some(this) = releases.iter().find(|r| r.series == c.codename) else {
        return out;
    };
    let Some(eol) = this.eol else { return out };
    let days_left = eol - today;
    if days_left > 90 {
        return out;
    }
    let lts = this.version.contains("LTS");
    let next = releases
        .iter()
        .filter(|r| r.released.is_some_and(|d| d <= today) && r.eol.is_some_and(|e| e > today))
        .filter(|r| r.released > this.released)
        .find(|r| !lts || r.version.contains("LTS"))
        .map(|r| format!("Ubuntu {}", r.version))
        .unwrap_or_else(|| "a newer release".into());
    let when = if days_left < 0 {
        format!(
            "Standard support for Ubuntu {} ended {} days ago.",
            this.version, -days_left
        )
    } else {
        format!(
            "Standard support for Ubuntu {} ends in {days_left} days.",
            this.version
        )
    };
    out.push(
        problem(
            "release_eol",
            this.version.clone(),
            format!("{when} Upgrade to {next}."),
        )
        .with("days_left", days_left)
        .with("next", next),
    );
    out
}

/// snapd stopped with snaps installed, missing base snaps, failing snap changes, and Flatpak
/// runtimes.
async fn snaps_and_flatpaks(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    let snaps: Vec<String> = c
        .names("/snap")
        .into_iter()
        .filter(|n| n != "bin" && n != "README")
        .filter(|n| c.exists(&format!("/snap/{n}/current/meta/snap.yaml")))
        .collect();
    let apps: Vec<(String, String)> = snaps
        .iter()
        .filter_map(|n| {
            let (kind, base) =
                parse::snap_meta(&c.read(&format!("/snap/{n}/current/meta/snap.yaml"))?);
            (kind == "app").then(|| (n.clone(), base))
        })
        .collect();
    if !apps.is_empty() {
        let names: Vec<&str> = apps.iter().map(|(n, _)| n.as_str()).take(3).collect();
        let why = if !c.pkgs.is_empty() && !c.installed("snapd") {
            Some((format!("snapd was removed{}", c.when("snapd")), false, true))
        } else if c.masked("snapd.socket") || c.masked("snapd.service") {
            Some(("snapd is masked".to_owned(), true, false))
        } else {
            let socket =
                command::output_any("systemctl", &["is-enabled", "snapd.socket"], LIMIT).await;
            let service =
                command::output_any("systemctl", &["is-enabled", "snapd.service"], LIMIT).await;
            let on = |s: &Option<String>| s.as_deref().is_some_and(|s| s.trim() == "enabled");
            (socket.is_some() && service.is_some() && !on(&socket) && !on(&service)).then(|| {
                (
                    "snapd.socket and snapd.service are turned off".to_owned(),
                    false,
                    false,
                )
            })
        };
        if let Some((why, masked, removed)) = why {
            out.push(
                problem(
                    "snapd_off",
                    "snapd",
                    format!(
                        "{why}, while snap apps are installed ({}).",
                        names.join(", ")
                    ),
                )
                .with("masked", masked)
                .with("removed", removed),
            );
        }
        for (name, base) in &apps {
            if base != "none" && !c.exists(&format!("/snap/{base}/current")) {
                out.push(
                    problem(
                        "snap_base_missing",
                        name.clone(),
                        format!("{name} needs the base snap {base}, which is not installed."),
                    )
                    .with("base", base.clone()),
                );
            }
        }
        if c.installed("snapd")
            && let Some(text) = command::output("snap", &["changes", "--abs-time"], LIMIT).await
        {
            for (summary, n) in parse::snap_failures(&text, c.now_ms - 86_400_000) {
                out.push(
                    problem(
                        "snap_failing",
                        summary.clone(),
                        format!("\"{summary}\" failed {n} times in the last day."),
                    )
                    .with("times", n),
                );
            }
        }
    }

    if c.installed("flatpak")
        && let (Some(apps), Some(runtimes)) = (
            command::output(
                "flatpak",
                &[
                    "list",
                    "--app",
                    "--columns=application,runtime,installation",
                ],
                LIMIT,
            )
            .await,
            command::output(
                "flatpak",
                &[
                    "list",
                    "--runtime",
                    "--columns=application,arch,branch,installation",
                ],
                LIMIT,
            )
            .await,
        )
    {
        for (app, runtime, installation) in parse::flatpak_missing(&apps, &runtimes) {
            out.push(
                problem(
                    "flatpak_runtime",
                    runtime.clone(),
                    format!("{app} needs {runtime}, which is not installed."),
                )
                .with("system", installation != "user")
                .with("app", app),
            );
        }
    }
    out
}

/// The helper's daily admin reads (`/run/deecure/admin-health.json`): sudoers, admin accounts,
/// netplan, and the boot menu.
fn admin_reads(c: &Ctx<'_>) -> Vec<Problem> {
    let Some(text) = c.read(super::health::ADMIN_HEALTH) else {
        return Vec::new();
    };
    admin_problems(&text, c.now_ms)
}

/// Problems in the admin health file, when it is fresh.
pub fn admin_problems(text: &str, now_ms: i64) -> Vec<Problem> {
    let mut out = Vec::new();
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return out;
    };
    let time = v.get("time").and_then(Value::as_i64).unwrap_or(0);
    if now_ms - time > super::health::ADMIN_HEALTH_MAX_AGE_MS || time > now_ms + 3_600_000 {
        return out;
    }
    if let Some(errors) = v.pointer("/sudoers/errors").and_then(Value::as_array)
        && let Some(first) = errors.first().and_then(Value::as_str)
    {
        let file = first
            .split(|c: char| c.is_whitespace() || c == ':')
            .find(|w| w.starts_with("/etc/sudoers"))
            .unwrap_or("/etc/sudoers")
            .to_owned();
        out.push(
            problem("sudoers", file.clone(), format!("visudo -c: {first}"))
                .with("fixable", file.starts_with("/etc/sudoers.d/")),
        );
    }
    if let (Some(0), Some(true)) = (
        v.pointer("/admins/with_password").and_then(Value::as_u64),
        v.pointer("/admins/root_locked").and_then(Value::as_bool),
    ) {
        out.push(problem(
            "no_admin",
            "sudo",
            "No account in the sudo group has a password, and root is locked.",
        ));
    }
    if let Some(err) = v.get("netplan_error").and_then(Value::as_str) {
        out.push(problem(
            "netplan",
            "/etc/netplan",
            format!("netplan: {err}"),
        ));
    }
    if let Some(missing) = v.get("grub_missing").and_then(Value::as_array)
        && !missing.is_empty()
    {
        let list: Vec<&str> = missing.iter().filter_map(Value::as_str).collect();
        out.push(problem(
            "grub_missing",
            "/boot/grub/grub.cfg",
            format!(
                "The boot menu names files that are not in /boot: {}.",
                list.join(", ")
            ),
        ));
    }
    out
}

/// Changed files in core packages (`dpkg --verify`), once a day.
async fn verify(c: &Ctx<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    if !c.real() {
        return out;
    }
    for name in VERIFIED.iter().filter(|p| c.installed(p)) {
        let Some(text) =
            command::output_any("dpkg", &["--verify", name], Duration::from_secs(60)).await
        else {
            continue;
        };
        let files = parse::verify_changed(&text);
        if !files.is_empty() {
            out.push(
                problem(
                    "core_changed",
                    *name,
                    format!(
                        "{} files of {name} differ from the package: {}.",
                        files.len(),
                        files.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                    ),
                )
                .with("files", files.len()),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::test_support::fixture_root;

    fn ctx<'a>(root: &'a SystemRoot, status: &str, log: &str) -> Ctx<'a> {
        Ctx {
            root,
            now_ms: 1_800_000_000_000,
            pkgs: parse::dpkg_status(status),
            removed: parse::removed_in_logs(&[log.to_owned()]),
            codename: "noble".into(),
            version_id: "24.04".into(),
            desktop: true,
            me: None,
        }
    }

    /// The first result after start never waits for these checks; a fix waits for a fresh run.
    #[tokio::test]
    async fn runs_on_its_own_and_waits_only_after_a_fix() {
        let root = fixture_root("integrity-background", &[("/etc/group", "sudo:x:27:\n")]);
        let mut checks = Integrity::default();
        let short = Duration::from_millis(50);
        let integrity_snapshot = |r: Option<io::Result<Sample>>| {
            let sample = r.expect("an answer").expect("no error");
            sample.snapshots.len() == 1 && sample.snapshots[0].kind == SnapshotKind::Integrity
        };

        // Nothing runs yet, so there is nothing to wait for.
        assert!(tokio::time::timeout(short, checks.ready()).await.is_err());

        // At start a run is due: it starts, and the call gives no answer instead of waiting.
        let start = Timestamp(1_800_000_000_000);
        assert!(checks.collect(&root, start, false).await.is_none());
        tokio::time::timeout(Duration::from_secs(30), checks.ready())
            .await
            .expect("the run ends");
        assert!(integrity_snapshot(
            checks.collect(&root, start, false).await
        ));
        assert!(checks.verified.is_some(), "the daily verify result is kept");

        // Not due a minute later: no new run.
        let minute = Timestamp(start.as_millis() + 60_000);
        assert!(checks.collect(&root, minute, false).await.is_none());
        assert!(tokio::time::timeout(short, checks.ready()).await.is_err());

        // Right after a fix, a fresh run starts and the call waits for its answer.
        assert!(integrity_snapshot(
            checks.collect(&root, minute, true).await
        ));
        assert!(checks.running.is_none() && checks.verified.is_some());
    }

    #[test]
    fn python_removed_or_swapped() {
        let root = fixture_root("integrity-python", &[]);
        let c = ctx(
            &root,
            "Package: python3\nStatus: deinstall ok config-files\n",
            "",
        );
        let p = python(&c, None, None, false);
        assert_eq!(
            (p[0].check, p[0].subject.as_str()),
            ("python_missing", "python3")
        );

        let c = ctx(&root, "Package: other\nStatus: install ok installed\n", "");
        assert!(
            python(&c, None, None, false).is_empty(),
            "never installed is a choice"
        );

        let ok =
            "Package: python3\nStatus: install ok installed\nDepends: python3.12 (>= 3.12.3-0~)\n";
        let c = ctx(&root, ok, "");
        let link = PathBuf::from("/usr/bin/python3.10");
        let p = python(&c, Some(&link), Some("python3.10-minimal"), true);
        assert_eq!(p[0].check, "python_swapped");
        assert_eq!(p[0].fields["expected"], "python3.12");
        let right = PathBuf::from("/usr/bin/python3.12");
        assert!(python(&c, Some(&right), Some("python3.12-minimal"), true).is_empty());
        assert_eq!(python(&c, None, None, true)[0].subject, "python3-minimal");
        assert_eq!(
            python(&c, Some(&right), None, true)[0].check,
            "python_swapped"
        );
    }

    #[test]
    fn admin_file_problems() {
        let now = 1_800_000_000_000_i64;
        let text = serde_json::json!({
            "time": now - 1000,
            "sudoers": {"errors": ["/etc/sudoers.d/bad:3:7: syntax error"]},
            "admins": {"with_password": 0, "root_locked": true},
            "netplan_error": "/etc/netplan/01.yaml:4:3: Invalid YAML",
            "grub_missing": ["/boot/vmlinuz-6.8.0-1-generic"],
        })
        .to_string();
        let p = admin_problems(&text, now);
        let checks: Vec<&str> = p.iter().map(|x| x.check).collect();
        assert_eq!(checks, ["sudoers", "no_admin", "netplan", "grub_missing"]);
        assert_eq!(p[0].subject, "/etc/sudoers.d/bad");
        assert_eq!(p[0].fields["fixable"], true);
        assert!(
            admin_problems(&text, now + 4 * 86_400_000).is_empty(),
            "too old"
        );
    }

    #[tokio::test]
    async fn files_in_a_fixture_root() {
        let root = fixture_root(
            "integrity-files",
            &[
                ("/etc/environment", "export PATH=\"/usr/bin\"\n"),
                ("/etc/hosts", "127.0.0.1 localhost\n"),
                ("/proc/sys/kernel/hostname", "box\n"),
                ("/etc/resolv.conf", "# nothing\n"),
                ("/boot/vmlinuz-6.8.0-40-generic", ""),
                ("/boot/vmlinuz-6.8.0-47-generic", ""),
                ("/boot/initrd.img-6.8.0-40-generic", ""),
                (
                    "/usr/share/distro-info/ubuntu.csv",
                    "version,codename,series,created,release,eol\n24.04 LTS,Noble,noble,2023-10-26,2024-04-25,2027-01-01\n26.04 LTS,R,resolute,2025-10-26,2026-04-23,2031-05-31\n",
                ),
                (
                    "/snap/firefox/current/meta/snap.yaml",
                    "name: firefox\nbase: core24\n",
                ),
            ],
        );
        let c = ctx(&root, "Package: bash\nStatus: install ok installed\n", "");
        let sign = sign_in(&c).await;
        assert!(sign.iter().any(|p| p.check == "environment_file"));
        let net = network(&c).await;
        assert!(net.iter().any(|p| p.check == "dns_broken"));
        assert!(
            net.iter()
                .any(|p| p.check == "hosts_name" && p.subject == "box")
        );
        let b = boot(&c).await;
        let initrd: Vec<&Problem> = b.iter().filter(|p| p.check == "initrd_missing").collect();
        assert_eq!(initrd.len(), 1);
        assert_eq!(initrd[0].fields["newest"], true);
        let v = versions(&c);
        assert_eq!(v[0].check, "release_eol");
        assert_eq!(v[0].fields["next"], "Ubuntu 26.04 LTS");
        let s = snaps_and_flatpaks(&c).await;
        assert!(
            s.iter()
                .any(|p| p.check == "snapd_off" && p.fields["removed"] == true)
        );
        assert!(
            s.iter()
                .any(|p| p.check == "snap_base_missing" && p.fields["base"] == "core24")
        );
    }
}
