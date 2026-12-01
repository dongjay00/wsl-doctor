//! Fixed data for tests.

use doctor::{EvidenceValue, Finding, Fix, Report, Severity};

const GIB: u64 = 1 << 30;

/// One finding of each kind, in check order (not display order):
/// Ok, Unknown (reason with a control character), Warn with a fix,
/// Warn without one, Info.
pub(crate) fn report() -> Report {
    Report {
        findings: vec![
            Finding::new("git-autocrlf", Severity::Ok),
            Finding::unknown("page-cache", "powershell.exe timed out\x1b[31m after 10s"),
            Finding::new("wslconfig-memory", Severity::Warn)
                .outcome("reclaim-disabled")
                .evidence("reclaim", EvidenceValue::Text("disabled".into()))
                .fix(Fix::InWsl),
            Finding::new("vhdx-bloat", Severity::Warn)
                .outcome("bloated")
                .evidence("vhdx_file_size", EvidenceValue::Bytes(151 * GIB))
                .evidence("root_disk_used", EvidenceValue::Bytes(92 * GIB))
                .evidence("slack", EvidenceValue::Bytes(59 * GIB))
                .evidence("ratio", EvidenceValue::Ratio(1.64)),
            Finding::new("mnt-c-repo", Severity::Info).outcome("on-windows-drive"),
        ],
    }
}

/// The ids of `report()` as shown: Warn, Info, Unknown, Ok.
pub(crate) const SHOWN: [&str; 5] = [
    "wslconfig-memory",
    "vhdx-bloat",
    "mnt-c-repo",
    "page-cache",
    "git-autocrlf",
];
