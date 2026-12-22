// SPDX-License-Identifier: Apache-2.0

//! Fixes: what a fix will do (a [`Plan`] of [`Step`]s), how each step runs (a fixed
//! [`Call`]), and what happened ([`FixRun`]). See docs/02-architecture/fix-engine.md.
//!
//! A [`Call`] is a closed list of operations. User-level calls run as the user; admin
//! calls map one-to-one to methods of the root helper, which checks every input again.

use serde::{Deserialize, Serialize};

use crate::{FixActionId, RuleId, Timestamp};

/// Every fix DeeCure knows: ID, title, and the target it needs, if any.
pub const ACTIONS: &[(&str, &str, Option<&str>)] = &[
    ("storage.free_space", "Free up disk space", None),
    ("storage.empty_trash", "Empty Trash", None),
    ("storage.clear_thumbnails", "Clear thumbnail cache", None),
    ("storage.clean_apt_cache", "Clean APT package cache", None),
    (
        "storage.remove_old_snap_revisions",
        "Remove disabled snap revisions",
        None,
    ),
    ("storage.vacuum_journal", "Shrink the system log", None),
    (
        "storage.prune_docker_images",
        "Prune unused Docker images",
        None,
    ),
    (
        "storage.prune_docker_build_cache",
        "Clear Docker build cache",
        None,
    ),
    (
        "packages.autoremove",
        "Remove packages no longer needed",
        None,
    ),
    (
        "packages.purge_residual_config",
        "Remove leftover package settings",
        None,
    ),
    (
        "security.install_security_updates",
        "Install security updates",
        None,
    ),
    ("system.install_updates", "Install all updates", None),
    ("security.enable_firewall", "Turn on the firewall", None),
    ("system.remove_old_kernels", "Remove old kernels", None),
    ("services.restart", "Restart a service", Some("unit")),
    ("services.disable", "Turn off a service", Some("unit")),
    ("services.enable", "Turn on a service", Some("unit")),
    (
        "services.disable_startup_app",
        "Stop an app from starting at login",
        Some("app id"),
    ),
    (
        "services.enable_startup_app",
        "Start an app at login",
        Some("app id"),
    ),
    ("processes.end", "End a process", Some("pid:name")),
    (
        "power.set_profile",
        "Change the power mode",
        Some("power-saver|balanced|performance"),
    ),
    (
        "power.set_battery_action",
        "Power off cleanly when the battery is empty",
        None,
    ),
    (
        "power.set_charge_limits",
        "Change the battery charge limits",
        Some("battery:start:stop"),
    ),
    (
        "power.set_charge_mode",
        "Change the battery charge mode",
        Some("battery:mode"),
    ),
    (
        "power.set_turbo",
        "Turn CPU turbo on or off",
        Some("on|off"),
    ),
    (
        "power.set_device_wakeup",
        "Allow or stop a device waking the computer",
        Some("device|on|off"),
    ),
    (
        "power.set_device_power_saving",
        "Turn power saving on or off for a device",
        Some("device|on|off"),
    ),
    (
        "power.set_battery_cpu_limit",
        "Limit the CPU speed on battery",
        Some("percent|off"),
    ),
    (
        "power.set_aspm_policy",
        "Change the PCIe power saving policy",
        Some("policy|try|keep"),
    ),
    (
        "power.set_suspend_mode",
        "Change the suspend type",
        Some("mode|try|keep"),
    ),
    (
        "power.set_lid_action",
        "Change what closing the lid does",
        Some("battery|power"),
    ),
    (
        "power.set_battery_turbo",
        "Turn turbo off on battery",
        Some("on|off"),
    ),
    (
        "power.set_battery_saver",
        "Use Power saver on battery",
        Some("on|off"),
    ),
    ("power.save_when_away", "Save power when you are away", None),
    (
        "storage.cap_journal",
        "Cap the system log size",
        Some("megabytes|off"),
    ),
    (
        "storage.keep_fewer_snaps",
        "Keep fewer old snap versions",
        Some("count"),
    ),
    (
        "packages.remove_unused_flatpaks",
        "Remove unused Flatpak runtimes",
        Some("user|system"),
    ),
    (
        "system.raise_file_watches",
        "Raise the file-watch limit",
        Some("value"),
    ),
    (
        "system.enable_zswap",
        "Turn on compressed swap",
        Some("on|off"),
    ),
    (
        "storage.set_disk_scheduler",
        "Use a better scheduler for a hard disk",
        Some("disk|scheduler"),
    ),
    (
        "packages.finish_setup",
        "Finish a broken package install",
        None,
    ),
    (
        "packages.install_driver",
        "Install a driver package",
        Some("package"),
    ),
    (
        "system.rebuild_dkms",
        "Rebuild extra drivers for a kernel",
        Some("kernel"),
    ),
    (
        "system.update_firmware",
        "Install a firmware update",
        Some("device id"),
    ),
    (
        "system.update_deecure",
        "Install the DeeCure update",
        Some("version"),
    ),
    (
        "system.set_auto_update",
        "Install DeeCure updates automatically",
        Some("on|off"),
    ),
    (
        "power.set_keyboard_backlight",
        "Change the keyboard backlight",
        Some("level"),
    ),
    (
        "power.set_radio",
        "Turn a radio on or off",
        Some("kind|on|off"),
    ),
    (
        "power.set_wifi_power_save",
        "Turn Wi-Fi power saving on or off",
        Some("uuid|on|off|default"),
    ),
    (
        "containers.start",
        "Start a Docker container",
        Some("container id"),
    ),
    (
        "containers.stop",
        "Stop a Docker container",
        Some("container id"),
    ),
    (
        "containers.restart",
        "Restart a Docker container",
        Some("container id"),
    ),
    (
        "containers.remove_stopped",
        "Remove stopped Docker containers",
        None,
    ),
    (
        "containers.remove_image",
        "Remove a Docker image",
        Some("image id"),
    ),
    (
        "containers.remove_volume",
        "Remove a Docker volume",
        Some("volume name"),
    ),
    (
        "containers.remove_network",
        "Remove a Docker network",
        Some("network id"),
    ),
    ("containers.clean_up", "Clean up Docker", None),
    ("containers.start_docker", "Start Docker", Some("now|boot")),
    ("containers.stop_docker", "Stop Docker", Some("now|boot")),
    (
        "packages.restore",
        "Put back a core package",
        Some("package"),
    ),
    (
        "packages.fix_dependencies",
        "Repair broken package dependencies",
        None,
    ),
    ("packages.refresh_lists", "Refresh the package lists", None),
    (
        "packages.unhold",
        "Let a held package update",
        Some("package"),
    ),
    (
        "packages.disable_source",
        "Turn off a software source",
        Some("file"),
    ),
    (
        "packages.finish_upgrade",
        "Finish a release upgrade that stopped",
        None,
    ),
    ("packages.start_snapd", "Start snapd again", None),
    (
        "packages.install_snap_base",
        "Install a missing base snap",
        Some("base"),
    ),
    (
        "packages.install_flatpak_runtime",
        "Install a missing Flatpak runtime",
        Some("runtime"),
    ),
    (
        "storage.fstab_nofail",
        "Let the computer start without a missing disk",
        Some("mount point"),
    ),
    (
        "system.build_initramfs",
        "Build a kernel's start-up file",
        Some("kernel"),
    ),
    (
        "system.set_graphical_target",
        "Start with the desktop again",
        None,
    ),
    ("system.update_grub", "Write the boot menu again", None),
    (
        "system.reset_environment",
        "Put back the default PATH in /etc/environment",
        None,
    ),
    (
        "system.fix_alternative",
        "Repair a broken system link",
        Some("name"),
    ),
    ("services.unmask", "Unmask a system part", Some("unit")),
    (
        "accounts.fix_home_owner",
        "Give your home files back to you",
        None,
    ),
    ("accounts.reset_shell", "Set your shell back to bash", None),
    (
        "accounts.disable_sudoers_file",
        "Turn off a broken sudoers file",
        Some("file"),
    ),
    (
        "security.reset_permissions",
        "Put back a system path's permissions",
        Some("path"),
    ),
    (
        "network.start_network_manager",
        "Turn NetworkManager back on",
        None,
    ),
    ("network.reset_dns", "Put back the DNS set-up", None),
    (
        "network.add_hosts_name",
        "Add this computer's name to /etc/hosts",
        None,
    ),
];

