//! The `fix` and `undo` command flows, with input, output and the system
//! injected so every path (confirm, decline, no terminal, dry run) is testable.

use std::io::{self, BufRead, Write};
use std::path::Path;

use doctor::Severity;
use doctor::render::{Lang, escape_control};
use probe::{StaticSnapshot, System};

use crate::apply::apply;
use crate::error::RemedyError;
use crate::exec::Executor;
use crate::journal::{EventKind, Journal};
use crate::plan::{FixOptions, Refusal, finding, plan};
use crate::render::{after_apply_note, render_plan, render_undo_plan};
use crate::resolve::{plan_resolve, resolve};
use crate::undo::{Undone, plan_undo, undo};

/// Where the flow talks to the user.
pub struct Terminal<'a> {
    pub out: &'a mut dyn Write,
    pub input: &'a mut dyn BufRead,
    /// stdin and stdout are both terminals (the user sees the preview and
    /// types the answer); otherwise nothing is changed.
    pub interactive: bool,
    pub lang: Lang,
    /// Drops input typed before a question was shown; called right before
    /// each answer is read (the binary: `tcflush` on the terminal).
    pub flush_input: &'a mut dyn FnMut(),
}

/// `wsl-doctor fix <check_id> [--dry-run] [--memory …]`.
pub struct FixRequest<'a> {
    pub check_id: &'a str,
    pub options: FixOptions,
    pub dry_run: bool,
}

/// Exit codes: 0 done / nothing to do / dry run, 1 declined, 2 failed or refused.
pub const EXIT_OK: i32 = 0;
pub const EXIT_DECLINED: i32 = 1;
pub const EXIT_FAILED: i32 = 2;

/// `y` or `yes`, ignoring case and surrounding space. Anything else is no.
pub fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Plans, previews, confirms, applies and re-checks one fix.
/// `recheck` collects a fresh snapshot after the change.
pub fn run_fix(
    req: &FixRequest<'_>,
    snapshot: &StaticSnapshot,
    sys: &System,
    exec: &dyn Executor,
    journal_dir: &Path,
    recheck: &dyn Fn() -> StaticSnapshot,
    term: &mut Terminal<'_>,
) -> i32 {
    fix_flow(req, snapshot, sys, exec, journal_dir, recheck, term).unwrap_or(EXIT_FAILED)
}

/// Previews, confirms and undoes the most recent undoable fix.
pub fn run_undo(
    dry_run: bool,
    sys: &System,
    exec: &dyn Executor,
    journal_dir: &Path,
    term: &mut Terminal<'_>,
) -> i32 {
    undo_flow(dry_run, sys, exec, journal_dir, term).unwrap_or(EXIT_FAILED)
}

/// Picks the English or Korean text.
fn t<'a>(lang: Lang, en: &'a str, ko: &'a str) -> &'a str {
    match lang {
        Lang::En => en,
        Lang::Ko => ko,
    }
}

/// Asks `prompt` and reads one line. Only an interactive terminal may answer,
/// and only with what is typed once the question shows: anything typed before
/// is dropped first.
fn confirm(term: &mut Terminal<'_>, prompt: &str) -> io::Result<bool> {
    write!(term.out, "{prompt}")?;
    term.out.flush()?;
    (term.flush_input)();
    let mut answer = String::new();
    term.input.read_line(&mut answer)?;
    Ok(is_yes(&answer))
}

fn fix_flow(
    req: &FixRequest<'_>,
    snapshot: &StaticSnapshot,
    sys: &System,
    exec: &dyn Executor,
    journal_dir: &Path,
    recheck: &dyn Fn() -> StaticSnapshot,
    term: &mut Terminal<'_>,
) -> io::Result<i32> {
    if let Some(code) = interrupted(req.dry_run, sys, journal_dir, term)? {
        return Ok(code);
    }
    let lang = term.lang;
    let id = req.check_id;
    let plan = match plan(id, snapshot, sys, &req.options) {
        Ok(plan) => plan,
        Err(refusal) => {
            // `id` comes from argv: escape it. It is only known-good after a plan.
            let code = refused(term, &escape_control(id), &refusal)?;
            if let (Refusal::NothingToFix, Some(memory)) = (&refusal, &req.options.memory) {
                memory_not_applied(term, memory, snapshot, sys)?;
            }
            return Ok(code);
        }
    };
    write!(term.out, "{}", render_plan(&plan, lang))?;
    if req.dry_run {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Dry run: nothing was changed.",
                "미리보기만 했습니다: 아무것도 바꾸지 않았습니다."
            )
        )?;
        return Ok(EXIT_OK);
    }
    if !term.interactive {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Not changing anything: confirmation needs a terminal (use --dry-run to preview).",
                "아무것도 바꾸지 않았습니다: 확인을 받으려면 터미널이 필요합니다(미리보기는 --dry-run)."
            )
        )?;
        return Ok(EXIT_FAILED);
    }
    if !confirm(term, t(lang, "Apply? [y/N] ", "적용할까요? [y/N] "))? {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Cancelled: nothing was changed.",
                "취소했습니다: 아무것도 바꾸지 않았습니다."
            )
        )?;
        return Ok(EXIT_DECLINED);
    }
    let journal = match Journal::open(journal_dir) {
        Ok(journal) => journal,
        Err(err) => return failed(term, &err.to_string()),
    };
    if let Err(err) = apply(&plan, sys, exec, &journal) {
        return failed(term, &err.to_string());
    }
    if let Some(note) = after_apply_note(id, lang) {
        writeln!(term.out, "{note}")?;
    }
    // Fixed means the outcome we fixed is gone. Another finding of the same
    // check may remain (e.g. reclaim is fixed but no memory limit is set).
    let fixed_outcome = finding(id, snapshot).map(|f| f.outcome);
    let after = finding(id, &recheck());
    if let Some(unknown) = after.as_ref().filter(|f| f.severity == Severity::Unknown) {
        // Applied; only the check afterwards failed (e.g. an interop stall).
        let reason = escape_control(unknown.unknown_reason.as_deref().unwrap_or("unknown"));
        let undo = plan.undoable;
        let msg = match lang {
            Lang::En => format!(
                "Applied, but could not check {id} again ({reason}); see `wsl-doctor check`.{}",
                if undo {
                    " Undo with `wsl-doctor undo`."
                } else {
                    ""
                }
            ),
            Lang::Ko => format!(
                "적용했지만 {id}를 다시 확인하지 못했습니다({reason}). `wsl-doctor check`로 확인하세요.{}",
                if undo {
                    " 되돌리려면 `wsl-doctor undo`."
                } else {
                    ""
                }
            ),
        };
        writeln!(term.out, "{msg}")?;
        return Ok(EXIT_OK);
    }
    let fixed = after
        .as_ref()
        .is_some_and(|f| Some(f.outcome) != fixed_outcome);
    if fixed {
        let done = if plan.undoable {
            match lang {
                Lang::En => format!("Done: {id} is fixed. Undo with `wsl-doctor undo`."),
                Lang::Ko => format!("완료: {id}를 고쳤습니다. 되돌리려면 `wsl-doctor undo`."),
            }
        } else {
            match lang {
                Lang::En => format!("Done: {id} is fixed."),
                Lang::Ko => format!("완료: {id}를 고쳤습니다."),
            }
        };
        writeln!(term.out, "{done}")?;
        if let Some(rest) = after.filter(|f| f.severity != Severity::Ok) {
            let outcome = rest.outcome;
            let msg = match lang {
                Lang::En => format!("{id} still reports `{outcome}`; see `wsl-doctor check`."),
                Lang::Ko => format!(
                    "{id}에 `{outcome}`이(가) 남아 있습니다. `wsl-doctor check`로 확인하세요."
                ),
            };
            writeln!(term.out, "{msg}")?;
        }
        Ok(EXIT_OK)
    } else {
        let msg = match lang {
            Lang::En => {
                format!("Applied, but {id} still reports a problem; see `wsl-doctor check`.")
            }
            Lang::Ko => {
                format!("적용했지만 {id}에 아직 문제가 있습니다. `wsl-doctor check`로 확인하세요.")
            }
        };
        writeln!(term.out, "{msg}")?;
        Ok(EXIT_FAILED)
    }
}

