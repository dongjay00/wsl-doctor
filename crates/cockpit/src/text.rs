//! Screen text in English and Korean.

use doctor::render::Lang;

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

pub(crate) fn key_hints(lang: Lang) -> &'static str {
    t(lang, "1/2/Tab tabs  q quit", "1/2/Tab 탭  q 종료")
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