/// A full Docker container or network ID: 64 lowercase hex characters, so never an option
/// or a name.
pub fn is_docker_id(s: &str) -> bool {
    s.len() == 64
        && s.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// A Debian package name: lowercase letters, digits, `+ - .`, at least two characters, starting
/// with a letter or digit (so never an option).
pub fn is_package_name(s: &str) -> bool {
    s.len() >= 2
        && s.len() <= 100
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c))
}

/// A plain file name for a file in a fixed folder: letters, digits, `_ . -`, not starting with
/// a dot or a dash, so never a path, an option, or a hidden file.
pub fn is_plain_file_name(s: &str) -> bool {
    (1..=200).contains(&s.len())
        && !s.starts_with(['.', '-'])
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

/// A Flatpak runtime ref such as `org.gnome.Platform/x86_64/46`: three parts, each letters,
/// digits, `_ . -`, never starting with a dash.
pub fn is_flatpak_ref(s: &str) -> bool {
    let parts: Vec<&str> = s.split('/').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 100
                && !p.starts_with('-')
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
        })
}

/// A Docker image ID: `sha256:` and 64 lowercase hex characters.
pub fn is_image_id(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(is_docker_id)
}

/// An image name with its tag, such as `postgres:16` or `ghcr.io/org/app:1.2`: never an
/// option, and only the characters Docker allows in a reference.
pub fn is_image_ref(s: &str) -> bool {
    (1..=255).contains(&s.len())
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/:@".contains(c))
}

