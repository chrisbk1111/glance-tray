//! 확장 프로그램 없이 재생 중인 탭 하나만 닫는다.
//!
//! 브라우저의 접근성 정보에서 재생 제목에 맞는 탭을 찾는다. 딱 하나로 정해지지 않으면 아무것도 닫지 않는다.
//! - Chrome·Edge 계열: 그 탭의 닫기 버튼을 누른다. 뒤쪽 탭도 앞으로 가져오지 않고 닫힌다.
//! - Zen·Firefox 계열: 뒤쪽 탭에는 닫기 버튼이 없을 때가 많아, 잠깐 그 탭으로 바꾼 뒤 창에 닫기 명령을 보내고
//!   보던 탭으로 돌아온다. Zen 사이드바가 접혀 있으면(컴팩트 모드) 탭 목록이 접근성 정보에서 사라져, 어느 탭이
//!   골라져 있는지도 필수 탭인지도 알 수 없다. 그때는 닫지 않고, 사용자가 사이드바를 펼치기를 기다렸다 닫는다.
//! 페이지가 나가기 전에 확인을 받으면 탭이 닫히지 않으므로, 정말 사라졌는지 보고 결과를 알려 준다.

use crate::audio::Source;
use crate::chromium::{self, tab_score};
use crate::quit::{AWAY, DONE, ESSENTIAL, HIDDEN, MISSING, UNSURE};
use crate::siteicon::{artist_pages, automation, document_cache, gecko_documents, history, host_of, is_player_name, names_site};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern,
    TreeScope_Children, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_SelectionItemPatternId,
    UIA_TabItemControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APPCOMMAND};
use windows::core::BSTR;

const APPCOMMAND_CLOSE: isize = 31;
/// 사이드바가 펼쳐지기를 기다리는 시간. 화면의 안내 문구도 이만큼 떠 있다.
const OPEN_MS: u64 = 8000;

/// wait_open: 탭 목록이 접혀 있으면 펼칠 때까지 기다린다. 아니면 바로 HIDDEN을 돌려준다.
pub fn close(source: &Source, title: &str, artist: &str, playing: bool, wait_open: bool) -> &'static str {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Some(uia) = automation() else { return MISSING };
    if source.gecko {
        return gecko(&uia, source, title, artist, wait_open).unwrap_or(MISSING);
    }
    match chromium::target(&uia, source.windows(), &history(source), title, artist, playing) {
        Some(target) => if chromium(&uia, target) == Some(true) { DONE } else { MISSING },
        None => UNSURE,
    }
}

/* ---------- Chrome·Edge ---------- */

fn chromium(uia: &IUIAutomation, chromium::Target { tab, front }: chromium::Target) -> Option<bool> {
    let button = chromium::close_button(uia, &tab)?;
    if has_size(&button) {
        invoke(&button)?;
        return Some(wait(1500, || gone(&tab)));
    }
    // 세로 탭의 뒤쪽 탭은 앞으로 가져와야 버튼이 생긴다. 크기가 없는 버튼은 눌러도 아무 일이 없다.
    select(&tab)?;
    let closed = wait(300, || has_size(&button)) && invoke(&button).is_some() && wait(1500, || gone(&tab));
    if let Some(front) = front {
        select(&front);
    }
    Some(closed)
}

fn has_size(e: &IUIAutomationElement) -> bool {
    unsafe { e.CurrentBoundingRectangle() }.is_ok_and(|r| r.right > r.left && r.bottom > r.top)
}

fn invoke(e: &IUIAutomationElement) -> Option<()> {
    unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?.Invoke().ok() }
}

/* ---------- Zen·Firefox ---------- */

