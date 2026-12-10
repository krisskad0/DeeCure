# scripts

Developer scripts. Run each script with `--help`, or without arguments, to see how to use it.

| Script | What it does |
| --- | --- |
| `gen-ui.py` | Generate the app's icon set and page list from the UI spec (`--check` in CI) |
| `gen-site-docs.py` | Build the website's documentation pages from the user guide (`OUT` to write them, `--check` in CI fails on a broken link) |
| `gen-deep-look.py` | Draw the README's top animation, "What DeeCure does" in four steps, as light and dark portrait animated SVGs (also good to record as a video) (`--check` says if they are out of date) |
| `dev-agent-units.sh` | Install or remove systemd user units that run the agent from your debug build |
| `capture-fixture.py` | Save this machine's data as a test fixture, with private data removed |
| `build-deb.sh` | Build the `.deb` into `target/deb/` and run `lintian` (used by `make deb`) |
| `perf-check.sh` | Check the agent against the performance budget (used by `make perf` and CI) |
| `test-deb.sh` | Install, use, and purge the `.deb` on a throwaway system (used by `make deb-test` and CI) |
| `bump-version.sh` | Set one version in every manifest |
| `run-parallel.sh` | Run independent checks at the same time, one log each, and say which passed and how long each took (used by `make clean-install-test`, `release-check`, and `after-release-test`) |
| `dev-install-helper.sh` *(planned)* | Install dev copies of the helper's D-Bus and polkit files |
| `dev-uninstall-helper.sh` *(planned)* | Remove them again |
