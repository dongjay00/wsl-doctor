# ADR-0006: `check` exits 3 when results are incomplete

## Status
Accepted. Replaces the 2026-11-27 decision "Unknown does not affect the
exit code" (`spec/SPEC-doctor.md`, Checkpoint B).

## Date
2026-12-02

## Context
With ADR-0002, a Windows stall turns some checks `UNKNOWN`. Before 0.3.0,
`check` exited `1` on a warning and `0` otherwise. A stall could therefore
hide the only warning and still exit `0`, and scripts (CI, cron) would read
that as healthy.

## Decision
- `check` exits `1` if any check warns. Otherwise it exits `3` if any check
  is `UNKNOWN`, and `0` if neither. `2` stays "wsl-doctor itself failed".
- This is the default; there is no option to turn it off.
- A new check, `interop-latency` (Info, never a warning), says when Windows
  was slow or timed out. The UI's top line shows the slowest Windows call.

## Alternatives Considered
- **Keep `0`, rely on the summary line and JSON `summary.unknown`.**
  Rejected: scripts that read only the exit code are the ones misled.
- **Opt-in flag.** Rejected: the safe reading should be the default.
- **Exit `1` for unknown.** Rejected: it would mix "something is wrong"
  with "could not tell".

## Consequences
- Breaking for scripts that treat any non-zero exit as a warning (noted in
  CHANGELOG 0.3.0).
- Where a check can never run (no `git`, not WSL2, interop disabled,
  Windows programs not on `PATH`), `check` exits `3` on every run. This is
  documented in `check --help`, the README and the guides.