/// Before `fix` or `undo`: if a fix was interrupted (its last event is
/// `pending`), judge it from the current state and, after a `y`, record the
/// judgment. Returns the exit code when it handled the run (`None`: carry on).
/// Nothing is executed here; only the journal can change.
fn interrupted(
    dry_run: bool,
    sys: &System,
    journal_dir: &Path,
    term: &mut Terminal<'_>,
) -> io::Result<Option<i32>> {
    let lang = term.lang;
    let journal = Journal::at(journal_dir);
    let resolution = match plan_resolve(&journal, sys) {
        Ok(None) => return Ok(None),
        Ok(Some(r)) => r,
        Err(err @ RemedyError::CorruptJournal { .. }) => {
            let msg = format!("{err} (journal: {})", journal.path().display());
            return failed(term, &msg).map(Some);
        }
        Err(err) => return failed(term, &err.to_string()).map(Some),
    };
    let (id, check) = (resolution.id, escape_control(&resolution.check_id));
    let applied = resolution.record == EventKind::Applied;
    let (state, record) = match (lang, applied) {
        (Lang::En, false) => ("it has not changed anything yet", "failed"),
        (Lang::En, true) => ("everything it would change is as it wrote it", "applied"),
        (Lang::Ko, false) => ("바꾸려던 것이 하나도 바뀌지 않았습니다", "failed"),
        (Lang::Ko, true) => ("바꾸려던 것이 모두 쓴 그대로입니다", "applied"),
    };
    let msg = match lang {
        Lang::En => format!(
            "Fix #{id} ({check}) was interrupted. Its current state shows {state}.\n  This records it as `{record}` in the journal; nothing else changes."
        ),
        Lang::Ko => format!(
            "수정 #{id}({check})이(가) 중간에 끊겼습니다. 현재 상태를 보면 {state}.\n  저널에 `{record}`로 기록합니다. 그 밖에는 아무것도 바꾸지 않습니다."
        ),
    };
    writeln!(term.out, "{msg}")?;
    if dry_run {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Dry run: nothing was changed.",
                "미리보기만 했습니다: 아무것도 바꾸지 않았습니다."
            )
        )?;
        return Ok(Some(EXIT_OK));
    }
    if !term.interactive {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Not changing anything: confirmation needs a terminal (use --dry-run to preview).",
                "아무것도 바꾸지 않았습니다: 확인을 받으려면 터미널이 필요합니다(미리보기는 --dry-run)."
            )
        )?;
        return Ok(Some(EXIT_FAILED));
    }
    if !confirm(term, t(lang, "Record it? [y/N] ", "기록할까요? [y/N] "))? {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Cancelled: nothing was changed.",
                "취소했습니다: 아무것도 바꾸지 않았습니다."
            )
        )?;
        return Ok(Some(EXIT_DECLINED));
    }
    if let Err(err) = resolve(&resolution, sys, &journal) {
        return failed(term, &err.to_string()).map(Some);
    }
    let done = match lang {
        Lang::En => format!("Recorded fix #{id} as {record}. Run the command again."),
        Lang::Ko => format!("수정 #{id}를 {record}로 기록했습니다. 명령을 다시 실행하세요."),
    };
    writeln!(term.out, "{done}")?;
    Ok(Some(EXIT_OK))
}

/// `--memory` only sets a limit while wslconfig-memory reports a problem;
/// say so instead of ignoring it silently. The limit shown is the one in the
/// file now, as the plan just read it, not the one the check saw.
fn memory_not_applied(
    term: &mut Terminal<'_>,
    memory: &str,
    snapshot: &StaticSnapshot,
    sys: &System,
) -> io::Result<()> {
    let memory = escape_control(memory);
    let current = crate::fixes::wslconfig_memory::current_memory(snapshot, sys)
        .map(|v| format!(" (memory={})", escape_control(&v)))
        .unwrap_or_default();
    let msg = match term.lang {
        Lang::En => format!(
            "--memory {memory} was not applied: a memory limit is already set{current}. To change it, edit .wslconfig yourself."
        ),
        Lang::Ko => format!(
            "--memory {memory}는 적용하지 않았습니다: 메모리 상한이 이미 설정돼 있습니다{current}. 바꾸려면 .wslconfig를 직접 편집하세요."
        ),
    };
    writeln!(term.out, "{msg}")
}

