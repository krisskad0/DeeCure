# Changelog

All notable changes to DeeCure are listed here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

- A window that was still open from before an update no longer asks for your password to install the same version again. It says that the version is already installed, and to close DeeCure and open it again.

## [0.1.0-alpha.15] - 2026-12-22

### Added

- **Fixes run in the background.** After **Apply**, a progress bar shows how far a fix is (for package installs and updates, apt's own percent), and **Output** shows each command and every line it prints, as it happens, with a **Copy** button. Click **Run in the background** (or press Esc) and keep using DeeCure: the fix goes on in a small card at the bottom right, which opens it again. More than one fix can run at a time, and a short message says when one ends.
- **An Update button at the top right**, next to the bell, only while a new DeeCure version is ready. One click installs it (it asks for your password) and shows its progress; while it installs, the button says how far it is. Not shown when Software Updater updates DeeCure.
- **The version under the DeeCure name**, very small, in the top left corner.
- **System Check** (Overview › System Check): DeeCure now watches for the software problems that most often break Ubuntu, such as the system Python removed or swapped, a core part of the desktop removed, `/etc/fstab` naming a disk that is gone, files in your home folder owned by root, a broken `sudoers` file, a software source for another Ubuntu release, snapd turned off while snap apps are installed, and a broken DNS set-up. There are 49 new warnings in nine areas, each with a help page, and each shows the package or config file change recorded just before it started. Most have a fix that puts Ubuntu's default back, with the exact command shown first; changes to files in `/etc` keep a copy for the undo.

### Fixed

- **After an update, the open window opens the new version by itself**, on the same page, instead of still showing the old version and its Install button until you close it. It waits while a fix is still open or still running.

## [0.1.0-alpha.14] - 2026-12-10

### Added

- **Docker controls** on Containers & VMs. Click a container to see its newest log lines (live) and to start, stop, or restart it; the table shows the new state at once. Stop or start Docker itself, or turn it off so it does not start by itself (this asks for your password). Remove one unused image, volume, or network, or every stopped container, and **Clean up Docker** with each part chosen first (volumes are never ticked for you). A new Docker networks table. Every step shows its `docker` or `systemctl` command first, and starts, stops, and Docker changes can be undone.
- **Documentation on the website** at [krisskad0.github.io/DeeCure/docs](https://krisskad0.github.io/DeeCure/docs/): install, using DeeCure, the `deecure` command, more than 80 Ubuntu problems with their causes and fixes, and a page for each kind of user, with search. New in the guide: the command line, "One CPU core is always busy", and "A cron job or timer I do not know keeps running".

### Changed

- DeeCure no longer starts Docker by itself: it reads Docker only while Docker's service runs, so a Docker that starts when used stays off. Reading Docker is faster (about 2.8 s to 1.9 s here).
- Newer building blocks underneath: Tauri 2.13 for the window, jiff 1.0 for dates and time zones, and newer Vite, Vitest, and GitHub Actions for building and testing. Nothing changes in how DeeCure looks or works.

### Security

- `serde_json` 1.0.157 ([RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649), [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650), [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659)): very deeply nested JSON could overflow the stack, a raw JSON value read from a map skipped its check, and one error message could be broken text. The admin helper reads JSON from local programs, so a crafted message could have crashed it (no code could run, and no data was at risk). Also `serde` 1.0.230 and `pin-project-lite` 0.2.19, because the versions before were withdrawn by their authors.

## [0.1.0-alpha.13] - 2026-11-23

### Fixed

- After "Install security updates", or any other install, the check right after now sees it at once. Before, DeeCure read the package list at most once an hour, so it could still say the updates were waiting.

### Security

- `url` 2.5.9 ([RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592)): a crafted URL could crash a program that reads its origin. DeeCure gets it through the desktop app's toolkit.
- `cookie` 0.18.3 ([RUSTSEC-2026-0594](https://rustsec.org/advisories/RUSTSEC-2026-0594)): encrypted cookies could be forged in programs that fork. The desktop app's toolkit does not fork that way, so DeeCure was not exposed, but it no longer ships the affected version.

### Changed

- Newer building blocks underneath: zbus 6 for talking to the system (D-Bus), rusqlite 0.43 for the history database, and Tauri 2.12.7 for the window. Nothing changes in how DeeCure looks or works; an existing history database opens as before.

## [0.1.0-alpha.12] - 2026-11-23

### Added

- **Power saver on battery** (Power › Power Profile › Power controls, and Optimize): when you unplug the charger, the power mode changes to Power saver, and when you plug it in again, your mode comes back. A mode you pick yourself stays. No password needed.
- **Turbo on battery** in Power controls: turn CPU turbo off on battery only. On the charger, turbo follows the CPU turbo setting.
- **A new warning, "Battery charges past its limit"**: the battery keeps charging 3 points or more above a charge limit that is in use, for 10 minutes. The laptop's firmware is then not following the limit.
- **Optimize: Save power when you are away.** The screen turns off after 5 minutes without use, and on battery the laptop sleeps after 15 minutes, offered only when yours never does or waits much longer. Video, calls, and apps that ask to stay awake still keep it on. Each step can be unticked.
- **Optimize: Turn off ModemManager if there is no modem**, and the Bluetooth service if there is no Bluetooth chip, only while the service really runs.
- **Optimize: Use Power saver on battery** shows your real use on battery: the average watts, the share of the battery an hour, and how long a charge lasts (with a charge limit, a charge to that limit).

### Changed

- **Limit battery charge to 80%** is offered for every battery that has no limit in use, not only for laptops that were on the charger most of 14 days. A lower limit you chose, such as 90%, is left alone.
- On laptops that follow a charge limit only in the Custom charge mode (Dell), a limit set in DeeCure also sets Custom, with the same password. Power controls shows stored limits that do nothing in another mode as "Not in use".
- When the firmware keeps other numbers than you asked (a Dell allows a start of 50-95% and a stop of 55-100%), DeeCure keeps the real numbers and tells you.
- A kept charge limit or charge mode that the laptop lost is set again when the charger is plugged in or out.
- After a fix from Optimize, its item is checked again at once and shows as done.

### Fixed

- Steps that need no password (the keyboard light, radios, Wi-Fi power saving, firmware updates, and your own Flatpak cleanup) no longer show as Admin, and work in Basic access.
- A fix with nothing left to change now says so, instead of "The fix could not run".

## [0.1.0-alpha.11] - 2026-11-16

### Added

- **A website** at [krisskad0.github.io/DeeCure](https://krisskad0.github.io/DeeCure/): what DeeCure does, who it is for, screenshots, privacy, an FAQ, and the one-command install and package downloads for the newest release. No tracking and no cookies.
- **Who DeeCure is for** ([docs/07-user-guide/use-cases](docs/07-user-guide/use-cases/README.md)): one short page per role (new to Linux, laptop owners, developers and data scientists, gamers and creators, people who look after other PCs, sysadmins, security and privacy minded people) and a table per field, each with the everyday problems DeeCure solves and where to click.
- **42 more plain-English explanations** (contributed by painbaba): 18 services (web servers, databases, Ollama, VPNs, laptop power and memory tools, and Ubuntu desktop services like systemd-oomd and fprintd), 12 ports (including risky ones: the Docker API without TLS, Telnet, FTP, Elasticsearch, Ollama, and Jupyter, and VPN, Cockpit, and mail ports), 6 kernel log errors (soft lockups, hung tasks, SATA link resets, AMD and Intel GPU hangs, and Bluetooth timeouts), and 6 packages (TLP, Google Chrome, Visual Studio Code, VirtualBox, Wine, and GNOME Tweaks).
- **Hardware › All Parts**: every physical part in one table: processor, memory, graphics, drives, battery, fans, cameras, the fingerprint reader, keyboards and the keyboard light, touchpads and mice, screens, sound cards, network chips, USB and USB-C, Thunderbolt, and Bluetooth devices, each with a link to its details. Below it, **Slots and sockets**: the SATA ports with the drive on each, and with your password once, every memory slot, PCIe and M.2 slot (used or free), and socket the maker lists.

### Changed

- **A clearer sidebar.** The pages are now in 7 groups, and each group answers one plain question: Monitor, Machine, Software, Running, Data, Network & Security, and Tools. Overview comes first, with no group.
- A new **Devices** page has Ports & Devices (it was Hardware › Peripherals), Displays, and Audio. Display & Audio is gone.
- New names: **Operating System** (was System), **Apps & Updates** (was Packages), **Containers & VMs** (was Containers), and in Hardware, **Memory Modules** and **Drives**.
- Updates moved to Apps & Updates, and Firewall moved to Security, next to the "Firewall enabled" check.
- Fewer duplicates: the boot history is on Operating System › Boot (Logs › Boots is gone), Time sync is on Time & Locale, the package cleanup is on Storage › Cleanup, and Network › Traffic links to the throughput chart on Performance › Network instead of showing it twice. Apps & Updates › Permissions is gone, because it was the same table as Privacy › App Permissions.
- Old links and bookmarks to moved sub-pages open the new place. Saved findings and turned-off warnings keep working, because no rule changed its ID.

### Fixed

- **Optimize could delete all Docker data.** "Remove leftover settings of removed packages" purged every removed package, and a purge still runs the package's removal script. After moving from Ubuntu's `docker.io` to Docker's `docker-ce`, purging `docker.io` deletes `/var/lib/docker`, with every image, container, and volume. Packages whose removal script deletes data or turns off a service an installed package uses (such as `containerd` next to `containerd.io`) are now left out and named, and the admin helper refuses them too.
- Optimize no longer removes a snap you turned off: its only version counted as an old version.
- Optimize and Power › Sleep no longer offer power saving for a device whose driver keeps it awake anyway, where it changed nothing, or for a Bluetooth radio, which the kernel keeps awake on purpose so it does not drop connections.
- Updates that Ubuntu still rolls out in stages (phased updates) are no longer installed early or counted as waiting. Apps & Updates › Updates shows them as "Waiting for Ubuntu".
- The advice to clean the fans now looks at how long heat slowed the CPU (1% of the time or more), not how often: thousands of very short slowdowns a day are normal for laptop chips.
- The agent could fail on its very first start with "table series already exists" when two agents opened the new database at the same time. Each schema step now takes the write lock and skips what the other agent already did.
- The one-command install could install an older pre-release: it took the first release in GitHub's list, and GitHub listed 0.1.0-alpha.9 before 0.1.0-alpha.10. It now picks the highest version, as the in-app updater does. The install script comes from the main branch, so this fix reaches everyone at once.

## [0.1.0-alpha.10] - 2026-11-04

### Changed

- **Optimize** has a new look. While it checks, a radar animation shows the areas being checked and how long it has run. The result shows how many checks passed and how many items wait, with fixes, advice, and password needs counted. Each item is a card with what was measured and what to do, and a path bar with **Next** walks you through them one by one. Items can be filtered by area, and a round **Scan** button runs the checks at once.
- Optimize shows the check live: each of its 8 parts (start-up, disks, old kernels, devices, hardware health, space, packages, and updates, usage history, drivers and firmware) says when it waits, runs, and what it found, and found items appear as soon as their part finishes.
- Optimize checks by itself only once a day, and keeps its last result after the app restarts. Otherwise it checks only when you click **Scan** on the Optimize page. The Refresh button no longer starts it.
- Overview › Summary shows how many Optimize items wait now at the bottom of the Health score card, with a round **Scan** button that opens Optimize, where a big round Scan button starts the live check (Expert level, like the Optimize page).

### Fixed

- After a fix, Optimize says the list may be out of date, so a fixed item is not taken as still needed.
- Optimize always failed on some laptops with "the agent did not answer within 10 seconds": its checks took 10.6 s. The desktop now waits up to 60 seconds for the Optimize checks, and keeps 10 seconds for everything else.

## [0.1.0-alpha.9] - 2026-11-04

### Added

- **Use per app over time**: which apps used the battery, CPU, memory, and internet today or this week (Power, Performance, Network).
- Network › Traffic › **Download by app over time** and **Upload by app over time**: which apps used the internet in the last 24 hours, 7 days, or 30 days. TCP only, and said so: QUIC and other UDP traffic (video sites, Google) is not counted, so real use is higher.
- Performance › CPU and Memory › **CPU use by app over time** and **Memory use by app over time**: the busiest apps and services over the last 24 hours, 7 days, or 30 days, with the top 5 as lines and the rest as bars (CPU time and average share; average and peak memory). Saved every 5 minutes, also for apps you have closed since. No password needed.
- Power › Battery › **Battery use by app**: which apps used the battery today, yesterday, or in the last 7 days, as a share of a full charge and in watt hours, like a phone's battery screen. It is an estimate (Linux has no power meter per app): each minute on battery, the usual low drain goes to "Screen and system at rest", and the drain above it is split by the CPU and graphics time each app and service used. No password needed; nothing is counted while charging.
- Before an update, Settings › About shows everything that is new in it, grouped (New, Fixed), not one line. After an update, the app says "DeeCure was updated to X" once, with its main change and a link to everything new; Settings › About keeps the notes of the version you have. The "update available" notification names the main change too.
- Every GitHub release carries its real notes from this changelog (it said only "See CHANGELOG.md" before); a release without notes is refused. The notes of 0.1.0-alpha.6, alpha.7, and alpha.8 were filled in.
- `make update-systemd-test`: the in-app update, the automatic update, the repair, and the helper's sandbox, tested with systemd running as on a desktop.

### Fixed

- The agent read its whole history (600,000 points after a few weeks, and more over time) every time the app refreshed and every minute for the warnings, to find the newest value of each reading: about 30 ms each time. It now jumps to the newest point of each reading: 0.6 ms, with the same answer.
- A DeeCure window closed to the tray (or minimized) kept reading data every few seconds, using CPU and battery while nobody looked. It now reads nothing while hidden, and reads at once when shown again.
- The temperature reading took about 35 ms of CPU every minute on Dell laptops: firmware sensors (Dell SMM and WMI, the NVMe drive) are slow, and SMM calls briefly stop every CPU core. Slow sensors are now read every 5 minutes, the battery's duplicate sensor and current readings are skipped, and the CPU temperature is still read every minute (7.5 ms a minute on the test laptop).
- A line chart that first had too little data (such as Power › Battery › Charge level while it loads) stayed at a fixed 600 pixels and left an empty strip on the right; charts now fill their panel. Power › Battery: "Battery use by app" now has the full width above Health trend, which was stretched with empty space beside it.
- Dropdowns open DeeCure's own list, in the app's style (rounded card, highlight, a check on the chosen option), instead of the system's list, which could not be styled. Keyboard use works as before: arrows, Enter, Escape, and a letter to jump.
- Number boxes (warning limits, charge limits), table search boxes, and checkboxes now match the buttons and dropdowns: the same height, border, corners, and focus ring, without the system spin arrows.
- Every button, dropdown, fold ("Show all", "How to fix"), and link shows the hand cursor. Buttons share one look with clear hover, press, and keyboard-focus states; text buttons (Open, View) get a hover area instead of an underline; dropdowns match the buttons with DeeCure's own arrow in light and dark mode.
- Settings › General uses the full width with three clear groups (Display, Charts and live data, Startup), and its controls line up. "Start at login" was a fixed "On" label that looked like a setting; it is now "Background agent" with its real state (Running or Not running) and why it is always on. The tray switch is greyed out, with the reason, when the desktop has no tray area, instead of failing after a click.
- The one-command install (`install.sh`) repairs a DeeCure update that stopped half way: apt refuses a half-installed package ("needs to be reinstalled"), so the installer puts the new packages in place with dpkg first. `install.sh` is served from `main`, so this works without a release.


## [0.1.0-alpha.8] - 2026-11-02

### Fixed

- Updating DeeCure from the app (or automatically) stopped half way with "Message recipient disconnected from message bus without replying": the new package stopped the very service that was installing it. No DeeCure service is stopped during an upgrade any more. If it happened to you, run `curl -fsSL https://raw.githubusercontent.com/krisskad0/DeeCure/main/packaging/install.sh | sudo sh` once in a Terminal.

## [0.1.0-alpha.7] - 2026-11-02

### Fixed

- Installing a kernel update (Install security updates, Install updates) or removing old kernels through DeeCure failed half way with "Read-only file system": the admin helper's service made `/lib/modules` read-only for apt. If it happened to you, run `sudo apt-get install -f` once in a Terminal to finish the update.
- Updates of programs such as `sudo` and `passwd` would have failed the same way: the admin helper's service could not install programs that run with their owner's rights.
- Admin actions are safer: an update or install never removes another package and keeps settings files you changed (instead of stopping half way at apt's question); "Remove packages no longer needed" refuses when it would remove the desktop, the network, sudo, or the running kernel; the login screen, D-Bus, and logind are never restarted (that ends your session), and more essential services can never be turned off (other login screens, AccountsService, DNS, Wi-Fi, SSH, UDisks); turning the firewall on lets SSH in first, so a remote session stays connected.
- "End process" refuses GNOME Shell, the session manager, Xwayland, D-Bus, PipeWire, and the same parts of other desktops: ending one signs you out at once and unsaved work is lost.
- Kept power settings that can make some computers freeze (PCIe power saving, suspend type, device power saving, compressed swap) are skipped once after a start that ended without a normal shutdown, with the reason shown. `deecure.nosaved` on the kernel command line skips every kept setting.

## [0.1.0-alpha.6] - 2026-11-02

### Added

- Overview shows the GPU: a tile (CPU, GPU, Memory, Disk, Network, Battery) with how busy the graphics card is, and a GPU line in the utilization chart. AMD and Intel graphics report it; for NVIDIA's own driver the tile says it does not report busy time. A computer without a graphics card shows no GPU tile or line. The busy time is kept in the history from now on.

- "How to fix" opens cleanly: an arrow that turns, the steps numbered in a light box, and opening one issue no longer stretches the card next to it.
- Overview › Issues shows each issue as a card, two per row, with a colored edge for how serious it is, the sub-page it belongs to, and Open and Fix buttons, instead of wide rows with half the width empty.
- A sub-page with a warning says what it is at the top, with "Show where" and Fix, and the panel that shows it gets an outline and a "Warning here" badge. Overview's issue rows open that sub-page.
- The sidebar marks the sub-page with the warning, not only the page: for example a dot on Hardware › Sensors for a hot part, or on Storage › Overview for low space. Notifications open that sub-page too.
- Updates, Disk Usage, Hardening, Open Ports, Connections, Sign-ins, App Permissions, and Startup Applications are easier to scan: pending updates are rows with the version change and a note when a new kernel waits; the largest files are ranked bars; hardening is a pass bar; ports reachable from other computers come first; connections show the programs and far ends with the most; sign-ins show what runs with sudo most; app permissions list who can use the camera, microphone, and location; the full tables are under "Show all".
- Accounts, Security, GPU, Installed packages, Crashes, Routes, and suspend battery use are lighter: users are cards and the groups that give extra power come first; AppArmor is one bar of how many processes it limits (its table no longer runs past the panel); graphics use per app and the biggest packages are ranked bars; no crashes and the internet route are one line each; battery use while suspended says what is normal and shows each suspend as a bar.
- Logs › Journal and kernel messages show who writes the most and which messages repeat, as ranked bars above the table.
- Disk I/O, Sensors, Scheduled Jobs, and Activity are lighter: disk use per service and process are ranked bars; thermal zones are bars of the room left before the system slows down; fans are chips; cron jobs and timers are short rows with their schedule in plain words ("Every 10 minutes", "Every day at 00:00") and the next run; package history has a per-month chart and device events show the most plugged devices.
- Performance › CPU (Expert), Network › Interfaces, and Hardware › Summary (Expert) are lighter: cores are tiles with their speed and heat slowdowns under one summary line, interrupts are ranked bars, network interfaces are tiles (virtual ones only counted), and errors are one green line unless something is wrong; the full tables are under "Show all".
- Long tables are shorter: every table shows its first 8 rows with "Show all N" to see the rest. Search and filters still look at every row, and tables under "Show all" show everything.
- The weekly summary works again after the first one was shown: the agent stored "nothing waiting" in a form it could not read back, so every later weekly check failed (other notifications were not affected).
- Containers › Images and Volumes is lighter: named images are tiles (unused ones greyed), unnamed leftovers and unused volumes are counted with their size, and the largest volumes are bars; the full tables are under "Show all". Scheduled Jobs › All: the timers table fits, with the started service shown only when it differs from the timer.
- Hardware › Firmware and Peripherals are lighter: firmware updates and security checks show what needs attention first (with a pass bar), PCIe links are one line when all are fine; the full tables are under "Show all".
- Power › Sleep is lighter: sleep events are a summary and bars of how long each recent sleep lasted, wake sources show only the devices that signalled (with Stop waking), and CPU sleep states are bars; the full tables are under "Show all".
- Packages › Sources is lighter: each software source is one row with its site, type, and signing; snaps are tiles with "+N old"; packages from no repository are chips; the full tables are under "Show all".
- Hardware › Processor is lighter: cores are small tiles grouped by type, power limits show the limit that applies as big numbers, caches are grouped by level, and CPU security flaws are one line when none is open; the full tables are under "Show all".
- Services › System Services (Expert) is lighter: cost per service and the most exposed services are ranked bars, exposure levels are one bar, and service setup is a summary with only the services changed here; the full tables are under "Show all". System › Boot (Expert) no longer repeats the slowest units.
- Overview is tidier: panels in a row line up; active issues are one short row each (the full text stays on Issues); disks are meters for every disk instead of a donut that repeated the Disk tile; subsystems are a grid of tiles; top processes are ranked bars; recent activity shows 5 changes with long titles cut to two lines.
- Panels side by side now end at the same height on every page.
- System › Kernel is easier to read: the running kernel with its boot options as chips, installed kernels as rows with their status, modules as ranked bars, and in Expert a one-line "as shipped" summary of the kernel settings (with anything worth a look listed) and of the modules; the full tables are under "Show all", and modules no longer show twice.
- Performance › Memory is easier to read: a memory map (one bar of what fills RAM, with cache striped, three totals, and one sentence on whether it is a problem) replaces the donut and the "Where memory goes" table; the biggest users, apps and services, and processes are ranked bars with the full tables under "Show all"; swap has a usage meter.
- Overview: the Health score card says more: its level (Healthy, Fair, At risk), how it moved since last week with a small trend line, how many critical, warning, and info problems are open, and each area that takes points off with the problem behind it, linking to that area.
- Overview › Health Score: the score breakdown is no longer a plain table. It shows how the score is reached ("100 −5 Containers −5 Storage = 90") and a card per area, with its points kept as a bar, its status, and its open problems, linking to the area.
- The level label of each issue (such as "Warning") is a small badge again, instead of a tall coloured block as high as the whole issue.
- Logs, Activity, Processes, and Display & Audio no longer show an "Unknown" status: they are records and views that no warning covers, so they show no status badge, like Optimize and Settings.
- Activity › Timeline can show more: it starts with the newest 20 changes and has **Show 20 more**, with "Showing 20 of N changes", and a **Period** menu (7, 30, or 90 days) with **Show older changes** at the end. Before, it stopped at 60 changes without saying so, and only covered 7 days.

### Changed

- Overview shows the health score once, as the gauge panel with what takes points off, now next to the chart. The duplicate tile is gone.

### Fixed

- "The cooling cannot keep up" no longer fires on a cool laptop: a heat slowdown counts only while the CPU is within 15 °C of its own limit. Modern CPUs touch their limit for a split second in turbo bursts at 55-65 °C; that is normal.
- "The firewall is off" counts each open port once (not once for IPv4 and again for IPv6), and leaves out ports Docker publishes, which ufw does not filter (the container warning covers those).
- "Disk will be full in N days" no longer gets stuck: a disk that is flat or emptying over the last day is not filling, a laptop that sleeps at night still gets a forecast, and any warning no check has confirmed for a day closes. Before, a warning from an older version (which counted a one-time jump as daily growth) could stay with its old numbers.
- **Refresh** now reads the numbers again right away (CPU, memory, temperatures, disks, network, battery) instead of showing the last one-minute reading again. The icon spins while it works, then "Updated" shows the time. History and warnings are not affected.
- Warnings that need a problem to last ("hot for 5 minutes", "fan stopped while hot", memory and disk stalls, draining on the charger, clock not synced, weak Wi-Fi, heat slowdowns in the last hour) now count real time. The extra check after a fix no longer counts as a whole minute, so it can never bring a warning forward. Checks that run every 5 minutes are timed by the clock.

## [0.1.0-alpha.5] - 2026-11-02

### Added

- Admin reads (with your password, through the helper): every memory slot with the board's most memory, free slots, channels in use (a warning for single-channel memory), soldered or removable, and rated against running speed (Hardware › Memory); every BIOS setting with its default and allowed values, and whether BIOS passwords are set (Hardware › Firmware, Expert); NVMe firmware slots, block formats, and power states, and each drive's self-test log (Hardware › Storage Devices, Expert).
- Admin measurements (Expert, when asked): the chip's measured power per part over one second (Performance › CPU), the whole chip's low-power counters since start, with a warning when it never reached its deepest sleep, and wake-ups per process counted for 5 seconds (Power › Sleep).
- Admin reads for accounts: every sudo rule, with rules that allow everything without a password marked (Accounts › Groups), and the SSH server's real settings from `sshd -T` with the weak ones listed (Accounts › SSH).
- Two new health warnings, from a daily admin read (`deecure-health.timer`, no password): **drive wearing out** (NVMe life used at your limit, default 90%, a critical flag, replaced or unreadable sectors, or the drive's own "failing" verdict) and **SSH lets root sign in with a password**. Install `smartmontools` for the drive check.

### Fixed

- Temperatures on Hardware › Summary, Processor, and Sensors are judged against each part's own limits, as the warnings do, instead of a fixed 80 and 90 °C; a sensor without limits gets no colour instead of a guess.
- Security › Overview no longer says "automatic security updates on" while they have stopped working; it shows the same warning as Overview › Issues, and that warning's help now explains metered connections step by step.
- Malware checks that fail now say what they found ("A startup app runs from a temporary or download folder") instead of the passing sentence with "Check:".
- Storage › Overview's chart line marks where "low on space" really starts for that disk, instead of a fixed 85%.
- Hardware › Memory and Storage › Filesystems count apps stopped for memory and disk errors from the last 7 days, instead of "see the kernel log".
- Network › Interfaces no longer shows two different "link speed" values: the one from the Wi-Fi scan is the network's top rate.
- Settings › Access shows the helper's real number of actions (32), and Hardware › Summary says that drive health needs Full access.

### Removed

- Privacy › Device Access: the "Recent access" panel, which only said a history "comes in a later version".

## [0.1.0-alpha.4] - 2026-10-24

### Added

- Three view levels: **Beginner** (the default: the sidebar, page tabs, and search show only 8 pages and 22 sub-pages), **Advanced** (every page), and **Expert** (also data sources, commands, raw columns, and deep details). Switch in the top bar or Settings › General. Links inside pages still open other pages from Beginner, with a note and a **Switch to Advanced** button. The first-run screens ask "Are you new to Linux?" to pick the level. A saved choice is kept.
- Expert processor details: each core's speed now, allowed range, speed policy and energy preference, preferred cores, and heat slowdowns (with a per-second rate); the chip's power limits, caches, revision, running and installed microcode, and every known CPU flaw with its state; busiest interrupts per second; processes waiting for the disk; and the share of time in each CPU sleep state (Power › Sleep).
- Expert memory details: where every byte goes (apps, file cache, shared memory, kernel caches, page tables), hard page faults and swapping per second, memory per app and service with the app's own memory apart from file cache, real memory (PSS and USS) of the biggest processes, out-of-memory scores, swap and compressed swap, huge pages, the out-of-memory guard's limits, and memory error counts per module (Hardware › Memory).
- Expert drive details: disk use per service and per process (per second and since start); each drive's scheduler, queue, block sizes, TRIM support, partition table and alignment, SATA link, NVMe firmware and temperature limits, and PCIe link against the most both the drive and its slot support; weekly TRIM state; each filesystem's mount options, inode use, and recorded errors (Storage › Filesystems); and every PCIe link with its link errors (Hardware › Peripherals).
- Expert graphics details: each card's clock (or "resting"), allowed range, time in power saving, why it is slowed down, power, whether a second card sleeps and which app keeps it awake, and its screens; graphics use per app (render, video, other engines, memory); and the graphics software: session type, renderer (with a warning for software rendering), Mesa and NVIDIA versions, the fitting video-decoding driver, formats decoded in hardware, and this boot's graphics firmware (Hardware › Graphics).
- Expert network details: the Wi-Fi link (signal in dBm with a plain verdict, band, channel, speed, security, power saving); TCP data sent again (now and since start), failed and reset connections, and UDP drops; errors, drops, and link changes per interface; DNS per connection with DNSSEC and DNS over TLS; routes and VPN routing rules (DNS & VPN); and traffic per app from open TCP connections, labelled "TCP only" (Traffic).
- Expert power details: the battery's voltage against its design minimum, current, power, temperature, health, manufacture date, charge limits, and charge modes; chargers and what a USB-C charger offers against what the laptop accepts; battery used per hour during each recent suspend (Power › Battery); the suspend type and what last woke the computer, every device allowed to wake it with plain names, and devices that could save power but do not (Power › Sleep).
- Expert temperature details (Hardware › Sensors): every thermal zone with where the system slows down, starts fans, and shuts down, and the room left before it slows; cooling devices in plain words (CPU speed limit, lowered heat limit, fans); and heat slowdowns over time next to the CPU temperature, from a new stored counter.
- Expert process drawer (Processes › All Processes, click a row): where the process comes from (program, package, parents, its own processes, the app or service it belongs to), how it is scheduled (CPU time, priority, scheduling, disk priority, CPUs it may use, its busiest threads), its open files against its limit, its sandbox and rights (AppArmor, capabilities, seccomp, namespaces), and what it costs (real memory, swap, hard faults, disk, graphics time, out-of-memory score). Other users' processes say plainly what is hidden.
- Expert services and boot: the cost of each service (CPU now and in total, own memory, peak, disk, tasks); each service's setup (state in plain words, what turns it on, overrides made on this computer, who blocked it: this computer or its package, restarts with the policy); how locked down each service is (systemd's exposure score); what the desktop really waited for at boot (the critical chain, with the slowest step marked); and every unit's start time (System › Boot).
- Expert kernel details (System › Kernel): every kernel setting from the sysctl files with its value now, the package it comes from (or "This computer"), whether its file was changed, and whether a later file replaces it; file watches used against the limit and the programs using most; open files; loaded modules with taint letters and the devices they drive; extra drivers (DKMS) and kernels they are missing for; kernel lockdown; and time sync (server, offset, delay).
- Expert firmware and ports: the firmware security level (HSI) with what it means and every check behind it, Secure Boot and your enrolled keys, management engine version, TPM and whether it unlocks the disk, memory protection from devices, Thunderbolt security, hardware clock, virtualization and KVM, and the UEFI boot entries in boot order (Hardware › Firmware); every USB device's real speed, with USB 3 devices held to USB 2 speed pointed out, USB-C ports with their roles and modes, and Thunderbolt devices with their approval (Hardware › Peripherals).
- Expert devices and hardware errors: cameras, fingerprint reader, touchpads, batteries of mice and headsets, printers, and network chips with Ethernet speed against what the chip supports (Hardware › Peripherals); every screen from its own EDID (maker, model, year, size and pixel density, refresh range, colour depth, HDR) and the backlight (Display & Audio › Displays); sound cards with their codecs (Audio); and one hardware errors panel with the last 7 days of kernel-logged faults by kind, PCIe and memory error counters, driver crash dumps, and drivers Ubuntu offers (Hardware › Summary).
- Expert software: a package drawer with the newest version offered, every source, what it needs and what needs it, and its changed files (Packages › Installed); package health with held, half-installed, and no-repository packages, every snap version (old versions and classic snaps marked), the snap refresh schedule, and Flatpak runtimes no app uses (Packages › Sources); and the full check of every installed file against its package, started only with its button, at low priority (Security › File Integrity, replacing the "comes later" note).
- Expert security and containers: whether automatic security updates are on and what their last runs really did, such as "stopped: the connection is marked as metered" (Security › Overview); every running process grouped by AppArmor profile and mode; network and disk bytes per running container; and the Docker build cache with what can be removed (Containers › Images and Volumes).
- Expert power controls, each with a preview and undo: battery charge limits (presets or your own start and stop), charge mode, CPU turbo, keyboard backlight, radios, and Wi-Fi power saving (Power › Power Profile); stop a device waking the computer, and try power saving for devices that have it off (Power › Sleep). The admin helper writes only to the exact battery, turbo, and device power files, checks each against the live system, and never stops the lid, power buttons, or keyboards from waking the computer or gives power saving to keyboards, mice, or sound devices.
- Power settings are kept after restart: charge limits, charge mode, turbo, and device wake-up and power saving are set again at each start by a small boot service, after the same checks, and skipped for a device that is not the same one. Power › Power Profile lists what is kept and whether it was set at this start. Setting a value back to what it was stops keeping it.
- More power controls (Power › Power Profile): the highest CPU speed on battery (80, 60, or 40% of the top speed; full speed on mains, set again at each plug in and unplug), the PCIe power saving policy, and the suspend type. PCIe saving and deep suspend can misbehave on some hardware, so they are tried for this session first and kept after restart only when you press **Keep**.
- Optimize page (Tools › Optimize, Expert level): every improvement a measurement on this computer shows is needed, with the numbers, and nothing "just in case". Fixes open the usual preview: stop "wait for network" from delaying boot (only when nothing that starts at boot needs the network), turn on the weekly TRIM for SSDs, remove old kernels, and let devices with power saving off sleep when idle. Advice for what software cannot change: heat slowdowns in the last 24 hours, narrow or slow PCIe links, USB 3 devices at USB 2 speed, a worn battery, a restart waiting for a new kernel or microcode, and memory errors. Every check that found nothing to do is listed with what it measured.
- Optimize, batch 2: each cleanup part over its size limit, packages no longer needed and leftover settings, updates, the firewall, and the power mode; a size cap for the system log and fewer snap versions (only when they grew back after a clean-up), unused Flatpak runtimes, the file-watch limit, a better scheduler for hard disks, compressed swap (zswap) when swapping stays high, and finishing a broken package install; a charge limit of 80% or a gentler charge mode when the laptop was on mains most of 14 days, turbo off on battery when heat slows it on battery, and wake-ups with the lid closed; the hardware video driver, a second graphics card that stays awake, drivers Ubuntu recommends, firmware that failed to load, firmware updates, and extra drivers (DKMS) missing for a kernel. Checks that need history say how much they have so far.
- New stored readings: on mains or battery, swap-ins and hard page faults per second.
- Health warnings (docs/01-product/health-warnings.md): about 50 warnings, up from 16, about harm and never about use. They use each part's own limits (CPU, drives, graphics, Wi-Fi), need a problem to last (most 5 minutes), and cover heat and cooling, fans, CPU and memory errors, memory and disk stalls, apps stopped for memory, disk errors, read-only disks, `/boot` and EFI space, file slots, battery heat, faults, running empty, and a weak charger, graphics hangs and no acceleration, kernel crashes, PCIe and firmware errors, USB over-current, thermal shutdowns, services restarting in a loop, the clock, broken package installs, stopped automatic updates, internet not reachable, network errors, weak Wi-Fi, AppArmor, Secure Boot, and CPU security flaws. Each has a help page.
- Settings › Notifications › Warnings and limits (Advanced and Expert): turn any warning off, or change its limits; the default is shown next to each value, and values stay inside a safe range.
- Hardware problems the kernel logs now appear on Activity › Timeline and in the weekly report.
- Updates (Settings › About › Updates): DeeCure checks GitHub for a new release every day (or week, or never), tells you once, and installs it after your OK, or automatically with a small daily timer if you choose (not on a metered connection). Every package is checked against the release's checksums and its own name, version, and architecture, and only a newer version is installed. Nothing about the computer is sent; the privacy texts now say that the update check is the one connection.
- What closing the lid does, separately on battery and plugged in (suspend, lock, do nothing, or power off). It applies after the next restart, and the app says so until then; it also names another settings file that overrides it.
- Fewer tabs: Logs, Activity, Scheduled Jobs, Containers, Backups, and Accounts merge tabs that showed the same kind of list (89 tabs become 77). Old links open the merged tab at the right part.
- Performance › Disk I/O shows each drive's type (SSD, hard disk, USB drive) and size, so you can tell the drives apart.

### Changed

- DeeCure describes itself as what it now is, deep insight into every layer of the computer: the app menu entry (more search words, such as battery, temperature, fan, and optimize), the app store listing, the package descriptions, and the README.
- "CPU very hot" uses the CPU's own limit and needs 5 minutes near it, instead of a fixed 90 °C (many laptop CPUs run at 90-95 °C under load by design). "Main disk almost full" looks at free space in GB and percent together (under 10% and 20 GB: warning; under 5% or 5 GB: critical) instead of 85% and 93% used, so a large disk with hundreds of GB free no longer warns; other disks, `/boot`, and the EFI partition have their own warnings. The Storage page shows the same warning.

- The package details panel points to Packages › Cleanup for removing packages no longer needed, instead of saying it "comes with the fix engine".
- Faster install: `install.sh` skips optional "recommended" packages (about 30 MB and 57 packages less on a new system; the tray library is still installed), skips refreshing package lists that are less than 6 hours old (and refreshes and retries if an install then fails), and says what it is doing while it downloads.

### Removed

- The greyed-out **Export** button on every page, which did nothing. Settings › Data › **Export report** exports the whole report.
- Three panels that said "Requires Full access" but could not show anything even with Full access: Disk I/O › Top I/O processes, Power › Top power consumers, and Network › Traffic by application. They come back when DeeCure can measure use per app.

### Fixed

- "Disk will be full in about N days" no longer fires after a one-time jump, such as a big install or build followed by flat use: the disk must keep filling over both the last day and the last 3 days, with 3 days of readings, and the slower rate is used. The text now says GB a day. The Storage page's "Full in" tile uses the same forecast, and says how many days of readings it has so far.
- Power › Power Profile "Closing the lid" read only `/etc`; it now reads every logind settings file the way logind does, so a vendor or `/run` setting is no longer missed.
- One part of a page that fails to draw no longer blanks the page: it shows the reason and "Try again", and the rest keeps working.
- Rows were dropped or doubled where two had the same name: two untagged Docker images, two wake sources, two jobs with one name, and the "System › System" breadcrumb.
- Stopping the agent while a folder-size scan ran waited for the scan; it now stops within 5 seconds.

- `install.sh` on a bare system with only `python3-minimal` (no `json` module) now installs `python3`, and says "could not read the release list" instead of "no published release" when it cannot read GitHub's answer.

## [0.1.0-alpha.3] - 2026-10-23

### Fixed

- The first health score is no longer delayed by the one-time history import: the import waits until the first check of the computer is done.

- Right after installing, the app said the agent was unreachable until the next login: the package only enabled the agent for future logins. It now starts the agent for everyone signed in (and restarts it after an upgrade, and stops it on removal), and the app and `deecure` start it themselves if it is still not running.

### Added

- `make clean-install-test`: the real one-command install from GitHub on clean Ubuntu 24.04 (curl) and 26.04 (wget) containers, run again to update, then uninstall.

## [0.1.0-alpha.2] - 2026-10-23

First published pre-release, for testing (0.1.0-alpha.1 did not finish building). Install it with one command: see the [install guide](docs/07-user-guide/install.md).

### Changed

- Features that are not built yet are hidden instead of shown as placeholders: the Assistant page, Settings › Assistant, and "Add a machine".
- Renamed the app from the working name SysDoc to **DeeCure** (package and command `deecure`).

### Added

- **Phase 3: history and trends.**
- History: the agent saves what changed as events, every 5 minutes: apt and dpkg package changes (also from the newest rotated log), snap and Flatpak apps, USB devices, crashes, memory kills, and failed services from the journal (grouped per hour; failures around a shutdown or logout are left out), boots with kernel changes and unclean shutdowns, config files in `/etc`, autostart, systemd user units, and the crontab (with diffs, without inotify), and DeeCure's own fixes.
- Activity pages read the saved history: the timeline groups apt runs and config files, shows a "new kernel" tip with how to start the previous one, and has Undo for fixes and View for config diffs. Package History adds snap and Flatpak.
- New agent calls: `events`, `event`, `notify_settings`, `set_notify_settings`, `notify_test`, `notifications`, `report`, and `weekly_reports`.
- Disk forecast in the agent: `filling`, `days_until_full`, and `percent_per_day` for every filesystem, and the rule `storage.filling_up`.
- Desktop notifications from the agent: critical problems right away, warnings when asked, quiet hours, no repeats within 24 hours, bursts as one summary. Settings › Notifications saves to the agent and can send a test.
- Weekly summary on Sunday 18:00 (saved, and shown as a notification), listed on Overview › Health Score.
- `deecure history` (what changed, `--since`, `--kind`, `--json`, `--fixes`) and `deecure report` (text, `--html FILE`, `--json`); Export report in Settings › Data.
- Optional tray icon (off by default), with start at login, and one running copy of the app.
- Storage schema version 2: metric names stored once, so 2 years of history on a big machine take 124 MB instead of about 250 MB (`make db-size`, in CI). Old snapshots are thinned, and events are capped.
- KB topic: start once with the previous kernel.
- Every area is checked: new rules `hardware.cpu_hot`, `network.offline`, `packages.updates_available`, `accounts.extra_root`, `jobs.job_failed` (failed scheduled jobs, no longer also reported as failed services), `containers.port_exposed`, and `privacy.popcon`, with KB articles. Overview › Subsystems shows a real number for every row, and "Not checked" instead of "Unknown" for areas without rules.
- New metrics: `net.default_route`, `accounts.people`, `accounts.uid0_extra`, `privacy.popcon`, `containers.exposed`.
- Access level is a real choice (onboarding and Settings › Access): Basic locks admin read-outs and admin fix steps; Full needs the admin helper.
- Settings › Data: keep history for 90 days, 1 year, or 2 years, and Delete history (asks first; restore points and settings stay; deleted history cannot come back from old logs).
- Settings › General: refresh interval (2 s, 5 s, 15 s, Manual; the Refresh button reloads every panel) and temperature unit (°C or °F).
- The app says "Agent needs a restart" when the running agent is older than the app.
- User guide: [Using DeeCure](docs/07-user-guide/using-deecure.md).

- Rust workspace with `deecure-core`, `deecure-agent`, and `deecure-cli` (version and help only for now).
- Shared types in `deecure-core`: categories, severity and UI status, rule and fix IDs, findings, metrics, events, snapshots, timestamps, and JSON-RPC 2.0 messages (`version`, `status`).
- Agent skeleton: listens on a private Unix socket (mode 0600, same user only), supports systemd socket activation, answers `version` and `status`, and cleans up on stop. systemd user units in `packaging/systemd/`, a dev script to install them, and `make agent`.
- Storage: SQLite database at `~/.local/share/deecure/deecure.db` (private, WAL mode) with the six tables, schema migrations, minute-averaged metrics, and an hourly cleanup that rolls old points up into 15-minute and daily averages. `status` now returns open findings from the database. New agent option `--db PATH`.
- Collectors: CPU, memory, filesystems, battery (every minute), and systemd services over D-Bus (every 5 minutes). Inventories are saved only when they change. New agent calls `metrics` and `snapshot`.
- Rules engine: YAML rules checked on load, a small condition language (`and`, `or`, `not`, comparisons), facts from the newest data, and findings that open, update, and resolve on their own. Missing facts never change findings. First rules: `storage.root_almost_full`, `services.unit_failed`, `power.battery_worn`. New agent option `--rules DIR`.
- CLI: `deecure status` shows open problems in plain English with icon, word, and color (honours `NO_COLOR`), and `--json` prints the raw report. The status report now says when the rules last ran (`checked_at`). New `make status`.
- Fixture tests: `scripts/capture-fixture.py` saves a machine's data with private data removed, and a test replays every machine in `tests/fixtures/` through the collectors and rules, checking the exact findings. Three fixtures: a real Dell Latitude 3450, the prototype's "Riya" laptop, and a desktop with no battery.
- First `.deb` package: `make deb` builds it and checks it with lintian; `make deb-test` installs, uses, and purges it in a clean Ubuntu 24.04 container. It ships the agent, the `deecure` command with a man page, the rules, and systemd user units enabled for every user (not for system accounts). CI builds and tests the package on every push and keeps it as a download. CI is also sturdier: retries, time limits, and older runs are cancelled by newer pushes.
- Performance check: `make perf` measures time to first result, idle CPU, peak RAM, and database size against the budget, and CI fails the build when the agent is over it.
- Desktop app (Phase 1 start): Tauri v2 + React + TypeScript in `app/`, with the prototype's design tokens, an app icon, and a first live screen that lists the agent's findings with severity badges and plain-English text. The CLI and the app share one agent client in `deecure-core`. `make app` runs it with live reload; CI type-checks and builds the web UI and lints the Tauri side.
- UI foundations: bundled Ubuntu Sans and Ubuntu Sans Mono fonts (works offline), spec typography, an `Icon` component, and `scripts/gen-ui.py`, which generates the icon set and the 22-page list from the UI spec (checked in CI).
- App shell: top bar, sidebar with all 22 pages and their sub-pages (rail mode and a drawer on narrow windows), sticky page header with breadcrumb, status badge, actions, and tabs, and a 12-column grid. Page status comes from real findings and says "Unknown" for areas DeeCure does not check yet; the agent's `status` now lists the areas it checks. Overview › Summary and Issues show live findings; other pages say they are not built yet and link to their spec.
- Overlays: Ctrl K command palette (every page and sub-page, plus the services the agent knows; arrow keys, Enter, Esc), the notifications list under the bell, the machines list, and toast messages. New Tauri command `snapshot`.
- UI components: panel (info tooltip, Expert-only source chip), buttons, KPI tiles with sparklines and usage bars, inline meter, key-value list, status list, checklist, activity timeline, alert banner, and code and log blocks. A development-only component gallery shows each one with the prototype's sample data. UI tests run with Vitest in `make web` and CI. Charts will be our own SVG components (ADR 0006).
- Charts, drawn as our own SVG components: line/area (stacked areas, threshold, forecast, hover crosshair and tooltip, legend), bar, donut, gauge and gauge group, day × hour heatmap, horizontal bar list, disk allocation bar, 24-hour swim lanes, and lifecycle bar. All appear in the component gallery with the spec's data, with tests for scales, labels, and colours.
- More collectors: network traffic, disk reads and writes, pressure (PSI), temperatures and fans, per-core CPU, memory breakdown, and battery time left.
- Health score: `status` now returns a 0-100 score and the points each area lost (critical −15, warning −5, at most 15 per area). The agent saves it after every check, and `deecure status` shows it.
- New agent calls: `latest` (newest value of every metric), `inventory` (live `system` facts and `processes`), and `max_points` on `metrics`, which averages long ranges so they always fit in one message.
- Overview pages with real data: Summary (KPI row, CPU and memory chart over the chosen time range, subsystems, active issues, health gauge, disk donut, top processes, system facts), Issues (counts by severity), and Health Score (30-day trend and breakdown).
- Performance pages with real data: CPU (load, clock speed, context switches, stacked usage by type, per-core bars, top consumers), Memory (usage over time, composition that adds up to the total, top consumers with swap), Disk I/O (throughput, IOPS, busy time, wait time, devices), Network (throughput, data today, connections, interfaces), GPU (model from the PCI list, driver, honest "not reported" values), and Pressure (some and full, peak in range). New collectors values and the live `network` and `gpu` inventories feed them.
- System pages with real data: Overview (release, desktop, virtualization, Ubuntu Pro, release lifecycle bar from distro-info), Boot (phase times, slowest units, history of boots), Updates (pending packages from a read-only `apt list --upgradable` every hour, apt history), Kernel (installed kernels, modules, taint), and Time & Locale.
- Processes pages with real data: all processes with state counts, user filter, start time, and a row-inspect side drawer; top consumers by CPU and memory.
- New rules: `security.updates_pending` (warning) and `system.reboot_required` (info).
- Hardware pages with real data: machine and firmware (Secure Boot, TPM, BIOS), processor with performance and efficient cores, memory, disks, graphics driver checks, all sensors and fans, PCI/USB/input/Bluetooth devices with drivers, and firmware updates from fwupd.
- Power pages with real data: battery charge, health, capacity, cycles, charge limit, and trends; power mode and battery policies; sleep history from the journal.
- Display & Audio pages with real data: every screen with resolution, refresh, scale, and primary (from GNOME); sound devices, volumes, defaults, and streams (from PipeWire).
- The agent asks D-Bus services only when they already run, and never starts one.
- Storage pages with real data: used, free, inodes, encryption, a 30-day trend with a "full in" forecast, mount points, fstab checks, a background folder-size scan (largest folders and files), and cleanup candidates (Trash, thumbnails, apt cache, old snap revisions, journal, unused Docker images and build cache). Nothing is deleted yet.
- Services pages: memory per system service, user services, and startup applications.
- Scheduled Jobs pages: next-24-hours swim lanes, runs by hour for 7 days, cron (plain-English schedules and next run in local time), systemd timers with results, anacron, and at jobs.
- Fix: the .deb test counts the shipped rules instead of expecting 3.
- Logs pages with real data from the journal: entries of the last 24 hours with hourly volume, errors grouped and classified with a day × hour heatmap, crashes (kernel, systemd, apport), the kernel log, and boot history with unclean shutdowns.
- Activity pages: a 7-day change timeline (packages, configuration, devices, boots, crashes), package history with versions, files changed in /etc, and USB device events. Overview now shows recent activity and errors by hour.
- Network pages with real data: interfaces with addresses and traffic, Wi-Fi signal, connectivity, connections and listening ports with who can reach them, the firewall, DNS, VPNs, and traffic over time.
- Accounts pages: users and admins, groups and what they allow, sessions, sign-ins and sudo use, and SSH keys and server settings.
- Security pages: a posture checklist, packages with security fixes, kernel hardening settings, SUID programs and their packages, and malware signs. New rule `security.firewall_off` (a warning only when ports are open to every network).
- Privacy pages: apps using the microphone, camera, or screen now, snap and Flatpak permissions, and desktop privacy settings.
- Packages pages: every package from APT, snap, Flatpak, and AppImages with size and who installed it, software sources with signature checks, and what could be removed (from a simulation).
- Containers pages: Docker containers with ports open to every network flagged, images, volumes (never offered for deletion), and virtual machines.
- Backups pages: Déjà Dup and Timeshift status and snapshots. New rules `backups.none` and `backups.overdue`.
- Diagnostics: a performance check that names the main cause of slowness, a network test (gateway, packet loss, DNS, internet, IPv6), and hardware tests. New diagnostics runner component.
- Settings: Expert mode, default time range, and narrow sidebar (shared across the app at once), access levels, notification choices, data retention and database size, and About with the agent's version, uptime, memory, and rules. The Assistant page explains what is planned.
- Every one of the 22 pages and 91 tabs now shows real data.
- New package `deecure-desktop`: the app with a menu entry, icons, AppStream data, and a man page. `deecure` stays GUI-free for servers. The container test installs both, checks every library is found, and purges them.
- The agent reads installed packages with `dpkg-query` instead of dpkg's private files.
- Knowledge base: 125 plain-English entries for services, ports, log errors, packages, and how-to topics, shipped in `/usr/share/deecure/kb`. Issues now have a "How to fix" article; services, ports, errors, and packages are explained where they appear.
- Onboarding: three short first-launch screens (welcome, privacy, access level) and a live first check where each area is a real request to the agent. Settings › General can show them again.
- Insights catalog: every insight and whether it needs no password, the admin helper, or is not possible.
- Admin helper (`deecure-helper`): a root D-Bus service with 12 fixed operations and 6 read-outs. polkit asks for the password per operation; inputs are checked against strict patterns and the live system; programs run without a shell; every call is audited; it exits after 2 idle minutes. Installed but never enabled or started by the package.
- Fix engine: 22 fixes with a preview (untick steps, undo and admin badges), live progress, verification, history, and undo. Fix buttons across the app; `deecure fix`, `deecure history`, and `deecure undo` in the terminal.
- Full-access read-outs: SMART disk health, firewall rules, memory modules, and the serial number.
- `make helper-test` (also in CI) tests the helper end to end with a real system D-Bus and polkit in a container.
- Distribution, ready but not published: `packaging/install.sh` (with `--server`, `--beta`, `--dry-run`, `--uninstall`), a signed APT repository builder, a release workflow for `v*` tags, and `scripts/bump-version.sh`. `make install-test` checks the whole path against a repository signed with a throwaway key.
- Install guide rewritten to match what is built.
- Data table (search, filter chips, unit-aware sorting, paging with totals, row selection with a bulk action, Expert-only columns, empty text) and form controls (switch, select, radio cards, field rows, state tiles).
- First real page: Services › System Services, with a KPI row, an alert per failed service, and a searchable, filterable units table. The services collector now also records each service's enabled-at-boot state and restarts since boot.
- Pinned Rust 1.99.1 (`rust-toolchain.toml`), shared lints, `Makefile` (`build`, `test`, `lint`, `fmt`), and a GitHub Actions CI workflow.

- Project documentation in `docs/`: product, architecture, UI design (foundations, shell, 24 components, 22 pages), development, roadmap, packaging, and user guide.
- Repository folder structure for the Rust crates, desktop app, rules, knowledge base, packaging, scripts, and tests.
- Community files: README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, LICENSE (Apache-2.0, proposed).

### Fixed

- The agent keeps answering the app and the CLI while it imports history on its first start.
- Key-value lists in flush panels (24 of them, such as Settings › About) now line up with tables and setting rows.
- Network totals no longer count container traffic twice, and container links (`veth…`) no longer fill the history.
