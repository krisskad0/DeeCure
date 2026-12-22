# Using DeeCure

[Docs](../README.md) › [User guide](README.md)

Everything you need for everyday use, in short steps. DeeCure shows every part of your computer, warns before something breaks, fixes problems safely, and controls battery and power settings.

Not installed yet? On Ubuntu 24.04 or 26.04, paste this in the Terminal, then open DeeCure from the app menu ([details](install.md)):

```bash
curl -fsSL https://raw.githubusercontent.com/krisskad0/DeeCure/main/packaging/install.sh | sudo sh
```

## 1. First launch

DeeCure shows four short screens:

1. **Welcome:** what DeeCure does.
2. **Privacy:** nothing about your computer is sent anywhere. No account. The only connection is a daily check for DeeCure updates on GitHub, which you can turn off.
3. **New to Linux?**
   - **Yes, keep it simple** (Beginner mode): only the pages most people need.
   - **I know my way around** (Advanced): every page and tab.
   - **Show me everything** (Expert): every page, plus technical details.
4. **Access level:**
   - **Basic** (no password): DeeCure sees everything your account can read. That is most things.
   - **Full**: DeeCure can also read admin-only things (disk health, firewall rules) and run admin fixes. Your password is asked each time, in the normal Ubuntu box.

Then a first check runs. Each area turns green, yellow, or red as it finishes. You can change the access level later in **Settings › Access**.

**View level:** switch any time with **Beginner / Advanced / Expert** at the top, or in Settings › General. Beginner shows 8 pages: Overview, Performance, Activity, System, Power, Storage, Security, and Settings. Advanced shows every page: logs, services, scheduled jobs, containers, network, accounts, and more. Expert also shows where each number comes from, the exact commands, extra columns, and deep details. If a link opens another page while you are in Beginner, a note at the top offers **Switch to Advanced**.

## 2. The home screen

**Overview › Summary** shows:

- **Health score** (0-100): 90 or more is healthy, 75-89 is fair, below 75 needs attention. Each problem takes points off its area.
- **Optimize** (Expert, at the bottom of the Health score card): how many improvements wait now, and a round **Scan** button that opens Optimize.
- **Subsystems:** all 13 areas (hardware, power, storage, network, security, and more), each with a number and a status. Click a row to open its page.
- **Active issues:** the problems, most serious first. Each has a button to fix or look.

**Overview › Issues** shows every open problem as a card: its level (colored edge), the page and sub-page it belongs to, what it means, **How to fix** (click to open the steps), **Open** (goes to that sub-page), and **Fix** when DeeCure can fix it.

Status words always come with a color and an icon: **Healthy** (green), **Warning** (yellow), **Critical** (red), **Info** (blue).

### Finding where a problem is

- In the sidebar, a page with a problem has a yellow (warning) or red (critical) dot. Open its list of sub-pages: the sub-page that shows the problem has the same dot.
- That sub-page starts with a box that says what is wrong. **Show where** scrolls to the panel behind it, which has a colored outline and a "Warning here" label. **Fix** is there too when DeeCure can fix it.
- Clicking a notification opens that sub-page.

### Reading a page

Each page starts with the answer: a few counts, a green line when all is fine, or only the things worth a look. Then bars, tiles, and charts. Lists longer than 8 rows show 8 and a **Show all** button; search and filters always look through every row. Full tables are folded under **Show all**.

## 3. Fix a problem

1. Click **Fix** on a problem.
2. DeeCure shows each step: what it does, whether it can be undone, and (in Expert) the exact command.
3. Untick any step you do not want.
4. Click **Apply**. Steps marked **Admin** ask for your password (Full access only; in Basic access they are locked).
5. A progress bar shows how far it is, and **Output** shows each command and what it prints, as it happens.
6. You do not have to wait: click **Run in the background** (or press Esc) and use the rest of DeeCure. The fix keeps running in a small card at the bottom right. Click the card to see it again. You can run more than one fix at a time.
7. DeeCure checks again and tells you if the problem is gone.

Every fix is listed in **Activity › DeeCure Actions**, with **Undo** when it can be undone.

