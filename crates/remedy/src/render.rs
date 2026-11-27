//! Human-readable previews of plans, in English or Korean.

use doctor::render::{Lang, escape_control};

use crate::plan::{GitScope, Plan, Step};
use crate::undo::UndoPlan;

/// What `plan` would change, one line per step, plus what it needs.
pub fn render_plan(plan: &Plan, lang: Lang) -> String {
    let mut out = String::new();
    out.push_str(&match lang {
        Lang::En => format!("Fix {} will:\n", plan.check_id),
        Lang::Ko => format!("{} 수정 내용:\n", plan.check_id),
    });
    for step in &plan.steps {
        out.push_str(&format!("  - {}\n", step_line(step, false, lang)));
    }
    out.push_str(&notes(
        plan.needs_sudo,
        plan.needs_wsl_restart,
        Some(plan.undoable),
        lang,
    ));
    out
}

/// What `plan` would revert.
pub fn render_undo_plan(plan: &UndoPlan, lang: Lang) -> String {
    let mut out = String::new();
    out.push_str(&match lang {
        Lang::En => format!("Undo fix #{} ({}) will:\n", plan.id, plan.check_id),
        Lang::Ko => format!("수정 #{}({}) 되돌리기 내용:\n", plan.id, plan.check_id),
    });
    for step in plan.steps.iter().rev() {
        out.push_str(&format!("  - {}\n", step_line(step, true, lang)));
    }
    let needs_sudo = plan.steps.iter().any(|s| {
        matches!(
            s,
            Step::SetGitConfig {
                scope: GitScope::System,
                ..
            }
        )
    });
    let needs_restart = plan
        .steps
        .iter()
        .any(|s| matches!(s, Step::EditFile { .. }));
    out.push_str(&notes(needs_sudo, needs_restart, None, lang));
    out
}

/// One step as a line; `reverse` describes undoing it.
fn step_line(step: &Step, reverse: bool, lang: Lang) -> String {
    match step {
        Step::SetGitConfig {
            scope,
            repo,
            key,
            from,
            to,
        } => {
            let unset = match lang {
                Lang::En => "(unset)",
                Lang::Ko => "(설정 없음)",
            };
            let show =
                |v: Option<&str>| v.map_or(unset.to_owned(), |v| escape_control(v).into_owned());
            let (old, new) = if reverse {
                (show(Some(to)), show(from.as_deref()))
            } else {
                (show(from.as_deref()), show(Some(to)))
            };
            let flag = match scope {
                GitScope::System => "--system",
                GitScope::Global => "--global",
                GitScope::Local => "--local",
            };
            let repo = repo
                .as_deref()
                .map(|r| format!(" (repo {})", escape_control(&r.to_string_lossy())))
                .unwrap_or_default();
            match lang {
                Lang::En => format!("set git config {flag}{repo} {key}: {old} -> {new}"),
                Lang::Ko => format!("git config {flag}{repo} {key} 변경: {old} -> {new}"),
            }
        }
        Step::EditFile { path, before, .. } => {
            let path = escape_control(&path.to_string_lossy()).into_owned();
            let new_file = before.is_none() && !reverse;
            let removed = before.is_none() && reverse;
            match (lang, new_file, removed) {
                (Lang::En, true, _) => format!("create {path}"),
                (Lang::En, _, true) => format!("remove {path}"),
                (Lang::En, _, _) => format!("edit {path}"),
                (Lang::Ko, true, _) => format!("{path} 새로 만들기"),
                (Lang::Ko, _, true) => format!("{path} 지우기"),
                (Lang::Ko, _, _) => format!("{path} 편집"),
            }
        }
        Step::DropCaches => match lang {
            Lang::En => "drop the page cache (sync; sudo sysctl vm.drop_caches=1)".to_owned(),
            Lang::Ko => "페이지 캐시 비우기 (sync; sudo sysctl vm.drop_caches=1)".to_owned(),
        },
    }
}

