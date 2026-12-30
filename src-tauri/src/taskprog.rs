//! 작업 표시줄과 탐색기 작업 창에서 진행률을 읽는다.
//! 구형 작업 표시줄은 ProgressIndicator를 제공하지 않으므로 복사 창을 독립적으로 확인한다.
//!
//! 앱이 작업 표시줄 아이콘에 진행률을 띄우면(ITaskbarList3::SetProgressValue: 탐색기 복사·이동·삭제,
//! 다른 파일 관리자, 브라우저 다운로드, 설치 프로그램 등) Windows 11 작업 표시줄의 그 앱 버튼 아래에
//! 접근성(UI 자동화) 요소 ProgressBar(AutomationId "ProgressIndicator")가 생기고 값이 0~1로 들어간다.
//! 그걸 주기적으로 읽어 "jobs" 이벤트로 화면에 보낸다. 탐색기 안에 코드를 넣지 않는다.
//! 같은 화면을 훑는 김에 버튼과 위젯이 차지한 자리도 읽어 desk.rs에 알린다. 상태창이 그것들과 겹치지 않는 자리를 고른다.
//!
//! 화면으로 보내는 이벤트
//! - "jobs": 진행 중인 작업 목록 [{ key, app, name, value }]. 바뀔 때만(최소 2초마다 한 번은) 보낸다.
//! - "media-icon": 처음 보는 앱의 아이콘 (미디어와 같은 형식이라 화면은 같은 곳에 저장한다)
//!
//! Windows 복사 창(OperationStatusWindow: 탐색기 복사·이동·삭제)이 떠 있으면 그 창의 접근성 정보에서
//! 제목, 지금 파일, 보내는 곳·받는 곳, 남은 항목, 남은 시간, 속도를 읽어 같은 프로세스의 작업에 붙인다.

use crate::lang::tr;
use serde::Serialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCondition, IUIAutomationElement, IUIAutomationElementArray, IUIAutomationInvokePattern, IUIAutomationTreeWalker,
    TreeScope_Descendants, UIA_InvokePatternId,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_HelpTextPropertyId, UIA_IsEnabledPropertyId, UIA_NamePropertyId, UIA_RangeValueValuePropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, GetClassNameW, GetParent, GetWindowTextW, GetWindowThreadProcessId};
use windows::core::{PCWSTR, PWSTR, w};

/// 복사 창에서 읽은 자세한 정보 (화면에 보이는 문구 그대로)
#[derive(Serialize, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CopyInfo {
    title: String,
    #[serde(skip)]
    progress: Option<f64>,
    item: String,
    item_path: String,
    from: String,
    to: String,
    remaining: String,
    time_left: String,
    speed: String,
    /// 복사 창 핸들 (일시정지·취소할 때 이 창의 버튼을 누른다)
    win: i64,
    /// 같은 창 안에서 작업이 교체되는 경우를 구별한다.
    token: String,
    paused: bool,
    can_pause: bool,
    can_cancel: bool,
}

#[derive(Serialize, Clone, PartialEq)]
pub struct Job {
    /// 작업 구분: 작업 표시줄 버튼의 앱 ID
    key: String,
    /// 아이콘을 찾을 앱 ID (탐색기는 explorer.exe로 바꿔 둔다)
    app: String,
    /// 브라우저인지. 다운로드 하나 때문에 통째로 끄지 않는다.
    browser: bool,
    /// 버튼 이름 (예: "파일 탐색기 - 실행 중인 창 1개")
    name: String,
    /// 0~1. 얼마나 됐는지 알려 주지 않는 작업은 0이나 None이다.
    value: Option<f64>,
    /// 같은 프로세스의 복사 창이 있으면 그 정보
    info: Option<CopyInfo>,
}

pub fn start(app: AppHandle) {
    crate::spawn("taskprog", move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: IUIAutomation2 = loop {
            match unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) } {
                Ok(u) => break u,
                Err(_) => std::thread::sleep(Duration::from_secs(5)),
            }
        };
        // 읽는 도중에 버튼이 없어지면 대답이 영영 오지 않을 때가 있다. 기본값(20초)대로 기다리면 그동안 앱을 여닫은 것을 모른다.
        unsafe {
            let _ = uia.SetConnectionTimeout(1000);
            let _ = uia.SetTransactionTimeout(1000);
        }
        let uia: IUIAutomation = uia.into();
        let cond = unsafe { uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("ProgressIndicator")) };
        let walker = unsafe { uia.RawViewWalker() };
        let (Ok(cond), Ok(walker)) = (cond, walker) else { return };
        run(app, uia, cond, walker);
    });
}

/// 이 파일의 스레드와, 앱 창이 열리거나 닫힌 때
static RUNNER: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();
static NUDGED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
/// 앱 창이 열리거나 닫힌 뒤 작업 표시줄을 읽을 때 (ms). 탐색기가 버튼을 넣고 빼며 0.5초쯤에 걸쳐 옮기므로 이어서 몇 번 본다.
const LOOKS: [u64; 8] = [20, 60, 110, 170, 250, 370, 550, 800];

/// 앱 창이 열리거나 닫혔다. 작업 표시줄의 버튼이 곧 바뀐다.
pub fn nudge() {
    *NUDGED.lock().unwrap() = Some(Instant::now());
    if let Some(thread) = RUNNER.get() {
        thread.unpark();
    }
}

