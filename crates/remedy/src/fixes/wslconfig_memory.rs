//! `wslconfig-memory`: edit `.wslconfig` from inside WSL (applied by the user's `wsl --shutdown`).

use std::io;

use probe::{Probed, StaticSnapshot, System, WslConfig};

use crate::plan::{FixOptions, Plan, Refusal, Step, finding};
use crate::wslconfig_edit::set_value;

/// The largest `--memory`, in MB: 1TB.
const MAX_MB: u64 = 1024 * 1024;

/// Validates `--memory`: a positive integer followed by `MB` or `GB` (any case),
/// from 1MB to 1TB. Returns it with the unit upper-cased, as WSL's docs write it.
pub(crate) fn parse_memory(value: &str) -> Result<String, Refusal> {
    let invalid = || {
        Refusal::InvalidValue(format!(
            "--memory {value} (expected e.g. 8GB or 512MB, from 1MB to 1024GB)"
        ))
    };
    let upper = value.to_ascii_uppercase();
    let (number, unit) = upper
        .strip_suffix("GB")
        .map(|n| (n, "GB"))
        .or_else(|| upper.strip_suffix("MB").map(|n| (n, "MB")))
        .ok_or_else(invalid)?;
    let digits_only = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    if !digits_only || number.starts_with('0') {
        return Err(invalid()); // also rejects 0 and leading zeros
    }
    let per_unit = if unit == "GB" { 1024 } else { 1 };
    let mb = number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(per_unit));
    if !mb.is_some_and(|mb| mb <= MAX_MB) {
        return Err(invalid());
    }
    Ok(format!("{number}{unit}"))
}

/// The `[wsl2] memory` value in `.wslconfig` as the file is now (read again,
/// read-only), for telling the user which limit is in place. `None` if the
/// file, the profile or the value is not there.
pub(crate) fn current_memory(snapshot: &StaticSnapshot, sys: &System) -> Option<String> {
    let Probed::Ok(profile) = &snapshot.windows_profile else {
        return None;
    };
    let text = sys.fs.read_to_string(&profile.join(".wslconfig")).ok()?;
    WslConfig::parse(&text)
        .get("wsl2", "memory")
        .map(str::to_owned)
}

/// The largest `.wslconfig` (before or after) accepted back from the journal.
/// Real files are a few hundred bytes.
const MAX_RECORDED: usize = 64 * 1024;

/// Whether a recorded edit (from the journal, not trusted) is one this fix
/// makes: `after` must be `before` (empty if the fix created the file) with
/// only the fix's edits applied, in the same way [`plan`] applies them —
/// `[experimental] autoMemoryReclaim=gradual` and a valid `[wsl2] memory`.
pub(crate) fn check_recorded_edit(before: Option<&str>, after: &str) -> Result<(), String> {
    let old = before.unwrap_or_default();
    if old.len() > MAX_RECORDED || after.len() > MAX_RECORDED {
        return Err(format!(
            "its .wslconfig contents are larger than {} KiB",
            MAX_RECORDED / 1024
        ));
    }
    // A real file holds no control characters but tabs and line ends. A lone
    // CR inside a value would let a line hide in the one the fix replaces
    // (and come back on undo); refuse any such character outright.
    if let Some(c) = [old, after].into_iter().find_map(stray_control) {
        return Err(format!(
            "its .wslconfig contents hold the control character U+{:04X}",
            u32::from(c)
        ));
    }
    let (was, now) = (WslConfig::parse(old), WslConfig::parse(after));
    let mut expected = old.to_owned();
    let reclaim = now.get("experimental", "autoMemoryReclaim");
    if reclaim != was.get("experimental", "autoMemoryReclaim") {
        if reclaim != Some("gradual") {
            return Err(format!("it sets autoMemoryReclaim to {reclaim:?}"));
        }
        expected = set_value(&expected, "experimental", "autoMemoryReclaim", "gradual");
    }
    let memory = now.get("wsl2", "memory");
    let valid = memory.filter(|m| parse_memory(m).as_deref() == Ok(*m));
    if memory != was.get("wsl2", "memory") {
        let Some(memory) = valid else {
            return Err(format!("it sets memory to {memory:?}"));
        };
        expected = set_value(&expected, "wsl2", "memory", memory);
    } else if let Some(memory) = valid {
        // `--memory` with the value already there still rewrites the line,
        // which drops trailing blanks.
        let rewritten = set_value(&expected, "wsl2", "memory", memory);
        if rewritten == after {
            expected = rewritten;
        }
    }
    if expected != after {
        return Err("its new .wslconfig contents are not what the fix writes".into());
    }
    // Undo writes the replaced lines back. WSL joins a line ending in `\`
    // with the next one, so such a line would swallow the user's next line.
    if let Some(line) = replaced_lines(old, after).find(|line| !plain_value(line)) {
        return Err(format!(
            "the line it replaces, {line:?}, is not a plain key=value line"
        ));
    }
    Ok(())
}

