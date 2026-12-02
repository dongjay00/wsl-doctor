# Working on wsl-doctor

Read CONSTRAINTS.md before writing code. Do not weaken it to make a change pass.

- Requirements: `spec/` (start at `spec/capability-map.md`). Change the spec first when the code must differ from it.
- Why things are built this way: `docs/decisions/`.
- Before a commit: `scripts/check-task.sh`.
- Never run `fix` or `undo` against the real system without the user's approval, and never `wsl --shutdown`. Tests use fakes; real-system tests are `#[ignore]`d and read-only.
