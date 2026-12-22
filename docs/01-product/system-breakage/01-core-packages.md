# Core packages removed or replaced

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

Ubuntu's own tools need some packages. When one is removed or swapped for another build, updates, the desktop, or the network can stop working, often only after the next restart.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| The system Python is missing | The `python3` package is not installed, or `/usr/bin/python3` is missing, on a release where Ubuntu installs it by default | apt hooks, Software Updater, `add-apt-repository`, automatic updates, and many system services are Python programs | Critical | New: `dpkg-query`, a look at `/usr/bin/python3` | New: reinstall `python3 python3-minimal` (helper `install_packages` exists) |
| The system Python was swapped | `/usr/bin/python3` points to a different version than the `python3` package of this release ships (such as `python3.10` on 24.04, which ships 3.12), or its file does not belong to any package | Ubuntu's Python tools are built for one version; with another they fail with import errors | Critical | New: read the link, `dpkg -S` on its target | New helper: put the link back (`apt-get install --reinstall python3-minimal`) |
| A Python in `/usr/local` hides the system one | `/usr/local/bin/python3` (or `pip3`) exists | Commands typed in the terminal and scripts that use `#!/usr/bin/env python3` get the other Python; system tools with `/usr/bin/python3` still work | Info | New | No fix: shows the file and says how to remove it |
| The desktop package was removed | `ubuntu-desktop` or `ubuntu-desktop-minimal` was installed (timeline) and is not now, while GNOME still runs | The next `apt autoremove` would remove most of the desktop (DeeCure's own autoremove refuses this, the terminal's does not) | Warning | Read today: package changes in the timeline | New: reinstall the package that was removed |
| A part the desktop needs was removed | One of `gdm3`, `gnome-shell`, `gnome-session`, `network-manager`, `policykit-1` (or `polkitd`), `dbus`, `sudo`, `systemd-resolved` was installed (timeline) and is not now | Sign-in, the network, the password box, or admin rights stop working, mostly after a restart | Critical | Read today: timeline; New: `dpkg-query` | New: reinstall it |
| A core library comes from outside Ubuntu | The installed version of `libc6`, `libstdc++6`, `libssl3`, `systemd`, `libgl1-mesa-dri`, or `python3` comes from no source of this release, or from a PPA | Programs built by Ubuntu may crash or refuse to start; a later update may not be able to replace it | Warning when no source offers it; Info when it comes from a PPA (often a choice) | Read today: `apt-cache policy` per package (package drawer) | New: install Ubuntu's version (a downgrade, with a clear warning) |
| A required package is missing | A package with `Priority: required` in this release's lists is not installed | These are the base of every Ubuntu system | Critical | New: `apt-cache` and `dpkg-query` | New: reinstall it |

## Notes

- "Was installed" comes from the timeline (apt and dpkg logs), so a server or a minimal install that never had the desktop never sees the desktop warnings.
- The Python version a release ships is read from the `python3` package's dependency (`python3.12` on 24.04), not written into DeeCure.
- When the system Python is missing, the services that fail because of it are named inside this one warning instead of one warning each (rule 7).