fn refused(term: &mut Terminal<'_>, id: &str, refusal: &Refusal) -> io::Result<i32> {
    let lang = term.lang;
    let esc = |s: &str| escape_control(s).into_owned();
    let (msg, code) = match refusal {
        Refusal::NothingToFix => (
            match lang {
                Lang::En => format!("Nothing to fix: {id} is fine."),
                Lang::Ko => format!("고칠 것이 없습니다: {id}에 문제가 없습니다."),
            },
            EXIT_OK,
        ),
        Refusal::Unknown(reason) => (
            match lang {
                Lang::En => format!(
                    "Cannot fix {id}: it could not be checked ({}).",
                    esc(reason)
                ),
                Lang::Ko => format!("{id}를 고칠 수 없습니다: 확인할 수 없음 ({}).", esc(reason)),
            },
            EXIT_FAILED,
        ),
        Refusal::NotSupported(reason) => (
            match lang {
                Lang::En => format!("Cannot fix {id}: {}.", esc(reason)),
                Lang::Ko => format!("{id}를 고칠 수 없습니다: {}.", esc(reason)),
            },
            EXIT_FAILED,
        ),
        Refusal::NeedsValue(flag) => (
            match lang {
                Lang::En => format!("{id} needs a value: --{flag} <size>, e.g. --{flag} 8GB."),
                Lang::Ko => format!("{id}에는 값이 필요합니다: --{flag} <크기>, 예: --{flag} 8GB."),
            },
            EXIT_FAILED,
        ),
        Refusal::InvalidValue(value) => (
            match lang {
                Lang::En => format!("Invalid value: {}", esc(value)),
                Lang::Ko => format!("잘못된 값: {}", esc(value)),
            },
            EXIT_FAILED,
        ),
    };
    writeln!(term.out, "{msg}")?;
    Ok(code)
}

fn failed(term: &mut Terminal<'_>, error: &str) -> io::Result<i32> {
    let error = escape_control(error);
    writeln!(term.out, "{} {error}", t(term.lang, "Failed:", "실패:"))?;
    Ok(EXIT_FAILED)
}