/// A Docker volume name: a letter or digit first, then letters, digits, `_ . -`, as Docker
/// requires. So never an option or a path.
pub fn is_volume_name(s: &str) -> bool {
    (1..=255).contains(&s.len())
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

/// When Docker starts by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockerStart {
    /// At every boot: `docker.service` (and `docker.socket`) enabled.
    AtBoot,
    /// When a program first uses it: only `docker.socket` enabled.
    OnUse,
    /// Never by itself: both disabled.
    Off,
}

/// Whether a step can be taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Undo {
    /// DeeCure can put it back exactly.
    Full,
    /// What was removed comes back by itself when needed (caches).
    Regenerates,
    /// Gone for good; the user is warned.
    None,
}

/// One fixed operation. The executor knows how to run each; nothing else can be run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Call {
    // User level: no password.
    /// Empty the user's Trash.
    EmptyTrash,
    /// Delete the thumbnail cache in `~/.cache/thumbnails`.
    ClearThumbnails,
    /// `docker image prune --all --force`: images no container uses.
    DockerPruneImages,
    /// `docker builder prune --force`.
    DockerPruneBuildCache,
    /// `docker start <id>`.
    StartContainer {
        /// The full container ID ([`is_docker_id`]).
        id: String,
        /// Its name, for the messages.
        name: String,
    },
    /// `docker stop <id>`: Docker asks it to quit, and ends it after its stop timeout.
    StopContainer {
        /// The full container ID ([`is_docker_id`]).
        id: String,
        /// Its name, for the messages.
        name: String,
    },
    /// `docker restart <id>`.
    RestartContainer {
        /// The full container ID ([`is_docker_id`]).
        id: String,
        /// Its name, for the messages.
        name: String,
    },
    /// `docker rm <id>`: never `--force` (a running container is refused) and never
    /// `--volumes` (its volumes stay).
    RemoveContainer {
        /// The full container ID ([`is_docker_id`]).
        id: String,
        /// Its name, for the messages.
        name: String,
    },
    /// `docker rmi`: never `--force`, so an image a container uses is refused.
    RemoveImage {
        /// The image ID ([`is_image_id`]).
        id: String,
        /// The name to remove, such as `postgres:16` ([`is_image_ref`]). It must still name
        /// this image when the step runs. An image with other names loses only this one.
        /// `None` removes the image by its ID (an image without a name).
        tag: Option<String>,
    },
    /// `docker volume rm <name>`: never `--force`, so a volume a container uses is refused.
    /// Everything in it is deleted.
    RemoveVolume {
        /// The volume ([`is_volume_name`]).
        name: String,
    },
    /// `docker network rm <id>`: refused while a container uses it.
    RemoveNetwork {
        /// The full network ID ([`is_docker_id`]).
        id: String,
        /// Its name, for the messages.
        name: String,
    },
    /// `docker network prune --force`: networks you made that no container uses.
    DockerPruneNetworks,
    /// Turn a login app on or off (a user override in `~/.config/autostart`).
    SetStartupApp {
        /// The `.desktop` file name.
        id: String,
        /// On or off.
        enabled: bool,
    },
    /// Ask one of the user's own processes to quit (SIGTERM).
    EndProcess {
        /// The process ID.
        pid: u32,
        /// Its name, checked again before signalling, so a reused PID is not hit.
        name: String,
    },
    /// Switch the power mode through power-profiles-daemon.
    SetPowerProfile {
        /// `power-saver`, `balanced`, or `performance`.
        profile: String,
    },
    /// Set the keyboard backlight through UPower.
    SetKeyboardBacklight {
        /// A level from 0 to the most the keyboard offers.
        level: u32,
    },
    /// Turn a radio on or off with rfkill.
    SetRadio {
        /// `wlan`, `bluetooth`, or `wwan`.
        kind: String,
        /// On or off.
        on: bool,
    },
    /// Set Wi-Fi power saving for one NetworkManager connection (`802-11-wireless.powersave`).
    SetWifiPowerSave {
        /// The connection's UUID.
        uuid: String,
        /// `0` (default), `2` (off), or `3` (on).
        value: u32,
    },

    // Admin: through the root helper.
    /// `apt-get clean`.
    CleanAptCache,
    /// `snap remove <name> --revision=<rev>` for a disabled revision.
    RemoveSnapRevision {
        /// Snap name.
        name: String,
        /// The disabled revision.
        revision: String,
    },
    /// `journalctl --vacuum-size=<mb>M`.
    VacuumJournal {
        /// Size to keep, in megabytes.
        keep_mb: u32,
    },
    /// `apt-get autoremove`.
    Autoremove,
    /// `apt-get purge` for packages that only left settings behind.
    PurgeResidual {
        /// Package names (each must be in the "config files" state).
        packages: Vec<String>,
    },
    /// `apt-get install --only-upgrade` for the given installed packages.
    UpgradePackages {
        /// Package names (each must be installed and upgradable).
        packages: Vec<String>,
    },
    /// Turn the ufw firewall on or off.
    SetFirewall {
        /// On or off.
        on: bool,
    },
    /// `systemctl restart <unit>`.
    RestartService {
        /// The unit, such as `bluetooth.service`.
        unit: String,
    },
    /// `systemctl enable --now` or `disable --now`.
    SetServiceEnabled {
        /// The unit.
        unit: String,
        /// Enable and start, or disable and stop.
        enabled: bool,
    },
    /// Start or stop Docker now: `docker.service` and, when it exists, `docker.socket`
    /// together (with the socket left on, the next `docker` command would start Docker again).
    /// With `start`, also set when Docker starts by itself.
    SetDocker {
        /// Running after this step.
        running: bool,
        /// When Docker starts by itself from now on; `None` leaves it as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<DockerStart>,
        /// How it started before, so the undo puts back exactly that. The helper does not
        /// use it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<DockerStart>,
        /// Whether it ran before, when this step may not change that (a start mode change);
        /// `None` means it was the other way. The helper does not use it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was_running: Option<bool>,
    },
    /// `apt-get purge` for old kernel packages (never the running one or the newest).
    RemoveKernels {
        /// Kernel versions, such as `6.8.0-41-generic`.
        versions: Vec<String>,
    },
    /// Set a battery's charge limits (`charge_control_start_threshold`, `…_end_threshold`).
    SetChargeLimits {
        /// The battery, such as `BAT0`.
        battery: String,
        /// Charging starts below this percent, when the battery has a start limit.
        start: Option<u32>,
        /// Charging stops at this percent.
        stop: u32,
    },
    /// Set a battery's charge mode (`charge_types`), such as `Adaptive` on Dell.
    SetChargeMode {
        /// The battery, such as `BAT0`.
        battery: String,
        /// One of the modes the battery offers.
        mode: String,
    },
    /// Turn CPU turbo on or off (`intel_pstate/no_turbo` or `cpufreq/boost`).
    SetTurbo {
        /// On or off.
        on: bool,
    },
    /// Allow or stop one device waking the computer from suspend (`power/wakeup`).
    SetDeviceWakeup {
        /// The device path under `/sys/devices`, such as `pci0000:00/0000:00:14.0`.
        device: String,
        /// Allowed to wake the computer.
        enabled: bool,
    },
    /// Turn runtime power saving on or off for one device (`power/control`: `auto` or `on`).
    SetDevicePowerSaving {
        /// The device path under `/sys/devices`.
        device: String,
        /// Power saving on (`auto`).
        on: bool,
    },
    /// Set the highest CPU speed on battery (`cpufreq/policy*/scaling_max_freq`). It is set
    /// again each time the computer is plugged in or unplugged, and at each start.
    SetBatteryCpuLimit {
        /// Percent of the CPU's top speed (30-99), or `None` for no limit.
        percent: Option<u32>,
    },
    /// Set the PCIe power saving policy (`/sys/module/pcie_aspm/parameters/policy`).
    SetAspmPolicy {
        /// One the kernel offers: `default`, `performance`, `powersave`, `powersupersave`.
        policy: String,
        /// Kept after restart; `false` is for this session only (and stops keeping it).
        keep: bool,
    },
    /// Set the suspend type (`/sys/power/mem_sleep`).
    SetSuspendMode {
        /// One the computer offers: `s2idle`, `shallow`, or `deep`.
        mode: String,
        /// Kept after restart; `false` is for this session only (and stops keeping it).
        keep: bool,
    },
    /// Set what closing the lid does (a logind drop-in; it applies when logind next starts,
    /// which is the next restart: restarting logind would end the desktop session).
    SetLidAction {
        /// On battery: `suspend`, `lock`, `ignore`, or `poweroff`; `default` with `on_power`
        /// also `default` removes the drop-in.
        on_battery: String,
        /// Plugged in, with the same choices.
        on_power: String,
    },
    /// Turn CPU turbo off while on battery (`on: false`), set again at each plug in and unplug.
    /// On mains, turbo follows the kept turbo setting, or is on.
    SetBatteryTurbo {
        /// Turbo on battery.
        on: bool,
    },
    /// Switch to the Power saver mode when the charger is unplugged, and back to the mode
    /// before it when the charger is plugged in again. Kept in [`battery_saver_file`]; the
    /// agent does the switching, as the user.
    SetBatterySaver {
        /// On or off.
        on: bool,
    },
    /// Seconds without use before the screen turns off (GNOME `idle-delay`); 0 = never.
    SetScreenIdle {
        /// Any number of seconds, as GNOME takes, so an undo can always put back the old value.
        seconds: u32,
    },
    /// What the laptop does after some time without use on battery (GNOME
    /// `sleep-inactive-battery-type` and `-timeout`). Apps that play media or ask to stay awake
    /// still keep it awake.
    SetBatteryIdleSleep {
        /// One of [`IDLE_ACTIONS`].
        action: String,
        /// 0 (never) up to the largest GNOME takes (a signed 32-bit number), so an undo can
        /// always put back the old value.
        seconds: u32,
    },
    /// Cap the system log (`SystemMaxUse=` in a journald drop-in), and shrink it to the cap now.
    /// `None` removes the drop-in.
    SetJournalCap {
        /// Megabytes, 100-10000.
        mb: Option<u32>,
    },
    /// How many versions of each snap snapd keeps (`snap set system refresh.retain=`).
    SetSnapRetain {
        /// 2-20.
        keep: u32,
    },
    /// `flatpak uninstall --unused`: runtimes no installed app uses.
    RemoveUnusedFlatpaks {
        /// The system installation (admin), or the user's own (no password).
        system: bool,
    },
    /// Set the file-watch limit (`fs.inotify.max_user_watches`) now, and keep it in
    /// `/etc/sysctl.d/60-deecure-inotify.conf` (`keep: false` removes that file).
    SetFileWatchLimit {
        /// 8192-4194304.
        value: u64,
        /// Kept in the settings file; `false` removes the file.
        keep: bool,
    },
    /// Turn compressed swap (zswap) on or off (`/sys/module/zswap/parameters/enabled`), kept
    /// after restart.
    SetZswap {
        /// On or off.
        on: bool,
    },
    /// Set a disk's I/O scheduler (`/sys/block/<disk>/queue/scheduler`), kept after restart.
    SetDiskScheduler {
        /// Such as `sda`.
        disk: String,
        /// One the disk offers, such as `mq-deadline`.
        scheduler: String,
    },
    /// `dpkg --configure -a`: finish package installs that stopped half way.
    FinishPackageSetup,
    /// `apt-get install` for a hardware video driver or a driver `ubuntu-drivers` offers.
    InstallPackages {
        /// Package names.
        packages: Vec<String>,
    },
    /// `dkms autoinstall -k <kernel>`: build the extra drivers for an installed kernel.
    RebuildDkms {
        /// Such as `6.8.0-47-generic`.
        kernel: String,
    },
    /// `fwupdmgr update <device>`: install the firmware update fwupd offers (fwupd asks for
    /// the password itself).
    UpdateFirmware {
        /// fwupd's device ID: 40 hex characters.
        device: String,
    },
    /// Download a DeeCure release from its GitHub page, check every package against the
    /// release's `SHA256SUMS` and its own name, version, and architecture, and install it with
    /// apt. Only a newer version.
    InstallUpdate {
        /// Such as `0.1.0-alpha.4`.
        version: String,
    },
    /// Turn automatic updates on or off for the root timer (`/etc/deecure/update.json`).
    SetAutoUpdate {
        /// Install new releases by itself.
        on: bool,
        /// How often: `daily` or `weekly`.
        check: crate::update::CheckEvery,
        /// Which releases.
        channel: crate::update::Channel,
    },
    /// Set UPower's critical battery action.
    SetBatteryAction {
        /// `PowerOff`, `Hibernate`, or `HybridSleep`.
        action: String,
        /// Battery percent at which it happens (1-20).
        percent: u32,
    },

    // System repairs (docs/01-product/system-breakage/README.md). Each one puts back
    // Ubuntu's own default and nothing else.
    /// `apt-get install --reinstall --no-remove` for core packages that were removed or
    /// damaged: a fixed list ([`RESTORABLE_PACKAGES`]) or a package with `Priority: required`.
    RestorePackages {
        /// Package names.
        packages: Vec<String>,
    },
    /// `apt-get -f install`: repair broken dependencies. Refused when apt would remove a
    /// package the system needs.
    FixBrokenDependencies,
    /// `apt-get update`: refresh the package lists.
    RefreshPackageLists,
    /// `apt-mark hold` or `apt-mark unhold` for one installed package.
    SetPackageHold {
        /// The package.
        package: String,
        /// Held after this step.
        held: bool,
    },
    /// Turn a software source file in `/etc/apt/sources.list.d` off (it gets `.disabled` at the
    /// end of its name, so apt skips it) or back on.
    SetAptSource {
        /// The file name as it is now, such as `mongodb-org-6.0.list`.
        file: String,
        /// On after this step.
        enabled: bool,
    },
    /// Add `nofail` to the options of one `/etc/fstab` line, so a missing disk does not stop
    /// the start. A copy of the file is kept for the undo ([`Call::RestoreBackup`]).
    SetFstabNofail {
        /// The mount point of that line, such as `/mnt/data`.
        target: String,
    },
    /// `update-initramfs -c -k <kernel>`: build the missing start-up file of a kernel.
    BuildInitramfs {
        /// Such as `6.8.0-47-generic`.
        kernel: String,
    },
    /// `systemctl set-default <target>`.
    SetDefaultTarget {
        /// `graphical.target` or `multi-user.target`.
        target: String,
    },
    /// `systemctl unmask <unit>` for one of the system parts in [`UNMASKABLE_UNITS`].
    UnmaskUnit {
        /// The unit.
        unit: String,
    },
    /// `update-grub`: write the boot menu again from the kernels in `/boot`.
    UpdateGrub,
    /// Put Ubuntu's default `PATH` line back in `/etc/environment` and drop `export` words.
    /// A copy of the file is kept for the undo ([`Call::RestoreBackup`]).
    ResetEnvironmentPath,
    /// `update-alternatives --auto <name>`: point a broken system link to the best choice.
    SetAlternativeAuto {
        /// The link name in `/etc/alternatives`, such as `editor`.
        name: String,
    },
    /// Give the paths in [`HOME_PATHS`] of the caller's home, and what root owns inside them,
    /// back to the caller. Never other paths, and never a link's target.
    FixHomeOwnership,
    /// Set the caller's shell back to `/bin/bash` (`usermod -s`).
    ResetShell,
    /// Turn a file in `/etc/sudoers.d` off (it gets `.disabled` at the end of its name: sudo
    /// skips names with a dot) or back on.
    SetSudoersFile {
        /// The file name as it is now.
        file: String,
        /// On after this step.
        enabled: bool,
    },
    /// Set one path in [`SYSTEM_MODES`] back to Ubuntu's mode and owner. Never recursive.
    ResetPermissions {
        /// The path, such as `/tmp`.
        path: String,
    },
    /// Point `/etc/resolv.conf` back to systemd-resolved's stub file. A copy is kept for the
    /// undo ([`Call::RestoreBackup`]).
    ResetResolvConf,
    /// Add `127.0.1.1 <host name>` (and the `localhost` line when it is missing) to
    /// `/etc/hosts`. A copy is kept for the undo ([`Call::RestoreBackup`]).
    AddHostsName,
    /// Put back the copy of a file that one of the repairs above kept.
    RestoreBackup {
        /// One of [`BACKUP_FILES`].
        file: String,
    },
    /// `snap install <name>` for a base snap ([`BASE_SNAPS`]) an app needs.
    InstallSnap {
        /// Such as `core22`.
        name: String,
    },
    /// `flatpak install` for a runtime an installed app needs.
    InstallFlatpakRuntime {
        /// Such as `org.gnome.Platform/x86_64/46`.
        runtime: String,
        /// The system installation (admin), or the user's own (no password).
        system: bool,
    },
}

