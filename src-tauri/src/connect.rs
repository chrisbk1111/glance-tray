//! 브라우저 연결 창: 이 PC의 브라우저를 고르면 확장 프로그램을 설치하는 방법을 보여 주고, 연결됐는지 알려 준다.
//!
//! 설치 방법은 브라우저마다 다르다. 위에서부터 되는 것을 쓴다.
//! - store: 스토어의 설치 페이지를 그 브라우저로 연다. 주소와 ID는 stores.json에 적는다. 비어 있으면 없는 것으로 본다.
//! - file: Mozilla가 서명한 파일을 그 브라우저로 연다. src-tauri/signed/extension.xpi가 있을 때만 앱에 들어간다(build.rs).
//! - folder: 꺼내 놓은 확장 폴더를 사용자가 직접 불러온다.

use crate::browsers::{self, Browser, Installed};
use crate::{Shared, about, link, media, tr};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

pub const LABEL: &str = "connect";

#[cfg(signed_xpi)]
const SIGNED: Option<&[u8]> = Some(include_bytes!("../signed/extension.xpi"));
#[cfg(not(signed_xpi))]
const SIGNED: Option<&[u8]> = None;

pub fn title() -> String {
    tr("connect").into()
}

pub fn open(app: &AppHandle) {
    about::show(app, LABEL, "connect.html", title(), (440.0, 600.0));
}

/// stores.json에 적은 값. 비어 있으면 None
pub fn store(place: &str, key: &str) -> Option<String> {
    let all: Value = serde_json::from_str(include_str!("stores.json")).unwrap_or_default();
    all[place][key].as_str().filter(|v| !v.is_empty()).map(Into::into)
}

/// 이 브라우저에서 여는 설치 페이지. Edge가 아닌 Chromium 계열은 모두 Chrome 웹 스토어에서 설치한다.
fn page(b: &Browser) -> Option<String> {
    if b.gecko {
        return store("firefox", "page");
    }
    let own = if b.name.starts_with("Edge") { store("edge", "page") } else { None };
    own.or_else(|| store("chrome", "page"))
}

fn way(b: &Browser, page: Option<&str>, signed: bool) -> &'static str {
    match (page, b.gecko && signed) {
        (Some(_), _) => "store",
        (None, true) => "file",
        (None, false) => "folder",
    }
}

/// Edge는 Chrome 웹 스토어에서 처음 설치할 때 허용할지 묻는다
fn from_other_store(b: &Browser, page: Option<&str>) -> bool {
    b.name.starts_with("Edge") && page.is_some_and(|p| p.starts_with("https://chromewebstore.google.com/"))
}

/// 확장을 직접 불러오는 화면. 브라우저 밖에서는 열 수 없어 주소창에 붙여 넣어야 한다.
fn address(b: &Browser) -> &'static str {
    match (b.gecko, b.name.starts_with("Edge")) {
        (true, _) => "about:debugging#/runtime/this-firefox",
        (_, true) => "edge://extensions",
        _ => "chrome://extensions",
    }
}

/// now: 지금 연결된 브라우저들, before: 전에 연결한 적이 있는 브라우저들의 이름
fn state(name: &str, now: &[String], before: &[String]) -> &'static str {
    let has = |list: &[String]| list.iter().any(|n| n == name);
    if has(now) { "on" } else if has(before) { "before" } else { "off" }
}

/// 화면(connect.html)이 열려 있는 동안 되풀이해 부른다
#[tauri::command(async)]
pub fn connect_list(shared: State<'_, Shared>) -> Value {
    let (now, before) = (shared.link.connected(), link::before());
    let mut list: Vec<_> = browsers::installed().into_iter().map(|Installed { browser: b, .. }| {
        let page = page(&b);
        json!({ "name": b.name, "gecko": b.gecko, "state": state(&b.name, &now, &before), "way": way(&b, page.as_deref(), SIGNED.is_some()), "address": address(&b), "other": from_other_store(&b, page.as_deref()) })
    }).collect();
    // 무설치판처럼 Windows의 목록에 없는 브라우저도 연결돼 있으면 보여 준다
    for name in &now {
        if !list.iter().any(|b| b["name"] == **name) {
            list.push(json!({ "name": name, "state": "on" }));
        }
    }
    json!({ "lang": crate::lang::now(), "folder": link::folder(), "browsers": list })
}

