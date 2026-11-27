//! Turning a [`Report`](crate::Report) into output for people.

mod catalog;
mod lang;
mod text;

pub use catalog::{Message, message};
pub use lang::Lang;
pub use text::{format_value, render_text};
