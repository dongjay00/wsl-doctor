# Constraints

The quality bar for wsl-doctor, with the command that checks each rule.
Last reviewed: 2026-12-02 by dongjay00.

Tightening a rule needs no discussion. Loosening one (a lower number, a
removed check, a new exception) is done in its own pull request that says
why, never in the change that was failing it. `scripts/floor-guard.mjs`
flags such moves in every pull request.

## Floor (always enforced, blocks from the start)

- No new suppressions: `#[allow(…)]`, `#[expect(…)]`, `#[rustfmt::skip]`,
  `#[mutants::skip]`, `coverage(off)`, `gitleaks:allow`. The one standing
  allowance is a test crate's header
  `#![allow(clippy::unwrap_used, clippy::expect_used)]`, the same thing
  `clippy.toml` allows in unit tests.
- No unfinished work: `todo!()`, `unimplemented!()`, `TODO`/`FIXME`,
  a swallowed error (`Err(_) => {}`).
- No easier tests: no `#[ignore]` without a reason
  (`#[ignore = "runs the real binary"]`), no deleted test files, no fewer
  assertions in a file.
- No `unsafe` (`unsafe_code = "forbid"` in `Cargo.toml`).
- No secrets in the repository or its history.
- The check configuration is not loosened: the lints in `Cargo.toml`,
  `clippy.toml`, `deny.toml`, `.cargo/mutants.toml` and the CI steps.
- Tests never change the real system (see `spec/capability-map.md`,
  Boundaries). Real-system tests are `#[ignore]`d with a reason and
  read-only.

Checked by `node scripts/floor-guard.mjs --base origin/main` (exit 1 on a
violation, 2 if it cannot run), plus `cargo clippy` for `unsafe`.

## Enforced with numbers

| Dimension | Rule | Checked by | Runs at | Blocks |
|---|---|---|---|---|
| Format | No differences | `cargo fmt --all -- --check` | before a commit, CI | yes |
| Lint | Zero clippy warnings (workspace lints, `-D warnings`) | `cargo clippy --workspace --all-targets --locked -- -D warnings` | before a commit, CI | yes |
| Tests | All pass, including the pseudo-terminal tests | `cargo test --workspace --locked`; `cargo test -p wsl-doctor --test no_args --test confirm -- --ignored` | before a commit, CI | yes |
| Secrets | No finding in the git history | `gitleaks git . --redact --no-banner` (8.30.1) | CI | yes |
| Advisories | No known vulnerability in a dependency | `cargo audit` | CI | yes |
| Changed-line coverage | At least 80% of changed lines run by a test | `cargo llvm-cov … --lcov` then `diff-cover lcov.info --compare-branch=<base> --fail-under=80` (11.0.2) | before a commit, CI | from 2026-12-16 |
| Project coverage | Line coverage must not fall below 94.85% (ratchet, see Measured) | `cargo llvm-cov --workspace --fail-under-lines 94.85` (0.9.1) | before a commit, CI | from 2026-12-16 |
| Mutation | No surviving mutant in the code a pull request changed | `cargo mutants --in-diff pr.diff` (27.1.0, settings in `.cargo/mutants.toml`) | CI, pull requests | from 2026-12-16 |
| Dependencies | Permissive licenses only, crates.io only, no wildcard versions, no yanked crate | `cargo deny --locked check` (0.20.2, policy in `deny.toml`) | CI | from 2026-12-16 |

Why these numbers:
- **80% of changed lines:** high enough that new logic needs a test, low
  enough for a line that only wires things together. Every 0.3.0 pull
  request met it (PR #9: 132 of 132 lines).
- **Coverage ratchet at 94.85%:** today's 95.35% minus 0.5 points, so an
  unrelated change cannot fail it by moving a few lines.
- **No surviving mutant:** a mutant that survives is either a missing test
  or code that does nothing. The project has worked this way since 0.1
  with a hand-written driver. A survivor that is a deliberate double
  defense goes in Exceptions with its reason.
- **License list in `deny.toml`:** MIT, Apache-2.0 (with the LLVM
  exception), Unicode-3.0, Unicode-DFS-2016 and Zlib. These are what the
  Linux dependency tree uses today, and all of them allow shipping the MIT
  static binary.

Never mutated (`.cargo/mutants.toml`), because a mutant there could do
harm, not because it is untested:
- `diff_lines` and `table_diff` in `crates/remedy/src/render.rs`: the
  diff's size cap. A mutant could make memory use grow quadratically on
  the large-file test.
- `crates/wsl-doctor/src/main.rs`: the real binary's command dispatch.

## Before a commit (about 90 s)

`scripts/check-task.sh` runs the floor guard, fmt, clippy, the tests with
coverage, and the changed-line check against `origin/main`. It takes 27 s
with a warm build. Mutation (2–3 min per pull request), secrets and
dependencies run in CI only (`.github/workflows/constraints.yml`).

## Enforcement

The floor and the `Blocks: yes` rows fail CI now. The rows marked "from
2026-12-16" run in CI with `continue-on-error` until then: they report and
do not block. On 2026-12-16, review what they reported (false findings go
to Exceptions or get the config fixed), then delete the
`continue-on-error` lines in `.github/workflows/constraints.yml`.

## Measured, not yet enforced

| Metric | Today (2026-12-02) | Direction |
|---|---|---|
| Line coverage, workspace (`cargo llvm-cov`, includes inline test modules) | 95.35% | must not fall (enforced as 94.85%) |
| Function coverage | 94.06% | must not fall |
| `crates/wsl-doctor/src/main.rs` line coverage | 45.58% (run through the real binary's tests) | must not fall |
| Crates in two versions (`cargo deny check bans`) | 1 (`syn`) | must not grow |
| Mutation, PR #9 (`cargo mutants --in-diff`) | 15 of 15 viable caught | no survivors |

When a number improves, update it here in the same pull request. When the
coverage figure rises, raise the `--fail-under-lines` value with it
(baseline − 0.5) in `scripts/check-task.sh` and
`.github/workflows/constraints.yml`.

## Exceptions

| ID | Rule | Path | Reason | Owner | Expires |
|---|---|---|---|---|---|

(None. An exception needs an owner and expires within 90 days.)

## Tool versions

Pinned, and at least two weeks old when chosen: cargo-llvm-cov 0.9.1,
cargo-mutants 27.1.0, cargo-deny 0.20.2, gitleaks 8.30.1, diff-cover
11.0.2. Locally the binaries come from each project's GitHub release,
checked against the sha256 GitHub records for the asset. CI installs them
with `taiki-e/install-action` (gitleaks: release archive checked against
its `checksums.txt`; diff-cover: `pipx run`). None of them is a dependency
of the crates.
