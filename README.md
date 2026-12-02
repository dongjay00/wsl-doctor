# wsl-doctor

[![CI](https://github.com/dongjay00/wsl-doctor/actions/workflows/ci.yml/badge.svg)](https://github.com/dongjay00/wsl-doctor/actions/workflows/ci.yml)

Diagnose common WSL2 problems from inside WSL, and fix some of them safely.

**User guide:** [English](docs/guide.en.md) · [한국어](docs/guide.ko.md)

```
$ wsl-doctor check
WARN    vhdx-bloat        The WSL disk file is 59.5 GiB larger than the space in use.
        evidence: file 151.5 GiB, used 92.0 GiB (1.65x)
        action:   There is no documented way to shrink it; check the WSL disk-space docs before trying third-party methods, and back up first (wsl --export).
OK      mnt-c-repo        The current directory is in the Linux filesystem.
OK      page-cache        Page cache is below the limit or reclaimed automatically.
OK      swap-usage        Swap is not under pressure.
        evidence: swap 0.0 GiB of 8.0 GiB
OK      wslconfig-memory  WSL memory settings look fine.
        evidence: memory = 12GB
OK      git-autocrlf      core.autocrlf is not set to true.
OK      interop-latency   Windows answered in time.
        evidence: slowest of 2 calls: powershell.exe 0.5s

1 warning, 0 info, 0 unknown, 6 ok
```

Status: **0.3.0.** `check`, `fix`, `undo` and the terminal UI (`wsl-doctor` with no arguments) work. 0.3 adds the `swap-usage` and `interop-latency` checks, Live graphs and exit code `3` for incomplete results (see [CHANGELOG](CHANGELOG.md)).

`check` only reads your system. `fix` changes something only after showing exactly what it will do and getting a `y` from you in a terminal; `undo` reverts the last fix.

## Install

Requires Rust 1.99+ (edition 2024), on WSL2.

```
cargo install --locked wsl-doctor
```

From a clone: `cargo install --locked --path crates/wsl-doctor`, or run without installing: `cargo run -p wsl-doctor -- check`.

Prebuilt static binaries (x86_64) are attached to each [release](https://github.com/dongjay00/wsl-doctor/releases): unpack, check the `.sha256`, and put `wsl-doctor` on your `PATH`.

## Usage

```
wsl-doctor                                         # terminal UI (live resources + checks)
wsl-doctor check                                   # human-readable report
wsl-doctor check --json                            # machine-readable report
wsl-doctor fix <check> --dry-run                   # show what a fix would change
wsl-doctor fix <check>                             # preview, ask [y/N], then apply
wsl-doctor fix wslconfig-memory --memory 8GB       # set a memory limit you choose
wsl-doctor undo [--dry-run]                        # revert the most recent fix
```

### Terminal UI

`wsl-doctor` with no arguments opens a full-screen view with two tabs. It needs a terminal on both stdin and stdout; otherwise (`wsl-doctor < /dev/null`, `wsl-doctor | cat`) it prints the help and exits `2`.

- **Live** — memory, page cache, swap, CPU, the root disk, and the 10 processes using the most memory, refreshed every second from `/proc` (no commands are run for this). Graphs show the last minute of memory and CPU use (`now` and `peak`) when the terminal is tall enough.
- **Doctor** — the same checks as `check`, run in the background when the UI starts, on `r`, and after a fix or undo. The list shows Warn, Info, Unknown, then Ok; the selected finding is shown in full. `[f]` marks findings `wsl-doctor fix` can fix.

| Key | Action |
|---|---|
| `1` / `2`, `Tab` / `Shift-Tab` | Switch tabs |
| `↑` `↓` (`k` `j`) | Select a finding (Doctor tab) |
| `f` | Fix the selected finding (Doctor tab) |
| `u` | Undo the most recent fix |
| `r` | Run the checks again |
| `q`, `Esc`, `Ctrl-C` | Quit |

`f` and `u` do not have their own confirmation screen: the UI steps aside, and the plain terminal runs exactly `wsl-doctor fix <check>` or `wsl-doctor undo` — the same preview, `[y/N]` and safety rules as below (for a missing memory limit it first asks for the value; an empty answer cancels). Press Enter to return; the result is shown on the bottom line and the checks run again. When `f` cannot run (no fix for that check, already OK, Unknown, or the checks still running), the bottom line says why.

The terminal needs at least 60×16; a smaller one shows only a notice until it is resized.

### Fixing

```
$ wsl-doctor fix wslconfig-memory
Fix wslconfig-memory will:
  - edit /mnt/c/Users/you/.wslconfig
        [experimental]
      - autoMemoryReclaim=disabled
      + autoMemoryReclaim=gradual
  It takes effect after `wsl --shutdown` is run from Windows.
  This can be undone with `wsl-doctor undo`.
Apply? [y/N]
```

| Check | What `fix` does | Undo |
|---|---|---|
| `git-autocrlf` | `git config core.autocrlf input` in the scope that holds `true` (global, local, or system with `sudo`). Refused, naming the file, when `git config` would write a different file than the one holding the value: an `[include]`d file, `~/.config/git/config` while `~/.gitconfig` exists, or a system value outside `/etc/gitconfig` (or with `GIT_CONFIG_SYSTEM`/`GIT_CONFIG_NOSYSTEM` set, which `sudo` drops). Also refused when `core.autocrlf` is set more than once in that file (git would refuse to overwrite it). Change it there yourself. `sudo git` runs as `git -C /`, so no repository in the current folder is read as root. Known limit: if `sudo` runs a different git than yours (e.g. a source build with another system file), this is not detected. | Restores the old value |
| `wslconfig-memory` | Edits `.wslconfig` from inside WSL: `[experimental] autoMemoryReclaim=gradual`, and/or `[wsl2] memory=<--memory>` (required when no limit is set; a whole number with `MB` or `GB`, from `1MB` to `1048576MB` (`1024GB`)). Only the target lines change; BOM and CRLF are kept. You run `wsl --shutdown` from Windows yourself. | Restores the file byte for byte, or removes it if the fix created it |
| `page-cache` | `sync`, then `sudo sysctl vm.drop_caches=1`. The cache grows back while reclaim is disabled; the lasting fix is `wslconfig-memory`. | Cannot be undone (nothing to restore); `undo` skips it and says so |

`fix` works only on a current Warn or Info finding; for `ok`, it says there is nothing to fix. `mnt-c-repo`, `vhdx-bloat` and Unknown findings are refused with the reason.

Safety:
- Nothing changes without a terminal and an explicit `y` (or `yes`). There is no `--yes`. `--dry-run` never changes anything. Both stdin and stdout must be terminals, so you see the preview you answer (`wsl-doctor fix … | tee log` is refused). Keys typed before the question shows are discarded.
- Every `fix` and `undo`, including `--dry-run`, reads the journal first; if it cannot be read, they stop and print its path instead of previewing.
- Before changing anything, `fix` records the old state in a journal at `$XDG_STATE_HOME/wsl-doctor/journal.jsonl` (default `~/.local/state/wsl-doctor/`; directory `0700`, file `0600`). If that write fails, nothing is changed.
- The state folder must be yours: it is refused (and nothing is read or written) if it is a symbolic link, owned by another user, or writable by group or others. The journal must be a regular file, opened without following links. A relative `XDG_STATE_HOME` or `HOME` is ignored.
- The journal is not trusted. Before `undo` (even `--dry-run`) or judging an interrupted fix, every recorded step must be one wsl-doctor writes: `core.autocrlf` from `true` to `input` (a local one in an absolute repository path), or `.wslconfig` in your current Windows profile. Each fix must also have its own shape (one git step, one `.wslconfig` step, or one cache drop). Anything else is refused with the journal path, and nothing is run. Undoing a `.wslconfig` fix therefore needs Windows to answer for the profile; during an interop stall it stops with "cannot check fix #N right now" (not a sign of tampering) — run it again.
- Right before applying, and again before undoing, the current state is compared with what was planned (or what the fix wrote). If anything changed in between — you edited `.wslconfig`, or set the git value yourself — it stops and changes nothing.
- Files are written to a new private temporary file in the same directory (never one already there, never through a link) and renamed into place; a replaced file keeps its permissions. Commands run as argument lists, never through a shell. `wsl-doctor` never runs `wsl --shutdown`, touches the VHD, or needs Windows administrator rights.
- If a fix was interrupted (for example Ctrl-C at the `sudo` password prompt), the journal shows it as pending. The next `fix` or `undo` re-reads the state first: if nothing was changed it offers to record the fix as `failed`, if everything was written as planned it offers `applied` (so `undo` can revert it), and asks `[y/N]` as usual (judging again after your `y`, and recording nothing if the state changed meanwhile); nothing is executed. If the state is anything else (partly changed, or changed by someone else), it refuses and prints the journal path so you can check by hand. Then run your command again.

What these checks do not cover (read the preview before you answer `y`):
- Someone who can already write files as you can forge a journal step of the right shape, for example `core.autocrlf` in another of your repositories, or a `.wslconfig` limit of their choosing (a `.wslconfig` step must be exactly the fix's own edit, so only `autoMemoryReclaim` and `memory` can change); `undo` shows it in the preview and runs it only after your `y`. The journal is not signed (deferred: such a person could read a key too).
- Only the state folder itself is checked, not the folders above it.
- Newly refused setups: `sudo -E wsl-doctor …` with your `HOME` (the state folder is not owned by root), a state folder on a Windows drive (by default `/mnt/c` shows everything as `0777`), and piping `fix`/`undo` output into `tee` or `less`.

`undo` reverts only the most recent fix that has not been undone yet, one at a time. If it reverted the fix but could not record that in the journal, it says so; the next `undo` (after the usual preview and `y`) finds the fix already reverted, runs nothing, and only records it.

`fix`/`undo` exit codes: `0` done (or nothing to fix/undo), `1` you declined, `2` refused or failed. After applying, `fix` checks again; if that check cannot tell (for example during an interop stall) it says it applied the change but could not confirm it, and still exits `0` — run `wsl-doctor check` later.

### Language

Text output is English or Korean, picked from `LC_ALL`, then `LC_MESSAGES`, then `LANG` (the first non-empty one). A value starting with `ko` selects Korean; anything else selects English.

```
LANG=ko_KR.UTF-8 wsl-doctor check
```

`--json` output never depends on the language.

### Exit codes (`check`)

| Code | Meaning |
|---|---|
| `0` | No warnings, and every check could be done (Info findings do not count) |
| `1` | At least one warning |
| `2` | `wsl-doctor` itself failed (e.g. it could not write its output, or bad arguments) |
| `3` | No warnings, but some checks could not be done (`UNKNOWN`): the results are incomplete. After a Windows stall, run again. It stays `3` on every run where a check can never be done: without `git`, outside WSL2, with interop disabled, or when the Windows programs are not on `PATH` (`appendWindowsPath=false`) |

If stdout is closed before the program starts (`>&-`), output is discarded and the exit code still follows the report.

## Checks

| Check | Warns when | Fix (`wsl-doctor fix`) |
|---|---|---|
| `mnt-c-repo` | The current directory is a git repository on a Windows drive (`/mnt/c/…`), where file access from WSL2 is slow. Outside a repository it is only Info. | — (moving a repository is your call) |
| `page-cache` | Page cache is ≥ 30% of WSL memory **and** `autoMemoryReclaim` is `disabled`, so Windows cannot get that memory back. | Free the cache from inside WSL |
| `swap-usage` | At least a quarter of swap (and 512 MiB) is in use **and** under 10% of WSL memory is available: WSL is short of memory and slow. Info when that much swap is in use but memory is available again (pages stay in swap after a shortage). | — (advice only: close memory-heavy programs, or raise `[wsl2] memory`) |
| `wslconfig-memory` | `autoMemoryReclaim` is `disabled`. Info when no `[wsl2] memory` limit is set (WSL may then use up to half of Windows memory). | Edit `.wslconfig` from inside WSL (then run `wsl --shutdown` on Windows) |
| `git-autocrlf` | `core.autocrlf = true`, which checks files out with CRLF inside WSL and breaks shell scripts. | `git config` change inside WSL |
| `vhdx-bloat` | The distro's `ext4.vhdx` is at least 20 GiB larger than the space in use **and** at least 1.5× that space (the file never shrinks by itself). | — (no documented way to shrink a VHD; see the [disk-space docs](https://learn.microsoft.com/en-us/windows/wsl/disk-space)) |
| `interop-latency` | Never warns. Info when a call into Windows timed out (some checks could not be done) or took 1.5 s or more. It runs last and tells how far the other results can be trusted. | — |

`autoMemoryReclaim` is read from `[experimental]` in `.wslconfig`, where the [WSL documentation](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) places it; a copy under `[wsl2]` is ignored. Its default is `dropCache`, so reclaim counts as off only when it is explicitly `disabled`. The documentation gives no case rule for the value, so `wsl-doctor` compares it ignoring case. An empty `memory=` counts as no limit.

A `page-cache` warning always comes with a `wslconfig-memory` warning: both are caused by `autoMemoryReclaim=disabled`.

### Unknown findings

A check reports `UNKNOWN` (with the reason) when the information it needs could not be collected — for example outside WSL2, or when a Windows command times out.

**Windows stalls:** calls from WSL into Windows (`cmd.exe`, `powershell.exe`) occasionally stall for several seconds. During such a stall `vhdx-bloat`, `wslconfig-memory` and `page-cache` can turn Unknown, which can hide a real warning. `check` then exits `3` (not `0`), and the `interop-latency` check says which call was slow or timed out; run again. `scripts/interop_latency.py` measures how often these stalls happen on your machine.

## JSON output

```json
{
  "findings": [
    { "check_id": "vhdx-bloat", "severity": "warn", "outcome": "bloated",
      "evidence": { "vhdx_file_size": 162636234752, "root_disk_used": 98850000000, "slack": 63786234752, "ratio": 1.65 },
      "fix": "none", "unknown_reason": null }
  ],
  "summary": { "warn": 1, "info": 0, "unknown": 0, "ok": 6 },
  "snapshot": { "…": "the raw data collected from the system" }
}
```

- `severity`: `ok`, `info`, `warn`, `unknown`. `fix`: `none`, `in_wsl`.
- Sizes are bytes; `*_percent` values are 0–100; `ratio` is a multiple; `*_ms` values are milliseconds.
- `snapshot.interop.calls` lists each call into Windows with `program`, `elapsed_ms` and `timed_out`.
- `check_id` and `outcome` are stable identifiers; there is no human-readable text in the JSON.
- An evidence key is guaranteed only if the check declares it for that outcome (see `Check::outcomes()` in `crates/doctor`); other keys may be absent. For example, `page-cache` with outcome `ok` has `reclaim_enabled` only when `.wslconfig` could be read.

## Development

The project is a Cargo workspace:

| Crate | Role |
|---|---|
| `crates/probe` | Reads the system (`/proc`, statvfs, git, `.wslconfig`, the Windows registry via PowerShell). Read-only; all access goes through injectable traits so tests use fakes. |
| `crates/doctor` | The checks — pure functions of a probe snapshot — plus English/Korean text and JSON rendering. |
| `crates/remedy` | Plans, applies and undoes fixes, and keeps the journal. Every change goes through an `Executor` trait, so tests use a fake and never touch the system. |
| `crates/cockpit` | The terminal UI (ratatui). State and drawing are pure and tested with snapshots; only `runtime` touches the terminal, threads and the system. Fixes and undo are handed to the binary's `fix`/`undo` flows. |
| `crates/wsl-doctor` | The binary. |

```
cargo test --workspace                                      # unit tests (no real system access)
cargo test --workspace -- --ignored --test-threads=1        # tests against this machine (fix/undo only as --dry-run or without a terminal)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy, the tests, the terminal UI tests, `cargo audit` and a static release build on every pull request and push to `main`. Tests that need Windows interop stay `#[ignore]`d and are run by hand. Pushing a `v*` tag attaches a static `x86_64-unknown-linux-musl` binary and its SHA-256 to the release (`.github/workflows/release.yml`).

The ignored tests also start the terminal UI in a pseudo-terminal (util-linux `script`) and press `q`, or `u` with an empty state directory (nothing to undo). They include `crates/remedy/tests/drvfs.rs`, which writes and removes a file in a new folder under the Windows `%TEMP%` (never `.wslconfig`).

Real-system tests can fail with a `timeout` reason during an interop stall; rerun once, and if they still time out, run `python3 -I scripts/interop_latency.py` to confirm it is the environment.

The quality bar and the command behind each rule are in [CONSTRAINTS.md](CONSTRAINTS.md). Before a commit, `scripts/check-task.sh` runs the floor guard, fmt, clippy and the tests with coverage (it needs `cargo-llvm-cov`, `uv` and Node). `.github/workflows/constraints.yml` adds the secret scan, mutation testing of each pull request's changes and the dependency policy (`deny.toml`).

Why the code is built the way it is: [docs/decisions/](docs/decisions/README.md). Specs and plans live in `spec/` and `tasks/`.

## License

MIT — see [LICENSE](LICENSE).
