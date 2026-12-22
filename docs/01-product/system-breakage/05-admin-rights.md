# Admin rights (sudo)

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

Without working admin rights, nothing else can be fixed from inside Ubuntu. DeeCure's helper uses polkit, not `sudo`, so it can still help when `sudo` itself is broken: that makes these checks valuable.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| `sudo` is broken by a `sudoers` mistake | `visudo -c` fails on `/etc/sudoers` or a file in `/etc/sudoers.d/` | Every `sudo` command fails with "syntax error" | Critical | Admin read: `visudo -c` (the file is root-only) | No automatic fix. Shows the file and line, and the safe way out: `pkexec visudo` (polkit still works). A `sudoers.d` file DeeCure can turn off by renaming it, after a preview |
| `sudo` lost its special permission | `/usr/bin/sudo` is not owned by root with the setuid bit (mode `4755`) | `sudo` says "must be owned by uid 0 and have the setuid bit set" | Critical | New: `stat` (no password) | New helper: reinstall `sudo` |
| No account can act as admin | No account with a password is in the `sudo` group, and root is locked | Nobody can install updates or fix anything | Critical | New: `/etc/group`; Admin read: account status (the `accounts` read-out exists, without hashes) | No fix (adding an admin needs a person's choice); shows the recovery steps |
| You are no longer an admin | This user was in the `sudo` group (timeline of account changes) and is not now | The person cannot do admin tasks they did before | Warning | Read today: accounts; New: a remembered list | No fix: says which other account is admin |
| Another account has full admin power | ✅ Built today (`accounts.extra_root`) | | Warning | Read today | |

## Notes

- DeeCure never edits `/etc/sudoers` itself: a wrong edit locks everyone out.
- "You are no longer an admin" needs DeeCure to remember the groups it saw; the first check after installing only records them.
