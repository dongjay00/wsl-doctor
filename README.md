# wsl-doctor

Diagnose common WSL2 problems from inside WSL — and, in later versions, fix them safely.

```
$ wsl-doctor check
WARN    vhdx-bloat        The WSL disk file is 59.5 GiB larger than the space in use.
        evidence: file 151.5 GiB, used 92.0 GiB (1.65x)
        action:   There is no documented way to shrink it; check the WSL disk-space docs before trying third-party methods, and back up first (wsl --export).
OK      mnt-c-repo        The current directory is in the Linux filesystem.
OK      page-cache        Page cache is below the limit or reclaimed automatically.
OK      wslconfig-memory  WSL memory settings look fine.
        evidence: memory = 12GB
OK      git-autocrlf      core.autocrlf is not set to true.

1 warning, 0 info, 0 unknown, 4 ok
```

Status: **V1 in progress.** `check` works; `fix`/`undo` (module `remedy`) and the live TUI (module `cockpit`) are not built yet. The `wsl-doctor fix …` commands shown in `action:` lines do not exist yet.

`wsl-doctor` only reads your system. It never changes files or settings.

## Install

Requires Rust 1.99+ (edition 2024), on WSL2.

```
git clone <this repository> && cd wsl-doctor
cargo install --path crates/wsl-doctor
```

Or run without installing: `cargo run -p wsl-doctor -- check`.

## Usage

```
wsl-doctor check          # human-readable report
wsl-doctor check --json   # machine-readable report
```

### Language

Text output is English or Korean, picked from `LC_ALL`, then `LC_MESSAGES`, then `LANG` (the first non-empty one). A value starting with `ko` selects Korean; anything else selects English.

```
LANG=ko_KR.UTF-8 wsl-doctor check
```

`--json` output never depends on the language.

### Exit codes

| Code | Meaning |
|---|---|
| `0` | No warnings (Info and Unknown findings do not count) |
| `1` | At least one warning |
| `2` | `wsl-doctor` itself failed (e.g. it could not write its output, or bad arguments) |

If stdout is closed before the program starts (`>&-`), output is discarded and the exit code still follows the report.

## Checks

| Check | Warns when | Fix (`wsl-doctor fix`, planned) |
|---|---|---|
| `mnt-c-repo` | The current directory is a git repository on a Windows drive (`/mnt/c/…`), where file access from WSL2 is slow. Outside a repository it is only Info. | — (moving a repository is your call) |
| `page-cache` | Page cache is ≥ 30% of WSL memory **and** `autoMemoryReclaim` is `disabled`, so Windows cannot get that memory back. | Free the cache from inside WSL |
| `wslconfig-memory` | `autoMemoryReclaim` is `disabled`. Info when no `[wsl2] memory` limit is set (WSL may then use up to half of Windows memory). | Edit `.wslconfig` from inside WSL (then run `wsl --shutdown` on Windows) |
| `git-autocrlf` | `core.autocrlf = true`, which checks files out with CRLF inside WSL and breaks shell scripts. | `git config` change inside WSL |
| `vhdx-bloat` | The distro's `ext4.vhdx` is at least 20 GiB larger than the space in use **and** at least 1.5× that space (the file never shrinks by itself). | — (no documented way to shrink a VHD; see the [disk-space docs](https://learn.microsoft.com/en-us/windows/wsl/disk-space)) |

`autoMemoryReclaim` is read from `[experimental]` in `.wslconfig`, where the [WSL documentation](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) places it; a copy under `[wsl2]` is ignored. Its default is `dropCache`, so reclaim counts as off only when it is explicitly `disabled`. The documentation gives no case rule for the value, so `wsl-doctor` compares it ignoring case. An empty `memory=` counts as no limit.

A `page-cache` warning always comes with a `wslconfig-memory` warning: both are caused by `autoMemoryReclaim=disabled`.

### Unknown findings

A check reports `UNKNOWN` (with the reason) when the information it needs could not be collected — for example outside WSL2, or when a Windows command times out.

**Known limitation:** calls from WSL into Windows (`cmd.exe`, `powershell.exe`) occasionally stall for several seconds. During such a stall `vhdx-bloat`, `wslconfig-memory` and `page-cache` can turn Unknown, which can hide a real warning and make the exit code `0`. Check the `unknown` count in the summary line (or `summary.unknown` in JSON), and run again if it is not zero. `scripts/interop_latency.py` measures how often these stalls happen on your machine.

## JSON output

```json
{
  "findings": [
    { "check_id": "vhdx-bloat", "severity": "warn", "outcome": "bloated",
      "evidence": { "vhdx_file_size": 162636234752, "root_disk_used": 98850000000, "slack": 63786234752, "ratio": 1.65 },
      "fix": "none", "unknown_reason": null }
  ],
  "summary": { "warn": 1, "info": 0, "unknown": 0, "ok": 4 },
  "snapshot": { "…": "the raw data collected from the system" }
}
```

- `severity`: `ok`, `info`, `warn`, `unknown`. `fix`: `none`, `in_wsl`.
- Sizes are bytes; `*_percent` values are 0–100; `ratio` is a multiple.
- `check_id` and `outcome` are stable identifiers; there is no human-readable text in the JSON.
- An evidence key is guaranteed only if the check declares it for that outcome (see `Check::outcomes()` in `crates/doctor`); other keys may be absent. For example, `page-cache` with outcome `ok` has `reclaim_enabled` only when `.wslconfig` could be read.

## Development

The project is a Cargo workspace:

| Crate | Role |
|---|---|
| `crates/probe` | Reads the system (`/proc`, statvfs, git, `.wslconfig`, the Windows registry via PowerShell). Read-only; all access goes through injectable traits so tests use fakes. |
| `crates/doctor` | The checks — pure functions of a probe snapshot — plus English/Korean text and JSON rendering. |
| `crates/wsl-doctor` | The binary. |

```
cargo test --workspace                                      # unit tests (no real system access)
cargo test --workspace -- --ignored --test-threads=1        # read-only tests against this machine
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Real-system tests can fail with a `timeout` reason during an interop stall; rerun once, and if they still time out, run `python3 -I scripts/interop_latency.py` to confirm it is the environment.

Specs and plans live in `spec/` and `tasks/`.

## License

MIT — see [LICENSE](LICENSE).
