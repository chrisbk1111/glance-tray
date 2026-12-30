//! 카드에 해당하는 프로그램 창 하나를 닫는다. 브라우저 탭은 closetab.rs가 닫는다.
//!
//! 창의 X를 누른 것과 똑같이 닫아 달라고 부탁만 하고(WM_CLOSE), 프로세스를 강제로 끝내지 않는다.
//! 같은 프로그램으로 영상을 여러 개 켜 두었으면 누른 카드의 창만 닫는다. 어느 창인지 정해지지 않으면 아무것도 닫지 않는다.
//!
//! 어느 창인지는 이 순서로 알아낸다.
//! 1. 창이 하나이고 재생도 하나
//! 2. 창 제목에 재생 제목이 들어 있는 창이 딱 하나
//! 3. 다른 카드의 창을 제목으로 모두 찾고 나니 하나만 남음
//! 4. 재생을 잠깐 멈췄을 때 소리가 끊긴 프로세스의 창이 딱 하나
//!
//! Microsoft Store 앱(UWP)의 창은 앱이 아니라 ApplicationFrameHost.exe가 갖고 있다. 그 겉창에 적힌 앱 ID와
//! 안쪽 창의 프로세스가 이 앱인 것만 고르고, 겉창을 닫으면 Windows가 앱을 정상적으로 끝낸다.

use crate::audio::{self, Source};
use crate::media::{self, Card};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, BSTR};

/// 화면에 돌려주는 결과
pub const DONE: &str = "done";
pub const MISSING: &str = "missing";
/// 창이 여럿인데 어느 것이 이 카드의 창인지 모름. 아무것도 닫지 않았다.
pub const UNKNOWN: &str = "unknown";
/// 닫아 달라고 했지만 창이 그대로 있음 (저장할지 묻는 경우 등)
pub const CONFIRM: &str = "confirm";
/// 창은 닫혔는데 재생이 계속됨
pub const PLAYING: &str = "playing";
/// 닫을 창이 없음 (알림 영역에만 있는 프로그램)
pub const NO_WINDOW: &str = "nowindow";
/// 탭 목록(Zen 사이드바)이 접혀 있어 확인할 수 없음. 펼치면 닫을 수 있다.
pub const HIDDEN: &str = "hidden";
/// 찾았지만 닫을 수 없는 탭: Zen 필수 탭 | 접은 폴더·다른 공간에 있는 탭
pub const ESSENTIAL: &str = "essential";
pub const AWAY: &str = "away";
/// 어느 탭인지 확실하지 않음. 아무것도 닫지 않았다.
pub const UNSURE: &str = "unsure";

const FRAME: &str = "ApplicationFrameWindow";
const CORE: &str = "Windows.UI.Core.CoreWindow";

/// 끄면 작업 표시줄까지 사라지는 탐색기와 이 앱 자신은 끄지 않는다
fn allowed(source: &Source) -> bool {
    let me = std::env::current_exe().ok().and_then(|p| p.to_str().map(str::to_ascii_lowercase));
    source.exe().map(str::to_ascii_lowercase).is_none_or(|p| !p.ends_with("\\explorer.exe") && Some(&p) != me.as_ref())
}

