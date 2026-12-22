# The network stack

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

Today DeeCure warns "Not connected" and "Connected, but the internet does not answer". These checks add **why**, when the cause is a set-up mistake.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| NetworkManager is turned off | On a desktop, `NetworkManager.service` is disabled, stopped, or masked | No Wi-Fi or wired network, and the network icon is gone | Critical | New: `systemctl` (no password) | New helper: enable and start it (unmask first if masked) |
| The DNS set-up is broken | `/etc/resolv.conf` is a link to a file that does not exist, is empty, or has no `nameserver` line, while `systemd-resolved` runs | Names do not resolve: "Temporary failure in name resolution" | Critical | New: read the file and its link | New helper: point it back to `/run/systemd/resolve/stub-resolv.conf` (Ubuntu's default), old one kept for undo |
| `/etc/hosts` lacks this computer's name | No line in `/etc/hosts` names the current host name, or the `localhost` line is missing | `sudo` waits and says "unable to resolve host"; some apps fail | Warning | New: read the file | New helper: add the line `127.0.1.1 <hostname>` (Ubuntu's default) |
| A netplan file has an error | `netplan get` fails on a file in `/etc/netplan` | The network set-up is not applied after a restart | Warning | Admin read (the files are root-only since 24.04) | No fix: shows the file and line |
| Not connected, no internet | ✅ Built today (`network.offline`, `network.no_internet`). Proposed: when one of the causes above is true, these say it, instead of a second warning | | | Read today | |

## Notes

- On a server that uses `systemd-networkd` instead of NetworkManager, the NetworkManager check does not apply (rule 1).
- A VPN that replaces `/etc/resolv.conf` on purpose is not an error: the check fires only when names stop resolving too.
