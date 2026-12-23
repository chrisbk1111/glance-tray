//! 브라우저에서 재생 중인 미디어가 어느 사이트인지 찾고, 그 사이트의 아이콘(탭에 보이는 아이콘)을 읽는다.
//! 확장 프로그램도 인터넷 조회도 쓰지 않는다. 전부 이 PC 안에서만 읽고, 브라우저 파일은 고치지 않는다.
//!
//! 1. 주소 찾기: 미디어 제목과 페이지 제목을 맞춰 본다. Twitch처럼 탭 제목에 방송 제목이 없는 사이트는
//!    아티스트(채널 이름)를 탭 제목·주소와 맞춰 본다.
//!    - Zen·Firefox 계열: UI 자동화의 Document 요소에 뒤쪽 탭의 제목과 주소도 나온다.
//!    - Chrome·Edge 계열: 탭 이름, 주소창, 방문 기록을 함께 쓴다 (chromium.rs).
//! 2. 아이콘 찾기: 브라우저가 저장해 둔 아이콘 DB(SQLite)를 읽기 전용으로 연다.
//!
//! 한 번에 수십 ms가 걸릴 수 있어 별도 스레드에서 하고, 곡이 바뀌었을 때와 못 찾았을 때만 다시 본다.
//! 새 사이트의 아이콘은 "site-icon" 이벤트({ site, url })로 한 번만 보낸다.

use crate::audio::Source;
use crate::chromium;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationElement,
    TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_NamePropertyId, UIA_ValueValuePropertyId,
};
use windows::core::{BSTR, Interface};

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    /// 화면에서 아이콘을 찾는 열쇠이자 표시 이름 (예: "soundcloud.com")
    pub host: String,
    /// 앱에 들어 있는 YouTube 아이콘을 쓴다
    pub youtube: bool,
    /// 재생 제목이 "Hotmart Player"처럼 플레이어 이름뿐일 때 대신 보여 줄 탭 제목
    pub title: Option<String>,
    /// 재생 제목이 탭 제목과 똑같은지. 사이트가 곡 정보를 주지 않으면 Firefox 계열은 탭 제목을 그대로 알린다.
    pub bare: bool,
}

/// 찾은 웹 페이지
pub struct Page {
    pub url: String,
    /// 재생 제목 대신 보여 줄 탭 제목
    pub title: Option<String>,
}

pub enum Found {
    Site(Site),
    /// 아직 확인 중 (곡이 막 바뀐 직후)
    Waiting,
    Missing,
}

#[derive(Serialize, Clone)]
struct SiteIcon {
    site: String,
    url: String,
}

struct Look {
    site: Option<Site>,
    tries: u32,
    next: Instant,
    busy: bool,
    /// 아이콘과 대신 보여 줄 제목까지 다 찾았다
    done: bool,
    /// 마지막으로 확인할 때의 재생 길이(초)
    duration: f64,
}

struct Request {
    key: String,
    source: Source,
    title: String,
    artist: String,
    playing: bool,
}

pub struct Finder {
    tx: Sender<Request>,
    looks: Arc<Mutex<HashMap<String, Look>>>,
}

impl Finder {
    pub fn start(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel::<Request>();
        let looks: Arc<Mutex<HashMap<String, Look>>> = Arc::default();
        let shared = looks.clone();
        crate::spawn("siteicon", move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut uia: Option<IUIAutomation> = None;
            let mut sent: HashSet<String> = HashSet::new();
            while let Ok(r) = rx.recv() {
                if uia.is_none() {
                    uia = automation();
                }
                let found = uia.as_ref().and_then(|u| find(u, &r.source, &r.title, &r.artist, r.playing));
                let mut done = false;
                let site = found.map(|(site, icon)| {
                    // 아이콘을 먼저 보내야 화면이 사이트 이름을 받자마자 그릴 수 있다
                    if let Some(url) = icon.filter(|_| sent.insert(site.host.clone())) {
                        let _ = app.emit("site-icon", SiteIcon { site: site.host.clone(), url });
                    }
                    done = (site.youtube || sent.contains(&site.host))
                        && (site.title.is_some() || !looks_like_player(&r.title));
                    site
                });
                if let Some(l) = shared.lock().unwrap().get_mut(&r.key) {
                    l.busy = false;
                    l.tries += 1;
                    // 다시 확인하다 놓치면 앞서 찾은 것을 그대로 둔다
                    l.site = site.or(l.site.take());
                    l.done |= done;
                    l.next = Instant::now() + if l.done { refresh_after(l.tries) } else { retry_after(l.tries) };
                }
            }
        });
        Self { tx, looks }
    }

    /// 기다리지 않고 지금까지 알아낸 것만 돌려준다. key는 앱·제목·아티스트가 같으면 같은 값.
    pub fn get(&self, key: &str, source: &Source, title: &str, artist: &str, duration: f64, playing: bool) -> Found {
        let mut looks = self.looks.lock().unwrap();
        // 다른 페이지로 갔다가 돌아와도 기억하되, 끝없이 쌓이지는 않게 한다
        if looks.len() > 200 && !looks.contains_key(key) {
            looks.clear();
        }
        let now = Instant::now();
        let l = looks
            .entry(key.to_string())
            .or_insert(Look { site: None, tries: 0, next: now, busy: false, done: false, duration });
        // 탭 제목을 대신 쓰는 동안은 다음 강의로 넘어가도 재생 제목이 그대로다. 길이가 바뀌면 바로, 아니면 가끔 다시 본다.
        let borrowed = l.site.as_ref().is_some_and(|s| s.title.is_some());
        if borrowed && !l.busy && (l.duration - duration).abs() > 10.0 {
            (l.tries, l.next, l.duration) = (0, now, duration);
        }
        // 처음 간 페이지의 아이콘과 방문 기록은 브라우저가 10초쯤 뒤에 저장한다. 끝내 없는 것도 있으니 몇 번만 더 본다.
        let late = !l.done && l.tries < 9;
        if !l.busy && now >= l.next && (l.site.is_none() || borrowed || late) {
            l.busy = true;
            let _ = self.tx.send(Request {
                key: key.into(),
                source: source.clone(),
                title: title.into(),
                artist: artist.into(),
                playing,
            });
        }
        if let Some(s) = &l.site {
            return Found::Site(s.clone());
        }
        if l.tries < 3 { Found::Waiting } else { Found::Missing }
    }
}

