//! Screen text in English and Korean.

use doctor::render::Lang;

use crate::app::{Action, NoFix, Notice, Outcome, Tab};

/// Picks the English or Korean text.
pub(crate) fn t<'a>(lang: Lang, en: &'a str, ko: &'a str) -> &'a str {
    match lang {
        Lang::En => en,
        Lang::Ko => ko,
    }
}

pub(crate) fn tab_live(lang: Lang) -> &'static str {
    t(lang, "Live", "실시간")
}

pub(crate) fn tab_doctor(lang: Lang) -> &'static str {
    t(lang, "Doctor", "진단")
}

/// The keys that do something on `tab`.
pub(crate) fn key_hints(lang: Lang, tab: Tab) -> &'static str {
    match tab {
        Tab::Live => t(
            lang,
            "1/2/Tab tabs  u undo  r recheck  q quit",
            "1/2 탭  u 되돌리기  r 재진단  q 종료",
        ),
        Tab::Doctor => t(
            lang,
            "1/2/Tab tabs  ↑↓ select  f fix  u undo  r recheck  q quit",
            "1/2 탭  ↑↓ 선택  f 고치기  u 되돌리기  r 재진단  q 종료",
        ),
    }
}

pub(crate) fn too_small(lang: Lang) -> String {
    let (w, h) = crate::view::MIN_SIZE;
    match lang {
        Lang::En => format!("The terminal is too small (at least {w}x{h})."),
        Lang::Ko => format!("터미널이 너무 작습니다 (최소 {w}x{h})."),
    }
}

pub(crate) fn collecting(lang: Lang) -> &'static str {
    t(lang, "collecting…", "수집 중…")
}

pub(crate) fn memory(lang: Lang) -> &'static str {
    t(lang, "Memory", "메모리")
}

pub(crate) fn cache(lang: Lang) -> &'static str {
    t(lang, "Cache", "캐시")
}

pub(crate) fn swap(lang: Lang) -> &'static str {
    t(lang, "Swap", "스왑")
}

pub(crate) fn cpu(_lang: Lang) -> &'static str {
    "CPU"
}

/// The part of a graph label that says how far back it goes.
pub(crate) fn graph_label_marker(lang: Lang) -> &'static str {
    t(lang, "1 min", "1분")
}

/// `Memory 1 min` / `메모리 1분`.
pub(crate) fn memory_graph(lang: Lang) -> String {
    format!("{} {}", memory(lang), graph_label_marker(lang))
}

/// `CPU 1 min` / `CPU 1분`.
pub(crate) fn cpu_graph(lang: Lang) -> String {
    format!("{} {}", cpu(lang), graph_label_marker(lang))
}

/// `now 38%  peak 52%` / `지금 38%  최고 52%`.
pub(crate) fn now_and_peak(lang: Lang, now: u8, peak: u8) -> String {
    match lang {
        Lang::En => format!("now {now}%  peak {peak}%"),
        Lang::Ko => format!("지금 {now}%  최고 {peak}%"),
    }
}

pub(crate) fn disk(lang: Lang) -> &'static str {
    t(lang, "Disk (/)", "디스크 (/)")
}

pub(crate) fn no_swap(lang: Lang) -> &'static str {
    t(lang, "no swap", "스왑 없음")
}

pub(crate) fn unavailable(lang: Lang) -> &'static str {
    t(lang, "unavailable", "확인 불가")
}

pub(crate) fn top_processes(lang: Lang) -> &'static str {
    t(
        lang,
        "Processes using the most memory (RSS)",
        "메모리를 많이 쓰는 프로세스 (RSS)",
    )
}

pub(crate) fn name(lang: Lang) -> &'static str {
    t(lang, "NAME", "이름")
}

pub(crate) fn checking(lang: Lang) -> &'static str {
    t(lang, "checking…", "진단 중…")
}

/// Printed on the plain terminal before remedy collects its snapshot.
pub(crate) fn checking_now(lang: Lang) -> &'static str {
    t(lang, "Checking…", "확인 중…")
}

/// `checked 14:02:31`, or just `checked` when the time is unknown.
pub(crate) fn checked(lang: Lang, at: Option<&str>) -> String {
    let word = t(lang, "checked", "진단 시각");
    match at {
        Some(at) => format!("{word} {at}"),
        None => t(lang, "checked", "진단 완료").to_owned(),
    }
}

