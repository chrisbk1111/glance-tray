//! 창 배치.
//!
//! - 상태창 창(pill, 280×40): "알림 영역 옆"이면 작업 표시줄(Shell_TrayWnd)의 자식 창으로 붙인다.
//!   그러면 자동 숨김이나 Windhawk로 바꾼 숨김 속도까지 작업 표시줄과 한 몸처럼 움직인다.
//!   (TrafficMonitor와 같은 방식. Windows가 공식 지원하는 방법은 아니라 업데이트 때 깨질 수 있다.)
//!   다른 프로그램(시스템 모니터 등)의 창, 앱 버튼, 위젯 버튼과 겹치지 않는 자리를 고른다 (자리 계산은 place.rs).
//!   좁은 틈뿐이면 상태창이 좁아지고, 그것도 안 되면 작업 표시줄 바로 옆에 띄운다.
//!   붙어 있는 동안 창은 늘 작업 표시줄만큼 넓고, 상태창이 있는 부분만 남기고 잘라 둔다(SetWindowRgn). 자리가 바뀌면 창은 그대로 두고
//!   화면 안에서 상태창이 움직이며, 잘라 둔 모양이 그 뒤를 따라간다. 창을 프레임마다 옮기면 웹 화면이 늦게 따라와 떨린다.
//!   둘레의 창이 생기고 없어지고 움직이는 것은 Windows의 알림(SetWinEventHook)으로 바로 안다. 0.5초마다 다시 보는 것은 놓쳤을 때를 위한 것이다.
//!   "화면 위"는 항상 위에 띄운다. "바탕화면 위젯"은 아이콘 창 바로 앞에 둔다. 두 위치 모두 끌어서 옮긴다.
//! - 패널 창(panel, 360×560): 위젯에서는 일반 창 뒤에, 그 외에는 항상 위에 뜨는 별도 창. 자세히 보기와 목록이 이 창을 같이 쓴다. 열 때마다 상태창 바로 위로 옮기고,
//!   패널이 차지한 자리 밖의 투명한 부분은 클릭이 뒤로 통과하게 한다. 바탕화면에서 위에 자리가 없으면 아래로 연다.
//!   화면 위와 위젯에서는 바깥을 눌러도 닫지 않고, 상태창을 끌면 같이 움직인다.
//!
//! - 작업 표시줄에 붙인 상태창은 다른 프로세스(탐색기) 창의 자식이라 WebView2가 마우스 입력을 받지 못한다.
//!   그래서 저수준 마우스 훅으로 상태창 위의 클릭·휠·움직임을 직접 잡아 화면에 "pill-input" 이벤트로 넘긴다.
//!   왼쪽 클릭은 막지 않고 작업 표시줄에도 그대로 보내서, 작업 표시줄이 활성 창이 되게 한다.
//!   자동 숨김 작업 표시줄은 활성 창인 동안 숨지 않으므로 패널을 누르러 가는 동안 내려가지 않는다.
//!
//! 창 스타일은 tao(창 라이브러리)의 메서드를 쓰지 않고 Win32로 직접 바꾼다.
//! (tao가 스타일을 다시 계산하면 직접 넣은 값이 지워지기 때문)

use crate::log::log;
use crate::place::{self, Area};
use crate::{PANEL_H, PANEL_W, PILL_H, PILL_LEAST, PILL_W, Shared};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmFlush, DwmGetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, GetMonitorInfoW, GetRegionData, GetWindowRgn, RGNDATAHEADER, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromRect, SetWindowRgn,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, SendInput, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SetWindowSubclass, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GW_CHILD, GW_HWNDNEXT, GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetCursorPos,
    GetLayeredWindowAttributes, GetParent, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect, HWND_TOP, HWND_TOPMOST, IsWindow,
    IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, SM_SWAPBUTTON, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetParent,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_CHILD, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
    EndMenu, HMENU, PostMessageW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, WM_NULL,
    CallNextHookEx, DispatchMessageW, GetClassNameW, GetForegroundWindow, GetShellWindow, SwitchToThisWindow, GetWindowThreadProcessId, SetForegroundWindow, GetMessageW, HC_ACTION, MSG, MSLLHOOKSTRUCT, HHOOK, SetWindowsHookExW,
    TranslateMessage, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    HWND_BOTTOM, HWND_NOTOPMOST, IsHungAppWindow, WM_MOUSEACTIVATE, MA_NOACTIVATE, IsIconic,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, GA_ROOT, GetAncestor, WindowFromPoint, PostThreadMessageW, UnhookWindowsHookEx, SetTimer, WM_APP, WM_TIMER,
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, OBJID_WINDOW,
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_EX_APPWINDOW,
};
use windows::core::{PCWSTR, w};

static PILL: AtomicIsize = AtomicIsize::new(0);
static PANEL: AtomicIsize = AtomicIsize::new(0);
static WATCHER: OnceLock<std::thread::Thread> = OnceLock::new();
static WIDGET: AtomicBool = AtomicBool::new(false);
static RELAYOUT: AtomicBool = AtomicBool::new(true);
/// 화면이 그릴 준비가 됐는지. 켠 직후 미디어를 읽는 동안만 숨긴다 (그 뒤에는 작업이 없으면 안내를 보여 준다)
static PILL_WANTED: AtomicBool = AtomicBool::new(false);
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
/// 패널을 열 때 상태창 위쪽 끝(화면 좌표). 작업 표시줄이 숨어 상태창이 움직였는지 보는 데 쓴다.
static PANEL_ANCHOR_TOP: AtomicI32 = AtomicI32::new(0);
/// 작업 표시줄 모드에서는 붙일 자리가 없어 옆에 띄운 경우에도 같은 방식으로 입력을 보낸다.
static TRAY_INPUT: AtomicBool = AtomicBool::new(false);
/// 실제로 작업 표시줄 자식 창인지
static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// 붙어 있는 작업 표시줄 창
static TASKBAR: AtomicIsize = AtomicIsize::new(0);
/// 상태창을 누르기 직전의 활성 창. 패널을 닫을 때 작업 표시줄 대신 이 창으로 활성을 돌려준다.
static PREV_FG: AtomicIsize = AtomicIsize::new(0);
/// 바탕화면에서 상태창을 끄는 중인지 (그동안 자리를 다시 잡지 않는다)
static DRAGGING: AtomicBool = AtomicBool::new(false);
/// 작업 표시줄에서 자리를 고르는 중인지: 0 아님, 1 원래 자리에 있음, 2 옮겨 있거나 앱 버튼이 가까이 있음
static SEATED: AtomicU32 = AtomicU32::new(0);
/// 작업 표시줄이 그린 것들. taskprog.rs가 읽어 알려 준다. 아직 읽은 적이 없으면 None.
static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);
/// 열려 있는 패널에 필요한 높이(CSS px)와, 화면에 마지막으로 알려 준 자리
static PANEL_NEED: AtomicI32 = AtomicI32::new(0);
/// 패널 창을 몇 번 열었는지
static OPENS: AtomicU32 = AtomicU32::new(0);
static PANEL_AT: Mutex<Option<At>> = Mutex::new(None);
static APP: OnceLock<AppHandle> = OnceLock::new();
/// 상태창에서 연 설정 메뉴가 떠 있는지. 그동안에는 활성 창을 바꾸거나 패널을 닫지 않는다. 그러면 메뉴도 닫힌다.
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
/// 작업 표시줄에 붙은 창 안에서 상태창이 보이는 부분 (왼쪽 끝, 오른쪽 끝). 창 전체가 상태창이면 둘 다 0
static EDGES: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];
/// 상태창이 화면에 보이는지. 작업 표시줄이 숨었거나 다른 창이 덮고 있으면 긴 제목을 흘려보내지 않는다.
static SEEN: AtomicBool = AtomicBool::new(true);
/// 화면에 마지막으로 알려 준 자리 (화면이 나중에 켜졌을 때 물어본다)
static PILL_AT: Mutex<Option<PillAt>> = Mutex::new(None);

fn hwnd(a: &AtomicIsize) -> HWND {
    HWND(a.load(Ordering::SeqCst) as *mut core::ffi::c_void)
}

/// 설정이 바뀌었을 때 다음 감시 주기에 위치를 다시 잡게 한다.
pub fn request_relayout() {
    RELAYOUT.store(true, Ordering::SeqCst);
    if let Some(thread) = WATCHER.get() {
        thread.unpark();
    }
}

pub fn set_pill_visible(visible: bool) {
    if PILL_WANTED.swap(visible, Ordering::SeqCst) != visible {
        request_relayout();
    }
}

pub fn start(app: AppHandle, pill: &WebviewWindow, panel: &WebviewWindow) -> tauri::Result<()> {
    let ph = pill.hwnd()?;
    let nh = panel.hwnd()?;
    PILL.store(ph.0 as isize, Ordering::SeqCst);
    PANEL.store(nh.0 as isize, Ordering::SeqCst);
    panel_memory(&app, false);
    let _ = APP.set(app.clone());
    crate::old::mark(ph);
    crate::old::mark(nh);
    unsafe {
        let _ = SetWindowSubclass(ph, Some(widget_mouse), 1, 0);
        let _ = SetWindowSubclass(nh, Some(widget_mouse), 1, 0);
        // 도구 창: Alt+Tab·작업 표시줄에 안 보이고, 눌러도 쓰던 창의 포커스를 뺏지 않는다.
        let ex = GetWindowLongPtrW(ph, GWL_EXSTYLE);
        SetWindowLongPtrW(ph, GWL_EXSTYLE, ex | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize);
        // 패널은 클릭 통과(WS_EX_TRANSPARENT)를 켜고 끌 수 있게 레이어드로 둔다.
        let ex = GetWindowLongPtrW(nh, GWL_EXSTYLE);
        SetWindowLongPtrW(nh, GWL_EXSTYLE, ex | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0) as isize);
        let _ = SetLayeredWindowAttributes(nh, COLORREF(0), 255, LWA_ALPHA);
    }
    let (tx, rx) = std::sync::mpsc::channel::<PillInput>();
    let _ = INPUT_TX.set(std::sync::Mutex::new(tx));
    let emitter = app.clone();
    crate::spawn("input", move || {
        for ev in rx {
            let _ = emitter.emit("pill-input", ev);
        }
    });
    crate::spawn("hook", hook_thread);
    crate::spawn("events", event_thread);
    crate::spawn("watch", move || watch(app));
    Ok(())
}

