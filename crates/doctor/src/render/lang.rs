/// Language for human-readable output. JSON output never depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    En,
    Ko,
}

impl Lang {
    /// Every supported language (used by the catalog completeness test).
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Ko];

    /// Picks the language from the values of `LC_ALL`, `LC_MESSAGES` and `LANG`,
    /// in that order of precedence; empty values are skipped. `ko`, or a value
    /// starting with `ko_`, `ko.` or `ko@`, selects Korean; anything else
    /// (including none, and other languages such as `kok_IN`) selects English.
    pub fn from_env_values(
        lc_all: Option<&str>,
        lc_messages: Option<&str>,
        lang: Option<&str>,
    ) -> Lang {
        let locale = [lc_all, lc_messages, lang]
            .into_iter()
            .flatten()
            .find(|value| !value.is_empty());
        match locale {
            Some(value) if is_korean(value) => Lang::Ko,
            _ => Lang::En,
        }
    }
}

/// The language part of a POSIX locale (`ko` in `ko_KR.UTF-8@x`) is Korean.
fn is_korean(locale: &str) -> bool {
    let language = locale.split(['_', '.', '@']).next().unwrap_or_default();
    language == "ko"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_locales_select_korean() {
        for value in [
            "ko",
            "ko_KR",
            "ko_KR.UTF-8",
            "ko_KR.utf8",
            "ko.UTF-8",
            "ko@euro",
        ] {
            assert_eq!(
                Lang::from_env_values(None, None, Some(value)),
                Lang::Ko,
                "{value}"
            );
        }
    }

    #[test]
    fn other_or_missing_locales_select_english() {
        for value in [
            None,
            Some("C"),
            Some("POSIX"),
            Some("C.UTF-8"),
            Some("en_US.UTF-8"),
            Some("ja_JP.UTF-8"),
            Some("kok_IN"),
            Some("korean"),
        ] {
            assert_eq!(
                Lang::from_env_values(None, None, value),
                Lang::En,
                "{value:?}"
            );
        }
    }

    #[test]
    fn lc_all_wins_over_lc_messages_and_lang() {
        assert_eq!(
            Lang::from_env_values(
                Some("en_US.UTF-8"),
                Some("ko_KR.UTF-8"),
                Some("ko_KR.UTF-8")
            ),
            Lang::En
        );
        assert_eq!(
            Lang::from_env_values(None, Some("ko_KR.UTF-8"), Some("en_US.UTF-8")),
            Lang::Ko
        );
    }

    #[test]
    fn empty_values_are_skipped() {
        assert_eq!(
            Lang::from_env_values(Some(""), Some(""), Some("ko_KR.UTF-8")),
            Lang::Ko
        );
    }
}