/// The status when a call into Windows timed out during the run.
pub(crate) fn windows_timed_out(lang: Lang) -> &'static str {
    t(lang, "Windows timed out", "Windows 시간 초과")
}

/// `check failed: <reason>`; the caller escapes the reason.
pub(crate) fn check_failed(lang: Lang, reason: &str) -> String {
    match lang {
        Lang::En => format!("check failed: {reason}"),
        Lang::Ko => format!("진단 실패: {reason}"),
    }
}

pub(crate) fn evidence_label(lang: Lang) -> &'static str {
    t(lang, "evidence: ", "근거: ")
}

pub(crate) fn action_label(lang: Lang) -> &'static str {
    t(lang, "action:   ", "조치: ")
}

pub(crate) fn fixable(lang: Lang) -> &'static str {
    t(
        lang,
        "[f] wsl-doctor can fix this",
        "[f] wsl-doctor로 고칠 수 있음",
    )
}

pub(crate) fn press_enter(lang: Lang) -> &'static str {
    t(
        lang,
        "Press Enter to return to wsl-doctor…",
        "Enter를 누르면 wsl-doctor로 돌아갑니다…",
    )
}

pub(crate) fn memory_prompt(lang: Lang) -> &'static str {
    t(
        lang,
        "Memory limit for WSL (e.g. 8GB; empty to cancel): ",
        "WSL 메모리 한도 (예: 8GB, 비우면 취소): ",
    )
}

pub(crate) fn cancelled(lang: Lang) -> &'static str {
    t(
        lang,
        "Cancelled; nothing was changed.",
        "취소했습니다. 아무것도 바꾸지 않았습니다.",
    )
}

/// The one-line result of the last action.
pub(crate) fn notice(lang: Lang, notice: &Notice) -> String {
    match notice {
        Notice::NoFix { check_id, why } => {
            let id = check_id.unwrap_or("");
            match (lang, why) {
                (Lang::En, NoFix::Checking) => "f: wait for the check to finish".into(),
                (Lang::En, NoFix::NoResults) => "f: no results yet; press r to check".into(),
                (Lang::En, NoFix::Unknown) => {
                    format!("f: {id} could not be checked; press r to check again")
                }
                (Lang::En, NoFix::AlreadyOk) => format!("f: {id} is already fine"),
                (Lang::En, NoFix::NotFixable) => {
                    format!("f: {id} has no fix here; see the action text")
                }
                (Lang::Ko, NoFix::Checking) => "f: 진단이 끝날 때까지 기다려 주세요".into(),
                (Lang::Ko, NoFix::NoResults) => "f: 아직 결과가 없습니다. r로 진단하세요".into(),
                (Lang::Ko, NoFix::Unknown) => {
                    format!("f: {id}은(는) 확인하지 못했습니다. r로 다시 진단하세요")
                }
                (Lang::Ko, NoFix::AlreadyOk) => format!("f: {id}은(는) 이미 괜찮습니다"),
                (Lang::Ko, NoFix::NotFixable) => {
                    format!("f: {id}은(는) 여기서 고칠 수 없습니다. 조치 문구를 보세요")
                }
            }
        }
        Notice::Flow { action, outcome } => {
            let what = match action {
                Action::Fix { check_id, .. } => format!("fix {check_id}"),
                Action::Undo => "undo".into(),
            };
            let how = match (lang, outcome) {
                (Lang::En, Outcome::Done) => "finished",
                (Lang::En, Outcome::Declined) => "not applied (you said no)",
                (Lang::En, Outcome::Failed) => "refused or failed",
                (Lang::En, Outcome::Cancelled) => "cancelled",
                (Lang::En, Outcome::NotRun) => "not run (could not leave the TUI)",
                (Lang::Ko, Outcome::Done) => "끝남",
                (Lang::Ko, Outcome::Declined) => "적용 안 함 (거절)",
                (Lang::Ko, Outcome::Failed) => "거부되었거나 실패",
                (Lang::Ko, Outcome::Cancelled) => "취소",
                (Lang::Ko, Outcome::NotRun) => "실행 안 함 (TUI에서 나가지 못함)",
            };
            format!("{what}: {how}")
        }
    }
}
