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
        (Lang::Ko, "git-autocrlf", "autocrlf-true") => msg(
            "Git이 체크아웃할 때 줄바꿈을 CRLF로 바꿔서 WSL의 셸 스크립트가 깨질 수 있습니다.",
            Some("core.autocrlf = {autocrlf}, 설정 위치 {origin}"),
            Some("core.autocrlf를 input으로 바꾸세요 (wsl-doctor fix git-autocrlf)."),
        ),
        (Lang::Ko, "git-autocrlf", "ok") => {
            msg("core.autocrlf가 true로 설정되어 있지 않습니다.", None, None)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::all_checks;

    /// `{key}` names used by a template.
    fn placeholders(template: &str) -> Vec<&str> {
        template
            .split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}').map(|(key, _)| key))
            .collect()
    }

    #[test]
    fn every_declared_outcome_has_text_in_every_language() {
        for check in all_checks() {
            for outcome in check.outcomes() {
                for lang in Lang::ALL {
                    assert!(
                        message(check.id(), outcome.name, lang).is_some(),
                        "missing {lang:?} text for {}/{}",
                        check.id(),
                        outcome.name
                    );
                }
            }
        }
    }

    #[test]
    fn templates_only_use_evidence_the_outcome_always_has() {
        for check in all_checks() {
            for outcome in check.outcomes() {
                for lang in Lang::ALL {
                    let Some(msg) = message(check.id(), outcome.name, lang) else {
                        continue;
                    };
                    for template in [Some(msg.summary), msg.evidence, msg.action]
                        .into_iter()
                        .flatten()
                    {
                        for key in placeholders(template) {
                            assert!(
                                outcome.evidence.contains(&key),
                                "{lang:?} {}/{} uses {{{key}}}, not in declared evidence {:?}",
                                check.id(),
                                outcome.name,
                                outcome.evidence
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn placeholder_parser_finds_keys() {
        assert_eq!(placeholders("a {x} b {y_z}"), ["x", "y_z"]);
        assert!(placeholders("none").is_empty());
    }
}