/// 앱 창이 바뀐 지 passed ms 지났고 마지막으로 읽은 때는 seen ms였을 때: (지금 읽어야 하는지, 다음에 읽을 때까지 남은 ms)
fn looks(passed: u64, seen: Option<u64>) -> (bool, Option<u64>) {
    let due = LOOKS.iter().rev().find(|t| **t <= passed);
    let now = due.is_some_and(|t| seen.is_none_or(|s| s < *t));
    (now, LOOKS.iter().find(|t| **t > passed).map(|t| t - passed))
}

fn run(app: AppHandle, uia: IUIAutomation, cond: IUIAutomationCondition, walker: IUIAutomationTreeWalker) {
    let mut last: Vec<Job> = Vec::new();
    let mut last_sent = Instant::now();
    let mut browsers: HashMap<String, bool> = HashMap::new();
    let mut icons = crate::media::Icons::default();
    let link = app.state::<crate::Shared>().link.clone();
    let win10 = windows_10();
    let mut looked = None;
    let mut buttons = None;
    let mut scanned = None;
    let mut infos: Vec<(String, CopyInfo)> = Vec::new();
    let mut rates: Vec<Rate> = Vec::new();
    let mut next = Instant::now();
    let mut missed = 0;
    let _ = RUNNER.set(std::thread::current());
    loop {
        let list = classic_list(win10);
        let classic = win10 || list.is_some();
        let seen = |n| looked.and_then(|l: Instant| l.checked_duration_since(n)).map(|d| d.as_millis() as u64);
        let (burst, soon) = NUDGED.lock().unwrap().map_or((false, None), |n| looks(n.elapsed().as_millis() as u64, seen(n)));
        let look = crate::desk::drawn_wait().is_some_and(|wait| burst || looked.is_none_or(|t: Instant| t.elapsed() >= wait.max(Duration::from_millis(250))));
        // 앱 창이 열리거나 닫혀서 깼으면, 버튼이 바뀔 틈을 준 뒤에 읽는다
        let rest = next.saturating_duration_since(Instant::now());
        if !look && !rest.is_zero() {
            std::thread::park_timeout(soon.map_or(rest, |ms| rest.min(Duration::from_millis(ms))));
            continue;
        }
        if look {
            looked = Some(Instant::now());
        }
        let mut jobs = if classic {
            Vec::new()
        } else if let Some(jobs) = read(&uia, &cond, &walker, look) {
            missed = 0;
            jobs
        } else if missed < 3 {
            // 못 읽은 것은 진행률이 없어진 것과 다르다. 잠시 전 것을 그대로 두고 다시 읽는다.
            missed += 1;
            next = Instant::now() + Duration::from_millis(250);
            continue;
        } else {
            Vec::new()
        };
        if classic && look {
            classic_buttons(&uia, list, &mut buttons);
        }
        // 진행률이 없어도 탐색기 창을 찾는다. 복사 중에는 버튼과 상세 정보만 조금 덜 자주 읽는다.
        if !classic && jobs.is_empty() {
            infos.clear();
            rates.clear();
            scanned = None;
        } else if scanned.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(730)) {
            infos = copy_windows(&uia);
            fill_speed(&mut infos, &mut rates);
            scanned = Some(Instant::now());
        }
        merge_copies(&mut jobs, &infos, classic);

        if classic {
            for (key, app, value) in link.downloads() {
                let name = crate::browsers::identify(&app).map(|b| b.name).unwrap_or_else(|| tr("app.browser").into());
                jobs.push(Job { key: format!("download:{key}"), app, browser: true, name, value, info: None });
            }
        }
        // 화면이 들을 준비가 되기 전의 진행률은 아직 보내지 않은 것으로 둔다
        if !app.state::<crate::Shared>().screen.ready() {
            jobs.clear();
        }
        browsers.retain(|app, _| jobs.iter().any(|j| &j.app == app));
        for j in jobs.iter_mut().filter(|j| !j.browser) {
            j.browser = *browsers.entry(j.app.clone()).or_insert_with(|| crate::audio::Source::resolve(&j.app).browser);
        }
        for j in &jobs {
            icons.send(&app, &j.app);
        }
        icons.keep(|id| jobs.iter().any(|j| j.app == id));
        if jobs != last || (!jobs.is_empty() && last_sent.elapsed() > Duration::from_secs(2)) {
            let _ = app.emit("jobs", &jobs);
            last_sent = Instant::now();
        }
        // 진행 중이면 자주, 아니면 드물게 본다
        let wait = if jobs.is_empty() { 800 } else { 250 };
        last = jobs;
        next = Instant::now() + Duration::from_millis(wait);
    }
}

