//! Line-based `.wslconfig` editing that changes only what it must.
//!
//! Sections and keys are recognised the way `probe::WslConfig::parse` reads
//! them, so a value written here is the value probe reads back.

/// Returns `raw` with `[section] key=value` set: the last matching key line is
/// rewritten (its indentation, spacing and line ending kept); otherwise the key
/// is added at the end of the section, or a new section is appended. Line
/// endings (CRLF/LF) and a UTF-8 BOM are preserved; an empty input becomes a
/// new CRLF file.
pub fn set_value(raw: &str, section: &str, key: &str, value: &str) -> String {
    let (bom, body) = match raw.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", raw),
    };
    let eol = if body.contains("\r\n") || !body.contains('\n') {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines: Vec<String> = body.split_inclusive('\n').map(str::to_owned).collect();
    let target = section.to_ascii_lowercase();

    // Same recognition rules as probe's parser.
    let mut current = String::new();
    let mut key_line = None;
    let mut last_in_section = None;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some(name) = t.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.trim().to_ascii_lowercase();
            if current == target {
                last_in_section = Some(i);
            }
            continue;
        }
        if current != target || t.is_empty() {
            continue;
        }
        last_in_section = Some(i);
        // A comment (`#…`/`;…`) can never match: its key part starts with `#` or `;`.
        if t.split_once('=')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        {
            key_line = Some(i);
        }
    }

    match (key_line, last_in_section) {
        (Some(i), _) => lines[i] = with_value(&lines[i], value),
        (None, Some(i)) => {
            ensure_ending(&mut lines[i], eol);
            lines.insert(i + 1, format!("{key}={value}{eol}"));
        }
        (None, None) => {
            if let Some(last) = lines.last_mut() {
                ensure_ending(last, eol);
            }
            lines.push(format!("[{section}]{eol}"));
            lines.push(format!("{key}={value}{eol}"));
        }
    }
    format!("{bom}{}", lines.concat())
}

/// `line` (a `key = old` line) with its value replaced, keeping everything
/// before the value and the line ending.
fn with_value(line: &str, value: &str) -> String {
    let content = line.trim_end_matches(['\r', '\n']);
    let ending = &line[content.len()..];
    let Some(eq) = content.find('=') else {
        return line.to_owned();
    };
    let after = &content[eq + 1..];
    let space = &after[..after.len() - after.trim_start().len()];
    format!("{}{space}{value}{ending}", &content[..=eq])
}

