# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed
- Ready for crates.io: `cargo install --locked wsl-doctor`. The library
  crates are published as `wsl-doctor-probe`, `wsl-doctor-doctor`,
  `wsl-doctor-remedy` and `wsl-doctor-cockpit` (the short names are taken on
  crates.io); their library names, and so the code, are unchanged. Use the
  new names with `cargo -p`.

## [0.3.0] - 2026-12-02

Two new checks, a graph of the last minute in the terminal UI, and a new
`check` exit code (`3`) for incomplete results — scripts that treat any
non-zero exit as a warning need updating. The journal format is unchanged.

### Added
- The terminal UI's Live tab graphs the last minute of memory and CPU use
  (`now` and `peak`), when the terminal is tall enough (18 rows or more).
  The history is kept in memory only.
- A seventh check, `interop-latency` (never a warning): Info when a call into
  Windows timed out, so some checks could not be done, or took 1.5 s or
  more. `--json` gains `snapshot.interop.calls` (each Windows call's
  program, `elapsed_ms` and `timed_out`); no other key changes.
- The terminal UI's top line shows how long Windows took
  (`checked 14:02:31 · Windows 0.5s`) or `Windows timed out`.
- A sixth check, `swap-usage` (read-only, no fix): Warn when at least a
  quarter of swap and 512 MiB are in use while under 10% of WSL memory is
  available; Info when that much swap is in use but memory is available
  again. As a warning it makes `check` exit `1`, like the other checks.

### Changed
- **Breaking for scripts:** `check` exits `3` when there is no warning but
  some checks could not be done (`UNKNOWN`, e.g. during a Windows stall); it
  used to exit `0` and could hide a warning. A warning still gives `1`. On
  setups where a check can never be done (no `git`, not WSL2, interop
  disabled, Windows programs not on `PATH`) it is `3` on every run.
  `check --help` lists the codes.
