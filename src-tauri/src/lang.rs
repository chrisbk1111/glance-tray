//! 어느 언어로 보일지 정한다.
//! 문구는 화면과 함께 쓰는 src/strings.js 한 곳에 있다. 화면에는 정한 언어를 설정과 함께 알려 준다(lib.rs의 for_screen).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static KOREAN: AtomicBool = AtomicBool::new(true);

/// choice: 설정의 lang. "ko" | "en" | "auto"(Windows 표시 언어를 따른다)
pub fn choose(choice: &str) {
    KOREAN.store(is_korean(choice, windows_language()), Relaxed);
}

/// 지금 언어: "ko" | "en"
pub fn now() -> &'static str {
    if KOREAN.load(Relaxed) { "ko" } else { "en" }
}

/// Windows가 한국어면 한국어, 그 밖에는 모두 영어. windows: 언어 번호(LANGID), 아래 10비트가 언어이고 나머지는 지역이다.
fn is_korean(choice: &str, windows: u16) -> bool {
    match choice {
        "ko" => true,
        "en" => false,
        _ => windows & 0x3ff == 0x12,
    }
}

#[cfg(windows)]
fn windows_language() -> u16 {
    unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() }
}
#[cfg(not(windows))]
fn windows_language() -> u16 {
    0
}

/// strings.js에서 이름으로 찾은 문구. {n}처럼 채울 자리는 부르는 쪽에서 바꾼다.
pub fn tr(key: &'static str) -> &'static str {
    static TEXT: OnceLock<HashMap<String, [String; 2]>> = OnceLock::new();
    let all = TEXT.get_or_init(|| {
        let file = include_str!("../../src/strings.js");
        let list = file.find('{').zip(file.rfind('}')).map_or("{}", |(a, b)| &file[a..=b]);
        serde_json::from_str(list).unwrap_or_default()
    });
    all.get(key).map_or(key, |both| &both[if KOREAN.load(Relaxed) { 0 } else { 1 }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_windows_unless_chosen() {
        // 한국어(대한민국), 영어(미국·영국), 일본어, 중국어(간체)
        for (windows, korean) in [(0x0412, true), (0x0409, false), (0x0809, false), (0x0411, false), (0x0804, false), (0, false)] {
            assert_eq!(is_korean("auto", windows), korean, "{windows:#x}");
            assert!(is_korean("ko", windows) && !is_korean("en", windows));
        }
    }

    #[test]
    fn strings_file_is_readable() {
        // 켤 때의 언어는 한국어다. 다른 시험과 함께 돌므로 여기서 언어를 바꾸지 않는다.
        assert_eq!((now(), tr("menu.quit"), tr("없는 이름")), ("ko", "종료", "없는 이름"));
    }
}