/// 클릭과 휠은 받되, 위젯을 클릭할 때 일반 창 앞으로 가져오지 않는다.
unsafe extern "system" fn widget_mouse(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == ASK_MENU {
        if let Some(app) = APP.get() {
            menu_show(app);
        }
        return LRESULT(0);
    }
    if msg == WM_MOUSEACTIVATE && WIDGET.load(Ordering::SeqCst) {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

/// 패널이 숨은 동안 WebView2가 캐시를 줄일 수 있게 한다. 이전 런타임은 기본 동작을 쓴다.
fn panel_memory(app: &AppHandle, open: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows::core::Interface;
    let Some(panel) = app.get_webview_window("panel") else { return };
    let _ = panel.with_webview(move |view| unsafe {
        if let Ok(web) = view.controller().CoreWebView2().and_then(|web| web.cast::<ICoreWebView2_19>()) {
            let target = if open { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
            let _ = web.SetMemoryUsageTargetLevel(target);
        }
    });
}

/// 창을 차례로 훑을 때의 끝. 실제 창은 이보다 훨씬 적다.
const MANY: usize = 5000;

/// Windows가 아이콘을 그리는 최상위 창. 바탕화면 보기와 탐색기 재시작 뒤에는 순서나 핸들이 달라진다.
fn desktop_layer() -> HWND {
    unsafe {
        let shell = GetShellWindow();
        let has_icons = |h| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok();
        if !shell.0.is_null() && has_icons(shell) {
            return shell;
        }
        // 세는 동안 창 순서가 바뀌면 같은 창을 돌고 돌 수 있어 끝을 정해 둔다
        let next = |after| FindWindowExW(None, after, w!("WorkerW"), PCWSTR::null()).ok();
        std::iter::successors(next(None), |h| next(Some(*h))).take(MANY).find(|h| has_icons(*h)).unwrap_or(shell)
    }
}

/// 위젯 창만 옮긴다. 탐색기에 자식 창으로 넣지 않아 WebView 입력과 화면 좌표를 그대로 쓸 수 있다.
fn stack_widget(desktop: HWND, pill: HWND, panel: Option<HWND>) {
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let mut below = desktop;
        for window in panel.into_iter().chain([pill]) {
            let previous = GetWindow(below, GW_HWNDPREV).ok();
            if previous != Some(window) || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 {
                let after = match previous {
                    _ if below.0.is_null() => HWND_BOTTOM,
                    Some(h) if h != window && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 => h,
                    _ if GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 => HWND_NOTOPMOST,
                    _ => HWND_TOP,
                };
                let _ = SetWindowPos(window, Some(after), 0, 0, 0, 0, flags);
            }
            below = window;
        }
    }
}

/// 상태창이 보이는 자리 (화면 좌표)
fn pill_area() -> Option<Area> {
    shown_part(hwnd(&PILL))
}

fn shown_part(pill: HWND) -> Option<Area> {
    let a = window_area(pill)?;
    let (l, r) = (EDGES[0].load(Ordering::Relaxed), EDGES[1].load(Ordering::Relaxed));
    Some(if l < r { Area { l: a.l + l, r: a.l + r, ..a } } else { a })
}

fn dpi_scale(h: HWND) -> f64 {
    let dpi = unsafe { GetDpiForWindow(h) };
    if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 }
}

/* ---------- 패널 ---------- */

/// 화면이 상태창 자리에 맞춰 그릴 수 있게 알려 주는 값 (CSS px)
#[derive(Clone, Copy, PartialEq, serde::Serialize)]
struct At {
    /// 패널 창 안에서 상태창의 왼쪽 끝
    x: f64,
    /// 상태창 위로(아래로 열면 아래로) 쓸 수 있는 높이
    room: f64,
    /// 상태창 아래로 여는지
    below: bool,
    /// 상태창의 폭
    w: f64,
}

impl At {
    /// 화면이 다르게 그려야 하는지. 패널은 상태창의 가운데에 맞추므로, 폭만 달라진 것은 상관없다.
    fn same(self, o: At) -> bool {
        (self.x + self.w / 2.0 - o.x - o.w / 2.0).abs() < 0.6 && self.room == o.room && self.below == o.below
    }
}

#[derive(Clone, serde::Serialize)]
struct Opened {
    n: u32,
    view: String,
    #[serde(flatten)]
    at: At,
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Self {
        Area { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}

pub fn window_area(h: HWND) -> Option<Area> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.is_ok().then(|| r.into())
}

struct Screen {
    full: Area,
    /// 작업 표시줄 등을 뺀 자리
    work: Area,
    scale: f64,
}

fn screen(m: HMONITOR) -> Screen {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dx, mut dy) = (96, 96);
    unsafe {
        let _ = GetMonitorInfoW(m, &mut mi);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    Screen { full: mi.rcMonitor.into(), work: mi.rcWork.into(), scale: dx as f64 / 96.0 }
}

/// 창을 옮긴다. 배율이 다른 모니터로 넘어가면 창 라이브러리가 크기를 제멋대로 다시 바꾸므로, 다르면 한 번 더 맞춘다.
fn put(h: HWND, x: i32, y: i32, w: i32, ht: i32) {
    let want = Area { l: x, t: y, r: x + w, b: y + ht };
    for _ in 0..3 {
        if window_area(h) == Some(want) {
            break;
        }
        let _ = unsafe { SetWindowPos(h, None, x, y, w, ht, SWP_NOACTIVATE | SWP_NOZORDER) };
    }
}

/// 패널 창을 상태창에 맞춰 옮긴다. now는 이미 열려 있을 때의 방향.
fn place_panel(now: Option<bool>) -> Option<At> {
    let panel = hwnd(&PANEL);
    let p = pill_area()?;
    let sc = screen(unsafe { MonitorFromRect(&RECT { left: p.l, top: p.t, right: p.r, bottom: p.b }, MONITOR_DEFAULTTONEAREST) });
    let s = sc.scale;
    let (w, h) = ((PANEL_W * s).round() as i32, (PANEL_H * s).round() as i32);
    let x = ((p.l + p.r) / 2 - w / 2).clamp(sc.full.l, (sc.full.r - w).max(sc.full.l));
    let embedded = EMBEDDED.load(Ordering::SeqCst);
    let bounds = if embedded { sc.full } else { sc.work };
    let above = (p.t - bounds.t) as f64 / s;
    let below = (bounds.b - p.b) as f64 / s;
    let down = if embedded {
        below > above
    } else {
        place::opens_below(above, below, PANEL_NEED.load(Ordering::SeqCst) as f64, now)
    };
    put(panel, x, if down { p.b } else { p.t - h }, w, h);
    PANEL_ANCHOR_TOP.store(p.t, Ordering::SeqCst);
    Some(At { x: (p.l - x) as f64 / s, room: PANEL_H.min(if down { below } else { above }), below: down, w: (p.r - p.l) as f64 / s })
}

/// 상태창이 옮겨졌으면 열려 있는 패널도 따라가고, 화면이 달라져야 하면 알려 준다
fn follow_panel(app: &AppHandle) {
    if !PANEL_OPEN.load(Ordering::SeqCst) {
        return;
    }
    // 창을 옮기는 동안 잠금을 쥐고 있으면 안 된다: 창 주인(메인 스레드)이 같은 잠금을 기다리고 있으면 서로 멈춘다
    let last = *PANEL_AT.lock().unwrap();
    let at = place_panel(last.map(|a| a.below));
    if let Some(now) = at && last.is_none_or(|l| !now.same(l)) {
        *PANEL_AT.lock().unwrap() = at;
        let _ = app.emit("ui-move", at);
    }
}

/// 지금까지 패널 창을 연 횟수
pub fn opens() -> u32 {
    OPENS.load(Ordering::SeqCst)
}

/// need: 보여 줄 내용의 높이(CSS px). 위아래 중 어느 쪽으로 열지 고르는 데 쓴다.
pub fn panel_show(app: &AppHandle, open: bool, view: &str, need: f64) {
    let panel = hwnd(&PANEL);
    let pill = hwnd(&PILL);
    unsafe {
        if !open {
            PANEL_OPEN.store(false, Ordering::SeqCst);
            let _ = ShowWindow(panel, SW_HIDE);
            panel_memory(app, false);
            // 상태창·패널 때문에 작업 표시줄이 활성인 채로 남아 있으면, 원래 쓰던 창으로 돌려준다.
            // 그래야 마우스가 작업 표시줄을 떠나는 대로 바로 숨는다. (바깥을 눌러 닫혔으면 이미 그 창이 활성이라 할 일 없음)
            if EMBEDDED.load(Ordering::SeqCst) && !MENU_OPEN.load(Ordering::SeqCst) {
                let fg = GetForegroundWindow();
                let tb = hwnd(&TASKBAR);
                if fg == tb || fg == panel || fg == pill || GetWindowThreadProcessId(fg, None) == GetWindowThreadProcessId(tb, None) {
                    give_back();
                }
            }
            app.state::<Shared>().rects.lock().unwrap().clear();
            return;
        }
        PANEL_NEED.store(need.ceil() as i32, Ordering::SeqCst);
        let Some(at) = place_panel(None) else { return };
        *PANEL_AT.lock().unwrap() = Some(at);
        panel_memory(app, true);
        if WIDGET.load(Ordering::SeqCst) {
            stack_widget(desktop_layer(), pill, Some(panel));
            let _ = ShowWindow(panel, SW_SHOWNOACTIVATE);
        } else {
            let _ = SetWindowPos(panel, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        TAPPED.store(NOT_TAPPED, Ordering::SeqCst);
        // 작업 표시줄에 붙어 있으면 작업 표시줄을 활성 창으로 (클릭이 이미 그렇게 했으면 아무 일도 없다)
        if EMBEDDED.load(Ordering::SeqCst) {
            let tb = hwnd(&TASKBAR);
            if GetForegroundWindow() != tb {
                force_foreground(tb);
            }
        }
        PANEL_OPEN.store(true, Ordering::SeqCst);
        request_relayout();
        let n = OPENS.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = app.emit("ui-open", Opened { n, view: view.to_string(), at });
    }
}

/// 원래 쓰던 창을 다시 활성으로
fn give_back() {
    unsafe {
        let prev = hwnd(&PREV_FG);
        log(&format!("give back: fg={} prev={}", win_desc(GetForegroundWindow()), win_desc(prev)));
        let target = if !prev.0.is_null() && IsWindow(Some(prev)).as_bool() && IsWindowVisible(prev).as_bool() {
            prev
        } else {
            // 기억한 창이 없으면 바탕화면으로
            GetShellWindow()
        };
        if !target.0.is_null() {
            force_foreground(target);
        }
    }
}

/* ---------- 상태창에서 여는 설정 메뉴 ---------- */

const ASK_MENU: u32 = WM_APP + 1;

/// 메뉴는 고르거나 닫을 때까지 돌아오지 않는다. 화면이 시킨 일을 처리하는 도중에 띄우면 그동안 화면이 멈추므로,
/// 알림 영역 아이콘을 누른 것처럼 창에 온 메시지에서 띄운다.
pub fn ask_menu() {
    let _ = unsafe { PostMessageW(Some(hwnd(&PANEL)), ASK_MENU, WPARAM(0), LPARAM(0)) };
}

fn menu_show(app: &AppHandle) {
    // 메뉴를 띄워 둔 채 또 누르면 닫는다
    if MENU_OPEN.swap(true, Ordering::SeqCst) {
        let _ = unsafe { EndMenu() };
        return;
    }
    if let (Some((menu, owner)), Some(at)) = (crate::menu_now(app), cursor()) {
        let owner = HWND(owner as *mut core::ffi::c_void);
        remember_foreground();
        unsafe {
            // 메뉴 주인이 활성 창이어야 바깥을 눌렀을 때 메뉴가 닫힌다
            take_foreground(owner);
            let _ = TrackPopupMenu(HMENU(menu as *mut core::ffi::c_void), TPM_BOTTOMALIGN | TPM_LEFTALIGN, at.x, at.y, None, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        }
        let owner = owner.0 as isize;
        std::thread::spawn(move || {
            // 정보 창처럼 고른 것이 창을 여는 일이면 그 창이 활성이 된다. 그럴 틈을 준 뒤에도 그대로면 쓰던 창으로 돌려준다.
            std::thread::sleep(Duration::from_millis(250));
            if !MENU_OPEN.load(Ordering::SeqCst) && unsafe { GetForegroundWindow() }.0 as isize == owner {
                give_back();
            }
        });
    }
    MENU_OPEN.store(false, Ordering::SeqCst);
    let _ = app.emit("menu-closed", ());
}

fn win_desc(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    format!("{:x}({})", h.0 as usize, String::from_utf16_lossy(&buf[..n.max(0) as usize]))
}

/// 다른 프로세스 창이 활성이어도 활성 창을 바꾼다. take_foreground로 안 되면 SwitchToThisWindow.
fn force_foreground(h: HWND) -> bool {
    take_foreground(h) || unsafe {
        SwitchToThisWindow(h, true);
        std::thread::sleep(Duration::from_millis(30));
        let now = GetForegroundWindow();
        log(&format!("foreground switch: now={}", win_desc(now)));
        now == h
    }
}

/// 지금 활성 창의 입력 큐에 잠깐 붙어서 SetForegroundWindow
fn take_foreground(h: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg == h {
            return true;
        }
        let me = GetCurrentThreadId();
        let other = GetWindowThreadProcessId(fg, None);
        // 응답 없는 창에 입력을 이어 붙이면 우리까지 같이 멈춘다
        let attached = other != 0 && other != me && !IsHungAppWindow(fg).as_bool() && AttachThreadInput(me, other, true).as_bool();
        let mut ok = SetForegroundWindow(h).as_bool();
        if attached {
            let _ = AttachThreadInput(me, other, false);
        }
        let mut dummy = false;
        if !ok || GetForegroundWindow() != h {
            // Windows는 마지막 입력을 받은 프로세스만 활성 창을 바꾸게 한다. 상태창 클릭은 작업 표시줄(탐색기)이
            // 받았으므로, 아무 움직임도 버튼도 없는 빈 마우스 입력을 하나 보내 우리가 마지막 입력을 낸 것으로 만든 뒤 다시 시도한다.
            // (PowerToys 등이 쓰는 방법. 커서는 움직이지 않는다)
            let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT::default() } };
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
            ok = SetForegroundWindow(h).as_bool();
            dummy = true;
        }
        let now = GetForegroundWindow();
        log(&format!(
            "foreground {} -> {} : set={ok} attached={attached} dummy={dummy} now={}",
            win_desc(fg), win_desc(h), win_desc(now)
        ));
        now == h
    }
}

unsafe fn set_click_through(h: HWND, on: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        let new = if on { ex | bit } else { ex & !bit };
        if new != ex {
            SetWindowLongPtrW(h, GWL_EXSTYLE, new);
        }
    }
}

/* ---------- 상태창 ---------- */

#[derive(Default)]
struct PillState {
    /// 지금 붙어 있는 작업 표시줄 창 (0이면 떠 있는 창)
    parent: isize,
    geom: (i32, i32, i32, i32),
    /// 작업 표시줄 안에서 상태창이 가고 있는(또는 있는) 자리와 거기까지의 움직임
    goal: Option<(i32, i32)>,
    glide: place::Glide,
    /// 사라지며 떠난 자리와 그때. 화면이 다 지울 때까지 창에 남겨 둔다.
    left: Option<((i32, i32), Instant)>,
    /// 지금 창을 잘라 둔 모양: (보이는 부분들, 둥근지)
    cut: (Vec<(i32, i32)>, bool),
    /// 다른 것들이 차지한 자리
    taken: Vec<(i32, i32)>,
    shown: bool,
    guests: place::Guests,
    seat: place::Seat,
    /// 작업 표시줄에 처음 자리를 잡으려 한 때
    since: Option<Instant>,
    /// 화면에 알려 준 값: 작업 표시줄에 자리가 없어 옆에 띄웠는지
    away: Option<bool>,
    /// 떠 있는 다른 창들. 작업 표시줄이 다 올라와 있을 때만 새로 읽는다.
    floating: Vec<(isize, (i32, i32), bool)>,
}

unsafe fn embed(pill: HWND, taskbar: HWND) -> bool {
    unsafe {
        let st = GetWindowLongPtrW(pill, GWL_STYLE);
        SetWindowLongPtrW(pill, GWL_STYLE, (st & !(WS_POPUP.0 as isize)) | WS_CHILD.0 as isize);
        // 붙어 있는 동안에는 클릭이 작업 표시줄을 활성화하도록 "활성화 안 함"을 뺀다
        let ex = GetWindowLongPtrW(pill, GWL_EXSTYLE);
        SetWindowLongPtrW(pill, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
        let _ = SetParent(pill, Some(taskbar));
        // 원래 부모가 없던 창은 성공해도 SetParent가 NULL을 돌려준다.
        if GetParent(pill).ok() != Some(taskbar) {
            SetWindowLongPtrW(pill, GWL_STYLE, st);
            SetWindowLongPtrW(pill, GWL_EXSTYLE, ex);
            return false;
        }
        let _ = SetWindowPos(pill, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        true
    }
}

unsafe fn unembed(pill: HWND) {
    unsafe {
        let _ = SetParent(pill, None);
        let ex = GetWindowLongPtrW(pill, GWL_EXSTYLE);
        SetWindowLongPtrW(pill, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
        let st = GetWindowLongPtrW(pill, GWL_STYLE);
        SetWindowLongPtrW(pill, GWL_STYLE, (st & !(WS_CHILD.0 as isize)) | WS_POPUP.0 as isize);
        let _ = SetWindowPos(pill, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

fn fullscreen_app_running() -> bool {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(q) => q == QUNS_BUSY || q == QUNS_RUNNING_D3D_FULL_SCREEN || q == QUNS_PRESENTATION_MODE,
        Err(_) => false,
    }
}

/// 상태창이 있는 모니터를 전체 화면 앱이 쓰고 있는지. Windows는 어느 모니터인지 알려 주지 않으므로 그 모니터를 다 덮은 창이 있는지도 본다.
/// 다른 모니터에서 영상이나 게임을 전체 화면으로 띄워도 이쪽의 상태창은 그대로 둔다.
fn fullscreen_here(at: Area) -> bool {
    fullscreen_app_running() && {
        let full = screen(unsafe { MonitorFromRect(&RECT { left: at.l, top: at.t, right: at.r, bottom: at.b }, MONITOR_DEFAULTTONEAREST) }).full;
        let (own, desktop) = (unsafe { GetCurrentProcessId() }, [unsafe { GetShellWindow() }, desktop_layer()]);
        let next = |after| unsafe { FindWindowExW(None, after, PCWSTR::null(), PCWSTR::null()) }.ok();
        std::iter::successors(next(None), |h| next(Some(*h))).take(20_000).any(|h| {
            turned_on(h) && window_area(h).is_some_and(|a| fills(a, full)) && !desktop.contains(&h) && class_of(h) != "WorkerW" && pid_of(h) != own && !cloaked(h)
        })
    }
}

/// 창이 모니터를 빈틈없이 덮는지
fn fills(window: Area, monitor: Area) -> bool {
    window.l <= monitor.l && window.t <= monitor.t && window.r >= monitor.r && window.b >= monitor.b
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// 켜져 있는 창인지. 작업 표시줄이 숨어 있어도 켜져 있으면 자리를 지키므로 IsWindowVisible은 쓰지 않는다.
fn turned_on(h: HWND) -> bool {
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    style & WS_VISIBLE.0 != 0
}

fn ex_style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

/// 탐색기 프로세스가 만든 작업 표시줄 안의 창
enum Part {
    /// 다른 프로그램이 이 안에 자기 창을 붙이기도 하는 틀
    Frame,
    /// 탐색기의 화면. 여기에 그린 것은 taskprog.rs가 읽는다.
    Shell,
    /// 자리를 차지한 것. 처음 보는 이름이면 탐색기 안에서 도는 다른 프로그램(Windhawk 모드, 도구 모음)이 만든 창이다.
    Guest,
}

fn part(class: &str, classic: bool) -> Part {
    match class {
        "ReBarWindow32" | "WorkerW" | "MSTaskSwWClass" | "MSTaskListWClass" => Part::Frame,
        "TrayNotifyWnd" => Part::Shell,
        // Windows 11에도 남아 있지만 보이지 않는다. 구형 작업 표시줄에서는 진짜 버튼이다.
        "Start" | "TrayButton" | "TrayDummySearchControl" if !classic => Part::Shell,
        c if ["Windows.", "Microsoft.", "Xaml", "Shell_"].iter().any(|p| c.starts_with(p)) => Part::Shell,
        _ => Part::Guest,
    }
}

/// parent에 붙은 다른 프로그램의 창들. shell은 탐색기, own은 우리 프로세스.
fn attached(parent: HWND, shell: u32, own: u32, classic: bool, out: &mut Vec<HWND>) {
    let mut next = unsafe { GetWindow(parent, GW_CHILD) }.ok();
    for _ in 0..256 {
        let Some(h) = next else { return };
        next = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok();
        let pid = pid_of(h);
        if pid == 0 || pid == own || !turned_on(h) {
            continue;
        }
        match if pid == shell { part(&class_of(h), classic) } else { Part::Guest } {
            Part::Frame => attached(h, shell, own, classic, out),
            Part::Shell => {}
            Part::Guest => out.push(h),
        }
    }
}

/// 다른 프로그램의 떠 있는 최상위 창들.
/// EnumWindows는 작업 표시줄보다 높은 층(band)에 만든 창을 빠뜨리므로 하나씩 찾아간다 (창 1,200개에 0.6ms).
fn afloat(shell: u32, own: u32) -> Vec<HWND> {
    let mut out = Vec::new();
    let mut after = None;
    for _ in 0..20_000 {
        let Ok(h) = (unsafe { FindWindowExW(None, after, PCWSTR::null(), PCWSTR::null()) }) else { break };
        after = Some(h);
        if !turned_on(h) {
            continue;
        }
        let pid = pid_of(h);
        // 탐색기의 창은 대부분 메뉴나 미리보기다. 그 안에서 도는 다른 프로그램은 투명한 창을 만든다.
        let mod_window = || {
            let class = class_of(h);
            ex_style(h) & WS_EX_LAYERED.0 != 0
                && matches!(part(&class, false), Part::Guest)
                && !["TaskList", "Thumbnail", "EdgeUi", "NotifyIcon", "TopLevelWindow", "ForegroundStaging"].iter().any(|p| class.starts_with(p))
        };
        if pid != 0 && pid != own && (pid != shell || mod_window()) {
            out.push(h);
        }
    }
    out
}

/// 창을 잘라 둔 모양(영역)에서 보이는 부분들. 자르지 않은 창이면 None.
/// FluentFlyout은 작업 표시줄 전체를 덮는 창을 만들고 위젯이 있는 곳만 이렇게 남긴다.
fn cut(h: HWND) -> Option<Vec<(i32, i32)>> {
    unsafe {
        let rgn = CreateRectRgn(0, 0, 0, 0);
        let kind = GetWindowRgn(h, rgn).0;
        let size = if kind > 1 { GetRegionData(rgn, 0, None) } else { 0 } as usize;
        // u32로 잡아 정렬을 맞춘다
        let mut data = vec![0u32; size.div_ceil(4)];
        if size > 0 {
            GetRegionData(rgn, size as u32, Some(data.as_mut_ptr().cast()));
        }
        let _ = DeleteObject(rgn.into());
        let rects = data.get(size_of::<RGNDATAHEADER>() / 4..).unwrap_or_default();
        (kind > 0).then(|| place::spans(rects.chunks_exact(4).map(|r| (r[0] as i32, r[2] as i32)).collect()))
    }
}

/// 작업 표시줄에 자리 잡은 다른 프로그램의 창들: (구분값, 작업 표시줄 왼쪽 끝 기준 자리, 자식 창인지).
/// child가 false면 떠 있는 최상위 창을 찾는다. 창 없이 작업 표시줄 화면 안에 직접 그린 것은 taskprog.rs가 읽는다.
fn guests(taskbar: HWND, child: bool, shell: u32, own: u32, classic: bool) -> Vec<(isize, (i32, i32), bool)> {
    let Some(bar) = window_area(taskbar) else { return vec![] };
    let mut all: Vec<HWND> = Vec::new();
    if child {
        attached(taskbar, shell, own, classic, &mut all);
    } else {
        all = afloat(shell, own);
    }
    let mut out = Vec::new();
    for h in all {
        let Some(r) = window_area(h) else { continue };
        let rect = Area { l: r.l - bar.l, t: r.t - bar.t, r: r.r - bar.l, b: r.b - bar.t };
        let ex = ex_style(h);
        let mut seen = place::Seen {
            rect,
            child,
            // 작업 표시줄에 딸린 창은 표시가 없어도 늘 그 위에 뜬다
            topmost: ex & WS_EX_TOPMOST.0 != 0 || unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| o == taskbar),
            faded: false,
            popup: false,
            cut: true,
        };
        let (bar_w, bar_h) = (bar.r - bar.l, bar.b - bar.t);
        // 작업 표시줄에 걸치지 않은 창이 대부분이라, 자세히 알아보기 전에 크기와 자리부터 본다
        if !place::takes_room(&seen, bar_w, bar_h) {
            continue;
        }
        let parts = cut(h);
        seen.cut = parts.is_some();
        seen.faded = ex & WS_EX_LAYERED.0 != 0 && faded(h);
        seen.popup = popup(h);
        // 자식 창은 가려졌는지 묻지 않는다. 작업 표시줄이 통째로 가려지면(화면 전환 등) 그 안의 창도 모두 가려졌다고 나온다.
        if !place::takes_room(&seen, bar_w, bar_h) || (!child && cloaked(h)) {
            continue;
        }
        for (i, (l, r)) in parts.unwrap_or_else(|| vec![(0, rect.r - rect.l)]).into_iter().enumerate() {
            // 창 번호는 32비트 안이라 위쪽 비트로 부분을 구별한다
            out.push((h.0 as isize | (i as isize) << 40, (rect.l + l, (rect.l + r).min(rect.r)), child));
        }
    }
    out
}

/// guests의 구분값에서 창만
fn window_of(id: isize) -> HWND {
    HWND((id & 0xffff_ffff) as *mut core::ffi::c_void)
}

/// 자리를 차지하던 창이 목록에 없을 때, 정말 떠났는지 그 창에 직접 물어본다
fn fate(id: isize, taskbar: HWND) -> place::Fate {
    use place::Fate::*;
    let h = window_of(id);
    if !unsafe { IsWindow(Some(h)) }.as_bool() || !turned_on(h) {
        return Gone;
    }
    let (Some(r), Some(bar)) = (window_area(h), window_area(taskbar)) else { return Here };
    let child = unsafe { GetAncestor(h, GA_ROOT) } == taskbar;
    // 담겨 있는 틀이 숨었으면 창도 보이지 않는다
    let mut frame = unsafe { GetParent(h) }.ok().filter(|_| child);
    while let Some(f) = frame.filter(|f| *f != taskbar) {
        if !turned_on(f) {
            return Gone;
        }
        frame = unsafe { GetParent(f) }.ok();
    }
    let away = r.l >= bar.r || r.r <= bar.l || (!child && (r.t >= bar.b || r.b <= bar.t));
    let parts = cut(h);
    if away || (id >> 40 > 0 && parts.as_ref().is_none_or(|p| p.len() as isize <= id >> 40)) {
        return Gone;
    }
    // 떠 있는 창이 작업 표시줄보다 커졌거나 뒤로 물러난 것도 떠난 것이다
    let faint = (ex_style(h) & WS_EX_LAYERED.0 != 0 && faded(h)) || parts.is_some_and(|p| p.is_empty()) || !child;
    if faint { Faint } else { Here }
}

fn faded(h: HWND) -> bool {
    let (mut alpha, mut flags) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    // 투명도를 이 방법으로 정하지 않은 창(UpdateLayeredWindow)은 읽기에 실패한다. 그런 창은 그려진 것으로 본다.
    unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)) }.is_ok() && flags.contains(LWA_ALPHA) && alpha == 0
}

fn cloaked(h: HWND) -> bool {
    let mut on = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &raw mut on as _, 4) };
    on != 0
}

fn popup(h: HWND) -> bool {
    let class = class_of(h).to_lowercase();
    class == "#32768" || class == "sysdragimage" || class == "sysshadow" || class.contains("tooltip")
}

/// 작업 표시줄 자체 화면이 상태창을 덮었는지. 다른 프로그램의 창과는 순서를 다투지 않는다.
fn covered(pill: HWND, shell: u32) -> bool {
    let Some(p) = shown_part(pill) else { return true };
    let above = |h| unsafe { GetWindow(h, GW_HWNDPREV) }.ok();
    std::iter::successors(above(pill), |h| above(*h)).take(MANY).any(|h| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        pid == shell && window_area(h).is_some_and(|a| a.l < p.r && a.r > p.l && a.t < p.b && a.b > p.t)
    })
}

