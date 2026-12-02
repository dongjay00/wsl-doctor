#!/usr/bin/env bash
# Checks to run before a commit (CONSTRAINTS.md, "Before a commit"): about
# 90 s. Mutation, secrets and the dependency policy run in CI only.
# Usage: scripts/check-task.sh [base]   (default base: origin/main)
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
base="${1:-origin/main}"
lcov="$(mktemp -t wsl-doctor-lcov.XXXXXX)"
trap 'rm -f "$lcov"' EXIT

node scripts/floor-guard.mjs --base "$base"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -q -- -D warnings
# The test suite once, with coverage: project ratchet, then changed lines.
cargo llvm-cov --workspace --locked --lcov --output-path "$lcov" --fail-under-lines 94.85
uvx --from diff-cover==11.0.2 diff-cover "$lcov" --compare-branch="$base" --fail-under=80
echo "check-task: all passed"
