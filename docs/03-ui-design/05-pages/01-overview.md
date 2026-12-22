# Overview (`overview`)

[Docs](../../README.md) › [UI design](../README.md) › [Pages](README.md)

- Group: none (Overview comes first, with no group label) · Icon: `grid` · Status badge: {crit:Critical} (rule in [Page status rules](../04-behavior/page-status.md))
- Sub-pages: Summary, Issues, Health Score

## Overview › Summary: `overview/summary`

**Layout, row by row** (panels in one row share its height, so their edges line up): KPI row; chart (8) and Health score (4); Active issues (8) and Disks (4); Subsystems (12); Top processes (6) and Recent activity (6); System (6) and Errors by hour (6). The numbered sections below describe each panel.

1. **KPI row** · span 12

| Label | Value | Unit | Status badge | Subtext | Visual | Opens |
| --- | --- | --- | --- | --- | --- | --- |
| CPU | 12 | % | - | Load 0.84 · 12 threads | Sparkline slot 1, gen[3, 14, 8, 6, 2, 60, 12] | `performance/cpu` |
| GPU | 15 | % | - | Iris Xe Graphics (with two cards: the busiest, "· busiest of 2") | Sparkline slot 4 | `performance/gpu` |
| Memory | 5.9 | GB | - | 78% of 7.6 GB | Sparkline slot 2, gen[5, 70, 8, 3, 40, 95, 78] | `performance/memory` |
| Disk ( / ) | 94 | % | {crit:Critical} | 13.8 GB free of 238 GB | Usage bar 94.2% | `storage/overview` |
| Network | 1.2 | MB/s | - | ↑ 0.3 MB/s · Wi-Fi | Sparkline slot 3, gen[9, 0.8, 0.6, 0.8, 0, 6, 1.2] | `performance/network` |
| Battery | 64 | % | {warn:Warning} | Health 71% · 3 h 10 m left | Usage bar 64% | `power/battery` |

The health score is not a tile: the "Health score" panel (gauge and what takes points off) sits next to the chart instead, so it shows once.

The GPU tile shows only when the computer has a graphics card. Without a reading it shows "-" and why: "Measuring…" (Intel needs two readings), "The NVIDIA driver does not report busy time", or "Its driver does not report busy time".

2. **Line chart**: "CPU, GPU, and memory utilization" ("CPU and memory utilization" without GPU readings) · span 8
- Info tooltip: "How busy the processor and memory were. Change the time range at the top to zoom out."
- Source chip (Expert): `/proc/stat · /proc/meminfo · /sys/class/drm`
- Height 420px (so it lines up with the score card) · Y axis 0 to 100 · unit "%"
- Series: CPU (slot 1, gen[3, 14, 8, 6, 2, 60, 12]); GPU (slot 4; with two cards, "GPU <name>" in slots 4 and 5); Memory (slot 2, gen[5, 70, 8, 3, 40, 95, 78]). GPU history may start later or have holes: those are gaps in its line, never guessed values.
- Order of panels: chart (8) and Health score (4); Active issues (8) and Subsystems (4).
- X axis: time (current range)

3. **Status tiles**: "Subsystems" · span 12 (a grid of small tiles, at least 230px wide: icon and name, the metric under it, the badge on the right; each opens its area)
- Info tooltip: "Status of every area DeeCure checks. Select a row to open it."

| Icon | Label | Metric | Badge | Opens |
| --- | --- | --- | --- | --- |
| `chip` | Hardware | CPU 54 °C | {ok:Healthy} | `hardware/summary` |
| `bat` | Power | Health 71% | {warn:Warning} | `power/battery` |
| `sys` | System | Reboot required | {info:Info} | `system/overview` |
| `cog` | Services | 1 failed | {crit:Critical} | `services/system` |
| `cal` | Scheduled Jobs | 10 jobs | {ok:Healthy} | `jobs/calendar` |
| `pkg` | Packages | 12 updates | {warn:Warning} | `packages/installed` |
| `cube` | Containers | 1 exposed port | {warn:Warning} | `containers/containers` |
| `db` | Storage | 94% used | {crit:Critical} | `storage/overview` |
| `backup` | Backups | 21 days ago | {warn:Warning} | `backups/jobs` |
| `wifi` | Network | Wi-Fi −52 dBm | {ok:Healthy} | `network/interfaces` |
| `users` | Accounts | 2 users | {ok:Healthy} | `accounts/users` |
| `shield` | Security | 4 updates | {warn:Warning} | `security/overview` |
| `eye` | Privacy | No active access | {ok:Healthy} | `privacy/access` |