/// 곡이 바뀐 직후에는 페이지 제목과 방문 기록이 늦게 따라올 수 있어 자주, 그 뒤로는 드물게.
fn retry_after(tries: u32) -> Duration {
    Duration::from_secs(match tries {
        0..=2 => 1,
        3..=8 => 3,
        _ => 15,
    })
}

/// 탭 제목을 다시 확인하는 간격. 다음 강의로 막 넘어간 직후에는 페이지 제목이 늦게 바뀔 수 있어 자주.
fn refresh_after(tries: u32) -> Duration {
    Duration::from_secs(if tries < 3 { 2 } else { 20 })
}

pub fn automation() -> Option<IUIAutomation> {
    unsafe {
        let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        // 브라우저가 멈춰 있어도 오래 붙잡히지 않게
        let _ = uia.SetConnectionTimeout(1000);
        let _ = uia.SetTransactionTimeout(2000);
        // 탭을 닫을 때 브라우저를 앞으로 가져오지 않는다
        let _ = uia.SetAutoSetFocus(false);
        uia.cast().ok()
    }
}

/* ---------- 브라우저별 저장 위치 ---------- */

struct Store {
    gecko: bool,
    /// 이 안의 프로필 폴더마다 아이콘과 방문 기록 DB가 하나씩 있다
    roots: Vec<PathBuf>,
}

fn store(source: &Source) -> Option<Store> {
    if !source.browser {
        return None;
    }
    let gecko = source.gecko;
    let roots = match source.package() {
        // Microsoft Store에서 받은 브라우저는 자료를 앱 전용 폴더에 둔다
        Some(package) => {
            let cache = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages").join(package).join("LocalCache");
            vec![cache.join(if gecko { r"Roaming\Mozilla\Firefox\Profiles" } else { r"Local\Arc\User Data" })]
        }
        None => crate::browsers::data_roots(source.exe()?, gecko),
    };
    Some(Store { gecko, roots })
}

impl Store {
    fn icons(&self) -> Vec<PathBuf> {
        self.databases(if self.gecko { "favicons.sqlite" } else { "Favicons" })
    }

    /// 프로필마다 있는 DB 파일들. 최근에 쓴 프로필부터.
    fn databases(&self, file: &str) -> Vec<PathBuf> {
        let mut dirs = self.roots.clone();
        for root in &self.roots {
            dirs.extend(std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()));
        }
        let mut out: Vec<_> = dirs
            .into_iter()
            .map(|d| d.join(file))
            .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
            .collect();
        out.sort_by(|a, b| b.0.cmp(&a.0));
        out.into_iter().map(|(_, p)| p).collect()
    }
}

/// Chrome·Edge 계열의 방문 기록 DB들
pub fn history(source: &Source) -> Vec<PathBuf> {
    store(source).filter(|s| !s.gecko).map(|s| s.databases("History")).unwrap_or_default()
}

/* ---------- 재생 중인 페이지 찾기 ---------- */

fn find(
    uia: &IUIAutomation, source: &Source, title: &str, artist: &str, playing: bool,
) -> Option<(Site, Option<String>)> {
    // 일반 YouTube 영상으로 확인되면 Firefox의 접근성 트리를 켜지 않는다.
    // Music은 별도 사이트 아이콘을 찾기 위해 기존 경로를 쓴다.
    if source.gecko && !title.trim().is_empty() && source.windows().iter().any(|(_, window)| {
        crate::audio::youtube_title(window, title) && !window.contains(" - YouTube Music")
    }) {
        return Some((Site { host: "youtube.com".into(), youtube: true, title: None, bare: false }, None));
    }
    let by_page = store(source).and_then(|st| {
        let (page, bare) = if st.gecko {
            gecko_page(uia, source, title, artist)?
        } else {
            (chromium::page(uia, source.windows(), &st.databases("History"), title, artist, playing)?, false)
        };
        let Page { url, title } = page;
        let host = host_of(&url)?;
        let name = host.strip_prefix("www.").unwrap_or(&host).to_string();
        if is_youtube(&host) {
            return Some((Site { host: name, youtube: true, title, bare }, None));
        }
        let icon = st.icons().iter().find_map(|db| saved_icon(db, st.gecko, &url));
        // YouTube Music은 자기 아이콘이 저장돼 있으면 그걸, 없으면 YouTube 아이콘을 쓴다
        let youtube = icon.is_none() && name == "music.youtube.com";
        Some((Site { host: name, youtube, title, bare }, icon))
    });
    // 주소를 못 읽어도 창 제목만으로 YouTube인 건 알 수 있다
    by_page.or_else(|| {
        source.youtube(title).then(|| (Site { host: "youtube.com".into(), youtube: true, title: None, bare: false }, None))
    })
}

