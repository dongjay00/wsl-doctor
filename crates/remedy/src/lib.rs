//! Fixes for wsl-doctor findings: plan (read-only), then apply and undo.
//!
//! This is the only crate that changes the system, and only through
//! `apply`/`undo`. Planning never changes anything.

mod fixes;
mod plan;

pub use plan::{FixOptions, GitScope, Plan, Refusal, Step, plan};
