# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-01

First release.

### Added
- `wsl-doctor check [--json]`: five checks for common WSL2 problems —
  `wslconfig-memory`, `page-cache`, `git-autocrlf`, `mnt-c-repo`,
  `vhdx-bloat` — with evidence and a suggested action, in English or Korean
  (`LC_ALL`/`LC_MESSAGES`/`LANG`). Exits `1` on a warning.
- `wsl-doctor fix <check> [--dry-run] [--memory <size>]`: fixes
  `wslconfig-memory` (edits `.wslconfig` from inside WSL), `git-autocrlf`
  (sets `input` in the scope that holds `true`) and `page-cache` (drops the
  cache). Every fix shows a preview, asks `[y/N]` on a terminal, records a
  backup in a private journal first, checks the state again right before
  changing it, and checks again afterwards.
- `wsl-doctor undo [--dry-run]`: reverts the most recent fix, only if
  nothing changed since. Interrupted fixes are judged from the current
  state and recorded after confirmation.
- `wsl-doctor` with no arguments: a terminal UI with a **Live** tab (memory,
  cache, swap, CPU, disk, top 10 processes, refreshed every second) and a
  **Doctor** tab (checks run in the background). `f` and `u` hand the
  terminal to the same `fix` / `undo` flows.
- User guide in English and Korean (`docs/guide.en.md`, `docs/guide.ko.md`).

### Known limitations
- Calls into Windows (`cmd.exe`, `powershell.exe`) occasionally stall; the
  affected checks then report `UNKNOWN`. Run the check again.
- If `sudo` runs a different git than yours (for example a source build with
  another system config file), a system-scope `git-autocrlf` fix cannot
  detect it.
- `vhdx-bloat` and `mnt-c-repo` have no automatic fix by design.

[0.1.0]: #010---2026-12-01
