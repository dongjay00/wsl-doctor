# Architecture decisions

Why wsl-doctor is built the way it is. Each record keeps its context and
the alternatives that were turned down. A changed decision gets a new
record that supersedes the old one; old records are not deleted.

| ADR | Decision |
|---|---|
| [0001](0001-system-access-behind-injected-traits.md) | System access behind injected traits, in a one-way crate stack |
| [0002](0002-windows-calls-time-out-without-retry.md) | Windows calls time out and are not retried |
| [0003](0003-fix-safety-model.md) | Fixes are previewed, confirmed, journaled first and undoable |
| [0004](0004-tui-hands-over-to-the-cli-flow.md) | The terminal UI hands the terminal to the CLI's fix and undo |
| [0005](0005-journal-is-untrusted-input.md) | The journal and the state folder are untrusted input |
| [0006](0006-exit-code-3-for-incomplete-results.md) | `check` exits 3 when results are incomplete |
| [0007](0007-few-dependencies.md) | Few dependencies; new ones need approval |
| [0008](0008-publish-to-crates-io.md) | Publish all five crates to crates.io under `wsl-doctor-` names |
| [0009](0009-publish-from-github-actions.md) | Publish from a hand-run GitHub Actions workflow with Trusted Publishing |

Detailed requirements and their history are in `spec/`.
