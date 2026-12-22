# The package system (apt and dpkg)

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

When apt or dpkg is unhappy, no update installs, including security updates. People often find out only weeks later.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| A package install stopped half way | ✅ Built today (`packages.broken`) | | Warning | Read today | Exists |
| Packages have broken dependencies | apt's own check finds installed packages whose dependencies are missing or the wrong version (often after `dpkg -i` or `--force`) | apt refuses to install anything else until it is fixed | Critical | New: `apt-get -s check` (a simulation with no lock; works as a normal user on 24.04, tried 2026-12-22; to check on 26.04) | New helper: `apt-get -f install`, shown first as a simulation, refused when it would remove a protected package |
| A software source has errors | A file in `/etc/apt/sources.list.d/` or `sources.list` cannot be read by apt (apt prints `E:` or `W:` about it) | `apt update` stops or skips sources; updates from them stop | Warning | New: run `apt-cache policy` and read its errors | No fix: shows the file and line |
| A software source is for another Ubuntu release | A source names a release that is not this one (such as `jammy` on a 24.04 `noble` system) | It can install packages built for another release, which breaks libraries | Warning for an Ubuntu source; Info for an outside maker's source (often a choice) | New: parse the sources | New helper: turn that source off (rename to `.disabled`, undo puts it back) |
| A software source's key expired or is missing | A key named by `Signed-By` (or in `trusted.gpg.d`) has expired or the file is gone | apt refuses that source, so its updates stop | Warning | New: `gpg --show-keys` on each key file (when `gpg` is installed) | No fix: says which source and where its new key is |
| Package lists are old | apt's last successful refresh (`/var/lib/apt/periodic/update-success-stamp`) is older than 7 days while the computer was online | Security updates are not seen | Warning | New | Exists (refresh with the update fix) |
| A held package blocks a security update | A package on hold (`apt-mark showhold`) has a security update waiting | That security problem stays open | Info (a hold is a choice) | Read today: held packages and pending security updates | New helper: remove the hold (undo puts it back) |
| pip changed the system Python | The `EXTERNALLY-MANAGED` file of the system Python is missing (someone removed Ubuntu's protection), or `/usr/local/lib/python3.*/dist-packages` holds packages that also exist as Ubuntu packages | pip can replace modules that Ubuntu's tools need, and they then fail | Info (often a choice) | New: look at the file and the folder | No fix: says to use `pipx` or a virtual environment, and how to remove what pip added |
| Packages from no source after an upgrade | ✅ The list is read today (Packages › Sources); a warning only when one of them is a [core package](01-core-packages.md) | | Info | Read today | Exists (remove leftovers) |

## Notes

- None of these run `apt update`: that changes files and needs root. DeeCure reads what apt already has.
- A third-party source (Chrome, VS Code, Docker) is never a problem by itself. Only errors, a wrong release, or an expired key are.