pub fn program(source: &Source, title: &str, artist: &str, playing: bool) -> &'static str {
    // 브라우저는 탭 하나 때문에 통째로 끄지 않는다
    if (source.browser && !source.web) || !allowed(source) {
        return MISSING;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let wins = windows(source);
    if wins.is_empty() {
        return if source.processes().is_empty() { MISSING } else { NO_WINDOW };
    }
    let cards = media::cards(source.id());
    let mine = cards.iter().position(|c| c.title == title && c.artist == artist);
    let others: Vec<&str> = cards.iter().enumerate().filter(|(i, _)| Some(*i) != mine).map(|(_, c)| c.title.as_str()).collect();
    let titles: Vec<&str> = wins.iter().map(|w| w.title.as_str()).collect();

    let mut paused = None;
    let found = pick(&titles, title, &others).or_else(|| {
        // 제목이 같은 재생이 둘이면 어느 쪽을 멈춰야 할지도 모른다
        let card = cards.get(mine?).filter(|c| c.playing && !others.contains(&title))?;
        let i = by_sound(&wins, card)?;
        paused = Some(card);
        Some(i)
    });
    let Some(win) = found.map(|i| &wins[i]) else { return UNKNOWN };

    let count = || media::cards(source.id()).iter().filter(|c| c.playing).count();
    let before = if playing && paused.is_none() { count() } else { 0 };
    // 관리자 권한으로 켠 프로그램에는 부탁을 보낼 수 없다
    let asked = unsafe { PostMessageW(Some(win.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok();
    if !asked || !wait(30, || closed(win, &windows(source))) {
        // 어느 창인지 알아보려고 멈췄던 재생을 되돌린다
        if let Some(card) = paused {
            card.play(true);
        }
        return if asked { CONFIRM } else { MISSING };
    }
    // 창이 사라진 뒤에도 앱이 정리하는 동안 재생 중으로 남아 있을 수 있다
    let ended = || win.pid.is_some_and(|pid| !source.processes().contains(&pid));
    if before == 0 || wait(40, || ended() || count() < before) { DONE } else { PLAYING }
}

/// 0.1초마다 확인하며 기다린다
fn wait(tries: u32, mut check: impl FnMut() -> bool) -> bool {
    (0..tries).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        check()
    })
}

/* ---------- 이 프로그램의 창 ---------- */

#[derive(Clone, Debug, PartialEq)]
struct Win {
    hwnd: isize,
    /// 내용을 그리는 프로세스. Store 앱의 겉창에서 안쪽 창을 찾지 못하면 None.
    pid: Option<u32>,
    title: String,
    frame: bool,
    /// 보이지 않게 가려 둔 창 (다른 가상 데스크톱 등)
    cloaked: bool,
}

impl Win {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }
}

/// 닫아 달라고 한 창이 지금 목록에 없으면 닫힌 것이다. Store 앱은 닫은 겉창을 없애지 않고 가려만 두기도 한다.
fn closed(win: &Win, now: &[Win]) -> bool {
    now.iter().find(|w| w.hwnd == win.hwnd).is_none_or(|w| win.frame && w.cloaked && !win.cloaked)
}

/// 겉창이 이 앱의 것인지. 알아낸 ID가 하나라도 다르면 다른 앱의 창이다.
fn owns_frame(app: &str, host: &str, window_id: Option<&str>, core_id: Option<&str>) -> bool {
    let ids: Vec<&str> = window_id.into_iter().chain(core_id).collect();
    host.to_ascii_lowercase().ends_with("\\applicationframehost.exe")
        && !ids.is_empty()
        && ids.iter().all(|id| id.eq_ignore_ascii_case(app))
}

/// 사용자가 따로 여닫는 창들. 작업 표시줄에 나오는 창이 하나도 없으면 보이는 창 전부.
fn windows(source: &Source) -> Vec<Win> {
    let mut main = Vec::new();
    let mut rest = Vec::new();
    let mut cores = Vec::new();
    for hwnd in all_windows(None) {
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            continue;
        }
        let class = class(hwnd);
        let pid = pid_of(hwnd);
        let mut win = Win { hwnd: hwnd.0 as isize, pid: Some(pid), title: text(hwnd), frame: false, cloaked: cloak(hwnd) != 0 };
        if class == FRAME {
            let core = all_windows(Some(hwnd)).into_iter().find(|h| self::class(h.to_owned()) == CORE).map(pid_of);
            let core_id = core.and_then(audio::app_id);
            if audio::path(pid).is_some_and(|host| owns_frame(source.id(), &host, window_app_id(hwnd).as_deref(), core_id.as_deref())) {
                win.frame = true;
                win.pid = core;
                main.push(win);
            }
        } else if source.owns_window(hwnd, pid) {
            if class == CORE {
                // 최소화한 Store 앱은 안쪽 창이 겉창에서 떨어져 나온다. 닫는 것은 겉창이다.
                cores.push(pid);
            } else if let Some(listed) = listed(hwnd, &win.title) {
                if listed { main.push(win) } else { rest.push(win) }
            }
        }
    }
    let mut loose = main.iter_mut().filter(|w| w.frame && w.pid.is_none());
    if let (Some(frame), None, [pid]) = (loose.next(), loose.next(), cores.as_slice()) {
        frame.pid = Some(*pid);
    }
    if main.is_empty() { rest } else { main }
}

