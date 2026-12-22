# What changed before it broke

[Docs](../../README.md) › [Product](../README.md) › [What can break the system](README.md)

The question a person asks is "what did I do?". DeeCure already keeps a timeline of package changes (apt and dpkg), config file changes, devices, boots, and crashes. This page links each problem on the earlier pages to that timeline.

## On every warning from this catalog

1. **Started:** when the check first failed (DeeCure checks every few minutes, so this is close).
2. **Just before:** the package and config file changes in the timeline from the hour before to 15 minutes after, closest first. For example: "python3 removed, 12 minutes before".
3. **Put back** (not built): the warning's own fix puts Ubuntu's default back instead of undoing the exact change.

When no change is near (such as `fstab` edited a month ago and found only now), the warning says "No change was recorded just before; this may be older than DeeCure's history."

## Where it shows

- On the warning itself: Overview › Issues and the page the warning belongs to.
- The **System Check** sub-page under Overview (`app/src/pages/overview/SystemCheck.tsx`), with the catalog's nine areas (core packages, package system, start-up, sign-in and desktop, admin rights, system files, network set-up, release and kernel, snap and Flatpak) and a tick or the warnings for each, so a person can see at a glance that nothing on these pages is broken. See [Overview](../../03-ui-design/05-pages/01-overview.md).

## Limits

- Changes made without apt or dpkg (`make install`, `pip install`, editing a file by hand outside `/etc`) are not in the timeline. The warning still fires; only the "just before" part is empty.
- The timeline starts when DeeCure was installed.