/// 작업 표시줄에서 진행률을 모은다. 같은 앱 버튼이 여러 모니터에 있으면 하나만.
/// look이면 주 작업 표시줄이 그린 것들의 자리도 한 번에 읽는다 (따로 읽으면 탐색기가 두 번 훑는다).
fn read(uia: &IUIAutomation, cond: &IUIAutomationCondition, walker: &IUIAutomationTreeWalker, look: bool) -> Option<Vec<Job>> {
    let mut out: Vec<Job> = Vec::new();
    for (i, bar) in taskbars(split_buttons(taskbar_mode())).into_iter().enumerate() {
        let root = match unsafe { uia.ElementFromHandle(bar) } {
            Ok(root) => root,
            Err(_) if i == 0 => return None,
            Err(_) => continue,
        };
        let bars = if look && i == 0 {
            read_drawn(uia, &root, bar)?
        } else {
            match unsafe { root.FindAll(TreeScope_Descendants, cond) } {
                Ok(found) => elements(found),
                Err(_) if i == 0 => return None,
                Err(_) => continue,
            }
        };
        for pb in bars {
            let value = unsafe { pb.GetCurrentPropertyValue(UIA_RangeValueValuePropertyId) }
                .ok()
                .and_then(|v| f64::try_from(&v).ok())
                .map(|v| v.clamp(0.0, 1.0));
            let Ok(button) = (unsafe { walker.GetParentElement(&pb) }) else { continue };
            let id = unsafe { button.CurrentAutomationId() }.map(|b| b.to_string()).unwrap_or_default();
            let mut name = unsafe { button.CurrentName() }.map(|b| b.to_string()).unwrap_or_default();
            let key = id.strip_prefix("Appid: ").unwrap_or(&id).trim().to_string();
            if key.is_empty() || out.iter().any(|j| j.key == key) {
                continue;
            }
            if name.trim().is_empty() {
                name = crate::appicon::store_name(&key).unwrap_or_default();
            }
            let app = if key.to_lowercase().contains("microsoft.windows.explorer") { "explorer.exe".to_string() } else { key.clone() };
            out.push(Job { key, app, browser: false, name, value, info: None });
        }
    }
    Some(out)
}

/// 주 작업 표시줄에 없는 버튼이 다른 모니터에 있을 수 있는지. 한 번 훑을 때마다 탐색기가 CPU를 꽤 쓰므로 필요할 때만 모두 본다.
fn split_buttons(mode: Option<u32>) -> bool {
    !matches!(mode, None | Some(0 | 1))
}

/// Windows 설정의 "여러 디스플레이를 사용하는 경우 내 작업 표시줄 앱 표시": 0 모두, 1 주 작업 표시줄과 창이 열린 곳, 2 창이 열린 곳만
fn taskbar_mode() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let (mut mode, mut size) = (0u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("MMTaskbarMode"), RRF_RT_REG_DWORD, None, Some((&raw mut mode).cast()), Some(&mut size)) }
        .is_ok()
        .then_some(mode)
}

/// 작업 표시줄이 다시 시작되거나 구조가 달라져도 Windows 10의 복사 감지를 유지한다.
fn windows_10() -> bool {
    windows_build().is_some_and(|build| (10240..22000).contains(&build))
}

pub fn windows_build() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let mut buffer = [0u16; 32];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut bytes),
        )
    };
    result.is_ok().then(|| String::from_utf16_lossy(&buffer).trim_end_matches('\0').parse().ok()).flatten()
}

/// Windows 10의 기본 작업 표시줄. 트레이 아이콘과 시작 버튼은 검색 대상에서 뺀다.
fn classic_list(win10: bool) -> Option<HWND> {
    unsafe {
        let mut h = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
        // Windows 11도 호환용 MSTaskListWClass를 남긴다. 실제 XAML 작업 표시줄이 우선이다.
        if !win10 && FindWindowExW(Some(h), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), PCWSTR::null()).is_ok() {
            return None;
        }
        for class in [w!("ReBarWindow32"), w!("MSTaskSwWClass"), w!("MSTaskListWClass")] {
            h = FindWindowExW(Some(h), None, class, PCWSTR::null()).ok()?;
        }
        Some(h)
    }
}

fn elements(found: IUIAutomationElementArray) -> Vec<IUIAutomationElement> {
    (0..unsafe { found.Length() }.unwrap_or(0)).filter_map(|i| unsafe { found.GetElement(i) }.ok()).collect()
}

/// 작업 표시줄이 그린 것 전부(시작, 앱 버튼, 위젯 버튼, 다른 프로그램이 이 화면 안에 넣은 것)의 자리를 desk.rs에 알리고,
/// 그 안에 있던 진행률 막대들을 돌려준다. bar는 작업 표시줄의 XAML 화면 창.
fn read_drawn(uia: &IUIAutomation, root: &IUIAutomationElement, bar: HWND) -> Option<Vec<IUIAutomationElement>> {
    unsafe {
        let tray = GetParent(bar).ok().filter(|p| !p.is_invalid());
        let Some(tray) = tray else {
            // XAML 화면이 없는 작업 표시줄에서는 창들만 피한다
            crate::desk::set_drawn(bar, None, false);
            let cond = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("ProgressIndicator")).ok()?;
            return root.FindAll(TreeScope_Descendants, &cond).ok().map(elements);
        };
        let cache = uia.CreateCacheRequest().ok()?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId).ok()?;
        cache.AddProperty(UIA_AutomationIdPropertyId).ok()?;
        let all = uia.CreateTrueCondition().ok()?;
        let found = elements(root.FindAllBuildCache(TreeScope_Descendants, &all, &cache).ok()?);
        let (mut items, mut start, mut progress) = (Vec::new(), None, Vec::new());
        for e in found {
            let id = e.CachedAutomationId().map(|b| b.to_string()).unwrap_or_default();
            if let Ok(r) = e.CachedBoundingRectangle() && r.right > r.left {
                items.push((r.left, r.right));
                if id == "StartButton" {
                    start = Some(r.left);
                }
            }
            if id == "ProgressIndicator" {
                progress.push(e);
            }
        }
        // 작업 표시줄이 숨는 중이라 비어 있으면 전에 읽은 것을 그대로 쓴다
        crate::desk::set_drawn(tray, (!items.is_empty()).then_some((items, start)), false);
        Some(progress)
    }
}

