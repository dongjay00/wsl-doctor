# ADR-0009: Publish from a hand-run GitHub Actions workflow with Trusted Publishing

## Status
Accepted. Amends ADR-0008 (where `cargo publish` runs).

## Date
2026-12-03

## Context
0.3.0 was published by hand from a macOS machine. `remedy` uses Linux-only
APIs, so `cargo publish` could not verify the packages there and was run
with `--no-verify`, relying on an earlier Linux-target dry-run and CI. A
local publish also needs a long-lived crates.io token on that machine.

## Decision
- Publish with `.github/workflows/publish.yml`. It runs only by hand
  (`workflow_dispatch`) for an existing tag, so a person still decides each
  publish (ADR-0008).
- It checks the tag is on `main` and equals every crate's version, runs
  `cargo publish --workspace --dry-run` on Linux, then publishes.
- It authenticates with crates.io Trusted Publishing
  (`rust-lang/crates-io-auth-action`): a short-lived token from GitHub's
  OIDC identity. The repository stores no crates.io token.
- The job runs in the `crates-io` environment, which the crates.io trusted
  publisher configuration names, and where required reviewers can be set.

## Alternatives Considered
- **Publish on every `v*` tag push.** Fewer steps. Rejected: pushing a tag
  would publish irreversibly, with no last look.
- **A `CARGO_REGISTRY_TOKEN` secret.** Works without crates.io setup.
  Rejected: a long-lived secret that can publish, to keep and rotate.
- **Keep publishing by hand.** Rejected: on macOS it cannot verify.

## Consequences
- Each of the five crates needs a trusted publisher on crates.io
  (repository `dongjay00/wsl-doctor`, workflow `publish.yml`, environment
  `crates-io`). A new crate must first be published by hand.
- If a run fails part-way, the crates already published stay; publishing the
  same version again fails, so the remaining crates are published by hand
  (`cargo publish -p <name>`) or a new version is made.