/// Core packages [`Call::RestorePackages`] may put back, besides packages with
/// `Priority: required`.
pub const RESTORABLE_PACKAGES: &[&str] = &[
    "python3",
    "python3-minimal",
    "ubuntu-desktop",
    "ubuntu-desktop-minimal",
    "gdm3",
    "gnome-shell",
    "gnome-session-bin",
    "ubuntu-session",
    "network-manager",
    "polkitd",
    "policykit-1",
    "dbus",
    "dbus-daemon",
    "sudo",
    "sudo-rs",
    "systemd",
    "systemd-resolved",
    "snapd",
    "libc6",
    "bash",
    "dash",
];

/// System parts [`Call::UnmaskUnit`] may unmask.
pub const UNMASKABLE_UNITS: &[&str] = &[
    "systemd-logind.service",
    "dbus.service",
    "NetworkManager.service",
    "systemd-resolved.service",
    "display-manager.service",
    "gdm.service",
    "gdm3.service",
    "snapd.service",
    "snapd.socket",
];

/// The paths in the home folder [`Call::FixHomeOwnership`] may give back, relative to it.
/// `""` is the home folder itself.
pub const HOME_PATHS: &[&str] = &[
    "",
    ".Xauthority",
    ".ICEauthority",
    ".config",
    ".cache",
    ".local",
    ".local/share",
    ".local/share/keyrings",
    ".local/state",
    ".config/dconf",
    ".config/dconf/user",
    ".config/pulse",
    ".cache/dconf",
    ".dbus",
];