/// Adds `eol` if `line` does not end with a newline.
fn ensure_ending(line: &mut String, eol: &str) {
    if !line.ends_with('\n') {
        line.push_str(eol);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use probe::WslConfig;

    /// The development machine's real `.wslconfig` (CRLF, no BOM).
    const THIS_MACHINE: &str = include_str!("../../probe/tests/fixtures/wslconfig.ini");

    /// Lines of `after` that are not in `before` (order-insensitive), and vice versa.
    fn changed_lines<'a>(before: &'a str, after: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
        let b: Vec<&str> = before.split_inclusive('\n').collect();
        let a: Vec<&str> = after.split_inclusive('\n').collect();
        let added = a.iter().filter(|l| !b.contains(l)).copied().collect();
        let removed = b.iter().filter(|l| !a.contains(l)).copied().collect();
        (added, removed)
    }

    #[test]
    fn adding_a_section_to_the_real_file_only_appends_two_crlf_lines() {
        let after = set_value(THIS_MACHINE, "experimental", "autoMemoryReclaim", "gradual");

        assert!(
            after.starts_with(THIS_MACHINE),
            "existing bytes must be untouched"
        );
        let (added, removed) = changed_lines(THIS_MACHINE, &after);
        assert_eq!(
            added,
            ["[experimental]\r\n", "autoMemoryReclaim=gradual\r\n"]
        );
        assert!(removed.is_empty());
        let config = WslConfig::parse(&after);
        assert_eq!(
            config.get("experimental", "autoMemoryReclaim"),
            Some("gradual")
        );
        assert_eq!(config.get("wsl2", "memory"), Some("12GB"));
    }

    #[test]
    fn changing_an_existing_key_rewrites_only_that_line() {
        let after = set_value(THIS_MACHINE, "wsl2", "memory", "8GB");

        let (added, removed) = changed_lines(THIS_MACHINE, &after);
        assert_eq!(added, ["memory=8GB\r\n"]);
        assert_eq!(removed, ["memory=12GB\r\n"]);
        assert_eq!(after.len(), THIS_MACHINE.len() - 1);
    }

    #[test]
    fn indentation_spacing_and_key_spelling_are_kept() {
        let raw = "[WSL2]\n  Memory = 4GB  \n";

        assert_eq!(
            set_value(raw, "wsl2", "memory", "8GB"),
            "[WSL2]\n  Memory = 8GB\n"
        );
    }

    #[test]
    fn the_last_of_duplicate_keys_is_the_one_changed() {
        let raw = "[wsl2]\nmemory=4GB\nmemory=6GB\n";

        let after = set_value(raw, "wsl2", "memory", "8GB");

        assert_eq!(after, "[wsl2]\nmemory=4GB\nmemory=8GB\n");
        assert_eq!(WslConfig::parse(&after).get("wsl2", "memory"), Some("8GB"));
    }

    #[test]
    fn a_missing_key_is_added_after_the_sections_last_line_not_after_blank_lines() {
        let raw = "[wsl2]\nswap=8GB\n\n[experimental]\nsparseVhd=true\n";

        let after = set_value(raw, "wsl2", "memory", "8GB");

        assert_eq!(
            after,
            "[wsl2]\nswap=8GB\nmemory=8GB\n\n[experimental]\nsparseVhd=true\n"
        );
    }

    #[test]
    fn comments_and_commented_out_keys_are_left_alone() {
        let raw =
            "[experimental]\n# autoMemoryReclaim=disabled\n; old\nautoMemoryReclaim=disabled\n";

        let after = set_value(raw, "experimental", "autoMemoryReclaim", "gradual");

        assert_eq!(
            after,
            "[experimental]\n# autoMemoryReclaim=disabled\n; old\nautoMemoryReclaim=gradual\n"
        );
    }

    #[test]
    fn a_key_with_the_same_name_in_another_section_is_not_touched() {
        let raw = "[wsl2]\nautoMemoryReclaim=disabled\n";

        let after = set_value(raw, "experimental", "autoMemoryReclaim", "gradual");

        assert_eq!(
            after,
            "[wsl2]\nautoMemoryReclaim=disabled\n[experimental]\nautoMemoryReclaim=gradual\n"
        );
    }

    #[test]
    fn a_file_without_a_final_newline_gets_one_before_the_new_section() {
        let after = set_value(
            "[wsl2]\r\nmemory=4GB",
            "experimental",
            "autoMemoryReclaim",
            "gradual",
        );

        assert_eq!(
            after,
            "[wsl2]\r\nmemory=4GB\r\n[experimental]\r\nautoMemoryReclaim=gradual\r\n"
        );
    }

    #[test]
    fn an_empty_file_becomes_a_new_crlf_file() {
        assert_eq!(
            set_value("", "wsl2", "memory", "8GB"),
            "[wsl2]\r\nmemory=8GB\r\n"
        );
    }

    #[test]
    fn a_utf8_bom_is_preserved() {
        let raw = "\u{feff}[wsl2]\r\nmemory=4GB\r\n";

        let after = set_value(raw, "wsl2", "memory", "8GB");

        assert_eq!(after, "\u{feff}[wsl2]\r\nmemory=8GB\r\n");
    }

    #[test]
    fn lf_files_stay_lf() {
        let after = set_value(
            "[wsl2]\nmemory=4GB\n",
            "experimental",
            "autoMemoryReclaim",
            "gradual",
        );

        assert!(!after.contains('\r'), "{after:?}");
    }
}