4. **Compact issue rows**: "Active issues" · span 8 (one row each: level badge, title, "Area · first seen N ago", and **Fix** when there is one; the title opens the area. The full explanation and how-to are on Overview › Issues.)
- Subtitle: "9 open"
- Header actions: [View all](go:overview/issues) (link style)

| Severity | Issue | Category | Detected | (action) |
| --- | --- | --- | --- | --- |
| {crit:Critical} | **Root filesystem almost full** · / at 94% · 15.2 GB reclaimable | Storage | 14 Oct | [**Resolve**](act:fix:storage) |
| {crit:Critical} | **bluetooth.service crash loop** · 14 restarts today · SIGSEGV | Services | Today 09:12 | [**Inspect**](act:bt) |
| {warn:Warning} | **Security updates pending** · 4 packages · 2 high-severity CVEs | Security | Today 06:21 | [Install](act:fix:sec) |
| {warn:Warning} | **Battery health degraded** · 71% of design capacity | Power | 02 Sep | [View](go:power/battery) |
| {warn:Warning} | **Backup overdue** · Last successful backup 21 days ago | Backups | 07 Oct | [View](go:backups/jobs) |
| {warn:Warning} | **Out-of-memory kill** · chrome renderer · Mon 16:12 | Logs | Mon 16:12 | [View](go:logs/kernel) |

5. **Score card**: "Health score" · span 4 (next to the chart)
- Info tooltip: "Starts at 100. Each open problem takes points off its area: critical 15, warning 5, info 0, at most 15 per area."
- Header actions: [Details](go:overview/score) (link style)

From top to bottom:
- Gauge: value **82**, subtitle "out of 100", arc color by score (≥90 ok, ≥75 warn, else crit).
- The level in that color: **Healthy** (90+), **Fair** (75-89), or **At risk** (below 75), and "▲ 3 since last week" (green), "▼ 3 since last week" (red), or "No change since last week", against the oldest reading of the last 7 days. Hidden without a week of readings.
- A 7-day sparkline of the score on a fixed 70 to 100 scale, so small changes stay small.
- Three counters: critical, warnings, info (tinted when above 0).
- "What takes points off": one row per area with a deduction, most first: area icon and name, its worst problem's title (one line), and "−5" in the problem's color. Each row opens the area. Then "Fix these to get back N points." Without deductions: "Nothing takes points off. DeeCure keeps checking every minute."

- **Optimize** (Expert only, like the Optimize page, [View levels](../../01-product/view-levels.md)): the last part of the card, in the free space at its bottom. Heading "Optimize" with "Checked Today 10:42" on the right, then one row that opens `optimize/all` (it does not start a scan; the user scans on that page):
  - A small round scanner (58px, see the Optimize page), the bold title **Scan**, and a status line under it, with an arrow on the right. While a scan runs, the scanner's line sweeps and its ring fills with the parts done.
  - Status line: the count in an amber badge with "improvements ready · N fixes · N advice"; "Nothing to improve · all N checks passed"; "Not checked yet"; "Could not check: <reason>"; or, while a scan runs, "Part N of 8: <part>".
  - It reads the same scan as the Optimize page (`pages/optimize/scan.ts`), so the computer is never checked twice at once. It checks by itself only when the kept answer is missing or older than 24 hours.