/// Ubuntu's mode, owner, and group for the paths [`Call::ResetPermissions`] may set.
pub const SYSTEM_MODES: &[(&str, u32, &str, &str)] = &[
    ("/tmp", 0o1777, "root", "root"),
    ("/var/tmp", 0o1777, "root", "root"),
    ("/", 0o755, "root", "root"),
    ("/usr", 0o755, "root", "root"),
    ("/etc", 0o755, "root", "root"),
    ("/var", 0o755, "root", "root"),
    ("/etc/passwd", 0o644, "root", "root"),
    ("/etc/group", 0o644, "root", "root"),
    ("/etc/shadow", 0o640, "root", "shadow"),
    ("/etc/sudoers", 0o440, "root", "root"),
];

/// Files whose copy [`Call::RestoreBackup`] may put back.
pub const BACKUP_FILES: &[&str] = &[
    "/etc/fstab",
    "/etc/environment",
    "/etc/resolv.conf",
    "/etc/hosts",
];

/// Base snaps [`Call::InstallSnap`] may install.
pub const BASE_SNAPS: &[&str] = &[
    "core", "core18", "core20", "core22", "core24", "core26", "bare",
];

/// Ubuntu's default `PATH` line in `/etc/environment`.
pub const DEFAULT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/games:/usr/local/games:/snap/bin";

