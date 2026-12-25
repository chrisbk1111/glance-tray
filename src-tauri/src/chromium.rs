//! Chrome·Edge 계열에서 재생 중인 페이지의 주소를 찾는다. 뒤쪽 탭도 찾는다.
//!
//! 브라우저가 밖으로 보여 주는 것은 탭마다 다르다.
//! - 지금 보는 탭: 주소창의 주소
//! - 뒤쪽 탭: Edge는 탭 정보의 도메인. Chrome은 제목뿐이라 방문 기록에서 같은 제목의 주소를 찾는다.
//!
//! 웹 페이지 쪽 요소를 하나라도 읽으면 브라우저가 페이지 전체의 접근성 정보를 만들기 시작해 CPU를 크게 쓴다.
//! 그래서 창 전체를 검색하지 않고, 주소창과 탭 줄로 이어지는 요소만 따라 내려간다.

use crate::audio::youtube_title;
use crate::siteicon::{
    Page, artist_in_title, artist_pages, db::Db, host_of, is_player_name, looks_like_player, title_score, without_count,
};
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationTreeWalker,
    UIA_AriaPropertiesPropertyId, UIA_ClassNamePropertyId, UIA_FullDescriptionPropertyId, UIA_NamePropertyId,
    UIA_PROPERTY_ID, UIA_SelectionItemIsSelectedPropertyId, UIA_ValueValuePropertyId,
};
use windows::core::BSTR;

struct Tab {
    /// 제목 뒤에 "고정됨", "오디오 재생" 같은 상태가 브라우저 언어로 붙어 있다
    name: String,
    /// Edge만: "example.com" (www 없음, 포트는 있을 수 있음)
    domain: Option<String>,
    /// 지금 보는 탭만
    front: Option<Front>,
    /// 탭을 읽지 못해 창 제목으로 대신한 것이면 None
    element: Option<IUIAutomationElement>,
    hwnd: HWND,
}

struct Front {
    /// 창 제목: 탭 제목 뒤에 브라우저 이름이 붙어 있다
    window: String,
    address: Option<String>,
}

/// 재생 제목과 맞는 탭의 주소. 맞는 탭이 없으면 아티스트(채널)의 탭, 그것도 없으면 소리가 나는 탭이 하나뿐일 때 그 탭으로 본다.
/// 후보가 여럿이고 서로 다른 사이트면 고르지 않는다.
pub fn page(
    uia: &IUIAutomation, windows: Vec<(HWND, String)>, history: &[PathBuf], title: &str, artist: &str, playing: bool,
) -> Option<Page> {
    let walker = unsafe { uia.RawViewWalker().ok()? };
    let tabs: Vec<Tab> = windows.into_iter().flat_map(|(hwnd, t)| tabs_of(uia, &walker, hwnd, t)).collect();
    let top = tabs.iter().map(|t| tab_score(&t.name, title)).max()?;
    let mut picked: Vec<&Tab> = tabs.iter().filter(|t| tab_score(&t.name, title) == top).collect();
    let history: Vec<Db> = history.iter().filter_map(|f| Db::open(f)).collect();
    let named = if top == 0 { by_artist(&tabs, &history, title, artist) } else { vec![] };
    let by_sound = top == 0 && named.is_empty();
    if by_sound && !playing {
        return None;
    }
    if !named.is_empty() {
        picked = named;
    } else if by_sound || picked.len() > 1 {
        let loud: Vec<_> = picked.iter().copied().filter(|t| t.sounding(uia, &walker)).collect();
        if by_sound && loud.len() != 1 {
            return None;
        }
        if !loud.is_empty() {
            picked = loud;
        }
    }
    let mut pages = picked.into_iter().map(|t| t.page(&history, title));
    let mut found = pages.next()??;
    let host = host_of(&found.url)?;
    if !pages.all(|p| p.and_then(|p| host_of(&p.url)).as_ref() == Some(&host)) {
        return None;
    }
    // 끼워 넣은 플레이어가 자기 이름만 알려 주면 탭 제목을 빌린다
    found.title = found.title.filter(|_| by_sound && (is_player_name(title, &host) || looks_like_player(title)));
    Some(found)
}

