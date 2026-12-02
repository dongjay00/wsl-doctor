//! What the Live tab shows, and how it is collected each tick.

use probe::{CpuSample, DiskUsage, LiveSnapshot, MemInfo, Probed, System};

/// Rows in the process list.
pub const TOP_N: usize = 10;

/// One tick's data.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveData {
    pub snapshot: LiveSnapshot,
    pub disk: Probed<DiskUsage>,
}

impl LiveData {
    /// This tick's CPU counters, to pass as `prev` next time.
    pub fn cpu_sample(&self) -> Option<&CpuSample> {
        match &self.snapshot.cpu {
            Probed::Ok(sample) => Some(sample),
            Probed::Unavailable { .. } => None,
        }
    }
}

/// Reads `/proc` and statvfs(`/`) only: never runs a command.
pub fn collect(sys: &System, prev: Option<&CpuSample>) -> LiveData {
    LiveData {
        snapshot: probe::live_snapshot(sys, prev, TOP_N),
        disk: probe::root_disk(sys),
    }
}

/// `used` of `total` as a ratio in 0.0..=1.0 (0.0 when `total` is 0).
pub fn ratio(used: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    (used as f64 / total as f64).clamp(0.0, 1.0)
}

/// Memory in use: everything not available.
pub fn memory_used(m: &MemInfo) -> u64 {
    m.total.saturating_sub(m.available)
}

/// Page cache as doctor's `page-cache` check counts it.
pub fn cache(m: &MemInfo) -> u64 {
    m.cached
        .saturating_add(m.buffers)
        .saturating_add(m.sreclaimable)
}

/// Swap in use, or `None` when there is no swap.
pub fn swap_used(m: &MemInfo) -> Option<u64> {
    (m.swap_total > 0).then(|| m.swap_total.saturating_sub(m.swap_free))
}

/// The share of memory at which the cache is called large (doctor's threshold).
pub const LARGE_CACHE: f64 = 0.30;

/// How full a gauge is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    High,
    Critical,
}

/// `High` from 70%, `Critical` from 90%.
pub fn level(ratio: f64) -> Level {
    if ratio >= 0.90 {
        Level::Critical
    } else if ratio >= 0.70 {
        Level::High
    } else {
        Level::Normal
    }
}

/// `ratio` as a whole percentage, rounded like the gauges' `{:.0}%` labels
/// (ties to even), so a graph and its gauge show the same number.
pub fn percent(ratio: f64) -> u8 {
    // In 0..=100 after the clamp, so the cast is exact.
    (ratio.clamp(0.0, 1.0) * 100.0).round_ties_even() as u8
}

/// How many ticks the Live graphs keep: one a second, so a minute.
pub const HISTORY_LEN: usize = 60;

/// The last [`HISTORY_LEN`] memory and CPU percentages, oldest first, for the
/// Live graphs. Kept only while the TUI runs. A tick without a value (the
/// first tick's CPU, an unreadable /proc) adds nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveHistory {
    memory: Vec<u8>,
    cpu: Vec<u8>,
}

impl LiveHistory {
    /// Adds this tick's values, dropping the oldest past [`HISTORY_LEN`].
    pub fn push(&mut self, data: &LiveData) {
        if let probe::Probed::Ok(m) = &data.snapshot.memory {
            add(&mut self.memory, percent(ratio(memory_used(m), m.total)));
        }
        if let Some(usage) = data.snapshot.cpu_usage {
            add(&mut self.cpu, percent(f64::from(usage) / 100.0));
        }
    }

    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    pub fn cpu(&self) -> &[u8] {
        &self.cpu
    }
}

fn add(values: &mut Vec<u8>, value: u8) {
    values.push(value);
    if values.len() > HISTORY_LEN {
        values.remove(0);
    }
}

/// Shared sample data for tests of the app and the views.
#[cfg(test)]
pub(crate) mod tests_support {
    use probe::{CpuSample, DiskUsage, LiveSnapshot, MemInfo, Probed, ProcInfo};

    use super::LiveData;

    pub(crate) const GIB: u64 = 1 << 30;
    pub(crate) const MIB: u64 = 1 << 20;

    /// 16 GiB, 10 GiB available, cache 5 GiB (31%), swap 1 of 4 GiB, CPU 12.5%,
    /// disk 92 of 1007 GiB, three processes.
    pub(crate) fn sample() -> LiveData {
        LiveData {
            snapshot: LiveSnapshot {
                memory: Probed::Ok(MemInfo {
                    total: 16 * GIB,
                    available: 10 * GIB,
                    free: 2 * GIB,
                    cached: 4 * GIB,
                    buffers: GIB / 2,
                    swap_total: 4 * GIB,
                    swap_free: 3 * GIB,
                    sreclaimable: GIB / 2,
                }),
                cpu: Probed::Ok(CpuSample {
                    idle: 70,
                    total: 80,
                }),
                cpu_usage: Some(12.5),
                top_processes: Probed::Ok(vec![
                    ProcInfo {
                        pid: 812,
                        name: "rust-analyzer".into(),
                        rss: 2100 * MIB,
                    },
                    ProcInfo {
                        pid: 77,
                        name: "node".into(),
                        rss: 640 * MIB,
                    },
                    ProcInfo {
                        pid: 1,
                        name: "systemd".into(),
                        rss: 12 * MIB,
                    },
                ]),
            },
            disk: Probed::Ok(DiskUsage {
                total: 1007 * GIB,
                used: 92 * GIB,
                available: 864 * GIB,
            }),
        }
    }
}

