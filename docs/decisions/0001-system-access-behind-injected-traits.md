# ADR-0001: System access behind injected traits, in a one-way crate stack

## Status
Accepted

## Date
2026-11-27 (written down 2026-12-02)

## Context
wsl-doctor reads `/proc`, the disk, git settings and `.wslconfig`, and
calls Windows (`cmd.exe`, `powershell.exe`). Some of its fixes change the
system. Tests must run anywhere, including CI without WSL, and must never
touch the real system. The same results are needed by a CLI (`check`,
`fix`, `undo`) and a terminal UI.

## Decision
- Five crates with dependencies in one direction:
  `probe` → `doctor` → `remedy`, then `cockpit` and the `wsl-doctor` binary
  on top. Module boundaries come from `spec/capability-map.md`.
- Only `probe` reads the system. It does so through `System`, which holds a
  file-system trait (`Fs`) and a command trait (`CommandRunner`). Tests
  inject fakes (`probe::testing`, behind the `testing` feature).
- `doctor` checks are pure functions of a `StaticSnapshot`.
- `remedy` changes the system only through an `Executor` trait, so tests
  count the calls it would make.
- Parsers are pure (`&str` → `Result`) and tested with fixtures taken from
  a real machine.

## Alternatives Considered
- **One crate.** Simpler to start. Rejected: nothing would stop UI or check
  code from reading the system directly, and fakes would be opt-in.
- **Mocking library.** Rejected: a new dependency, and hand-written fakes
  are small enough here.

## Consequences
- `cargo test --workspace` touches no real `/proc`, Windows or `sudo`.
  Real-system tests are `#[ignore]`d, read-only, and run by hand.
- Adding a check means adding probe data plus a pure check function.
- The terminal UI does not depend on `remedy` (see ADR-0004).
