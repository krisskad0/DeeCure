# Snap and Flatpak

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

On Ubuntu, Firefox, the App Center, and Thunderbird are snaps. When snapd breaks, they do not open, and people blame the apps.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| Snap apps cannot start | Snaps are installed, but `snapd.service` (or `snapd.socket`) is stopped, disabled, masked, or the `snapd` package was removed | Firefox and every other snap app will not open | Critical | Read today: the snap list; New: `systemctl` | New helper: enable and start snapd (or reinstall `snapd`) |
| A base snap is missing | A snap needs a base (such as `core22`) that is not installed | That app will not open | Warning | Read today: `snap list` (bases are listed) | New: `snap install <base>` |
| Snap changes keep failing | `snap changes` shows the same change failing 3 or more times in a day | Snap updates stop | Warning | New: `snap changes` (no password) | No fix: shows the error |
| Flatpak apps cannot start | Flatpak apps are installed and a runtime they need is missing | That app will not open | Warning | New: `flatpak list` and each app's runtime | New: `flatpak install` the runtime (user installs need no password) |

## Notes

- A computer where the person removed Snap on purpose (no snaps installed, `snapd` removed) never sees these (rule 1).
