//! Real-system check: atomic writes on the Windows drive (drvfs), where
//! `.wslconfig` lives. Ignored by default; run with
//! `cargo test -p wsl-doctor-remedy --test drvfs -- --ignored`.
//!
//! Works only inside a fresh folder under the Windows %TEMP% and removes it
//! afterwards. It never touches `.wslconfig`.

use std::path::Path;

use remedy::{Executor, RealExecutor};

fn entries(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut names = std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

#[test]
#[ignore = "writes to the Windows drive; run by hand"]
fn atomic_write_replace_and_remove_work_on_drvfs() {
    let profile = match probe::windows_profile(&probe::System::real()) {
        probe::Probed::Ok(p) => p,
        probe::Probed::Unavailable { reason } => panic!("Windows profile unavailable: {reason}"),
    };
    let temp = profile.join("AppData/Local/Temp");
    assert!(
        temp.starts_with("/mnt/"),
        "expected a drvfs path: {}",
        temp.display()
    );
    let dir = tempfile::Builder::new()
        .prefix("wsl-doctor-drvfs-")
        .tempdir_in(&temp)
        .unwrap();
    let path = dir.path().join(".wslconfig");
    let first = "\u{feff}[wsl2]\r\nmemory=8GB\r\n";
    let second = "\u{feff}[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=gradual\r\n";

    RealExecutor.write_file_atomic(&path, first).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), first.as_bytes());
    RealExecutor.write_file_atomic(&path, second).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), second.as_bytes());
    assert_eq!(
        entries(dir.path()).unwrap(),
        vec![".wslconfig"],
        "no temporary file is left"
    );
    RealExecutor.remove_file(&path).unwrap();
    assert!(entries(dir.path()).unwrap().is_empty());

    let dir_path = dir.path().to_owned();
    dir.close().unwrap();
    assert!(!dir_path.exists());
    eprintln!("checked in {}", dir_path.display());
}
