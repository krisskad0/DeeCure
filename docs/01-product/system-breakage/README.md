# What can break the system

[Docs](../../README.md) › [Product](../README.md)

**Status: approved and built (2026-12-22).** The checks run in the agent's `Integrity` collector every 15 minutes (and on every recheck), in their own task, so the first result after start never waits for them; the rules are in `rules/`, the help pages in `kb/topics/`. The pages below still show the plan as it was written; [What was built](#what-was-built) lists each warning and where the build differs from the plan.

The [health warnings](../health-warnings.md) watch the hardware, the disks, power, the network, and security. This catalog adds the other big cause of a broken Ubuntu: **software that was removed, replaced, or set up wrong**. Examples: the system Python was removed or swapped, `/etc/fstab` names a disk that is gone, files in the home folder belong to root after a `sudo` mistake, or a software source for another Ubuntu release was added.

## Rules for every check

1. **Broken, not different.** A server with no desktop, or a computer without Snap, is a choice, not a problem. A check fires only when a part is **in use and broken**, or **was there and is gone** (the timeline shows when).
2. **Compare with Ubuntu's own default for this release**, read from the computer (dpkg, apt, `/usr/share/distro-info`), not from a fixed list where that can be avoided.
3. **Show the evidence:** the file and line, the package, or the command that shows it, and the change in the timeline just before it started ([What changed before it broke](10-what-changed.md)).
4. **Read only.** Checks never change anything. Most need no password; a few use the helper's daily admin read (`deecure-health.timer`), marked "Admin read".
5. **Fixes put Ubuntu's default back**, with the usual preview and the exact command. Never `--force`, never a guess. Where a fix could lock the person out (such as `sudoers`), DeeCure shows the problem and the safe steps instead of changing it.
6. **Levels:** **Critical** = the computer may not start, sign in, connect, or install updates. **Warning** = a part is broken now. **Info** = worth knowing, nothing is broken yet.
7. **One cause, one warning.** When the system Python is gone, DeeCure says that once, not also "a service failed" for every Python service.

## Columns

- **Data:** "Read today" = the agent already reads it. "New" = a new read-only reading, no password. "Admin read" = read once a day by the helper as root.
- **Fix:** "Exists" = a fix DeeCure has today. "New" = a new fix. "New helper" = it needs a new root action, which needs the two-person review.
- "To check on 24.04 and 26.04" marks a method that must be tried on both releases before it is built.

## Pages

| File | What it covers |
| --- | --- |
| [01-core-packages.md](01-core-packages.md) | Python, the desktop, sudo, NetworkManager, and core libraries removed or replaced |
| [02-package-system.md](02-package-system.md) | apt and dpkg: broken dependencies, bad or old software sources, expired keys, held packages, pip in the system Python |
| [03-boot.md](03-boot.md) | `/etc/fstab`, missing start-up files for a kernel, drivers not built for the next kernel, the start-up target, masked units |
| [04-sign-in-and-desktop.md](04-sign-in-and-desktop.md) | Sign-in loops, root-owned files in home, a missing shell, a broken `PATH`, the desktop crashing |
| [05-admin-rights.md](05-admin-rights.md) | No admin account left, a broken `sudoers`, `sudo` without its special permission |
| [06-system-files.md](06-system-files.md) | Wrong permissions on system folders, programs and libraries in `/usr/local` that hide the system's own, `ld.so.preload`, broken alternatives |
| [07-network.md](07-network.md) | NetworkManager turned off, a broken DNS set-up, `/etc/hosts` without the computer's name |
| [08-versions-and-kernel.md](08-versions-and-kernel.md) | A release past its support, the running kernel's files removed, no spare kernel |
| [09-snap-and-flatpak.md](09-snap-and-flatpak.md) | snapd stopped while snap apps (such as Firefox) are installed |
| [10-what-changed.md](10-what-changed.md) | Linking each problem to the change just before it, and the page that shows it |

## What was built

