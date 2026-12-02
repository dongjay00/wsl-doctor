use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

use crate::env::WslEnv;
use crate::error::{ProbeError, Probed};
use crate::sys::System;
use crate::windows::{run_ok, to_wsl_path};

const POWERSHELL_TIMEOUT: Duration = Duration::from_secs(3);

/// Lists registered WSL distributions as compact JSON: `[{"Name":..,"Base":..}]`
/// (a single object when only one distribution exists).
pub(crate) const LXSS_QUERY: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
Get-ChildItem HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss | \
ForEach-Object { $p = Get-ItemProperty $_.PSPath; \
[pscustomobject]@{Name=$p.DistributionName; Base=$p.BasePath} } | ConvertTo-Json -Compress";

/// The current distribution's virtual disk.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VhdxInfo {
    /// WSL path to `ext4.vhdx`, e.g. `/mnt/c/Users/<name>/AppData/Local/wsl/{guid}/ext4.vhdx`.
    pub path: PathBuf,
    /// Size of the file on the Windows side, in bytes.
    pub file_size: u64,
}

/// Finds the current distribution's `ext4.vhdx` via the Windows registry and reads its size.
/// Calls no Windows command unless `env` is WSL2 with interop enabled.
pub fn vhdx(sys: &System, env: &WslEnv) -> Probed<VhdxInfo> {
    find_vhdx(sys, env).into()
}

