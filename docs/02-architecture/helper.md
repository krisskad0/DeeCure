# Admin helper (deecure-helper)

[Docs](../README.md) › [Architecture](README.md)

The helper is the only part that runs as root, so it is kept small and strict.

1. It is **started by D-Bus only when needed**, and exits after 2 minutes of no use.
2. It offers a **fixed list of actions**. It never runs a free-form command. Examples:
   - `ReadSmart(device)`, `ReadFirewall()`, `ListAllCrontabs()`, `ReadShadowStatus()`
   - `CleanAptCache()`, `VacuumJournal(size)`, `RemoveSnapRevision(name, rev)`
   - `RestartService(unit)`, `DisableService(unit)`, `EnableFirewall()`, `RemoveOldKernels(keep=2)`
3. Each action has a **polkit rule**. Read actions use `auth_admin_keep`, so one password covers a few minutes. So do a few low-risk writes with a full undo (the APT cache, the log size, the battery charge limits and charge mode). polkit keeps a password per action, so the charge limits and the charge mode share one action, `set-battery-charging`: a Dell needs both for one limit, and the user types the password once. Risky write actions ask every time.
4. The helper checks every input (for example, a service name must exist) and writes every call to an audit log.

## What is built

The code is `crates/deecure-helper`. It is installed as `/usr/libexec/deecure/deecure-helper` and never started by the package: D-Bus starts it on the first call (`io.github.krisskad0.DeeCure.Helper`, object `/io/github/krisskad0/DeeCure/Helper`, interface `io.github.krisskad0.DeeCure.Helper1`).