/// 앱 버튼들의 자리를 읽는다. 읽지 못했으면 None. old는 전에 읽은 것.
/// 탐색기가 바쁘면 성공했다면서 덜 주거나 하나도 주지 않을 때가 있다. 빈 줄 알고 버튼 위로 넓어지지 않게,
/// 있던 것이 없어졌으면(처음이면 늘) 바로 한 번 더 읽어 어느 한쪽에라도 있는 것은 모두 피한다.
fn sure(old: Option<&[(i32, i32)]>, mut read: impl FnMut() -> Option<Vec<(i32, i32)>>) -> Option<Vec<(i32, i32)>> {
    let mut now = read()?;
    if old.is_none_or(|old| crate::place::lost(old, &now)) {
        now.extend(read()?);
        now.sort();
        now.dedup();
    }
    Some(now)
}

/// Windows 10 방식의 작업 표시줄에서 앱 버튼들의 자리를 desk.rs에 알린다. 시작 버튼 같은 나머지는 창이라 desk.rs가 본다.
/// 접근성에서 정한 종류는 보지 않는다. 눌러서 펼치는 버튼(창 여러 개를 묶은 버튼 등)은 종류가 Button이 아닐 수 있다.
fn classic_buttons(uia: &IUIAutomation, list: Option<HWND>, last: &mut Option<Vec<(i32, i32)>>) {
    unsafe {
        let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) else { return };
        let read = || {
            let all = uia.CreateTrueCondition().ok()?;
            let cache = uia.CreateCacheRequest().ok()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId).ok()?;
            let found = uia.ElementFromHandle(list?).ok()?.FindAllBuildCache(TreeScope_Descendants, &all, &cache).ok()?;
            let rects: Vec<_> = elements(found).into_iter().filter_map(|e| e.CachedBoundingRectangle().ok()).map(|r| (r.left, r.right)).collect();
            let area = crate::desk::window_area(list?)?;
            Some(crate::place::listed(&rects, (area.l, area.r)))
        };
        let now = sure(last.as_deref(), read);
        crate::desk::set_drawn(tray, now.clone().map(|items| (items, None)), true);
        *last = now.or(last.take());
    }
}

/// 작업 표시줄 앱 버튼(XAML)은 Shell_TrayWnd 자체에서 UI 자동화로 찾으면 안 나오고,
/// 그 자식 창 DesktopWindowContentBridge에서 찾아야 보인다(Windows 26300에서 확인). 없으면 작업 표시줄 창으로.
/// all: 보조 모니터의 것까지
fn taskbars(all: bool) -> Vec<HWND> {
    let mut trays = Vec::new();
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            trays.push(h);
        }
        let mut after: Option<HWND> = None;
        while all && trays.len() <= 8 && let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
            trays.push(h);
            after = Some(h);
        }
        trays
            .into_iter()
            .map(|t| {
                FindWindowExW(Some(t), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), PCWSTR::null())
                    .unwrap_or(t)
            })
            .collect()
    }
}

// 작업 표시줄은 한 앱의 여러 작업을 합쳐 표시한다. 대상을 특정할 수 없으면 진행률만 보인다.
fn unique_info<'a>(app: &str, infos: &'a [(String, CopyInfo)]) -> Option<&'a CopyInfo> {
    let app = app.to_lowercase();
    // 실행 파일 이름을 알면 똑같아야 한다. explorer++.exe의 진행률에 탐색기의 복사 창을 붙이면 엉뚱한 복사가 취소된다.
    let name = app.strip_suffix(".exe").map(|path| path.rsplit(['\\', '/']).next().unwrap_or(path));
    let mut matches = infos.iter().filter(|(exe, _)| name.map_or_else(|| app.contains(exe.as_str()), |name| name == exe));
    let (_, info) = matches.next()?;
    (matches.next().is_none() && !info.token.is_empty()).then_some(info)
}

/// 작업 표시줄에서 이미 읽은 작업을 우선한다. 합쳐진 작업에는 제어 버튼을 붙이지 않는다.
fn merge_copies(jobs: &mut Vec<Job>, infos: &[(String, CopyInfo)], classic: bool) {
    if !classic {
        for job in jobs.iter_mut() {
            job.info = unique_info(&job.app, infos).cloned();
        }
        return;
    }
    for (exe, info) in infos {
        if exe != "explorer" || (info.token.is_empty() && info.progress.is_none()) {
            continue;
        }
        jobs.push(Job {
            key: format!("copy:{}", info.win),
            app: "explorer.exe".into(),
            browser: false,
            name: tr("app.explorer").into(),
            value: info.progress,
            info: Some(info.clone()),
        });
    }
}

