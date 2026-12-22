# Release support and the kernel

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| This Ubuntu release gets no more updates | Today is past this release's end of standard support in `/usr/share/distro-info/ubuntu.csv` (Info 90 days before) | No security updates; later the software sources move and `apt update` fails | Warning | New: read the file (it ships with Ubuntu) | No fix: says which release to upgrade to, and links the upgrade guide |
| The running kernel's files were removed | `/lib/modules/<running kernel>` does not exist | New USB devices, Wi-Fi, and drivers cannot load until a restart | Warning | New | No fix: says to restart now |
| No spare kernel | Only one kernel is installed | If it fails after an update, there is nothing to start instead | Info | Read today (System › Kernel) | No fix |
| A release upgrade stopped half way | `/etc/os-release` names the new release while many packages are still from the old one, or the release upgrade log ends in an error | Mixed old and new packages: things fail at random | Critical | New: `/var/log/dist-upgrade/main.log` and the package sources | New helper: `dpkg --configure -a` then `apt-get -f install`, shown as a simulation first |
| Restart to finish updates | ✅ Built today (`system.reboot_required`) | | Info | Read today | |

## Notes

- `distro-info-data` ships with Ubuntu and is updated with it, so the dates stay right without DeeCure changes.
- Interim releases (9 months of support) and LTS releases (5 years) both come from the same file.