| Method | What it does |
| --- | --- |
| `Run(call)` | One admin fix step: a JSON fix call (`deecure_core::fix::Call`). Unknown operations cannot be read; user-level operations are refused. While it runs, every command and every line it prints (and DeeCure's own lines, such as "Downloading …" for an update) go back as `Output(text)` signals, a few lines per signal. They are sent to the caller only (a unicast signal to its bus name), never broadcast. apt also gets `-o APT::Status-Fd=1`, so the window can show its percent; those status lines stay out of the step's message. The caller shows only signals from the helper name's owner. An older app ignores them; an older helper sends none, and the step works the same (`crates/deecure-helper/src/stream.rs`). |
| `Read(what, arg)` | An admin read-out from a fixed list (below). Unknown names, and an argument where none is taken, are refused. |
| `Version` (property) | The helper's version, no approval needed |

All read-outs share one polkit action, `io.github.krisskad0.deecure.read` (approval kept for a few minutes). They change nothing.

| Read-out | Reads | Checks and limits |
| --- | --- | --- |
| `smart` | `smartctl -j -a /dev/<disk>` | Disk name: `sd` plus 1-3 letters, `nvmeXnY`, or `mmcblkX`; nothing else |
| `self_tests` | `smartctl -j -l selftest /dev/<disk>`, summed up: each test's kind, result, and drive hour, and the test running now | As `smart` |
| `nvme` | `nvme id-ctrl`, `id-ns`, `fw-log` with `--output-format=binary`, decoded by the NVMe specification's offsets: firmware slots and versions, block formats, power states, temperature limits, write cache. The serial number is left out. | An NVMe disk name; its controller (`nvme0` from `nvme0n1`) comes from the checked name. Needs `nvme-cli`. |
| `memory_slots` | `dmidecode -t 16 -t 17`: the board's most memory, slot count, error correction, and each slot (size, type, form factor, rated and running speed, bank, part) | Arrays for video memory are left out |
| `slots_ports` | `dmidecode -t 8 -t 9`: each port connector (internal and outside names, connector type, port type) and each expansion slot such as PCIe or M.2 (name, type, in use or available, length, bus address), for Hardware › All Parts | The maker writes this table, so it may be missing or not complete; the app says so |
| `bios_settings` | Every `/sys/class/firmware-attributes/<interface>/attributes/<setting>`: value, default, allowed values or range; and `authentication/{Admin,System}/is_enabled` | Folder names must be plain (letters, digits, `_.-`); one line of at most 512 bytes per file. Password files are never opened. |
| `firewall_rules` | `ufw status verbose` | - |
| `crontabs` | Each file in `/var/spool/cron/crontabs` | - |
| `accounts` | Password status from `/etc/shadow` for human accounts | Hashes never leave the helper |
| `serial` | `/sys/class/dmi/id/product_serial` | - |
| `power_meters` | Each `/sys/class/powercap/intel-rapl:*` zone's `energy_uj`, twice, one second apart: watts per zone (a wrapped counter is corrected with `max_energy_range_uj`) | Zone names `intel-rapl:` plus digits and `:`; the MMIO copy of the package counter is left out |
| `low_power` | `/sys/kernel/debug/pmc_core/{slp_s0_residency_usec,package_cstate_show,substate_residencies}` and `amd_pmc/s0ix_stats`, as name and number pairs | Only these four files |
| `sudo_rules` | `/etc/sudoers` and the files sudo reads from `/etc/sudoers.d` (plain files, names without `.` or a closing `~`): each rule with who it is for, and whether it allows everything or skips the password | Comments removed (`#1000` stays a user ID), continued lines joined |
| `ssh_server` | `sshd -T` (the settings the server really uses) and the weak ones: empty passwords, root with a password, passwords at all, many tries, X11, old ciphers, MACs, and key exchanges | Not installed: says so. If `sshd` refuses, its first error line is returned. |
| `wakeups` | `sched_wakeup` counted per thread for 5 seconds with a tracing histogram, then added up per process (`/proc/<tid>/status`); the 40 busiest | It uses a tracing instance of its own (`instances/deecure-<pid>`), never the main trace; it refuses one that exists already, and removes its trigger and the instance in every case. Each count first removes `deecure-<pid>` instances whose helper is gone (stopped while counting). The event only feeds the histogram: nothing goes to a trace buffer. |

| Admin operation | Runs | Checks |
| --- | --- | --- |
| `clean_apt_cache` | `apt-get clean` | - |
| `vacuum_journal` | `journalctl --vacuum-size=<N>M` | 50-10000 MB |
| `remove_snap_revision` | `snap remove <name> --revision=<rev>` | Name and revision pattern; it must be an **old** revision: disabled, of a snap that has a revision in use. A snap someone turned off shows its only revision as disabled; removing it would remove the snap, so it is refused (`deecure_core::cleanup::old_snap_revisions`) |
| `autoremove` | `apt-get -y <keep config> autoremove` | A dry run (`apt-get -s autoremove`) first; refused when it would remove a package sign-in, the desktop, the network, or admin rights need (`PROTECTED_PACKAGES`: the desktop meta packages, GNOME Shell and session, display managers, NetworkManager, wpasupplicant, systemd, sudo, polkit, D-Bus, the SSH server, the boot loader) or the running kernel. After its meta package is removed by mistake, plain autoremove removes the whole desktop. |
| `purge_residual` | `apt-get -y <keep config> purge -- <packages>` | Package names; each must be in the "config files only" state, and its removal script must be safe to run (`deecure_core::cleanup::purge_risk`: it must not delete `/var/lib/docker`, and must not turn off a systemd unit that exists again) |
| `upgrade_packages` | `apt-get -y <keep config> --no-remove install --only-upgrade -- <packages>` | Package names; each must be installed. `--no-remove`: an upgrade that would remove another package stops instead. |
| `set_firewall` | `ufw allow OpenSSH` (only when the SSH server is installed and set up), then `ufw --force enable` / `ufw disable` | ufw installed. Someone signed in over SSH stays connected. |
| `restart_service` | `systemctl restart -- <unit>` | Unit pattern; it must exist. Never units whose restart ends the session (D-Bus, logind, polkit, display managers, `user@`, `getty@`). |
| `set_service_enabled` | `systemctl enable/disable --now -- <unit>` | As above, and timers too (`<name>.timer`, such as `fstrim.timer`; restarting stays for services only); essential units can never be turned off: D-Bus, logind, journald, udev, resolved, networkd, display managers (GDM, LightDM, SDDM), AccountsService, polkit, NetworkManager, wpa_supplicant, SSH, UDisks, and per-user and console units |
| `set_docker` | `systemctl start/stop -- docker.socket docker.service`; with a start mode first `systemctl enable` (at boot) or `disable` (never) for both, or for "when used" `disable -- docker.service` then `enable -- docker.socket` | `docker.service` must exist; the socket only when it exists. Any start mode goes with either running state, so an undo can put back exactly what was there. "When used" needs the socket. No unit name comes from the caller |
| `remove_kernels` | `apt-get -y purge -- linux-image-…` | Version pattern; never the running or newest kernel; at least two are always kept |
| `set_battery_action` | Edits `/etc/UPower/UPower.conf`, then `systemctl try-restart upower` | PowerOff, Hibernate, or HybridSleep at 1-20%. If a later step fails, the file is put back. Returns the old values for undo. |
| `set_charge_limits` | Writes `/sys/class/power_supply/<battery>/charge_control_{start,end}_threshold` | Battery name pattern (`BAT0`, `BATT`, `CMB0`) and `type` is `Battery`; stop 20-100%; start below stop, and only when the battery has a start limit; written in an order that never puts start at or above stop. Returns the old limits for undo. |
| `set_charge_mode` | Writes `…/<battery>/charge_types` | The mode must be one the battery lists. Returns the old mode. |
| `set_turbo` | Writes `/sys/devices/system/cpu/intel_pstate/no_turbo` or `…/cpufreq/boost` | One of the two must exist. Returns the old state. |
| `set_device_wakeup` | Writes `/sys/devices/<device>/power/wakeup` | Path pattern (letters, digits, `:._-/`, no `..`, not absolute); it must resolve inside `/sys/devices` after links and have the file. The lid, power and sleep buttons, the built-in keyboard (i8042, serio), and USB keyboards are never stopped from waking the computer. Returns the old value. |
| `set_device_power_saving` | Writes `/sys/devices/<device>/power/control` (`auto` or `on`) | As above; keyboards, mice and other input (USB class 03), sound devices (USB class 01, PCI class 04), and Bluetooth radios (USB class e0) never get power saving. Returns the old value. |
| `set_battery_cpu_limit` | Writes `/sys/devices/system/cpu/cpufreq/policy*/scaling_max_freq` | 30-99% of each policy's `cpuinfo_max_freq`, never below `cpuinfo_min_freq`, and only on battery: on mains, or with no limit, it writes the full speed. On battery means a system battery is there and no mains or USB charger is online (a mouse's own battery does not count); a computer without a battery or charger listed is never slowed down. Returns the limit kept before. |
| `set_aspm_policy` | Writes `/sys/module/pcie_aspm/parameters/policy` | The policy must be one the kernel lists. `keep: false` is for this session only. Returns the old policy. |
| `set_battery_turbo` | Writes `no_turbo` or `boost` for the power source now | On battery the rule; on mains the kept turbo setting, or on. Kept, and set again by the udev rule and at boot. Returns the rule kept before. |
| `set_zswap` | Writes `/sys/module/zswap/parameters/enabled` (`Y` or `N`) | The file must exist. Kept after restart. Returns the old state. |
| `set_disk_scheduler` | Writes `/sys/block/<disk>/queue/scheduler` | `sd`, `hd`, or `vd` plus 1-3 letters; the disk must spin (`rotational` is 1); the scheduler must be one it lists. Kept after restart, and skipped at boot when a different drive (by `wwid` or model) has that name. Returns the old scheduler. |
| `set_journal_cap` | Writes `/etc/systemd/journald.conf.d/50-deecure-size.conf` (`SystemMaxUse=`), then `journalctl --vacuum-size` | 100-10000 MB, or none to remove the file. journald is never restarted: the cap applies to new logs after the next restart. If the command fails, the file is put back. Returns the old cap. |
| `set_file_watch_limit` | Writes `/etc/sysctl.d/60-deecure-inotify.conf`, then `sysctl -w fs.inotify.max_user_watches=` | 8192-4194304. Returns the old file value, or the value from before. |
| `set_snap_retain` | `snap set system refresh.retain=<n>` | 2-20. Returns the old setting, or, when none was set, the most versions any snap keeps now. |
| `remove_unused_flatpaks` (system) | `flatpak uninstall --unused --system -y --noninteractive` | Flatpak installed. The user installation runs without the helper. |
| `finish_package_setup` | `dpkg --force-confdef --force-confold --configure -a` | Keeps changed settings files, as apt does. |
| `install_packages` | `apt-get -y <keep config> --no-remove install -- <packages>` | 1-5 package names, each a hardware video driver (`intel-media-va-driver`, `intel-media-va-driver-non-free`, `i965-va-driver`, `mesa-va-drivers`) or one `ubuntu-drivers list` offers for this computer. |
| `rebuild_dkms` | `dkms autoinstall -k <kernel>` | Kernel version pattern; it must be installed (with `/boot/vmlinuz-<kernel>`); DKMS installed. |
| `restore_packages` | `apt-get -y <keep config> --no-remove install --reinstall -- <packages>` | 1-5 package names, each in `RESTORABLE_PACKAGES` (python3, the desktop, sudo, NetworkManager, polkit, D-Bus, systemd, snapd, libc6, bash, dash, ...) or `Priority: required` in this release (`apt-cache show`). `--no-remove`: apt stops instead of removing anything. |
| `fix_broken_dependencies` | `apt-get -y <keep config> -f install` | A dry run first (`apt-get -s -f install`); refused when it would remove a protected or core package. |
| `refresh_package_lists` | `apt-get update` | No input. |
| `set_package_hold` | `apt-mark hold` or `unhold -- <package>` | Package name pattern; it must be installed. Returns the opposite for undo. |
| `set_apt_source` | Renames `/etc/apt/sources.list.d/<file>` to `<file>.disabled`, or back | A plain file name (no path, no leading dot or dash) ending in `.list` or `.sources`; a plain file, not a link; the new name must be free. Returns the opposite for undo. |
| `set_fstab_nofail` | Adds `nofail` to the options of the one `/etc/fstab` line for a mount point, then `systemctl daemon-reload` | Never `/`, `/usr`, `/var`, `/boot`, `/boot/efi`, or `/home`; exactly one line must name it. A copy of the file goes to `/var/lib/deecure/backup` (mode 0600) for the undo (`restore_backup`). |
| `build_initramfs` | `update-initramfs -c -k <kernel>` (`-u` when the file exists) | Kernel version pattern; it must be installed. |
| `set_default_target` | `systemctl set-default <target>` | `graphical.target` or `multi-user.target`. Returns the target before for undo. |
| `unmask_unit` | `systemctl unmask -- <unit>` | One of `UNMASKABLE_UNITS`: logind, D-Bus, NetworkManager, systemd-resolved, the display manager, snapd. |
| `update_grub` | `update-grub` | GRUB installed. |
| `reset_environment_path` | Writes `/etc/environment` with Ubuntu's `PATH` line, `export` words dropped, and lines with `$` turned into comments | A copy is kept for the undo. |
| `set_alternative_auto` | `update-alternatives --auto <name>` | A plain name with `/var/lib/dpkg/alternatives/<name>`. |
| `fix_home_ownership` | Gives the caller's paths in `HOME_PATHS` (`~`, `~/.config`, `~/.cache`, `~/.local`, `~/.Xauthority`, `~/.ICEauthority`, `~/.dbus`, `~/.config/dconf`, ...) back to the caller, and what root owns inside the ones root owns | The user comes from the caller's UID, never from the call; never root. Every step opens folders with links never followed (`openat`, `O_NOFOLLOW`), stays on one disk, skips files with more than one hard link, and stops after 200,000 entries. |
| `reset_shell` | `usermod -s /bin/bash -- <caller>` | The caller's own account, from the UID; never root. |
| `set_sudoers_file` | Renames `/etc/sudoers.d/<file>` to `<file>.disabled` (sudo skips names with a dot), or back | A plain name without a dot, not `README`. Turning one back on is refused while `visudo -c -f` still finds an error. Returns the opposite for undo. |
| `reset_permissions` | `lchown` and `chmod` of one path | One of `SYSTEM_MODES` (`/tmp`, `/var/tmp`, `/`, `/usr`, `/etc`, `/var`, `/etc/passwd`, `/etc/group`, `/etc/shadow`, `/etc/sudoers`) with Ubuntu's mode and owner; never a link; never recursive. |
| `reset_resolv_conf` | Points `/etc/resolv.conf` to `../run/systemd/resolve/stub-resolv.conf` | systemd-resolved's stub file must exist. The old file or link is kept for the undo. |
| `add_hosts_name` | Adds `127.0.1.1 <host name>` (and `127.0.0.1 localhost` when missing) at the top of `/etc/hosts` | The host name comes from `/etc/hostname`, never from the call, and must be a valid name. A copy is kept for the undo. |
| `restore_backup` | Puts back the copy one of the edits above kept | One of `/etc/fstab`, `/etc/environment`, `/etc/resolv.conf`, `/etc/hosts`; the copy is removed after. |
| `install_snap` | `snap install <base>` | One of `core`, `core18`, `core20`, `core22`, `core24`, `core26`, `bare`. |
| `install_flatpak_runtime` (system) | `flatpak install --system -y --noninteractive -- <runtime>` | A runtime ref (`name/arch/branch`). The user installation runs without the helper. |
| `install_update` | Downloads a release from DeeCure's GitHub release page, then `apt-get -y --no-install-recommends install -- <packages>` | A version, newer than the installed one; HTTPS only to the release page built from it; each package listed in the release's `SHA256SUMS` with a safe name, its checksum matching, and its own name, version, and architecture as expected ([Updates](updates.md)) |
| `set_auto_update` | Writes or removes `/etc/deecure/update.json` | A daily or weekly check; returns the old settings for undo. `deecure-update.timer` runs `deecure-helper --auto-update`, which uses the file only when root alone can change it ([Updates](updates.md)) |
| `set_lid_action` | Writes `/etc/systemd/logind.conf.d/50-deecure-lid.conf` (`HandleLidSwitch`, `HandleLidSwitchExternalPower`), or removes it when both are `default` | Each value is `suspend`, `lock`, `ignore`, `poweroff`, or `default`; nothing else can reach the file. logind reads it when it starts, so it applies after the next restart: the helper never restarts logind, which would end the desktop session. Returns the values the file had. |
| `set_suspend_mode` | Writes `/sys/power/mem_sleep` | The type must be one the computer lists. `keep: false` is for this session only. Returns the old type. |

