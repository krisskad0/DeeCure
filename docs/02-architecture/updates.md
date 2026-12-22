# Updates

[Docs](../README.md) › [Architecture](README.md)

How DeeCure finds and installs its own new releases. The user sets it in **Settings › About › Updates**.

## Settings

| Setting | Choices | Default |
| --- | --- | --- |
| Check for updates | Every day, every week, never | Every day |
| Releases | Pre-releases too, stable only | Pre-releases too (there is no stable release yet) |
| Install updates | Ask me first, automatically | Ask me first |

"Never" means DeeCure does not contact the internet at all. The update check is the only connection DeeCure makes, and it sends nothing about the computer: it asks GitHub's public API for the release list of `krisskad0/DeeCure`.

## Checking (the agent, as the user)

`crates/deecure-agent/src/updates.rs`, every 30 minutes, starting 10 minutes after the agent starts (so a login never goes online at once; **Check now** works right away):

1. When a check is due (a day or a week after the last one; an hour after a failed one), it fetches `https://api.github.com/repos/krisskad0/DeeCure/releases` with `curl`, or `wget` when curl is missing (Ubuntu Desktop has wget, not always curl), HTTPS only, with a time limit.
2. It picks the newest release for the channel by version order (`0.1.0-alpha.3` < `0.1.0-alpha.10` < `0.1.0-beta.1` < `0.1.0`), leaving out drafts and releases without `SHA256SUMS` and a `deecure_*_amd64.deb` (`deecure_core::update::newest`).
3. When it is newer than the running version, the user gets one notification per version ("DeeCure X is available", with the first point of its release notes), outside quiet hours; in quiet hours it waits. Not when automatic updates are on, or when DeeCure comes from an APT repository (then Software Updater brings updates).
4. After an update, the first run of the new agent says "DeeCure was updated to X" once, and checks right away (when checks are on) so the new version's notes are there.

**Release notes.** Every GitHub release carries its version's section of `CHANGELOG.md` (`scripts/release-notes.sh`, used by the release workflow, which fails when the section is missing), then how to update and how to check a file. The agent keeps up to 8000 characters of the newest release's notes and of the installed version's (`current_notes` in `update_status`; `deecure_core::update::notes_for`). The app shows them as a list ("### Added" as New, "### Fixed" as Fixed, each "- " line as a point; "How to update" and what follows left out):

- Settings › About › Updates, before installing: "What is new in X" with the first 6 points, the rest under "All notes", and the release page.
- The same place after updating: "What is new in X, the version you have", folded.
- While an update is ready: an **Update** button in the top bar, just before the bell ([Top bar](../03-ui-design/02-shell/top-bar.md)). One click installs it at once, with its progress and live output.
- Once after an update, at the top of the app: "DeeCure was updated to X", its first point, **What is new** (opens Settings › About), and **Dismiss** (`seenVersion` in the app's settings). The first start after installing shows nothing.

Requests: `update_status`, `set_update_settings`, `check_updates` ([protocol](ipc-protocol.md)).

The agent plans `system.update_deecure` only for a version newer than its own. A window that was open during the update runs the old program and can still offer it; the plan then says "DeeCure X is already installed" and to close and open DeeCure again, instead of asking for the password (the helper would refuse it anyway, step 1 below).

## Installing (the root helper)

`InstallUpdate { version }` (polkit action `install-update`, password each time), in `crates/deecure-helper/src/update.rs`, does what `install.sh` does:

1. The version must be a version (`0.1.0-alpha.4`) and newer than the installed package (`dpkg --compare-versions`).
2. Downloads go only to DeeCure's release page, `https://github.com/krisskad0/DeeCure/releases/download/v<version>/`, built from the checked version; never a URL from outside. HTTPS only (`curl --proto =https --tlsv1.2`, or `wget --https-only`).
3. `SHA256SUMS` first. Each package must be listed there with a safe file name (no path), and its checksum must match.
4. Each package's own `Package`, `Version`, and `Architecture` (`dpkg-deb -f`) must be the expected ones.
5. `deecure`, and `deecure-desktop` only where it is installed. apt installs them with the Ubuntu libraries they need (`apt-get -y --no-install-recommends install`). The downloads are removed afterwards.

The checksums come from the same release as the packages, so they prove a download is whole, not who made it. That is the same trust as the one-command install; signed releases (decision #12) will add the signature check.

The upgrade's maintainer scripts restart the agent for everyone signed in; no system service of DeeCure is stopped or restarted on upgrade (`--no-stop-on-upgrade --no-restart-after-upgrade` for every unit in `packaging/debian/rules`), so the running update is never cut off. An update from the app runs apt inside `deecure-helper.service` and an automatic one inside `deecure-update.service`: stopping either kills apt half way, which the 0.1.0-alpha.6 and 0.1.0-alpha.7 packages did (their `preinst` stopped both). `make deb-test` reads the maintainer scripts and fails if one stops or restarts these services, since containers have no systemd to show it. The open window still runs the old program from memory, and Linux marks it as replaced (`/proc/self/exe` ends in ` (deleted)`). The window asks `app_replaced` (`app/src-tauri/src/relaunch.rs`) at start, on focus, once a minute, and when a fix drawer closes; the Install drawer closes by itself once it worked. When the answer is yes, no fix drawer is open, and no fix still runs in the background, it shows "DeeCure was updated. Opening the new version..." and after 2 seconds calls `restart_app`. That frees the single-copy socket (so the new copy does not just ask the old one to show its window), starts the new program with the same arguments (`--hidden` only when the window is hidden in the tray), and closes the old one. The page is saved in `localStorage` just before and opened again by the new copy (`app/src/shell/restartAfterUpdate.ts`); the "DeeCure was updated to X" banner then shows. Debug builds never restart this way: `cargo build` replaces the program too. If the restart fails, the window says to close it and open it again.

## Automatic updates

- Turning them on runs `SetAutoUpdate { on, check, channel }` (polkit action `set-auto-update`, password once), which writes `/etc/deecure/update.json`. Off removes it. A change of how often or which releases while they are on asks again, so the root file always matches.
- `deecure-update.timer` runs daily, at a random time within 4 hours, and catches up after the computer was off. Its service runs only when `/etc/deecure/update.json` exists, and is installed enabled but does nothing until then.
- `deecure-helper --auto-update` uses the file only when root alone can change it, waits a day or a week after its last attempt, skips a metered connection ("waiting: the connection is metered"), finds the newest release the same way as the agent, and installs it with the same checks.
- Each result goes to the audit log and `/run/deecure/update-result.json`, which Settings shows as "Last automatic update".

## Not yet

- Signed releases and the APT repository (decision #12). Once DeeCure comes from its APT repository, Software Updater installs updates and the Install button is hidden.
- Architectures other than amd64: releases only build amd64 today.

---

[Index](README.md) · [Root helper](helper.md) · [Packaging](../06-packaging/README.md)