#[tauri::command(async)]
pub fn connect_icon(name: String) -> Option<media::MediaIcon> {
    // 명령을 받는 스레드에는 COM이 준비돼 있지 않아, 없으면 Windows가 아이콘을 주지 않는다
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    find(&name).map(|i| media::icon(&i.app))
}

/// what: "store" 설치 페이지 | "file" 서명된 파일 | "browser" 브라우저만 | "folder" 확장 폴더. 주소와 경로는 화면에서 받지 않는다.
#[tauri::command(async)]
pub fn connect_open(name: String, what: String) -> bool {
    // 누군가 지웠을 수 있으니 파일과 등록을 다시 맞춘다
    let Some(folder) = link::install() else { return false };
    if what == "folder" {
        return start(Path::new("explorer.exe"), Some(&folder.to_string_lossy()));
    }
    let Some(Installed { browser, exe, .. }) = find(&name) else { return false };
    match what.as_str() {
        "browser" => start(&exe, None),
        "store" => page(&browser).is_some_and(|p| start(&exe, Some(&p))),
        "file" if browser.gecko => signed(&folder).is_some_and(|f| start(&exe, Some(&f.to_string_lossy()))),
        _ => false,
    }
}

fn find(name: &str) -> Option<Installed> {
    browsers::installed().into_iter().find(|i| i.browser.name == name)
}

/// 서명된 파일을 확장 폴더 옆에 꺼내 놓는다
fn signed(folder: &Path) -> Option<PathBuf> {
    let file = folder.with_file_name("glance-tray.xpi");
    std::fs::write(&file, SIGNED?).ok()?;
    Some(file)
}

fn start(program: &Path, arg: Option<&str>) -> bool {
    std::process::Command::new(program).args(arg).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &str, gecko: bool) -> Browser {
        Browser { name: name.into(), gecko }
    }

    #[test]
    fn picks_the_easiest_way_that_works() {
        let (chrome, zen) = (b("Chrome", false), b("Zen", true));
        assert_eq!((way(&chrome, None, true), way(&chrome, Some("https://a"), true)), ("folder", "store"));
        assert_eq!((way(&zen, None, false), way(&zen, None, true), way(&zen, Some("https://a"), true)), ("folder", "file", "store"));
        assert_eq!((address(&b("Edge Beta", false)), address(&b("Whale", false))), ("edge://extensions", "chrome://extensions"));
        assert!(address(&zen).starts_with("about:debugging"));
        let chrome_store = page(&b("Edge", false));
        assert!(from_other_store(&b("Edge", false), chrome_store.as_deref()) && !from_other_store(&chrome, chrome_store.as_deref()));
    }

    #[test]
    fn tells_connected_from_connected_before() {
        let (now, before) = (vec!["Zen".to_string()], vec!["Zen".to_string(), "Chrome".to_string()]);
        assert_eq!(["Zen", "Chrome", "Edge"].map(|n| state(n, &now, &before)), ["on", "before", "off"]);
    }

    /// 적은 주소가 정말 스토어의 것이고, 적은 ID가 확장 ID의 꼴인지
    #[test]
    fn stores_are_filled_in_correctly() {
        for (place, start) in [("chrome", "https://chromewebstore.google.com/"), ("edge", "https://microsoftedge.microsoft.com/addons/"), ("firefox", "https://addons.mozilla.org/")] {
            assert!(store(place, "page").is_none_or(|p| p.starts_with(start)), "{place}");
            let (id, page) = (store(place, "id"), store(place, "page"));
            assert!(id.is_none() || page.is_none_or(|p| p.ends_with(id.as_deref().unwrap())), "{place}");
            assert!(id.is_none_or(|id| id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c))), "{place}");
        }
    }
}