## 4. "Something broke after a change"

Open **Activity › Timeline**. It lists everything that changed in the last 7 days, newest first:

- packages installed, upgraded, or removed (apt, snap, Flatpak),
- configuration files changed (click **View** to see exactly which lines),
- USB devices plugged in and out,
- starts, unclean shutdowns, crashes, and failed services,
- fixes DeeCure made (with **Undo** right there).

If a new kernel arrived, DeeCure shows how to start once with the previous one, to check whether the new kernel is the cause.

Open **Overview › System Check** to see the parts of Ubuntu that most often break after a change: core packages such as Python and the desktop, the package system, start-up, sign-in, admin rights, system files, the network set-up, the release and kernel, and Snap and Flatpak. Each area shows a green OK or what is broken. Each problem lists the package or config file change recorded just before it started, and most have a **Fix** that puts Ubuntu's default back.

## 5. "Why is my PC slow?"

Open **Diagnostics › Performance** and click **Run check**. In about 10 seconds DeeCure names the main cause (CPU, memory, disk, or heat) and the app behind it.

## 6. Notifications and the weekly summary

DeeCure tells you about serious problems, even when the window is closed:

- **Critical problems** appear right away, for example "Disk will be full in about 3 days".
- **Warnings** wait for the weekly summary, unless you turn them on.
- **Quiet hours** (22:00-07:00 by default): nothing appears then; it waits until the quiet hours end.
- The same alert never appears twice within 24 hours.
- **Weekly summary**, Sunday 18:00: your health score and how it moved, what changed, and one tip. Past summaries are on **Overview › Health Score**.

Change all of this in **Settings › Notifications**. **Send a test notification** checks that it works.

## 7. Warnings, and your own limits

DeeCure warns about things that can harm the computer, not about normal use: a busy CPU or full RAM cache never warns ([every warning](../01-product/health-warnings.md)).

- **Each part's own limits:** temperatures are judged against the limit the CPU, drive, graphics card, or Wi-Fi chip reports itself.
- **Only when it lasts:** most warnings need the problem to go on for a few minutes, so a short spike never warns.
- **Each warning says** what was measured, why it matters, and what to do, with a **Fix** button or a help page.
- **Never out of date:** if DeeCure cannot confirm a warning for a whole day (for example the laptop was mostly off), the warning closes instead of showing old numbers.
- **Normal behavior is not a problem:** a CPU that touches its limit for a split second in a turbo burst while it is cool, a disk that jumped once (an install, a snapshot) and then stayed flat, and ports that Docker opens (a firewall cannot block those; the container warning covers them) do not warn as heat, "disk filling", or "firewall".

To change them, switch to Advanced or Expert, then open **Settings › Notifications › Warnings and limits**:

1. Use the switch to turn a warning off. Its open problem closes.
2. Change a limit, such as the minutes near the limit before the CPU warning. DeeCure's default is shown next to it, and the value stays inside a safe range.
3. **Use default** puts it back.

## 8. Battery and power controls

In **Power › Power Profile** (Expert):

- **Charge limits:** Full (100%), Balanced (90%), Long life (80%), or your own start and stop values, when the battery supports it.
- **Charge mode**, **CPU turbo**, and the **highest CPU speed on battery** (full speed again when you plug in).
- **PCIe power saving** and **suspend type** (such as deep): press **Try** first; it lasts until the next restart. Press **Keep** only when everything works.
- **Closing the lid:** on battery and plugged in; it applies after the next restart.
- **Kept after restart:** the list shows what DeeCure sets again at each start, and whether it worked at this start.
- **If the computer froze:** when a start ended without a normal shutdown (you had to hold the power button), DeeCure skips PCIe power saving, the suspend type, device power saving, and compressed swap once at the next start, and says so in that list. To skip every kept setting for one start, press `e` in the boot menu and add `deecure.nosaved` to the line that starts with `linux`.

In **Power › Sleep**: stop a device waking the computer, and let devices save power when idle.

## 9. Optimize

