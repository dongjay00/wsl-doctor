use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Serialize, Serializer};

use crate::error::{ProbeError, Probed};
use crate::sys::System;

/// Parsed `%USERPROFILE%\.wslconfig`.
///
/// Lookups ignore the case of sections and keys. Values are kept exactly as
/// written (no unescaping), and the original text is preserved in [`raw`](Self::raw)
/// so `remedy` can build diffs against it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WslConfig {
    raw: String,
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// Lowercased section name; empty for keys before any section.
    section: String,
    key: String,
    value: String,
}

/// JSON: `{"<section>": {"<key>": "<value>"}}`, lowercased, last duplicate wins.
/// The raw text is omitted (it is only needed for building diffs).
impl Serialize for WslConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sections: BTreeMap<&str, BTreeMap<String, &str>> = BTreeMap::new();
        for e in &self.entries {
            sections
                .entry(&e.section)
                .or_default()
                .insert(e.key.to_ascii_lowercase(), &e.value);
        }
        sections.serialize(serializer)
    }
}

impl WslConfig {
    /// Parses INI text. Never fails: lines that are neither a section, a
    /// `key=value` pair, a comment, nor blank are ignored.
    pub fn parse(raw: &str) -> Self {
        let mut section = String::new();
        let mut entries = Vec::new();
        for line in raw.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
            } else if let Some((key, value)) = line.split_once('=') {
                entries.push(Entry {
                    section: section.clone(),
                    key: key.trim().to_owned(),
                    value: value.trim().to_owned(),
                });
            }
        }
        Self {
            raw: raw.to_owned(),
            entries,
        }
    }

    /// The value of `key` in `section`. If a key repeats, the last one wins.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.section.eq_ignore_ascii_case(section) && e.key.eq_ignore_ascii_case(key))
            .map(|e| e.value.as_str())
    }

    /// The file contents exactly as read.
    pub fn raw(&self) -> &str {
        &self.raw
    }
}

/// Reads `<profile>/.wslconfig`. A missing file is `Ok(None)`.
pub fn wslconfig(sys: &System, profile: &Path) -> Probed<Option<WslConfig>> {
    let path = profile.join(".wslconfig");
    match sys.fs.read_to_string(&path) {
        Ok(raw) => Probed::Ok(Some(WslConfig::parse(&raw))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Probed::Ok(None),
        Err(source) => Err(ProbeError::Io { path, source }).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeFs;

    const FIXTURE: &str = include_str!("../tests/fixtures/wslconfig.ini");
    const PROFILE: &str = "/mnt/c/Users/user";
    const PATH: &str = "/mnt/c/Users/user/.wslconfig";

    #[test]
    fn reads_values_from_real_fixture_with_crlf() {
        let config = WslConfig::parse(FIXTURE);

        assert_eq!(config.get("wsl2", "memory"), Some("12GB"));
        assert_eq!(config.get("wsl2", "swap"), Some("8GB"));
        assert_eq!(config.get("wsl2", "networkingMode"), Some("mirrored"));
        assert_eq!(config.get("wsl2", "autoMemoryReclaim"), None);
    }

    #[test]
    fn lookups_ignore_case_of_section_and_key() {
        let config = WslConfig::parse(FIXTURE);

        assert_eq!(config.get("WSL2", "NETWORKINGMODE"), Some("mirrored"));
    }

    #[test]
    fn keeps_backslash_values_as_written() {
        let config = WslConfig::parse(FIXTURE);

        assert_eq!(
            config.get("wsl2", "swapFile"),
            Some(r"C:\\temp\\wsl-swap.vhdx")
        );
    }

    #[test]
    fn preserves_raw_text_exactly() {
        let config = WslConfig::parse(FIXTURE);

        assert_eq!(config.raw(), FIXTURE);
    }

    #[test]
    fn skips_comments_blank_lines_and_garbage() {
        let raw = "# comment\n; also comment\n\n[wsl2]\nnot a pair\n  memory = 4GB  \n";

        let config = WslConfig::parse(raw);

        assert_eq!(config.get("wsl2", "memory"), Some("4GB"));
        assert_eq!(config.get("wsl2", "not a pair"), None);
    }

    #[test]
    fn keys_before_any_section_do_not_leak_into_sections() {
        let config = WslConfig::parse("memory=1GB\n[wsl2]\nswap=0\n");

        assert_eq!(config.get("wsl2", "memory"), None);
        assert_eq!(config.get("", "memory"), Some("1GB"));
    }

    #[test]
    fn same_key_in_different_sections_is_separate() {
        let config = WslConfig::parse("[wsl2]\nmemory=4GB\n[experimental]\nmemory=8GB\n");

        assert_eq!(config.get("wsl2", "memory"), Some("4GB"));
        assert_eq!(config.get("experimental", "memory"), Some("8GB"));
    }

    #[test]
    fn duplicate_key_last_one_wins() {
        let config = WslConfig::parse("[wsl2]\nmemory=4GB\nmemory=6GB\n");

        assert_eq!(config.get("wsl2", "memory"), Some("6GB"));
    }

    #[test]
    fn utf8_bom_is_ignored() {
        let config = WslConfig::parse("\u{feff}[wsl2]\nmemory=4GB\n");

        assert_eq!(config.get("wsl2", "memory"), Some("4GB"));
    }

    #[test]
    fn missing_file_is_ok_none() {
        let sys = FakeFs::new().into_system();

        assert_eq!(wslconfig(&sys, Path::new(PROFILE)), Probed::Ok(None));
    }

    #[test]
    fn existing_file_is_parsed() {
        let sys = FakeFs::new().with_file(PATH, FIXTURE).into_system();

        let Probed::Ok(Some(config)) = wslconfig(&sys, Path::new(PROFILE)) else {
            panic!("expected Ok(Some)");
        };
        assert_eq!(config.get("wsl2", "memory"), Some("12GB"));
    }

    #[test]
    fn unreadable_file_is_unavailable() {
        let sys = FakeFs::new()
            .with_error(PATH, io::ErrorKind::PermissionDenied)
            .into_system();

        assert!(matches!(
            wslconfig(&sys, Path::new(PROFILE)),
            Probed::Unavailable { .. }
        ));
    }

    #[test]
    #[ignore = "calls the real cmd.exe/wslpath and reads the real .wslconfig"]
    fn real_system_wslconfig() {
        let sys = System::real();
        let Probed::Ok(profile) = crate::windows::windows_profile(&sys) else {
            panic!("windows_profile unavailable");
        };

        let probed = wslconfig(&sys, &profile);

        let Probed::Ok(Some(config)) = probed else {
            panic!("expected Ok(Some), got {probed:?}");
        };
        eprintln!(
            "autoMemoryReclaim = {:?}",
            config.get("wsl2", "autoMemoryReclaim")
        );
        assert!(config.get("wsl2", "memory").is_some());
    }
}