- `scripts/interop_latency.py` measures the exact commands probe runs.
- A `.wslconfig` step read back from the journal (by `undo` or when judging
  an interrupted fix) must be exactly the fix's own edit of its `before`:
  only `[experimental] autoMemoryReclaim=gradual` and a valid
  `[wsl2] memory`, and at most 64 KiB each way. Since `undo` runs only while
  the file still equals the recorded `after`, a forged journal can now change
  only those two lines back. A step whose texts hold any control character
  but tabs and line ends (e.g. a lone CR that could hide a line inside a
  value) is refused too, and so is a step whose replaced line has more in
  its value than letters, digits, dots and blanks (WSL would join a line
  ending in `\` with the next one, so undo could swallow it).
- `fix wslconfig-memory` checks its edit the way `undo` will and refuses
  one `undo` could not take back (see Newly refused).
- Times are cut to a tenth of a second, not rounded, so a call just under
  the 1.5 s `slow` line never shows as `1.5s`.
- A journal over 4 MiB is refused with its path and size, without being
  read (also when the limit falls inside a multi-byte character).
- Every invisible character from the system is shown escaped: all format
  characters (Unicode 15.0 category Cf, e.g. U+061C, U+2060–206F, tag
  characters), the Hangul fillers and the variation selectors.
- The fix preview hides only the file's own BOM (before its first line);
  a BOM anywhere else, including at the start of a later line, is shown as
  `\u{feff}`.
- In the terminal UI, the memory-limit and "Press Enter" prompts also drop
  keys typed before they show.

### Newly refused
- `fix wslconfig-memory` on a `.wslconfig` over 64 KiB, one holding control
  characters other than tabs and line ends, or one whose line to replace
  has more than a plain value (a `\` at the end, quotes, a `#` comment).
  Edit such a file yourself.
- `undo` of a 0.1.0 `.wslconfig` fix that set `memory` above 1024GB (0.1.0
  had no upper limit); restore that file yourself.

### Known limitations
- wsl-doctor reads `.wslconfig` a little differently from WSL: with a key
  set twice, WSL uses the first value and wsl-doctor reads and changes the
  last; WSL treats `#` inside a value as a comment and `;` not at all.
  Keep one line per key.
- Some invisible characters that are not format characters (for example
  U+034F, U+2065, U+2028, U+E0000) are not escaped yet. They cannot move
  the cursor.
- The journal is still not signed: a forged step of the right shape is
  shown and run after your `y`, but can now only change the fix's own lines.

## [0.2.0] - 2026-12-02

Hardening. The journal and the state folder are now treated as untrusted
input, so wsl-doctor refuses some setups it used to accept (hence a minor
version). The journal format is unchanged: journals written by 0.1.0 are
read as before.

### Changed
- `undo`, `undo --dry-run` and judging an interrupted fix check every step
  read from the journal: only `core.autocrlf` from `true` to `input` (a
  local one in an absolute repository path) or `.wslconfig` in the current
  Windows profile are accepted, each fix only in the shape it writes (one
  git step, one `.wslconfig` step, or one cache drop), and the computed
  `.wslconfig` path is used rather than the journal's spelling of it.
  Anything else, or a fix with more than one `pending` record, is refused
  with the journal path; nothing is run. Undoing a `.wslconfig` fix thus
  needs Windows to answer for the profile; during an interop stall it stops
  with "cannot check fix #N right now" instead.
- The state folder is refused if it is a symbolic link, owned by another
  user, or writable by group or others; it is checked on the opened folder
  and the journal is opened inside it, so the path cannot be swapped in
  between. The journal must be a regular file and is never opened through a
  link (a FIFO no longer hangs). A relative `XDG_STATE_HOME` or `HOME` is
  ignored.
- `fix`, `undo` and recording an interrupted fix ask only when both stdin
  and stdout are terminals, and discard keys typed before the question.
- Atomic writes use a new private temporary file (`create_new`, no link
  followed, `0600`, a unique name); a replaced file keeps its permissions.
- `sudo git config --system` runs as `git -C /`; `cmd.exe` runs with `/d`
  (no AutoRun); only `X:\` or `\\` paths are passed to `wslpath`.
- Bidi embedding, override and isolate controls (U+202A–202E,
  U+2066–2069), zero-width characters and marks (U+200B–200F) and a BOM
  after the first character are shown escaped (`\u{202e}`), like other
  control characters.
- `--memory` accepts `1MB` to `1048576MB` (`1024GB`).

### Fixed
- `fix git-autocrlf` is refused before the preview when `core.autocrlf` is
  set more than once in its file (git would refuse after your `y`).
- A system-scope `undo` reads `/etc/gitconfig` and refuses while
  `GIT_CONFIG_SYSTEM` or `GIT_CONFIG_NOSYSTEM` is set, as planning does.
- When `--memory` is not applied, the limit shown is the one in the file
  now, not the one the check saw.

### Newly refused
- `sudo -E wsl-doctor fix …` with your `HOME`, a state folder on a Windows
  drive (by default `/mnt/c` shows everything as `0777`), and piping `fix`/`undo`
  output into `tee` or `less`.

### Known limitations
- A forged journal step of the right shape is still shown and run after
  your `y`; read the preview. Examples: `core.autocrlf` in another of your
  repositories, `.wslconfig` contents of someone else's choosing, or a
  system-scope step that has `sudo` set `/etc/gitconfig` back to `true`.
  The journal is not signed.
- Only the state folder itself is checked, not the folders above it.
- Some other invisible characters (for example U+061C, U+2060–2064, tag
  characters, Hangul fillers) are not escaped yet.
- In the terminal UI, keys typed ahead are not dropped at the memory-limit
  and "Press Enter" prompts (the `[y/N]` question still drops them).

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

[0.3.0]: #030---2026-12-02
[0.2.0]: #020---2026-12-02
[0.1.0]: #010---2026-12-01