impl Call {
    /// True when the step needs the root helper.
    pub fn admin(&self) -> bool {
        !matches!(
            self,
            Call::EmptyTrash
                | Call::ClearThumbnails
                | Call::DockerPruneImages
                | Call::DockerPruneBuildCache
                | Call::StartContainer { .. }
                | Call::StopContainer { .. }
                | Call::RestartContainer { .. }
                | Call::RemoveContainer { .. }
                | Call::RemoveImage { .. }
                | Call::RemoveVolume { .. }
                | Call::RemoveNetwork { .. }
                | Call::DockerPruneNetworks
                | Call::SetStartupApp { .. }
                | Call::EndProcess { .. }
                | Call::SetPowerProfile { .. }
                | Call::SetBatterySaver { .. }
                | Call::SetScreenIdle { .. }
                | Call::SetBatteryIdleSleep { .. }
                | Call::SetKeyboardBacklight { .. }
                | Call::SetRadio { .. }
                | Call::SetWifiPowerSave { .. }
                | Call::RemoveUnusedFlatpaks { system: false }
                | Call::InstallFlatpakRuntime { system: false, .. }
                | Call::UpdateFirmware { .. }
        )
    }
}

/// A time without use in words: "5 minutes", "1 minute", "30 seconds", "90 seconds". Whole
/// minutes only when the time is a whole number of minutes, so a short time never reads as
/// "0 minutes". One wording for the Optimize items, the fix previews, and the fix results.
pub fn idle_words(seconds: u32) -> String {
    let (n, unit) = if seconds.is_multiple_of(60) {
        (seconds / 60, "minute")
    } else {
        (seconds, "second")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// What GNOME may do after some time without use (`sleep-inactive-*-type`).
pub const IDLE_ACTIONS: &[&str] = &[
    "nothing",
    "suspend",
    "hibernate",
    "shutdown",
    "interactive",
    "blank",
    "logout",
];

/// Where "Power saver on battery" is kept for this user: `~/.config/deecure/battery-saver.json`.
/// It holds `{"on": true}` or `{"on": false}`; a missing file means off.
///
/// Always under `HOME`, never `$XDG_CONFIG_HOME`: the app writes it from the desktop session,
/// and the agent reads it from systemd, which can start before the desktop sets that variable.
/// With two different folders the button would say done and nothing would switch.
pub fn battery_saver_file() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(std::path::PathBuf::from(home).join(".config/deecure/battery-saver.json"))
}

/// Is "Power saver on battery" on in this file? A missing or damaged file means off. The one
/// reader for both the agent (which switches the mode) and the fix (which keeps the undo).
pub fn battery_saver_on(file: &std::path::Path) -> bool {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["on"].as_bool())
        .unwrap_or(false)
}

