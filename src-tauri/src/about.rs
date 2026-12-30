//! 정보 창: 이름, 버전, 홈페이지, 후원 링크. 메뉴에서 고를 때 만들고, 닫으면 화면까지 없어져 메모리를 쓰지 않는다.

use crate::{APP_NAME, APP_PAGE, lang, tr};
use std::sync::Mutex;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "about";

/// 후원 페이지. 저장소의 .github/FUNDING.yml, README와 같아야 한다 (tests/strings_test.py).
const SPONSOR: [(&str, &str); 2] = [
    ("GitHub Sponsors", "https://github.com/sponsors/chrisbk1111"),
    ("Buy Me a Coffee", "https://buymeacoffee.com/chrisbk"),
];

pub fn title() -> String {
    tr("about").replace("{app}", APP_NAME)
}

pub fn open(app: &AppHandle) {
    show(app, LABEL, "about.html", title(), (340.0, 400.0));
}

/// 메뉴에서 여는 작은 창 하나 (연결 창도 쓴다). 이미 열려 있으면 그 창을 앞으로 가져온다.
pub fn show(app: &AppHandle, label: &'static str, file: &'static str, title: String, (w, h): (f64, f64)) {
    // 메뉴를 누른 자리(창을 돌보는 스레드)에서 만들면 서로 기다리다 멈춘다
    let app = app.clone();
    crate::spawn("about", move || {
        // 만드는 동안 또 눌러도 창이 둘 생기지 않게 차례로 한다
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.unminimize();
            let _ = w.set_focus();
            return;
        }
        let made = WebviewWindowBuilder::new(&app, label, WebviewUrl::App(file.into()))
            .title(title)
            .inner_size(w, h)
            .center()
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .visible(false)
            // 다 그린 뒤에 보여 준다. 하얀 창이 번쩍이지 않게.
            .on_page_load(move |w, page| {
                if page.event() == PageLoadEvent::Finished && page.url().path().ends_with(file) {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            })
            .build();
        if let Err(e) = made {
            crate::log::log(&format!("{label}: {e}"));
        }
    });
}

/// 화면(about.html)에 보일 것
#[tauri::command]
pub fn about() -> serde_json::Value {
    serde_json::json!({
        "name": APP_NAME, "version": env!("CARGO_PKG_VERSION"), "page": APP_PAGE, "lang": lang::now(),
        "sponsor": SPONSOR.map(|(name, _)| name),
        "logo": include_str!("../icons/icon.svg"),
    })
}

/// 홈페이지를 기본 브라우저로 연다. 주소는 화면에서 받지 않는다.
#[tauri::command]
pub fn open_page() {
    browse(APP_PAGE);
}

/// 후원 페이지를 기본 브라우저로 연다. 화면은 몇 번째인지만 알린다.
#[tauri::command]
pub fn open_sponsor(n: usize) {
    if let Some((_, url)) = SPONSOR.get(n) {
        browse(url);
    }
}

pub fn browse(url: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        use windows::core::{HSTRING, w};
        ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
    #[cfg(not(windows))]
    let _ = url;
}
