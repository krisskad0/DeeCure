# Performance budget

[Docs](../README.md) › [Architecture](README.md)

| Measure | Target |
| --- | --- |
| Agent CPU when idle | Under 1% |
| Agent RAM | Under 60 MB |
| Desktop app RAM (open) | Under 200 MB |
| First useful results | Under 10 seconds |
| Full first scan (without deep disk scan) | Under 60 seconds |
| Database size | Under 200 MB |

## How it is checked

`make perf` (`scripts/perf-check.sh`) runs on every push in CI (job "Performance budget") and fails the build when the agent is over budget:

| Measure | How |
| --- | --- |
| First useful results | Time from starting the agent until `deecure status` shows the rules have run |
| Agent CPU when idle | CPU time used over 65 seconds with no clients, which includes one full collection cycle. Measuring starts 30 seconds after the first result, so the one-time history import (it waits for the first check, then runs once) is not counted as idle. |
| Agent RAM | Peak memory (`VmHWM`) after 300 `status` requests; it includes the history import |
| Database size | Size after the first scan (with 30 days of history read on the first run). Two years of growth are checked by `make db-size` ([Storage](storage.md#size-after-2-years)). |

The limits are at the top of the script. Change them only together with this page.

Last measured on 2026-12-22, on a real Ubuntu 24.04 laptop, with the history task, notifications, the health collectors, the integrity checks, and all 105 rules. The 2-year size is from 2026-10-24 (53 rules).

| Measure | Result | Budget |
| --- | --- | --- |
| First useful results | 1.3 s | 10 s |
| Agent CPU when idle | 0.25% | 1% |
| Agent RAM (peak) | 21.8 MB | 60 MB |
| Database after the first scan | 10 MB | 200 MB |
| Database after 2 simulated years | 124 MB | 200 MB |

Not checked yet: desktop app RAM and the full first scan.

## Keeping the first result fast

The first result waits for everything in the first check. So a collector that waits for other programs (apt, dpkg, gpg) must not run inside the first check:

- **Updates** reads apt in its own task. The first result does not wait for it, and the check after an install waits up to 10 seconds for the new answer.
- **Integrity** (the [system-breakage checks](../01-product/system-breakage/README.md)) runs in its own task, started right after the first check is saved. Its answer is saved, and the rules run, as soon as it ends. The check after a fix waits up to 15 seconds for a fresh run.

On a desktop these programs answer fast, because the disk cache is warm. On a CI runner the disk cache is cold and many more packages are installed, so the same work takes much longer. When Integrity first ran inside the first check, the first result went from about 1 second to 7.7 seconds on the pull request, then to 11.0 seconds on `main`, and the release of `v0.1.0-alpha.15` was held until it was fixed. When you add or change a collector, run `make perf` and look at the CI number too, not only the local one.