#[cfg(test)]
mod history_tests {
    use super::tests_support::{GIB, sample};
    use super::*;
    use probe::Probed;

    /// `sample()` with memory `used` of 16 GiB in use and CPU at `cpu`.
    fn tick(used_gib: u64, cpu: Option<f32>) -> LiveData {
        let mut data = sample();
        if let Probed::Ok(m) = &mut data.snapshot.memory {
            m.available = 16 * GIB - used_gib * GIB;
        }
        data.snapshot.cpu_usage = cpu;
        data
    }

    /// The same rounding as the gauge's `{:.0}%` label (ties to even), so a
    /// graph and its gauge never disagree.
    #[test]
    fn percent_rounds_like_the_gauge_label() {
        for ratio in [0.0, 0.125, 0.375, 0.5, 0.625, 0.999, 1.0] {
            assert_eq!(
                percent(ratio).to_string(),
                format!("{:.0}", ratio * 100.0),
                "{ratio}"
            );
        }
    }

    #[test]
    fn the_history_keeps_the_last_sixty_ticks() {
        let mut history = LiveHistory::default();
        for i in 0..61 {
            history.push(&tick(i % 16, Some(10.0)));
        }

        assert_eq!(history.memory().len(), HISTORY_LEN);
        assert_eq!(history.cpu().len(), HISTORY_LEN);
        // Tick 0 (0 GiB) was dropped; tick 1 (1 of 16 GiB, 6.25%) is first.
        assert_eq!(history.memory()[0], 6);
        assert_eq!(history.memory()[HISTORY_LEN - 1], percent(12.0 / 16.0));
    }

    /// A tick without a value adds nothing (it is not drawn as 0%).
    #[test]
    fn ticks_without_a_value_add_nothing() {
        let mut history = LiveHistory::default();
        let mut unavailable = tick(4, Some(50.0));
        unavailable.snapshot.memory = Probed::Unavailable { reason: "x".into() };

        history.push(&tick(8, None)); // the first tick has no CPU usage
        history.push(&unavailable);

        assert_eq!(history.memory(), [50]);
        assert_eq!(history.cpu(), [50]);
    }

    #[test]
    fn memory_is_counted_as_the_gauge_counts_it() {
        let mut history = LiveHistory::default();

        history.push(&sample()); // 6 of 16 GiB in use: 37.5%, shown as 38%

        assert_eq!(history.memory(), [38]);
        assert_eq!(history.cpu(), [12]); // 12.5%, shown as 12%
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use probe::FsStats;
    use probe::testing::{FakeFs, FakeRunner, fake_system};

    fn mem(total: u64, available: u64) -> MemInfo {
        MemInfo {
            total,
            available,
            free: 0,
            cached: 0,
            buffers: 0,
            swap_total: 0,
            swap_free: 0,
            sreclaimable: 0,
        }
    }

    #[test]
    fn collecting_reads_proc_and_the_disk_but_runs_no_command() {
        let runner = FakeRunner::new();
        let fs = FakeFs::new()
            .with_file("/proc/meminfo", "MemTotal: 100 kB\nMemFree: 10 kB\nMemAvailable: 40 kB\nBuffers: 1 kB\nCached: 2 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\nSReclaimable: 3 kB\n")
            .with_file("/proc/stat", "cpu  1 0 1 8 0 0 0 0 0 0\n")
            .with_dir("/proc")
            .with_statvfs(
                "/",
                FsStats {
                    fragment_size: 4096,
                    blocks: 100,
                    blocks_free: 40,
                    blocks_available: 30,
                },
            );
        let sys = fake_system(fs, runner.clone());

        let data = collect(&sys, None);

        assert!(runner.calls().is_empty(), "{:?}", runner.calls());
        assert!(matches!(data.snapshot.memory, Probed::Ok(_)), "{data:?}");
        assert!(matches!(data.disk, Probed::Ok(_)), "{data:?}");
        assert!(data.cpu_sample().is_some());
    }

    #[test]
    fn memory_used_is_total_minus_available() {
        assert_eq!(memory_used(&mem(100, 40)), 60);
        assert_eq!(memory_used(&mem(100, 140)), 0, "never negative");
    }

    #[test]
    fn cache_counts_cached_buffers_and_sreclaimable() {
        let m = MemInfo {
            cached: 5,
            buffers: 2,
            sreclaimable: 3,
            ..mem(100, 50)
        };
        assert_eq!(cache(&m), 10);
    }

    #[test]
    fn swap_is_none_without_swap() {
        assert_eq!(swap_used(&mem(100, 50)), None);
        let m = MemInfo {
            swap_total: 10,
            swap_free: 4,
            ..mem(100, 50)
        };
        assert_eq!(swap_used(&m), Some(6));
    }

    #[test]
    fn ratio_is_clamped_and_zero_for_an_empty_total() {
        assert_eq!(ratio(1, 4), 0.25);
        assert_eq!(ratio(5, 0), 0.0);
        assert_eq!(ratio(5, 4), 1.0);
    }

    #[test]
    fn gauge_levels_change_at_70_and_90_percent() {
        assert_eq!(level(0.699), Level::Normal);
        assert_eq!(level(0.70), Level::High);
        assert_eq!(level(0.701), Level::High);
        assert_eq!(level(0.899), Level::High);
        assert_eq!(level(0.90), Level::Critical);
        assert_eq!(level(0.901), Level::Critical);
    }
}
