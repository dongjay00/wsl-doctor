use std::path::Path;

use crate::error::{ProbeError, Probed};
use crate::sys::System;

/// How many processes the cockpit shows by default.
pub const DEFAULT_TOP_N: usize = 10;

/// A process and its resident memory.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProcInfo {
    pub pid: u32,
    /// `Name:` from `/proc/<pid>/status` (the kernel truncates it to 15 bytes).
    pub name: String,
    /// `VmRSS` in bytes.
    pub rss: u64,
}

/// The `n` processes with the largest resident memory, largest first.
///
/// Processes that vanish while being read, or that have no `VmRSS` (kernel
/// threads), are skipped. Only failing to list `/proc` makes this `Unavailable`.
pub fn top_processes(sys: &System, n: usize) -> Probed<Vec<ProcInfo>> {
    let proc_dir = Path::new("/proc");
    let names = match sys.fs.read_dir_names(proc_dir) {
        Ok(names) => names,
        Err(source) => {
            return Err(ProbeError::Io {
                path: proc_dir.to_path_buf(),
                source,
            })
            .into();
        }
    };

    let mut procs: Vec<ProcInfo> = names
        .iter()
        .filter_map(|name| name.parse::<u32>().ok())
        .filter_map(|pid| {
            let status = sys
                .fs
                .read_to_string(&proc_dir.join(pid.to_string()).join("status"))
                .ok()?;
            parse_status(pid, &status)
        })
        .collect();
    procs.sort_by(|a, b| b.rss.cmp(&a.rss).then(a.pid.cmp(&b.pid)));
    procs.truncate(n);
    Probed::Ok(procs)
}

/// `None` for kernel threads (no `VmRSS`) or unparsable status files.
fn parse_status(pid: u32, status: &str) -> Option<ProcInfo> {
    let field = |key: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
            .map(str::trim)
    };
    let name = field("Name")?.to_owned();
    let rss_kib = field("VmRSS")?
        .strip_suffix("kB")?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(ProcInfo {
        pid,
        name,
        rss: rss_kib.checked_mul(1024)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeFs;
    use std::io;

    const SYSTEMD: &str = include_str!("../tests/fixtures/proc_status_systemd.txt");
    const KIB: u64 = 1024;

    fn status(name: &str, rss_kib: u64) -> String {
        format!("Name:\t{name}\nUmask:\t0022\nState:\tS (sleeping)\nVmRSS:\t  {rss_kib} kB\n")
    }

    #[test]
    fn reads_name_and_rss_from_real_fixture() {
        let sys = FakeFs::new()
            .with_file("/proc/1/status", SYSTEMD)
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.len(), 1);
        assert_eq!(procs[0].pid, 1);
        assert_eq!(procs[0].name, "systemd");
        assert!(procs[0].rss > 0);
    }

    #[test]
    fn sorts_by_rss_descending_and_keeps_top_n() {
        let sys = FakeFs::new()
            .with_file("/proc/10/status", status("small", 100))
            .with_file("/proc/20/status", status("big", 900))
            .with_file("/proc/30/status", status("mid", 500))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 2) else {
            panic!("expected Ok");
        };
        let names: Vec<_> = procs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["big", "mid"]);
        assert_eq!(procs[0].rss, 900 * KIB);
    }

    #[test]
    fn equal_rss_is_ordered_by_pid_for_stable_output() {
        let sys = FakeFs::new()
            .with_file("/proc/7/status", status("b", 100))
            .with_file("/proc/3/status", status("a", 100))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.iter().map(|p| p.pid).collect::<Vec<_>>(), [3, 7]);
    }

    #[test]
    fn kernel_threads_without_vmrss_are_skipped() {
        let sys = FakeFs::new()
            .with_file("/proc/2/status", "Name:\tkthreadd\nState:\tS (sleeping)\n")
            .with_file("/proc/50/status", status("app", 10))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.iter().map(|p| p.pid).collect::<Vec<_>>(), [50]);
    }

    #[test]
    fn processes_that_vanish_while_reading_are_skipped() {
        let sys = FakeFs::new()
            .with_error("/proc/999/status", io::ErrorKind::NotFound)
            .with_file("/proc/50/status", status("app", 10))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.iter().map(|p| p.pid).collect::<Vec<_>>(), [50]);
    }

    #[test]
    fn non_pid_entries_in_proc_are_ignored() {
        let sys = FakeFs::new()
            .with_file("/proc/meminfo", "MemTotal: 1 kB\n")
            .with_file("/proc/self/status", status("self", 1))
            .with_file("/proc/50/status", status("app", 10))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.iter().map(|p| p.pid).collect::<Vec<_>>(), [50]);
    }

    /// An empty file (a process exiting mid-read), a `VmRSS` without its
    /// `kB` unit, or no name: not guessed at, skipped.
    #[test]
    fn empty_or_incomplete_status_files_are_skipped() {
        for status in [
            "",
            "\n",
            "Name:\tx\nVmRSS:\t1234\n",
            "Name:\tx\nVmRSS:\t1234 MB\n",
            "Name:\tx\nVmRSS:\t kB\n",
            "VmRSS:\t1234 kB\n",
        ] {
            assert_eq!(parse_status(1, status), None, "{status:?}");
        }
        assert_eq!(
            parse_status(1, "Name:\tx\nVmRSS:\t2 kB\n").map(|p| p.rss),
            Some(2 * KIB),
            "the same file with its unit is read"
        );
    }

    #[test]
    fn malformed_vmrss_is_skipped_not_fatal() {
        let sys = FakeFs::new()
            .with_file("/proc/5/status", "Name:\tweird\nVmRSS:\tlots kB\n")
            .with_file("/proc/50/status", status("app", 10))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.iter().map(|p| p.pid).collect::<Vec<_>>(), [50]);
    }

    #[test]
    fn vmrss_too_large_for_bytes_is_skipped_not_a_panic() {
        let sys = FakeFs::new()
            .with_file(
                "/proc/5/status",
                "Name:\thuge\nVmRSS:\t18446744073709551615 kB\n",
            )
            .with_file("/proc/50/status", status("app", 10))
            .into_system();

        let Probed::Ok(procs) = top_processes(&sys, 10) else {
            panic!("expected Ok");
        };
        assert_eq!(procs.iter().map(|p| p.pid).collect::<Vec<_>>(), [50]);
    }

    #[test]
    fn unlistable_proc_is_unavailable() {
        let probed = top_processes(&FakeFs::new().into_system(), 10);

        assert!(matches!(probed, Probed::Unavailable { .. }));
    }

    #[test]
    #[ignore = "reads the real /proc"]
    fn real_system_top_processes() {
        let Probed::Ok(procs) = top_processes(&System::real(), DEFAULT_TOP_N) else {
            panic!("top_processes unavailable");
        };

        for p in &procs {
            eprintln!("{:>7} {:>10} {}", p.pid, p.rss / KIB, p.name);
        }
        assert!(!procs.is_empty() && procs.len() <= DEFAULT_TOP_N);
        assert!(procs.windows(2).all(|w| w[0].rss >= w[1].rss));
    }
}