/// Zen·Firefox 계열에 열려 있는 웹 페이지 하나 (끼워 넣은 페이지 포함)
pub struct Document {
    pub title: String,
    pub url: String,
    pub element: IUIAutomationElement,
    pub window: HWND,
}

pub fn gecko_documents(uia: &IUIAutomation, cache: &IUIAutomationCacheRequest, source: &Source) -> Vec<Document> {
    let mut out = Vec::new();
    unsafe {
        let document = VARIANT::from(UIA_DocumentControlTypeId.0);
        let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &document) else { return out };
        for (window, _) in source.windows() {
            let Ok(root) = uia.ElementFromHandle(window) else { continue };
            let Ok(docs) = root.FindAllBuildCache(TreeScope_Descendants, &cond, cache) else { continue };
            for i in 0..docs.Length().unwrap_or(0) {
                let Ok(element) = docs.GetElement(i) else { continue };
                let (title, url) = page_of(&element);
                out.push(Document { title, url, element, window });
            }
        }
    }
    out
}

pub fn document_cache(uia: &IUIAutomation) -> Option<IUIAutomationCacheRequest> {
    unsafe {
        let cache = uia.CreateCacheRequest().ok()?;
        cache.AddProperty(UIA_NamePropertyId).ok()?;
        cache.AddProperty(UIA_ValueValuePropertyId).ok()?;
        cache.AddProperty(UIA_ControlTypePropertyId).ok()?;
        Some(cache)
    }
}

/// 찾은 페이지와, 재생 제목이 그 탭 제목과 똑같은지
fn gecko_page(uia: &IUIAutomation, source: &Source, title: &str, artist: &str) -> Option<(Page, bool)> {
    let cache = document_cache(uia)?;
    let pages: Vec<_> =
        gecko_documents(uia, &cache, source).into_iter().map(|d| ((d.title, d.url), d.element)).collect();
    let info: Vec<_> = pages.iter().map(|(p, _)| p.clone()).collect();
    // 제목이 맞는 페이지 → 채널 이름이 맞는 페이지. 없으면 "Hotmart Player"처럼 제목에 자기 이름을 쓰는
    // 끼워 넣은 플레이어인지 본다.
    let best = best_page(&info, title);
    if let Some(page) = artist_pages(&info, title, artist).first().filter(|_| best.is_none()) {
        return Some((Page { url: info[*page].1.clone(), title: None }, false));
    }
    if let Some(b) = best.filter(|b| top_page(uia, &cache, &pages[*b].1).is_none()) {
        return Some((Page { url: info[b].1.clone(), title: None }, title_score(&info[b].0, title) == 3));
    }
    let (embedded, tops): (Vec<_>, Vec<_>) = info
        .iter()
        .enumerate()
        .filter(|(i, (name, url))| match best {
            Some(b) => *i == b || (url_same_site(url, &info[b].1) && title_score(name, title) == title_score(&info[b].0, title)),
            None => host_of(url).is_some_and(|h| names_site(title, &h)),
        })
        .filter_map(|(i, _)| Some((i, top_page(uia, &cache, &pages[i].1)?)))
        .unzip();
    let (name, url) = tops.first()?;
    if !tops.iter().all(|(_, u)| url_same_site(u, url)) {
        return None;
    }
    // 플레이어 이름뿐인 제목이면 탭 제목을 빌린다. 같은 플레이어가 여러 탭에 있어 어느 쪽인지 모르면 그대로 둔다.
    let host = host_of(&info[embedded[0]].1)?;
    let borrow = is_player_name(title, &host) && !name.trim().is_empty() && tops.iter().all(|(n, _)| n == name);
    Some((Page { url: url.clone(), title: borrow.then(|| without_count(name).to_string()) }, false))
}

/// Document 요소의 (제목, 주소)
fn page_of(d: &IUIAutomationElement) -> (String, String) {
    unsafe {
        let name = d.CachedName().map(|b| b.to_string()).unwrap_or_default();
        let url = d
            .GetCachedPropertyValue(UIA_ValueValuePropertyId)
            .ok()
            .and_then(|v| BSTR::try_from(&v).ok())
            .map(|b| b.to_string())
            .unwrap_or_default();
        (name, url)
    }
}