fn gecko(uia: &IUIAutomation, source: &Source, title: &str, artist: &str, wait_open: bool) -> Option<&'static str> {
    let docs = gecko_documents(uia, &document_cache(uia)?, source);
    let mut playing: Vec<_> = docs.iter().filter(|d| tab_score(&d.title, title) == 3).collect();
    if playing.is_empty() {
        // 탭 제목에 재생 제목이 없는 사이트(Twitch 등)
        let pages: Vec<_> = docs.iter().map(|d| (d.title.clone(), d.url.clone())).collect();
        playing = artist_pages(&pages, title, artist).into_iter().map(|i| &docs[i]).collect();
    }
    if playing.is_empty() {
        // "Hotmart Player"처럼 자기 이름만 알려 주는 끼워 넣은 플레이어. 제목에 사이트 이름이 섞여 있을 뿐인 다른 곡은 아니다.
        playing = docs.iter().filter(|d| host_of(&d.url).is_some_and(|h| names_site(title, &h) && is_player_name(title, &h))).collect();
    }
    // 제목이 같은 페이지가 여럿이어도 한 탭 안의 것이면 된다
    let mut found: Option<(IUIAutomationElement, HWND, &str)> = None;
    for doc in playing {
        let panel = above(uia, &doc.element, |e| {
            unsafe { e.CurrentAutomationId() }.is_ok_and(|id| id.to_string().starts_with("tabpanel-"))
        })?;
        match &found {
            Some((other, ..)) if !same(uia, other, &panel) => return Some(UNSURE),
            Some(_) => {}
            None => found = Some((panel, doc.window, &doc.title)),
        }
    }
    let Some((panel, window, name)) = found else { return Some(UNSURE) };
    // 탭 칸은 제목 글자로 이어져 있다. 아이콘만 보이는 탭(Zen 필수 탭 등)은 이어져 있지 않아 닫지 않는다.
    let label = || unsafe { panel.CurrentLabeledBy() }.ok();
    let Some(tab) = label().and_then(|l| above(uia, &l, |e| class(e).contains("tabbrowser-tab"))) else {
        let tabs = tabs(uia, window)?;
        if tabs.is_empty() {
            if !wait_open || !wait(OPEN_MS, || label().is_some() || tab_strip(uia, window).is_some()) {
                return Some(HIDDEN);
            }
            wait(500, || label().is_some());
            // 기다리는 동안 다른 페이지로 넘어갔을 수 있으니 처음부터 다시 찾는다
            return gecko(uia, source, title, artist, false);
        }
        let essential = |e: &IUIAutomationElement| {
            unsafe { e.CurrentName() }.is_ok_and(|n| tab_score(&n.to_string(), name) == 3)
                && above(uia, e, |e| unsafe { e.CurrentAutomationId() }.is_ok_and(|id| id == "zen-essentials")).is_some()
        };
        return Some(if tabs.iter().any(essential) { ESSENTIAL } else { AWAY });
    };
    let selected: Vec<_> = tabs(uia, window)?.into_iter().filter(is_selected).collect();
    // 탭을 여러 개 골라 두었으면 함께 닫힐 수 있다
    let [front] = &selected[..] else { return None };
    let is_front = same(uia, front, &tab);
    if !is_front {
        select(&tab)?;
        if !wait(1000, || is_selected(&tab) && class(&panel).contains("deck-selected")) {
            select(front);
            return None;
        }
    }
    let sent = unsafe {
        PostMessageW(Some(window), WM_APPCOMMAND, WPARAM(window.0 as usize), LPARAM(APPCOMMAND_CLOSE << 16)).is_ok()
    };
    let closed = sent && wait(1500, || !is_selected(&tab));
    // 닫히지 않았으면 나가기 전에 확인하는 창이 떠 있는 것이니 그 탭을 그대로 보여 둔다
    if closed && !is_front {
        select(front);
    }
    closed.then_some(DONE)
}

/// 창에 보이는 탭들. 탭 목록이 접혀 있으면 비어 있다.
fn tabs(uia: &IUIAutomation, window: HWND) -> Option<Vec<IUIAutomationElement>> {
    unsafe {
        let tab = VARIANT::from(UIA_TabItemControlTypeId.0);
        let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &tab).ok()?;
        let all = uia.ElementFromHandle(window).ok()?.FindAll(TreeScope_Descendants, &cond).ok()?;
        let all = (0..all.Length().ok()?).filter_map(|i| all.GetElement(i).ok());
        Some(all.filter(|e| class(e).contains("tabbrowser-tab")).collect())
    }
}

/// 탭 목록 칸. 웹 페이지까지 훑지 않도록 도구 모음 안에서만 찾아, 기다리는 동안 자주 불러도 가볍다.
fn tab_strip(uia: &IUIAutomation, window: HWND) -> Option<IUIAutomationElement> {
    unsafe {
        let id = |id: &str| uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(id))).ok();
        let toolbox = uia.ElementFromHandle(window).ok()?.FindFirst(TreeScope_Children, &id("navigator-toolbox")?).ok()?;
        toolbox.FindFirst(TreeScope_Descendants, &id("tabbrowser-tabs")?).ok()
    }
}

/* ---------- 공통 ---------- */

/// 자기 자신부터 위로 올라가며 찾는다
fn above(
    uia: &IUIAutomation, from: &IUIAutomationElement, wanted: impl Fn(&IUIAutomationElement) -> bool,
) -> Option<IUIAutomationElement> {
    let walker = unsafe { uia.RawViewWalker().ok()? };
    let mut at = from.clone();
    for _ in 0..300 {
        if wanted(&at) {
            return Some(at);
        }
        at = unsafe { walker.GetParentElement(&at).ok()? };
    }
    None
}

fn class(e: &IUIAutomationElement) -> String {
    unsafe { e.CurrentClassName() }.map(|c| c.to_string()).unwrap_or_default()
}

fn same(uia: &IUIAutomation, a: &IUIAutomationElement, b: &IUIAutomationElement) -> bool {
    unsafe { uia.CompareElements(a, b) }.is_ok_and(|b| b.as_bool())
}

fn selection(e: &IUIAutomationElement) -> Option<IUIAutomationSelectionItemPattern> {
    unsafe { e.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok() }
}

fn select(e: &IUIAutomationElement) -> Option<()> {
    unsafe { selection(e)?.Select().ok() }
}

/// 사라진 탭이면 false
fn is_selected(e: &IUIAutomationElement) -> bool {
    selection(e).is_some_and(|s| unsafe { s.CurrentIsSelected() }.is_ok_and(|b| b.as_bool()))
}

/// 닫힌 탭의 요소는 아무것도 읽을 수 없다
fn gone(e: &IUIAutomationElement) -> bool {
    !unsafe { e.CurrentControlType() }.is_ok_and(|t| t == UIA_TabItemControlTypeId)
}

fn wait(ms: u64, done: impl Fn() -> bool) -> bool {
    (0..=ms / 20).any(|_| {
        done() || {
            std::thread::sleep(Duration::from_millis(20));
            false
        }
    })
}