/// 재생 제목이 어느 탭에도 없을 때, 제목과 주소가 모두 아티스트(채널)와 맞는 탭들
fn by_artist<'a>(tabs: &'a [Tab], history: &[Db], title: &str, artist: &str) -> Vec<&'a Tab> {
    if !tabs.iter().any(|t| artist_in_title(&t.name, artist)) {
        return vec![];
    }
    let pages: Vec<_> =
        tabs.iter().map(|t| (t.name.clone(), t.page(history, title).map(|p| p.url).unwrap_or_default())).collect();
    artist_pages(&pages, title, artist).into_iter().map(|i| &tabs[i]).collect()
}

/// 닫을 탭
pub struct Target {
    pub tab: IUIAutomationElement,
    /// 같은 창에서 지금 보고 있는 다른 탭
    pub front: Option<IUIAutomationElement>,
}

/// 재생 제목(없으면 채널)이 맞는 탭이 딱 하나로 정해질 때만 돌려준다. 다른 탭을 닫으면 안 되므로 page()보다 엄격하다.
/// 제목이 맞는 탭이 없으면 소리 나는 탭이 하나뿐이어도 고르지 않는다. 다른 탭의 소리일 수 있다.
pub fn target(
    uia: &IUIAutomation, windows: Vec<(HWND, String)>, history: &[PathBuf], title: &str, artist: &str, playing: bool,
) -> Option<Target> {
    let walker = unsafe { uia.RawViewWalker().ok()? };
    let tabs: Vec<Tab> = windows.into_iter().flat_map(|(hwnd, t)| tabs_of(uia, &walker, hwnd, t)).collect();
    let mut picked: Vec<&Tab> = tabs.iter().filter(|t| tab_score(&t.name, title) == 3).collect();
    if picked.is_empty() {
        let history: Vec<Db> = history.iter().filter_map(|f| Db::open(f)).collect();
        picked = by_artist(&tabs, &history, title, artist);
    }
    let tab = only(picked, |t| playing && t.sounding(uia, &walker))?;
    let front = tabs.iter().find(|t| t.hwnd == tab.hwnd && t.front.is_some() && !std::ptr::eq(*t, tab));
    Some(Target { tab: tab.element.clone()?, front: front.and_then(|t| t.element.clone()) })
}

/// 맞는 것이 하나면 그것, 여럿이면 그중 소리 나는 하나
fn only<T: Copy>(fitting: Vec<T>, sounding: impl Fn(T) -> bool) -> Option<T> {
    if let [one] = fitting[..] {
        return Some(one);
    }
    let loud: Vec<T> = fitting.into_iter().filter(|t| sounding(*t)).collect();
    if let [one] = loud[..] { Some(one) } else { None }
}

/// 탭 안의 닫기 버튼. 마우스를 올리지 않아 안 보일 때도 요소는 있다.
pub fn close_button(uia: &IUIAutomation, tab: &IUIAutomationElement) -> Option<IUIAutomationElement> {
    let walker = unsafe { uia.RawViewWalker().ok()? };
    let cache = cache(uia, &[UIA_ClassNamePropertyId])?;
    let is_close = |e: &IUIAutomationElement| {
        unsafe { e.CachedClassName() }.is_ok_and(|c| c.to_string().ends_with("CloseButton"))
    };
    children(&walker, tab, &cache).into_iter().find(is_close)
}

impl Tab {
    fn page(&self, history: &[Db], media: &str) -> Option<Page> {
        let title = self.front.as_ref().and_then(|f| tab_title(&self.name, &f.window));
        if let Some(url) = self.front.as_ref().and_then(|f| f.address.clone()) {
            return Some(Page { url, title });
        }
        // 방문 기록에는 몇 초 늦게 올라오지만 YouTube는 탭 이름만으로 알 수 있다
        if youtube_title(&self.name, media) {
            return Some(Page { url: "https://www.youtube.com/".into(), title });
        }
        if let Some((title, url)) = visited(history, &self.name, self.domain.as_deref()) {
            return Some(Page { url, title: Some(title) });
        }
        self.domain.as_ref().map(|d| Page { url: format!("https://{d}/"), title })
    }