/// 페이지 안에 끼워 넣은 플레이어(iframe)면 그걸 담은 탭의 (제목, 주소). 이미 탭의 페이지면 None.
/// 끼워 넣은 쪽은 저장된 아이콘이 없고, 사용자가 탭에서 보는 것도 바깥 사이트다. YouTube 영상만 예외로 둔다.
fn top_page(
    uia: &IUIAutomation, cache: &IUIAutomationCacheRequest, page: &IUIAutomationElement,
) -> Option<(String, String)> {
    if host_of(&page_of(page).1).is_some_and(|h| is_youtube(&h)) {
        return None;
    }
    unsafe {
        let walker = uia.RawViewWalker().ok()?;
        let mut top = None;
        let mut at = page.clone();
        for _ in 0..300 {
            let Ok(parent) = walker.GetParentElementBuildCache(&at, cache) else { break };
            if parent.CachedControlType().is_ok_and(|t| t == UIA_DocumentControlTypeId) {
                let outer = page_of(&parent);
                if host_of(&outer.1).is_some() {
                    top = Some(outer);
                }
            }
            at = parent;
        }
        top
    }
}

/// 제목이 가장 잘 맞는 웹 페이지의 순번. 똑같이 맞는 페이지가 서로 다른 사이트면 고르지 않는다.
fn best_page(pages: &[(String, String)], title: &str) -> Option<usize> {
    let scored: Vec<_> = pages
        .iter()
        .enumerate()
        .filter_map(|(i, (name, url))| Some((title_score(name, title), host_of(url)?, i)))
        .filter(|(s, ..)| *s > 0)
        .collect();
    let top = scored.iter().map(|(s, ..)| *s).max()?;
    let mut best = scored.iter().filter(|(s, ..)| *s == top);
    let (_, host, i) = best.next()?;
    best.all(|(_, h, _)| h == host).then_some(*i)
}

/// 재생 제목이 어느 페이지 제목에도 없을 때, 아티스트(채널)의 페이지. Twitch는 재생 제목이 방송 제목이고
/// 탭 제목은 "채널 - Twitch", 주소는 twitch.tv/아이디다. 제목과 주소가 둘 다 맞는 것만 고르고, 서로 다른
/// 주소가 남으면 고르지 않는다. 같은 채널을 여러 탭에 열어 두었으면 모두 돌려준다.
pub fn artist_pages(pages: &[(String, String)], title: &str, artist: &str) -> Vec<usize> {
    if pages.iter().any(|(name, _)| title_score(name, title) > 0) {
        return vec![];
    }
    let hits: Vec<usize> =
        (0..pages.len()).filter(|i| artist_in_title(&pages[*i].0, artist) && artist_in_url(&pages[*i].1, artist)).collect();
    let place = |i: &usize| (host_of(&pages[*i].1), url_path(&pages[*i].1).to_lowercase());
    if hits.iter().all(|i| place(i) == place(&hits[0])) { hits } else { vec![] }
}

/// 아티스트의 이름들: "채널 (아이디)"면 전체, 채널, 아이디
fn artist_names(artist: &str) -> Vec<String> {
    let whole = normalize(artist);
    let mut names = vec![whole.clone()];
    if let Some((name, id)) = whole.strip_suffix(')').and_then(|a| a.rsplit_once(" (")) {
        names.extend([name.trim().to_string(), id.trim().to_string()]);
    }
    names.retain(|n| n.chars().count() >= 2);
    names
}

/// 탭 제목에서 " - "나 " | " 등으로 나뉜 한 칸이 아티스트 이름과 똑같은지
pub fn artist_in_title(page: &str, artist: &str) -> bool {
    const SEPARATORS: [&str; 5] = [" - ", " – ", " — ", " | ", " · "];
    let page = SEPARATORS.iter().fold(normalize(page), |p, s| p.replace(s, "\n"));
    // 이름 안에 구분 기호가 있어도 맞도록 이름도 같은 방법으로 바꿔 본다
    let page = format!("\n{page}\n");
    artist_names(artist).iter().any(|n| {
        let name = SEPARATORS.iter().fold(n.clone(), |p, s| p.replace(s, "\n"));
        page.contains(&format!("\n{name}\n"))
    })
}

/// 주소의 한 칸이 아티스트의 아이디와 똑같은지 (twitch.tv/아이디, youtube.com/@아이디)
fn artist_in_url(url: &str, artist: &str) -> bool {
    let names = artist_names(artist);
    host_of(url).is_some()
        && url_path(url).split('/').map(|s| s.trim_start_matches('@').to_lowercase()).any(|s| s.len() >= 3 && names.contains(&s))
}

fn url_path(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r).split(['?', '#']).next().unwrap_or("");
    rest.split_once('/').map_or("", |(_, path)| path).trim_end_matches('/')
}

/// 페이지(창) 제목이 미디어 제목과 맞는 정도. 3 같음, 2 앞부분이 같음, 1 들어 있음, 0 아님.
pub fn title_score(page: &str, media: &str) -> u8 {
    let (page, media) = (normalize(page), normalize(media));
    if media.is_empty() {
        0
    } else if page == media {
        3
    } else if page.starts_with(&media) {
        2
    } else if media.chars().count() >= 4 && page.contains(&media) {
        1
    } else {
        0
    }
}

/// 미디어 제목에 사이트 이름이 한 단어로 들어 있는지 ("Hotmart Player"와 player.hotmart.com)
pub fn names_site(title: &str, host: &str) -> bool {
    site_name(host).is_some_and(|n| n.len() >= 4 && words(title).iter().any(|w| *w == n))
}