The power calls write one value to each checked file; they run no program. All of them go through a test root in the unit tests (`crates/deecure-helper/src/power.rs`), never the real `/sys`: a container shares the host's kernel, so a container test could change the real computer.

### Daily health reads

Some health warnings need admin reads: a drive wearing out, SSH letting root sign in with a password, and four [system-breakage checks](../01-product/system-breakage/README.md) (a sudoers mistake, no admin account, a netplan error, a boot menu that names a missing kernel). `deecure-health.timer` (enabled by the package; 15 minutes after boot, then daily) runs `deecure-helper --health-reads` as root, with no password:

- It must run as root. It reads `smartctl -j -a` for each internal disk (`/sys/block/*` with `removable` 0 and a checked disk name), `sshd -T`, `visudo -c`, `/etc/shadow` (only to count), `netplan get`, and `/boot/grub/grub.cfg`.
- Only the sums go to `/run/deecure/admin-health.json` (mode 0644, written in one step): per drive the life used, NVMe critical warning flags, media errors, replaced and unreadable sectors, and the drive's own verdict; whether SSH lets root sign in with a password; up to 5 error lines of `visudo -c`; how many accounts in the sudo or admin group have a password, and whether root is locked; the first error line of `netplan get`; and the kernel files the boot menu names that are not in `/boot`. No settings, no sudo rules, no serial numbers, no account names, no password hashes.
- The agent reads the file every minute and uses it while it is under 3 days old. Only root can write `/run/deecure`. No answer (no `smartctl`, `sshd` refusing) means no warning, never "healthy".
- The service is locked down like `deecure-power.service` (read-only system, no network, low priority), except that `smartctl` keeps `CAP_SYS_ADMIN` and `CAP_SYS_RAWIO` to ask the drives. Each run writes an audit line.

