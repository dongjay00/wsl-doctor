# ADR-0002: Windows calls time out and are not retried

## Status
Accepted. ADR-0006 adds how incomplete results are reported.

## Date
2026-11-27 (written down 2026-12-02)

## Context
Checks that need Windows (`vhdx-bloat`, the Windows profile for
`.wslconfig`) call `cmd.exe` and `powershell.exe` through WSL interop.
Measured on the development machine (`scripts/interop_latency.py`):
`cmd.exe` takes about 60 ms and `powershell.exe` about 0.5 s, but calls
sometimes stall for 2–10 s, in bursts (about 1 call in 140 in one run).

## Decision
- Every external command runs from an argument list (never a shell) with a
  timeout: 2 s for `git`, `cmd.exe` and `wslpath`, 3 s for PowerShell.
- On a timeout, only the item that needed it becomes `Unavailable`, and its
  check reports `UNKNOWN` with the reason. Nothing is retried.
- Only the Linux-side child is killed; a Windows process left behind is
  accepted.

## Alternatives Considered
- **Retry once.** Rejected: stalls come in bursts lasting seconds, so a
  retry mostly doubles the wait.
- **Longer timeouts.** Rejected: `check` and the UI would hang for up to
  10 s during a stall, for a result that is usually still missing.

## Consequences
- `check` stays fast during a stall, but its result can be incomplete.
  Before 0.3.0 that could hide a warning behind exit code 0 (ADR-0006).
- Real-system tests may fail on `timeout` during a stall; the procedure in
  `spec/capability-map.md` (Commands) says when to re-run.