/// 제목이 내용 없이 플레이어 이름뿐인지 ("Hotmart Player", "Video Player")
pub fn is_player_name(title: &str, host: &str) -> bool {
    const PLAIN: [&str; 12] = [
        "player", "video", "embed", "embedded", "media", "html5", "web", "플레이어", "동영상", "비디오", "영상", "재생",
    ];
    let site = site_name(host);
    let words = words(title);
    !words.is_empty() && words.iter().all(|w| PLAIN.contains(&w.as_str()) || Some(w.as_str()) == site)
}

/// 모르는 회사의 플레이어 이름처럼 보이는지 ("Vimeo Player"). 끼워 넣은 쪽 주소를 알 수 없을 때만 쓴다.
pub fn looks_like_player(title: &str) -> bool {
    let words = words(title);
    words.len() <= 3 && words.last().is_some_and(|w| w == "player" || w == "플레이어")
}

/// 화면에 보여 줄 제목. 끼워 넣은 플레이어가 자기 이름만 알려 주면 페이지 제목을 쓴다.
/// 페이지 제목에도 그 이름이 있으면 진짜 제목이다 (영상 제목이 "Record Player"인 YouTube).
pub fn shown_title<'a>(media: &'a str, page: &'a str, host: &str) -> &'a str {
    let player = is_player_name(media, host) || looks_like_player(media);
    if media.trim().is_empty() || (player && !page.trim().is_empty() && title_score(page, media) == 0) {
        page
    } else {
        media
    }
}

/// 호스트에서 사이트 이름만 (player.hotmart.com → hotmart, embed.example.co.kr → example)
fn site_name(host: &str) -> Option<&str> {
    let labels: Vec<_> = host.split('.').collect();
    let suffix = if labels.len() > 2 && shared_suffix(&labels[labels.len() - 2..]) { 2 } else { 1 };
    labels.len().checked_sub(suffix + 1).map(|i| labels[i])
}

fn words(s: &str) -> Vec<String> {
    normalize(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn url_same_site(a: &str, b: &str) -> bool {
    host_of(a).is_some_and(|h| Some(h) == host_of(b))
}

/// "co.kr"처럼 여러 사이트가 같이 쓰는 뒷부분인지
fn shared_suffix(labels: &[&str]) -> bool {
    labels.len() < 2 || (labels.len() == 2 && labels[1].len() == 2 && labels[0].len() <= 3)
}

/// 앞의 알림 개수 "(3) "를 뗀다
pub fn without_count(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('(')
        .and_then(|r| r.split_once(") "))
        .filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'+'))
        .map_or(s, |(_, rest)| rest)
}