### Kept after restart

Linux forgets charge limits, turbo, and device power settings at every start. The helper keeps them (`crates/deecure-helper/src/saved.rs`):

- After a power call works, it is saved in `/etc/deecure/power.json` (root only can change it), one entry per setting: `charge_limits:<battery>`, `charge_mode:<battery>`, `turbo`, `wakeup:<device>`, `power_saving:<device>`, `battery_cpu_limit`, `aspm_policy`, `suspend_mode`. Each entry has the change, the value before the first change, and the device's vendor and product (`idVendor:idProduct` or `vendor:device`) or the battery's model.
- Setting a value back to the one before the first change removes its entry; the last one removes the file. No other call is ever saved.
- The PCIe policy and the suspend type are risky on some hardware, so they are tried first (`keep: false`): never saved, and a restart puts them back. **Keep** sends the same value with `keep: true`, which saves it. Trying another value stops keeping the old one.
- The CPU limit depends on the power source, so `90-deecure-power.rules` (udev) runs `deecure-helper --power-source-changed` when a mains or USB charger changes. It returns at once when no limit is kept, uses the file only under the same root-only rule, and writes an audit line.
- At the same charger change, it also sets a kept charge limit or charge mode again, but only when the battery no longer has it (some firmware forgets a limit or switches the charge mode). When the value is still there, nothing is written. It uses the same checks as at boot, so a different battery is skipped.
- Some firmware keeps other charge limit numbers than asked, with no error (Dell keeps a start of 50-95% and a stop of 55-100%, at least 5 apart). After each charge limit write the helper reads the numbers back, keeps the ones the firmware keeps, and says so in the result. Otherwise the kept value would never match, and it would be written again at every charger change.
- At boot, `deecure-power.service` (enabled by the package, skipped while the file does not exist) runs `deecure-helper --apply-saved`. It uses the file only when it is a plain file owned by root that no one else can write. Every entry goes through the same checks as a change from the app; a device setting is skipped when a different device is in that place. Batteries and devices that are not there yet are waited for up to 20 seconds. The unit is `Type=exec`, so this never holds up the boot, and it runs with no extra powers, no network, and a read-only system except `/sys`, `/run/deecure`, and `/var/log/deecure`.
- Each result (setting, change tried, done or why not) goes to `/run/deecure/power-boot.json` and the audit log. The app shows the list with this start's result in Power › Power Profile.
- **A start that froze:** the riskier kept settings (PCIe power saving policy, suspend type, device power saving, compressed swap) can make some computers freeze. While one is in effect, `/var/lib/deecure/power-applied` exists; a normal shutdown removes it (`ExecStop=deecure-helper --power-stopped`, the unit stays active with `RemainAfterExit=yes`). If it is still there at the next start (a freeze and a forced power-off), those settings are skipped once, with the reason; charge limits, turbo, and the rest still apply. They come back at the start after that unless the user turns them off.
- **Escape hatch:** `deecure.nosaved` on the kernel command line (press `e` in the boot menu and add it to the `linux` line) skips every kept setting for that start.
- Purging the package removes `/etc/deecure/power.json`, the lid drop-in, `/run/deecure`, and `/var/log/deecure`.

