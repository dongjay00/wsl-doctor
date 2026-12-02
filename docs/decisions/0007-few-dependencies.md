# ADR-0007: Few dependencies; new ones need approval

## Status
Accepted

## Date
2026-11-27 (written down 2026-12-02)

## Context
wsl-doctor edits user files and runs `sudo`. Each dependency adds code that
runs with those rights, plus advisories to track. The release is one
static musl binary.

## Decision
- The approved list lives in `spec/capability-map.md` (Tech Stack):
  `ratatui`, `crossterm`, `clap`, `serde`/`serde_json`, `thiserror`,
  `anyhow` (binary only), `rustix`, `wait-timeout`, and for tests `insta`
  and `tempfile`. Anything else is asked for first.
- When a small, stable table does the job, write it instead of adding a
  crate. For example, the invisible-character table in
  `doctor/src/render/text.rs` is a hand-written range list (checked against
  the spec's list by a test) rather than a Unicode-properties crate.
- `unsafe` is forbidden across the workspace. Terminal and file-descriptor
  calls go through `rustix`.
- `cargo audit` runs in CI.

## Alternatives Considered
- **A Unicode category crate for escaping.** Rejected for 0.3.0: a hand
  list of about 26 ranges is enough. It has a known gap (characters that
  are default-ignorable but not format characters), recorded as deferred.

## Consequences
- Hand-written tables must be kept up to date by hand; tests pin them to
  the spec.
- `rustix` was added to `remedy` in 0.2.0 by explicit approval
  (`spec/SPEC-hardening.md`).
