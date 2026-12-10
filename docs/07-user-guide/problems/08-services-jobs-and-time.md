# Services, scheduled jobs, printing, and the clock on Ubuntu

[Docs](../../README.md) › [User guide](../README.md) › [Problems and fixes](README.md)

Failed services, restart loops, scheduled jobs that did not run, a stuck printer, and a wrong clock.

## A service failed on Ubuntu

**Signs:** something stopped working in the background (printing, sharing, a database, a VPN), or a "failed" line appears during boot.

**Find it in DeeCure:**

- DeeCure warns that a service has stopped working, and names it.
- **Services › System Services** shows every service with its state, CPU time, memory, and restarts.
- **Logs › Journal** shows the service's recent log lines.

**Fix it with DeeCure:** click **Fix** on the warning in **Overview › Issues** to restart the service, or **Restart** in **Services › System Services**. DeeCure checks again after the restart.

**By hand:**

```bash
systemctl --failed
journalctl -u NAME -b
sudo systemctl restart NAME
```

## A service keeps restarting on Ubuntu

**Signs:** a service starts, crashes, and starts again, often using CPU and filling the log.

**Find it in DeeCure:** DeeCure warns that the service keeps restarting, with the number of restarts. **Services › System Services** shows its restarts and its unit file, including local overrides.

**Fix it with DeeCure:** read its log in **Logs › Journal** to see why it crashes. Stop or restart it from **Services**.

**By hand:** `systemctl status NAME` and `journalctl -u NAME -n 50`.

## A cron job or timer did not run on Ubuntu

**Signs:** a backup, a script, or a clean-up that should run every night did not.

**Find it in DeeCure:**

- DeeCure warns that a scheduled job failed, and names it.
- **Scheduled Jobs › All Jobs** lists cron jobs, systemd timers, anacron, and `at` jobs, with every run of the last 7 days and its result.
- **Scheduled Jobs › Calendar** shows when each job runs next.

**Fix it with DeeCure:** click **Fix** on the warning to run the job's service again, then check its result in Scheduled Jobs.

**By hand:**

```bash
systemctl list-timers
crontab -l
journalctl -u cron --since today
```

## A cron job or timer I do not know keeps running on Ubuntu

**Signs:** something starts and stops by itself on a schedule. The fan spins up at the same time every hour, the disk gets busy at night, or a process you do not know shows up for a minute and then goes away.

**Why it happens:** Ubuntu and your apps add scheduled jobs. Most of them are normal: `apt-daily` checks for updates, `fstrim` trims the SSD once a week, `logrotate` and `man-db` tidy up files. But a job can also come from a program you installed, a script you added long ago, or, rarely, from someone who got into the computer.

**Find it in DeeCure:**

1. **Scheduled Jobs › All Jobs** lists every cron job, systemd timer, anacron job, and `at` job in one place, with its schedule and the command it runs.
2. **Scheduled Jobs › Calendar** shows **Job runs by hour** for the last 7 days. So you can match a job with the time the fan spins up.
3. The same page shows **Next 24 hours**: when each job runs next.
4. **Activity** shows when a job was added or changed. A new file in `/etc/cron.d`, a change to your crontab, or a new timer in `/etc/systemd/system` is listed with the date, and with the changed lines for small text files.

**Fix it with DeeCure:**

1. First, find out what the job does. The command it runs is in the job list. Search the name of a timer before you turn it off: many are part of Ubuntu.
2. To stop a timer, use the command line: `deecure fix services.disable NAME.timer`. DeeCure shows a preview and asks for your password. You can undo it in **Activity**.
3. To stop a cron job, remove its line by hand (see below). DeeCure shows the change in **Activity** afterwards.
4. If you did not add a job and it runs a strange command, do not only delete it. Treat it as a possible break-in: see [security and privacy](07-security-and-privacy.md).

**By hand:**

```bash
systemctl list-timers --all     # every timer, and when it runs next
crontab -l                      # your own cron jobs
sudo ls /etc/cron.d /var/spool/cron/crontabs
crontab -e                      # edit your cron jobs
sudo systemctl disable --now NAME.timer
```

**Limits:** cron does not record whether a job worked, only that it started. In the app, there is no button yet to turn off a timer or a cron job; use the command line.

## Ubuntu clock is wrong, or time sync is off

**Signs:** the clock is a few minutes off, or websites show certificate errors.

**Find it in DeeCure:** DeeCure warns **"The clock is not in sync"** or **"Time sync is off"**. **Operating System › Kernel** (Expert view) shows the time server and the clock offset.

**Fix it with DeeCure:** DeeCure warns and explains. Turn time sync on by hand.

**By hand:** `timedatectl`, then `sudo timedatectl set-ntp true`.

## Ubuntu printer is stuck or not printing

**Signs:** jobs wait in the queue forever.

**Find it in DeeCure:** **Devices › Ports & Devices** (Expert view) shows each printer's queue, its state, and its last error.

**Fix it with DeeCure:** restart the print service (`cups`) in **Services › System Services**.

**By hand:** `lpstat -t`, then `sudo systemctl restart cups`.

---

How a fix works, and how to undo it: see [Fix a problem](../using-deecure.md#3-fix-a-problem). Every change DeeCure makes is listed in **Activity**, with **Undo** where it can be undone.
