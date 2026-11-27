use std::path::Path;

use crate::sys::System;

const OSRELEASE: &str = "/proc/sys/kernel/osrelease";
const INTEROP_FILES: [&str; 2] = [
    "/proc/sys/fs/binfmt_misc/WSLInterop",
    "/proc/sys/fs/binfmt_misc/WSLInterop-late",
];

/// What kind of environment we are running in.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WslEnv {
    pub is_wsl2: bool,
    /// Windows executables (`*.exe`) can be launched from Linux.
    pub interop_enabled: bool,
    /// `WSL_DISTRO_NAME`, if set.
    pub distro_name: Option<String>,
    /// Contents of `/proc/sys/kernel/osrelease` (empty if unreadable).
    pub kernel_release: String,
}

/// Detects WSL2, interop, and the current distribution. Never fails: anything
/// unreadable counts as "not available".
pub fn wsl_env(sys: &System) -> WslEnv {
    let kernel_release = sys
        .fs
        .read_to_string(Path::new(OSRELEASE))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    // WSL2 kernels end in `-microsoft-standard-WSL2`; WSL1 reports `-Microsoft`.
    let is_wsl2 = kernel_release.to_ascii_lowercase().contains("wsl2");
    let interop_enabled = INTEROP_FILES.iter().any(|file| {
        sys.fs
            .read_to_string(Path::new(file))
            .is_ok_and(|s| s.lines().next() == Some("enabled"))
    });

    WslEnv {
        is_wsl2,
        interop_enabled,
        distro_name: sys.env.var("WSL_DISTRO_NAME").filter(|s| !s.is_empty()),
        kernel_release,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeEnv, FakeFs};

    #[test]
    fn detects_wsl2_with_interop_and_distro() {
        let sys = FakeFs::new()
            .with_file(OSRELEASE, "6.18.33.2-microsoft-standard-WSL2\n")
            .with_file(INTEROP_FILES[0], "enabled\ninterpreter /init\n")
            .into_system()
            .with_env(FakeEnv::new().with_var("WSL_DISTRO_NAME", "Ubuntu-24.04"));

        let env = wsl_env(&sys);

        assert_eq!(
            env,
            WslEnv {
                is_wsl2: true,
                interop_enabled: true,
                distro_name: Some("Ubuntu-24.04".into()),
                kernel_release: "6.18.33.2-microsoft-standard-WSL2".into(),
            }
        );
    }

    #[test]
    fn empty_distro_name_counts_as_unset() {
        let sys = FakeFs::new()
            .with_file(OSRELEASE, "6.18.33.2-microsoft-standard-WSL2\n")
            .into_system()
            .with_env(FakeEnv::new().with_var("WSL_DISTRO_NAME", ""));

        assert_eq!(wsl_env(&sys).distro_name, None);
    }

    #[test]
    fn wsl1_kernel_is_not_wsl2() {
        let sys = FakeFs::new()
            .with_file(OSRELEASE, "4.4.0-19041-Microsoft\n")
            .into_system();

        assert!(!wsl_env(&sys).is_wsl2);
    }

    #[test]
    fn plain_linux_is_not_wsl2() {
        let sys = FakeFs::new()
            .with_file(OSRELEASE, "6.8.0-45-generic\n")
            .into_system();

        assert!(!wsl_env(&sys).is_wsl2);
    }

    #[test]
    fn disabled_interop_is_reported() {
        let sys = FakeFs::new()
            .with_file(OSRELEASE, "6.18.33.2-microsoft-standard-WSL2\n")
            .with_file(INTEROP_FILES[0], "disabled\ninterpreter /init\n")
            .into_system();

        assert!(!wsl_env(&sys).interop_enabled);
    }

    #[test]
    fn late_interop_file_counts_as_enabled() {
        let sys = FakeFs::new()
            .with_file(OSRELEASE, "6.18.33.2-microsoft-standard-WSL2\n")
            .with_file(INTEROP_FILES[1], "enabled\n")
            .into_system();

        assert!(wsl_env(&sys).interop_enabled);
    }

    #[test]
    fn unreadable_osrelease_is_not_wsl2() {
        let env = wsl_env(&FakeFs::new().into_system());

        assert!(!env.is_wsl2);
        assert!(!env.interop_enabled);
        assert_eq!(env.kernel_release, "");
    }

    #[test]
    #[ignore = "reads the real /proc and environment"]
    fn real_system_is_wsl2() {
        let env = wsl_env(&System::real());

        assert!(env.is_wsl2, "{env:?}");
        assert!(env.interop_enabled);
        assert!(env.distro_name.is_some());
    }
}