    /// 탭에 소리(또는 음소거) 표시가 보이는지. 문구는 브라우저 언어마다 달라서 표시 자체를 본다.
    /// 최소화한 Edge 창과, 탭이 많아 좁아진 앞 탭은 소리가 나도 표시가 숨겨져 알 수 없다.
    fn sounding(&self, uia: &IUIAutomation, walker: &IUIAutomationTreeWalker) -> bool {
        let Some(tab) = &self.element else { return false };
        let Some(cache) = cache(uia, &[UIA_ClassNamePropertyId, UIA_AriaPropertiesPropertyId]) else { return false };
        children(walker, tab, &cache).iter().any(|e| unsafe {
            e.CachedClassName().is_ok_and(|c| c.to_string().contains("AlertIndicator"))
                && !text(e, UIA_AriaPropertiesPropertyId).contains("hidden=true")
        })
    }
}

/* ---------- 창에서 탭과 주소 읽기 ---------- */

fn tabs_of(uia: &IUIAutomation, walker: &IUIAutomationTreeWalker, hwnd: HWND, window: String) -> Vec<Tab> {
    let mut ui = Ui::default();
    if let (Ok(root), Some(cache)) = (unsafe { uia.ElementFromHandle(hwnd) }, cache(uia, &[UIA_ClassNamePropertyId])) {
        ui.read(walker, &cache, &root, 0, false);
    }
    let address = ui.address.as_ref().and_then(|bar| {
        address(&unsafe { bar.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }.map(string).unwrap_or_default())
    });
    let props = [UIA_NamePropertyId, UIA_FullDescriptionPropertyId, UIA_SelectionItemIsSelectedPropertyId];
    let mut selected = Vec::new();
    let mut tabs = Vec::new();
    if let Some(cache) = cache(uia, &props) {
        for e in ui.tabs {
            let Ok(e) = (unsafe { e.BuildUpdatedCache(&cache) }) else { continue };
            let is_selected = unsafe { e.GetCachedPropertyValue(UIA_SelectionItemIsSelectedPropertyId) }
                .is_ok_and(|v| bool::try_from(&v).unwrap_or(false));
            if is_selected {
                selected.push(tabs.len());
            }
            let domain = Some(text(&e, UIA_FullDescriptionPropertyId)).filter(|d| is_domain(d));
            tabs.push(Tab { name: text(&e, UIA_NamePropertyId), domain, front: None, element: Some(e), hwnd });
        }
    }
    let front = Some(Front { window: window.clone(), address });
    if tabs.is_empty() {
        // 전체 화면이거나 탭 줄이 다르게 생긴 브라우저. 창 제목이 지금 보는 탭의 제목이다.
        tabs.push(Tab { name: window, domain: None, front, element: None, hwnd });
    } else if let [i] = selected[..] {
        tabs[i].front = front;
    }
    tabs
}

#[derive(Default)]
struct Ui {
    address: Option<IUIAutomationElement>,
    tabs: Vec<IUIAutomationElement>,
}

impl Ui {
    fn read(
        &mut self, walker: &IUIAutomationTreeWalker, cache: &IUIAutomationCacheRequest, at: &IUIAutomationElement,
        depth: u32, in_tabs: bool,
    ) {
        for e in children(walker, at, cache) {
            let class = unsafe { e.CachedClassName() }.map(|c| c.to_string()).unwrap_or_default();
            if matches!(class.as_str(), "Tab" | "EdgeTab" | "TabView" | "BraveTab") {
                self.tabs.push(e);
            } else if class.ends_with("OmniboxViewViews") {
                self.address = Some(e);
            } else if depth < 20 && (leads_to_tabs(&class) || in_tabs && wraps_tabs(&class)) {
                let in_tabs = in_tabs || class.contains("TabStrip") || class.contains("TabContainer");
                self.read(walker, cache, &e, depth + 1, in_tabs);
            }
        }
    }
}