/// 작업 표시줄에 나오는 창인지. 닫을 대상이 될 수 없으면 None.
fn listed(hwnd: HWND, title: &str) -> Option<bool> {
    unsafe {
        // 다른 창에 딸린 창(대화 상자 등)은 주인이 닫히면 같이 닫힌다.
        // 주인이 숨은 창이면(작업 표시줄에 안 뜨는 창, 델파이 프로그램 등) 이 창이 본 창이다.
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| IsWindowVisible(owner).as_bool()) {
            return None;
        }
        let mut r = RECT::default();
        let empty = GetWindowRect(hwnd, &mut r).is_err() || r.right <= r.left || r.bottom <= r.top;
        // 1: 앱이 스스로 가린 창. 다른 가상 데스크톱에 있는 창(2)은 사용자가 쓰는 창이다.
        if (empty && !IsIconic(hwnd).as_bool()) || cloak(hwnd) & 1 != 0 {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let side = ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0;
        Some(!title.trim().is_empty() && (ex & WS_EX_APPWINDOW.0 != 0 || !side))
    }
}

pub fn all_windows(parent: Option<HWND>) -> Vec<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HWND>)).push(hwnd) };
        BOOL(1)
    }
    let mut out: Vec<HWND> = Vec::new();
    let to = LPARAM(std::ptr::addr_of_mut!(out) as isize);
    unsafe {
        match parent {
            Some(p) => _ = EnumChildWindows(Some(p), Some(visit), to),
            None => _ = EnumWindows(Some(visit), to),
        }
    }
    out
}

pub fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn text(hwnd: HWND) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn cloak(hwnd: HWND) -> u32 {
    let mut v = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, std::ptr::addr_of_mut!(v).cast(), 4) };
    v
}

/// 창에 적힌 앱 ID (작업 표시줄이 창을 묶을 때 쓰는 것)
pub fn window_app_id(hwnd: HWND) -> Option<String> {
    let value = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd).ok()?.GetValue(&PKEY_AppUserModel_ID).ok()? };
    BSTR::try_from(&value).ok().map(|s| s.to_string()).filter(|s| !s.is_empty())
}

/// 이 앱 ID가 적힌 보이는 창들의 프로세스
pub fn windows_of(app_id: &str) -> Vec<u32> {
    let shown = |h: &HWND| unsafe { IsWindowVisible(*h) }.as_bool();
    let ours = |h: &HWND| window_app_id(*h).is_some_and(|id| id.eq_ignore_ascii_case(app_id));
    let mut pids: Vec<u32> = all_windows(None).into_iter().filter(shown).filter(ours).map(pid_of).collect();
    pids.sort();
    pids.dedup();
    pids
}

/* ---------- 어느 창인지 고르기 ---------- */

/// 창 제목들에서 이 재생의 창. others는 같은 프로그램의 다른 재생들.
fn pick(windows: &[&str], title: &str, others: &[&str]) -> Option<usize> {
    if windows.len() == 1 && others.is_empty() {
        return Some(0);
    }
    if title.trim().is_empty() || others.contains(&title) {
        return None;
    }
    let all: Vec<&str> = others.iter().copied().chain([title]).collect();
    match fitting(windows, title, &all).as_slice() {
        [one] => Some(*one),
        // 재생마다 창이 하나씩이고 나머지 재생의 창을 모두 찾았으면 남은 창이다
        [] if windows.len() == all.len() => {
            let mut left: Vec<usize> = (0..windows.len()).collect();
            for other in others {
                let [one] = fitting(windows, other, &all)[..] else { return None };
                left.retain(|i| *i != one);
            }
            <[usize; 1]>::try_from(left).ok().map(|[one]| one)
        }
        _ => None,
    }
}

/// 제목이 맞는 창들. "영상 1"을 찾을 때 "영상 1 - 2부"를 재생하는 창은 뺀다.
fn fitting(windows: &[&str], title: &str, all: &[&str]) -> Vec<usize> {
    let longer = |w: &str| all.iter().any(|t| t.chars().count() > title.chars().count() && fits(w, t));
    (0..windows.len()).filter(|i| fits(windows[*i], title) && !longer(windows[*i])).collect()
}

