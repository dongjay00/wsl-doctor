use serde::Serialize;

use crate::cpu::{CpuSample, cpu_sample};
use crate::error::Probed;
use crate::memory::{MemInfo, memory};
use crate::process::{ProcInfo, top_processes};
use crate::sys::System;

/// What the cockpit redraws every tick. Reads `/proc` only — never runs a command.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveSnapshot {
    pub memory: Probed<MemInfo>,
    /// This tick's raw counters; pass it back as `prev` on the next call.
    pub cpu: Probed<CpuSample>,
    /// Busy percentage since `prev`; `None` on the first tick or if either sample is missing.
    pub cpu_usage: Option<f32>,
    pub top_processes: Probed<Vec<ProcInfo>>,
}

/// Collects a [`LiveSnapshot`]. `prev` is the previous tick's `cpu` sample, if any.
pub fn live_snapshot(sys: &System, prev: Option<&CpuSample>, n: usize) -> LiveSnapshot {
    let cpu = cpu_sample(sys);
    let cpu_usage = match (&cpu, prev) {
        (Probed::Ok(now), Some(prev)) => Some(now.usage_since(prev)),
        _ => None,
    };
    LiveSnapshot {
        memory: memory(sys),
        cpu,
        cpu_usage,
        top_processes: top_processes(sys, n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeFs, FakeRunner, fake_system};

    const MEMINFO: &str = include_str!("../tests/fixtures/meminfo.txt");
    const T0: &str = include_str!("../tests/fixtures/stat_t0.txt");
    const T1: &str = include_str!("../tests/fixtures/stat_t1.txt");

    fn fs_with_stat(stat: &str) -> FakeFs {
        FakeFs::new()
            .with_file("/proc/meminfo", MEMINFO)
            .with_file("/proc/stat", stat)
            .with_file("/proc/42/status", "Name:\tapp\nVmRSS:\t  2048 kB\n")
    }

    #[test]
    fn first_tick_has_a_sample_but_no_usage() {
        let sys = fs_with_stat(T0).into_system();

        let live = live_snapshot(&sys, None, 10);

        assert!(matches!(live.cpu, Probed::Ok(_)));
        assert_eq!(live.cpu_usage, None);
        assert!(matches!(live.memory, Probed::Ok(_)));
        assert!(matches!(&live.top_processes, Probed::Ok(p) if p.len() == 1));
    }

    #[test]
    fn next_tick_reports_usage_since_previous_sample() {
        let first = live_snapshot(&fs_with_stat(T0).into_system(), None, 10);
        let Probed::Ok(prev) = first.cpu else {
            panic!("expected a cpu sample");
        };

        let second = live_snapshot(&fs_with_stat(T1).into_system(), Some(&prev), 10);

        let usage = second.cpu_usage.expect("usage on second tick");
        assert!((usage - 7.654_321).abs() < 0.001, "{usage}");
    }

    #[test]
    fn missing_current_sample_means_no_usage() {
        let sys = FakeFs::new()
            .with_file("/proc/meminfo", MEMINFO)
            .into_system();
        let prev = CpuSample { idle: 1, total: 2 };

        let live = live_snapshot(&sys, Some(&prev), 10);

        assert!(matches!(live.cpu, Probed::Unavailable { .. }));
        assert_eq!(live.cpu_usage, None);
        assert!(matches!(live.memory, Probed::Ok(_)));
    }

    #[test]
    fn runs_no_external_command() {
        let runner = FakeRunner::new();
        let sys = fake_system(fs_with_stat(T0), runner.clone());

        live_snapshot(&sys, None, 10);

        assert!(runner.calls().is_empty(), "{:?}", runner.calls());
    }

    #[test]
    #[ignore = "reads the real /proc"]
    fn real_system_live_snapshot_is_fast() {
        let sys = System::real();
        let first = live_snapshot(&sys, None, crate::DEFAULT_TOP_N);
        let Probed::Ok(prev) = first.cpu else {
            panic!("cpu unavailable");
        };

        let mut times = Vec::new();
        let mut last = None;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            last = Some(live_snapshot(&sys, Some(&prev), crate::DEFAULT_TOP_N));
            times.push(started.elapsed());
        }

        eprintln!("live_snapshot times: {times:?}");
        let last = last.unwrap();
        assert!(last.cpu_usage.is_some());
        assert!(matches!(last.memory, Probed::Ok(_)));
        assert!(matches!(&last.top_processes, Probed::Ok(p) if !p.is_empty()));
        let max = times.iter().max().unwrap();
        assert!(*max < std::time::Duration::from_millis(50), "{max:?}");
    }
}