/// 작업 표시줄이 직접 그린 것들 (시작, 앱 버튼, 위젯 버튼, Windhawk가 넣은 위젯 등)
#[derive(Clone, Default, PartialEq)]
struct Drawn {
    /// (왼쪽 끝, 오른쪽 끝). 작업 표시줄 왼쪽 끝 기준
    items: Vec<(i32, i32)>,
    /// 시작 버튼의 왼쪽 끝 (모르면 None)
    start: Option<i32>,
    /// Windows 10 방식의 작업 표시줄
    classic: bool,
}

/// 작업 표시줄이 그린 것을 다시 읽을 때까지 기다릴 시간. 읽을 때마다 탐색기가 CPU를 쓰므로, 피할 것이 없으면 드물게 본다.
/// 작업 표시줄에 있지 않으면 None (처음 한 번은 읽어 둔다)
pub fn drawn_wait() -> Option<Duration> {
    match SEATED.load(Ordering::SeqCst) {
        _ if DRAWN.lock().unwrap().is_none() => Some(Duration::ZERO),
        0 => None,
        1 => Some(Duration::from_millis(2300)),
        _ => Some(Duration::from_millis(750)),
    }
}

/// items, start: 화면 좌표. 읽지 못했으면 None을 준다 (전에 읽은 것을 그대로 쓴다).
pub fn set_drawn(taskbar: HWND, read: Option<(Vec<(i32, i32)>, Option<i32>)>, classic: bool) {
    let new = window_area(taskbar).zip(read).map(|(bar, (items, start))| Drawn {
        items: items.into_iter().map(|(l, r)| (l - bar.l, r - bar.l)).collect(),
        start: start.map(|s| s - bar.l),
        classic,
    });
    // 켠 직후에 못 읽은 것은 빈 것이 아니다. 자리를 잡지 않고(layout_pill, 3초까지) 곧 다시 읽는다.
    if classic && new.is_none() {
        return;
    }
    let mut now = DRAWN.lock().unwrap();
    // 화면을 다시 만드는 중이라 덜 읽혔으면 전에 읽은 것을 믿는다. 빈 줄 알고 앱 버튼 위로 넓어지지 않게.
    let new = new.filter(|n| place::whole(now.as_ref().is_some_and(|d| d.start.is_some() && !n.classic), n.start.is_some()));
    if now.is_none() || (new.is_some() && *now != new) {
        *now = Some(new.unwrap_or_default());
        drop(now);
        request_relayout();
    }
}

