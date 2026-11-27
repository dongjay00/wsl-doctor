//! Human text for each `(check_id, outcome)`, per language.
//!
//! Templates may contain `{key}` placeholders, filled from the finding's
//! evidence by the renderer.

use super::lang::Lang;

/// The text shown for one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub summary: &'static str,
    pub evidence: Option<&'static str>,
    pub action: Option<&'static str>,
}

/// The message for `(check_id, outcome)` in `lang`, if the catalog has one.
pub fn message(check_id: &str, outcome: &str, lang: Lang) -> Option<Message> {
    let msg = |summary, evidence, action| {
        Some(Message {
            summary,
            evidence,
            action,
        })
    };
    match (lang, check_id, outcome) {
        (Lang::En, "git-autocrlf", "autocrlf-true") => msg(
            "Git converts line endings to CRLF on checkout, which breaks shell scripts in WSL.",
            Some("core.autocrlf = {autocrlf}, from {origin}"),
            Some("Set core.autocrlf to input (wsl-doctor fix git-autocrlf)."),
        ),
        (Lang::En, "git-autocrlf", "ok") => msg("core.autocrlf is not set to true.", None, None),
        _ => None,
    }
}