/// One step of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Unique within the plan, such as `apt`.
    pub id: String,
    /// What it does, in a few words.
    pub title: String,
    /// More detail, such as "61 downloaded .deb files".
    pub description: String,
    /// Bytes it frees, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Can it be taken back?
    pub undo: Undo,
    /// Ticked in the preview by default.
    pub checked: bool,
    /// The command, as the user would type it, for the preview.
    pub command: String,
    /// What actually runs.
    pub call: Call,
}

/// Everything a fix will do, shown before anything runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The fix.
    pub action: FixActionId,
    /// Such as "Free up disk space".
    pub title: String,
    /// Such as "Root filesystem ( / )".
    pub subtitle: String,
    /// The finding it fixes, if any; its rule is checked again afterwards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<RuleId>,
    /// The finding's subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The steps, in the order they run.
    pub steps: Vec<Step>,
}

/// What happened to one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepResult {
    /// The step's ID.
    pub id: String,
    /// The step's title.
    pub title: String,
    /// True when it worked.
    pub ok: bool,
    /// What happened, in plain words.
    pub message: String,
    /// The call that takes it back, for steps with a full undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Call>,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Every chosen step worked.
    Succeeded,
    /// A step failed; later steps did not run.
    Failed,
    /// It was taken back.
    Undone,
}

