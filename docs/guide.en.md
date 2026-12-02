# wsl-doctor User Guide

[한국어](guide.ko.md)

wsl-doctor checks your WSL2 setup for common problems from inside WSL, shows live resource use, and fixes some problems safely: it always shows exactly what it will change, asks you first, keeps a backup, and can undo the change.

- [Install](#install)
- [Quick start](#quick-start)
- [The terminal UI](#the-terminal-ui)
- [What it checks](#what-it-checks)
- [Fixing a problem](#fixing-a-problem)
- [Undoing a fix](#undoing-a-fix)
- [Safety](#safety)
- [Language](#language)
- [Exit codes](#exit-codes)
- [Troubleshooting](#troubleshooting)
- [Files wsl-doctor creates](#files-wsl-doctor-creates)

## Install

You need WSL2 and Rust 1.99 or newer (edition 2024).

```
git clone <this repository> && cd wsl-doctor
cargo install --path crates/wsl-doctor
```

To try it without installing: `cargo run -q -p wsl-doctor -- check`.

## Quick start

1. **Look around.** Run `wsl-doctor` in a terminal. The UI opens on the **Live** tab; press `2` for the **Doctor** tab.
2. **Check.** `wsl-doctor check` prints the same findings as text and exits `1` if anything needs attention.
3. **Fix.** For a finding marked fixable, run `wsl-doctor fix <check> --dry-run` to see the change, then `wsl-doctor fix <check>` and answer `y`. Changed your mind? `wsl-doctor undo`.

```
$ wsl-doctor check
WARN    vhdx-bloat        The WSL disk file is 59.6 GiB larger than the space in use.
        evidence: file 151.5 GiB, used 91.9 GiB (1.65x)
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

Each finding has a level:

| Level | Meaning |
|---|---|
| `WARN` | A problem worth fixing. |
| `INFO` | Worth knowing, not necessarily wrong. |
| `UNKNOWN` | Could not be checked; the reason is shown. See [Troubleshooting](#troubleshooting). |
| `OK` | Fine. |

## The terminal UI

Run `wsl-doctor` with no arguments. It needs a terminal on both input and output; if either is redirected (`wsl-doctor < /dev/null`, `wsl-doctor | cat`) it prints the help and exits `2` instead.

### Tabs

- **Live** — memory, page cache, swap, CPU, the root disk (`/`), and the 10 processes using the most memory (RSS). Refreshed every second by reading `/proc`; no commands are run for this. Under the gauges, `Memory 1 min` and `CPU 1 min` graph the last minute (newest at the right, 0–100%) with the current and highest value. They appear once the terminal has room for them and three processes (18 rows or more); the history is kept only while the UI runs.
- **Doctor** — the checks from `wsl-doctor check`. They run in the background when the UI starts, when you press `r`, and after a fix or undo, so the UI never freezes while Windows is slow to answer. The list is ordered Warn, Info, Unknown, Ok; the selected finding is shown in full (evidence and suggested action). `[f]` marks findings wsl-doctor can fix. The top right shows `checking…` or the time of the last check, followed by how long the slowest call into Windows took (`· Windows 0.5s`) or `· Windows timed out`.

### Keys

The bottom line lists the keys that work on the current tab.

| Key | What it does |
|---|---|
| `1` / `2`, `Tab` / `Shift-Tab` | Switch tabs |
| `↑` `↓` (or `k` `j`) | Select a finding (Doctor tab) |
| `f` | Fix the selected finding (Doctor tab) |
| `u` | Undo the most recent fix (either tab) |
| `r` | Run the checks again |
| `q`, `Esc`, `Ctrl-C` | Quit |

### Fixing from the UI

`f` and `u` do not have their own dialog. The UI steps aside and the plain terminal runs exactly `wsl-doctor fix <check>` or `wsl-doctor undo`, with the same preview and `[y/N]` question as on the command line:

1. For a missing memory limit, you are first asked for a value (`Memory limit for WSL (e.g. 8GB; empty to cancel):`). An empty answer cancels.
2. The preview is shown and you answer `y` or `N`.
3. `Press Enter to return to wsl-doctor…` — press Enter.
4. Back in the UI, the bottom line shows the result and the checks run again.

| Result line | Meaning |
|---|---|
| `fix <check>: finished` / `undo: finished` | Done (or nothing to do). |
| `… not applied (you said no)` | You answered no. Nothing changed. |
| `… refused or failed` | wsl-doctor refused (the reason was printed before you pressed Enter) or the change failed. |
| `… cancelled` | You left the memory value empty. |
| `… not run (could not leave the TUI)` | The terminal could not be handed over; nothing was run. |

When `f` cannot run, the bottom line says why: the checks are still running, the finding could not be checked, it is already fine, or there is no fix for it (read its action text instead).

The terminal must be at least 60×16. A smaller one shows only a notice until you make it bigger.

## What it checks

| Check | Warns when | Why it matters | Fix |
|---|---|---|---|
| `wslconfig-memory` | `autoMemoryReclaim` is `disabled` in `.wslconfig`. Info when no `[wsl2] memory` limit is set. | Memory WSL used for cache is never returned to Windows. Without a limit WSL may use up to half of Windows memory. | Edit `.wslconfig` (then run `wsl --shutdown` from Windows) |
| `page-cache` | Page cache is 30% or more of WSL memory **and** reclaim is disabled. | Windows cannot get that memory back. Always comes together with a `wslconfig-memory` warning. | Free the cache now |
| `swap-usage` | 25% or more of swap (and at least 512 MiB) is in use **and** less than 10% of WSL memory is available. Info when that much swap is in use but memory is available again. | WSL is short of memory and leans on swap, which slows everything down. Pages stay in swap after a shortage, so swap use alone is not a problem. | — (close memory-heavy programs — the Live tab lists them — or raise `[wsl2] memory`) |
| `git-autocrlf` | `core.autocrlf = true`. | Files are checked out with CRLF inside WSL, which breaks shell scripts. | Set it to `input` |
| `mnt-c-repo` | The current directory is a git repository on a Windows drive (`/mnt/c/…`). Info if it is not a repository. | File access from WSL2 to Windows drives is slow. | — (moving a repository is your call) |
| `vhdx-bloat` | The distro's `ext4.vhdx` is at least 20 GiB larger than the space in use **and** at least 1.5× that space. | The virtual disk file never shrinks by itself. | — (no documented safe way; see the [disk-space docs](https://learn.microsoft.com/en-us/windows/wsl/disk-space) and back up first) |
| `interop-latency` | Never warns; Info when a call into Windows timed out or took 1.5 s or more. | How far the other results can be trusted: a timed-out call leaves its checks `UNKNOWN`. | — (run again) |

`autoMemoryReclaim` is read from the `[experimental]` section, where the WSL documentation puts it. Its default is `dropCache`, so reclaim counts as off only when it is explicitly `disabled`.

## Fixing a problem

```
wsl-doctor fix <check> --dry-run               # show what would change; change nothing
wsl-doctor fix <check>                         # preview, ask [y/N], then apply
wsl-doctor fix wslconfig-memory --memory 8GB   # set a memory limit you choose
```

Every fix goes through the same steps: check again → preview → your `y` → record a backup in the journal → apply → check again and report.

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
| `wslconfig-memory` | Edits `.wslconfig` in your Windows profile: `[experimental] autoMemoryReclaim=gradual`, and/or `[wsl2] memory=<value>`. Only those lines change; a BOM and CRLF line endings are kept. **You** run `wsl --shutdown` from Windows to apply it. | Restores the file byte for byte, or removes it if the fix created it |
| `git-autocrlf` | `git config core.autocrlf input` in the scope that holds `true` (global, local, or system with `sudo`). | Restores the old value |
| `page-cache` | `sync`, then `sudo sysctl vm.drop_caches=1`. The cache grows back while reclaim is disabled; the lasting fix is `wslconfig-memory`. | Cannot be undone; `undo` skips it and says so |

Notes:

- **`--memory`** is a whole number with `MB` or `GB` (`8GB`, `512MB`), from `1MB` to `1048576MB` (`1024GB`). It is required when the only problem is a missing limit. When reclaim is disabled, a `--memory` you give is applied in the same edit. When `wslconfig-memory` has nothing to fix, `--memory` is not applied (the message shows the current limit); edit `.wslconfig` yourself to change it.
- **Only edits `undo` can take back.** `fix wslconfig-memory` refuses a `.wslconfig` over 64 KiB, one with control characters other than tabs and line ends, or one whose line to change has more than a plain value (a `\` at the end, quotes, a `#` comment). Edit such a file yourself.
- **Only current problems are fixed.** If the check is now OK, `fix` says there is nothing to fix. Unknown findings, `mnt-c-repo` and `vhdx-bloat` are refused with the reason.
- **The file is read again right before planning.** If you edited `.wslconfig` after the check (for example, set `memory` yourself), the plan follows the file as it is now and never overwrites your value.
- **git-autocrlf is refused** (naming the file to edit) when `git config` would write a different file than the one holding the value: an `[include]`d file, `~/.config/git/config` while `~/.gitconfig` exists, or a system value outside `/etc/gitconfig` (or with `GIT_CONFIG_SYSTEM` / `GIT_CONFIG_NOSYSTEM` set, which `sudo` drops). It is also refused when `core.autocrlf` is set more than once in that file: git would refuse to overwrite it, so the fix would only fail after your `y`. Keep one line there yourself.
- **After applying, it checks again.** If that check cannot tell (for example during an interop stall), it says `Applied, but could not check … again (reason)` and still exits `0`; run `wsl-doctor check` later.

## Undoing a fix

```
wsl-doctor undo             # preview, ask [y/N], then revert the most recent fix
wsl-doctor undo --dry-run   # show what would be reverted
```

- `undo` reverts the most recent fix that has not been undone yet, one at a time. Fixes that cannot be undone (`page-cache`) are skipped with a note.
- It reverts only if the current state is still exactly what the fix wrote. If you changed the value or the file since, it stops and changes nothing.
- Before anything is shown, every step read from the journal is checked: it must be one wsl-doctor writes (`core.autocrlf` from `true` to `input`, or `.wslconfig` in your current Windows profile). Otherwise `undo` refuses, even with `--dry-run`, and prints the journal path. See [Safety](#safety).
- A system-scope `git-autocrlf` undo reads `/etc/gitconfig` and is refused while `GIT_CONFIG_SYSTEM` or `GIT_CONFIG_NOSYSTEM` is set, as planning is.
- If a previous undo reverted the change but could not record that, the next `undo` finds everything already back as it was, runs nothing, and only records it.

## Safety

- **Nothing changes without a terminal and an explicit `y`** (or `yes`). There is no `--yes`. `--dry-run` never changes anything.
- **You answer what you see.** `fix` and `undo` ask only when both input and output are terminals, so the preview cannot be hidden in a pipe or a file. Keys typed before the question shows (for example while the checks run) are discarded; only what you type after `[y/N]` counts. The same goes for the UI's memory-limit and "Press Enter" prompts.
- **A backup comes first.** Before changing anything, `fix` records the old state in the journal. If that write fails, nothing is changed.
- **Checked right before changing.** Before applying, and before undoing, the current state is compared with the plan. If anything changed in between, it stops.
- **The journal is not trusted.** Someone who could edit it could otherwise make `undo` write any file, or change any git setting with `sudo`. So before undoing, or judging an interrupted fix, every recorded step must be one wsl-doctor writes: `core.autocrlf` from `true` to `input` (a local one in an absolute repository path), or `.wslconfig` in your current Windows profile, whose path wsl-doctor computes itself. Each fix must also have the shape that fix writes (one git step, one `.wslconfig` step, or one cache drop), and a fix recorded twice under one number is refused too.
- **The state folder must be yours.** It is refused, and nothing is read or written, if it is a symbolic link, belongs to another user, or others can write to it. The journal must be a regular file and is never opened through a link.
- **Files are replaced atomically:** written to a new private temporary file in the same folder (never a file or link already there), then renamed into place. A replaced file keeps its permissions.
- **No shell.** Commands run as argument lists.
- **Hands off Windows.** wsl-doctor never runs `wsl --shutdown`, never touches the virtual disk, and never needs Windows administrator rights. It runs `cmd.exe` with `/d`, so no AutoRun command of yours runs first.

What these checks cannot catch: someone who can already write files as you can forge a journal step of the right shape (for example `core.autocrlf` in another of your repositories, or a `memory` limit of their choosing — a `.wslconfig` step must be exactly the fix's own edit, so nothing but `autoMemoryReclaim` and `memory` can change). `undo` still shows it and runs it only after your `y`, so read the preview. Only the state folder itself is checked, not the folders above it.

## Language

Output is English or Korean, chosen from `LC_ALL`, then `LC_MESSAGES`, then `LANG` (the first one that is set). A value starting with `ko` selects Korean.

```
LANG=ko_KR.UTF-8 wsl-doctor check
LANG=ko_KR.UTF-8 wsl-doctor          # the UI in Korean
```

`wsl-doctor check --json` is the same in every language.

## Exit codes

| Command | `0` | `1` | `2` |
|---|---|---|---|
| `check` | No warnings, every check done (Info does not count) | At least one warning | wsl-doctor itself failed |
| `fix`, `undo` | Done, or nothing to do | You declined | Refused or failed |
| `wsl-doctor` (UI) | Quit normally | — | Not a terminal (help printed), or the UI failed |

`check` also exits `3` when there is no warning but some checks could not be done (`UNKNOWN`): the results are incomplete, usually because Windows did not answer — run it again. It stays `3` on every run where a check can never be done: without `git`, outside WSL2, with interop disabled, or when the Windows programs are not on `PATH` (`appendWindowsPath=false` in `/etc/wsl.conf`). A script that treats only `0` as success should accept `3` there, or look at which checks are `UNKNOWN`.

## Troubleshooting

**Findings are `UNKNOWN` with a `timeout` reason.** Calls from WSL into Windows (`cmd.exe`, `powershell.exe`) sometimes stall for several seconds. `vhdx-bloat`, `wslconfig-memory` and `page-cache` need them, so they can turn Unknown — which can hide a real warning. `check` then exits `3`, the `interop-latency` check names the call that timed out, and the UI's top line shows `Windows timed out`. Run the check again (`r` in the UI). `python3 -I scripts/interop_latency.py` measures how often this happens on your machine.

**"fix #N was interrupted".** A fix was stopped halfway (for example Ctrl-C at the `sudo` password prompt). The next `fix` or `undo` looks at the current state first:

- nothing was changed → it offers to record the fix as failed;
- everything was written as planned → it offers to record it as applied (so `undo` can revert it);
- anything else → it refuses and prints the journal path so you can check by hand.

Answer `y`, then run your command again.

**"cannot write the journal" / "could not record it".** The state folder is not writable. The message says what was actually done to your system (for example "was applied, but the journal could not record it"); the next `fix` or `undo` checks that fix again.

**"… is not safe to use: …; nothing was changed".** The state folder or journal failed the check in [Safety](#safety): a symbolic link, another owner, writable by others, or not a regular file. Common causes: `sudo -E wsl-doctor …` (root running with your `HOME`), or `XDG_STATE_HOME` pointing at a Windows drive (by default `/mnt/c` shows everything as `0777`). Run wsl-doctor as yourself, with the state folder in the Linux filesystem.

**"cannot check fix #N right now: the Windows profile is unknown …".** Undoing (or judging an interrupted) `wslconfig-memory` fix checks the file against your Windows profile, which needs Windows to answer. During an interop stall it cannot; nothing was run. This is not a sign of a tampered journal. Try again in a moment.

**"the journal at … is too large".** The journal is over 4 MiB, far more than wsl-doctor ever writes; it was not read and nothing was run. Look at it; if you do not need its history, move it away and wsl-doctor starts a new one.

**"fix #N in the journal is not one wsl-doctor writes".** A journal step is not something wsl-doctor would have written (see [Safety](#safety)); nothing was run. Look at the journal at the path shown. If you did not edit it, someone else may have.

**"Not changing anything: confirmation needs a terminal".** Input or output is not a terminal — for example `wsl-doctor fix … | tee log`. Run it directly; use `--dry-run` to see the plan anywhere.

**"Cannot fix git-autocrlf: … change it in <file> yourself".** The value lives in a file `git config` would not write (see [Fixing a problem](#fixing-a-problem)). Edit the named file: change `autocrlf = true` to `autocrlf = input`.

**The UI does not start and prints the help.** Input or output is not a terminal. Run it directly in a terminal window, not through a pipe. Inside tools without a real terminal, use `wsl-doctor check` instead.

**"The terminal is too small".** Make the window at least 60 columns by 16 rows.

## Files wsl-doctor creates

| Path | What |
|---|---|
| `$XDG_STATE_HOME/wsl-doctor/journal.jsonl` (default `~/.local/state/wsl-doctor/journal.jsonl`) | The journal: one line per event (`pending` with the backup, then `applied`/`failed`, then `undone`). Folder `0700`, file `0600`. Created by the first real `fix`; never by `check`, `--dry-run`, or an `undo` with nothing to undo. A relative `XDG_STATE_HOME` or `HOME` is ignored. |
| `.wslconfig` in your Windows profile | Only changed (or created) by `fix wslconfig-memory` after your `y`. |

Checking reads `/proc`, `statvfs`, `git config`, `.wslconfig`, and asks Windows (via PowerShell) for the distro's disk file. It changes nothing.
