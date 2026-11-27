use std::path::Path;

use crate::error::{ProbeError, Probed};
use crate::sys::System;

const MEMINFO: &str = "/proc/meminfo";

/// Memory counters from `/proc/meminfo`, all in bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MemInfo {
    pub total: u64,
    pub available: u64,
    pub free: u64,
    pub cached: u64,
    pub buffers: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    pub sreclaimable: u64,
}

/// Parses `/proc/meminfo` text. Unknown keys are ignored; required keys must be present.
pub fn parse_meminfo(raw: &str) -> Result<MemInfo, ProbeError> {
    let field = |key: &'static str| -> Result<u64, ProbeError> {
        let (line, value) = raw
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                (k.trim() == key).then_some((line, v))
            })
            .ok_or(ProbeError::MissingKey {
                what: "meminfo",
                key,
            })?;
        value
            .trim()
            .strip_suffix("kB")
            .unwrap_or(value)
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|kib| kib.checked_mul(1024))
            .ok_or_else(|| ProbeError::Parse {
                what: "meminfo",
                line: line.to_owned(),
            })
    };

    Ok(MemInfo {
        total: field("MemTotal")?,
        available: field("MemAvailable")?,
        free: field("MemFree")?,
        cached: field("Cached")?,
        buffers: field("Buffers")?,
        swap_total: field("SwapTotal")?,
        swap_free: field("SwapFree")?,
        sreclaimable: field("SReclaimable")?,
    })
}

/// Reads and parses `/proc/meminfo`.
pub fn memory(sys: &System) -> Probed<MemInfo> {
    let path = Path::new(MEMINFO);
    sys.fs
        .read_to_string(path)
        .map_err(|source| ProbeError::Io {
            path: path.to_path_buf(),
            source,
        })
        .and_then(|raw| parse_meminfo(&raw))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeFs;

    const FIXTURE: &str = include_str!("../tests/fixtures/meminfo.txt");
    const KIB: u64 = 1024;

    #[test]
    fn parses_real_fixture_into_bytes() {
        let info = parse_meminfo(FIXTURE).unwrap();

        assert_eq!(info.total, 12_249_708 * KIB);
        assert_eq!(info.swap_total, 8_388_608 * KIB);
        assert!(info.available <= info.total);
        assert!(info.cached > 0);
    }

    #[test]
    fn ignores_unknown_keys_including_ones_without_kb_unit() {
        let raw = "MemTotal: 100 kB\nMemFree: 10 kB\nMemAvailable: 50 kB\nBuffers: 1 kB\n\
                   Cached: 20 kB\nSwapTotal: 8 kB\nSwapFree: 4 kB\nSReclaimable: 2 kB\n\
                   HugePages_Total: 0\nWeird: not-a-number\n";

        let info = parse_meminfo(raw).unwrap();

        assert_eq!(info.total, 100 * KIB);
        assert_eq!(info.sreclaimable, 2 * KIB);
    }

    #[test]
    fn empty_input_is_an_error() {
        assert!(matches!(
            parse_meminfo(""),
            Err(ProbeError::MissingKey { .. })
        ));
    }

    #[test]
    fn missing_required_key_names_the_key() {
        let raw = FIXTURE.replace("MemAvailable:", "MemAvailableX:");

        let err = parse_meminfo(&raw).unwrap_err();

        assert!(err.to_string().contains("MemAvailable"), "{err}");
    }

    #[test]
    fn non_numeric_required_value_is_a_parse_error() {
        let raw = FIXTURE.replace("MemTotal:       12249708 kB", "MemTotal: lots kB");

        assert!(matches!(parse_meminfo(&raw), Err(ProbeError::Parse { .. })));
    }

    #[test]
    fn value_too_large_for_bytes_is_a_parse_error_not_a_panic() {
        let raw = FIXTURE.replace(
            "MemTotal:       12249708 kB",
            "MemTotal: 18446744073709551615 kB",
        );

        assert!(matches!(parse_meminfo(&raw), Err(ProbeError::Parse { .. })));
    }

    #[test]
    fn truncated_input_does_not_panic() {
        let cut = &FIXTURE[..FIXTURE.find("SwapTotal").unwrap() + 4];

        assert!(parse_meminfo(cut).is_err());
    }

    #[test]
    fn memory_reads_proc_meminfo_through_fs() {
        let sys = FakeFs::new().with_file(MEMINFO, FIXTURE).into_system();

        let probed = memory(&sys);

        assert!(matches!(probed, Probed::Ok(MemInfo { total, .. }) if total == 12_249_708 * KIB));
    }

    #[test]
    fn memory_is_unavailable_when_file_unreadable() {
        let sys = FakeFs::new()
            .with_error(MEMINFO, std::io::ErrorKind::PermissionDenied)
            .into_system();

        let Probed::Unavailable { reason } = memory(&sys) else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains("/proc/meminfo"), "{reason}");
    }

    #[test]
    #[ignore = "reads the real /proc/meminfo"]
    fn real_system_memory() {
        let probed = memory(&System::real());

        let Probed::Ok(info) = probed else {
            panic!("expected Ok, got {probed:?}");
        };
        assert!(info.total > 0 && info.available <= info.total);
    }
}
