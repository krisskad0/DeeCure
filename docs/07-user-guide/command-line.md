# Use DeeCure from the command line

[Docs](../README.md) › [User guide](README.md)

DeeCure has a command called `deecure`. It shows the same problems, history, and fixes as the window, in the Terminal. It is useful on a server with no desktop, over SSH, and in scripts.

The `deecure` command comes with DeeCure. If you installed DeeCure, you already have it. To install DeeCure, see [Install DeeCure](install.md).

## Quick start

Open the Terminal and type these commands one by one:

```bash
deecure status          # the problems, most serious first
deecure report          # a summary of the last 7 days
deecure history         # what changed in the last 7 days
deecure fix --list      # every fix DeeCure can make
```

Nothing here changes your computer. Only `deecure fix` and `deecure undo` make changes, and they always show a preview and ask first.

## How it works

1. The DeeCure agent runs in the background as your user. It checks the computer every few minutes and keeps the history.
2. The `deecure` command asks the agent for its answers. It does not check the computer by itself.
3. So the agent must be running. It starts by itself when you log in. If it is not running, `deecure` says so and ends with exit code `1`.
4. A fix that needs admin rights asks for your password, the same as in the window.

To check the agent: `systemctl --user status deecure-agent`.

## See the problems: `deecure status`

```bash
deecure status
```

It lists every open problem, the most serious first. Each one has a level, a short title, a plain explanation, and its rule name.

```text
$ deecure status
DeeCure status · checked just now

  i Info      Battery has lost some of its capacity
              Battery BAT0 now holds 79.3% of the charge it held when new, so
              it runs out sooner. This is normal wear. If it no longer lasts
              long enough for you, think about replacing it.
              power.battery_worn · BAT0

1 problem: 0 critical, 0 warnings, 1 info.
```

- Each level has an icon and a word: `✗ Critical`, `! Warning`, and `i Info`. So you do not need colours to read it.
- Colours show only in a real terminal. They never show when the `NO_COLOR` environment variable is set.
- Right after the agent starts, it says it has not checked yet. It never says "No problems found" before the checks have run.

## See what changed: `deecure history`

```bash
deecure history                     # the last 7 days, newest first
deecure history --since 2d          # the last 2 days
deecure history --since 2026-10-01  # since a date
deecure history --kind packages     # only package changes
deecure history --kind config --kind services
```

- `--since` takes `30m`, `24h`, `7d`, `2w`, or a date like `2026-10-01`. The default is `7d`.
- `--kind` shows only one kind of change. You can give it more than once. The kinds are `packages`, `config`, `devices`, `system`, `services`, `crashes`, and `deecure`.
- The changes are grouped by day. All packages from one `apt` run show as one line.

This is the first place to look when "something broke after a change": an update, a new driver, a changed setting file, or a new cron job.

## Get a summary: `deecure report`

```bash
deecure report                      # the last 7 days
deecure report --since 30d          # the last 30 days
deecure report --html report.html   # the same, as one file to share
```

The report has the health score and how it changed, the problems, what changed, each disk with "full in" days, and one tip.

The HTML file works offline and prints well. Send it to the person who helps you with your computer. Check it first: it names your apps, disks, and devices.

## Fix a problem: `deecure fix`

```bash
deecure fix --list                          # every fix, and the target it needs
deecure fix storage.free_space              # preview, then ask before it runs
deecure fix services.restart cups.service   # a fix with a target
deecure fix storage.empty_trash --yes       # run without the question
```

Step by step:

1. First, DeeCure makes a plan. It prints each step, the exact command, and what you can undo.
2. Then, it asks "Run these 2 steps? [y/N]". Nothing changes until you type `y`.
3. Then, it runs the steps. An admin step asks for your password once.
4. Last, it prints `✓` or `✗` for each step. Then it says "Saved as #12" and gives the command to undo it, such as `deecure undo 12`.

`--yes` skips the question, but the preview is still printed. Use it only in scripts you trust.

Some fixes need a target. `deecure fix --list` shows it in angle brackets, such as `services.restart <unit>`. Some examples:

| Fix | Target | Example |
| --- | --- | --- |
| `services.restart` | a service | `deecure fix services.restart cups.service` |
| `services.disable` | a service or a timer | `deecure fix services.disable apt-daily.timer` |
| `processes.end` | a process number and name | `deecure fix processes.end 4211:node` |
| `power.set_profile` | a power mode | `deecure fix power.set_profile power-saver` |
| `power.set_turbo` | `on` or `off` | `deecure fix power.set_turbo off` |

<!-- fix-list -->

## Take a fix back: `deecure undo`

```bash
deecure history --fixes   # only DeeCure's fixes, each with its number
deecure undo 12           # take back fix number 12
```

Not every fix can be undone. For example, a deleted file in the Trash is gone. The preview always says this before you run a fix.

## Use it in scripts and on servers

Add `--json` to `status`, `history`, or `report` to get the raw data for scripts.

```bash
# Count the critical problems
deecure status --json | jq '[.findings[] | select(.severity == "critical")] | length'

# A daily report file, from cron
0 8 * * * deecure report --since 24h --html "$HOME/reports/deecure-$(date +\%F).html"
```

| Exit code | Meaning |
| --- | --- |
| `0` | It worked, whatever problems it found |
| `1` | It could not get an answer, for example because the agent is not running |
| `2` | Wrong options |

Other options:

- `deecure --help`, and `deecure fix --help` for one command.
- `deecure --version` shows the version.
- `deecure --socket PATH` talks to an agent at another place. You only need this for development.