/// 주소창이나 탭 줄을 담고 있는 요소인지. 웹 페이지를 담는 요소(…Contents…, WebView)는 절대 넣지 않는다.
fn leads_to_tabs(class: &str) -> bool {
    !class.contains("Contents")
        && !class.contains("WebView")
        && (["RootView", "NonClientView", "BrowserView", "TopContainerView", "TopContainerOverlayView", "ToolbarView", "LocationBarView"]
            .iter()
            .any(|c| class.ends_with(c))
            || ["BrowserFrameView", "TabStrip", "TabContainer", "TabGroup"].iter().any(|c| class.contains(c)))
}

/// 세로 탭이나 많은 탭을 감싸는 스크롤 영역 등. 이름이 흔해서 탭 줄 안에서만 따라 내려간다.
fn wraps_tabs(class: &str) -> bool {
    matches!(class, "View" | "FlexLayoutView" | "ScrollView" | "ScrollView::Viewport" | "ContentsBackgroundView")
}

fn children(
    walker: &IUIAutomationTreeWalker, at: &IUIAutomationElement, cache: &IUIAutomationCacheRequest,
) -> Vec<IUIAutomationElement> {
    let mut out = Vec::new();
    let mut next = unsafe { walker.GetFirstChildElementBuildCache(at, cache) };
    while let Ok(e) = next {
        next = unsafe { walker.GetNextSiblingElementBuildCache(&e, cache) };
        out.push(e);
        if out.len() >= 1000 {
            break;
        }
    }
    out
}

fn cache(uia: &IUIAutomation, props: &[UIA_PROPERTY_ID]) -> Option<IUIAutomationCacheRequest> {
    unsafe {
        let cache = uia.CreateCacheRequest().ok()?;
        for p in props {
            cache.AddProperty(*p).ok()?;
        }
        Some(cache)
    }
}

fn text(e: &IUIAutomationElement, prop: UIA_PROPERTY_ID) -> String {
    unsafe { e.GetCachedPropertyValue(prop) }.map(string).unwrap_or_default()
}

fn string(v: VARIANT) -> String {
    BSTR::try_from(&v).map(|b| b.to_string()).unwrap_or_default()
}

/// 주소창은 https://를 빼고 보여 준다. 검색어를 입력하던 중이면 주소가 아니다.
fn address(shown: &str) -> Option<String> {
    let shown = shown.trim();
    if shown.is_empty() || shown.contains(char::is_whitespace) {
        return None;
    }
    Some(if shown.contains("://") { shown.to_string() } else { format!("https://{shown}") })
}

fn is_domain(s: &str) -> bool {
    s.contains('.') && !s.contains("://") && !s.contains(['/', '\\']) && !s.contains(char::is_whitespace)
}

/* ---------- 방문 기록에서 주소 찾기 ---------- */

const VISITED: &str = "SELECT 0, url FROM urls WHERE title = ?1 ORDER BY last_visit_time DESC LIMIT 50";
const TITLE_ENDS: &str = "SELECT 0, url FROM urls WHERE substr(title, -length(?1)) = ?1 LIMIT 1";

/// 탭 이름에서 뒤에 붙은 상태를 하나씩 떼어 가며 방문 기록에서 같은 제목을 찾는다. (제목, 주소)
fn visited(history: &[Db], name: &str, domain: Option<&str>) -> Option<(String, String)> {
    lookup(
        name,
        domain,
        |title| history.iter().flat_map(|db| texts(db, VISITED, title)).collect(),
        |tail| history.iter().any(|db| !texts(db, TITLE_ENDS, tail).is_empty()),
    )
}

fn texts(db: &Db, sql: &str, arg: &str) -> Vec<String> {
    db.rows(sql, &[arg]).into_iter().filter_map(|(_, b)| String::from_utf8(b).ok()).collect()
}

fn lookup(
    name: &str, domain: Option<&str>, urls: impl Fn(&str) -> Vec<String>, ends_titles: impl Fn(&str) -> bool,
) -> Option<(String, String)> {
    let domain = domain.and_then(|d| host_of(&format!("https://{d}")));
    let mut title = name.trim();
    while !title.is_empty() {
        let mut hits: Vec<(String, String)> =
            urls(title).into_iter().filter_map(|u| Some((bare(&host_of(&u)?).to_string(), u))).collect();
        if let Some(d) = &domain {
            hits.retain(|(h, _)| h == bare(d));
        }
        if let Some((host, url)) = hits.first() {
            // 같은 제목을 여러 사이트에서 봤으면 어느 쪽인지 알 수 없다
            return hits.iter().all(|(h, _)| h == host).then(|| (title.to_string(), url.clone()));
        }
        let cut = last_separator(title)?;
        // " - YouTube"처럼 페이지 제목에 원래 있는 끝부분이면 상태 표시가 아니다. 떼면 남의 페이지와 맞을 수 있다.
        if ends_titles(&title[cut..]) {
            return None;
        }
        title = title[..cut].trim_end();
    }
    None
}