| Page | Warnings (rule ids) | Fixes |
| --- | --- | --- |
| [01](01-core-packages.md) | `packages.python_missing`, `packages.python_swapped`, `packages.local_python`, `packages.desktop_removed`, `packages.core_removed`, `packages.core_foreign`, `packages.required_missing` | `packages.restore` puts back a removed core package (and `python3-minimal` with `python3`) |
| [02](02-package-system.md) | `packages.broken_dependencies`, `packages.source_error`, `packages.upgrade_stopped`, `packages.source_other_release`, `packages.source_key`, `packages.lists_old`, `packages.held_security`, `packages.pip_system` | `packages.fix_dependencies`, `packages.disable_source`, `packages.finish_upgrade`, `packages.refresh_lists`, `packages.unhold` |
| [03](03-boot.md) | `storage.fstab_error`, `system.initrd_missing`, `system.kernel_files_removed`, `system.dkms_next_kernel`, `system.boots_to_text`, `services.core_masked`, `system.grub_missing_kernel` | `storage.fstab_nofail`, `system.build_initramfs`, `system.set_graphical_target`, `services.unmask`, `system.update_grub` |
| [04](04-sign-in-and-desktop.md) | `accounts.home_root_owned`, `accounts.shell_missing`, `accounts.login_file_error`, `accounts.path_broken`, `system.environment_file`, `system.desktop_crashing`, `services.login_screen_failed` | `accounts.fix_home_owner`, `accounts.reset_shell`, `system.reset_environment` |
| [05](05-admin-rights.md) | `accounts.no_admin`, `accounts.sudoers_broken`, `accounts.sudo_broken`, `accounts.lost_admin` | `accounts.disable_sudoers_file` (only for a file in `/etc/sudoers.d`; it is not turned back on while it still has an error) |
| [06](06-system-files.md) | `security.system_permissions`, `system.local_shadow`, `system.local_library`, `security.ld_preload`, `system.alternative_broken`, `security.core_files_changed` | `security.reset_permissions`, `system.fix_alternative` |
| [07](07-network.md) | `network.manager_off`, `network.dns_broken`, `network.hosts_name`, `network.netplan_error` | `network.start_network_manager`, `network.reset_dns`, `network.add_hosts_name` |
| [08](08-versions-and-kernel.md) | `system.release_eol`, `system.no_spare_kernel` | |
| [09](09-snap-and-flatpak.md) | `packages.snapd_off`, `packages.snap_base_missing`, `packages.snap_changes_failing`, `packages.flatpak_runtime_missing` | `packages.start_snapd`, `packages.install_snap_base`, `packages.install_flatpak_runtime` |

Every new root action is in the helper (`crates/deecure-helper/src/repair.rs` and `actions.rs`) and its polkit policy, so it needs the two-person review before a release.

## Where the build differs from the plan

- **One cause, one warning (rule 7) is only partly built.** `services.unit_failed` no longer fires for the sign-in screen (it has its own Critical warning). `system.local_shadow` skips `python3` and `pip3` (the Python warnings cover them). `packages.source_other_release` stays quiet for Ubuntu's own sources while a release upgrade has stopped. `network.offline` and `network.no_internet` are unchanged.
- **A core part from outside Ubuntu** has no automatic downgrade. The warning shows the source, and the help page gives the `ppa-purge` steps.
- **A required package is missing** fires only when the timeline shows it was installed before, so a custom server is not flagged.
- **Packages from no source** is folded into `packages.core_foreign` (core packages only).
- **Package lists not refreshed** got a fix: refresh the lists now.
- **Keys:** only keys named by `signed-by=` in a source are checked.
- **fstab:** lines with `nofail` or `noauto` and missing mount folders are skipped; lines that do not parse count.
- **The release upgrade stopped** is seen when Ubuntu's sources name a newer release than `/etc/os-release` (the upgrade log is not read).
- **The desktop keeps crashing** counts crash events for GNOME Shell, the display manager, Xwayland, and the session programs in the last hour.
- **Core package files changed** runs once a day, not once a week, and adds `/etc/group` to the account files checked.
- **`/etc/hosts`** is checked with `getent hosts <computer name>`.
- **The admin reads** (`sudoers`, admin accounts, netplan, GRUB) come from the helper's daily read in `/run/deecure/admin-health.json`, which counts for at most 3 days.
- **What changed before it broke:** the window is the hour before the warning started to 15 minutes after it. "Put back" is not built: the warning's own fix puts Ubuntu's default back instead.
- **Choices are Info, not warnings** (owner decision, 2026-12-22): a check for something people often do on purpose shows as Info, which takes no points off the Health Score, and its text says that this is fine if it was done on purpose. There is no button to hide one item; a whole warning can still be turned off in Settings. This covers an outside maker's source for another release, a held package, pip in the system Python, a core part from a PPA, and a text start. Ubuntu's own source for another release and a core part from no source stay Warnings. The removed desktop package, `ld.so.preload`, and a release past its support stay Warnings, because the risk is real even when it was done on purpose.
- **The overview page** is named **System Check** (Overview › System Check), not "System health".
