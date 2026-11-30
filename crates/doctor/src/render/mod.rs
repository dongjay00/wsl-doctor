//! Turning a [`Report`](crate::Report) into output for people.

mod catalog;
mod json;
mod lang;
mod text;

pub use catalog::{Message, message};
pub use json::render_json;
pub use lang::Lang;
pub use text::{
    FindingText, escape_control, finding_text, format_value, render_text, summary_line,
};