fn find_vhdx(sys: &System, env: &WslEnv) -> Result<VhdxInfo, ProbeError> {
    if !env.is_wsl2 {
        return Err(ProbeError::NotApplicable("not running on WSL2".into()));
    }
    if !env.interop_enabled {
        return Err(ProbeError::NotApplicable("WSL interop is disabled".into()));
    }
    let distro = env
        .distro_name
        .as_deref()
        .ok_or_else(|| ProbeError::NotApplicable("WSL_DISTRO_NAME is not set".into()))?;

    let json = run_ok(
        sys,
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", LXSS_QUERY],
        POWERSHELL_TIMEOUT,
    )?;
    let base = parse_lxss(&json)?
        .into_iter()
        .filter_map(|entry| Some((entry.name?, entry.base?)))
        .find(|(name, _)| name.eq_ignore_ascii_case(distro))
        .map(|(_, base)| base)
        .ok_or_else(|| ProbeError::UnexpectedOutput {
            what: "Lxss registry query",
            output: format!("no entry for distribution `{distro}`"),
        })?;

    let base = base.strip_prefix(r"\\?\").unwrap_or(&base);
    let path = to_wsl_path(sys, &format!(r"{base}\ext4.vhdx"))?;
    let file_size = sys.fs.file_len(&path).map_err(|source| ProbeError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(VhdxInfo { path, file_size })
}

/// Fields are optional: a broken registration may lack them, and must not
/// make the whole list unparsable.
#[derive(Deserialize)]
struct LxssEntry {
    #[serde(rename = "Name")]
    name: Option<String>,
    #[serde(rename = "Base")]
    base: Option<String>,
}

/// `ConvertTo-Json` emits a bare object for one item and an array for several.
#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(LxssEntry),
    Many(Vec<LxssEntry>),
}

fn parse_lxss(json: &str) -> Result<Vec<LxssEntry>, ProbeError> {
    match serde_json::from_str::<OneOrMany>(json) {
        Ok(OneOrMany::One(entry)) => Ok(vec![entry]),
        Ok(OneOrMany::Many(entries)) => Ok(entries),
        Err(_) => Err(ProbeError::UnexpectedOutput {
            what: "Lxss registry query",
            output: json.chars().take(200).collect(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeFs, FakeRunner, fake_system};

    const LXSS: &str = include_str!("../tests/fixtures/lxss.json");
    const LXSS_SINGLE: &str = include_str!("../tests/fixtures/lxss_single.json");
    const UBUNTU_VHDX_WIN: &str =
        r"C:\Users\user\AppData\Local\wsl\{00000000-0000-0000-0000-000000000000}\ext4.vhdx";
    const UBUNTU_VHDX_WSL: &str =
        "/mnt/c/Users/user/AppData/Local/wsl/{00000000-0000-0000-0000-000000000000}/ext4.vhdx";
    const GIB: u64 = 1 << 30;

    fn query_key() -> String {
        format!("powershell.exe -NoProfile -NonInteractive -Command {LXSS_QUERY}")
    }

    fn wslpath_key(win: &str) -> String {
        format!("wslpath -u {win}")
    }

    fn wsl2(distro: &str) -> WslEnv {
        WslEnv {
            is_wsl2: true,
            interop_enabled: true,
            distro_name: Some(distro.into()),
            kernel_release: "6.18.33.2-microsoft-standard-WSL2".into(),
        }
    }

    #[test]
    fn finds_current_distro_vhdx_and_its_size() {
        let runner = FakeRunner::new()
            .with_stdout(&query_key(), LXSS)
            .with_stdout(&wslpath_key(UBUNTU_VHDX_WIN), UBUNTU_VHDX_WSL);
        let fs = FakeFs::new().with_len(UBUNTU_VHDX_WSL, 151 * GIB);

        let probed = vhdx(&fake_system(fs, runner), &wsl2("Ubuntu-24.04"));

        assert_eq!(
            probed,
            Probed::Ok(VhdxInfo {
                path: UBUNTU_VHDX_WSL.into(),
                file_size: 151 * GIB,
            })
        );
    }

    #[test]
    fn accepts_a_single_object_when_one_distro_is_registered() {
        let runner = FakeRunner::new()
            .with_stdout(&query_key(), LXSS_SINGLE)
            .with_stdout(&wslpath_key(UBUNTU_VHDX_WIN), UBUNTU_VHDX_WSL);
        let fs = FakeFs::new().with_len(UBUNTU_VHDX_WSL, GIB);

        let probed = vhdx(&fake_system(fs, runner), &wsl2("Ubuntu-24.04"));

        assert!(matches!(probed, Probed::Ok(VhdxInfo { file_size, .. }) if file_size == GIB));
    }

    #[test]
    fn strips_extended_length_prefix_from_base_path() {
        let docker_win = r"C:\Users\user\AppData\Local\Docker\wsl\main\ext4.vhdx";
        let runner = FakeRunner::new()
            .with_stdout(&query_key(), LXSS)
            .with_stdout(&wslpath_key(docker_win), "/mnt/c/x/ext4.vhdx");
        let fs = FakeFs::new().with_len("/mnt/c/x/ext4.vhdx", GIB);

        let probed = vhdx(&fake_system(fs, runner.clone()), &wsl2("docker-desktop"));

        assert!(matches!(probed, Probed::Ok(_)), "{probed:?}");
        assert!(runner.calls().contains(&wslpath_key(docker_win)));
    }

    #[test]
    fn distro_name_matches_case_insensitively() {
        let runner = FakeRunner::new()
            .with_stdout(&query_key(), LXSS)
            .with_stdout(&wslpath_key(UBUNTU_VHDX_WIN), UBUNTU_VHDX_WSL);
        let fs = FakeFs::new().with_len(UBUNTU_VHDX_WSL, GIB);

        let probed = vhdx(&fake_system(fs, runner), &wsl2("ubuntu-24.04"));

        assert!(matches!(probed, Probed::Ok(_)), "{probed:?}");
    }

    #[test]
    fn unknown_distro_is_unavailable_without_converting_paths() {
        let runner = FakeRunner::new().with_stdout(&query_key(), LXSS);

        let probed = vhdx(&fake_system(FakeFs::new(), runner.clone()), &wsl2("Debian"));

        let Probed::Unavailable { reason } = probed else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains("Debian"), "{reason}");
        assert_eq!(runner.calls(), vec![query_key()]);
    }

    #[test]
    fn not_wsl2_calls_no_windows_command() {
        let runner = FakeRunner::new();
        let env = WslEnv {
            is_wsl2: false,
            ..wsl2("Ubuntu-24.04")
        };

        let probed = vhdx(&fake_system(FakeFs::new(), runner.clone()), &env);

        assert!(matches!(probed, Probed::Unavailable { .. }));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn disabled_interop_calls_no_windows_command() {
        let runner = FakeRunner::new();
        let env = WslEnv {
            interop_enabled: false,
            ..wsl2("Ubuntu-24.04")
        };

        let probed = vhdx(&fake_system(FakeFs::new(), runner.clone()), &env);

        assert!(matches!(probed, Probed::Unavailable { .. }));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn missing_distro_name_calls_no_windows_command() {
        let runner = FakeRunner::new();
        let env = WslEnv {
            distro_name: None,
            ..wsl2("Ubuntu-24.04")
        };

        let probed = vhdx(&fake_system(FakeFs::new(), runner.clone()), &env);

        assert!(matches!(probed, Probed::Unavailable { .. }));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn entries_with_null_fields_do_not_hide_the_current_distro() {
        // A half-installed or broken registration can lack DistributionName/BasePath.
        let json = format!(
            r#"[{{"Name":null,"Base":null}},{{"Name":"broken","Base":null}},{}]"#,
            LXSS_SINGLE.trim()
        );
        let runner = FakeRunner::new()
            .with_stdout(&query_key(), &json)
            .with_stdout(&wslpath_key(UBUNTU_VHDX_WIN), UBUNTU_VHDX_WSL);
        let fs = FakeFs::new().with_len(UBUNTU_VHDX_WSL, GIB);

        let probed = vhdx(&fake_system(fs, runner), &wsl2("Ubuntu-24.04"));

        assert!(matches!(probed, Probed::Ok(_)), "{probed:?}");
    }

    /// With no distribution registered, the query prints nothing (or an
    /// empty list): unavailable, and no path is converted.
    #[test]
    fn empty_registry_output_is_unavailable_without_converting_paths() {
        for output in ["", "\r\n", "[]", "null"] {
            let runner = FakeRunner::new().with_stdout(&query_key(), output);

            let probed = vhdx(
                &fake_system(FakeFs::new(), runner.clone()),
                &wsl2("Ubuntu-24.04"),
            );

            assert!(
                matches!(probed, Probed::Unavailable { .. }),
                "{output:?}: {probed:?}"
            );
            assert_eq!(runner.calls(), vec![query_key()], "{output:?}");
        }
    }

    /// `scripts/interop_latency.py` measures the very commands probe runs.
    #[test]
    fn the_latency_script_runs_the_same_windows_commands() {
        let script = include_str!("../../../scripts/interop_latency.py");
        let profile = crate::windows::PROFILE_QUERY
            .iter()
            .map(|a| format!("\"{a}\""))
            .collect::<Vec<_>>()
            .join(", ");

        assert!(script.contains(&format!("[{profile}]")), "{profile}");
        assert!(script.contains(LXSS_QUERY), "the Lxss query differs");
    }

    #[test]
    fn malformed_json_is_unavailable() {
        let runner = FakeRunner::new().with_stdout(&query_key(), "[{\"Name\": ");

        let probed = vhdx(&fake_system(FakeFs::new(), runner), &wsl2("Ubuntu-24.04"));

        assert!(matches!(probed, Probed::Unavailable { .. }));
    }

    #[test]
    fn powershell_timeout_is_unavailable_with_reason() {
        let runner = FakeRunner::new().with_timeout(&query_key());

        let Probed::Unavailable { reason } =
            vhdx(&fake_system(FakeFs::new(), runner), &wsl2("Ubuntu-24.04"))
        else {
            panic!("expected Unavailable");
        };
        assert!(reason.contains("timeout"), "{reason}");
    }

    #[test]
    #[ignore = "calls the real powershell.exe and reads the real vhdx size"]
    fn real_system_vhdx() {
        let sys = System::real();
        let env = crate::env::wsl_env(&sys);

        let started = std::time::Instant::now();
        let probed = vhdx(&sys, &env);
        eprintln!("vhdx() took {:?}: {probed:?}", started.elapsed());

        let Probed::Ok(info) = probed else {
            panic!("expected Ok, got {probed:?}");
        };
        assert!(info.path.ends_with("ext4.vhdx"));
        assert!(info.file_size > GIB);
    }
}
