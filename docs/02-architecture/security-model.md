# Security and privacy of DeeCure itself

[Docs](../README.md) › [Architecture](README.md)

1. **No free-form root commands.** The helper accepts only listed actions with checked inputs.
2. **No network by default.** The agent opens no ports. The UI talks over a local socket that only this user can access.
3. **Signed updates.** Packages and knowledge-base updates are signed.
4. **Audit log.** Every admin action is logged with time, user, and result.
5. **Telemetry off by default.** If added later, it is opt-in, anonymous, and documented.
6. **Code review rule.** Any change to the helper needs two reviewers.

## Trust boundaries

A trust boundary is a place where data moves from a less trusted part to a more trusted part. Each one needs a guard.

| Boundary | What could go wrong | Guard |
| --- | --- | --- |
| Other programs → agent socket | Another user reads this user's data | Socket in the private runtime folder, mode `0600`, caller user ID check |
| Agent → helper (D-Bus) | Any local program asks the helper to act | D-Bus policy limits the interface. polkit checks the real caller for each action. Strict input checks. Audit log. |
| Rules and KB files → fix engine | A bad rule starts a harmful fix | Rules can only name fix action IDs. Fix actions map to fixed helper calls. Rules ship inside the signed package. |
| Logs and AI output → user | Text in a log tricks the AI ("prompt injection") | AI tools are read-only. The AI can only suggest a fix ID. The user still sees the preview and approves. |
| Internet → package | Someone changes a package on the way | Signed APT repository (`Signed-By` keyring) and signed checksums on releases |
| Dependencies → build | A bad library update | Lockfiles, `cargo-deny` and `cargo-audit` in CI, `npm audit`, review of new dependencies |

## Helper review checklist

Use this list when reviewing any change to `deecure-helper`.

- [ ] No shell. Run programs with a fixed argument list, never `sh -c`.
- [ ] Every input is checked against a strict pattern or a live list (for example, the unit really exists).
- [ ] The action has its own polkit action ID with the right level (`auth_admin_keep` for reads, `auth_admin` for writes). Exceptions with `auth_admin_keep`: low-risk writes with a full undo that one fix may run one after another, so the user types the password once: cleaning the APT cache, vacuuming the log, and the battery charge limits and charge mode (a Dell needs both for one limit). polkit keeps a password per action, so the charge limits and the charge mode share one action, `set-battery-charging`; with two actions the user would still type the password twice.
- [ ] The call is written to the audit log with time, user, inputs, and result.
- [ ] Errors return a clear message. They never leak file contents the caller could not read.
- [ ] It cannot break the system or the session: apt changes keep changed settings files and use `--no-remove` where packages are installed or upgraded; a removal is checked against `PROTECTED_PACKAGES`; no unit in `ESSENTIAL_UNITS` is turned off and none in `NEVER_RESTART` is restarted; nothing is applied at every start without the "start that froze" guard ([helper](helper.md)).
- [ ] The helper's systemd unit still lets apt write everywhere a package installs to (no `ProtectSystem`, `ProtectKernelModules`, `ProtectKernelLogs`, or `RestrictSUIDSGID`; `make helper-test` checks this).
- [ ] `/home` is writable for the helper only for `fix_home_ownership` (no `ProtectHome`; `/root` and `/run/user` stay read-only). That repair only changes the owner of files that root owns inside the caller's own home: it walks with `O_NOFOLLOW`, stays on one disk, skips hard-linked files, and stops after 200,000 entries.
- [ ] System repairs that edit a file in `/etc` (`set_fstab_nofail`, `reset_environment_path`, `reset_resolv_conf`, `add_hosts_name`) first keep a copy in `/var/lib/deecure/backup` (mode 0600), and `restore_backup` puts it back.
- [ ] The action has apply → verify → undo tests in a VM.
- [ ] Two reviewers approved the pull request.

## Reporting a security problem

See [SECURITY.md](../../SECURITY.md) at the repo root.