/// Lines about sudo, the WSL restart and undo (`None`: do not mention undo).
fn notes(needs_sudo: bool, needs_restart: bool, undoable: Option<bool>, lang: Lang) -> String {
    let mut out = String::new();
    let mut line = |en: &str, ko: &str| {
        out.push_str("  ");
        out.push_str(match lang {
            Lang::En => en,
            Lang::Ko => ko,
        });
        out.push('\n');
    };
    if needs_sudo {
        line(
            "This needs sudo; you may be asked for your password.",
            "sudo가 필요합니다. 비밀번호를 물을 수 있습니다.",
        );
    }
    if needs_restart {
        line(
            "It takes effect after `wsl --shutdown` is run from Windows.",
            "Windows에서 `wsl --shutdown`을 실행해야 적용됩니다.",
        );
    }
    match undoable {
        Some(true) => line(
            "This can be undone with `wsl-doctor undo`.",
            "`wsl-doctor undo`로 되돌릴 수 있습니다.",
        ),
        Some(false) => line("This cannot be undone.", "되돌릴 수 없습니다."),
        None => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_plan(scope: GitScope, repo: Option<&str>, from: Option<&str>) -> Plan {
        Plan {
            check_id: "git-autocrlf",
            steps: vec![Step::SetGitConfig {
                scope,
                repo: repo.map(Into::into),
                key: "core.autocrlf".into(),
                from: from.map(Into::into),
                to: "input".into(),
            }],
            needs_sudo: scope == GitScope::System,
            needs_wsl_restart: false,
            undoable: true,
        }
    }

    #[test]
    fn global_git_plan_in_english() {
        insta::assert_snapshot!(render_plan(
            &git_plan(GitScope::Global, None, Some("true")),
            Lang::En
        ));
    }

    #[test]
    fn system_git_plan_in_korean_mentions_sudo() {
        insta::assert_snapshot!(render_plan(
            &git_plan(GitScope::System, None, Some("true")),
            Lang::Ko
        ));
    }

    #[test]
    fn local_scope_names_the_repository() {
        let text = render_plan(
            &git_plan(GitScope::Local, Some("/home/user/proj"), Some("true")),
            Lang::En,
        );

        assert!(text.contains("/home/user/proj"), "{text}");
    }

    #[test]
    fn restart_and_no_undo_are_spelled_out() {
        let plan = Plan {
            check_id: "page-cache",
            steps: vec![Step::DropCaches],
            needs_sudo: true,
            needs_wsl_restart: true,
            undoable: false,
        };

        let en = render_plan(&plan, Lang::En);
        let ko = render_plan(&plan, Lang::Ko);

        assert!(
            en.contains("wsl --shutdown") && en.contains("cannot be undone"),
            "{en}"
        );
        assert!(
            ko.contains("wsl --shutdown") && ko.contains("되돌릴 수 없습니다"),
            "{ko}"
        );
    }

    #[test]
    fn undo_preview_shows_the_reverse_change_and_unset_values() {
        let undo = UndoPlan {
            id: 3,
            check_id: "git-autocrlf".into(),
            steps: git_plan(GitScope::Global, None, None).steps,
            skipped: vec![],
        };

        let en = render_undo_plan(&undo, Lang::En);
        let ko = render_undo_plan(&undo, Lang::Ko);

        assert!(en.contains("#3") && en.contains("input -> (unset)"), "{en}");
        assert!(
            ko.contains("#3") && ko.contains("input -> (설정 없음)"),
            "{ko}"
        );
    }

    #[test]
    fn system_text_in_previews_is_escaped() {
        let plan = git_plan(GitScope::Local, Some("/tmp/a\x1b]0;x\x07"), Some("true\nx"));

        let text = render_plan(&plan, Lang::En);

        assert!(!text.contains('\x1b'), "{text:?}");
        assert!(
            text.contains(r"\x1b]0;x\x07") && text.contains(r"true\nx"),
            "{text}"
        );
    }
}
