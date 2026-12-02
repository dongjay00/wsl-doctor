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
        out.push_str(&file_diff(step, false));
    }
    out.push_str(&notes(
        plan.needs_sudo,
        plan.needs_wsl_restart,
        Some(plan.undoable),
        lang,
    ));
    out
}

/// A line to print after `check_id` was applied, if any.
pub fn after_apply_note(check_id: &str, lang: Lang) -> Option<&'static str> {
    match (check_id, lang) {
        ("page-cache", Lang::En) => Some(
            "The cache grows back while memory reclaim is disabled; to fix that: wsl-doctor fix wslconfig-memory",
        ),
        ("page-cache", Lang::Ko) => Some(
            "메모리 회수가 꺼져 있으면 캐시는 다시 늘어납니다. 근본적으로 고치려면: wsl-doctor fix wslconfig-memory",
        ),
        _ => None,
    }
}

/// What `plan` would revert.
pub fn render_undo_plan(plan: &UndoPlan, lang: Lang) -> String {
    let mut out = String::new();
    let check_id = escape_control(&plan.check_id); // read from the journal
    out.push_str(&match lang {
        Lang::En => format!("Undo fix #{} ({check_id}) will:\n", plan.id),
        Lang::Ko => format!("수정 #{}({check_id}) 되돌리기 내용:\n", plan.id),
    });
    for step in plan.steps.iter().rev() {
        out.push_str(&format!("  - {}\n", step_line(step, true, lang)));
        out.push_str(&file_diff(step, true));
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
            // On undo the key comes from the journal: escape it like the rest.
            let key = escape_control(key);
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

/// For a file edit, the removed (`-`) and added (`+`) lines in file order,
/// each change under the `[section]` it belongs to; empty otherwise. Line
/// endings are dropped and the text is escaped for the terminal.
fn file_diff(step: &Step, reverse: bool) -> String {
    let Step::EditFile { before, after, .. } = step else {
        return String::new();
    };
    let (old, new) = if reverse {
        (Some(after.as_str()), before.as_deref())
    } else {
        (before.as_deref(), Some(after.as_str()))
    };
    let (old, new) = (lines_of(old), lines_of(new));
    // The files' first lines: only there is a leading BOM the file's own.
    let firsts = [old.first().copied(), new.first().copied()];
    let shown = |line: &str| show_line(line, firsts);
    let mut out = String::new();
    // The section the next line is in, and the last one printed as context.
    let (mut section, mut shown_section) = (None, None);
    for change in diff_lines(&old, &new) {
        let (mark, line) = match change {
            Line::Same(line) => {
                if is_section(line) {
                    section = Some(line);
                }
                continue;
            }
            Line::Removed(line) => ('-', line),
            Line::Added(line) => ('+', line),
        };
        if is_section(line) {
            // Changed lines after an added or removed header belong to it,
            // and it is shown already.
            (section, shown_section) = (Some(line), Some(line));
        } else if section.is_some() && shown_section != section {
            out.push_str(&format!("        {}\n", shown(section.unwrap_or(""))));
            shown_section = section;
        }
        out.push_str(&format!("      {mark} {}\n", shown(line)));
    }
    out
}

/// `line` escaped for the preview. The BOM that starts a file (`line` is one
/// of `firsts`, compared by address) is left out, as editors hide it; any
/// other BOM, also one starting a later line, is shown as `\u{feff}`.
fn show_line(line: &str, firsts: [Option<&str>; 2]) -> String {
    let file_start = firsts.iter().flatten().any(|f| f.as_ptr() == line.as_ptr());
    let mut rest = if file_start {
        line.strip_prefix('\u{feff}').unwrap_or(line)
    } else {
        line
    };
    // `escape_control` keeps a BOM in first place for its callers; here it is
    // not the file's, so it is written out first.
    let mut out = String::new();
    while let Some(after) = rest.strip_prefix('\u{feff}') {
        out.push_str("\\u{feff}");
        rest = after;
    }
    out.push_str(&escape_control(rest));
    out
}

/// A `[section]` header. A leading BOM (files saved by Windows tools) is not
/// whitespace, so it is skipped too.
fn is_section(line: &str) -> bool {
    without_bom(line).trim_start().starts_with('[')
}

fn without_bom(line: &str) -> &str {
    line.trim_start_matches('\u{feff}')
}

enum Line<'a> {
    Same(&'a str),
    Removed(&'a str),
    Added(&'a str),
}

/// Above this many table cells (lines left × lines left after trimming the
/// common start and end), the diff lists every old line then every new one.
const MAX_TABLE: usize = 1 << 20;

/// A shortest edit from `old` to `new` (longest common subsequence), in file
/// order. Lines shared at the start and end are kept out of the table, so a
/// usual edit (a line or two) costs almost nothing.
fn diff_lines<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<Line<'a>> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (head, tail) = (&old[..start], &old[old.len() - end..]);
    let (old, new) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let mut lines: Vec<Line<'a>> = head.iter().map(|l| Line::Same(l)).collect();
    if old.len().saturating_mul(new.len()) > MAX_TABLE {
        lines.extend(old.iter().map(|l| Line::Removed(l)));
        lines.extend(new.iter().map(|l| Line::Added(l)));
    } else {
        lines.extend(table_diff(old, new));
    }
    lines.extend(tail.iter().map(|l| Line::Same(l)));
    lines
}

fn table_diff<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<Line<'a>> {
    let (n, m) = (old.len(), new.len());
    // common[at(i, j)]: length of the LCS of old[i..] and new[j..]. One
    // allocation, row after row (the caller keeps (n + 1) * (m + 1) small).
    let width = m + 1;
    let at = |i: usize, j: usize| i * width + j;
    let mut common = vec![0_usize; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[at(i, j)] = if old[i] == new[j] {
                common[at(i + 1, j + 1)] + 1
            } else {
                common[at(i + 1, j)].max(common[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j, mut lines) = (0, 0, Vec::new());
    while i < n && j < m {
        if old[i] == new[j] {
            lines.push(Line::Same(old[i]));
            (i, j) = (i + 1, j + 1);
        } else if common[at(i + 1, j)] >= common[at(i, j + 1)] {
            lines.push(Line::Removed(old[i]));
            i += 1;
        } else {
            lines.push(Line::Added(new[j]));
            j += 1;
        }
    }
    lines.extend(old[i..].iter().map(|l| Line::Removed(l)));
    lines.extend(new[j..].iter().map(|l| Line::Added(l)));
    lines
}

fn lines_of(text: Option<&str>) -> Vec<&str> {
    text.map(|t| t.lines().collect()).unwrap_or_default()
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
    fn after_dropping_caches_the_reclaim_fix_is_suggested_in_both_languages() {
        for lang in [Lang::En, Lang::Ko] {
            let note = after_apply_note("page-cache", lang).unwrap_or_default();
            assert!(note.contains("wsl-doctor fix wslconfig-memory"), "{note}");
        }
        assert!(
            after_apply_note("page-cache", Lang::Ko)
                .unwrap_or_default()
                .contains("다시")
        );
        assert_eq!(after_apply_note("git-autocrlf", Lang::En), None);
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

    fn wslconfig_plan(before: Option<&str>, after: &str) -> Plan {
        Plan {
            check_id: "wslconfig-memory",
            steps: vec![Step::EditFile {
                path: "/mnt/c/Users/user/.wslconfig".into(),
                before: before.map(Into::into),
                after: after.into(),
            }],
            needs_sudo: false,
            needs_wsl_restart: true,
            undoable: true,
        }
    }

    #[test]
    fn a_file_edit_shows_the_changed_lines_and_the_restart() {
        let plan = wslconfig_plan(
            Some("[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=disabled\r\n"),
            "[wsl2]\r\nmemory=8GB\r\n[experimental]\r\nautoMemoryReclaim=gradual\r\n",
        );

        insta::assert_snapshot!(render_plan(&plan, Lang::En));
    }

    /// The same line in two sections: only the one that changes is shown,
    /// under its section, and it is not hidden by its twin.
    #[test]
    fn a_repeated_line_is_shown_where_it_changes_under_its_section() {
        let plan = wslconfig_plan(Some("[a]\nx=1\n[b]\nx=1\n"), "[a]\nx=1\n[b]\nx=2\n");

        let text = render_plan(&plan, Lang::En);

        assert!(
            text.contains("        [b]\n      - x=1\n      + x=2\n"),
            "{text}"
        );
        assert!(
            !text.contains("[a]"),
            "unchanged sections are left out: {text}"
        );
    }

    #[test]
    fn a_new_section_is_added_once_with_its_lines() {
        let plan = wslconfig_plan(
            Some("[wsl2]\nmemory=8GB\n"),
            "[wsl2]\nmemory=8GB\n[experimental]\nautoMemoryReclaim=gradual\n",
        );

        let text = render_plan(&plan, Lang::En);

        assert!(
            text.contains("      + [experimental]\n      + autoMemoryReclaim=gradual\n"),
            "{text}"
        );
        assert!(!text.contains("[wsl2]"), "{text}");
    }

    /// Undoing a fix that appended a section removes it: the removed lines
    /// belong to that section, not to the one above it.
    #[test]
    fn undoing_an_appended_section_shows_it_removed_with_its_lines() {
        let undo = UndoPlan {
            id: 1,
            check_id: "wslconfig-memory".into(),
            steps: wslconfig_plan(
                Some("[experimental]\nautoMemoryReclaim=gradual\n"),
                "[experimental]\nautoMemoryReclaim=gradual\n[wsl2]\nmemory=8GB\n",
            )
            .steps,
            skipped: vec![],
        };

        let text = render_undo_plan(&undo, Lang::En);

        assert!(
            text.contains("      - [wsl2]\n      - memory=8GB\n"),
            "{text}"
        );
        assert!(!text.contains("[experimental]"), "{text}");
    }

    /// A file saved by Windows tools may start with a BOM before `[wsl2]`.
    #[test]
    fn a_section_after_a_bom_is_still_shown_as_context() {
        let plan = wslconfig_plan(
            Some("\u{feff}[wsl2]\r\nswap=0\r\nmemory=4GB\r\n"),
            "\u{feff}[wsl2]\r\nswap=0\r\nmemory=8GB\r\n",
        );

        let text = render_plan(&plan, Lang::En);

        assert!(
            text.contains("        [wsl2]\n      - memory=4GB\n"),
            "{text}"
        );
        assert!(
            !text.contains('\u{feff}'),
            "no invisible BOM in the preview"
        );
    }

    /// Only the file's own BOM (before its first line) is left out of the
    /// preview; a BOM starting any later line is shown, so a line cannot hide
    /// that it differs. (Spec hardening-2 A3.)
    #[test]
    fn a_bom_is_hidden_only_at_the_start_of_the_file() {
        let first_line = render_plan(
            &wslconfig_plan(
                Some("\u{feff}[wsl2]\r\nmemory=4GB\r\n"),
                "\u{feff}[experimental]\r\nautoMemoryReclaim=gradual\r\n",
            ),
            Lang::En,
        );
        let later_line = render_plan(
            &wslconfig_plan(
                Some("[wsl2]\r\n\u{feff}memory=4GB\r\n"),
                "[wsl2]\r\n\u{feff}memory=8GB\r\n",
            ),
            Lang::En,
        );
        let later_header = render_plan(
            &wslconfig_plan(
                Some("[a]\r\nx=1\r\n\u{feff}[wsl2]\r\nmemory=4GB\r\n"),
                "[a]\r\nx=1\r\n\u{feff}[wsl2]\r\nmemory=8GB\r\n",
            ),
            Lang::En,
        );
        let two_boms = render_plan(
            &wslconfig_plan(Some("\u{feff}\u{feff}a=1\r\n"), "\u{feff}\u{feff}a=2\r\n"),
            Lang::En,
        );

        for text in [&first_line, &later_line, &later_header, &two_boms] {
            assert!(!text.contains('\u{feff}'), "no raw BOM: {text:?}");
        }
        assert!(first_line.contains("      - [wsl2]\n"), "{first_line}");
        assert!(
            later_line.contains(r"      - \u{feff}memory=4GB"),
            "{later_line}"
        );
        assert!(
            later_header.contains(r"        \u{feff}[wsl2]"),
            "{later_header}"
        );
        assert!(two_boms.contains(r"      - \u{feff}a=1"), "{two_boms}");
    }

    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    /// Lines shared at the start and end stay out of the table; when what is
    /// left is too big for it, old lines are listed and then new ones. (Kept
    /// small: even without these guards the table here stays under 100 MB.)
    #[test]
    fn a_large_file_is_diffed_without_a_quadratic_table() {
        let old: Vec<String> = (0..3000).map(|i| format!("k{i}=1")).collect();
        let one_edit: Vec<String> = old
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if i == 1500 {
                    "k1500=2".into()
                } else {
                    l.clone()
                }
            })
            .collect();
        // Every odd line changes: a table would keep the even ones as common.
        let every_other: Vec<String> = old
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if i % 2 == 1 {
                    format!("{l}x")
                } else {
                    l.clone()
                }
            })
            .collect();

        let changed =
            |lines: Vec<Line>| lines.iter().filter(|l| !matches!(l, Line::Same(_))).count();

        let one = diff_lines(&refs(&old), &refs(&one_edit));
        let listed = diff_lines(&refs(&old), &refs(&every_other));

        assert_eq!(changed(one), 2, "only the edited line");
        // Line 0 is shared; lines 1..3000 (2999 each side) are past the cap.
        assert_eq!(changed(listed), 2 * 2999, "listed, not tabled");
    }

    /// The table's own result, in order, on small inputs (a removal, a
    /// moved line, additions on both sides of a common one, repeated lines,
    /// and empty sides).
    #[test]
    fn the_table_finds_a_shortest_edit_in_file_order() {
        let show = |old: &[&str], new: &[&str]| {
            table_diff(old, new)
                .iter()
                .map(|l| match l {
                    Line::Same(t) => format!("={t}"),
                    Line::Removed(t) => format!("-{t}"),
                    Line::Added(t) => format!("+{t}"),
                })
                .collect::<Vec<_>>()
                .join(" ")
        };

        assert_eq!(
            show(&["a", "b", "c"], &["b", "x", "c", "a"]),
            "-a =b +x =c +a"
        );
        assert_eq!(show(&["k", "v"], &["v", "k"]), "-k =v +k");
        assert_eq!(show(&["p", "q"], &["y", "p", "z"]), "+y =p -q +z");
        // Reads the end of a row next to the start of the next one: a table
        // whose rows overlap gets this wrong.
        assert_eq!(show(&["a", "a", "a"], &["a", "b"]), "=a -a -a +b");
        assert_eq!(show(&[], &["n"]), "+n");
        assert_eq!(show(&["o"], &[]), "-o");
        assert_eq!(show(&[], &[]), "");
    }

    #[test]
    fn a_new_file_shows_every_line_as_added_in_korean() {
        let plan = wslconfig_plan(None, "[wsl2]\r\nmemory=8GB\r\n");

        let text = render_plan(&plan, Lang::Ko);

        assert!(text.contains("새로 만들기"), "{text}");
        assert!(
            text.contains("+ [wsl2]") && text.contains("+ memory=8GB"),
            "{text}"
        );
        assert!(
            !text.contains('\r'),
            "carriage returns must not reach the terminal"
        );
    }

    #[test]
    fn undoing_a_file_edit_shows_the_reverse_lines() {
        let undo = UndoPlan {
            id: 2,
            check_id: "wslconfig-memory".into(),
            steps: wslconfig_plan(Some("a=1\n"), "a=2\n").steps,
            skipped: vec![],
        };

        let text = render_undo_plan(&undo, Lang::En);

        assert!(text.contains("- a=2") && text.contains("+ a=1"), "{text}");
    }

    /// On undo the key comes from the journal; a forged one must not rewrite
    /// the preview line the user confirms.
    #[test]
    fn a_git_key_from_the_journal_is_escaped_in_the_undo_preview() {
        let undo = UndoPlan {
            id: 1,
            check_id: "git-autocrlf".into(),
            steps: vec![Step::SetGitConfig {
                scope: GitScope::System,
                repo: None,
                key: "core.fsmonitor\x1b[2K\rcore.autocrlf".into(),
                from: Some("true".into()),
                to: "input".into(),
            }],
            skipped: vec![],
        };

        let text = render_undo_plan(&undo, Lang::En);

        assert!(!text.contains('\x1b') && !text.contains('\r'), "{text:?}");
        assert!(
            text.contains(r"core.fsmonitor\x1b[2K\rcore.autocrlf"),
            "{text}"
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
