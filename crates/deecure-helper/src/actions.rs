// SPDX-License-Identifier: Apache-2.0

//! What each admin action runs, after checking its inputs. Pure: the live system is
//! asked through [`Probe`], so every check is tested without root.
//!
//! Review rules (docs/02-architecture/security-model.md): no shell, fixed programs with
//! fixed arguments, every input checked against a strict pattern and the live system.

use deecure_core::fix::{BASE_SNAPS, Call, DockerStart, RESTORABLE_PACKAGES, UNMASKABLE_UNITS};

/// One program to run, with its arguments. Never a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// An absolute path.
    pub program: &'static str,
    /// Its arguments, each one checked before it gets here.
    pub args: Vec<String>,
}

fn cmd(program: &'static str, args: &[&str]) -> Command {
    Command {
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

/// What the helper may ask the live system before acting.
pub trait Probe {
    /// `systemctl show -p LoadState --value <unit>` is `loaded`.
    fn unit_loaded(&self, unit: &str) -> bool;
    /// The dpkg state of a package: `ii` installed, `rc` only settings left; `None` if unknown.
    fn package_state(&self, name: &str) -> Option<String>;
    /// `(name, revision)` of old snap revisions: disabled ones of a snap that has a revision
    /// in use ([`deecure_core::cleanup::old_snap_revisions`]).
    fn disabled_snaps(&self) -> Vec<(String, String)>;
    /// The running kernel release.
    fn running_kernel(&self) -> String;
    /// Installed kernel versions, newest first.
    fn installed_kernels(&self) -> Vec<String>;
    /// True when the program exists (such as `/usr/sbin/ufw`).
    fn has(&self, program: &str) -> bool;
    /// Driver packages `ubuntu-drivers list` offers for this computer.
    fn offered_drivers(&self) -> Vec<String> {
        Vec::new()
    }
    /// The packages `apt-get autoremove` would remove now (a dry run).
    fn autoremove_list(&self) -> Vec<String> {
        Vec::new()
    }
    /// The `Priority` of a package in this release's lists (`apt-cache show`), if known.
    fn package_priority(&self, _package: &str) -> Option<String> {
        None
    }
    /// The packages `apt-get -f install` would remove now (a dry run).
    fn fix_broken_removals(&self) -> Vec<String> {
        Vec::new()
    }
    /// Why purging a removed package is not safe, or `None`
    /// ([`deecure_core::cleanup::purge_risk`] on its removal script).
    fn purge_risk(&self, _package: &str) -> Option<String> {
        None
    }
}

const APT: &str = "/usr/bin/apt-get";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
const SNAP: &str = "/usr/bin/snap";
const FLATPAK: &str = "/usr/bin/flatpak";
const DPKG: &str = "/usr/bin/dpkg";
const DKMS: &str = "/usr/sbin/dkms";
const APT_MARK: &str = "/usr/bin/apt-mark";
const UPDATE_INITRAMFS: &str = "/usr/sbin/update-initramfs";
const UPDATE_GRUB: &str = "/usr/sbin/update-grub";
const UPDATE_ALTERNATIVES: &str = "/usr/bin/update-alternatives";
/// Hardware video-decoding drivers Optimize may install (docs/01-product/optimize-catalog.md).
pub const VIDEO_DRIVERS: [&str; 4] = [
    "intel-media-va-driver",
    "intel-media-va-driver-non-free",
    "i965-va-driver",
    "mesa-va-drivers",
];

fn is_unit(s: &str) -> bool {
    s.len() <= 200
        && s.ends_with(".service")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "@._:-".contains(c))
        && !s.starts_with('-')
}

/// Debian package names: lowercase letters, digits, `+ - .`, at least two characters.
pub fn is_package(s: &str) -> bool {
    deecure_core::fix::is_package_name(s)
}

fn is_snap(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_kernel(s: &str) -> bool {
    // 6.8.0-41-generic
    let mut parts = s.splitn(3, '-');
    let (Some(v), Some(abi), Some(flavor)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    v.split('.').count() == 3
        && v.split('.')
            .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        && !abi.is_empty()
        && abi.chars().all(|c| c.is_ascii_digit())
        && !flavor.is_empty()
        && flavor
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

const MAX_PACKAGES: usize = 500;

/// apt options for every change: a package that asks "keep your settings file or take the new
/// one?" keeps the user's file (nobody can answer the question here, so it would stop half way).
const APT_KEEP_CONFIG: [&str; 4] = [
    "-o",
    "Dpkg::Options::=--force-confdef",
    "-o",
    "Dpkg::Options::=--force-confold",
];

/// Packages that sign-in, the desktop, the network, or admin rights need. A clean-up that would
/// remove one of them is refused: `apt-get autoremove` removes the whole desktop after its
/// meta package was removed by mistake.
const PROTECTED_PACKAGES: &[&str] = &[
    "ubuntu-desktop",
    "ubuntu-desktop-minimal",
    "ubuntu-minimal",
    "ubuntu-standard",
    "gnome-shell",
    "gnome-session",
    "gdm3",
    "lightdm",
    "sddm",
    "xwayland",
    "xserver-xorg-core",
    "network-manager",
    "wpasupplicant",
    "systemd",
    "systemd-resolved",
    "sudo",
    "polkitd",
    "policykit-1",
    "dbus",
    "openssh-server",
    "grub-efi-amd64-signed",
    "grub-pc",
    "shim-signed",
];

/// Units that must never be turned off from DeeCure: sign-in, the session, the network, DNS.
const ESSENTIAL_UNITS: &[&str] = &[
    "dbus.service",
    "dbus-broker.service",
    "systemd-logind.service",
    "systemd-journald.service",
    "systemd-udevd.service",
    "systemd-resolved.service",
    "systemd-networkd.service",
    "display-manager.service",
    "gdm.service",
    "gdm3.service",
    "lightdm.service",
    "sddm.service",
    "accounts-daemon.service",
    "polkit.service",
    "NetworkManager.service",
    "wpa_supplicant.service",
    "ssh.service",
    "sshd.service",
    "udisks2.service",
];

/// Units whose restart ends the user's session (unsaved work is lost) or the system's own
/// plumbing. A failed one of them needs a restart of the computer, not of the unit.
const NEVER_RESTART: &[&str] = &[
    "dbus.service",
    "dbus-broker.service",
    "systemd-logind.service",
    "display-manager.service",
    "gdm.service",
    "gdm3.service",
    "lightdm.service",
    "sddm.service",
    "polkit.service",
];

/// Per-user and console units are never switched off or restarted from here.
fn session_unit(unit: &str) -> bool {
    unit.starts_with("user@") || unit.starts_with("user-runtime-dir@") || unit.starts_with("getty@")
}

/// `apt-get -y <keep config> <args>`.
fn apt(args: &[&str], packages: &[String]) -> Command {
    let mut all: Vec<String> = vec!["-y".to_owned()];
    all.extend(APT_KEEP_CONFIG.iter().map(|a| (*a).to_owned()));
    all.extend(args.iter().map(|a| (*a).to_owned()));
    all.extend(packages.iter().cloned());
    Command {
        program: APT,
        args: all,
    }
}

/// Checks a call and returns the commands that carry it out, in order.
pub fn prepare(call: &Call, sys: &dyn Probe) -> Result<Vec<Command>, String> {
    match call {
        Call::CleanAptCache => Ok(vec![cmd(APT, &["clean"])]),
        Call::Autoremove => {
            let running = sys.running_kernel();
            let kept: Vec<String> = sys
                .autoremove_list()
                .into_iter()
                .filter(|p| {
                    PROTECTED_PACKAGES.contains(&p.as_str())
                        || (!running.is_empty() && p.ends_with(&running))
                })
                .collect();
            if !kept.is_empty() {
                return Err(format!(
                    "this would remove {}, which the system needs; DeeCure does not run it. Reinstall the package that pulled them in (such as ubuntu-desktop) first",
                    kept.join(", ")
                ));
            }
            Ok(vec![apt(&["autoremove"], &[])])
        }
        Call::VacuumJournal { keep_mb } => {
            if !(50..=10_000).contains(keep_mb) {
                return Err("keep between 50 and 10000 MB of logs".into());
            }
            Ok(vec![Command {
                program: "/usr/bin/journalctl",
                args: vec![format!("--vacuum-size={keep_mb}M")],
            }])
        }
        Call::RemoveSnapRevision { name, revision } => {
            if !is_snap(name)
                || revision.is_empty()
                || !revision
                    .trim_start_matches('x')
                    .chars()
                    .all(|c| c.is_ascii_digit())
            {
                return Err("not a snap name and revision".into());
            }
            if !sys
                .disabled_snaps()
                .iter()
                .any(|(n, r)| n == name && r == revision)
            {
                return Err(format!(
                    "{name} revision {revision} is not a disabled revision"
                ));
            }
            Ok(vec![Command {
                program: "/usr/bin/snap",
                args: vec![
                    "remove".into(),
                    name.clone(),
                    format!("--revision={revision}"),
                ],
            }])
        }
        Call::PurgeResidual { packages } => {
            check_packages(packages, sys, "rc", "has no leftover settings")?;
            // A purge still runs the removal script: refuse one that deletes data or turns
            // off a unit an installed package uses (docker.io after docker-ce, for example).
            if let Some((p, why)) = packages
                .iter()
                .find_map(|p| sys.purge_risk(p).map(|why| (p, why)))
            {
                return Err(format!("DeeCure does not purge {p}: {why}"));
            }
            Ok(vec![apt(&["purge", "--"], packages)])
        }
        Call::UpgradePackages { packages } => {
            check_packages(packages, sys, "ii", "is not installed")?;
            // --no-remove: an upgrade that would remove another package stops instead.
            Ok(vec![apt(
                &["--no-remove", "install", "--only-upgrade", "--"],
                packages,
            )])
        }
        Call::SetFirewall { on } => {
            if !sys.has("/usr/sbin/ufw") {
                return Err("ufw is not installed".into());
            }
            if !*on {
                return Ok(vec![cmd("/usr/sbin/ufw", &["disable"])]);
            }
            // Someone signed in over SSH keeps the connection: the firewall lets SSH in first.
            let mut steps = Vec::new();
            if sys.has("/usr/sbin/sshd")
                && (sys.unit_loaded("ssh.service") || sys.unit_loaded("ssh.socket"))
            {
                steps.push(cmd("/usr/sbin/ufw", &["allow", "OpenSSH"]));
            }
            steps.push(cmd("/usr/sbin/ufw", &["--force", "enable"]));
            Ok(steps)
        }
        Call::RestartService { unit } => {
            check_unit(unit, sys)?;
            if NEVER_RESTART.contains(&unit.as_str()) || session_unit(unit) {
                return Err(format!(
                    "restarting {unit} would end your session; restart the computer instead"
                ));
            }
            Ok(vec![Command {
                program: SYSTEMCTL,
                args: vec!["restart".into(), "--".into(), unit.clone()],
            }])
        }
        Call::SetServiceEnabled { unit, enabled } => {
            // Timers too (such as fstrim.timer); restarting stays for services only.
            if is_timer(unit) {
                if !sys.unit_loaded(unit) {
                    return Err(format!("{unit} does not exist"));
                }
            } else {
                check_unit(unit, sys)?;
            }
            // Never switch off what the system needs to start, to sign in, or to get online.
            if !enabled && (ESSENTIAL_UNITS.contains(&unit.as_str()) || session_unit(unit)) {
                return Err(format!(
                    "{unit} is essential and cannot be turned off from DeeCure"
                ));
            }
            let verb = if *enabled { "enable" } else { "disable" };
            Ok(vec![Command {
                program: SYSTEMCTL,
                args: vec![verb.into(), "--now".into(), "--".into(), unit.clone()],
            }])
        }
        Call::SetDocker { running, start, .. } => {
            if !sys.unit_loaded("docker.service") {
                return Err("Docker's service is not on this computer".into());
            }
            let socket = sys.unit_loaded("docker.socket");
            // The socket too: left on, the next `docker` command would start Docker again.
            let units: &[&str] = if socket {
                &["docker.socket", "docker.service"]
            } else {
                &["docker.service"]
            };
            let systemctl = |verb: &str, units: &[&str]| Command {
                program: SYSTEMCTL,
                args: [verb, "--"]
                    .iter()
                    .chain(units)
                    .map(|a| (*a).to_owned())
                    .collect(),
            };
            // Any start mode goes with either running state: an undo may need "at boot" but
            // stopped, or "never" but running.
            let mut steps = Vec::new();
            match start {
                Some(DockerStart::OnUse) if !socket => {
                    return Err("Docker has no socket unit, so it cannot start when used".into());
                }
                Some(DockerStart::AtBoot) => steps.push(systemctl("enable", units)),
                Some(DockerStart::Off) => steps.push(systemctl("disable", units)),
                Some(DockerStart::OnUse) => {
                    steps.push(systemctl("disable", &["docker.service"]));
                    steps.push(systemctl("enable", &["docker.socket"]));
                }
                None => {}
            }
            steps.push(systemctl(if *running { "start" } else { "stop" }, units));
            Ok(steps)
        }
        Call::RemoveKernels { versions } => {
            if versions.is_empty() || versions.len() > 20 || !versions.iter().all(|v| is_kernel(v))
            {
                return Err("not a list of kernel versions".into());
            }
            let running = sys.running_kernel();
            let installed = sys.installed_kernels();
            let newest = installed.first().cloned().unwrap_or_default();
            for v in versions {
                if *v == running || *v == newest {
                    return Err(format!("{v} is the running or newest kernel and is kept"));
                }
                if !installed.contains(v) {
                    return Err(format!("{v} is not installed"));
                }
            }
            if installed.len().saturating_sub(versions.len()) < 2 {
                return Err("at least two kernels are always kept".into());
            }
            let mut args = vec!["-y".to_owned()];
            args.extend(APT_KEEP_CONFIG.iter().map(|a| (*a).to_owned()));
            args.extend(["purge".to_owned(), "--".to_owned()]);
            for v in versions {
                for prefix in [
                    "linux-image",
                    "linux-image-unsigned",
                    "linux-modules",
                    "linux-modules-extra",
                    "linux-headers",
                ] {
                    let pkg = format!("{prefix}-{v}");
                    if sys.package_state(&pkg).as_deref() == Some("ii") {
                        args.push(pkg);
                    }
                }
            }
            Ok(vec![Command { program: APT, args }])
        }
        Call::SetBatteryAction { action, percent } => {
            if !["PowerOff", "Hibernate", "HybridSleep"].contains(&action.as_str())
                || !(1..=20).contains(percent)
            {
                return Err(
                    "the action must be PowerOff, Hibernate, or HybridSleep, at 1-20%".into(),
                );
            }
            // The file itself is edited by the helper, not by a program; then UPower reloads it.
            Ok(vec![cmd(SYSTEMCTL, &["try-restart", "upower.service"])])
        }
        Call::SetSnapRetain { keep } => {
            if !(2..=20).contains(keep) {
                return Err("snap keeps 2 to 20 versions".into());
            }
            if !sys.has(SNAP) {
                return Err("snapd is not installed".into());
            }
            Ok(vec![Command {
                program: SNAP,
                args: vec![
                    "set".into(),
                    "system".into(),
                    format!("refresh.retain={keep}"),
                ],
            }])
        }
        Call::RemoveUnusedFlatpaks { system: true } => {
            if !sys.has(FLATPAK) {
                return Err("Flatpak is not installed".into());
            }
            Ok(vec![cmd(
                FLATPAK,
                &[
                    "uninstall",
                    "--unused",
                    "--system",
                    "-y",
                    "--noninteractive",
                ],
            )])
        }
        // Keeps the old settings file when a package asks, as apt does by default.
        Call::FinishPackageSetup => Ok(vec![cmd(
            DPKG,
            &["--force-confdef", "--force-confold", "--configure", "-a"],
        )]),
        Call::InstallPackages { packages } => {
            if packages.is_empty() || packages.len() > 5 {
                return Err("one to five packages".into());
            }
            let offered = sys.offered_drivers();
            for p in packages {
                if !is_package(p) || !(VIDEO_DRIVERS.contains(&p.as_str()) || offered.contains(p)) {
                    return Err(format!(
                        "{p} is not a video driver or a driver ubuntu-drivers offers here"
                    ));
                }
            }
            Ok(vec![apt(&["--no-remove", "install", "--"], packages)])
        }
        Call::RebuildDkms { kernel } => {
            if !is_kernel(kernel) || !sys.installed_kernels().contains(kernel) {
                return Err(format!("{kernel} is not an installed kernel"));
            }
            if !sys.has(DKMS) {
                return Err("DKMS is not installed".into());
            }
            Ok(vec![cmd(DKMS, &["autoinstall", "-k", kernel])])
        }
        Call::RestorePackages { packages } => {
            if packages.is_empty() || packages.len() > 5 {
                return Err("one to five packages".into());
            }
            for p in packages {
                let core = RESTORABLE_PACKAGES.contains(&p.as_str());
                if !is_package(p)
                    || !(core || sys.package_priority(p).as_deref() == Some("required"))
                {
                    return Err(format!(
                        "{p} is not a core package or a required package of this release"
                    ));
                }
            }
            Ok(vec![apt(
                &["--no-remove", "install", "--reinstall", "--"],
                packages,
            )])
        }
        Call::FixBrokenDependencies => {
            let removals = sys.fix_broken_removals();
            if let Some(p) = removals.iter().find(|p| {
                PROTECTED_PACKAGES.contains(&p.as_str())
                    || RESTORABLE_PACKAGES.contains(&p.as_str())
            }) {
                return Err(format!(
                    "this would remove {p}, which the system needs; DeeCure does not run it"
                ));
            }
            Ok(vec![apt(&["-f", "install"], &[])])
        }
        Call::RefreshPackageLists => Ok(vec![cmd(APT, &["update"])]),
        Call::SetPackageHold { package, held } => {
            if !is_package(package) {
                return Err(format!("{package:?} is not a package name"));
            }
            if !sys
                .package_state(package)
                .is_some_and(|s| s.starts_with('i') || s.starts_with('h'))
            {
                return Err(format!("{package} is not installed"));
            }
            let verb = if *held { "hold" } else { "unhold" };
            Ok(vec![cmd(APT_MARK, &[verb, "--", package])])
        }
        Call::BuildInitramfs { kernel } => {
            if !is_kernel(kernel) || !sys.installed_kernels().contains(kernel) {
                return Err(format!("{kernel} is not an installed kernel"));
            }
            if !sys.has(UPDATE_INITRAMFS) {
                return Err("update-initramfs is not installed".into());
            }
            let mode = if sys.has(&format!("/boot/initrd.img-{kernel}")) {
                "-u"
            } else {
                "-c"
            };
            Ok(vec![cmd(UPDATE_INITRAMFS, &[mode, "-k", kernel])])
        }
        Call::SetDefaultTarget { target } => {
            if !["graphical.target", "multi-user.target"].contains(&target.as_str()) {
                return Err(format!("{target} is not a start-up target DeeCure sets"));
            }
            Ok(vec![cmd(SYSTEMCTL, &["set-default", "--", target])])
        }
        Call::UnmaskUnit { unit } => {
            if !UNMASKABLE_UNITS.contains(&unit.as_str()) {
                return Err(format!("{unit} is not a system part DeeCure unmasks"));
            }
            Ok(vec![cmd(SYSTEMCTL, &["unmask", "--", unit])])
        }
        Call::UpdateGrub => {
            if !sys.has(UPDATE_GRUB) {
                return Err("GRUB is not installed".into());
            }
            Ok(vec![cmd(UPDATE_GRUB, &[])])
        }
        Call::SetAlternativeAuto { name } => {
            if !deecure_core::fix::is_plain_file_name(name)
                || !sys.has(&format!("/var/lib/dpkg/alternatives/{name}"))
            {
                return Err(format!("{name} is not a system link"));
            }
            Ok(vec![cmd(UPDATE_ALTERNATIVES, &["--auto", name])])
        }
        Call::InstallSnap { name } => {
            if !BASE_SNAPS.contains(&name.as_str()) {
                return Err(format!("{name} is not a base snap DeeCure installs"));
            }
            if !sys.has(SNAP) {
                return Err("snapd is not installed".into());
            }
            Ok(vec![cmd(SNAP, &["install", name])])
        }
        Call::InstallFlatpakRuntime {
            runtime,
            system: true,
        } => {
            if !deecure_core::fix::is_flatpak_ref(runtime) {
                return Err(format!("{runtime:?} is not a Flatpak runtime"));
            }
            if !sys.has(FLATPAK) {
                return Err("Flatpak is not installed".into());
            }
            Ok(vec![cmd(
                FLATPAK,
                &[
                    "install",
                    "--system",
                    "-y",
                    "--noninteractive",
                    "--",
                    runtime,
                ],
            )])
        }
        other => Err(format!("{other:?} is not an admin action")),
    }
}

/// A timer unit name, such as `fstrim.timer`: same characters as a service.
fn is_timer(s: &str) -> bool {
    s.strip_suffix(".timer")
        .is_some_and(|base| is_unit(&format!("{base}.service")))
}

fn check_unit(unit: &str, sys: &dyn Probe) -> Result<(), String> {
    if !is_unit(unit) {
        return Err("not a service name".into());
    }
    if !sys.unit_loaded(unit) {
        return Err(format!("{unit} does not exist"));
    }
    Ok(())
}

fn check_packages(
    packages: &[String],
    sys: &dyn Probe,
    state: &str,
    problem: &str,
) -> Result<(), String> {
    if packages.is_empty() || packages.len() > MAX_PACKAGES {
        return Err("give between 1 and 500 packages".into());
    }
    for p in packages {
        if !is_package(p) {
            return Err(format!("{p:?} is not a package name"));
        }
        if sys.package_state(p).as_deref() != Some(state) {
            return Err(format!("{p} {problem}"));
        }
    }
    Ok(())
}

/// Sets `CriticalPowerAction` and `PercentageAction` in UPower.conf text, keeping every
/// other line. Returns the new text and the old values (for undo).
pub fn edit_upower(
    text: &str,
    action: &str,
    percent: u32,
) -> (String, Option<String>, Option<u32>) {
    let mut old_action = None;
    let mut old_percent = None;
    let mut seen = (false, false);
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if let Some(v) = l.trim().strip_prefix("CriticalPowerAction=") {
                old_action = Some(v.trim().to_owned());
                seen.0 = true;
                format!("CriticalPowerAction={action}")
            } else if let Some(v) = l.trim().strip_prefix("PercentageAction=") {
                old_percent = v.trim().parse().ok();
                seen.1 = true;
                format!("PercentageAction={percent}")
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !seen.0 || !seen.1 {
        if !out.iter().any(|l| l.trim() == "[UPower]") {
            out.push("[UPower]".into());
        }
        if !seen.1 {
            out.push(format!("PercentageAction={percent}"));
        }
        if !seen.0 {
            out.push(format!("CriticalPowerAction={action}"));
        }
    }
    (out.join("\n") + "\n", old_action, old_percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl Probe for Fake {
        fn unit_loaded(&self, unit: &str) -> bool {
            [
                "cups.service",
                "dbus.service",
                "bluetooth.service",
                "fstrim.timer",
                "docker.service",
                "docker.socket",
            ]
            .contains(&unit)
        }
        fn package_state(&self, name: &str) -> Option<String> {
            match name {
                "htop" | "linux-image-6.8.0-41-generic" | "linux-modules-6.8.0-41-generic" => {
                    Some("ii".into())
                }
                "oldapp" => Some("rc".into()),
                _ => None,
            }
        }
        fn disabled_snaps(&self) -> Vec<(String, String)> {
            vec![("firefox".into(), "4793".into())]
        }
        fn running_kernel(&self) -> String {
            "6.8.0-47-generic".into()
        }
        fn installed_kernels(&self) -> Vec<String> {
            vec![
                "6.8.0-47-generic".into(),
                "6.8.0-45-generic".into(),
                "6.8.0-41-generic".into(),
            ]
        }
        fn has(&self, _: &str) -> bool {
            true
        }
        fn offered_drivers(&self) -> Vec<String> {
            vec!["nvidia-driver-550".into()]
        }
        fn package_priority(&self, package: &str) -> Option<String> {
            Some(
                if package == "mawk" {
                    "required"
                } else {
                    "optional"
                }
                .into(),
            )
        }
    }

    #[test]
    fn repairs_put_back_only_core_parts() {
        assert_eq!(
            args(Call::RestorePackages {
                packages: vec!["python3".into(), "mawk".into()]
            })
            .unwrap(),
            [
                "/usr/bin/apt-get",
                "-y",
                "-o",
                "Dpkg::Options::=--force-confdef",
                "-o",
                "Dpkg::Options::=--force-confold",
                "--no-remove",
                "install",
                "--reinstall",
                "--",
                "python3",
                "mawk"
            ]
        );
        assert_eq!(
            args(Call::FixBrokenDependencies).unwrap()[6..],
            ["-f", "install"]
        );
        assert_eq!(
            args(Call::RefreshPackageLists).unwrap(),
            ["/usr/bin/apt-get", "update"]
        );
        assert_eq!(
            args(Call::SetPackageHold {
                package: "htop".into(),
                held: false
            })
            .unwrap(),
            ["/usr/bin/apt-mark", "unhold", "--", "htop"]
        );
        assert_eq!(
            args(Call::BuildInitramfs {
                kernel: "6.8.0-45-generic".into()
            })
            .unwrap(),
            ["/usr/sbin/update-initramfs", "-u", "-k", "6.8.0-45-generic"]
        );
        assert_eq!(
            args(Call::SetDefaultTarget {
                target: "graphical.target".into()
            })
            .unwrap(),
            [
                "/usr/bin/systemctl",
                "set-default",
                "--",
                "graphical.target"
            ]
        );
        assert_eq!(
            args(Call::UnmaskUnit {
                unit: "NetworkManager.service".into()
            })
            .unwrap(),
            [
                "/usr/bin/systemctl",
                "unmask",
                "--",
                "NetworkManager.service"
            ]
        );
        assert_eq!(args(Call::UpdateGrub).unwrap(), ["/usr/sbin/update-grub"]);
        assert_eq!(
            args(Call::SetAlternativeAuto {
                name: "editor".into()
            })
            .unwrap(),
            ["/usr/bin/update-alternatives", "--auto", "editor"]
        );
        assert_eq!(
            args(Call::InstallSnap {
                name: "core22".into()
            })
            .unwrap(),
            ["/usr/bin/snap", "install", "core22"]
        );
        for bad in [
            Call::RestorePackages {
                packages: vec!["vim".into()],
            },
            Call::RestorePackages {
                packages: vec!["--force-yes".into()],
            },
            Call::RestorePackages { packages: vec![] },
            Call::SetPackageHold {
                package: "notinstalled".into(),
                held: true,
            },
            Call::BuildInitramfs {
                kernel: "6.8.0-99-generic".into(),
            },
            Call::SetDefaultTarget {
                target: "rescue.target".into(),
            },
            Call::UnmaskUnit {
                unit: "cups.service".into(),
            },
            Call::SetAlternativeAuto {
                name: "../passwd".into(),
            },
            Call::InstallSnap {
                name: "firefox".into(),
            },
            Call::InstallFlatpakRuntime {
                runtime: "--from=x".into(),
                system: true,
            },
            Call::InstallFlatpakRuntime {
                runtime: "org.gnome.Platform/x86_64/46".into(),
                system: false,
            },
        ] {
            assert!(prepare(&bad, &Fake).is_err(), "{bad:?}");
        }
        struct Removes;
        impl Probe for Removes {
            fn unit_loaded(&self, _: &str) -> bool {
                false
            }
            fn package_state(&self, _: &str) -> Option<String> {
                None
            }
            fn disabled_snaps(&self) -> Vec<(String, String)> {
                Vec::new()
            }
            fn running_kernel(&self) -> String {
                String::new()
            }
            fn installed_kernels(&self) -> Vec<String> {
                Vec::new()
            }
            fn has(&self, _: &str) -> bool {
                true
            }
            fn fix_broken_removals(&self) -> Vec<String> {
                vec!["libfoo1".into(), "gdm3".into()]
            }
        }
        assert!(
            prepare(&Call::FixBrokenDependencies, &Removes)
                .unwrap_err()
                .contains("gdm3")
        );
    }

    fn args(call: Call) -> Result<Vec<String>, String> {
        prepare(&call, &Fake).map(|c| {
            c.into_iter()
                .flat_map(|c| std::iter::once(c.program.to_owned()).chain(c.args))
                .collect()
        })
    }

    #[test]
    fn builds_fixed_commands() {
        assert_eq!(
            args(Call::CleanAptCache).unwrap(),
            ["/usr/bin/apt-get", "clean"]
        );
        assert_eq!(
            args(Call::RestartService {
                unit: "cups.service".into()
            })
            .unwrap(),
            ["/usr/bin/systemctl", "restart", "--", "cups.service"]
        );
        let docker = |running, start| {
            args(Call::SetDocker {
                running,
                start,
                before: None,
                was_running: None,
            })
        };
        let sc = "/usr/bin/systemctl";
        let both = ["--", "docker.socket", "docker.service"];
        let line = |verb: &str, units: &[&str]| -> Vec<String> {
            [sc, verb]
                .iter()
                .chain(units)
                .map(|a| (*a).to_owned())
                .collect()
        };
        assert_eq!(docker(false, None).unwrap(), line("stop", &both));
        assert_eq!(docker(true, None).unwrap(), line("start", &both));
        assert_eq!(
            docker(false, Some(DockerStart::Off)).unwrap(),
            [line("disable", &both), line("stop", &both)].concat()
        );
        assert_eq!(
            docker(true, Some(DockerStart::AtBoot)).unwrap(),
            [line("enable", &both), line("start", &both)].concat()
        );
        // Started when used: the service off at boot, the socket on.
        assert_eq!(
            docker(true, Some(DockerStart::OnUse)).unwrap(),
            [
                line("disable", &["--", "docker.service"]),
                line("enable", &["--", "docker.socket"]),
                line("start", &both)
            ]
            .concat()
        );
        // An undo may need "never" while running, or "at boot" while stopped.
        assert_eq!(
            docker(true, Some(DockerStart::Off)).unwrap(),
            [line("disable", &both), line("start", &both)].concat()
        );
        assert_eq!(
            docker(false, Some(DockerStart::AtBoot)).unwrap(),
            [line("enable", &both), line("stop", &both)].concat()
        );
        assert_eq!(
            args(Call::RemoveSnapRevision {
                name: "firefox".into(),
                revision: "4793".into()
            })
            .unwrap(),
            ["/usr/bin/snap", "remove", "firefox", "--revision=4793"]
        );
        assert_eq!(
            args(Call::PurgeResidual {
                packages: vec!["oldapp".into()]
            })
            .unwrap(),
            [
                "/usr/bin/apt-get",
                "-y",
                "-o",
                "Dpkg::Options::=--force-confdef",
                "-o",
                "Dpkg::Options::=--force-confold",
                "purge",
                "--",
                "oldapp"
            ]
        );
        assert_eq!(
            args(Call::RemoveKernels {
                versions: vec!["6.8.0-41-generic".into()]
            })
            .unwrap(),
            [
                "/usr/bin/apt-get",
                "-y",
                "-o",
                "Dpkg::Options::=--force-confdef",
                "-o",
                "Dpkg::Options::=--force-confold",
                "purge",
                "--",
                "linux-image-6.8.0-41-generic",
                "linux-modules-6.8.0-41-generic"
            ]
        );
    }

    /// A system where autoremove would take the desktop with it, and SSH is set up.
    struct Risky;
    impl Probe for Risky {
        fn unit_loaded(&self, unit: &str) -> bool {
            ["ssh.service", "gdm.service", "cups.service"].contains(&unit)
        }
        fn package_state(&self, _: &str) -> Option<String> {
            Some("ii".into())
        }
        fn disabled_snaps(&self) -> Vec<(String, String)> {
            Vec::new()
        }
        fn running_kernel(&self) -> String {
            "6.8.0-45-generic".into()
        }
        fn installed_kernels(&self) -> Vec<String> {
            vec!["6.8.0-45-generic".into()]
        }
        fn has(&self, _: &str) -> bool {
            true
        }
        fn autoremove_list(&self) -> Vec<String> {
            vec!["gnome-shell".into(), "libfoo1".into()]
        }
    }

    #[test]
    fn nothing_breaks_the_session_the_desktop_or_remote_access() {
        let r = |c: Call| prepare(&c, &Risky);
        // Autoremove that would take the desktop is refused.
        assert!(r(Call::Autoremove).unwrap_err().contains("gnome-shell"));
        // The login screen is neither restarted nor turned off; a printer service is fine.
        for unit in ["gdm.service", "user@1000.service"] {
            assert!(
                r(Call::RestartService { unit: unit.into() }).is_err(),
                "{unit}"
            );
            assert!(
                r(Call::SetServiceEnabled {
                    unit: unit.into(),
                    enabled: false
                })
                .is_err(),
                "{unit}"
            );
        }
        assert!(
            r(Call::RestartService {
                unit: "cups.service".into()
            })
            .is_ok()
        );
        assert!(
            r(Call::SetServiceEnabled {
                unit: "ssh.service".into(),
                enabled: false
            })
            .is_err()
        );
        // The firewall lets SSH in before it starts, so a remote session stays connected.
        let steps = r(Call::SetFirewall { on: true }).unwrap();
        assert_eq!(steps[0].args, ["allow", "OpenSSH"]);
        assert_eq!(steps[1].args, ["--force", "enable"]);
        // No Docker service here: nothing to start or stop.
        assert!(
            r(Call::SetDocker {
                running: true,
                start: None,
                before: None,
                was_running: None,
            })
            .is_err()
        );
        // Upgrades never remove other packages and keep the user's settings files.
        let up = r(Call::UpgradePackages {
            packages: vec!["sudo".into()],
        })
        .unwrap();
        assert!(up[0].args.contains(&"--no-remove".to_owned()));
        assert!(
            up[0]
                .args
                .contains(&"Dpkg::Options::=--force-confold".to_owned())
        );
    }

    #[test]
    fn rejects_bad_or_dangerous_inputs() {
        for bad in [
            Call::RestartService {
                unit: "-rf.service".into(),
            },
            Call::RestartService {
                unit: "cups.service; reboot".into(),
            },
            Call::RestartService {
                unit: "missing.service".into(),
            },
            Call::SetServiceEnabled {
                unit: "dbus.service".into(),
                enabled: false,
            },
            Call::RemoveSnapRevision {
                name: "firefox".into(),
                revision: "4794".into(),
            },
            Call::RemoveSnapRevision {
                name: "../x".into(),
                revision: "1".into(),
            },
            Call::PurgeResidual {
                packages: vec!["htop".into()],
            },
            Call::PurgeResidual {
                packages: vec!["-o".into()],
            },
            Call::PurgeResidual { packages: vec![] },
            Call::UpgradePackages {
                packages: vec!["notinstalled".into()],
            },
            Call::RemoveKernels {
                versions: vec!["6.8.0-47-generic".into()],
            },
            Call::RemoveKernels {
                versions: vec!["6.8.0-45-generic; x".into()],
            },
            Call::RemoveKernels {
                versions: vec!["6.8.0-45-generic".into(), "6.8.0-41-generic".into()],
            },
            Call::VacuumJournal { keep_mb: 1 },
            Call::SetBatteryAction {
                action: "Reboot".into(),
                percent: 5,
            },
            Call::SetBatteryAction {
                action: "PowerOff".into(),
                percent: 90,
            },
            Call::EmptyTrash,
        ] {
            assert!(prepare(&bad, &Fake).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn timers_can_be_turned_on_or_off_but_not_restarted() {
        let on = Call::SetServiceEnabled {
            unit: "fstrim.timer".into(),
            enabled: true,
        };
        let cmds = prepare(&on, &Fake).unwrap();
        assert_eq!(cmds[0].args, ["enable", "--now", "--", "fstrim.timer"]);
        for bad in [
            Call::RestartService {
                unit: "fstrim.timer".into(),
            },
            Call::SetServiceEnabled {
                unit: "missing.timer".into(),
                enabled: true,
            },
            Call::SetServiceEnabled {
                unit: "x;y.timer".into(),
                enabled: true,
            },
            Call::SetServiceEnabled {
                unit: "-now.timer".into(),
                enabled: true,
            },
        ] {
            assert!(prepare(&bad, &Fake).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn never_purges_a_package_whose_removal_script_is_not_safe() {
        struct Leftovers;
        impl Probe for Leftovers {
            fn unit_loaded(&self, _: &str) -> bool {
                false
            }
            fn package_state(&self, _: &str) -> Option<String> {
                Some("rc".into())
            }
            fn disabled_snaps(&self) -> Vec<(String, String)> {
                Vec::new()
            }
            fn running_kernel(&self) -> String {
                String::new()
            }
            fn installed_kernels(&self) -> Vec<String> {
                Vec::new()
            }
            fn has(&self, _: &str) -> bool {
                true
            }
            fn purge_risk(&self, package: &str) -> Option<String> {
                (package == "docker.io")
                    .then(|| "its removal script deletes /var/lib/docker".into())
            }
        }
        let purge = |names: &[&str]| {
            prepare(
                &Call::PurgeResidual {
                    packages: names.iter().map(|n| (*n).to_owned()).collect(),
                },
                &Leftovers,
            )
        };
        let err = purge(&["ubuntu-fan", "docker.io"]).unwrap_err();
        assert!(
            err.contains("docker.io") && err.contains("/var/lib/docker"),
            "{err}"
        );
        assert!(purge(&["ubuntu-fan", "bridge-utils"]).is_ok());
    }

    #[test]
    fn optimize_actions_run_fixed_commands_after_their_checks() {
        let args = |c: Call| prepare(&c, &Fake).unwrap()[0].args.clone();
        assert_eq!(
            args(Call::SetSnapRetain { keep: 2 }),
            ["set", "system", "refresh.retain=2"]
        );
        assert_eq!(
            args(Call::RemoveUnusedFlatpaks { system: true }),
            [
                "uninstall",
                "--unused",
                "--system",
                "-y",
                "--noninteractive"
            ]
        );
        assert_eq!(
            args(Call::FinishPackageSetup),
            ["--force-confdef", "--force-confold", "--configure", "-a"]
        );
        assert_eq!(
            args(Call::InstallPackages {
                packages: vec!["intel-media-va-driver".into(), "nvidia-driver-550".into()]
            }),
            [
                "-y",
                "-o",
                "Dpkg::Options::=--force-confdef",
                "-o",
                "Dpkg::Options::=--force-confold",
                "--no-remove",
                "install",
                "--",
                "intel-media-va-driver",
                "nvidia-driver-550"
            ]
        );
        assert_eq!(
            args(Call::RebuildDkms {
                kernel: "6.8.0-45-generic".into()
            }),
            ["autoinstall", "-k", "6.8.0-45-generic"]
        );
        for bad in [
            Call::SetSnapRetain { keep: 1 },
            Call::SetSnapRetain { keep: 21 },
            Call::InstallPackages { packages: vec![] },
            Call::InstallPackages {
                packages: vec!["openssh-server".into()],
            },
            Call::InstallPackages {
                packages: vec!["-oDebug=1".into()],
            },
            Call::RebuildDkms {
                kernel: "6.9.9-1-generic".into(),
            },
            Call::RebuildDkms {
                kernel: "../../x".into(),
            },
            Call::RemoveUnusedFlatpaks { system: false },
        ] {
            assert!(prepare(&bad, &Fake).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn edits_upower_and_remembers_old_values() {
        let (text, action, percent) = edit_upower(
            "[UPower]\n# comment\nPercentageAction=2\nCriticalPowerAction=HybridSleep\n",
            "PowerOff",
            5,
        );
        assert_eq!(
            text,
            "[UPower]\n# comment\nPercentageAction=5\nCriticalPowerAction=PowerOff\n"
        );
        assert_eq!((action.as_deref(), percent), (Some("HybridSleep"), Some(2)));
        let (text, action, _) = edit_upower("[UPower]\n", "Hibernate", 4);
        assert!(
            text.contains("CriticalPowerAction=Hibernate") && text.contains("PercentageAction=4")
        );
        assert_eq!(action, None);
    }
}

/// Randomized tests: thousands of random and hostile inputs (shell characters, option
/// tricks such as `--root=/`, very long and non-ASCII text) against every check, with a
/// fake system that says yes to everything, so only the input checks stand in the way.
/// No extra dependencies: a small fixed-seed generator makes every run the same.
#[cfg(test)]
mod randomized {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            // xorshift64
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        /// A string built from pieces that often break programs.
        fn hostile(&mut self) -> String {
            const PIECES: &[&str] = &[
                "a", "z", "0", "9", "-", "--", ".", "..", "/", "@", ":", "_", "+", " ", "\t", "\n",
                ";", "|", "&", "$", "`", "$(id)", "'", "\"", "\\", "*", "?", "<", ">", "\0", "é",
                "ß", "日", "\u{202e}", "service", ".service", "linux", "6.8.0", "-41", "-generic",
                "--root=/", "-rf", "x1", "nvme0n1", "sda", "mmcblk0", "A", "Z",
            ];
            let parts = self.below(12);
            let mut s = String::new();
            for _ in 0..parts {
                s.push_str(PIECES[self.below(PIECES.len() as u64) as usize]);
            }
            if self.below(50) == 0 {
                s = s.repeat(40); // very long
            }
            // Half the time: a valid name, unchanged or with one hostile piece inserted,
            // so the tests hit the edge between accepted and refused.
            if self.below(2) == 0 {
                const VALID: &[&str] = &[
                    "cups.service",
                    "dbus.service",
                    "htop",
                    "libc6",
                    "g++",
                    "firefox",
                    "core22",
                    "4793",
                    "6.8.0-41-generic",
                    "6.8.0-45-lowlatency",
                ];
                let mut base = VALID[self.below(VALID.len() as u64) as usize].to_owned();
                if self.below(2) == 0 {
                    let at = (self.below(base.len() as u64 + 1)) as usize;
                    if base.is_char_boundary(at) {
                        base.insert_str(at, &s);
                    }
                }
                return base;
            }
            s
        }
    }

    /// A fake system that confirms whatever it is asked about.
    struct Yes {
        snap: (String, String),
        kernels: Vec<String>,
    }
    impl Probe for Yes {
        fn unit_loaded(&self, _: &str) -> bool {
            true
        }
        fn package_state(&self, name: &str) -> Option<String> {
            Some(
                if name.len().is_multiple_of(2) {
                    "ii"
                } else {
                    "rc"
                }
                .into(),
            )
        }
        fn disabled_snaps(&self) -> Vec<(String, String)> {
            vec![self.snap.clone()]
        }
        fn running_kernel(&self) -> String {
            "6.8.0-99-generic".into()
        }
        fn installed_kernels(&self) -> Vec<String> {
            self.kernels.clone()
        }
        fn has(&self, _: &str) -> bool {
            true
        }
    }

    /// Characters an accepted input may contain: nothing a shell or an option parser
    /// could misread.
    fn safe(s: &str) -> bool {
        !s.is_empty()
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "@._:+-".contains(c))
    }

    #[test]
    fn accepted_inputs_contain_only_safe_characters() {
        let mut rng = Rng(0x00de_ec0e_5eed);
        for _ in 0..50_000 {
            let s = rng.hostile();
            for (name, ok) in [
                ("unit", is_unit(&s)),
                ("package", is_package(&s)),
                ("snap", is_snap(&s)),
                ("kernel", is_kernel(&s)),
                ("disk", crate::reads::is_disk(&s)),
            ] {
                if ok {
                    assert!(safe(&s), "{name} check accepted {s:?}");
                    assert!(s.len() <= 200, "{name} check accepted {} bytes", s.len());
                }
            }
        }
    }

    #[test]
    fn hostile_input_never_becomes_an_option_or_a_shell_character() {
        let mut rng = Rng(0x0bad_c0de_1234);
        let mut built_from_input = 0;
        for round in 0..20_000 {
            let a = rng.hostile();
            let b = rng.hostile();
            let list: Vec<String> = (0..rng.below(4)).map(|_| rng.hostile()).collect();
            let sys = Yes {
                snap: (a.clone(), b.clone()),
                kernels: list.clone(),
            };
            // Each call, with the inputs it really uses.
            let (call, used): (Call, Vec<String>) = match round % 8 {
                0 => (
                    Call::RemoveSnapRevision {
                        name: a.clone(),
                        revision: b.clone(),
                    },
                    vec![a.clone(), b.clone()],
                ),
                1 => (
                    Call::PurgeResidual {
                        packages: list.clone(),
                    },
                    list.clone(),
                ),
                2 => (
                    Call::UpgradePackages {
                        packages: list.clone(),
                    },
                    list.clone(),
                ),
                3 => (Call::RestartService { unit: a.clone() }, vec![a.clone()]),
                4 => (
                    Call::SetServiceEnabled {
                        unit: a.clone(),
                        enabled: round % 3 == 0,
                    },
                    vec![a.clone()],
                ),
                5 => (
                    Call::RemoveKernels {
                        versions: list.clone(),
                    },
                    list.clone(),
                ),
                6 => (
                    Call::SetBatteryAction {
                        action: a.clone(),
                        percent: rng.below(40) as u32,
                    },
                    vec![a.clone()],
                ),
                _ => (
                    Call::VacuumJournal {
                        keep_mb: rng.below(20_000) as u32,
                    },
                    vec![],
                ),
            };
            // It may refuse, but it must never panic.
            let Ok(commands) = prepare(&call, &sys) else {
                continue;
            };
            if !used.is_empty() {
                built_from_input += 1;
            }
            for c in &commands {
                assert!(
                    c.program.starts_with("/usr/"),
                    "{round}: program {}",
                    c.program
                );
                for arg in &c.args {
                    assert!(
                        !arg.contains('\0') && !arg.chars().any(char::is_whitespace),
                        "{round}: {arg:?}"
                    );
                    // An argument that is one of this call's inputs passed the strict checks.
                    if used.iter().any(|input| input == arg) {
                        assert!(
                            safe(arg),
                            "{round}: input {arg:?} reached {} unchecked",
                            c.program
                        );
                    }
                }
            }
        }
        // The generator must also make inputs that pass, or the test proves nothing.
        assert!(
            built_from_input > 100,
            "only {built_from_input} calls with input were accepted"
        );
    }
}