fn undo_flow(
    dry_run: bool,
    sys: &System,
    exec: &dyn Executor,
    journal_dir: &Path,
    term: &mut Terminal<'_>,
) -> io::Result<i32> {
    if let Some(code) = interrupted(dry_run, sys, journal_dir, term)? {
        return Ok(code);
    }
    let lang = term.lang;
    let journal = Journal::at(journal_dir);
    let undo_plan = match plan_undo(&journal, sys) {
        Ok(p) => p,
        Err(RemedyError::NothingToUndo) => {
            writeln!(
                term.out,
                "{}",
                t(lang, "Nothing to undo.", "되돌릴 것이 없습니다.")
            )?;
            return Ok(EXIT_OK);
        }
        Err(err) => return failed(term, &err.to_string()),
    };
    for (id, check) in &undo_plan.skipped {
        let check = escape_control(check);
        let msg = match lang {
            Lang::En => format!("Skipping fix #{id} ({check}): it cannot be undone."),
            Lang::Ko => format!("수정 #{id}({check})는 되돌릴 수 없어 건너뜁니다."),
        };
        writeln!(term.out, "{msg}")?;
    }
    write!(term.out, "{}", render_undo_plan(&undo_plan, lang))?;
    if dry_run {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Dry run: nothing was changed.",
                "미리보기만 했습니다: 아무것도 바꾸지 않았습니다."
            )
        )?;
        return Ok(EXIT_OK);
    }
    if !term.interactive {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Not changing anything: confirmation needs a terminal (use --dry-run to preview).",
                "아무것도 바꾸지 않았습니다: 확인을 받으려면 터미널이 필요합니다(미리보기는 --dry-run)."
            )
        )?;
        return Ok(EXIT_FAILED);
    }
    if !confirm(term, t(lang, "Undo? [y/N] ", "되돌릴까요? [y/N] "))? {
        writeln!(
            term.out,
            "{}",
            t(
                lang,
                "Cancelled: nothing was changed.",
                "취소했습니다: 아무것도 바꾸지 않았습니다."
            )
        )?;
        return Ok(EXIT_DECLINED);
    }
    let done = match undo(&undo_plan, sys, exec, &journal) {
        Ok(done) => done,
        Err(err) => return failed(term, &err.to_string()),
    };
    let (id, check) = (undo_plan.id, escape_control(&undo_plan.check_id));
    let msg = match (done, lang) {
        (Undone::Reverted, Lang::En) => format!("Undone: fix #{id} ({check})."),
        (Undone::Reverted, Lang::Ko) => format!("되돌렸습니다: 수정 #{id}({check})."),
        (Undone::AlreadyReverted, Lang::En) => {
            format!("Fix #{id} ({check}) was already undone; recorded it now. Nothing was run.")
        }
        (Undone::AlreadyReverted, Lang::Ko) => format!(
            "수정 #{id}({check})는 이미 되돌려져 있어 기록만 했습니다. 아무것도 실행하지 않았습니다."
        ),
    };
    writeln!(term.out, "{msg}")?;
    Ok(EXIT_OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeExecutor;
    use probe::testing::{FakeFs, FakeRunner, fake_system};
    use probe::{
        CommandOutput, DiskUsage, GitSettings, MemInfo, Probed, VhdxInfo, WorkLocation, WslConfig,
        WslEnv,
    };

    const GIB: u64 = 1 << 30;
    const SCOPE_QUERY: &str =
        "git -C /home/user/proj config --show-scope --show-origin -z --get core.autocrlf";
    const DIRECT_QUERY: &str = "git -C /home/user/proj config --show-scope --show-origin -z --no-includes --get core.autocrlf";
    const SCOPE_LINE: &str = "global\0file:/home/user/.gitconfig\0true\0";
    const GLOBAL_GET: &str = "git config --global --get core.autocrlf";

    fn snapshot(autocrlf: Option<&str>) -> StaticSnapshot {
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
            wslconfig: Probed::Ok(Some(WslConfig::parse("[wsl2]\nmemory=8GB\n"))),
            vhdx: Probed::Ok(VhdxInfo {
                path: "/mnt/c/x/ext4.vhdx".into(),
                file_size: 110 * GIB,
            }),
            git: Probed::Ok(GitSettings {
                autocrlf: autocrlf.map(Into::into),
                eol: None,
                origin: autocrlf.map(|_| "file:/home/user/.gitconfig".into()),
            }),
            work_location: WorkLocation {
                cwd: "/home/user/proj".into(),
                git_root: Some("/home/user/proj".into()),
                on_windows_mount: false,
            },
        }
    }

    /// Global core.autocrlf currently reads `value`.
    fn git_sys(value: Option<&str>) -> System {
        let runner = FakeRunner::new()
            .with_stdout(SCOPE_QUERY, SCOPE_LINE)
            .with_stdout(DIRECT_QUERY, SCOPE_LINE)
            .with_stdout(
                "git -C /home/user/proj config --file /home/user/.gitconfig -z --get-all core.autocrlf",
                "true\0",
            );
        let runner = match value {
            Some(v) => runner.with_stdout(GLOBAL_GET, &format!("{v}\n")),
            None => runner.with_output(GLOBAL_GET, CommandOutput::from_bytes(Some(1), b"", b"")),
        };
        System {
            env: Box::new(probe::testing::FakeEnv::new().with_var("HOME", "/home/user")),
            ..fake_system(FakeFs::new().with_file("/home/user/.gitconfig", ""), runner)
        }
    }

    struct Run {
        code: i32,
        out: String,
    }

    fn fix(
        check_id: &str,
        dry_run: bool,
        answer: &str,
        interactive: bool,
        exec: &FakeExecutor,
        dir: &Path,
        after: Option<&str>,
    ) -> Run {
        let mut out = Vec::new();
        let mut input = answer.as_bytes();
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive,
            lang: Lang::En,
            flush_input: &mut || {},
        };
        let req = FixRequest {
            check_id,
            options: FixOptions::default(),
            dry_run,
        };
        let after = after.map(str::to_owned);
        let recheck = move || snapshot(after.as_deref());
        let code = run_fix(
            &req,
            &snapshot(Some("true")),
            &git_sys(Some("true")),
            exec,
            dir,
            &recheck,
            &mut term,
        );
        Run {
            code,
            out: String::from_utf8(out).unwrap(),
        }
    }

    /// Keys in the terminal's input queue. `flush_input` empties it, then
    /// `typed_after` stands for what the user types once the prompt shows.
    #[derive(Clone, Default)]
    struct Keys(std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<u8>>>);

    impl io::Read for Keys {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut queue = self.0.borrow_mut();
            let n = buf.len().min(queue.len());
            for (slot, byte) in buf.iter_mut().zip(queue.drain(..n)) {
                *slot = byte;
            }
            Ok(n)
        }
    }

    /// Runs `fix git-autocrlf` with `typed_ahead` already queued before the
    /// preview, and `typed_after` arriving after the input is flushed.
    fn fix_typed(typed_ahead: &str, typed_after: &str) -> (Run, FakeExecutor) {
        let tmp = tempfile::tempdir().unwrap();
        let keys = Keys::default();
        keys.0.borrow_mut().extend(typed_ahead.bytes());
        let queue = keys.0.clone();
        let mut flush = move || {
            let mut q = queue.borrow_mut();
            q.clear();
            q.extend(typed_after.bytes());
        };
        let mut out = Vec::new();
        let mut input = io::BufReader::new(keys);
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive: true,
            lang: Lang::En,
            flush_input: &mut flush,
        };
        let exec = FakeExecutor::new();
        let req = FixRequest {
            check_id: "git-autocrlf",
            options: FixOptions::default(),
            dry_run: false,
        };
        let code = run_fix(
            &req,
            &snapshot(Some("true")),
            &git_sys(Some("true")),
            &exec,
            tmp.path(),
            &|| snapshot(Some("input")),
            &mut term,
        );
        let out = String::from_utf8(out).unwrap();
        (Run { code, out }, exec)
    }

    /// A `y` typed before the preview was shown is not an answer to it.
    #[test]
    fn a_yes_typed_ahead_is_not_taken_as_the_answer() {
        let (r, exec) = fix_typed("y\n", "");

        assert_eq!(r.code, EXIT_DECLINED, "{}", r.out);
        assert!(exec.calls().is_empty());
    }

    /// The input is flushed before the answer is read, not after.
    #[test]
    fn a_yes_typed_after_the_prompt_is_the_answer() {
        let (r, exec) = fix_typed("", "y\n");

        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert_eq!(exec.calls().len(), 1);
    }

    #[test]
    fn yes_means_only_y_or_yes() {
        for a in ["y", "Y", "yes", " YES \n"] {
            assert!(is_yes(a), "{a:?}");
        }
        for a in ["", "\n", "n", "no", "yep", "sure"] {
            assert!(!is_yes(a), "{a:?}");
        }
    }

    #[test]
    fn dry_run_previews_and_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        let exec = FakeExecutor::new();

        let r = fix("git-autocrlf", true, "", true, &exec, &dir, None);

        assert_eq!(r.code, EXIT_OK);
        assert!(r.out.contains("core.autocrlf: true -> input"), "{}", r.out);
        assert!(exec.calls().is_empty());
        assert!(
            !dir.exists(),
            "a dry run must not even create the state directory"
        );
    }

    #[test]
    fn declining_or_an_empty_answer_changes_nothing() {
        for answer in ["n\n", "\n", ""] {
            let tmp = tempfile::tempdir().unwrap();
            let exec = FakeExecutor::new();

            let r = fix("git-autocrlf", false, answer, true, &exec, tmp.path(), None);

            assert_eq!(r.code, EXIT_DECLINED, "{answer:?}");
            assert!(exec.calls().is_empty(), "{answer:?}");
            assert!(Journal::at(tmp.path()).events().unwrap().is_empty());
        }
    }

    #[test]
    fn without_a_terminal_nothing_is_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();

        let r = fix("git-autocrlf", false, "y\n", false, &exec, tmp.path(), None);

        assert_eq!(r.code, EXIT_FAILED);
        assert!(r.out.contains("--dry-run"), "{}", r.out);
        assert!(exec.calls().is_empty());
    }

    #[test]
    fn confirming_applies_rechecks_and_reports_success() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();

        let r = fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &exec,
            tmp.path(),
            Some("input"),
        );

        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert_eq!(exec.calls().len(), 1);
        assert!(r.out.contains("wsl-doctor undo"), "{}", r.out);
        let last = Journal::at(tmp.path())
            .events()
            .unwrap()
            .last()
            .map(|e| e.event);
        assert_eq!(last, Some(EventKind::Applied));
    }

    /// A 12 GiB system with 6 GiB of cache and reclaim disabled (`large-cache`),
    /// or 1 GiB after the drop.
    fn cache_snapshot(cached_gib: u64) -> StaticSnapshot {
        let mut snap = snapshot(None);
        if let Probed::Ok(mem) = &mut snap.memory {
            mem.cached = cached_gib * GIB;
        }
        snap.wslconfig = Probed::Ok(Some(WslConfig::parse(
            "[experimental]\nautoMemoryReclaim=disabled\n",
        )));
        snap
    }

    #[test]
    fn dropping_caches_reports_success_and_suggests_the_lasting_fix() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();
        let mut out = Vec::new();
        let mut input = "y\n".as_bytes();
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive: true,
            lang: Lang::En,
            flush_input: &mut || {},
        };
        let req = FixRequest {
            check_id: "page-cache",
            options: FixOptions::default(),
            dry_run: false,
        };
        let sys = fake_system(FakeFs::new(), FakeRunner::new());

        let code = run_fix(
            &req,
            &cache_snapshot(6),
            &sys,
            &exec,
            tmp.path(),
            &|| cache_snapshot(1),
            &mut term,
        );

        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, EXIT_OK, "{out}");
        assert_eq!(exec.calls().len(), 2);
        assert!(out.contains("Done: page-cache is fixed."), "{out}");
        assert!(
            !out.contains("wsl-doctor undo"),
            "it cannot be undone: {out}"
        );
        assert!(out.contains("wsl-doctor fix wslconfig-memory"), "{out}");
    }

    #[test]
    fn fixing_reclaim_is_a_success_even_if_no_memory_limit_remains() {
        const PATH: &str = "/mnt/c/Users/user/.wslconfig";
        const BEFORE: &str = "[experimental]\r\nautoMemoryReclaim=disabled\r\n";
        const AFTER: &str = "[experimental]\r\nautoMemoryReclaim=gradual\r\n";
        let with_config = |text: &str| {
            let mut snap = snapshot(None);
            snap.wslconfig = Probed::Ok(Some(WslConfig::parse(text)));
            snap
        };
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();
        let mut out = Vec::new();
        let mut input = "y\n".as_bytes();
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive: true,
            lang: Lang::En,
            flush_input: &mut || {},
        };
        let req = FixRequest {
            check_id: "wslconfig-memory",
            options: FixOptions::default(),
            dry_run: false,
        };
        let sys = fake_system(FakeFs::new().with_file(PATH, BEFORE), FakeRunner::new());

        let code = run_fix(
            &req,
            &with_config(BEFORE),
            &sys,
            &exec,
            tmp.path(),
            &|| with_config(AFTER),
            &mut term,
        );

        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, EXIT_OK, "{out}");
        assert_eq!(exec.calls().len(), 1);
        assert!(out.contains("Done: wslconfig-memory is fixed."), "{out}");
        assert!(
            out.contains("no-memory-limit"),
            "the remaining finding is named: {out}"
        );
    }

    /// The change was made; only the check afterwards failed (e.g. an interop
    /// stall). That is not "still a problem" and not a failure.
    #[test]
    fn a_recheck_that_cannot_judge_says_so_and_exits_zero() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();
        let mut out = Vec::new();
        let mut input = "y\n".as_bytes();
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive: true,
            lang: Lang::En,
            flush_input: &mut || {},
        };
        let req = FixRequest {
            check_id: "git-autocrlf",
            options: FixOptions::default(),
            dry_run: false,
        };
        let unknown = || {
            let mut snap = snapshot(None);
            snap.git = Probed::Unavailable {
                reason: "time\x1b[2Jout".into(),
            };
            snap
        };

        let code = run_fix(
            &req,
            &snapshot(Some("true")),
            &git_sys(Some("true")),
            &exec,
            tmp.path(),
            &unknown,
            &mut term,
        );

        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, EXIT_OK, "{out}");
        assert!(!out.contains("is fixed"), "{out}");
        assert!(!out.contains("still reports"), "{out}");
        assert!(
            out.contains("Applied, but could not check git-autocrlf again"),
            "{out}"
        );
        assert!(
            out.contains("time\\x1b[2Jout"),
            "the reason, escaped: {out}"
        );
        assert!(out.contains("wsl-doctor undo"), "{out}");
    }

    /// Runs `fix` with the given options on a snapshot whose `.wslconfig` sets
    /// `memory=12GB` (so wslconfig-memory is ok).
    fn fix_with_memory(check_id: &str, memory: &str, lang: Lang) -> Run {
        let tmp = tempfile::tempdir().unwrap();
        let mut out = Vec::new();
        let mut input: &[u8] = b"";
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive: true,
            lang,
            flush_input: &mut || {},
        };
        let req = FixRequest {
            check_id,
            options: FixOptions {
                memory: Some(memory.into()),
            },
            dry_run: true,
        };
        // The check saw 12GB; the file read again when planning says 16GB.
        let mut snap = snapshot(None);
        snap.wslconfig = Probed::Ok(Some(WslConfig::parse("[wsl2]\nmemory=12GB\n")));
        let fs = FakeFs::new().with_file("/mnt/c/Users/user/.wslconfig", "[wsl2]\nmemory=16GB\n");
        let code = run_fix(
            &req,
            &snap,
            &fake_system(fs, FakeRunner::new()),
            &FakeExecutor::new(),
            tmp.path(),
            &|| snapshot(None),
            &mut term,
        );
        Run {
            code,
            out: String::from_utf8(out).unwrap(),
        }
    }

    #[test]
    fn an_ignored_memory_value_is_said_to_be_ignored() {
        let en = fix_with_memory("wslconfig-memory", "4GB", Lang::En);
        let ko = fix_with_memory("wslconfig-memory", "4GB", Lang::Ko);

        assert_eq!(en.code, EXIT_OK, "{}", en.out);
        assert!(en.out.contains("Nothing to fix"), "{}", en.out);
        assert!(
            en.out.contains("--memory 4GB was not applied") && en.out.contains("memory=16GB"),
            "{}",
            en.out
        );
        assert!(
            ko.out.contains("--memory 4GB") && ko.out.contains("적용하지 않았습니다"),
            "{}",
            ko.out
        );
    }

    #[test]
    fn control_characters_in_check_ids_are_escaped() {
        let r = fix(
            "x\u{1b}[31m",
            false,
            "",
            true,
            &FakeExecutor::new(),
            tempfile::tempdir().unwrap().path(),
            None,
        );
        assert!(!r.out.contains('\u{1b}'), "{:?}", r.out);

        // A newer non-undoable #2 with a hostile check id (a hand-edited
        // journal): the skip line prints it. (#1 must be a real git-autocrlf
        // fix to get as far as the preview.)
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        let git_step = crate::plan::Step::SetGitConfig {
            scope: crate::plan::GitScope::Global,
            repo: None,
            key: "core.autocrlf".into(),
            from: Some("true".into()),
            to: "input".into(),
        };
        for (id, undoable, steps) in [(1, true, vec![git_step]), (2, false, vec![])] {
            for event in [EventKind::Pending, EventKind::Applied] {
                let pending = event == EventKind::Pending;
                journal
                    .append(&crate::journal::Event {
                        id,
                        event,
                        time: 1,
                        check_id: pending.then(|| {
                            if id == 1 {
                                "git-autocrlf".into()
                            } else {
                                "evil\u{1b}]0;x\u{7}".into()
                            }
                        }),
                        undoable: pending.then_some(undoable),
                        steps: if pending { steps.clone() } else { vec![] },
                    })
                    .unwrap();
            }
        }
        let r = undo_run(
            true,
            "",
            tmp.path(),
            &git_sys(Some("input")),
            &FakeExecutor::new(),
        );
        assert!(
            r.out.contains("Skipping fix #2") && r.out.contains("Undo fix #1"),
            "{:?}",
            r.out
        );
        assert!(
            !r.out.contains('\u{1b}') && !r.out.contains('\u{7}'),
            "{:?}",
            r.out
        );
    }

    /// A journal in `dir` whose git-autocrlf fix #1 (true -> input) was interrupted.
    fn interrupted_fix(dir: &Path) {
        interrupted_fix_named(dir, "git-autocrlf");
    }

    /// Same, recorded under `check_id` (a hand-edited journal may hold anything).
    fn interrupted_fix_named(dir: &Path, check_id: &str) {
        Journal::open(dir)
            .unwrap()
            .append(&crate::journal::Event {
                id: 1,
                event: EventKind::Pending,
                time: 1,
                check_id: Some(check_id.into()),
                undoable: Some(true),
                steps: vec![crate::plan::Step::SetGitConfig {
                    scope: crate::plan::GitScope::Global,
                    repo: None,
                    key: "core.autocrlf".into(),
                    from: Some("true".into()),
                    to: "input".into(),
                }],
            })
            .unwrap();
    }

    fn last_event(dir: &Path) -> Option<EventKind> {
        Journal::at(dir).events().unwrap().last().map(|e| e.event)
    }

    #[test]
    fn an_interrupted_fix_that_changed_nothing_is_recorded_as_failed_after_a_yes() {
        let tmp = tempfile::tempdir().unwrap();
        interrupted_fix(tmp.path());
        let exec = FakeExecutor::new();

        // The value is still `true`: the fix never ran.
        let r = fix("git-autocrlf", false, "y\n", true, &exec, tmp.path(), None);

        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert!(
            r.out.contains("Fix #1 (git-autocrlf) was interrupted"),
            "{}",
            r.out
        );
        assert!(
            r.out
                .contains("Recorded fix #1 as failed. Run the command again."),
            "{}",
            r.out
        );
        assert!(
            !r.out.contains("Fix git-autocrlf will:"),
            "the fix itself does not run: {}",
            r.out
        );
        assert!(exec.calls().is_empty());
        assert_eq!(last_event(tmp.path()), Some(EventKind::Failed));
    }

    #[test]
    fn an_interrupted_fix_that_was_applied_is_recorded_as_applied_by_undo() {
        let tmp = tempfile::tempdir().unwrap();
        interrupted_fix(tmp.path());
        let exec = FakeExecutor::new();

        let r = undo_run(false, "y\n", tmp.path(), &git_sys(Some("input")), &exec);

        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert!(r.out.contains("Recorded fix #1 as applied."), "{}", r.out);
        assert!(exec.calls().is_empty(), "undo itself does not run yet");
        assert_eq!(last_event(tmp.path()), Some(EventKind::Applied));
    }

    #[test]
    fn resolving_needs_a_terminal_and_a_yes_and_dry_run_records_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        interrupted_fix(tmp.path());
        let exec = FakeExecutor::new();

        let preview = fix("git-autocrlf", true, "y\n", true, &exec, tmp.path(), None);
        let piped = fix("git-autocrlf", false, "y\n", false, &exec, tmp.path(), None);
        let declined = fix("git-autocrlf", false, "n\n", true, &exec, tmp.path(), None);
        let undo_piped = undo_run_in(
            false,
            false,
            "y\n",
            tmp.path(),
            &git_sys(Some("true")),
            &exec,
        );

        assert_eq!(
            (preview.code, piped.code, declined.code, undo_piped.code),
            (EXIT_OK, EXIT_FAILED, EXIT_DECLINED, EXIT_FAILED)
        );
        assert!(
            preview.out.contains("Dry run: nothing was changed."),
            "{}",
            preview.out
        );
        assert!(exec.calls().is_empty());
        assert_eq!(last_event(tmp.path()), Some(EventKind::Pending));
    }

    #[test]
    fn an_interrupted_fix_in_an_unknown_state_is_refused_with_the_journal_path() {
        let tmp = tempfile::tempdir().unwrap();
        interrupted_fix(tmp.path());

        let r = undo_run(
            false,
            "y\n",
            tmp.path(),
            &git_sys(Some("false")),
            &FakeExecutor::new(),
        );

        assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
        assert!(
            r.out
                .contains(&tmp.path().join("journal.jsonl").display().to_string()),
            "{}",
            r.out
        );
        assert_eq!(last_event(tmp.path()), Some(EventKind::Pending));
    }

    #[test]
    fn a_resolution_that_cannot_be_written_is_not_reported_as_recorded() {
        if crate::testing::permissions_do_not_bind(
            "a_resolution_that_cannot_be_written_is_not_reported_as_recorded",
        ) {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        interrupted_fix(tmp.path());
        let file = tmp.path().join("journal.jsonl");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o400)).unwrap();

        let r = fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            None,
        );

        assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
        assert!(r.out.contains("cannot write the journal"), "{}", r.out);
        assert!(!r.out.contains("Recorded fix"), "{}", r.out);
        assert_eq!(last_event(tmp.path()), Some(EventKind::Pending));
    }

    #[test]
    fn the_check_id_of_a_forged_interrupted_fix_is_escaped() {
        let tmp = tempfile::tempdir().unwrap();
        interrupted_fix_named(tmp.path(), "git\u{1b}[31m");

        let r = fix(
            "git-autocrlf",
            true,
            "",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            None,
        );

        // A fix wsl-doctor never writes is refused; its id is still not
        // printed raw.
        assert!(r.out.contains("not one wsl-doctor writes"), "{}", r.out);
        assert!(!r.out.contains('\u{1b}'), "{:?}", r.out);
    }

    #[test]
    fn an_unreadable_journal_is_reported_with_its_path() {
        let tmp = tempfile::tempdir().unwrap();
        Journal::open(tmp.path()).unwrap();
        std::fs::write(tmp.path().join("journal.jsonl"), "{\"id\":1,\"ev").unwrap();

        let r = fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            None,
        );

        assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
        assert!(r.out.contains("journal.jsonl"), "{}", r.out);
    }

    /// Over 4 MiB the journal is not read: `fix` (even `--dry-run`) and
    /// `undo` stop with its path. The file is blank lines, so read anyway it
    /// would look empty and the commands would go on.
    #[test]
    fn a_journal_over_4_mib_is_refused_with_its_path() {
        let tmp = tempfile::tempdir().unwrap();
        Journal::open(tmp.path()).unwrap();
        std::fs::write(
            tmp.path().join("journal.jsonl"),
            "\n".repeat(4 * 1024 * 1024 + 1),
        )
        .unwrap();

        let fixed = fix(
            "git-autocrlf",
            true,
            "",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            None,
        );
        let undone = undo_run(
            true,
            "",
            tmp.path(),
            &git_sys(Some("input")),
            &FakeExecutor::new(),
        );

        for r in [fixed, undone] {
            assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
            assert!(r.out.contains("too large"), "{}", r.out);
            assert!(r.out.contains("journal.jsonl"), "{}", r.out);
        }
    }

    /// A state folder others can write to is refused by the commands
    /// themselves, before any preview, and nothing runs.
    #[test]
    fn a_state_folder_others_can_write_to_is_refused_before_any_preview() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let (fix_exec, undo_exec) = (FakeExecutor::new(), FakeExecutor::new());

        let fixed = fix("git-autocrlf", true, "", true, &fix_exec, &dir, None);
        let undone = undo_run(false, "y\n", &dir, &git_sys(Some("input")), &undo_exec);

        for r in [&fixed, &undone] {
            assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
            assert!(r.out.contains("not safe to use"), "{}", r.out);
            assert!(!r.out.contains("will:"), "no preview: {}", r.out);
        }
        assert!(fix_exec.calls().is_empty() && undo_exec.calls().is_empty());
        assert!(!dir.join("journal.jsonl").exists());
    }

    #[test]
    fn undo_says_which_newer_fixes_it_skips() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        crate::apply::apply(
            &plan(
                "git-autocrlf",
                &snapshot(Some("true")),
                &git_sys(Some("true")),
                &FixOptions::default(),
            )
            .unwrap(),
            &git_sys(Some("true")),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();
        crate::apply::apply(
            &plan(
                "page-cache",
                &cache_snapshot(6),
                &git_sys(None),
                &FixOptions::default(),
            )
            .unwrap(),
            &git_sys(None),
            &FakeExecutor::new(),
            &journal,
        )
        .unwrap();

        let r = undo_run(
            true,
            "",
            tmp.path(),
            &git_sys(Some("input")),
            &FakeExecutor::new(),
        );

        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert!(
            r.out
                .contains("Skipping fix #2 (page-cache): it cannot be undone."),
            "{}",
            r.out
        );
        assert!(r.out.contains("git-autocrlf"), "{}", r.out);
    }

    #[test]
    fn a_fix_that_did_not_take_effect_is_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();

        let r = fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &exec,
            tmp.path(),
            Some("true"),
        );

        assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
    }

    #[test]
    fn nothing_to_fix_is_success_and_unsupported_is_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = FakeExecutor::new();
        let mut out = Vec::new();
        let mut input: &[u8] = b"";
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive: true,
            lang: Lang::En,
            flush_input: &mut || {},
        };
        let ok = FixRequest {
            check_id: "git-autocrlf",
            options: FixOptions::default(),
            dry_run: false,
        };
        let code = run_fix(
            &ok,
            &snapshot(None),
            &git_sys(None),
            &exec,
            tmp.path(),
            &|| snapshot(None),
            &mut term,
        );
        assert_eq!(code, EXIT_OK);

        let r = fix("vhdx-bloat", false, "y\n", true, &exec, tmp.path(), None);
        assert_eq!(r.code, EXIT_FAILED);
        assert!(exec.calls().is_empty());
    }

    fn undo_run(dry_run: bool, answer: &str, dir: &Path, sys: &System, exec: &FakeExecutor) -> Run {
        undo_run_in(true, dry_run, answer, dir, sys, exec)
    }

    fn undo_run_in(
        interactive: bool,
        dry_run: bool,
        answer: &str,
        dir: &Path,
        sys: &System,
        exec: &FakeExecutor,
    ) -> Run {
        let mut out = Vec::new();
        let mut input = answer.as_bytes();
        let mut term = Terminal {
            out: &mut out,
            input: &mut input,
            interactive,
            lang: Lang::En,
            flush_input: &mut || {},
        };
        let code = run_undo(dry_run, sys, exec, dir, &mut term);
        Run {
            code,
            out: String::from_utf8(out).unwrap(),
        }
    }

    #[test]
    fn undo_with_nothing_to_undo_is_success_and_creates_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");

        let r = undo_run(
            false,
            "y\n",
            &dir,
            &git_sys(Some("input")),
            &FakeExecutor::new(),
        );

        assert_eq!(r.code, EXIT_OK);
        assert!(
            r.out.to_lowercase().contains("nothing to undo"),
            "{}",
            r.out
        );
        assert!(!dir.exists());
    }

    #[test]
    fn undo_previews_confirms_and_reverts() {
        let tmp = tempfile::tempdir().unwrap();
        fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            Some("input"),
        );

        let dry = FakeExecutor::new();
        let preview = undo_run(true, "", tmp.path(), &git_sys(Some("input")), &dry);
        let declined = undo_run(false, "n\n", tmp.path(), &git_sys(Some("input")), &dry);
        assert_eq!((preview.code, declined.code), (EXIT_OK, EXIT_DECLINED));
        assert!(preview.out.contains("input -> true"), "{}", preview.out);
        assert!(dry.calls().is_empty());

        let exec = FakeExecutor::new();
        let r = undo_run(false, "y\n", tmp.path(), &git_sys(Some("input")), &exec);
        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert_eq!(exec.calls().len(), 1);
    }

    #[test]
    fn undo_without_a_terminal_changes_nothing_even_with_a_yes() {
        let tmp = tempfile::tempdir().unwrap();
        fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            Some("input"),
        );
        let exec = FakeExecutor::new();

        let r = undo_run_in(
            false,
            false,
            "y\n",
            tmp.path(),
            &git_sys(Some("input")),
            &exec,
        );

        assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
        assert!(r.out.contains("needs a terminal"), "{}", r.out);
        assert!(exec.calls().is_empty());
        let last = Journal::at(tmp.path())
            .events()
            .unwrap()
            .last()
            .map(|e| e.event);
        assert_eq!(last, Some(EventKind::Applied), "no `undone` was recorded");
    }

    #[test]
    fn undo_of_a_fix_already_reverted_only_records_it_and_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            Some("input"),
        );
        let exec = FakeExecutor::new();

        // The value is back to `true`: an earlier undo whose record was lost.
        let r = undo_run(false, "y\n", tmp.path(), &git_sys(Some("true")), &exec);

        assert_eq!(r.code, EXIT_OK, "{}", r.out);
        assert!(r.out.contains("was already undone"), "{}", r.out);
        assert!(exec.calls().is_empty());
    }

    /// A forged journal is refused before the preview, even for --dry-run.
    #[test]
    fn undo_refuses_a_forged_journal_even_as_a_dry_run() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::open(tmp.path()).unwrap();
        std::fs::write(
            journal.path(),
            concat!(
                r#"{"id":1,"event":"pending","time":1,"check_id":"wslconfig-memory","undoable":true,"steps":[{"kind":"edit_file","path":"/home/user/.bashrc","before":"evil","after":""}]}"#,
                "\n",
                r#"{"id":1,"event":"applied","time":2}"#,
                "\n"
            ),
        )
        .unwrap();
        // Windows answers: the path is judged, and it is not the profile's.
        let sys = fake_system(
            FakeFs::new().with_dir("/mnt/c/Users/user"),
            FakeRunner::new().with_windows_profile(r"C:\Users\user", "/mnt/c/Users/user"),
        );
        for dry_run in [true, false] {
            let exec = FakeExecutor::new();

            let r = undo_run(dry_run, "y\n", tmp.path(), &sys, &exec);

            assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
            assert!(!r.out.contains("Undo fix"), "no preview: {}", r.out);
            assert!(r.out.contains("not one wsl-doctor writes"), "{}", r.out);
            assert!(r.out.contains("journal.jsonl"), "{}", r.out);
            assert!(exec.calls().is_empty());
        }
    }

    #[test]
    fn undo_refuses_to_overwrite_a_changed_value() {
        let tmp = tempfile::tempdir().unwrap();
        fix(
            "git-autocrlf",
            false,
            "y\n",
            true,
            &FakeExecutor::new(),
            tmp.path(),
            Some("input"),
        );
        let exec = FakeExecutor::new();

        let r = undo_run(false, "y\n", tmp.path(), &git_sys(Some("false")), &exec);

        assert_eq!(r.code, EXIT_FAILED, "{}", r.out);
        assert!(exec.calls().is_empty());
    }
}
