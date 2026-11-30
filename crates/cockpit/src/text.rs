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
