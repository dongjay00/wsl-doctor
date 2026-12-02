# ADR-0005: The journal and the state folder are untrusted input

## Status
Accepted

## Date
2026-12-01 (0.2.0), extended 2026-12-02 (0.3.0); written down 2026-12-02

## Context
`undo` replays steps from `~/.local/state/wsl-doctor/journal.jsonl`.
Anything that can write that file, or swap the folder, could make `undo`
write content of its choosing to `.wslconfig`, or run git commands, after
the user's `y`.

## Decision
- The state folder must not be a symbolic link, must be owned by the user,
  and must not be writable by group or others. It is checked on the opened
  folder, and the journal is opened inside it without following links.
  The folder is 0700 and the journal 0600.
- Every step read back must be one wsl-doctor writes, in the shape each fix
  writes. For example, `core.autocrlf` changes only from `true` to `input`,
  and `.wslconfig` only in the current Windows profile.
- From 0.3.0 a `.wslconfig` step must also be exactly the fix's own edit of
  its `before`:
  - only `autoMemoryReclaim=gradual` and a valid `memory`;
  - at most 64 KiB;
  - no stray control characters;
  - replaced lines hold plain values.
  `fix` refuses edits that `undo` would not accept back.
- A journal over 4 MiB is refused without being read.
- Refusal happens before anything runs, with the journal path.

## Alternatives Considered
- **Sign the journal.** Deferred: the key would live with the same user
  account as the journal, so it adds little against a same-user attacker.
- **Trust the journal (0.1.0).** Rejected after the 0.2.0 review.

## Consequences
- A forged step of the right shape can still run after `y`, but can only
  change the lines the fix itself changes. The preview shows them.
- Journals keep the 0.1.0 format. Rare old steps that are now invalid
  (a 0.1.0 `memory` above 1024GB) can no longer be undone.
- `.wslconfig` parsing still differs from WSL's in edge cases (a key set
  twice, `#` inside a value). Listed in CHANGELOG "Known limitations".
