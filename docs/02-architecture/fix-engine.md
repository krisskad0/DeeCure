# Fix engine and undo

[Docs](../README.md) › [Architecture](README.md)

Every fix follows the same five steps:

1. **Plan:** list the steps, commands, admin needs, and undo type.
2. **Preview:** the user sees everything and can untick steps.
3. **Protect:** DeeCure saves an undo point first (see table).
4. **Apply:** it runs the steps (admin steps through the helper) and stops on the first failure. It runs in the background: the window shows a progress bar and every line the commands print, and the person can keep using DeeCure ([Running a fix](../03-ui-design/04-behavior/fixes.md#running-a-fix)).
5. **Verify:** it re-runs the rule. If the problem is still there, it says so honestly.

| Undo type | Meaning | Example |
| --- | --- | --- |
| **Full undo** | DeeCure can put it back exactly | Disable a service → re-enable; edit a config → restore the saved copy |
| **No undo needed** | The thing rebuilds itself | Clear apt cache, thumbnails |
| **No undo** | It is gone for good, and the user is warned clearly | Empty Trash, remove old snap versions |
| **System snapshot** | Used for big changes when Timeshift or Btrfs is present | Remove old kernels |

## What is built

```
agent (user service)        desktop app / CLI (in the session)        deecure-helper (root)
fix_plan ──► Plan  ───────► preview, untick steps
                             fix_apply(task): user steps run here
                                    admin steps ─── D-Bus + polkit ──► check, run, audit
                             live lines ◄────── Output signals ◄────── (to the caller only)
                             fix-output, fix-progress events (marked with the task) ──► progress bar, output
fix_record ◄── FixRun ◄───── results (with undo calls)
  saves it, re-checks the rules now
fix_runs / fix_undone ◄───── Activity › DeeCure Actions, Backups › Restore Points, `deecure undo`
```

- **Plan** (`crates/deecure-agent/src/fixes.rs`): built from live data, so sizes and items are current. 82 fixes (`deecure_core::fix::ACTIONS`): free up space (and each part of it), remove packages no longer needed or leftover settings, install security or all updates, turn on the firewall, remove old kernels, restart / turn off / turn on a service, turn a startup app off or on, end a process, change the power mode, power off cleanly at 5%, and the power controls: battery charge limits and charge mode, CPU turbo, the highest CPU speed on battery, the PCIe power saving policy and the suspend type (each tried for this session first, then kept), what closing the lid does, a device's wake-up and power saving, the keyboard backlight, a radio, and Wi-Fi power saving; and for Optimize: turbo on battery, Power saver on battery (kept for the user in `~/.config/deecure/battery-saver.json`; the agent switches the power mode when the charger is plugged in or out, with no password), saving power when the user is away (the screen turning off and sleep on battery, GNOME settings, as the user), the log size cap, snap versions kept, unused Flatpak runtimes, the file-watch limit, zswap, a hard disk scheduler, finishing a broken package install, installing a driver, rebuilding DKMS drivers, and firmware updates (fwupd, which asks for the password itself); DeeCure's own update and automatic updates ([Updates](updates.md)); and for Docker ([Docker](#docker)): start, stop, or restart a container, remove stopped containers, remove an image, a volume, or a network, clean up Docker, and start or stop Docker itself; and the system repairs from the [system breakage catalog](../01-product/system-breakage/README.md): put back a core package, fix broken dependencies, refresh the package lists, release a held package, turn off a package source, finish a stopped release upgrade, start snapd, install a missing snap base or Flatpak runtime, add `nofail` to an fstab line, rebuild a missing initramfs, set the graphical start target, update GRUB, reset `/etc/environment`, set a broken alternative back to automatic, unmask a core service, give root-owned files in the home back to the user, reset a missing login shell, turn off a broken sudoers file, reset the permissions of a core system path, start NetworkManager, reset DNS to systemd-resolved, and add the computer's name to `/etc/hosts`.
- **Steps** name a fixed `Call`. These run as the user: Trash, thumbnails, Docker (containers, images, volumes, networks, and the build cache, through the `docker` command), startup apps, ending one of your own processes, power mode, keyboard backlight through UPower, radios through rfkill, Wi-Fi power saving through NetworkManager, and the user's own Flatpak runtimes and firmware updates. The rest go to the helper; starting or stopping Docker itself is one of them.
- **Live output:** `deecure_fix::apply` takes a second callback that gets each line a step's command prints, and apt's progress (`deecure_core::output::Output`). User steps that take a while stream their program (`program_live`: Docker, Flatpak, fwupd). Admin steps get the helper's lines as `Output` signals sent to the caller only ([Helper](helper.md)). The app's `fix_apply` command takes a `task` ID, because several fixes can run at once, and marks every `fix-output` and `fix-progress` event with it. The `deecure fix` command does not show live lines yet.
- **Why the app runs the steps, not the agent:** polkit shows its password box in the person's session. The agent is a systemd user service outside the session, so its calls could not be approved.
- **Protect:** steps that change settings return an undo call (the firewall, services, startup apps, the power mode, UPower.conf's old values, and every power control: the old value is read before it changes).
- **Verify:** after `fix_record`, the agent runs its collectors and rules at once; the window then says whether the finding is gone (in the drawer, or in the task dock when the fix ran in the background).
- **Undo** runs the undo calls, last step first, and marks the run undone.
- **CLI:** `deecure fix <action> [target]` (preview, then asks), `deecure fix --list`, `deecure history`, `deecure undo <n>`.

## Docker

The Containers & VMs page starts these fixes; `deecure fix` runs them too.

| Fix | Steps | Undo |
| --- | --- | --- |
| `containers.start`, `containers.stop` | `docker start` or `docker stop` for one container, by its full ID | Full: the other one |
| `containers.restart` | `docker restart` | None (it is running again) |
| `containers.remove_stopped` | `docker rm` for each stopped container, one step each, never `--force` and never `--volumes` | None. A container that saved 1 MB or more inside itself is not ticked |
| `containers.remove_image` | `docker rmi` for each name of one image, never `--force`; the name must still point at the same image ID when the step runs | Regenerates for an image from a registry (`docker pull`), None for one built on this computer |
| `containers.remove_volume` | `docker volume rm`, only when no container uses it, running or not | None: its data is gone |
| `containers.remove_network` | `docker network rm`, only for a network no container uses; Docker's own `bridge`, `host`, and `none` are refused | None |
| `containers.clean_up` | Stopped containers (one step each), `docker image prune --all`, `docker builder prune`, `docker network prune`, and each unused volume (one step each, never ticked) | As each part |
| `containers.start_docker`, `containers.stop_docker` | Admin: `systemctl start` or `stop` for `docker.socket` and `docker.service`; with `boot`, also `enable` or `disable` | Full: back to how it ran and when it started before. A start mode change records whether Docker ran (`was_running`), so its undo does not start or stop Docker by mistake |

- **IDs, not names:** container, image, and network steps carry Docker's full ID, checked again before the command runs, so a new container with an old name is never hit.
- **Docker that starts by itself:** Docker starts at boot (`docker.service` enabled), when a program first uses it (only `docker.socket` enabled), or never. The step stores the mode it changes from, so the undo puts back exactly that mode.
- **The page updates at once:** after a container is started, stopped, or restarted, its row shows the new state before Docker is read again (a reading takes about 2 s, because `docker stats` measures CPU), and the drawer closes by itself.