`<keep config>` is `-o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold`: when a package asks whether to keep a settings file the user changed, the user's file is kept. Nobody can answer the question here, and without it the package stops half configured.

How every call is handled:

1. The caller's user ID is looked up on the bus.
2. polkit is asked, with user interaction allowed (the password box). Each operation has its own polkit action, `io.github.krisskad0.deecure.<operation>` (policy: `packaging/helper/`). Reads and cache cleaning keep the approval for a few minutes; changes ask every time.
3. Inputs are checked against strict patterns **and** the live system.
4. Programs run with a fixed argument list and a clean environment (`PATH=/usr/sbin:/usr/bin:/sbin:/bin`, `LC_ALL=C`), never through a shell. One write at a time.
5. A JSON line goes to `/var/log/deecure/helper.log`: time, caller, operation, inputs, and result.
6. After 2 minutes without calls (and no write running), the helper exits.

The service (`packaging/helper/deecure-helper.service`) keeps home folders read-only, a private `/tmp`, the clock and hostname protected, and limits on address families, personality, and realtime. It does **not** set `ProtectKernelModules`, `ProtectKernelLogs`, or `ProtectSystem`: they make `/lib/modules` (or all of `/usr`) read-only for everything the helper starts, so a kernel update or the removal of an old kernel fails half way through apt (this happened with the 0.1.0-alpha.6 helper).

## Tests

- Unit tests: command building, every refusal (shell characters, paths, missing units, essential units, the running kernel, wrong package states), the UPower edit, and literal arguments.
- `make helper-test` (also in CI): a clean Ubuntu container with a real system D-Bus and polkit. An approved user cleans the apt cache; a bad unit name, an unknown operation, and a user-level call are refused; an unapproved user is denied; a failed step puts `UPower.conf` back; the audit log records everything and never a password hash; `--apply-saved` refuses a settings file others can write and a run without root, and reports a battery that is not there without writing anything; the unit has nothing that makes `/lib/modules` read-only.
- `make docker-systemd-test`: a container with systemd booted, and stand-in `docker.service` and `docker.socket` units. Through the real helper, D-Bus, and polkit: stop and start Docker now, turn it off and on by start mode, and each undo, checked with `systemctl` after every call; the socket is stopped with the service, so nothing starts Docker again; "when used" without a socket, and no Docker at all, are refused.
- Not yet: apply → verify → undo of every fix in a full VM, and the security review by two people (Phase 2 tasks 7 and 9).

