# Start-up (boot)

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

These problems hide until the next restart, then the computer stops at a black screen, an emergency shell, or with no graphics. Finding them **before** the restart is the point.

| Warning | Fires when | Why it breaks | Level | Data | Fix |
| --- | --- | --- | --- | --- | --- |
| `/etc/fstab` has an error | `findmnt --verify --fstab` reports an error (`[E]`): a wrong field, or a disk (UUID or label) that is not connected, on an entry without `nofail`. Its warnings (`[W]`) do not count: as a normal user it cannot read filesystem types and says "Permission denied" (tried on 24.04, 2026-12-22) | At the next start, the computer waits 90 seconds, then stops in emergency mode | Critical | New: `findmnt --verify` (no password; works on 24.04; to check on 26.04) | New helper: add `nofail` to that one line, or comment it out, with a copy of the file kept for undo |
| A kernel has no start-up file | `/boot/vmlinuz-<version>` exists without `/boot/initrd.img-<version>`, for the kernel that starts by default | That kernel cannot start: "unable to mount root fs" | Critical | New: list `/boot` | New helper: `update-initramfs -c -k <version>` |
| A driver is not built for the next kernel | A DKMS driver (such as NVIDIA) is installed for the running kernel but not for the newest installed kernel, which starts next | After the restart: no graphics, or no Wi-Fi | Critical | Read today: `dkms status` and the kernels (System › Kernel) | Exists: rebuild DKMS drivers |
| The computer starts without the desktop | The default start-up target is not `graphical.target` while a display manager is installed | After the restart, only a text sign-in appears | Info (often a choice) | New: `systemctl get-default` | New helper: set it back to `graphical.target` |
| A system part is masked | `systemd-logind`, `dbus`, `NetworkManager`, `systemd-resolved`, or the display manager is masked | It can never start, not even by hand | Critical | New: `systemctl is-enabled` | New helper: unmask it |
| The boot menu points to a missing kernel | `/boot/grub/grub.cfg` names a kernel file that is not in `/boot`, or the file is missing on a computer that starts with GRUB | The default entry fails | Warning | Admin read: `grub.cfg` is readable by root only (`0600` on 24.04) | New helper: `update-grub` |
| `/boot` too full for the next kernel | ✅ Built today (`storage.boot_low`) | | Warning | Read today | Exists |

## Notes

- `nofail` makes the computer start even when that disk is missing: the right default for USB and network disks. DeeCure never removes a line for the main disk.
- DeeCure cannot test a restart. It checks the files a restart needs.