/// The lines of `before` (without their line ends) that `after` no longer has.
fn replaced_lines<'a>(before: &'a str, after: &'a str) -> impl Iterator<Item = &'a str> {
    let content = |line: &'a str| line.trim_end_matches(['\r', '\n']);
    let kept: Vec<&str> = after.split_inclusive('\n').map(content).collect();
    before
        .split_inclusive('\n')
        .map(content)
        .filter(move |line| !kept.contains(line))
}

/// Whether `line` is `key=value` with a value of letters, digits, dots and
/// blanks only: nothing WSL reads as a continuation, a quote or a comment.
fn plain_value(line: &str) -> bool {
    line.split_once('=').is_some_and(|(_, value)| {
        value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ' ' | '\t'))
    })
}

/// The first control character in `text` other than a tab, an LF, or a CR
/// directly before an LF.
fn stray_control(text: &str) -> Option<char> {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let line_end = c == '\n' || (c == '\r' && chars.peek() == Some(&'\n'));
        if c.is_control() && c != '\t' && !line_end {
            return Some(c);
        }
    }
    None
}

/// Plans the edit for a `reclaim-disabled` or `no-memory-limit` finding. The
/// file is read again and judged again: the edit replaces exactly what is there
/// now, and a value the user set since the check is never overwritten.
pub(crate) fn plan(
    snapshot: &StaticSnapshot,
    sys: &System,
    options: &FixOptions,
) -> Result<Plan, Refusal> {
    let memory = options.memory.as_deref().map(parse_memory).transpose()?;
    let Probed::Ok(profile) = &snapshot.windows_profile else {
        return Err(Refusal::Unknown(
            "the Windows profile directory is unavailable".into(),
        ));
    };
    let path = profile.join(".wslconfig");
    // Re-read the file (read-only): the plan records exactly what it will replace.
    let before = match sys.fs.read_to_string(&path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => {
            return Err(Refusal::Unknown(format!(
                "cannot read {}: {err}",
                path.display()
            )));
        }
    };
    let now = StaticSnapshot {
        wslconfig: Probed::Ok(before.as_deref().map(WslConfig::parse)),
        ..snapshot.clone()
    };
    let outcome = finding("wslconfig-memory", &now).map(|f| f.outcome);
    let outcome = match outcome {
        Some(outcome @ ("reclaim-disabled" | "no-memory-limit")) => outcome,
        _ => return Err(Refusal::NothingToFix),
    };
    if outcome == "no-memory-limit" && memory.is_none() {
        return Err(Refusal::NeedsValue("memory"));
    }
    let mut after = before.clone().unwrap_or_default();
    if outcome == "reclaim-disabled" {
        after = set_value(&after, "experimental", "autoMemoryReclaim", "gradual");
    }
    if let Some(memory) = &memory {
        after = set_value(&after, "wsl2", "memory", memory);
    }
    if before.as_deref() == Some(after.as_str()) {
        return Err(Refusal::NothingToFix);
    }
    // Every edit made must be one undo accepts back from the journal.
    check_recorded_edit(before.as_deref(), &after).map_err(|err| {
        Refusal::NotSupported(format!(
            "{} cannot be changed safely, since undo would refuse this edit: {err}",
            path.display()
        ))
    })?;
    Ok(Plan {
        check_id: "wslconfig-memory",
        steps: vec![Step::EditFile {
            path,
            before,
            after,
        }],
        needs_sudo: false,
        needs_wsl_restart: true,
        undoable: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::apply;
    use crate::journal::Journal;
    use crate::testing::{ExecCall, FakeExecutor};
    use crate::undo::{plan_undo, undo};
    use probe::testing::{FakeFs, FakeRunner, fake_system};
    use probe::{DiskUsage, GitSettings, MemInfo, VhdxInfo, WorkLocation, WslConfig, WslEnv};
    use std::path::PathBuf;

    const GIB: u64 = 1 << 30;
    const PATH: &str = "/mnt/c/Users/user/.wslconfig";
    const DISABLED: &str =
        "[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=disabled\r\n";
    const NO_LIMIT: &str = "[wsl2]\r\nswap=8GB\r\n";

    fn snapshot(wslconfig: Option<&str>) -> StaticSnapshot {
        StaticSnapshot {
            interop: Default::default(),
            env: WslEnv {
                is_wsl2: true,
                interop_enabled: true,
                distro_name: Some("Ubuntu-24.04".into()),
                kernel_release: "6.18.33.2-microsoft-standard-WSL2".into(),
            },
            memory: Probed::Ok(MemInfo {
                total: 12 * GIB,
                available: 8 * GIB,
                free: 6 * GIB,
                cached: GIB,
                buffers: 0,
                swap_total: 0,
                swap_free: 0,
                sreclaimable: 0,
            }),
            root_disk: Probed::Ok(DiskUsage {
                total: 1000 * GIB,
                used: 100 * GIB,
                available: 850 * GIB,
            }),
            windows_profile: Probed::Ok("/mnt/c/Users/user".into()),
            wslconfig: Probed::Ok(wslconfig.map(WslConfig::parse)),
            vhdx: Probed::Ok(VhdxInfo {
                path: "/mnt/c/x/ext4.vhdx".into(),
                file_size: 110 * GIB,
            }),
            git: Probed::Ok(GitSettings {
                autocrlf: None,
                eol: None,
                origin: None,
            }),
            work_location: WorkLocation {
                cwd: "/home/user/proj".into(),
                git_root: None,
                on_windows_mount: false,
            },
        }
    }

    /// A system whose `.wslconfig` currently holds `contents` (`None`: no file).
    fn sys(contents: Option<&str>) -> System {
        let fs = match contents {
            Some(c) => FakeFs::new().with_file(PATH, c),
            None => FakeFs::new(),
        };
        let runner = FakeRunner::new().with_windows_profile(r"C:\Users\user", "/mnt/c/Users/user");
        fake_system(fs.with_dir("/mnt/c/Users/user"), runner)
    }

    fn with_memory(memory: &str) -> FixOptions {
        FixOptions {
            memory: Some(memory.into()),
        }
    }

    fn edit(plan: &Plan) -> (&PathBuf, Option<&str>, &str) {
        let [
            Step::EditFile {
                path,
                before,
                after,
            },
        ] = plan.steps.as_slice()
        else {
            panic!("expected one EditFile step: {plan:?}");
        };
        (path, before.as_deref(), after.as_str())
    }

    /// Every edit this fix makes, recorded by `apply`, is accepted back from
    /// the journal by `plan_undo` (its content check rebuilds the same edit).
    #[test]
    fn every_edit_the_fix_writes_is_accepted_back_from_the_journal() {
        let bom_lf = "\u{feff}[experimental]\nautoMemoryReclaim=disabled\n";
        // The same value again on a line with trailing blanks: the fix
        // rewrites the line (dropping them) although the value stays.
        let trailing = "[wsl2]\r\nmemory=8GB \r\n[experimental]\r\nautoMemoryReclaim=disabled\r\n";
        let tab = "[wsl2]\nmemory = 8GB\t\n[experimental]\nautoMemoryReclaim=disabled\n";
        let cases: [(Option<&str>, FixOptions); 8] = [
            (Some(DISABLED), FixOptions::default()),
            (Some(DISABLED), with_memory("4gb")),
            (Some(NO_LIMIT), with_memory("8GB")),
            (None, with_memory("512mb")),
            (Some(bom_lf), FixOptions::default()),
            (Some("[wsl2]\nswap=1GB\n"), with_memory("2GB")),
            (Some(trailing), with_memory("8GB")),
            (Some(tab), with_memory("8gb")),
        ];
        for (contents, options) in cases {
            let tmp = tempfile::tempdir().unwrap();
            let journal = Journal::open(tmp.path()).unwrap();
            let p = plan(&snapshot(contents), &sys(contents), &options).unwrap();
            apply(&p, &sys(contents), &FakeExecutor::new(), &journal).unwrap();
            let (_, _, after) = edit(&p);

            let undo_plan = plan_undo(&journal, &sys(Some(after)));

            assert!(undo_plan.is_ok(), "{contents:?} {options:?}: {undo_plan:?}");
        }
    }

    /// Tabs, LF and CRLF line ends are what real files hold; anything else
    /// (a lone CR, ESC, NUL) is refused, so no line can hide inside another.
    #[test]
    fn only_tabs_and_line_ends_pass_as_control_characters() {
        let edit = |before: &str| {
            let after = set_value(before, "wsl2", "memory", "4GB");
            check_recorded_edit(Some(before), &after)
        };

        for ok in [
            "[wsl2]\r\nmemory=8GB\r\n",
            "[wsl2]\nmemory=8GB\n",
            "[wsl2]\n\tmemory=8GB\n",
        ] {
            assert!(edit(ok).is_ok(), "{ok:?}");
        }
        for bad in [
            "[wsl2]\r\nmemory=1GB\rkernel=C:\\k\r\n",
            "[wsl2]\nmemory=8GB\r",
            "[wsl2]\nmemory=8GB\x1b\n",
            "[wsl2]\nmemory=8GB\u{85}\n",
        ] {
            let err = edit(bad).unwrap_err();
            assert!(err.contains("control character"), "{bad:?}: {err}");
        }
    }

    /// WSL joins a line ending in `\` (before an LF) with the next one. A
    /// recorded line the fix replaces must not do that, or undo would bring
    /// it back and swallow the user's next line.
    #[test]
    fn a_replaced_line_must_not_run_on_into_the_next() {
        for before in [
            "[wsl2]\nmemory=1GB\\\n[experimental]\nnetworkingMode=mirrored\n",
            "[experimental]\nautoMemoryReclaim=x\\\n[wsl2]\nkernel=C:\\\\k\n",
            "[wsl2]\nmemory=\"1GB\n[experimental]\nnetworkingMode=mirrored\n",
        ] {
            let after = set_value(before, "wsl2", "memory", "4GB");
            let after = set_value(&after, "experimental", "autoMemoryReclaim", "gradual");

            let err = check_recorded_edit(Some(before), &after).unwrap_err();

            assert!(err.contains("replaces"), "{before:?}: {err}");
        }
    }

    /// 64 KiB is the most accepted back, on either side.
    #[test]
    fn recorded_contents_of_exactly_64_kib_are_accepted() {
        let sized = |len: usize, value: &str| {
            let head = format!("[wsl2]\nmemory={value}\n#");
            format!("{head}{}\n", "x".repeat(len - head.len() - 1))
        };
        let limit = 64 * 1024;

        assert_eq!(
            check_recorded_edit(Some(&sized(limit, "8GB")), &sized(limit, "4GB")),
            Ok(())
        );
        for (before, after) in [
            (sized(limit + 1, "8GB"), sized(limit + 1, "4GB")),
            (sized(limit, "8GB"), sized(limit + 1, "64GB")),
        ] {
            let err = check_recorded_edit(Some(&before), &after).unwrap_err();
            assert!(err.contains("64 KiB"), "{err}");
        }
    }

    /// A file undo would refuse is never edited: the fix checks its own edit
    /// the way undo will.
    #[test]
    fn the_fix_refuses_an_edit_it_could_not_undo() {
        let big = format!("{DISABLED}#{}\r\n", "x".repeat(64 * 1024));
        for contents in [
            "[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=disabled\x0c\r\n",
            "[wsl2]\nmemory=1GB\\\n[experimental]\nautoMemoryReclaim=disabled\n",
            big.as_str(),
        ] {
            let r = plan(
                &snapshot(Some(contents)),
                &sys(Some(contents)),
                &with_memory("4GB"),
            );

            assert!(
                matches!(&r, Err(Refusal::NotSupported(reason)) if reason.contains("undo")),
                "{contents:.60?}: {r:?}"
            );
        }
    }

    #[test]
    fn memory_values_are_validated_and_normalised() {
        assert_eq!(parse_memory("8GB"), Ok("8GB".into()));
        assert_eq!(parse_memory("8gb"), Ok("8GB".into()));
        assert_eq!(parse_memory("512Mb"), Ok("512MB".into()));
        for bad in [
            "", "8", "GB", "0GB", "8 GB", "8.5GB", "-1GB", "8TB", "8GB;rm", "08GB",
        ] {
            assert!(
                matches!(parse_memory(bad), Err(Refusal::InvalidValue(_))),
                "{bad:?}"
            );
        }
    }

    /// 1MB to 1TB: below is no memory, above is a typo.
    #[test]
    fn memory_values_are_between_1mb_and_1tb() {
        for ok in ["1MB", "1048576MB", "1024GB", "1GB"] {
            assert!(parse_memory(ok).is_ok(), "{ok}");
        }
        for bad in [
            "1048577MB",
            "1025GB",
            "99999999999999999999GB",
            "184467440737095516160MB",
        ] {
            let err = parse_memory(bad).unwrap_err();
            assert!(matches!(err, Refusal::InvalidValue(_)), "{bad}");
            assert!(format!("{err:?}").contains("1024GB"), "{bad}: {err:?}");
        }
    }

    #[test]
    fn disabled_reclaim_plans_setting_gradual() {
        let p = plan(
            &snapshot(Some(DISABLED)),
            &sys(Some(DISABLED)),
            &FixOptions::default(),
        )
        .unwrap();

        let (path, before, after) = edit(&p);
        assert_eq!(path, &PathBuf::from(PATH));
        assert_eq!(before, Some(DISABLED));
        assert_eq!(
            after,
            "[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=gradual\r\n"
        );
        assert!(p.needs_wsl_restart && p.undoable && !p.needs_sudo);
    }

    #[test]
    fn a_memory_limit_is_set_only_with_an_explicit_value() {
        let snap = snapshot(Some(NO_LIMIT));

        let without = plan(&snap, &sys(Some(NO_LIMIT)), &FixOptions::default());
        let with = plan(&snap, &sys(Some(NO_LIMIT)), &with_memory("6gb")).unwrap();

        assert_eq!(without, Err(Refusal::NeedsValue("memory")));
        assert_eq!(edit(&with).2, "[wsl2]\r\nswap=8GB\r\nmemory=6GB\r\n");
    }

    /// The check ran on an older read; the user set a limit since. The value
    /// they just wrote must not be replaced.
    #[test]
    fn a_memory_limit_set_since_the_check_is_not_overwritten() {
        let now = "[wsl2]\r\nswap=8GB\r\nmemory=4GB\r\n";

        let r = plan(
            &snapshot(Some(NO_LIMIT)),
            &sys(Some(now)),
            &with_memory("16GB"),
        );

        assert_eq!(r, Err(Refusal::NothingToFix));
    }

    /// Reclaim was turned on since the check; what is left is the missing
    /// limit, which needs a value.
    #[test]
    fn the_plan_follows_the_file_as_read_now() {
        let now = "[experimental]\r\nautoMemoryReclaim=gradual\r\n";

        let r = plan(
            &snapshot(Some(DISABLED)),
            &sys(Some(now)),
            &FixOptions::default(),
        );

        assert_eq!(r, Err(Refusal::NeedsValue("memory")));
    }

    #[test]
    fn an_invalid_memory_value_is_refused() {
        let r = plan(
            &snapshot(Some(NO_LIMIT)),
            &sys(Some(NO_LIMIT)),
            &with_memory("lots"),
        );

        assert!(matches!(r, Err(Refusal::InvalidValue(_))), "{r:?}");
    }

    #[test]
    fn with_reclaim_disabled_a_memory_value_is_applied_in_the_same_edit() {
        let p = plan(
            &snapshot(Some(DISABLED)),
            &sys(Some(DISABLED)),
            &with_memory("4GB"),
        )
        .unwrap();

        let after = WslConfig::parse(edit(&p).2);
        assert_eq!(
            after.get("experimental", "autoMemoryReclaim"),
            Some("gradual")
        );
        assert_eq!(after.get("wsl2", "memory"), Some("4GB"));
    }

    #[test]
    fn a_missing_file_is_planned_as_a_new_crlf_file() {
        let p = plan(&snapshot(None), &sys(None), &with_memory("8GB")).unwrap();

        let (_, before, after) = edit(&p);
        assert_eq!(before, None);
        assert_eq!(after, "[wsl2]\r\nmemory=8GB\r\n");
    }

    #[test]
    fn apply_then_undo_restores_the_file_byte_for_byte() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let p = plan(
            &snapshot(Some(DISABLED)),
            &sys(Some(DISABLED)),
            &FixOptions::default(),
        )
        .unwrap();
        let after = edit(&p).2.to_owned();

        let exec = FakeExecutor::new();
        apply(&p, &sys(Some(DISABLED)), &exec, &journal).unwrap();
        assert_eq!(
            exec.calls(),
            vec![ExecCall::Write {
                path: PATH.into(),
                contents: after.clone()
            }]
        );

        let exec = FakeExecutor::new();
        undo(
            &plan_undo(&journal, &sys(None)).unwrap(),
            &sys(Some(&after)),
            &exec,
            &journal,
        )
        .unwrap();
        assert_eq!(
            exec.calls(),
            vec![ExecCall::Write {
                path: PATH.into(),
                contents: DISABLED.into()
            }]
        );
    }

    #[test]
    fn undoing_a_created_file_removes_it() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let p = plan(&snapshot(None), &sys(None), &with_memory("8GB")).unwrap();
        let after = edit(&p).2.to_owned();
        apply(&p, &sys(None), &FakeExecutor::new(), &journal).unwrap();

        let exec = FakeExecutor::new();
        undo(
            &plan_undo(&journal, &sys(None)).unwrap(),
            &sys(Some(&after)),
            &exec,
            &journal,
        )
        .unwrap();

        assert_eq!(exec.calls(), vec![ExecCall::Remove { path: PATH.into() }]);
    }

    #[test]
    fn a_file_changed_before_apply_or_before_undo_is_not_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let p = plan(
            &snapshot(Some(DISABLED)),
            &sys(Some(DISABLED)),
            &FixOptions::default(),
        )
        .unwrap();
        let edited_by_user = "[wsl2]\r\nmemory=2GB\r\n";

        let exec = FakeExecutor::new();
        let err = apply(&p, &sys(Some(edited_by_user)), &exec, &journal).unwrap_err();
        assert!(matches!(err, crate::RemedyError::Changed { .. }), "{err}");
        assert!(exec.calls().is_empty());

        apply(&p, &sys(Some(DISABLED)), &FakeExecutor::new(), &journal).unwrap();
        let exec = FakeExecutor::new();
        let err = undo(
            &plan_undo(&journal, &sys(None)).unwrap(),
            &sys(Some(edited_by_user)),
            &exec,
            &journal,
        )
        .unwrap_err();
        assert!(matches!(err, crate::RemedyError::Changed { .. }), "{err}");
        assert!(exec.calls().is_empty());
    }

    #[test]
    fn an_unreadable_file_is_unknown() {
        let unreadable = fake_system(
            FakeFs::new().with_error(PATH, io::ErrorKind::PermissionDenied),
            FakeRunner::new(),
        );

        let r = plan(
            &snapshot(Some(DISABLED)),
            &unreadable,
            &FixOptions::default(),
        );

        assert!(matches!(r, Err(Refusal::Unknown(_))), "{r:?}");
    }
}
