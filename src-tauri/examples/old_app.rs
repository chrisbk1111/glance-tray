//! 시험용 예전 앱 (tests/app_test.py, tests/setup_test.py가 taskbar-status.exe로 이름을 바꿔 켠다). 이름을 바꾸기 전의 상태창처럼
//! 같은 종류의 창과 자기 뮤텍스를 갖고 있다가, Windows가 앱을 닫을 때 보내는 말(WM_ENDSESSION)을 받으면 7을 남기고 꺼진다.
//! 진짜처럼 그 말은 보이지 않는 창(Tao Thread Event Target)만 알아듣는다.
//!
//!     old_app 뮤텍스이름 [stubborn]     stubborn: 닫으라는 말을 듣지 않는다
//!     old_app --setup                  설치 프로그램이 부른 것. 바로 끝난다

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{CreateMutexW, ExitProcess};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

unsafe extern "system" fn window(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_ENDSESSION && wp.0 == 1 && std::env::args().nth(2).is_none() {
            ExitProcess(7);
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

unsafe extern "system" fn other(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--setup") {
        return;
    }
    unsafe {
        let _held = std::env::args().nth(1).map(|name| CreateMutexW(None, true, &HSTRING::from(name)).unwrap());
        for (class, title) in [(w!("Tauri Window"), w!("작업 상태창")), (w!("Tao Thread Event Target"), w!(""))] {
            let proc = if title.is_empty() { window } else { other };
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, ..Default::default() });
            CreateWindowExW(Default::default(), class, title, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
        }
        println!("ready");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}
