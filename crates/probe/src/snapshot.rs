use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::disk::{DiskUsage, root_disk};
use crate::env::{WslEnv, wsl_env};
use crate::error::Probed;
use crate::git::{GitSettings, WorkLocation, git_settings, work_location};
use crate::memory::{MemInfo, memory};
use crate::sys::System;
use crate::vhdx::{VhdxInfo, vhdx};
use crate::windows::windows_profile;
use crate::wslconfig::{WslConfig, wslconfig};

/// Everything `doctor` needs, collected once. Each item can be unavailable on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StaticSnapshot {
    pub env: WslEnv,
    pub memory: Probed<MemInfo>,
    pub root_disk: Probed<DiskUsage>,
    pub windows_profile: Probed<PathBuf>,
    pub wslconfig: Probed<Option<WslConfig>>,
    pub vhdx: Probed<VhdxInfo>,
    pub git: Probed<GitSettings>,
    pub work_location: WorkLocation,
}

/// Collects a [`StaticSnapshot`] for `cwd`. Windows-side items are skipped
/// (no Windows command is run) unless this is WSL2 with interop enabled.
pub fn static_snapshot(sys: &System, cwd: &Path) -> StaticSnapshot {
    let env = wsl_env(sys);
    let windows_ok = env.is_wsl2 && env.interop_enabled;

    let windows_profile = if windows_ok {
        windows_profile(sys)
    } else {
        Probed::Unavailable {
            reason: "Windows interop not available (not WSL2, or interop disabled)".into(),
        }
    };
    let wslconfig = match &windows_profile {
        Probed::Ok(profile) => wslconfig(sys, profile),
        Probed::Unavailable { .. } => Probed::Unavailable {
            reason: "Windows profile directory unavailable".into(),
        },
    };

    StaticSnapshot {
        memory: memory(sys),
        root_disk: root_disk(sys),
        vhdx: vhdx(sys, &env),
        windows_profile,
        wslconfig,
        git: git_settings(sys, cwd),
        work_location: work_location(sys, cwd),
        env,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::{CommandOutput, FsStats};
    use crate::testing::{FakeEnv, FakeFs, FakeRunner, fake_system};
    use crate::vhdx::LXSS_QUERY;

    const MEMINFO: &str = include_str!("../tests/fixtures/meminfo.txt");
    const WSLCONFIG: &str = include_str!("../tests/fixtures/wslconfig.ini");
    const LXSS: &str = include_str!("../tests/fixtures/lxss.json");
    const PROFILE: &str = "/mnt/c/Users/user";
    const VHDX_WIN: &str =
        r"C:\Users\user\AppData\Local\wsl\{00000000-0000-0000-0000-000000000000}\ext4.vhdx";
    const VHDX_WSL: &str =
        "/mnt/c/Users/user/AppData/Local/wsl/{00000000-0000-0000-0000-000000000000}/ext4.vhdx";
    const CWD: &str = "/home/user/proj";

    fn wsl2_fs() -> FakeFs {
        FakeFs::new()
            .with_file("/proc/meminfo", MEMINFO)
            .with_file(
                "/proc/sys/kernel/osrelease",
                "6.18.33.2-microsoft-standard-WSL2\n",
            )
            .with_file("/proc/sys/fs/binfmt_misc/WSLInterop", "enabled\n")
            .with_file(format!("{PROFILE}/.wslconfig"), WSLCONFIG)
            .with_len(VHDX_WSL, 162_636_234_752)
            .with_statvfs(
                "/",
                FsStats {
                    fragment_size: 4096,
                    blocks: 263_940_717,
                    blocks_free: 240_047_791,
                    blocks_available: 226_621_923,
                },
            )
    }

    fn wsl2_runner() -> FakeRunner {
        FakeRunner::new()
            .with_stdout(
                "cmd.exe /d /v:on /c echo !USERPROFILE!",
                "C:\\Users\\user\r\n",
            )
            .with_stdout(r"wslpath -u C:\Users\user", PROFILE)
            .with_stdout(
                &format!("powershell.exe -NoProfile -NonInteractive -Command {LXSS_QUERY}"),
                LXSS,
            )
            .with_stdout(&format!("wslpath -u {VHDX_WIN}"), VHDX_WSL)
            .with_stdout(
                &format!("git -C {CWD} config --show-origin --get core.autocrlf"),
                "file:/home/user/.gitconfig\tinput\n",
            )
            .with_output(
                &format!("git -C {CWD} config --get core.eol"),
                CommandOutput::from_bytes(Some(1), b"", b""),
            )
            .with_stdout(&format!("git -C {CWD} rev-parse --show-toplevel"), CWD)
    }

    fn distro() -> FakeEnv {
        FakeEnv::new().with_var("WSL_DISTRO_NAME", "Ubuntu-24.04")
    }

    #[test]
    fn full_wsl2_snapshot_json_shape() {
        let sys = fake_system(wsl2_fs(), wsl2_runner()).with_env(distro());

        let snapshot = static_snapshot(&sys, Path::new(CWD));

        insta::assert_json_snapshot!(snapshot);
    }

    #[test]
    fn not_wsl2_runs_no_windows_command() {
        let fs = FakeFs::new()
            .with_file("/proc/meminfo", MEMINFO)
            .with_file("/proc/sys/kernel/osrelease", "6.8.0-45-generic\n");
        let runner = FakeRunner::new();
        let sys = fake_system(fs, runner.clone());

        let snapshot = static_snapshot(&sys, Path::new(CWD));

        let windows_calls: Vec<_> = runner
            .calls()
            .into_iter()
            .filter(|c| c.contains(".exe") || c.starts_with("wslpath"))
            .collect();
        assert!(windows_calls.is_empty(), "{windows_calls:?}");
        assert!(matches!(
            snapshot.windows_profile,
            Probed::Unavailable { .. }
        ));
        assert!(matches!(snapshot.wslconfig, Probed::Unavailable { .. }));
        assert!(matches!(snapshot.vhdx, Probed::Unavailable { .. }));
        assert!(matches!(snapshot.memory, Probed::Ok(_)));
    }

    #[test]
    fn disabled_interop_runs_no_windows_command() {
        let fs = FakeFs::new().with_file(
            "/proc/sys/kernel/osrelease",
            "6.18.33.2-microsoft-standard-WSL2\n",
        );
        let runner = FakeRunner::new();
        let sys = fake_system(fs, runner.clone()).with_env(distro());

        static_snapshot(&sys, Path::new(CWD));

        assert!(
            runner.calls().iter().all(|c| !c.contains(".exe")),
            "{:?}",
            runner.calls()
        );
    }

    #[test]
    fn one_failing_item_does_not_hide_the_others() {
        // Everything works except PowerShell, which times out.
        let runner = wsl2_runner().with_timeout(&format!(
            "powershell.exe -NoProfile -NonInteractive -Command {LXSS_QUERY}"
        ));
        let sys = fake_system(wsl2_fs(), runner).with_env(distro());

        let snapshot = static_snapshot(&sys, Path::new(CWD));

        assert!(matches!(snapshot.vhdx, Probed::Unavailable { .. }));
        assert!(matches!(snapshot.wslconfig, Probed::Ok(Some(_))));
        assert!(matches!(snapshot.memory, Probed::Ok(_)));
        assert!(matches!(snapshot.root_disk, Probed::Ok(_)));
    }

    #[test]
    #[ignore = "collects from the real system (powershell.exe, git, /proc)"]
    fn real_system_static_snapshot_is_complete_and_fast() {
        let cwd = std::env::current_dir().unwrap();
        let started = std::time::Instant::now();

        let snapshot = static_snapshot(&System::real(), &cwd);

        let elapsed = started.elapsed();
        eprintln!("static_snapshot took {elapsed:?}");
        let json = serde_json::to_value(&snapshot).unwrap();
        for key in [
            "memory",
            "root_disk",
            "windows_profile",
            "wslconfig",
            "vhdx",
            "git",
        ] {
            assert_eq!(json[key]["status"], "ok", "{key}: {}", json[key]);
        }
        assert!(elapsed < std::time::Duration::from_secs(3), "{elapsed:?}");
    }
}
