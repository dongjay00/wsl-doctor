# ADR-0003: Fixes are previewed, confirmed, journaled first and undoable

## Status
Accepted. ADR-0005 hardens the journal.

## Date
2026-11-27 (written down 2026-12-02)

## Context
`fix` changes a user's `.wslconfig`, git configuration, or drops the page
cache with `sudo`. A wrong edit to `.wslconfig` can break WSL's startup,
and the user may not notice until the next restart.

## Decision
Every fix:
1. Re-reads the current state and re-runs its check. It fixes only a
   current problem and never overwrites a value the user set since.
2. Shows exactly what will change, and asks `[y/N]` when stdin and stdout
   are terminals. `--dry-run` stops after the preview. There is no `--yes`.
3. Records a backup in a private journal (`~/.local/state/wsl-doctor/`)
   before changing anything.
4. Checks the state again right before changing it, then again after.

`undo` reverts the most recent fix only if nothing has changed since.
wsl-doctor never runs `wsl --shutdown`, compacts a VHDX, or does Windows
administrator work. It says what the user should run.

## Alternatives Considered
- **Apply without asking (or `--yes`).** Rejected: the target files belong
  to the user, and a script could change them unseen.
- **Back up to a copy next to the file.** Rejected: it clutters the Windows
  profile, and the journal also records what happened if a fix is cut short.
- **"Fix all."** Rejected as too risky (`spec/capability-map.md`, Deferred).

## Consequences
- Only some checks have a fix (`wslconfig-memory`, `git-autocrlf`,
  `page-cache`). `vhdx-bloat` and `mnt-c-repo` give advice only.
- `page-cache` cannot be undone; `undo` skips it and says so.
- A `.wslconfig` fix takes effect only after the user's own `wsl --shutdown`.