/// 지역별 공백과 소수점 표기를 허용한다. 파일명에 있는 숫자는 진행률로 쓰지 않는다.
fn percentage(label: &str) -> Option<f64> {
    let (before, after) = label.rsplit_once(['%', '％'])?;
    let other = |c: char| !c.is_ascii_digit() && c != ',' && c != '.';
    let number = |digits: Option<&str>| digits?.replace(',', ".").parse::<f64>().ok();
    // 터키어처럼 "%39"로 쓰는 언어도 있다
    let value = number(before.trim_end().rsplit(other).next()).or_else(|| number(after.split(other).next()))?;
    (0.0..=100.0).contains(&value).then_some(value / 100.0)
}

fn copy_windows(uia: &IUIAutomation) -> Vec<(String, CopyInfo)> {
    let mut out = Vec::new();
    let mut after: Option<HWND> = None;
    for _ in 0..8 {
        let Ok(h) = (unsafe { FindWindowExW(None, after, w!("OperationStatusWindow"), PCWSTR::null()) }) else { break };
        after = Some(h);
        let Some(exe) = process_stem(h) else { continue };
        let mut info = read_copy(uia, h).map(|c| c.info).unwrap_or_default();
        // 접힌 창이나 여러 작업이 합쳐진 창은 제목의 전체 진행률만 보여 줄 수 있다.
        let mut title = [0u16; 512];
        let len = unsafe { GetWindowTextW(h, &mut title) } as usize;
        let caption = String::from_utf16_lossy(&title[..len]);
        info.progress = percentage(&caption).or(info.progress);
        info.win = h.0 as isize as i64;
        out.push((exe, info));
    }
    out
}

#[derive(Default)]
struct CopyWindow {
    info: CopyInfo,
    pause: Option<IUIAutomationElement>,
    cancel: Option<IUIAutomationElement>,
}

// 한 번 읽은 목록에서 작업과 버튼을 함께 고른다. 명령을 실행할 때도 같은 검사를 한다.
fn read_copy(uia: &IUIAutomation, h: HWND) -> Option<CopyWindow> {
    let cache = unsafe { uia.CreateCacheRequest() }.ok()?;
    let all = unsafe { uia.CreateTrueCondition() }.ok()?;
    unsafe {
        cache.AddProperty(UIA_AutomationIdPropertyId).ok()?;
        cache.AddProperty(UIA_NamePropertyId).ok()?;
        cache.AddProperty(UIA_HelpTextPropertyId).ok()?;
        cache.AddProperty(UIA_IsEnabledPropertyId).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let root = uia.ElementFromHandle(h).ok()?;
        let found = root.FindAllBuildCache(TreeScope_Descendants, &all, &cache).ok()?;
        let mut window = CopyWindow::default();
        let info = &mut window.info;
        let n = found.Length().ok()?;
        for i in 0..n {
            let e = found.GetElement(i).ok()?;
            let id = e.CachedAutomationId().ok()?.to_string();
            if !id.starts_with("elt") {
                continue;
            }
            let name = e.CachedName().map(|b| b.to_string()).unwrap_or_default().trim().to_string();
            let help = e.CachedHelpText().map(|b| b.to_string()).unwrap_or_default().trim().to_string();
            let set = |slot: &mut String, v: String| {
                if slot.is_empty() {
                    *slot = v;
                }
            };
            match id.as_str() {
                x if x.starts_with("eltTile") => {
                    if !info.token.is_empty() { return None; }
                    info.token = format!("{pid}:{id}");
                    info.progress = name.rsplit_once('-').and_then(|(_, status)| percentage(status));
                    info.title = strip_percent(&name);
                }
                "eltItemName" => {
                    set(&mut info.item, name);
                    set(&mut info.item_path, help);
                }
                "eltFirstLocation" => set(&mut info.from, if help.is_empty() { name } else { help }),
                "eltSecondLocation" => set(&mut info.to, if help.is_empty() { name } else { help }),
                "eltItemsRemaining" => set(&mut info.remaining, name),
                "eltTimeRemaining" => set(&mut info.time_left, name),
                "eltPauseButton" => {
                    if window.pause.is_some() { return None; }
                    let paused = paused_by_label(&name);
                    info.can_pause = paused.is_some() && e.CachedIsEnabled().ok()?.as_bool();
                    info.paused = paused.unwrap_or(false);
                    window.pause = Some(e);
                }
                "eltCancelButton" => {
                    if window.cancel.is_some() { return None; }
                    info.can_cancel = e.CachedIsEnabled().ok()?.as_bool();
                    window.cancel = Some(e);
                }
                x if x.starts_with("eltRateChart") => {
                    if let Some(last) = name.split(';').nth(1) {
                        set(&mut info.speed, last.rsplit(':').next().unwrap_or("").trim().to_string());
                    }
                }
                _ => {}
            }
        }
        (!info.token.is_empty()).then_some(window)
    }
}