/// 비교용: 알림 개수, 공백, 대소문자 차이를 없앤다
fn normalize(s: &str) -> String {
    without_count(s).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub fn is_youtube(host: &str) -> bool {
    matches!(host, "youtube.com" | "www.youtube.com" | "m.youtube.com" | "www.youtube-nocookie.com")
}

/// 웹 주소의 호스트(소문자, 포트 제외). http/https가 아니면 None.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/* ---------- 저장된 아이콘 읽기 ---------- */

const GECKO_PAGE: &str = "SELECT i.width, i.data FROM moz_pages_w_icons p \
    JOIN moz_icons_to_pages t ON t.page_id = p.id JOIN moz_icons i ON i.id = t.icon_id WHERE p.page_url = ?1";
const GECKO_ROOT: &str = "SELECT width, data FROM moz_icons WHERE root = 1 AND icon_url >= ?1 AND icon_url < ?2";
const GECKO_SITE: &str = "SELECT i.width, i.data FROM moz_icons_to_pages t JOIN moz_icons i ON i.id = t.icon_id \
    WHERE t.page_id = (SELECT p.id FROM moz_pages_w_icons p JOIN moz_icons_to_pages x ON x.page_id = p.id \
    WHERE p.page_url >= ?1 AND p.page_url < ?2 ORDER BY p.id DESC LIMIT 1)";
const CHROMIUM_PAGE: &str = "SELECT b.width, b.image_data FROM icon_mapping m \
    JOIN favicon_bitmaps b ON b.icon_id = m.icon_id WHERE m.page_url = ?1";
const CHROMIUM_SITE: &str = "SELECT width, image_data FROM favicon_bitmaps WHERE icon_id = \
    (SELECT icon_id FROM icon_mapping WHERE page_url >= ?1 AND page_url < ?2 ORDER BY id DESC LIMIT 1)";

/// 이 페이지의 아이콘 → 같은 사이트의 아이콘 → 상위 도메인의 아이콘 순으로 찾아 data URL로
fn saved_icon(file: &Path, gecko: bool, url: &str) -> Option<String> {
    icons_in(file, gecko, url, 1).pop()
}

/// 이 페이지에 쓸 만한 저장된 아이콘들. 먼저 온 것이 화면에서 못 쓰는 그림일 때 차례로 써 본다.
pub fn saved_icons(source: &Source, url: &str) -> Vec<String> {
    let Some(st) = store(source) else { return vec![] };
    let mut out: Vec<String> = Vec::new();
    for icon in st.icons().iter().flat_map(|db| icons_in(db, st.gecko, url, 8)) {
        if out.len() < 8 && !out.contains(&icon) {
            out.push(icon);
        }
    }
    out
}

/// 알맞은 것부터 limit개까지
fn icons_in(file: &Path, gecko: bool, url: &str, limit: usize) -> Vec<String> {
    let Some(db) = db::Db::open(file) else { return vec![] };
    let page = url.split('#').next().unwrap_or(url);
    let exact = if gecko { GECKO_PAGE } else { CHROMIUM_PAGE };
    let by_site: &[&str] = if gecko { &[GECKO_ROOT, GECKO_SITE] } else { &[CHROMIUM_SITE] };
    // Chrome·Edge의 주소창은 http://와 https://를 모두 숨길 수 있어 다른 쪽으로도 찾아본다
    let same_page = [url.to_string(), page.to_string(), other_scheme(page)];
    let of_page = same_page.iter().flat_map(|u| ranked(db.rows(exact, &[u])));
    let of_site = origins(url).into_iter().flat_map(|o| {
        // "https://사이트/"로 시작하는 주소 전부 ('0'은 '/' 바로 다음 글자)
        let (from, to) = (format!("{o}/"), format!("{o}0"));
        by_site.iter().flat_map(|sql| ranked(db.rows(sql, &[&from, &to]))).collect::<Vec<_>>()
    });
    let mut out: Vec<Vec<u8>> = Vec::new();
    for icon in of_page.chain(of_site) {
        if !out.contains(&icon) {
            out.push(icon);
        }
        if out.len() >= limit {
            break;
        }
    }
    out.iter().filter_map(|b| Some(format!("data:{};base64,{}", mime(b)?, crate::media::base64(b)))).collect()
}

/// 아이콘을 찾아볼 사이트 주소들. www 유무를 바꿔 보고, 마지막으로 상위 도메인 하나만 더 본다.
fn origins(url: &str) -> Vec<String> {
    let Some(host) = host_of(url) else { return vec![] };
    let port = url.split('/').nth(2).and_then(|a| a.rsplit('@').next()?.split_once(':')).map_or(String::new(), |(_, p)| format!(":{p}"));
    let schemes = if url.starts_with("http://") { ["http", "https"] } else { ["https", "http"] };
    let bare = host.strip_prefix("www.").unwrap_or(&host);
    let mut hosts = vec![host.clone(), bare.to_string(), format!("www.{bare}")];
    if let Some((_, parent)) = bare.split_once('.') {
        // 여러 사이트가 같이 쓰는 뒷부분이면 남의 아이콘이 되므로 제외
        let labels: Vec<_> = parent.split('.').collect();
        if !shared_suffix(&labels) && !parent.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            hosts.extend([parent.to_string(), format!("www.{parent}")]);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for scheme in schemes {
        for h in &hosts {
            let o = format!("{scheme}://{h}{port}");
            if !out.contains(&o) {
                out.push(o);
            }
        }
    }
    out
}

fn other_scheme(url: &str) -> String {
    match url.strip_prefix("https://") {
        Some(rest) => format!("http://{rest}"),
        None => url.replacen("http://", "https://", 1),
    }
}

/// 상태창 크기에 알맞은 순서로: 48px 이상은 작은 그림부터 → SVG → 나머지는 큰 그림부터
fn ranked(icons: Vec<(i32, Vec<u8>)>) -> Vec<Vec<u8>> {
    let mut out: Vec<_> = icons
        .into_iter()
        .filter_map(|(w, b)| {
            let rank = match mime(&b)? {
                "image/svg+xml" => (1, 0),
                _ if w >= 48 => (0, w),
                _ => (2, -w),
            };
            Some((rank, b))
        })
        .collect();
    out.sort_by_key(|(rank, _)| *rank);
    out.into_iter().map(|(_, b)| b).collect()
}

/// 내용을 보고 그림 종류를 정한다. 모르는 형식이나 너무 큰 것은 쓰지 않는다.
fn mime(b: &[u8]) -> Option<&'static str> {
    if b.is_empty() || b.len() > 512 * 1024 {
        return None;
    }
    if b.starts_with(b"\x89PNG") {
        return Some("image/png");
    }
    if b.starts_with(b"\xff\xd8\xff") {
        return Some("image/jpeg");
    }
    if b.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if b.starts_with(&[0, 0, 1, 0]) {
        return Some("image/x-icon");
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return Some("image/webp");
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    (head.starts_with('<') && head.contains("<svg")).then_some("image/svg+xml")
}

/// Windows에 들어 있는 SQLite(winsqlite3.dll)로 읽기만 한다
pub mod db {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::path::Path;

    #[link(name = "winsqlite3", kind = "raw-dylib")]
    unsafe extern "system" {
        fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
        fn sqlite3_close_v2(db: *mut c_void) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut c_void, sql: *const c_char, len: c_int, stmt: *mut *mut c_void, tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_bind_text(stmt: *mut c_void, i: c_int, text: *const c_char, len: c_int, free: isize) -> c_int;
        fn sqlite3_step(stmt: *mut c_void) -> c_int;
        fn sqlite3_column_int(stmt: *mut c_void, i: c_int) -> c_int;
        fn sqlite3_column_blob(stmt: *mut c_void, i: c_int) -> *const c_void;
        fn sqlite3_column_bytes(stmt: *mut c_void, i: c_int) -> c_int;
        fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    }
    const OK: c_int = 0;
    const ROW: c_int = 100;
    const READONLY_URI: c_int = 0x1 | 0x40;
    const TRANSIENT: isize = -1;

    pub struct Db(*mut c_void);

    impl Db {
        /// 읽기 전용으로만 연다. 옆에 아무 파일도 만들지 않는다.
        pub fn open(file: &Path) -> Option<Self> {
            // Firefox 계열은 새로 쓴 내용을 한동안 옆의 "-wal" 파일에만 둔다. immutable=1은 그 파일을 보지 않는다.
            let mut wal = file.as_os_str().to_owned();
            wal.push("-wal");
            if std::fs::metadata(wal).is_ok_and(|m| m.len() > 0) {
                let db = Self::open_as(file, "mode=ro&readonly_shm=1");
                if let Some(db) = db.filter(|db| !db.rows("SELECT 0, name FROM sqlite_master LIMIT 1", &[]).is_empty()) {
                    return Some(db);
                }
            }
            // immutable=1: 브라우저가 켜져 있어도 잠금 없이 읽는다
            Self::open_as(file, "immutable=1")
        }

        fn open_as(file: &Path, how: &str) -> Option<Self> {
            let path = file.to_str()?.replace('\\', "/");
            let path = path.replace('%', "%25").replace('?', "%3f").replace('#', "%23");
            let uri = CString::new(format!("file:///{path}?{how}")).ok()?;
            let mut db = std::ptr::null_mut();
            let rc = unsafe { sqlite3_open_v2(uri.as_ptr(), &mut db, READONLY_URI, std::ptr::null()) };
            let db = Db(db); // 실패해도 닫아야 한다
            (rc == OK).then_some(db)
        }

        /// (숫자, 내용) 두 열을 돌려주는 조회. 잘못된 DB면 빈 목록.
        pub fn rows(&self, sql: &str, args: &[&str]) -> Vec<(i32, Vec<u8>)> {
            let mut out = Vec::new();
            let Ok(sql) = CString::new(sql) else { return out };
            unsafe {
                let mut stmt = std::ptr::null_mut();
                if sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) != OK {
                    return out;
                }
                let bound = args.iter().enumerate().all(|(i, a)| {
                    sqlite3_bind_text(stmt, i as c_int + 1, a.as_ptr().cast(), a.len() as c_int, TRANSIENT) == OK
                });
                while bound && out.len() < 64 && sqlite3_step(stmt) == ROW {
                    let p: *const u8 = sqlite3_column_blob(stmt, 1).cast();
                    let n = sqlite3_column_bytes(stmt, 1);
                    if !p.is_null() && n > 0 {
                        out.push((sqlite3_column_int(stmt, 0), std::slice::from_raw_parts(p, n as usize).to_vec()));
                    }
                }
                sqlite3_finalize(stmt);
            }
            out
        }
    }

    impl Drop for Db {
        fn drop(&mut self) {
            unsafe {
                sqlite3_close_v2(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str, url: &str) -> (String, String) {
        (name.into(), url.into())
    }

    #[test]
    fn finds_page_by_title() {
        let pages = [
            page("받은편지함", "https://mail.example.com/"),
            page("(12) 노래  제목 - YouTube", "https://www.youtube.com/watch?v=1"),
            page("노래", "about:blank"),
        ];
        assert_eq!(best_page(&pages, "노래 제목"), Some(1));
        assert_eq!(best_page(&pages, "없는 제목"), None);
        assert_eq!(best_page(&pages, ""), None);
        // 짧은 제목은 우연히 들어 있을 수 있으니 앞부분이 같을 때만
        assert_eq!(best_page(&pages, "제목"), None);
    }

    #[test]
    fn ambiguous_sites_are_not_guessed() {
        let two = [page("같은 제목", "https://a.com/1"), page("같은 제목", "https://b.com/1")];
        assert_eq!(best_page(&two, "같은 제목"), None);
        let same = [page("같은 제목", "https://a.com/1"), page("같은 제목", "https://a.com/2")];
        assert_eq!(best_page(&same, "같은 제목"), Some(0));
        // 더 정확히 맞는 쪽이 있으면 그쪽
        let better = [page("같은 제목 모음", "https://a.com/1"), page("같은 제목", "https://b.com/1")];
        assert_eq!(best_page(&better, "같은 제목"), Some(1));
    }

    #[test]
    fn finds_live_channel_by_artist() {
        let live = page("(3) 여울방송 - Twitch", "https://www.twitch.tv/yeoul_01?referrer=raid");
        let other = page("다른채널 - Twitch", "https://www.twitch.tv/other");
        let pages = [page("받은편지함", "https://mail.example.com/"), other.clone(), live.clone()];
        let find = |p: &[(String, String)], artist: &str| artist_pages(p, "새벽 방송  [수다/노래]", artist);
        assert_eq!(find(&pages, "여울방송 (yeoul_01)"), [2]);
        assert_eq!(find(&[page("Yeoul - Twitch", "https://www.twitch.tv/yeoul")], "yeoul"), [0]);
        assert!(find(&pages, "").is_empty());
        assert!(find(&pages, "없는채널 (nobody)").is_empty());
        // 제목이나 주소 한쪽만 맞으면 그 채널을 다룬 다른 글일 수 있다
        assert!(find(&[page("여울방송 - 나무위키", "https://namu.wiki/w/1234")], "여울방송 (yeoul_01)").is_empty());
        assert!(find(&[page("팔로워 통계", "https://stats.example.com/yeoul_01")], "여울방송 (yeoul_01)").is_empty());
        assert!(find(&[page("여울방송국 - Twitch", "https://www.twitch.tv/yeoul_012")], "여울방송 (yeoul_01)").is_empty());
        // 다른 사이트의 같은 채널이 함께 열려 있으면 고르지 않고, 같은 주소면 모두 돌려준다
        let tube = page("여울방송 - YouTube", "https://www.youtube.com/@yeoul_01");
        assert!(find(&[live.clone(), tube], "여울방송 (yeoul_01)").is_empty());
        assert_eq!(find(&[live.clone(), live.clone()], "여울방송 (yeoul_01)"), [0, 1]);
        // 재생 제목이 들어 있는 페이지가 따로 있으면 채널 이름으로 추측하지 않는다
        let song = page("새벽 방송 [수다/노래] 다시보기", "https://example.com/1");
        assert!(find(&[live, song], "여울방송 (yeoul_01)").is_empty());
    }

    #[test]
    fn embedded_player_named_after_its_site() {
        assert!(names_site("Hotmart Player", "player.hotmart.com"));
        assert!(names_site("Example 플레이어", "embed.example.co.kr"));
        assert!(!names_site("Hotmarts Player", "player.hotmart.com"));
        assert!(!names_site("Player", "player.hotmart.com"));
        assert!(!names_site("abc com", "abc.com"));
        assert!(!names_site("localhost", "localhost"));
    }

    #[test]
    fn borrows_tab_title_only_for_bare_player_names() {
        assert!(is_player_name("Hotmart Player", "player.hotmart.com"));
        assert!(is_player_name("Video Player", "cdn.example.com"));
        assert!(!is_player_name("Hotmart 3강 - 색 보정", "player.hotmart.com"));
        assert!(!is_player_name("밤 산책 라이브", "player.example.com"));
        assert!(!is_player_name("", "player.hotmart.com"));
        assert!(looks_like_player("Vimeo Player") && looks_like_player("예시 플레이어"));
        assert!(!looks_like_player("Player 1 인터뷰") && !looks_like_player(""));
    }

    #[test]
    fn shows_page_title_for_embedded_player() {
        // 강의 사이트는 자기 도메인을 쓰고 플레이어만 다른 회사 것이다
        assert_eq!(shown_title("Hotmart Player", "3강 - 색 보정", "class.example.com"), "3강 - 색 보정");
        assert_eq!(shown_title("", "3강 - 색 보정", "class.example.com"), "3강 - 색 보정");
        assert_eq!(shown_title("Record Player", "Record Player - YouTube", "www.youtube.com"), "Record Player");
        assert_eq!(shown_title("Hotmart Player", "", "class.example.com"), "Hotmart Player");
        assert_eq!(shown_title("밤 산책", "예시 음악", "music.example.com"), "밤 산책");
        assert_eq!(without_count("(3) 3강 색 보정 | 강의"), "3강 색 보정 | 강의");
        assert_eq!(without_count("(가) 문제 풀이"), "(가) 문제 풀이");
    }

    #[test]
    fn hosts_and_origins() {
        assert_eq!(host_of("https://User@WWW.Example.com:8080/a?b").as_deref(), Some("www.example.com"));
        assert_eq!(host_of("about:blank"), None);
        assert!(origins("https://play.example.com/x").contains(&"https://example.com".to_string()));
        assert!(!origins("https://example.co.kr/x").iter().any(|o| o == "https://co.kr" || o == "https://www.co.kr"));
        assert!(!origins("https://example.com/x").iter().any(|o| o.ends_with("//com")));
        assert!(!origins("http://192.168.0.1/x").iter().any(|o| o == "http://168.0.1"));
        // 주소창이 http://를 숨겼거나 포트가 있는 주소
        let local = origins("https://media.test:8096/web");
        assert_eq!(local[0], "https://media.test:8096");
        assert!(local.contains(&"http://media.test:8096".to_string()));
        assert_eq!(other_scheme("https://a.com/x"), "http://a.com/x");
        assert_eq!(other_scheme("http://a.com/x"), "https://a.com/x");
    }

    #[test]
    fn ranks_sensible_icons() {
        let png = |n: u8| [b"\x89PNG".as_slice(), &[n]].concat();
        let svg = b"<?xml version=\"1.0\"?><svg/>".to_vec();
        assert_eq!(ranked(vec![(16, png(1)), (180, png(3)), (64, png(2))]), [png(2), png(3), png(1)]);
        assert_eq!(ranked(vec![(16, png(1)), (65535, svg.clone())]), [svg, png(1)]);
        assert_eq!(ranked(vec![(16, png(1)), (32, png(2))]), [png(2), png(1)]);
        assert!(ranked(vec![(64, b"<html>".to_vec())]).is_empty());
    }
}
