# ADR-0004: The terminal UI hands the terminal to the CLI's fix and undo

## Status
Accepted

## Date
2026-11-30 (written down 2026-12-02)

## Context
The terminal UI (`wsl-doctor` with no arguments) offers `f` (fix) and `u`
(undo). The safety steps in ADR-0003 (preview, `[y/N]`, prompts for a
memory value) already exist in the CLI.

## Decision
On `f` or `u` the UI leaves the alternate screen and runs exactly the CLI
flow (`wsl-doctor fix <check>` / `undo`) on the plain terminal. It then
waits for Enter, returns, and runs the checks again. The binary passes that
flow to `cockpit::run` as a callback, so `cockpit` does not depend on
`remedy`. There is no confirmation dialog inside the UI.

## Alternatives Considered
- **Dialogs inside the UI.** Rejected: there would be two confirmation
  paths to keep identical and to test.

## Consequences
- One code path for confirmation. The pseudo-terminal tests (`no_args`,
  `confirm`) cover it.
- The UI must restore and re-enter the terminal around the flow, and drop
  keys typed ahead before each prompt (0.2.0, 0.3.0).