/// 복사 창의 속도 그래프는 접근성 값이 처음 값에서 안 바뀐다.
/// 그래서 "남은 항목"의 용량이 줄어드는 빠르기로 속도를 직접 잰다.
struct Rate {
    key: String,
    /// 용량 값이 바뀐 시점들 (시각, 남은 바이트)
    marks: Vec<(Instant, f64)>,
}

fn fill_speed(infos: &mut [(String, CopyInfo)], rates: &mut Vec<Rate>) {
    let now = Instant::now();
    let mut keep: Vec<Rate> = Vec::new();
    for (exe, info) in infos.iter_mut() {
        let key = format!("{exe}|{}|{}|{}", info.win, info.token, info.title);
        let mut r = match rates.iter().position(|r| r.key == key) {
            Some(i) => rates.swap_remove(i),
            None => Rate { key, marks: Vec::new() },
        };
        if info.paused {
            // 멈춘 동안은 속도를 비우고, 다시 시작하면 새로 잰다
            r.marks.clear();
            info.speed.clear();
            keep.push(r);
            continue;
        }
        if let Some(b) = remaining_bytes(&info.remaining) {
            match r.marks.last() {
                // 남은 양이 늘면 새 작업으로 본다
                Some(&(_, prev)) if b > prev => r.marks = vec![(now, b)],
                Some(&(_, prev)) if b == prev => {}
                _ => r.marks.push((now, b)),
            }
        }
        // 최근 6초 안의 변화만 쓴다 (마지막 두 점은 남긴다)
        while r.marks.len() > 2 && now.duration_since(r.marks[0].0) > Duration::from_secs(6) {
            r.marks.remove(0);
        }
        let est = match (r.marks.first(), r.marks.last()) {
            (Some(&(t0, b0)), Some(&(t1, b1))) if r.marks.len() >= 2 => {
                let dt = t1.duration_since(t0).as_secs_f64();
                // 마지막 변화 뒤로 오래 멈춰 있으면 그만큼 느려진 걸로 본다
                let idle = now.duration_since(t1).as_secs_f64();
                let span = if idle > dt.max(1.5) { dt + idle } else { dt };
                if span > 0.4 && b0 > b1 { Some((b0 - b1) / span) } else { None }
            }
            _ => None,
        };
        if let Some(bps) = est {
            info.speed = format_rate(bps);
        } else if r.marks.len() >= 1 {
            // 아직 잴 수 없으면 비워 둔다 (창이 주는 값은 처음 값에서 멈춰 있다)
            info.speed.clear();
        }
        keep.push(r);
    }
    *rates = keep;
}

/// "4개(28.5GB)" → 28.5 * 1024^3
fn remaining_bytes(s: &str) -> Option<f64> {
    let a = s.rfind('(')?;
    let inner = s[a + 1..].trim_end_matches(')').trim();
    let num: String = inner.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    // 나라마다 소수점이 '.' 또는 ','다. 뒤에 숫자가 꼭 세 자리면 천 단위 구분으로 본다 (Windows는 유효 숫자 세 자리만 쓴다).
    let v: f64 = match num.rfind(['.', ',']) {
        Some(i) if num.len() - i - 1 != 3 => format!("{}.{}", num[..i].replace(['.', ','], ""), &num[i + 1..]),
        _ => num.replace(['.', ','], ""),
    }
    .parse()
    .ok()?;
    // 단위도 나라마다 다르다: GB, Go(프랑스어), ГБ(러시아어)
    let power = match inner[num.len()..].trim_start().to_uppercase().chars().next()? {
        'T' | 'Т' => 4,
        'G' | 'Г' => 3,
        'M' | 'М' => 2,
        'K' | 'К' => 1,
        'B' | 'O' | 'Б' | '바' => 0,
        _ => return None,
    };
    Some(v * 1024f64.powi(power))
}

fn format_rate(bps: f64) -> String {
    let (v, u) = if bps >= 1024f64.powi(3) {
        (bps / 1024f64.powi(3), "GB")
    } else if bps >= 1024f64.powi(2) {
        (bps / 1024f64.powi(2), "MB")
    } else {
        (bps / 1024.0, "KB")
    };
    let digits = if v < 10.0 { 2 } else if v < 100.0 { 1 } else { 0 };
    tr("rate").replace("{size}", &format!("{v:.digits$}{u}"))
}

/// 일시정지 버튼의 이름으로 지금 멈춰 있는지 안다. 버튼 하나가 두 일을 하므로,
/// 모르는 언어라 어느 쪽인지 알 수 없으면(None) 누르지 않는다.
fn paused_by_label(s: &str) -> Option<bool> {
    let l = s.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|k| l.contains(k));
    if has(&["다시 시작", "계속", "재개", "resume", "continue"]) {
        Some(true)
    } else if has(&["일시 중지", "일시 정지", "일시중지", "일시정지", "pause"]) {
        Some(false)
    } else {
        None
    }
}

