//! 정보 창: 이름, 버전, 홈페이지. 메뉴에서 고를 때 만들고, 닫으면 화면까지 없어져 메모리를 쓰지 않는다.

use crate::{APP_NAME, APP_PAGE, lang, tr};
use std::sync::Mutex;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "about";

pub fn title() -> String {
    tr("about").replace("{app}", APP_NAME)
}

/// 이미 열려 있으면 그 창을 앞으로 가져온다
pub fn open(app: &AppHandle) {
    // 메뉴를 누른 자리(창을 돌보는 스레드)에서 만들면 서로 기다리다 멈춘다
    let app = app.clone();
    crate::spawn("about", move || {
        // 만드는 동안 또 눌러도 창이 둘 생기지 않게 차례로 한다
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.unminimize();
            let _ = w.set_focus();
            return;
        }
        let made = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("about.html".into()))
            .title(title())
            .inner_size(340.0, 330.0)
            .center()
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .visible(false)
            // 다 그린 뒤에 보여 준다. 하얀 창이 번쩍이지 않게.
            .on_page_load(|w, page| {
                if page.event() == PageLoadEvent::Finished && page.url().path().ends_with("about.html") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            })
            .build();
        if let Err(e) = made {
            crate::log::log(&format!("about: {e}"));
        }
    });
}

/// 화면(about.html)에 보일 것
#[tauri::command]
pub fn about() -> serde_json::Value {
    serde_json::json!({
        "name": APP_NAME, "version": env!("CARGO_PKG_VERSION"), "page": APP_PAGE, "lang": lang::now(),
        "logo": include_str!("../icons/icon.svg"),
    })
}

/// 홈페이지를 기본 브라우저로 연다. 주소는 화면에서 받지 않는다.
#[tauri::command]
pub fn open_page() {
    browse(APP_PAGE);
}

fn browse(url: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        use windows::core::{HSTRING, w};
        ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
    #[cfg(not(windows))]
    let _ = url;
}