/// 창 제목이 "재생 제목", "재생 제목.mp4 - 앱 이름", "가수 - 재생 제목" 같은 모양인지. 파일 확장자는 어느 쪽에 있어도 된다.
fn fits(window: &str, title: &str) -> bool {
    const BETWEEN: [&str; 5] = [" - ", " — ", " – ", " | ", " · "];
    let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let (window, title) = (plain(window), plain(title));
    let name = without_extension(&title);
    if name.is_empty() {
        return false;
    }
    let starts = |s: &str| s.is_empty() || BETWEEN.iter().any(|b| s.starts_with(b));
    window.match_indices(name).any(|(at, _)| {
        let (left, right) = (&window[..at], &window[at + name.len()..]);
        let left_ok = !left.chars().any(char::is_alphanumeric) || BETWEEN.iter().any(|b| left.ends_with(b));
        let end = BETWEEN.iter().filter_map(|b| right.find(b)).min().unwrap_or(right.len());
        let extension = right[..end].strip_prefix('.').is_some_and(is_extension);
        left_ok && (starts(right) || extension)
    })
}

fn is_extension(s: &str) -> bool {
    (2..=4).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()) && s.bytes().any(|b| b.is_ascii_alphabetic())
}

fn without_extension(s: &str) -> &str {
    s.rsplit_once('.').filter(|(name, ext)| !name.is_empty() && is_extension(ext)).map_or(s, |(name, _)| name)
}

/// 재생을 잠깐 멈춰 보고 소리가 끊긴 창을 찾는다. 창마다 프로세스가 다를 때만. 못 찾으면 다시 재생한다.
fn by_sound(wins: &[Win], card: &Card) -> Option<usize> {
    let pids: Vec<u32> = wins.iter().map(|w| w.pid).collect::<Option<_>>()?;
    if (1..pids.len()).any(|i| pids[..i].contains(&pids[i])) {
        return None;
    }
    let sounding = || {
        let active = audio::sounding();
        pids.iter().map(|pid| active.contains(pid)).collect::<Vec<bool>>()
    };
    let before = sounding();
    if !before.contains(&true) || !card.play(false) {
        return None;
    }
    let mut found = None;
    wait(20, || {
        found = went_quiet(&before, &sounding());
        found.is_some()
    });
    // 우연히 같은 때에 다른 창이 멈춘 것이 아닌지 한 번 더 본다
    std::thread::sleep(Duration::from_millis(200));
    if found.is_none() || went_quiet(&before, &sounding()) != found {
        card.play(true);
        return None;
    }
    found
}