/// 상태 앞의 구분 기호. 언어마다 조금씩 다르다("제목 - 오디오 재생", "Titel – Audiowiedergabe", "Имя: …").
const SEPARATORS: [&str; 4] = [" - ", " – ", " — ", ": "];

fn last_separator(s: &str) -> Option<usize> {
    SEPARATORS.iter().filter_map(|sep| s.rfind(sep)).max()
}

fn bare(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

/// 탭 이름이 재생 제목과 맞는 정도(title_score). 뒤에 붙은 상태나 사이트 이름을 떼면 똑같은 것도 "같음"으로 친다.
/// 그러지 않으면 "노래 - 오디오 재생"이 제목만 같은 조용한 탭 "노래"에 밀린다.
pub fn tab_score(name: &str, media: &str) -> u8 {
    let mut title = name;
    while title_score(title, media) != 3 {
        let Some(cut) = last_separator(title) else { return title_score(name, media) };
        title = title[..cut].trim_end();
    }
    3
}

/// 지금 보는 탭의 제목만. 탭 이름("제목 - 오디오 재생")과 창 제목("제목 - Chrome")에서 같은 부분이다.
fn tab_title(name: &str, window: &str) -> Option<String> {
    let same: usize = name.chars().zip(window.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    let rest = &name[same..];
    let at_boundary = rest.is_empty()
        || SEPARATORS.iter().any(|sep| rest.starts_with(sep) || name[..same].ends_with(sep))
        || name[..same].ends_with(' ') && rest.starts_with(['-', '–', '—']);
    let cut = if at_boundary { same } else { last_separator(&name[..same])? };
    let title = without_count(name[..cut].trim_end_matches([' ', '-', '–', '—', ':']));
    (!title.is_empty()).then(|| title.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_only_browser_ui() {
        for c in [
            "BrowserRootView", "NonClientView", "BrowserFrameViewWin", "EdgeBrowserFrameViewWin", "BrowserView",
            "TopContainerView", "TopContainerOverlayView", "ToolbarView", "EdgeToolbarView", "LocationBarView", "HorizontalTabStripRegionViewOld",
            "TabStrip", "TabContainer", "VerticalTabStripRegionView", "EdgeTabStripRegionView", "EdgeTabStrip",
            "EdgeTabContainerImpl", "EdgeVerticalTabContainerView",
        ] {
            assert!(leads_to_tabs(c), "{c}");
        }
        for c in [
            "MultiContentsView", "SidebarContentsSplitView", "WebView", "ContentsWebView",
            "Chrome_RenderWidgetHostHWND", "BookmarkBarView", "ToolbarButton", "",
        ] {
            assert!(!leads_to_tabs(c), "{c}");
            assert!(!wraps_tabs(c), "{c}");
        }
    }

    #[test]
    fn reads_address_bar() {
        assert_eq!(address("example.com/a?b").as_deref(), Some("https://example.com/a?b"));
        assert_eq!(address("http://example.com").as_deref(), Some("http://example.com"));
        assert_eq!(address("밤 산책 노래"), None);
        assert_eq!(address(" "), None);
        assert!(is_domain("music.example.com:8080"));
        assert!(!is_domain("새 탭"));
        assert!(!is_domain("edge://settings"));
        assert!(!is_domain(""));
    }

    /// (제목, 주소) 방문 기록으로 찾아 본다
    fn find(name: &str, domain: Option<&str>, visits: &[(&str, &str)]) -> Option<(String, String)> {
        lookup(
            name,
            domain,
            |t| visits.iter().filter(|(v, _)| *v == t).map(|(_, u)| u.to_string()).collect(),
            |tail| visits.iter().any(|(v, _)| v.ends_with(tail)),
        )
    }

    #[test]
    fn finds_background_tab_in_history() {
        let visits = [
            ("밤 산책 | 음악", "https://www.music.example/1"),
            ("Foo", "https://blog.example/foo"),
            ("Bar - YouTube", "https://www.youtube.com/watch?v=1"),
            ("홈", "https://a.example/"),
            ("홈", "https://b.example/"),
        ];
        let hit = |n: &str, u: &str| Some((n.to_string(), u.to_string()));
        // 어느 언어로 어떤 상태가 붙어도 제목만 남을 때까지 뗀다
        for tail in ["", " - 오디오 재생", " - 고정됨 - 오디오 재생 - 메모리 사용량 - 35.4MB", " – Audiowiedergabe", ": воспроизводится аудио"] {
            let name = format!("밤 산책 | 음악{tail}");
            assert_eq!(find(&name, None, &visits), hit("밤 산책 | 음악", "https://www.music.example/1"), "{name}");
        }
        // 아직 기록에 없는 "Foo - YouTube"를 블로그의 "Foo"로 잘못 보지 않는다
        assert_eq!(find("Foo - YouTube - 오디오 재생", None, &visits), None);
        // 같은 제목이 여러 사이트에 있으면 도메인을 알 때만
        assert_eq!(find("홈 - 오디오 재생", None, &visits), None);
        assert_eq!(find("홈 - 오디오 재생", Some("b.example"), &visits), hit("홈", "https://b.example/"));
        assert_eq!(find("밤 산책 | 음악", Some("music.example:8080"), &visits), hit("밤 산책 | 음악", "https://www.music.example/1"));
        assert_eq!(find("없는 제목", None, &visits), None);
        assert_eq!(find("", None, &visits), None);
    }

    #[test]
    fn playing_tab_is_not_beaten_by_silent_one() {
        assert_eq!(tab_score("노래", "노래"), 3);
        assert_eq!(tab_score("(2) 노래 - 고정됨 - 오디오 재생 - 메모리 사용량 - 35.4MB", "노래"), 3);
        assert_eq!(tab_score("노래 - 라이브 - 오디오 재생", "노래 - 라이브"), 3);
        assert_eq!(tab_score("노래 모음 - 오디오 재생", "노래"), 2);
        assert_eq!(tab_score("다른 곡 - 오디오 재생", "노래"), 0);
        assert_eq!(tab_score("노래", ""), 0);
    }

    /// 다른 탭을 닫지 않는 것이 먼저다
    #[test]
    fn closes_only_a_tab_that_fits() {
        let pick = |fitting: &[u32], loud: &[u32]| only(fitting.to_vec(), |t| loud.contains(&t));
        assert_eq!(pick(&[1], &[]), Some(1));
        assert_eq!(pick(&[1, 2], &[2, 3]), Some(2));
        assert_eq!(pick(&[1, 2], &[]), None);
        assert_eq!(pick(&[1, 2], &[1, 2]), None);
        assert_eq!(pick(&[], &[3]), None, "제목이 맞는 탭이 없는데 소리 나는 다른 탭");
    }

    #[test]
    fn takes_title_shared_by_tab_and_window() {
        let t = |n, w| tab_title(n, w);
        assert_eq!(t("3강 - 색 보정 - 오디오 재생", "3강 - 색 보정 - Chrome").as_deref(), Some("3강 - 색 보정"));
        assert_eq!(t("3강 - 색 보정", "3강 - 색 보정 - Chrome").as_deref(), Some("3강 - 색 보정"));
        assert_eq!(t("(2) 3강 - 오디오 재생", "(2) 3강 외 페이지 3개 - 개인 - Microsoft\u{200b} Edge").as_deref(), Some("3강"));
        assert_eq!(t("Lesson 3 - Pinned", "Lesson 3 - Personal - Microsoft Edge").as_deref(), Some("Lesson 3"));
        assert_eq!(t("Lektion – Audiowiedergabe", "Lektion - Google Chrome").as_deref(), Some("Lektion"));
        assert_eq!(t("다른 탭", "3강 - Chrome"), None);
    }
}