6. **Disk meters**: "Disks" · span 4 (one meter per measured disk, `/` first: mount point, "N free of M", and the share used, coloured by that disk's open warnings. It replaced the donut, which repeated the Disk tile.)
- Subtitle: "238 GB"
- Source chip (Expert): `df -h / · du`
- Header actions: [Open](go:storage/overview) (link style)
- Center: "94%" / "used" · unit "GB"

| Segment | Value | Color | Display value |
| --- | --- | --- | --- |
| Home | 128 | slot 1 | - |
| Apps | 46 | slot 2 | - |
| System | 22 | slot 3 | - |
| Containers | 13 | slot 4 | - |
| Reclaimable | 15.2 | kc | - |
| Free | 13.8 | kn | - |

7. **Ranked bars**: "Top processes" · span 6 (the 6 biggest by memory, with CPU and user on the second line)
- Subtitle: "by memory"
- Source chip (Expert): `ps -eo comm,%cpu,rss`
- Header actions: [View all](go:processes/all) (link style)

| Process | CPU [n] | Memory [n] |
| --- | --- | --- |
| chrome | 4.2% | 842 MB |
| chrome (renderer) | 2.6% | 612 MB |
| gnome-shell | 3.8% | 410 MB |
| code | 1.9% | 486 MB |
| telegram-desktop | 0.4% | 280 MB |
| dropbox | 0.3% | 210 MB |

8. **Key-value list**: "System" · span 6
- Source chip (Expert): `hostnamectl`

| Key | Value |
| --- | --- |
| Hostname | riya-laptop |
| OS | Ubuntu 24.04.1 LTS |
| Kernel | `6.8.0-47-generic` |
| Uptime | 12 h 36 m |
| Last boot | Today 08:58 |
| Reboot required | {warn:Yes} |

9. **Activity timeline**: "Recent activity" · span 6 (the 5 newest changes; titles and details cut to two lines)
- Header actions: [View all](go:activity/timeline) (link style)

| Time | Title | Detail | Dot |
| --- | --- | --- | --- |
| 10:40 | Unattended upgrade: libc6, openssl, sudo | Reboot required | info |
| 09:12 | bluetooth.service entered crash loop | SIGSEGV · 14 restarts | crit |
| 08:58 | Boot completed in 41.2 s | Kernel 6.8.0-47-generic | ok |
| 02:14 | Unclean shutdown | Battery depleted | warn |
| Tue 18:41 | linux-firmware upgraded | …0ubuntu2.5 | default |
| Tue 18:40 | Kernel upgraded 6.8.0-45 → 6.8.0-47 | Software Updater | default |

10. **Heatmap (day × hour)**: "Errors and warnings by hour" · span 6
- Subtitle: "last 7 days"
- Source chip (Expert): `journalctl -p warning`
- Rows: Thu, Fri, Sat, Sun, Mon, Tue, Wed · Columns: hours 00-23 · unit "events"
- Values (row by row, 24 per row):

```
Thu  1 0 0 1 1 0 0 0 1 1 0 0 0 0 0 0 0 1 1 1 2 0 0 1
Fri  0 1 0 0 0 1 0 1 0 1 1 0 1 0 1 0 0 0 1 0 0 0 0 0
Sat  1 0 0 0 1 1 1 0 0 0 0 1 0 1 1 0 0 0 1 0 0 0 0 1
Sun  1 0 1 2 1 0 1 0 0 0 0 0 0 0 0 1 0 0 0 0 0 1 1 0
Mon  0 0 0 0 0 0 0 0 2 1 1 0 0 0 0 0 7 1 0 0 0 0 0 0
Tue  1 0 0 1 1 0 0 0 1 0 0 1 0 0 0 0 0 1 0 0 2 1 0 0
Wed  1 1 3 0 0 2 0 1 1 9 0 0 1 0 2 0 0 1 0 0 0 6 0 2
```

## Overview › Issues: `overview/issues`

Tab count pill: 9 (red).

1. **KPI row** · span 12

| Label | Value | Unit | Status badge | Subtext | Visual | Opens |
| --- | --- | --- | --- | --- | --- | --- |
| Critical | 2 |  | {crit:Critical} |   | - | - |
| Warning | 4 |  | {warn:Warning} |   | - | - |
| Info | 3 |  | - |   | - | - |
| Resolved | 11 |  | - | last 30 days | - | - |
| Mean time to resolve | 1.8 | days | - |   | - | - |

2. **Data table**: "All issues" · span 12
- Search: "Search issues"
- Filter chips on column 1: All / Critical / Warning / Info
- Table ID: `issues-all`

| Severity | Issue | Category | First seen | Count [n] | Status | (action) |
| --- | --- | --- | --- | --- | --- | --- |
| {crit:Critical} | **Root filesystem almost full** · / at 94% · 15.2 GB reclaimable | Storage | 14 Oct | - | {off:Open} | [**Resolve**](act:fix:storage) |
| {crit:Critical} | **bluetooth.service crash loop** · 14 restarts today · SIGSEGV | Services | Today 09:12 | 14 | {off:Open} | [**Inspect**](act:bt) |
| {warn:Warning} | **Security updates pending** · 4 packages · 2 high-severity CVEs | Security | Today 06:21 | 4 | {off:Open} | [Install](act:fix:sec) |
| {warn:Warning} | **Battery health degraded** · 71% of design capacity | Power | 02 Sep | - | {off:Open} | [View](go:power/battery) |
| {warn:Warning} | **Backup overdue** · Last successful backup 21 days ago | Backups | 07 Oct | - | {off:Open} | [View](go:backups/jobs) |
| {warn:Warning} | **Out-of-memory kill** · chrome renderer · Mon 16:12 | Logs | Mon 16:12 | 1 | {off:Open} | [View](go:logs/kernel) |
| {info:Info} | **Reboot required** · libc6, openssl, sudo updated | System | Today 10:40 | - | {off:Open} | [Details](go:system/overview) |
| {info:Info} | **Low-battery action not set** · Unclean shutdown at 02:14 today | Power | Today 02:14 | 1 | {off:Open} | [Configure](act:fix:batt) |
| {info:Info} | **Missed timer run** · e2scrub_all.timer · Sun 03:10 | Scheduled Jobs | Sun 03:10 | 1 | {off:Open} | [View](go:jobs/timers) |

The issues are cards, two per row on wide screens (one on narrow ones), most serious first. Each card has a colored left edge (red critical, orange warning, blue info), the level badge, the sub-page that shows it ("Security › Overview"), how long ago it was first seen, the title, the explanation, "How to fix" (folded; an arrow that turns when open, then the summary and numbered steps in a light box; a card does not stretch when the one beside it opens), and at the bottom the rule ID (Expert), Open (that sub-page), and Fix when the rule has one.

## Overview › Health Score: `overview/score`

1. **Line chart**: "Health score trend" · span 8
- Subtitle: "30 days"
- Height 240px · Y axis 60 to 100
- Series: Score (slot 1, data [96,96,95,95,94,94,93,93,92,92,92,91,91,90,90,89,89,88,88,87,87,87,86,82,81,81,80,80,79,82])
- X labels: 30 labels: 22 Sept, 23 Sept, 24 Sept … 20 Oct, 21 Oct

2. **Gauge + horizontal bars**: "Current score" · span 4

Gauge: value **82**, subtitle "out of 100", arc color `warn` (by score: ≥90 ok, ≥75 warn, else crit). Caption under the gauge (muted, centered): "90+ Healthy · 75-89 Fair · below 75 At risk".

3. **Area cards**: "Score breakdown" · span 12
- Subtitle: "Areas DeeCure checks today". Info tooltip: each area takes at most 15 points off (critical 15, warning 5, info 0); select an area to open it.
- First line, the sum: **100**, a chip per area that loses points ("−5 Containers", coloured by its worst problem), **=**, and the score coloured by its level. Without deductions: "Nothing takes points off."
- Then a grid of cards (at least 240px wide), areas losing the most first, then by name. Each card links to its area's page and shows: the area icon, name, and status badge; "**10** of 15 points kept" with "−5" on the right; a bar of the points kept (green, amber, or red by status); and up to 3 open problems, worst first, each with a severity dot ("+N more" after that), or "No open problems".
- Each card has a left edge in its status colour.

---

[Index](README.md) · Next: [Performance](02-performance.md) →

## Overview › System Check: `overview/check`

The parts of Ubuntu that break when software is removed, replaced, or set up wrong ([What can break the system](../../01-product/system-breakage/README.md)). The checks are read only and run every 15 minutes.

1. **Area cards**: "What can break this system" · span 12
- Subtitle: "Software removed, replaced, or set up wrong. Checked every 15 minutes, read only."
- One card per area, in this order: Core packages, Package system, Start-up, Sign-in and desktop, Admin rights, System files, Network set-up, Release and kernel, Snap and Flatpak.
- Each card shows the area name, a badge (the worst level found, or green "OK"), one muted line on what the area covers, and the result: "Nothing broken", the one problem's title, or "N problems: <first title>, …".
- Before the first check: "The first check runs a minute after DeeCure starts."

2. **Issue cards**: "Problems found" · span 12
- Subtitle: "Each shows the change recorded just before it started".
- The same cards as Overview › Issues, only for this catalog's warnings. Each card also lists the package and config file changes from the hour before the warning started to 15 minutes after, closest first ("python3 removed, 12 minutes before"). When there is none: "No change was recorded just before; this may be older than DeeCure's history." The same list shows on these warnings in Overview › Issues.