/// 패널에서 누른 일시정지·취소를 복사 창의 버튼에 그대로 전한다.
/// win은 copy_windows가 넘긴 창이어야 하고, 지금도 복사 창(OperationStatusWindow)일 때만 누른다.
pub fn copy_cmd(win: i64, token: &str, action: &str) -> Result<(), String> {
    let h = HWND(win as isize as *mut core::ffi::c_void);
    let mut cls = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut cls) };
    if n <= 0 || String::from_utf16_lossy(&cls[..n as usize]) != "OperationStatusWindow" {
        return Err("복사 창이 없어요".into());
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(|e| e.to_string())?;
        struct ComGuard;
        impl Drop for ComGuard {
            fn drop(&mut self) { unsafe { CoUninitialize() } }
        }
        let _guard = ComGuard;
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let window = read_copy(&uia, h).filter(|w| w.info.token == token).ok_or("복사 대상이 바뀌었어요")?;
        let btn = match action {
            "pause" | "resume" if window.info.can_pause => {
                if window.info.paused == (action == "pause") { return Ok(()); }
                window.pause
            }
            "cancel" if window.info.can_cancel => window.cancel,
            _ => None,
        }.ok_or("사용할 수 없는 동작이에요")?;
        let inv: IUIAutomationInvokePattern = btn.GetCurrentPatternAs(UIA_InvokePatternId).map_err(|e| e.to_string())?;
        inv.Invoke().map_err(|e| e.to_string())
    }
}

/// "A에서 B(으)로 1개 항목 복사 중-39% 완료" → "A에서 B(으)로 1개 항목 복사 중"
/// 멈추면 "…복사 중-일시 중지됨 - 97% 완료"처럼 상태가 하나 더 붙는다. 상태 앞에는 빈칸이 없고 진행률 앞에는 있다.
fn strip_percent(s: &str) -> String {
    let Some((title, _)) = s.rsplit_once('-').filter(|(_, status)| status.contains(['%', '％'])) else { return s.to_string() };
    let title = title.strip_suffix(' ').and_then(|t| t.rsplit_once('-')).map_or(title, |(title, _)| title);
    title.trim().to_string()
}