/// 바탕화면에서 상태창이 설 자리와 크기. 저장된 자리가 지금 화면 밖이면 가장 가까운 화면 안으로 들인다.
fn desk_spot(saved: Option<[i32; 2]>) -> (i32, i32, i32, i32, f64) {
    let m = match saved {
        // 창의 가운데가 있는 모니터 (크기는 어림한 값이면 충분하다)
        Some([x, y]) => unsafe { MonitorFromPoint(POINT { x: x + (PILL_W / 2.0) as i32, y: y + (PILL_H / 2.0) as i32 }, MONITOR_DEFAULTTONEAREST) },
        None => unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) },
    };
    let sc = screen(m);
    let s = sc.scale;
    let (w, h) = ((PILL_W * s).round() as i32, (PILL_H * s).round() as i32);
    let [x, y] = saved.unwrap_or([sc.work.r - (20.0 * s).round() as i32 - w, sc.work.b - (18.0 * s).round() as i32 - h]);
    let (x, y) = place::fit_into(x, y, w, h, sc.work);
    (x, y, w, h, s)
}

/// 메뉴의 "조금 왼쪽·오른쪽으로": 지금 자리에서 옮긴 새 자리
pub fn nudged(saved: Option<[i32; 2]>, by: i32) -> [i32; 2] {
    let (x, y, _, _, s) = desk_spot(saved);
    let (x, y, ..) = desk_spot(Some([x + (by as f64 * s).round() as i32, y]));
    [x, y]
}

/// 작업 표시줄에 붙은 동안: 보이는 부분(왼쪽 끝, 오른쪽 끝)만 남기고 잘라내, 나머지는 뒤가 그대로 보이고 눌리게 한다.
/// radius가 0이면 둥글게 자르지 않는다 (움직이는 동안. 둥근 모서리는 화면이 그린다).
fn shape(pill: HWND, parts: &[(i32, i32)], h: i32, radius: f64) {
    let d = (radius * 2.0).round() as i32;
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for &(l, r) in parts {
            let one = if d > 0 { CreateRoundRectRgn(l, 0, r + 1, h + 1, d, d) } else { CreateRectRgn(l, 0, r, h) };
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        SetWindowRgn(pill, Some(all), true);
    }
}

/// 바탕화면에서는 자르지 않는다. 자르기는 픽셀을 남기거나 버리기만 해서 가장자리에 계단이 생기므로,
/// 투명한 창 위에 화면이 부드럽게 그린 둥근 모서리를 그대로 쓴다.
/// 영역을 아예 없애면(None) Windows 테마가 이 창에 자기 영역을 다시 씌우므로, 창보다 큰 영역을 준다.
fn unshape(pill: HWND) {
    unsafe {
        SetWindowRgn(pill, Some(CreateRectRgn(0, 0, 8192, 8192)), true);
    }
}

/// 바탕화면에서 상태창을 끈다. 버튼을 뗄 때까지 마우스를 따라가고, 놓은 자리를 저장한다.
/// gx, gy: 상태창 안에서 잡은 곳 (CSS px)
/// 화면이 아니라 여기서 버튼을 보므로, 화면이 마우스를 놓쳐도 끌기는 버튼을 떼면 끝난다.
pub fn pill_drag(app: AppHandle, gx: f64, gy: f64) {
    let place = app.state::<Shared>().settings.lock().unwrap().place.clone();
    if place == "tray" || DRAGGING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let pill = hwnd(&PILL);
        let mut last = None;
        loop {
            let held = left_down();
            if let Some(pt) = cursor().filter(|p| last != Some(*p)) {
                last = Some(pt);
                let sc = screen(unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) });
                let s = sc.scale;
                let (w, h) = ((PILL_W * s).round() as i32, (PILL_H * s).round() as i32);
                let (x, y) = place::fit_into(pt.x - (gx * s).round() as i32, pt.y - (gy * s).round() as i32, w, h, sc.work);
                put(pill, x, y, w, h);
                follow_panel(&app);
            }
            if !held {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        if let Some(a) = window_area(pill).filter(|_| last.is_some()) {
            crate::update_settings(&app, |s| {
                let saved = if place == "widget" { &mut s.widget_pos } else { &mut s.desk_pos };
                *saved = Some([a.l, a.t]);
            });
        }
        DRAGGING.store(false, Ordering::SeqCst);
        request_relayout();
    });
}

fn cursor() -> Option<POINT> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.is_ok().then_some(pt)
}

/// 주로 쓰는 마우스 버튼이 눌려 있는지 (왼손잡이 설정이면 오른쪽 버튼)
fn left_down() -> bool {
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(key.0 as i32) < 0
    }
}

/// 작업 표시줄 안의 좌표를 계산한다. 자리가 없으면 None.
fn tray_position(st: &mut PillState, tb: HWND, bar: Area, sc: &Screen, nudge: i32) -> Option<(i32, i32, i32, i32)> {
    let scale = dpi_scale(tb);
    let px = |css: f64| (css * scale).round() as i32;
    let ph = place::tray_height(bar, scale)?;
    let width = bar.r - bar.l;
    let tray_left = unsafe { FindWindowExW(Some(tb), None, w!("TrayNotifyWnd"), PCWSTR::null()) }.ok()
        .and_then(window_area)
        .filter(|n| n.r > n.l && n.l > bar.l)
        .map_or(width - px(250.0), |n| n.l - bar.l);
    let (shell, own) = (pid_of(tb), unsafe { GetCurrentProcessId() });
    let drawn = DRAWN.lock().unwrap().clone().unwrap_or_default();
    let now = now_ms() as i64;
    let mut seen = guests(tb, true, shell, own, drawn.classic);
    if bar.t >= sc.full.t && bar.b <= sc.full.b {
        st.floating = guests(tb, false, shell, own, drawn.classic);
    }
    seen.extend(&st.floating);
    let up = bar.t >= sc.full.t && bar.b <= sc.full.b;
    let mut taken = st.guests.update(now, &seen, |id| match fate(id, tb) {
        // 작업 표시줄이 내려가 있으면 떠 있는 창과 겹치는지 알 수 없다. 모르면 자리를 지킨다.
        place::Fate::Faint if !up => place::Fate::Here,
        f => f,
    });
    let gap = px(8.0);
    taken.extend(place::drawn(&drawn.items, width, tray_left, gap));
    let natural = tray_left - gap - px(PILL_W) + px(nudge as f64);
    let row = place::Row { natural, width: px(PILL_W), least: px(PILL_LEAST), gap, slack: px(40.0), start: drawn.start.unwrap_or(0), taken: &taken };
    let at = st.seat.settle(now, &row);
    st.taken = taken.clone();
    // 앱 버튼이 가까이 왔으면 자주 봐서, 앱을 몇 개 더 열었을 때 버튼 위에 남아 있지 않게 한다
    let near = drawn.items.iter().any(|&(l, r)| l < natural && r > natural - px(100.0));
    SEATED.store(if at.is_some_and(|s| s.x == natural && s.w == row.width) && !near { 1 } else { 2 }, Ordering::SeqCst);
    at.filter(|s| s.x + s.w <= width).map(|s| (s.x, (bar.b - bar.t - ph) / 2, s.w, ph))
}

/// 화면에 알려 주는 상태창의 자리 (작업 표시줄 왼쪽 끝부터, CSS px)
#[derive(Clone, Copy, serde::Serialize)]
pub struct PillAt {
    l: f64,
    r: f64,
    /// set: 바로, slide: 미끄러져서, jump: 사라졌다가 그 자리에 나타나서
    how: &'static str,
}

/// 상태창 화면이 켜지자마자 물어본다: (자리, 보이는지). 그 전에 보낸 알림은 듣지 못했을 수 있다.
pub fn pill_at() -> (Option<PillAt>, bool) {
    (PILL_AT.lock().unwrap().map(|a| PillAt { how: "set", ..a }), SEEN.load(Ordering::SeqCst))
}

fn tell(app: &AppHandle, at: Option<PillAt>) {
    *PILL_AT.lock().unwrap() = at;
    let _ = app.emit("pill-at", at);
}

/// Windows의 ‘애니메이션 효과’가 꺼져 있는지. 켜 둔 채로 바꿔도 화면(prefers-reduced-motion)과 함께 따른다.
fn still_motion() -> bool {
    let mut on = windows::core::BOOL(1);
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&raw mut on as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    read.is_ok() && !on.as_bool()
}

/// 사라졌다가 나타날 때 떠난 자리를 남겨 두는 시간 (화면이 그동안 흐려지며 사라진다)
const LEAVE: Duration = Duration::from_millis(260);

/// 작업 표시줄 안에서 상태창을 goal(왼쪽 끝, 오른쪽 끝)로 보낸다. 그림은 화면이 움직이고, 창은 잘라 둔 모양만 바꾼다.
fn steer(app: &AppHandle, st: &mut PillState, goal: (i32, i32), visible: bool) {
    if st.goal != Some(goal) {
        let from = st.glide.at();
        let how = if st.goal.is_none() || !st.shown || !visible {
            "set"
        } else if still_motion() {
            st.left = Some((from, Instant::now()));
            "set"
        } else if place::blocked(from, goal, &st.taken) {
            st.left = Some((from, Instant::now()));
            "jump"
        } else {
            "slide"
        };
        if how == "slide" { st.glide.to(goal.0, goal.1) } else { st.glide.set(goal.0, goal.1) }
        st.goal = Some(goal);
        let s = dpi_scale(hwnd(&TASKBAR));
        tell(app, Some(PillAt { l: goal.0 as f64 / s, r: goal.1 as f64 / s, how }));
    }
    trim(app, st);
}

/// 상태창이 움직이는 중인지
fn moving(st: &PillState) -> bool {
    st.goal.is_some() && (st.left.is_some() || !st.glide.done())
}

