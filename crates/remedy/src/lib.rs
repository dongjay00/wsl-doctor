//! Fixes for wsl-doctor findings: plan (read-only), then apply and undo.
//!
//! This is the only crate that changes the system, and only through
//! `apply`/`undo`. Planning never changes anything.

mod apply;
pub mod cli;
mod error;
mod exec;
mod fixes;
mod journal;
mod no_follow;
mod plan;
mod render;
mod resolve;
mod undo;
mod validate;
mod wslconfig_edit;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use apply::{Applied, apply};
pub use error::RemedyError;
pub use exec::{Executor, RealExecutor};
pub use journal::{Event, EventKind, Journal, state_dir};
pub use plan::{FixOptions, GitScope, Plan, Refusal, Step, plan};
pub use render::{render_plan, render_undo_plan};
pub use resolve::{Resolution, plan_resolve, resolve};
pub use undo::{UndoPlan, Undone, plan_undo, undo};
pub use wslconfig_edit::set_value;