fn process_stem(h: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let ph = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(ph);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
        let file = path.rsplit('\\').next().unwrap_or(&path).to_string();
        Some(file.trim_end_matches(".exe").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 탐색기가 바쁠 때 UI 자동화는 '성공'이라면서 버튼을 덜 주거나 하나도 주지 않을 때가 있다 (버벅이게 만든 도구 모음에서 760번 중 4번)
    #[test]
    fn missing_buttons_are_checked_twice() {
        let (one, three) = (vec![(200, 520)], vec![(200, 520), (520, 840), (840, 1160)]);
        let ask = |old: Option<&Vec<(i32, i32)>>, answers: &[Option<&Vec<(i32, i32)>>]| {
            let mut left = answers.iter();
            let got = sure(old.map(|o| &o[..]), || left.next().expect("너무 많이 읽음").cloned());
            assert!(left.next().is_none(), "덜 읽음");
            got
        };
        let none = vec![];
        // 처음 읽을 때와 버튼이 줄었을 때는 한 번 더 읽고, 어느 한쪽에라도 있으면 있는 것으로 본다
        assert_eq!(ask(None, &[Some(&none), Some(&three)]), Some(three.clone()));
        assert_eq!(ask(Some(&three), &[Some(&none), Some(&three)]), Some(three.clone()));
        assert_eq!(ask(Some(&three), &[Some(&one), Some(&three)]), Some(three.clone()));
        // 정말 닫은 것
        assert_eq!(ask(Some(&three), &[Some(&one), Some(&one)]), Some(one.clone()));
        assert_eq!(ask(Some(&one), &[Some(&none), Some(&none)]), Some(none.clone()));
        // 그대로이거나 늘었으면 한 번으로 충분하다
        assert_eq!(ask(Some(&one), &[Some(&three)]), Some(three.clone()));
        assert_eq!(ask(Some(&none), &[Some(&none)]), Some(none.clone()));
        // 읽지 못한 것은 빈 것이 아니다
        assert_eq!(ask(Some(&three), &[None]), None);
        assert_eq!(ask(Some(&three), &[Some(&none), None]), None);
        assert_eq!(ask(None, &[None]), None);
    }

    /// 앱 창이 열리거나 닫히면 버튼이 다 자리를 잡을 때까지만 자주 보고, 그 뒤에는 원래대로 드물게 본다
    #[test]
    fn looks_a_few_times_after_an_app_opens() {
        assert_eq!(looks(0, None), (false, Some(20)));
        assert_eq!(looks(20, None), (true, Some(40)));
        assert_eq!(looks(30, Some(21)), (false, Some(30)));
        assert_eq!(looks(300, Some(21)), (true, Some(70)), "늦게 깨어나도 한 번만");
        assert_eq!(looks(900, Some(560)), (true, None));
        assert_eq!(looks(60_000, Some(901)), (false, None));
        // 0.2초 안에 알아채고 움직이려면 처음에는 0.06초마다 봐야 한다
        assert!(LOOKS.windows(2).take(3).all(|w| w[1] - w[0] <= 60));
    }

    #[test]
    fn classic_copy_progress() {
        assert_eq!(percentage("일시 중지됨 - 97% 완료"), Some(0.97));
        assert_eq!(percentage("12,5 % complete"), Some(0.125));
        assert_eq!(percentage("파일 10개"), None);
        assert_eq!(percentage("101%"), None);
        assert_eq!(percentage("100％"), Some(1.0));
        let info = CopyInfo { win: 7, token: "3:eltTile1".into(), progress: Some(0.25), can_pause: true, ..Default::default() };
        let mut jobs = vec![];
        let infos = vec![("explorer".into(), info)];
        merge_copies(&mut jobs, &infos, false);
        assert!(jobs.is_empty());
        merge_copies(&mut jobs, &infos, true);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].value, Some(0.25));
        assert!(jobs[0].info.as_ref().unwrap().can_pause);
        jobs[0].value = Some(0.3);
        merge_copies(&mut jobs, &infos, false);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].value, Some(0.3));
    }

    #[test]
    fn copy_titles_in_other_languages() {
        for (name, title, value) in [
            ("Copying 4 items from A to B-39% complete", "Copying 4 items from A to B", 0.39),
            ("Copying 4 items from my-photos to B-Paused - 97% complete", "Copying 4 items from my-photos to B", 0.97),
            ("4 Elemente werden von A nach B kopiert-Angehalten - 7 % abgeschlossen", "4 Elemente werden von A nach B kopiert", 0.07),
            ("A konumundan B konumuna 4 öğe kopyalanıyor-%39 tamamlandı", "A konumundan B konumuna 4 öğe kopyalanıyor", 0.39),
            ("A에서 B(으)로 1개 항목 복사 중-100% 완료", "A에서 B(으)로 1개 항목 복사 중", 1.0),
        ] {
            assert_eq!(strip_percent(name), title);
            assert_eq!(name.rsplit_once('-').and_then(|(_, s)| percentage(s)), Some(value), "{name}");
        }
        // 진행률이 없으면 그대로 둔다
        assert_eq!(strip_percent("my-photos 삭제 준비 중"), "my-photos 삭제 준비 중");
        assert_eq!(percentage("% 완료"), None);
    }

    #[test]
    fn paused_copy_uses_resume_label() {
        assert_eq!(strip_percent("A-B 복사 중-일시 중지됨 - 97% 완료"), "A-B 복사 중");
    }

    #[test]
    fn reads_sizes_in_other_languages() {
        let gb = 1024f64.powi(3);
        assert_eq!(remaining_bytes("4개(28.5GB)"), Some(28.5 * gb));
        assert_eq!(remaining_bytes("4 (28,5 GB)"), Some(28.5 * gb)); // 독일어 등은 쉼표가 소수점
        assert_eq!(remaining_bytes("4 (1,05 GB)"), Some(1.05 * gb));
        assert_eq!(remaining_bytes("4 (28,5\u{a0}Go)"), Some(28.5 * gb)); // 프랑스어
        assert_eq!(remaining_bytes("4 (28,5 ГБ)"), Some(28.5 * gb)); // 러시아어
        assert_eq!(remaining_bytes("4 (1,023 MB)"), Some(1023.0 * 1024.0 * 1024.0)); // 천 단위 구분
        assert_eq!(remaining_bytes("4 (512 bytes)"), Some(512.0));
        assert_eq!(remaining_bytes("4개(512바이트)"), Some(512.0));
        assert_eq!(remaining_bytes("4 (28.5 ??)"), None, "모르는 단위로 엉뚱한 속도를 만들지 않는다");
    }

    #[test]
    fn unknown_pause_label_is_not_a_control() {
        assert_eq!(paused_by_label("작업 일시 중지"), Some(false));
        assert_eq!(paused_by_label("Pause operation"), Some(false));
        assert_eq!(paused_by_label("작업 다시 시작"), Some(true));
        assert_eq!(paused_by_label("Resume operation"), Some(true));
        assert_eq!(paused_by_label("Vorgang anhalten"), None);
        assert_eq!(paused_by_label(""), None);
    }

    #[test]
    fn looks_at_other_taskbars_only_when_they_differ() {
        // 0: 모든 작업 표시줄에 모든 버튼, 1: 주 작업 표시줄에는 모든 버튼, 2: 창이 열린 쪽에만
        assert!(!split_buttons(None) && !split_buttons(Some(0)) && !split_buttons(Some(1)));
        assert!(split_buttons(Some(2)));
        assert!(split_buttons(Some(9)), "모르는 값이면 빠뜨리지 않게 모두 본다");
    }

    #[test]
    fn ambiguous_copies_have_no_controls() {
        let copy = |win| ("explorer".to_string(), CopyInfo {
            win, token: "42:eltTile1".into(), can_cancel: true, ..Default::default()
        });
        let mut windows = vec![copy(1)];
        assert!(unique_info("explorer.exe", &windows).unwrap().can_cancel);
        assert!(unique_info(r"C:\Windows\explorer.exe", &windows).is_some());
        for other in [r"C:\Tools\explorer++.exe", r"C:\Tools\MyExplorer.exe", r"{GUID}\explorer\setup.exe"] {
            assert!(unique_info(other, &windows).is_none(), "{other}");
        }
        let named = vec![("dopus".to_string(), copy(1).1)];
        assert!(unique_info("GPSoftware.DOpus", &named).is_some(), "실행 파일 이름을 모르는 ID는 이름이 들어 있는지 본다");
        windows.push(copy(2));
        assert!(unique_info("explorer.exe", &windows).is_none());
        windows.pop();
        windows[0].1.token.clear();
        assert!(unique_info("explorer.exe", &windows).is_none());
    }
}