**Tools › Optimize** (Expert) lists improvements only when a measurement on this computer shows they are needed, each with its numbers and a **Preview** button.

- **Scan:** click the round **Scan** button on the right. The scan takes about 15 seconds and changes nothing. It runs in 8 parts (start-up, disks, old kernels, devices, hardware health, space, packages, and updates, usage history, drivers and firmware), and you see each part wait, run, and say what it found. Items found appear at once under **Found so far**.
- **When it scans by itself:** once a day, when Optimize or the Overview is open. The last result is kept, also after a restart. The Refresh button does not start a scan. After you apply a fix, the page says the list may be out of date; scan again to see what is left.
- **The result:** a ring shows how many checks passed (green) and how many need something (amber), with counts of fixes, advice, and the ones that need your password.
- **Your path:** the items one by one, fixes first. Each card says what was measured and, for advice, what to do. **Next** marks an item as looked at and moves to the next one; the bar on top shows how many you have looked at. Filter by area with the chips.
- **Checked, nothing needed** at the bottom shows every check that passed and what it measured. Some checks need history first, such as 14 days of readings for a charge limit; they say how many days they have so far.

## 10. Updates

**Settings › About › Updates**:

- **Check for updates:** every day (the default), every week, or never. Checking only asks GitHub for DeeCure's release list; nothing about your computer is sent.
- **Releases:** pre-releases too (the default, while there is no stable release), or stable only.
- **Update button:** when a new version is out, an **Update** button appears at the top right, next to the bell. One click installs it (it asks for your password) and shows its progress. The small version number under the DeeCure name says which version you use now.
- **Install updates:** **Ask me first** (the default): when a new version is out, you get one notification, and **Install** shows the steps and asks for your password. **Automatically:** a small timer installs new versions by itself, not on a metered connection; setting it up asks for your password once.
- **Check now** looks right away.

After an update, an open DeeCure window says "DeeCure was updated. Opening the new version..." and opens the new version by itself, on the same page. It waits while a fix is still open or still running. You also get a notification that it was updated. Before anything is installed, every package is checked against the release's checksums and its own name and version, and only a newer version is accepted.

## 11. Settings worth knowing

| Where | Setting |
| --- | --- |
| Settings › General | **View level** (Beginner, Advanced, or Expert), default time range, **refresh interval** (2 s, 5 s, 15 s, or Manual), **temperature unit** (°C or °F), narrow sidebar, **tray icon** |
| Settings › Access | Basic or Full access |
| Settings › Notifications | Critical, warnings, weekly summary, quiet hours; **Warnings and limits** (Advanced and Expert): turn any warning off or change its limits |
| Settings › About | Version, **Updates** (how often to check, which releases, ask first or automatic, check now) |
| Settings › Data | Keep history for 90 days, 1 year, or 2 years; database size; **Export report** (an HTML file in your Downloads folder); **Delete history** (restore points and settings are kept) |

**Tray icon** (off by default): when it is on, closing the window keeps DeeCure in the tray, and it starts there when you log in. It needs a tray area on your desktop (Ubuntu has one).

## 12. In the Terminal

The same information is available in the Terminal:

```bash
deecure status                     # health score and problems
deecure history --since 2d         # what changed in the last 2 days
deecure history --kind packages    # only package changes
deecure report                     # a 7-day summary
deecure report --html report.html  # the same, as a file to share
deecure fix --list                 # every fix
deecure fix storage.free_space     # preview a fix, then run it after you say yes
deecure history --fixes            # what DeeCure changed, with numbers
deecure undo 12                    # take fix number 12 back
```

Add `--json` to `status`, `history`, or `report` for scripts.

## 13. Privacy

- DeeCure reads your computer to explain it. Everything stays here: no account, no tracking, nothing about your computer sent. The only connection is the update check (Settings › About), which you can set to Never.
- The history lives in `~/.local/share/deecure/deecure.db`, readable only by you.
- Small copies of text configuration files are kept to show what changed. They stay in the same private database.
- **Settings › Data › Delete history** removes the history at any time.

---

← Previous: [Install](install.md) · [Index](README.md)
