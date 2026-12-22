# Sign-in and the desktop

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

The classic: the password is accepted, the screen goes black, and the sign-in screen comes back (a "login loop"). The causes below are the common ones on Ubuntu.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| Files in your home belong to root | `~/.Xauthority`, `~/.ICEauthority`, `~/.config`, `~/.cache`, `~/.local`, `~/.local/share`, or `~/.dbus` (or the home folder itself) belongs to root, usually after running a desktop app with `sudo` | The desktop cannot write its own files: a login loop, or apps that do not start | Critical | New: owner of a fixed list of paths | New helper: give those exact paths back to the user (`chown` of only these, never the whole home) |
| Your shell does not exist | The shell in `/etc/passwd` for this user is not a file that exists, or is not listed in `/etc/shells` | No terminal opens, and a text sign-in fails | Critical | New: read `/etc/passwd` and `/etc/shells` | New helper: set the shell back to `/bin/bash` |
| Your `PATH` is broken | The user session's `PATH` (`systemctl --user show-environment`) lacks `/usr/bin` or `/bin` | Programs "not found", apps do not open | Critical | New | No fix: shows which file sets it |
| `/etc/environment` has a mistake | A line is not plain `NAME="value"`: it uses `export`, or `$PATH` (that file never expands variables, so `PATH="$PATH:/x"` makes `PATH` the literal text) | Every sign-in gets a broken `PATH` | Critical | New: read the file | New helper: put the Ubuntu default `PATH` line back, with the old file kept for undo |
| A sign-in file has a syntax error | `bash -n` fails on `~/.profile`, `~/.bashrc`, or `~/.bash_profile` | The terminal shows errors; a broken `~/.profile` can stop a desktop sign-in | Warning | New: `bash -n` (reads, runs nothing) | No fix: shows the line |
| The desktop keeps crashing | GNOME Shell (or the display manager) crashed 3 or more times in an hour | Apps close, or the session ends | Warning | Read today: crash events | No fix: names the last extension or driver change from the timeline |
| The sign-in screen failed | ✅ Today a failed `gdm` shows as "has stopped working"; proposed: its own Critical text that says the sign-in screen will not show after a restart | | Critical | Read today | Exists (restart is refused for the display manager; the warning says to restart the computer) |

## Notes

- The home checks look only at a fixed list of paths, never the whole home, so they are fast and private.
- A `~/.xsession-errors` read was considered and left out: it can hold private text.