/// One time a fix ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixRun {
    /// Its number in the database; 0 before it is saved.
    #[serde(default)]
    pub id: i64,
    /// The fix.
    pub action: FixActionId,
    /// The plan's title.
    pub title: String,
    /// The finding it was for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<RuleId>,
    /// The finding's subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// When it started.
    pub started_at: Timestamp,
    /// When it finished.
    pub finished_at: Timestamp,
    /// How it ended.
    pub status: RunStatus,
    /// What each chosen step did.
    pub steps: Vec<StepResult>,
}

impl FixRun {
    /// The calls that take this run back, last step first. Empty when nothing can be undone.
    pub fn undo_calls(&self) -> Vec<Call> {
        self.steps
            .iter()
            .rev()
            .filter(|s| s.ok)
            .filter_map(|s| s.undo.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn calls_have_a_stable_shape_and_know_if_they_need_admin() {
        assert_eq!(
            serde_json::to_value(Call::RestartService {
                unit: "cups.service".into()
            })
            .unwrap(),
            json!({"op": "restart_service", "unit": "cups.service"})
        );
        assert_eq!(
            serde_json::to_value(Call::EmptyTrash).unwrap(),
            json!({"op": "empty_trash"})
        );
        assert!(Call::CleanAptCache.admin());
        assert!(!Call::EmptyTrash.admin());
        assert!(!Call::SetBatterySaver { on: true }.admin());
        assert_eq!(
            serde_json::to_value(Call::SetBatterySaver { on: true }).unwrap(),
            json!({"op": "set_battery_saver", "on": true})
        );
        assert!(
            serde_json::from_value::<Call>(json!({"op": "rm_rf", "path": "/"})).is_err(),
            "unknown operations cannot be read"
        );
    }

    #[test]
    fn docker_calls_run_as_the_user_except_starting_and_stopping_docker() {
        let id = "a".repeat(64);
        let stop = Call::StopContainer {
            id: id.clone(),
            name: "pg".into(),
        };
        assert!(!stop.admin());
        assert_eq!(
            serde_json::to_value(&stop).unwrap(),
            json!({"op": "stop_container", "id": id, "name": "pg"})
        );
        let docker = Call::SetDocker {
            running: false,
            start: None,
            before: None,
            was_running: None,
        };
        assert!(docker.admin());
        assert_eq!(
            serde_json::to_value(&docker).unwrap(),
            json!({"op": "set_docker", "running": false})
        );
        assert_eq!(
            serde_json::to_value(Call::SetDocker {
                running: false,
                start: Some(DockerStart::Off),
                before: Some(DockerStart::OnUse),
                was_running: Some(true),
            })
            .unwrap(),
            json!({"op": "set_docker", "running": false, "start": "off", "before": "on_use", "was_running": true})
        );
        assert!(is_docker_id(&id));
        for bad in [
            "",
            "pg",
            &"a".repeat(12),
            &"A".repeat(64),
            &format!("-{}", "a".repeat(63)),
        ] {
            assert!(!is_docker_id(bad), "{bad}");
        }
        assert!(is_image_id(&format!("sha256:{id}")));
        assert!(!is_image_id(&id));
        for good in ["postgres:16", "ghcr.io/org/app:1.2", "redis"] {
            assert!(is_image_ref(good), "{good}");
        }
        for bad in ["", "-f", "--force", "a b", "x;rm"] {
            assert!(!is_image_ref(bad), "{bad}");
        }
        for good in ["pgdata", "app_db-1.data", &"a".repeat(64)] {
            assert!(is_volume_name(good), "{good}");
        }
        for bad in ["", "-f", "../x", "a/b", ".hidden", "a b"] {
            assert!(!is_volume_name(bad), "{bad}");
        }
        assert!(
            !Call::RemoveVolume {
                name: "pgdata".into()
            }
            .admin()
        );
        assert!(!Call::DockerPruneNetworks.admin());
    }

    #[test]
    fn undo_runs_last_step_first_and_skips_failures() {
        let step = |id: &str, ok: bool, undo: Option<Call>| StepResult {
            id: id.into(),
            title: id.into(),
            ok,
            message: String::new(),
            undo,
        };
        let run = FixRun {
            id: 1,
            action: FixActionId::new("services.disable").unwrap(),
            title: "x".into(),
            rule: None,
            subject: None,
            started_at: Timestamp(0),
            finished_at: Timestamp(1),
            status: RunStatus::Failed,
            steps: vec![
                step("a", true, Some(Call::SetFirewall { on: false })),
                step(
                    "b",
                    true,
                    Some(Call::SetServiceEnabled {
                        unit: "x.service".into(),
                        enabled: true,
                    }),
                ),
                step("c", false, Some(Call::EmptyTrash)),
            ],
        };
        assert_eq!(
            run.undo_calls(),
            [
                Call::SetServiceEnabled {
                    unit: "x.service".into(),
                    enabled: true
                },
                Call::SetFirewall { on: false }
            ]
        );
    }
}