/// 소리가 나다가 끊긴 것이 딱 하나면 그것
fn went_quiet(before: &[bool], after: &[bool]) -> Option<usize> {
    let mut quiet = (0..before.len()).filter(|i| before[*i] && !after[*i]);
    quiet.next().filter(|_| quiet.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_title_shapes() {
        for window in [
            "여름 바다", "여름 바다 - Screenbox 미디어 플레이어", "여름 바다.mp4 - VLC media player", "가수 - 여름 바다", "▶ 여름  바다 | Player",
        ] {
            assert!(fits(window, "여름 바다"), "{window}");
            assert!(fits(window, "여름 바다.MKV"), "{window}");
        }
        assert!(fits("Vol.2 - Player", "Vol.2"));
        for window in ["", "Screenbox 미디어 플레이어", "여름 바다 2", "한여름 바다 - Player", "여름 바다.mp4.part - Player", "여름 바다.긴확장자 - Player"] {
            assert!(!fits(window, "여름 바다"), "{window}");
        }
        assert!(!fits("Vol.3 - Player", "Vol.2") && !fits("무엇이든", ""));
    }

    #[test]
    fn picks_only_the_card_window() {
        let two = ["여름 바다 - Player", "겨울 숲.mp4 - Player"];
        assert_eq!(pick(&two, "겨울 숲", &["여름 바다"]), Some(1));
        assert_eq!(pick(&two, "여름 바다.mp4", &["겨울 숲"]), Some(0));
        // 창도 재생도 하나면 제목을 보지 않는다
        assert_eq!(pick(&["Player"], "여름 바다", &[]), Some(0));
        // 창은 하나인데 재생이 둘이면 제목이 맞아야 한다
        assert_eq!(pick(&["Player"], "여름 바다", &["겨울 숲"]), None);
        assert_eq!(pick(&["여름 바다 - Player"], "겨울 숲", &["여름 바다"]), None);
        // 다른 재생의 창을 모두 알면 남은 창
        assert_eq!(pick(&["Player", "여름 바다 - Player"], "겨울 숲", &["여름 바다"]), Some(0));
        // 재생하지 않는 창이 더 있으면 남은 창이라고 할 수 없다
        assert_eq!(pick(&["Player", "설정", "여름 바다 - Player"], "겨울 숲", &["여름 바다"]), None);
        // 짧은 제목이 긴 제목의 앞부분일 때
        let parts = ["영상 1 - 2부 - Player", "영상 1 - Player"];
        assert_eq!(pick(&parts, "영상 1", &["영상 1 - 2부"]), Some(1));
        assert_eq!(pick(&parts, "영상 1 - 2부", &["영상 1"]), Some(0));
    }

    #[test]
    fn never_guesses() {
        assert_eq!(pick(&["Player", "Player"], "여름 바다", &["겨울 숲"]), None);
        assert_eq!(pick(&["여름 바다 - Player", "여름 바다 - Player"], "여름 바다", &["여름 바다"]), None);
        assert_eq!(pick(&["여름 바다 - Player", "Player"], "여름 바다", &["여름 바다"]), None);
        assert_eq!(pick(&["A", "B"], "", &[]), None);
        assert_eq!(pick(&[], "여름 바다", &[]), None);
    }

    #[test]
    fn sound_must_stop_in_one_window() {
        assert_eq!(went_quiet(&[true, true], &[true, false]), Some(1));
        assert_eq!(went_quiet(&[true, false], &[false, false]), Some(0));
        assert_eq!(went_quiet(&[true, true], &[false, false]), None);
        assert_eq!(went_quiet(&[true, false], &[true, false]), None);
        assert_eq!(went_quiet(&[false, true], &[true, true]), None);
    }

    #[test]
    fn frame_belongs_to_exactly_this_app() {
        const APP: &str = "Vendor.Player_1!App";
        const HOST: &str = r"C:\WINDOWS\system32\ApplicationFrameHost.exe";
        assert!(owns_frame(APP, HOST, Some(APP), Some("vendor.player_1!app")));
        assert!(owns_frame(APP, HOST, Some(APP), None));      // 최소화하면 안쪽 창이 떨어져 나간다
        assert!(owns_frame(APP, HOST, None, Some(APP)));
        assert!(!owns_frame(APP, HOST, None, None));
        assert!(!owns_frame(APP, HOST, Some("Other.App_2!App"), None));
        assert!(!owns_frame(APP, HOST, Some(APP), Some("Other.App_2!App")));
        assert!(!owns_frame(APP, r"C:\Other\host.exe", Some(APP), Some(APP)));
    }

    #[test]
    fn closed_window_is_gone_or_put_away() {
        let win = |hwnd, frame, cloaked| Win { hwnd, pid: Some(1), title: String::new(), frame, cloaked };
        assert!(closed(&win(1, true, false), &[win(2, true, false)]));
        assert!(closed(&win(1, true, false), &[win(1, true, true)]));
        assert!(!closed(&win(1, true, false), &[win(1, true, false)]));
        // 다른 가상 데스크톱에 있던 창은 처음부터 가려져 있으므로 사라져야 닫힌 것이다
        assert!(!closed(&win(1, true, true), &[win(1, true, true)]));
        assert!(!closed(&win(1, false, false), &[win(1, false, true)]));
    }

    /// 시험용 창을 띄운 데스크톱에서만 돌린다: QUIT_APP=exe 경로, QUIT_TITLE=재생 제목
    #[test]
    #[ignore = "시험용 창 프로그램에 닫기 요청을 보낸다"]
    fn live_close() {
        let source = Source::resolve(&std::env::var("QUIT_APP").unwrap());
        println!("RESULT={}", program(&source, &std::env::var("QUIT_TITLE").unwrap(), "", false));
    }

    /// 켜져 있는 Store 앱의 창을 찾기만 한다: QUIT_APP=앱 ID
    #[test]
    #[ignore = "켜져 있는 앱의 창을 읽기만 한다"]
    fn live_windows() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let source = Source::resolve(&std::env::var("QUIT_APP").unwrap());
        for w in windows(&source) {
            println!("name={:?} {:x} pid={:?} frame={} cloaked={}", source.name, w.hwnd, w.pid, w.frame, w.cloaked);
        }
    }
}
