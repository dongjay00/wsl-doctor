use std::path::Path;

use crate::error::{ProbeError, Probed};
use crate::sys::System;

const PROC_STAT: &str = "/proc/stat";

/// Aggregate CPU time counters (in clock ticks) from the `cpu` line of `/proc/stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct CpuSample {
    /// `idle + iowait`.
    pub idle: u64,
    /// `user + nice + system + idle + iowait + irq + softirq + steal`.
    /// (`guest`/`guest_nice` are already counted in `user`/`nice`.)
    pub total: u64,
}

impl CpuSample {
    /// Busy percentage (0.0–100.0) between `prev` and `self`. Returns 0.0 if no
    /// time has passed or the counters went backwards.
    pub fn usage_since(&self, prev: &CpuSample) -> f32 {
        let total = self.total.saturating_sub(prev.total);
        if total == 0 {
            return 0.0;
        }
        let idle = self.idle.saturating_sub(prev.idle).min(total);
        ((total - idle) as f64 / total as f64 * 100.0) as f32
    }
}

/// Parses the aggregate `cpu` line of `/proc/stat`.
pub fn parse_cpu_stat(raw: &str) -> Result<CpuSample, ProbeError> {
    let line = raw
        .lines()
        .find(|l| l.split_whitespace().next() == Some("cpu"))
        .ok_or(ProbeError::MissingKey {
            what: "/proc/stat",
            key: "cpu",
        })?;
    let parse_err = || ProbeError::Parse {
        what: "/proc/stat",
        line: line.to_owned(),
    };
    let fields = line
        .split_whitespace()
        .skip(1)
        .take(8) // user nice system idle iowait irq softirq steal
        .map(|f| f.parse::<u64>().map_err(|_| parse_err()))
        .collect::<Result<Vec<_>, _>>()?;
    if fields.len() < 4 {
        return Err(parse_err());
    }
    let field = |i: usize| fields.get(i).copied().unwrap_or(0);
    Ok(CpuSample {
        idle: field(3).saturating_add(field(4)),
        total: fields.iter().fold(0, |acc: u64, &f| acc.saturating_add(f)),
    })
}

/// Reads one [`CpuSample`]. Take two and call [`CpuSample::usage_since`] for a usage figure.
pub fn cpu_sample(sys: &System) -> Probed<CpuSample> {
    let path = Path::new(PROC_STAT);
    sys.fs
        .read_to_string(path)
        .map_err(|source| ProbeError::Io {
            path: path.to_path_buf(),
            source,
        })
        .and_then(|raw| parse_cpu_stat(&raw))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeFs;

    const T0: &str = include_str!("../tests/fixtures/stat_t0.txt");
    const T1: &str = include_str!("../tests/fixtures/stat_t1.txt");

    #[test]
    fn parses_aggregate_line_excluding_guest_time() {
        let sample = parse_cpu_stat(T0).unwrap();

        // cpu  13679394 1521 11833341 235347728 297437 0 2785208 0 0 0
        assert_eq!(sample.idle, 235_347_728 + 297_437);
        assert_eq!(sample.total, 263_944_629);
    }

    #[test]
    fn usage_between_real_samples_matches_hand_calculation() {
        let t0 = parse_cpu_stat(T0).unwrap();
        let t1 = parse_cpu_stat(T1).unwrap();

        // total delta 405 ticks, idle delta 374 → 31/405 busy.
        let usage = t1.usage_since(&t0);

        assert!((usage - 7.654_321).abs() < 0.001, "{usage}");
    }

    #[test]
    fn identical_samples_are_zero_usage() {
        let t0 = parse_cpu_stat(T0).unwrap();

        assert_eq!(t0.usage_since(&t0), 0.0);
    }

    #[test]
    fn counters_going_backwards_stay_in_range() {
        let earlier = CpuSample {
            idle: 100,
            total: 1000,
        };
        let later = CpuSample {
            idle: 50,
            total: 900,
        };

        let usage = later.usage_since(&earlier);

        assert!((0.0..=100.0).contains(&usage), "{usage}");
    }

    #[test]
    fn idle_growing_faster_than_total_is_zero_not_negative() {
        let earlier = CpuSample { idle: 0, total: 0 };
        let later = CpuSample {
            idle: 200,
            total: 100,
        };

        assert_eq!(later.usage_since(&earlier), 0.0);
    }

    #[test]
    fn fully_busy_is_one_hundred() {
        let earlier = CpuSample {
            idle: 10,
            total: 100,
        };
        let later = CpuSample {
            idle: 10,
            total: 200,
        };

        assert_eq!(later.usage_since(&earlier), 100.0);
    }

    #[test]
    fn guest_time_is_not_counted_twice() {
        // guest/guest_nice (fields 9-10) are already included in user/nice.
        let sample = parse_cpu_stat("cpu  10 0 5 85 0 0 0 0 7 3\n").unwrap();

        assert_eq!(sample.total, 100);
    }

    #[test]
    fn huge_counters_do_not_panic() {
        let max = u64::MAX;
        let sample = parse_cpu_stat(&format!("cpu  {max} {max} {max} {max} {max}\n")).unwrap();

        assert_eq!(sample.total, u64::MAX);
        assert_eq!(sample.idle, u64::MAX);
    }

    #[test]
    fn old_kernels_with_only_four_fields_parse() {
        let sample = parse_cpu_stat("cpu  10 0 5 85\n").unwrap();

        assert_eq!(
            sample,
            CpuSample {
                idle: 85,
                total: 100
            }
        );
    }

    #[test]
    fn malformed_input_is_an_error() {
        for raw in [
            "",
            "intr 1 2 3\n",
            "cpu  1 2 3\n",
            "cpu  1 2 x 4\n",
            "cpu0 1 2 3 4\n",
        ] {
            assert!(parse_cpu_stat(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn cpu_sample_reads_proc_stat_through_fs() {
        let sys = FakeFs::new().with_file(PROC_STAT, T0).into_system();

        assert_eq!(cpu_sample(&sys), Probed::Ok(parse_cpu_stat(T0).unwrap()));
    }

    #[test]
    fn unreadable_proc_stat_is_unavailable() {
        assert!(matches!(
            cpu_sample(&FakeFs::new().into_system()),
            Probed::Unavailable { .. }
        ));
    }

    #[test]
    #[ignore = "reads the real /proc/stat"]
    fn real_system_cpu_usage_is_in_range() {
        let sys = System::real();
        let Probed::Ok(t0) = cpu_sample(&sys) else {
            panic!("cpu_sample unavailable");
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        let Probed::Ok(t1) = cpu_sample(&sys) else {
            panic!("cpu_sample unavailable");
        };

        let usage = t1.usage_since(&t0);

        eprintln!("cpu usage over 200ms: {usage:.1}%");
        assert!((0.0..=100.0).contains(&usage));
        assert!(t1.total > t0.total);
    }
}
