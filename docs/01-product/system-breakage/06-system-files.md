# System files and permissions

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

A `chmod -R` or `chown -R` on the wrong folder, or a program installed by hand into `/usr/local`, can break many unrelated things at once.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| A system folder has the wrong permissions | One of these is not as Ubuntu sets it: `/tmp` and `/var/tmp` `1777` root; `/`, `/usr`, `/etc`, `/var` owned by root and not writable by others; `/etc/passwd` `0644`; `/etc/shadow` `0640` root:shadow; `/etc/sudoers` `0440` root | Sign-in, `sudo`, and apps that need a temporary folder fail; a folder others can write is a security hole | Critical | New: `stat` (no password) | New helper: set that one path back to Ubuntu's mode and owner (never recursive) |
| A program in `/usr/local` hides a system one | A file in `/usr/local/bin` or `/usr/local/sbin` has the same name as one of Ubuntu's in `/usr/bin` or `/usr/sbin` | The terminal runs the other one (`/usr/local` comes first in `PATH`); it may be older or broken | Info (Warning for `python3`, `pip3`, `apt`, `dpkg`, `sudo`, `systemctl`, `bash`, `sh`) | New: two folder lists | No fix: lists them, says how to remove one |
| A library in `/usr/local` hides a system one | `ldconfig -p` finds a library in `/usr/local/lib` whose name Ubuntu also ships in `/lib` or `/usr/lib` (such as `libssl.so.3`) | Every program that loads it gets the other build: crashes, or "version not found" | Warning | New: `ldconfig -p` | No fix: names the file and the package that ships the real one |
| `/etc/ld.so.preload` is in use | The file exists and is not empty | Every program loads that library first; one bad entry breaks every command (this file is also used by malware) | Warning | New: read the file | No fix: shows the line and which package, if any, owns the library |
| A system link is broken | A link in `/etc/alternatives` points to a file that does not exist (`editor`, `x-terminal-emulator`, `java`, `python`...) | The commands that use it fail | Warning | New: read the links | New helper: `update-alternatives --auto <name>` |
| Core package files were changed | `dpkg --verify` finds changed files in a short list of core packages (`sudo`, `systemd`, `python3*`, `libc6`, `bash`, `dash`, `gnome-shell`), once a week | A changed or damaged system file | Warning | ✅ Read today on request (Security › File Integrity); proposed: once a week for these packages only | Exists (reinstall the package) |

## Notes

- Every path and mode on this page is Ubuntu's own default; each is checked on 24.04 and 26.04 before it is built.
- "Not writable by others" allows the normal setgid and sticky bits.
