# ADR-0008: Publish all five crates to crates.io under `wsl-doctor-` names

## Status
Accepted. Where `cargo publish` runs is amended by
[ADR-0009](0009-publish-from-github-actions.md).

## Date
2026-12-03

## Context
Until 0.3.0 the workspace set `publish = false`. Installing meant cloning
the repository or downloading the release binary. `cargo install
wsl-doctor` is the usual way Rust users install a tool. crates.io cannot
resolve path dependencies, so the binary's four library crates must be
published too, and `probe`, `doctor`, `remedy` and `cockpit` are already
taken there.

## Decision
- Publish all five crates. The library packages are named
  `wsl-doctor-<module-id>`. Each keeps its module id as `[lib] name`, and
  dependents use `package = "wsl-doctor-…"`, so no source changes.
- Path dependencies also name the version (`version = "0.3.0"`). The five
  crates move to new versions together and are published in dependency order
  (`cargo publish --workspace`).
- `cargo publish` itself is run by a person, after a
  `cargo publish --workspace --dry-run` on the Linux target.

## Alternatives Considered
- **One crate.** One name to publish. Rejected: it undoes ADR-0001's
  one-way crate stack.
- **Keep `publish = false`.** Rejected: installing then needs a clone or a
  manual binary download.

## Consequences
- `cargo -p` takes the new package names (`cargo test -p wsl-doctor-probe`).
- The library crates are public on crates.io, including the `testing`
  feature's fakes. They are not a stable API: their versions follow the
  binary, not semver for outside users.
- A published version cannot be removed, only yanked. A mistake needs a new
  version.
- cargo-deny no longer treats the crates as private, so their own MIT
  license is checked too.