/// 창에서 보이고 눌리는 부분을 지금 그려진 자리에 맞춘다
fn trim(app: &AppHandle, st: &mut PillState) {
    st.left = st.left.take_if(|l| l.1.elapsed() < LEAVE);
    let (l, r) = st.glide.at();
    EDGES[0].store(l, Ordering::Relaxed);
    EDGES[1].store(r, Ordering::Relaxed);
    let rest = !moving(st);
    let parts: Vec<_> = [if rest { (l, r) } else { st.glide.cover() }].into_iter().chain(st.left.map(|l| l.0)).collect();
    if st.cut != (parts.clone(), rest) {
        let radius = if rest { 12.0 * dpi_scale(hwnd(&TASKBAR)) } else { 0.0 };
        shape(hwnd(&PILL), &parts, st.geom.3, radius);
        st.cut = (parts, rest);
    }
    follow_panel(app);
}

/// 주 모니터의 작업 표시줄. 로그인 직후나 탐색기가 다시 켜지는 동안에는 없거나 아직 크기가 없다.
fn taskbar() -> Option<(HWND, Area)> {
    let tb = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
    window_area(tb).filter(|a| a.r > a.l && a.b > a.t).map(|a| (tb, a))
}

fn layout_pill(app: &AppHandle, st: &mut PillState) {
    if DRAGGING.load(Ordering::SeqCst) {
        return;
    }
    let pill = hwnd(&PILL);
    let s = app.state::<Shared>().settings.lock().unwrap().clone();
    unsafe {
        let tray = s.place == "tray";
        let widget = s.place == "widget";
        let bar = if tray { taskbar() } else { None };
        if tray && bar.is_none() {
            // 엉뚱한 자리(바탕화면)에 잠깐 뜨지 않게, 작업 표시줄이 생길 때까지 숨어 기다린다
            EMBEDDED.store(false, Ordering::SeqCst);
            TRAY_INPUT.store(false, Ordering::SeqCst);
            if st.shown {
                let _ = ShowWindow(pill, SW_HIDE);
                st.shown = false;
            }
            return;
        }
        let switched = WIDGET.swap(widget, Ordering::SeqCst) != widget;
        let mut visible = PILL_WANTED.load(Ordering::SeqCst);
        let mut raise = true;
        let mut fallback = None;
        let mut attached = None;
        let mut goal = None;
        if !tray {
            SEATED.store(0, Ordering::SeqCst);
        } else if DRAWN.lock().unwrap().is_none() && st.since.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(3) {
            // 켠 직후: 앱 버튼 위에 떴다가 비키지 않게, 작업 표시줄을 한 번 읽을 때까지 기다린다
            visible = false;
        }
        let old_parent = st.parent;
        if let Some((tb, bar)) = bar {
            let sc = screen(MonitorFromRect(&RECT { left: bar.l, top: bar.t, right: bar.r, bottom: bar.b }, MONITOR_DEFAULTTONEAREST));
            // 누르기와 창 알림을 볼 때 쓰므로 붙기 전에 정해 둔다
            TASKBAR.store(tb.0 as isize, Ordering::SeqCst);
            if let Some((x, y, w, h)) = tray_position(st, tb, bar, &sc, s.nudge)
                && (GetParent(pill).ok() == Some(tb) || embed(pill, tb))
            {
                st.parent = tb.0 as isize;
                attached = Some((0, y, bar.r - bar.l, h));
                goal = Some((x, x + w));
                let mut shell = 0;
                GetWindowThreadProcessId(tb, Some(&mut shell));
                raise = covered(pill, shell);
            } else {
                let w = (PILL_W * sc.scale).round() as i32;
                let h = (PILL_H * sc.scale).round() as i32;
                let gap = (8.0 * sc.scale).round() as i32;
                let offset = (s.nudge as f64 * sc.scale).round() as i32;
                let (x, y) = place::beside_bar(bar, place::clear_of(bar, sc.full, sc.work), w, h, gap, offset);
                fallback = Some((x, y, w, h));
            }
        }
        let (x, y, pw, ph) = if let Some(pos) = attached {
            pos
        } else {
            if st.parent != 0 {
                unembed(pill);
                st.parent = 0;
            }
            if st.goal.take().is_some() {
                st.left = None;
                st.cut = Default::default();
                EDGES.iter().for_each(|e| e.store(0, Ordering::Relaxed));
                tell(app, None);
            }
            let (x, y, w, h) = fallback.unwrap_or_else(|| {
                let (x, y, w, h, _) = desk_spot(if widget { s.widget_pos } else { s.desk_pos });
                (x, y, w, h)
            });
            if !widget && fullscreen_here(Area { l: x, t: y, r: x + w, b: y + h }) {
                visible = false;
            }
            (x, y, w, h)
        };
        if switched || old_parent != st.parent {
            st.geom = (0, 0, 0, 0);
        }
        // 작업 표시줄 옆에 띄운 상태창은 뒤가 비치지 않게 그린다
        if st.away.replace(fallback.is_some()) != Some(fallback.is_some()) {
            let _ = app.emit("pill-away", fallback.is_some());
        }
        EMBEDDED.store(st.parent != 0 && visible, Ordering::SeqCst);
        TRAY_INPUT.store(tray && visible, Ordering::SeqCst);
        let moved = st.geom != (x, y, pw, ph);
        if st.parent == 0 {
            // 배율이 다른 모니터를 오가면 창 크기가 바뀌어 있을 수 있어 실제 창과 견준다
            put(pill, x, y, pw, ph);
        }
        if moved {
            let z = if st.parent != 0 { HWND_TOP } else { HWND_TOPMOST };
            if !widget {
                let _ = SetWindowPos(pill, Some(z), x, y, pw, ph, SWP_NOACTIVATE);
            }
            if st.parent != 0 {
                st.cut = Default::default();
            } else {
                unshape(pill);
            }
            st.geom = (x, y, pw, ph);
            follow_panel(app);
        } else if raise && !widget {
            // 작업 표시줄 자체 화면이나 다른 창보다 위에 있도록 다시 올린다
            let z = if st.parent != 0 { HWND_TOP } else { HWND_TOPMOST };
            let _ = SetWindowPos(pill, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if let Some(goal) = goal {
            steer(app, st, goal, visible);
        }
        if widget && visible {
            let panel = PANEL_OPEN.load(Ordering::SeqCst).then(|| hwnd(&PANEL));
            stack_widget(desktop_layer(), pill, panel);
            if let Some(h) = panel.filter(|h| IsIconic(*h).as_bool()) {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
        }
        if visible != st.shown || visible != IsWindowVisible(pill).as_bool() || (widget && visible && IsIconic(pill).as_bool()) {
            let _ = ShowWindow(pill, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            st.shown = visible;
        }
        // ‘화면 위’ 모드에서 전체 화면 앱이 열리면 패널도 상태창과 함께 숨었다가 다시 나온다.
        if st.parent == 0 && PANEL_OPEN.load(Ordering::SeqCst) {
            let panel = hwnd(&PANEL);
            if visible != IsWindowVisible(panel).as_bool() {
                let _ = ShowWindow(panel, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }
}

/* ---------- 감시 ---------- */

/// 탐색기가 꺼지면 작업 표시줄에 붙은 상태창 창도 Windows가 함께 없앤다. 새 작업 표시줄이 생기면 앱을 다시 켠다.
/// 로그아웃이나 종료 중에도 탐색기가 꺼지므로, 새 작업 표시줄을 보기 전에는 아무것도 띄우지 않는다.
fn reborn(app: &AppHandle) {
    log("pill window is gone");
    TRAY_INPUT.store(false, Ordering::SeqCst);
    EMBEDDED.store(false, Ordering::SeqCst);
    PANEL_OPEN.store(false, Ordering::SeqCst);
    let _ = unsafe { ShowWindow(hwnd(&PANEL), SW_HIDE) };
    while taskbar().is_none() {
        std::thread::sleep(Duration::from_millis(500));
    }
    log("taskbar is back, restarting");
    crate::keep_sleep(app);
    crate::single::release();
    app.request_restart();
}

/// 상태창의 가운데가 화면 안에 있고 다른 창에 가려지지 않았는지
fn in_sight() -> bool {
    let pill = hwnd(&PILL);
    pill_area().is_some_and(|a| {
        let at = POINT { x: (a.l + a.r) / 2, y: (a.t + a.b) / 2 };
        !unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONULL) }.is_invalid() && !cloaked(pill) && exposed(pill, at)
    })
}

/// 모니터가 다음 화면을 그릴 때까지 기다린다. 합성기가 쉬고 있어 바로 돌아오면 조금 쉰다.
fn next_frame() {
    let start = Instant::now();
    let _ = unsafe { DwmFlush() };
    if start.elapsed() < Duration::from_millis(2) {
        std::thread::sleep(Duration::from_millis(4));
    }
}

/* ---------- 둘레의 변화 알아채기 ---------- */

/// 작업 표시줄에서 자리를 차지한 다른 프로그램의 창과 그때의 자리 (화면 좌표의 왼쪽·오른쪽 끝)
static KNOWN: Mutex<Vec<(isize, i32, i32)>> = Mutex::new(Vec::new());
/// 작업 표시줄에 버튼이 있을 만한 앱 창들. 없어진 창은 무엇이었는지 물어볼 수 없어 적어 둔다.
static APPS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static EVENT_THREAD: AtomicU32 = AtomicU32::new(0);
static EVENTS_WANTED: AtomicBool = AtomicBool::new(false);

fn sides(h: HWND) -> (i32, i32) {
    window_area(h).map_or((0, 0), |a| (a.l, a.r))
}

/// 지켜볼 창이 달라졌으면 알림을 받는 스레드에 알린다
fn watch_events(on: bool, st: &PillState) {
    let mut now: Vec<_> = st.guests.ids().map(|id| window_of(id)).map(|h| (h.0 as isize, sides(h).0, sides(h).1)).collect();
    now.dedup();
    let mut known = KNOWN.lock().unwrap();
    let changed = !known.iter().map(|k| k.0).eq(now.iter().map(|k| k.0));
    *known = now;
    drop(known);
    if EVENTS_WANTED.swap(on, Ordering::SeqCst) != on || (changed && on) {
        let _ = unsafe { PostThreadMessageW(EVENT_THREAD.load(Ordering::SeqCst), WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

/// 작업 표시줄에 버튼이 생길 만한 창인지
fn has_button(h: HWND) -> bool {
    let ex = ex_style(h);
    turned_on(h) && unsafe { GetAncestor(h, GA_ROOT) } == h && (ex & WS_EX_APPWINDOW.0 != 0 || (ex & WS_EX_TOOLWINDOW.0 == 0 && unsafe { GetWindow(h, GW_OWNER) }.is_err()))
}

/// 창이 생기고, 보이고, 숨고, 없어지고, 움직일 때 Windows가 부른다. 작업 표시줄과 상관있는 것이면 바로 자리를 다시 본다.
unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    let tb = hwnd(&TASKBAR);
    let id = h.0 as isize;
    let known = || KNOWN.lock().unwrap().iter().find(|k| k.0 == id).map(|k| (k.1, k.2));
    let (room, mut buttons);
    match event {
        EVENT_OBJECT_LOCATIONCHANGE => {
            // 작업 표시줄이 오르내리는 것은 상관없다. 알림 영역의 폭과 다른 창의 자리만 본다. Argus는 1초마다 같은 자리로 다시 그린다.
            room = known().is_some_and(|was| was != sides(h)) || (h != tb && unsafe { GetParent(h) }.ok() == Some(tb) && known().is_none());
            buttons = false;
        }
        EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
            let root = unsafe { GetAncestor(h, GA_ROOT) };
            let inside = root == tb && h != tb;
            let over = || ex_style(h) & WS_EX_TOPMOST.0 != 0 && window_area(h).zip(window_area(tb)).is_some_and(|(a, b)| a.l < b.r && a.r > b.l && a.t < b.b && a.b > b.t);
            room = inside || (root == h && over());
            let mut apps = APPS.lock().unwrap();
            let fresh = !inside && has_button(h) && !apps.contains(&id);
            if fresh {
                apps.push(id);
            }
            buttons = inside || fresh;
        }
        _ => {
            room = known().is_some();
            buttons = false;
            let mut apps = APPS.lock().unwrap();
            if let Some(i) = apps.iter().position(|a| *a == id) {
                apps.swap_remove(i);
                buttons = true;
            }
        }
    }
    if room {
        request_relayout();
    }
    if buttons {
        crate::taskprog::nudge();
    }
}

/// 알림은 메시지 루프가 도는 스레드로 온다. 움직임은 너무 잦아서 작업 표시줄과 거기 자리 잡은 창의 스레드 것만 받는다.
/// 탐색기가 다시 켜지면 앱도 다시 켜지므로(reborn) 새 작업 표시줄에도 붙는다.
fn event_thread() {
    unsafe {
        let mut msg = MSG::default();
        let mut shows: Vec<HWINEVENTHOOK> = Vec::new();
        let mut moves: Vec<(u32, HWINEVENTHOOK)> = Vec::new();
        EVENT_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        loop {
            let on = EVENTS_WANTED.load(Ordering::SeqCst);
            let hook = |from, to, thread| SetWinEventHook(from, to, None, Some(on_event), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            if on && shows.is_empty() {
                shows = vec![hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, 0), hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, 0)];
                *APPS.lock().unwrap() = afloat(0, 0).into_iter().filter(|h| has_button(*h)).map(|h| h.0 as isize).collect();
            } else if !on {
                shows.drain(..).for_each(|h| { let _ = UnhookWinEvent(h); });
            }
            let mut threads: Vec<u32> = Vec::new();
            if on {
                let windows = KNOWN.lock().unwrap().iter().map(|k| window_of(k.0)).chain([hwnd(&TASKBAR)]).collect::<Vec<_>>();
                threads = windows.into_iter().map(|h| GetWindowThreadProcessId(h, None)).filter(|t| *t != 0).collect();
            }
            moves.retain(|(t, h)| threads.contains(t) || { let _ = UnhookWinEvent(*h); false });
            for t in threads {
                if !moves.iter().any(|m| m.0 == t) {
                    moves.push((t, hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, t)));
                }
            }
            loop {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    return;
                }
                if msg.message == WM_APP {
                    break;
                }
                DispatchMessageW(&msg);
            }
        }
    }
}

fn watch(app: AppHandle) {
    let mut st = PillState::default();
    let mut click_through: Option<bool> = None;
    let mut was_down = false;
    let mut hover = false;
    let _ = WATCHER.set(std::thread::current());
    let mut next_layout = Instant::now();
    let mut soonest = Instant::now();
    let mut frame = Instant::now();
    loop {
        if moving(&st) {
            next_frame();
            st.glide.step((frame.elapsed().as_secs_f64() * 1000.0).clamp(0.1, 50.0));
            frame = Instant::now();
            trim(&app, &mut st);
        } else {
            // 패널이 열려 있을 때만 빠르게 포인터를 검사한다. 설정·창 열기·둘레의 변화는 즉시 깨운다.
            let due = if RELAYOUT.load(Ordering::SeqCst) { soonest } else { next_layout };
            let wait = due.saturating_duration_since(Instant::now());
            let open = PANEL_OPEN.load(Ordering::SeqCst);
            std::thread::park_timeout(if open { wait.min(Duration::from_millis(30)) } else { wait });
            frame = Instant::now();
        }
        if !unsafe { IsWindow(Some(hwnd(&PILL))) }.as_bool() {
            reborn(&app);
            return;
        }
        // 창 하나가 끌려 다니며 알림을 쏟아내도 1초에 30번 남짓만 다시 본다
        let now = Instant::now();
        if (now >= soonest && RELAYOUT.swap(false, Ordering::SeqCst)) || now >= next_layout {
            if st.shown || PILL_WANTED.load(Ordering::SeqCst) || PANEL_OPEN.load(Ordering::SeqCst) {
                layout_pill(&app, &mut st);
            }
            let tray = TRAY_INPUT.load(Ordering::SeqCst);
            let full = tray && fullscreen_app_running();
            let seen = st.shown && in_sight();
            if SEEN.swap(seen, Ordering::SeqCst) != seen {
                let _ = app.emit("pill-seen", seen);
            }
            set_hook(hook_wanted(tray, full, !full || seen));
            watch_events(tray, &st);
            let now = now_ms() as i64;
            // 더 나은 자리가 비어 있는지, 막 나타난 창이 자리를 잡는지 지켜보는 중이면 금방 다시 본다
            let soon = st.seat.due(now).map(|ms| ms.clamp(10, 60)).or(st.guests.due(now).then_some(60));
            next_layout = Instant::now() + Duration::from_millis(soon.filter(|_| st.parent != 0 || tray).unwrap_or(480) as u64);
            soonest = Instant::now() + Duration::from_millis(30);
        }
        if !PANEL_OPEN.load(Ordering::SeqCst) {
            click_through = None;
            was_down = false;
            hover = false;
            continue;
        }
        let panel = hwnd(&PANEL);
        let mut pt = POINT::default();
        let mut wr = RECT::default();
        let pr = pill_area().unwrap_or_default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = GetWindowRect(panel, &mut wr);
        }
        let scale = dpi_scale(panel);
        let rects = app.state::<Shared>().rects.lock().unwrap().clone();
        let on_panel = |pt: POINT| rects.iter().any(|r| {
            let px = (pt.x - wr.left) as f64 / scale;
            let py = (pt.y - wr.top) as f64 / scale;
            px >= r[0] && px <= r[0] + r[2] && py >= r[1] && py <= r[1] + r[3]
        });
        let in_panel = on_panel(pt);
        // 바탕화면에서는 패널을 연 채로도 새 작업을 보여 준 뒤 돌아온다. 마우스가 패널 위면 화면이 그걸 미룬다.
        if in_panel != hover {
            hover = in_panel;
            let _ = app.emit("panel-hover", hover);
        }
        let in_pill = pt.x >= pr.l && pt.x < pr.r && pt.y >= pr.t && pt.y < pr.b;

        // 패널을 누르면 웹 화면이 포커스를 가져가 패널이 활성 창이 된다. 그러면 작업 표시줄이 숨으므로 곧바로 돌려준다.
        let menu = MENU_OPEN.load(Ordering::SeqCst);
        if !menu && EMBEDDED.load(Ordering::SeqCst) && unsafe { GetForegroundWindow() } == panel {
            force_foreground(hwnd(&TASKBAR));
        }

        let want = !in_panel;
        if click_through != Some(want) {
            unsafe { set_click_through(panel, want) };
            click_through = Some(want);
        }
        if !TRAY_INPUT.load(Ordering::SeqCst) {
            continue;
        }
        let down = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
        // 터치패드를 톡 치는 것처럼 짧은 누름은 두 번 보는 사이에 끝나기도 해서, 훅이 적어 둔 것도 본다
        let tapped = point(TAPPED.swap(NOT_TAPPED, Ordering::SeqCst)).is_some_and(|p| !on_panel(p));
        let anchor = PANEL_ANCHOR_TOP.load(Ordering::SeqCst);
        // 위쪽 작업 표시줄은 올라가면서 숨고, 아래쪽은 내려가면서 숨는다.
        let below = PANEL_AT.lock().unwrap().is_some_and(|at| at.below);
        let travel = if below { anchor - pr.t } else { pr.t - anchor };
        if st.parent != 0 && travel < 0 {
            follow_panel(&app);
        }
        let sunk = st.parent != 0 && travel > 4;
        // 설정 메뉴를 누르는 것은 바깥을 누른 것이 아니다. 메뉴가 닫히면 화면이 목록을 닫는다.
        if menu {
            was_down = down;
            continue;
        }
        if tapped || (down && !was_down && !in_panel && !in_pill) || (sunk && !in_panel) {
            let _ = app.emit("outside-click", ());
            PANEL_ANCHOR_TOP.store(pr.t, Ordering::SeqCst);
        }
        was_down = down;
    }
}

/* ---------- 작업 표시줄에 붙은 상태창의 마우스 입력 ---------- */

/// 화면으로 보내는 입력. x, y는 상태창 창의 왼쪽 위 기준 CSS px.
#[derive(Clone, serde::Serialize)]
struct PillInput {
    kind: &'static str,
    x: f64,
    y: f64,
    /// 휠: DOM과 같은 방향(아래로 굴리면 +), 한 칸 = 100
    dy: f64,
}

static INPUT_TX: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<PillInput>>> = std::sync::OnceLock::new();
static INSIDE: AtomicBool = AtomicBool::new(false);
static PRESSED: AtomicBool = AtomicBool::new(false);
static LAST_MOVE_MS: AtomicIsize = AtomicIsize::new(0);

fn send(kind: &'static str, x: f64, y: f64, dy: f64) {
    if let Some(tx) = INPUT_TX.get() {
        let _ = tx.lock().unwrap().send(PillInput { kind, x, y, dy });
    }
}

fn now_ms() -> isize {
    use std::sync::OnceLock;
    use std::time::Instant;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as isize
}

/// 상태창을 눌러 작업 표시줄이 활성이 되기 전에, 원래 활성 창을 기억해 둔다
fn remember_foreground() {
    let fg = unsafe { GetForegroundWindow() };
    if !fg.0.is_null() && ![&TASKBAR, &PANEL, &PILL].iter().any(|w| hwnd(w) == fg) {
        PREV_FG.store(fg.0 as isize, Ordering::Relaxed);
    }
}

/// 그 자리에 보이는 것이 상태창(또는 상태창이 붙은 작업 표시줄)인지. 전체 화면 동영상이나 항상 위 창이 덮고 있으면 아니다.
fn exposed(pill: HWND, pt: POINT) -> bool {
    let top = unsafe { GetAncestor(WindowFromPoint(pt), GA_ROOT) };
    !top.0.is_null() && top == unsafe { GetAncestor(pill, GA_ROOT) }
}

/// 상태창 밖에서 마지막으로 누른 자리 (화면 좌표를 한 수로 묶은 것)
static TAPPED: AtomicI64 = AtomicI64::new(NOT_TAPPED);
const NOT_TAPPED: i64 = i64::MIN;

fn packed(pt: POINT) -> i64 {
    (pt.x as i64) << 32 | pt.y as u32 as i64
}

fn point(packed: i64) -> Option<POINT> {
    (packed != NOT_TAPPED).then_some(POINT { x: (packed >> 32) as i32, y: packed as i32 })
}

/// 상태창이 누름을 가져간 버튼들. 1: 오른쪽, 2: 가운데
static TAKEN: AtomicU32 = AtomicU32::new(0);

/// 누름과 뗌은 같은 쪽이 받아야 한다. 뗌만 가로채면 다른 창에는 버튼이 눌린 채로 남고,
/// 누름만 가로채면 상태창 밖에서 뗐을 때 뗌이 다른 창으로 샌다. 돌려준 값이 참이면 이 뗌은 상태창의 것이다.
fn button_up_is_ours(msg: u32, taken: &AtomicU32) -> bool {
    let bit = match msg {
        WM_RBUTTONDOWN | WM_RBUTTONUP => 1,
        WM_MBUTTONDOWN | WM_MBUTTONUP => 2,
        _ => return false,
    };
    // 새로 누르면 앞의 것은 끝난 것이다. 상태창이 가져가면 훅에서 다시 표시한다.
    let had = taken.fetch_and(!bit, Ordering::Relaxed) & bit != 0;
    had && matches!(msg, WM_RBUTTONUP | WM_MBUTTONUP)
}

/// 훅 콜백은 빨리 돌아와야 한다(늦으면 Windows가 훅을 떼어 버림). 계산만 하고 보내기는 다른 스레드가 한다.
unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && button_up_is_ours(wp.0 as u32, &TAKEN) {
            return LRESULT(1);
        }
        if code == HC_ACTION as i32 && TRAY_INPUT.load(Ordering::Relaxed) {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            let pill = hwnd(&PILL);
            let mut r = RECT::default();
            if let Some(p) = shown_part(pill) && GetWindowRect(pill, &mut r).is_ok() {
                let inside = m.pt.x >= p.l && m.pt.x < p.r && m.pt.y >= p.t && m.pt.y < p.b && exposed(pill, m.pt);
                if !inside && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
                    TAPPED.store(packed(m.pt), Ordering::Relaxed);
                }
                if !inside && !PRESSED.load(Ordering::Relaxed) {
                    if INSIDE.swap(false, Ordering::Relaxed) {
                        send("leave", 0.0, 0.0, 0.0);
                    }
                    return CallNextHookEx(None, code, wp, lp);
                }
                let s = dpi_scale(pill);
                let (x, y) = ((m.pt.x - r.left) as f64 / s, (m.pt.y - r.top) as f64 / s);
                let msg = wp.0 as u32;
                if msg == WM_MOUSEMOVE {
                    if inside {
                        let t = now_ms();
                        if !INSIDE.swap(true, Ordering::Relaxed) || t - LAST_MOVE_MS.load(Ordering::Relaxed) >= 16 {
                            LAST_MOVE_MS.store(t, Ordering::Relaxed);
                            send("move", x, y, 0.0);
                        }
                    } else if INSIDE.swap(false, Ordering::Relaxed) {
                        send("leave", x, y, 0.0);
                    }
                } else if inside || PRESSED.load(Ordering::Relaxed) {
                    match msg {
                        // 왼쪽 클릭은 막지 않는다: 작업 표시줄이 활성 창이 되어 자동 숨김이 멈춘다.
                        // (웹 화면은 이 진짜 클릭을 받지 못하고, 받더라도 화면 쪽에서 무시한다)
                        WM_LBUTTONDOWN => {
                            PRESSED.store(true, Ordering::Relaxed);
                            remember_foreground();
                        }
                        WM_LBUTTONUP => {
                            // 상태창에서 눌렀다가 상태창에서 뗐을 때만 클릭
                            if PRESSED.swap(false, Ordering::Relaxed) && inside {
                                send("click", x, y, 0.0);
                            }
                        }
                        WM_MOUSEWHEEL if inside => {
                            let delta = ((m.mouseData >> 16) & 0xffff) as u16 as i16 as f64;
                            send("wheel", x, y, -delta / 120.0 * 100.0);
                            return LRESULT(1);
                        }
                        WM_MBUTTONDOWN if inside => {
                            TAKEN.fetch_or(2, Ordering::Relaxed);
                            send("middle", x, y, 0.0);
                            return LRESULT(1);
                        }
                        WM_RBUTTONDOWN if inside => {
                            // 뗌까지 가져가므로 작업 표시줄 메뉴로 새지 않는다
                            TAKEN.fetch_or(1, Ordering::Relaxed);
                            remember_foreground();
                            send("right", x, y, 0.0);
                            return LRESULT(1);
                        }
                        _ => {}
                    }
                }
            }
        } else if code == HC_ACTION as i32 && INSIDE.swap(false, Ordering::Relaxed) {
            send("leave", 0.0, 0.0, 0.0);
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
static HOOK_WANTED: AtomicBool = AtomicBool::new(false);
/// 걸려 있는 훅 (없으면 0)
static HOOKED: AtomicIsize = AtomicIsize::new(0);

/// 훅이 있으면 마우스가 움직일 때마다 우리 스레드를 거친다. 게임이 화면을 덮은 동안에는 떼어 둔다.
fn hook_wanted(tray: bool, fullscreen: bool, exposed: bool) -> bool {
    tray && (!fullscreen || exposed)
}

/// 훅은 메시지 루프가 도는 스레드에서 걸고 떼야 하므로 그 스레드를 깨운다. 실패했으면 다음에 다시 부를 때 또 한다.
fn set_hook(on: bool) {
    HOOK_WANTED.store(on, Ordering::SeqCst);
    let thread = HOOK_THREAD.load(Ordering::SeqCst);
    if thread != 0 && (HOOKED.load(Ordering::SeqCst) != 0) != on {
        let _ = unsafe { PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

fn hook_thread() {
    unsafe {
        let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
        // PC가 바빠도 마우스가 우리를 기다리느라 끊기지 않게 한다 (콜백은 아주 짧다)
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let mut hook = None;
        let mut msg = MSG::default();
        // PC가 심하게 버벅이면 Windows가 훅을 알리지 않고 떼어 버려 상태창이 눌리지 않게 된다.
        // 떨어졌는지 알 방법이 없으므로 1분마다 새로 건다.
        SetTimer(None, 0, 60_000, None);
        loop {
            if msg.message == WM_TIMER && hook.is_some() && let Ok(new) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0) {
                let _ = hook.replace(new).map(|old| UnhookWindowsHookEx(old));
                HOOKED.store(new.0 as isize, Ordering::SeqCst);
            }
            if HOOK_WANTED.load(Ordering::SeqCst) != hook.is_some() {
                match hook.take() {
                    Some(h) => drop(UnhookWindowsHookEx(h)),
                    None => hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0).ok(),
                }
                HOOKED.store(hook.map_or(0, |h: HHOOK| h.0 as isize), Ordering::SeqCst);
            }
            // 저수준 훅은 이 스레드의 메시지 루프가 돌아야 불린다
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                return;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetThreadDesktop, SetThreadDesktop};
    use windows::Win32::UI::Input::Ime::ImmDisableIME;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION};
    use windows::core::HSTRING;

    const GENERIC_ALL: u32 = 0x1000_0000;

    /// 사용자 화면에 보이지 않는 데스크톱에서 진짜 창으로 시험한다
    fn hidden_desktop(name: &str, test: impl FnOnce() + Send + 'static) {
        // 창을 만들었던 스레드가 끝날 때 Windows의 글자 입력기(msctf)가 숨은 데스크톱에서 가끔 영영 기다린다.
        // 앱에는 창을 만들고 끝나는 스레드가 없다. 시험에서만 입력기를 붙이지 않는다.
        static NO_IME: std::sync::Once = std::sync::Once::new();
        NO_IME.call_once(|| _ = unsafe { ImmDisableIME(u32::MAX) });
        // 데스크톱을 한꺼번에 여러 개 만들면 창을 그리는 dwm이 밀려 사용자의 화면까지 느려질 수 있다. 하나씩 만들고 바로 닫는다.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let name = HSTRING::from(format!("taskbar-status-{}-{name}", std::process::id()));
        std::thread::spawn(move || unsafe {
            let desk = CreateDesktopW(&name, None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL, None).unwrap();
            let before = GetThreadDesktop(GetCurrentThreadId()).unwrap();
            SetThreadDesktop(desk).unwrap();
            test();
            // 시험이 창을 남겼으면 돌아가지 못한다. 그때는 프로세스가 끝날 때 닫힌다.
            if SetThreadDesktop(before).is_ok() { let _ = CloseDesktop(desk); }
        })
        .join()
        .unwrap();
    }

    fn window(parent: Option<HWND>, ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, at: (i32, i32, i32, i32)) -> HWND {
        let (x, y, w, h) = at;
        const SS_NOTIFY: WINDOW_STYLE = WINDOW_STYLE(0x100); // 이것이 없으면 마우스가 통과하는 창이 된다
        unsafe { CreateWindowExW(ex, w!("Static"), PCWSTR::null(), style | SS_NOTIFY, x, y, w, h, parent, None, None, None) }.unwrap()
    }

    fn bar() -> HWND {
        window(None, WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE, (0, 900, 1600, 48))
    }

    #[test]
    fn taps_keep_their_place() {
        for (x, y) in [(0, 0), (3839, 2159), (-1920, -5), (-1, 1080), (i32::MAX, i32::MIN)] {
            let p = point(packed(POINT { x, y })).unwrap();
            assert_eq!((p.x, p.y), (x, y));
        }
        assert!(point(NOT_TAPPED).is_none());
    }

    #[test]
    fn full_screen_means_the_whole_monitor() {
        let area = |l, t, r, b| Area { l, t, r, b };
        let (main, side) = (area(0, 0, 3840, 2160), area(3840, 0, 5760, 1080));
        assert!(fills(main, main) && fills(area(-8, -8, 3848, 2168), main) && fills(area(0, 0, 5760, 2160), side));
        assert!(!fills(main, side) && !fills(side, main) && !fills(area(0, 0, 3840, 2112), main));
    }

    const NOBODY: u32 = 0;

    fn found(bar: HWND, child: bool) -> Vec<(i32, i32)> {
        guests(bar, child, NOBODY, NOBODY, false).into_iter().map(|g| g.1).collect()
    }

    #[test]
    fn widget_stays_above_desktop_and_behind_apps() {
        hidden_desktop("widget", || unsafe {
            let desktop = bar();
            let normal = bar();
            SetWindowPos(desktop, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE).unwrap();
            let style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let pill = window(None, style, WS_POPUP, (0, 0, 280, 40));
            let panel = window(None, style, WS_POPUP, (0, 40, 320, 200));
            stack_widget(desktop, pill, None);
            let _ = ShowWindow(pill, SW_SHOWNOACTIVATE);
            assert_eq!(GetWindow(desktop, GW_HWNDPREV).unwrap(), pill);
            for _ in 0..2 {
                stack_widget(desktop, pill, Some(panel));
                let _ = ShowWindow(panel, SW_SHOWNOACTIVATE);
                assert_eq!(GetWindow(desktop, GW_HWNDPREV).unwrap(), panel);
                assert_eq!(GetWindow(panel, GW_HWNDPREV).unwrap(), pill);
                // Windows가 넣은 숨겨진 창은 건너뛰고 일반 창이 상태창보다 위에 있는지 확인한다.
                let above = std::iter::successors(Some(pill), |h| GetWindow(*h, GW_HWNDPREV).ok());
                assert!(above.take(128).any(|h| h == normal));
                for h in [pill, panel] {
                    assert_eq!(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
                }
                SetWindowPos(pill, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE).unwrap();
            }
            for h in [pill, panel, normal, desktop] { DestroyWindow(h).unwrap(); }
        });
    }

    #[test]
    fn compact_tray_and_restore() {
        hidden_desktop("compact", || unsafe {
            let tb = window(None, WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE, (0, 0, 1920, 30));
            let pill = window(None, WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE, (0, 0, 280, 40));
            let area = window_area(tb).unwrap();
            let sc = Screen { full: Area { b: 1080, ..area }, work: Area { t: 30, b: 1080, ..area }, scale: 1.0 };
            let mut state = PillState::default();
            let height = (30.0 * dpi_scale(tb)).round() as i32;
            let bar = Area { b: height, ..area };
            let (x, y, w, h) = tray_position(&mut state, tb, bar, &sc, 0).unwrap();
            assert_eq!((y, h), (0, height));
            assert!(embed(pill, tb));
            SetWindowPos(pill, Some(HWND_TOP), x, y, w, h, SWP_NOACTIVATE).unwrap();
            assert_eq!(window_area(pill).unwrap().t, area.t);
            unembed(pill);
            assert!(GetParent(pill).is_err());
            DestroyWindow(pill).unwrap();
            DestroyWindow(tb).unwrap();
        });
    }

    #[test]
    fn finds_windows_attached_to_the_taskbar() {
        hidden_desktop("attached", || {
            let bar = bar();
            let monitor = window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (900, 0, 260, 48));
            window(Some(bar), NONE, WS_CHILD, (300, 0, 100, 48)); // 숨긴 창
            window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (0, 0, 1600, 48)); // 전체를 덮는 창
            assert_eq!(found(bar, true), [(900, 1160)]);
            // 작업 표시줄이 내려가 있어도(부모와 함께 움직여도) 같은 자리
            unsafe { SetWindowPos(bar, None, 0, 946, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) }.unwrap();
            assert_eq!(found(bar, true), [(900, 1160)]);
            unsafe { DestroyWindow(monitor) }.unwrap();
            assert!(found(bar, true).is_empty());
        });
    }

    #[test]
    fn finds_windows_floating_over_the_taskbar() {
        hidden_desktop("floating", || {
            let bar = bar();
            let style = WS_POPUP | WS_VISIBLE;
            window(None, WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style, (1000, 904, 200, 40));
            window(None, WS_EX_TOOLWINDOW, style, (400, 904, 200, 40)); // 항상 위가 아닌 창
            window(None, WS_EX_TOPMOST, style, (100, 100, 700, 830)); // 걸쳐 있는 큰 창
            let clear = window(None, WS_EX_TOPMOST | WS_EX_LAYERED, style, (700, 904, 150, 40));
            unsafe { SetLayeredWindowAttributes(clear, COLORREF(0), 0, LWA_ALPHA) }.unwrap();
            assert_eq!(found(bar, false), [(1000, 1200)]);
            // 투명도를 UpdateLayeredWindow로 정하는 창(Argus 등)은 투명도를 읽을 수 없다. 그려진 창으로 본다.
            let drawn = window(None, WS_EX_TOPMOST | WS_EX_LAYERED, style, (1300, 904, 150, 40));
            assert!(found(bar, false).contains(&(1300, 1450)));
            unsafe { DestroyWindow(drawn) }.unwrap();
            // 다시 보이게 하면 자리를 차지한다
            unsafe { SetLayeredWindowAttributes(clear, COLORREF(0), 200, LWA_ALPHA) }.unwrap();
            let mut now = found(bar, false);
            now.sort();
            assert_eq!(now, [(700, 850), (1000, 1200)]);
        });
    }

    /// 이름(클래스)이 있는 창
    fn named(class: &str, parent: Option<HWND>, ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, at: (i32, i32, i32, i32)) -> HWND {
        use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, RegisterClassW, WNDCLASSW};
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let class = HSTRING::from(class);
        let (x, y, w, h) = at;
        unsafe {
            let module = GetModuleHandleW(None).unwrap().into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: module, lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() });
            CreateWindowExW(ex, &class, PCWSTR::null(), style, x, y, w, h, parent, None, Some(module), None).unwrap()
        }
    }

    const NONE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);
    const CHILD: WINDOW_STYLE = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0);

    fn places(bar: HWND, child: bool, shell: u32, own: u32, classic: bool) -> Vec<(i32, i32)> {
        let mut found: Vec<_> = guests(bar, child, shell, own, classic).into_iter().map(|g| g.1).collect();
        found.sort();
        found
    }

    /// Windows 11(26300)의 작업 표시줄에 있는 탐색기의 창들
    #[test]
    fn leaves_out_our_windows_and_the_shells() {
        hidden_desktop("own", || {
            let bar = bar();
            let me = std::process::id();
            for class in ["Windows.UI.Composition.DesktopWindowContentBridge", "Windows.UI.Core.CoreWindow", "Start", "TrayDummySearchControl", "TrayNotifyWnd"] {
                named(class, Some(bar), NONE, CHILD, (900, 0, 260, 48));
            }
            let rebar = named("ReBarWindow32", Some(bar), NONE, CHILD, (100, 0, 700, 48));
            let task = named("MSTaskSwWClass", Some(rebar), NONE, CHILD, (0, 0, 700, 48));
            named("MSTaskListWClass", Some(task), NONE, CHILD, (0, 0, 700, 48));
            for class in ["XamlExplorerHostIslandWindow", "TaskListThumbnailWnd", "ThumbnailDeviceHelperWnd", "Windows.UI.Core.CoreWindow", "SysDragImage"] {
                named(class, None, WS_EX_TOPMOST | WS_EX_LAYERED, WS_POPUP | WS_VISIBLE, (1000, 904, 200, 40));
            }
            for child in [true, false] {
                assert_eq!(places(bar, child, me, NOBODY, false), []);
                assert_eq!(places(bar, child, NOBODY, me, false), []);
            }
            // Windows 10에서는 시작 버튼과 검색 칸이 진짜 창이다
            assert_eq!(places(bar, true, me, NOBODY, true), [(900, 1160), (900, 1160)]);
        });
    }

    /// Windhawk 모드는 탐색기 프로세스 안에서 자기 창을 만든다 (taskbar-weather는 자식, taskbar-music-lounge와 net-speed-taskbar는 떠 있는 창)
    #[test]
    fn finds_windows_made_inside_the_shell() {
        hidden_desktop("mods", || {
            let bar = bar();
            let me = std::process::id();
            named("TaskbarWeatherMod", Some(bar), WS_EX_NOACTIVATE, CHILD, (16, 4, 220, 38));
            named("WindhawkMusicLounge_GSMTC", None, WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP | WS_VISIBLE, (900, 904, 300, 40));
            assert_eq!(places(bar, true, me, NOBODY, false), [(16, 236)]);
            assert_eq!(places(bar, false, me, NOBODY, false), [(900, 1200)]);
        });
    }

    /// TrafficMonitor(Windows 10)는 앱 버튼 옆 ReBar 안에, 도구 모음도 그 안에 들어간다
    #[test]
    fn finds_windows_deep_inside_the_taskbar() {
        hidden_desktop("deep", || {
            let bar = bar();
            let me = std::process::id();
            let rebar = named("ReBarWindow32", Some(bar), NONE, CHILD, (100, 0, 1100, 48));
            let task = named("MSTaskSwWClass", Some(rebar), NONE, CHILD, (0, 0, 700, 48));
            let monitor = named("TrafficMonitorTaskbar", Some(rebar), NONE, CHILD, (900, 0, 150, 48));
            named("Button", Some(monitor), NONE, CHILD, (0, 0, 150, 48));
            named("InsideTheTaskList", Some(task), NONE, CHILD, (300, 0, 100, 48));
            assert_eq!(places(bar, true, me, NOBODY, true), [(400, 500), (1000, 1150)]);
            // 숨긴 틀 안의 창은 보이지 않는다
            unsafe { SetWindowLongPtrW(rebar, GWL_STYLE, WS_CHILD.0 as isize) };
            assert_eq!(places(bar, true, me, NOBODY, true), []);
        });
    }

    /// FluentFlyout은 작업 표시줄 전체 크기의 창을 만들고 위젯 자리만 남기고 잘라 낸다
    #[test]
    fn sees_only_the_part_left_of_a_cut_window() {
        hidden_desktop("cut", || unsafe {
            use windows::Win32::Graphics::Gdi::{CombineRgn, RGN_OR};
            let bar = bar();
            let cover = window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (0, 0, 1600, 48));
            assert!(found(bar, true).is_empty(), "자르지 않은 창이 어디에 그렸는지는 알 수 없다");
            let rgn = CreateRectRgn(1000, 4, 1216, 44);
            CombineRgn(Some(rgn), Some(rgn), Some(CreateRoundRectRgn(1220, 4, 1301, 45, 12, 12)), RGN_OR);
            SetWindowRgn(cover, Some(rgn), true);
            let mut now = found(bar, true);
            now.sort();
            assert_eq!(now, [(1000, 1216), (1220, 1300)]);
            // 다 숨기면 빈 영역이 된다
            SetWindowRgn(cover, Some(CreateRectRgn(0, 0, 0, 0)), true);
            assert!(found(bar, true).is_empty());
        });
    }

    /// Windows가 작업 표시줄을 통째로 가리면(cloak) 그 안의 창도 모두 가려졌다고 나온다. 자리를 떠난 것이 아니다.
    #[test]
    fn a_hidden_away_taskbar_keeps_its_windows() {
        hidden_desktop("cloak", || unsafe {
            use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
            let bar = bar();
            window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (900, 0, 260, 48));
            for on in [0u32, 1, 0] {
                DwmSetWindowAttribute(bar, DWMWA_CLOAK, &raw const on as _, 4).unwrap();
                std::thread::sleep(Duration::from_millis(100));
                assert_eq!(found(bar, true), [(900, 1160)], "가림={on}");
            }
        });
    }

    /// 항상 위 표시 없이 작업 표시줄에 딸려 떠 있는 창
    #[test]
    fn finds_windows_owned_by_the_taskbar() {
        hidden_desktop("owned", || {
            let bar = bar();
            named("OwnedByTheTaskbar", Some(bar), WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE, (1000, 904, 200, 40));
            assert_eq!(found(bar, false), [(1000, 1200)]);
        });
    }

    #[test]
    fn corners_are_cut_only_on_the_taskbar() {
        hidden_desktop("corners", || {
            use windows::Win32::Graphics::Gdi::{GetWindowRgn, PtInRegion};
            // 진짜 상태창처럼 제목 표시줄 스타일이 있는 창 (그래서 영역이 없으면 테마가 다시 씌운다)
            let pill = window(None, WS_EX_TOOLWINDOW, WS_POPUP | WS_CAPTION | WS_VISIBLE, (100, 100, 280, 40));
            let has = |x, y| unsafe {
                let r = CreateRectRgn(0, 0, 0, 0);
                assert!(GetWindowRgn(pill, r).0 > 1, "영역이 있어야 한다");
                PtInRegion(r, x, y).as_bool()
            };
            for _ in 0..3 {
                shape(pill, &[(0, 280)], 40, 12.0);
                assert!(!has(0, 0) && !has(279, 39) && has(140, 0) && has(0, 20));
                unshape(pill);
                assert!(has(0, 0) && has(279, 39));
                // 배율이 큰 모니터로 옮겨도 잘리지 않는다
                put(pill, 100, 100, 840, 120);
                assert!(has(0, 0) && has(839, 119));
                put(pill, 100, 100, 280, 40);
            }
        });
    }

    /// 전체 화면 동영상이나 항상 위 창이 작업 표시줄을 덮고 있으면, 그 창에 하는 휠과 클릭을 가로채지 않는다
    #[test]
    fn button_release_goes_where_the_press_went() {
        let taken = AtomicU32::new(0);
        assert!(!button_up_is_ours(WM_RBUTTONUP, &taken), "다른 창에서 누르고 상태창 위에서 뗌");
        taken.store(1, Ordering::Relaxed); // 상태창이 오른쪽 누름을 가져감
        assert!(!button_up_is_ours(WM_MBUTTONUP, &taken) && !button_up_is_ours(WM_MOUSEMOVE, &taken));
        assert!(button_up_is_ours(WM_RBUTTONUP, &taken), "상태창 밖에서 떼어도 상태창의 것");
        assert!(!button_up_is_ours(WM_RBUTTONUP, &taken));
        // 뗌을 놓친 뒤 다른 창에서 새로 누르면, 그 뗌은 다른 창의 것이다
        taken.store(1, Ordering::Relaxed);
        assert!(!button_up_is_ours(WM_RBUTTONDOWN, &taken) && !button_up_is_ours(WM_RBUTTONUP, &taken));
    }

    #[test]
    fn leaves_the_mouse_to_windows_covering_the_pill() {
        hidden_desktop("mouse", || unsafe {
            let bar = bar();
            let pill = window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (600, 4, 280, 40));
            let inner = window(Some(pill), NONE, WS_CHILD | WS_VISIBLE, (0, 0, 280, 40)); // 웹 화면
            let (tx, rx) = std::sync::mpsc::channel();
            assert!(INPUT_TX.set(Mutex::new(tx)).is_ok());
            PILL.store(pill.0 as isize, Ordering::SeqCst);
            TASKBAR.store(bar.0 as isize, Ordering::SeqCst);
            TRAY_INPUT.store(true, Ordering::SeqCst);
            // 진짜 입력을 보내지 않고 훅만 직접 부른다. 1이면 다른 프로그램이 그 입력을 받지 못한다.
            let hook = |msg: u32, x: i32, y: i32| {
                let m = MSLLHOOKSTRUCT { pt: POINT { x, y }, mouseData: 120 << 16, ..Default::default() };
                mouse_hook(HC_ACTION as i32, WPARAM(msg as usize), LPARAM(&raw const m as isize)).0
            };
            let kinds = || rx.try_iter().map(|i: PillInput| i.kind).collect::<Vec<_>>();
            assert_eq!(hook(WM_MOUSEWHEEL, 700, 920), 1);
            assert_eq!(kinds(), ["wheel"]);
            hook(WM_MOUSEMOVE, 700, 920);
            assert_eq!(kinds(), ["move"]);
            let cover = window(None, WS_EX_TOPMOST, WS_POPUP | WS_VISIBLE, (0, 0, 1920, 1080));
            for msg in [WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_MBUTTONDOWN] {
                assert_eq!(hook(msg, 700, 920), 0, "{msg:x}");
            }
            hook(WM_LBUTTONDOWN, 700, 920);
            hook(WM_LBUTTONUP, 700, 920);
            assert_eq!(kinds(), ["leave"], "덮은 창을 누른 것은 상태창 클릭이 아니다");
            // 클릭이 통과하는 투명한 창(화면 표시용)은 덮은 것이 아니다
            SetWindowLongPtrW(cover, GWL_EXSTYLE, (WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize);
            SetLayeredWindowAttributes(cover, COLORREF(0), 200, LWA_ALPHA).unwrap();
            assert_eq!(hook(WM_MOUSEWHEEL, 700, 920), 1);
            DestroyWindow(cover).unwrap();
            assert_eq!(hook(WM_MOUSEWHEEL, 700, 920), 1);
            assert_eq!(hook(WM_MOUSEWHEEL, 100, 920), 0, "상태창 밖");
            TRAY_INPUT.store(false, Ordering::SeqCst);
            let _ = inner;
        });
    }

    /// 게임 같은 전체 화면 앱을 쓰는 동안에는 마우스가 움직일 때마다 우리를 거치지 않게 한다
    #[test]
    fn mouse_hook_is_off_while_a_game_covers_the_pill() {
        // (작업 표시줄에 있음, 전체 화면 앱, 상태창이 보임)
        assert!(hook_wanted(true, false, true));
        assert!(hook_wanted(true, false, false), "작업 표시줄이 숨어 있어도 올라오면 바로 눌려야 한다");
        assert!(!hook_wanted(true, true, false));
        assert!(hook_wanted(true, true, true), "보이면 눌려야 한다");
        assert!(!hook_wanted(false, false, true), "화면 위·위젯은 웹 화면이 직접 입력을 받는다");
    }

    #[test]
    fn mouse_hook_can_be_taken_off_and_put_back() {
        let on = |want: bool| { set_hook(want); (0..100).any(|_| (HOOKED.load(Ordering::SeqCst) != 0) == want || { std::thread::sleep(Duration::from_millis(10)); false }) };
        let name = HSTRING::from(format!("taskbar-status-{}-hook", std::process::id()));
        std::thread::spawn(move || unsafe {
            SetThreadDesktop(CreateDesktopW(&name, None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL, None).unwrap()).unwrap();
            hook_thread();
        });
        for _ in 0..3 {
            assert!(on(true));
            assert!(on(false));
        }
        // Windows가 훅을 말없이 떼어 버려도 다음 점검 때 살아 있는 훅을 다시 건다
        assert!(on(true));
        let first = HOOKED.load(Ordering::SeqCst);
        let take_off = |h: isize| unsafe { UnhookWindowsHookEx(HHOOK(h as *mut _)) }.is_ok();
        assert!(take_off(first) && !take_off(first));
        unsafe { PostThreadMessageW(HOOK_THREAD.load(Ordering::SeqCst), WM_TIMER, WPARAM(0), LPARAM(0)) }.unwrap();
        assert!((0..100).any(|_| HOOKED.load(Ordering::SeqCst) != first || { std::thread::sleep(Duration::from_millis(10)); false }), "훅이 그대로다");
        assert!(take_off(HOOKED.load(Ordering::SeqCst)));
    }

    #[test]
    fn covered_only_by_the_taskbars_own_content() {
        hidden_desktop("covered", || {
            let bar = bar();
            let pill = window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (600, 4, 280, 40));
            let me = std::process::id();
            let top = |h| unsafe { SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
            top(pill);
            assert!(!covered(pill, me));
            top(window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (900, 0, 260, 48)));
            assert!(!covered(pill, me), "옆에 있는 창");
            top(window(Some(bar), NONE, WS_CHILD | WS_VISIBLE, (0, 0, 1600, 48)));
            assert!(covered(pill, me));
            assert!(!covered(pill, NOBODY), "다른 프로그램의 창");
        });
    }
}
