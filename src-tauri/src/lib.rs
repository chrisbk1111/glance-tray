//! 작업 표시줄 상태창.
//!
//! 구조
//! - 창 둘: 작업 표시줄에 자식 창으로 붙는 상태창(pill)과, 그 위에 뜨는 상세 패널(panel). (desk.rs)
//!   두 창 모두 같은 화면(src/index.html)을 쓰고, 창 이름에 따라 자기 몫만 그린다.
//!   상태창 쪽이 모든 상태를 갖고 패널 쪽에 이벤트로 보내 준다.
//! - Spotify 등 재생 정보는 Windows 미디어 세션에서 읽는다 (media.rs).
//! - 브라우저 확장 프로그램을 연결하면 탭마다 따로 보여 주고 음량도 따로 조절한다 (link.rs, extension 폴더).
//! - 설정과 예시 작업은 알림 영역 아이콘 메뉴에서 바꾼다.

use lang::tr;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};

mod about;
#[cfg(windows)]
mod appicon;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod browsers;
#[cfg(windows)]
mod chromium;
#[cfg(windows)]
mod closetab;
mod connect;
#[cfg(windows)]
mod desk;
mod lang;
mod link;
mod log;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod old;
#[cfg(windows)]
mod place;
#[cfg(windows)]
mod quit;
#[cfg(windows)]
mod single;
#[cfg(windows)]
mod siteicon;
mod sleep;
#[cfg(windows)]
mod taskprog;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod update;

/// 이름, 앱 ID, 홈페이지. tauri.conf.json에서 온다(build.rs). 이름을 바꾸는 방법은 docs/이름 바꾸기.md
pub const APP_NAME: &str = env!("APP_NAME");
pub const APP_ID: &str = env!("APP_ID");
pub const APP_PAGE: &str = env!("APP_PAGE");
/// 예전 이름(Taskbar Status, 0.2.0-beta.6까지)의 앱과 확장 프로그램 (old.rs, link.rs)
pub const OLD_ID: &str = "com.winterproject.taskbarstatus";
pub const OLD_GECKO_ID: &str = "taskbar-status@winterproject";
/// 레지스트리에서 쓰는 자리. 시험은 진짜 등록을 건드리지 않는다.
pub const SOFTWARE: &str = if cfg!(test) { r"Software\taskbar-status-test" } else { "Software" };

/// 창의 논리 크기 (화면 CSS와 맞춘다)
pub const PILL_W: f64 = 280.0;
/// 자리가 좁을 때 상태창이 줄어들 수 있는 폭: 아이콘(50) + 제목 일부(44) + 재생 버튼(38). 배치는 index.html의 좁은 상태창
pub const PILL_LEAST: f64 = 132.0;
pub const PILL_H: f64 = 40.0;
pub const PANEL_W: f64 = 360.0;
pub const PANEL_H: f64 = 560.0;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// 새 작업이 시작되면: "A" 끝날 때까지, "B" 그대로, "C" 잠깐(1.5초)
    pub mode: String,
    /// 기존 "desk"는 항상 위에 뜨던 위치다. 바탕화면 전용은 "widget".
    pub place: String,
    /// 알림 영역 옆에서 좌우 미세 조정(논리 px, +는 오른쪽)
    pub nudge: i32,
    /// 화면 위와 바탕화면 위젯은 각자 마지막으로 놓은 자리를 기억한다.
    pub desk_pos: Option<[i32; 2]>,
    pub widget_pos: Option<[i32; 2]>,
    /// 보여 줄 것이 없을 때도 안내를 띄워 둔다. 끄면 숨는다.
    pub show_idle: bool,
    /// 문제 기록 남기기 (log.rs)
    pub log: bool,
    /// 화면 언어: "auto"(Windows를 따름) | "ko" | "en" (lang.rs)
    pub lang: String,
    /// 카드로 보여 주지 않는 재생 앱. 재생에는 손대지 않는다.
    pub hidden: Vec<HiddenApp>,
    /// 새 버전이 나왔는지 GitHub에서 확인한다 (update.rs)
    pub updates: bool,
    /// ‘나중에’를 고른 새 버전. 그 버전은 카드로 다시 알리지 않는다.
    pub later: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HiddenApp {
    pub app: String,
    pub name: String,
}

impl Settings {
    /// 숨긴 앱인지. 확장 프로그램이 알려 준 탭과 Windows가 알려 준 재생은 앱 ID가 달라 이름도 본다. (화면의 isHidden과 같다)
    pub fn hides(&self, app: &str, name: Option<&str>) -> bool {
        self.hidden.iter().any(|h| h.app == app || Some(h.name.as_str()) == name)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: "C".into(), place: "tray".into(), nudge: 0, desk_pos: None, widget_pos: None, show_idle: true, log: false, lang: "auto".into(), hidden: vec![], updates: true, later: String::new() }
    }
}

#[derive(Default)]
pub struct Shared {
    /// 패널 창에서 실제로 눌리는 영역들 (CSS px, 창 기준)
    pub rects: Mutex<Vec<[f64; 4]>>,
    pub settings: Mutex<Settings>,
    loaded: std::sync::OnceLock<()>,
    pub link: link::Link,
    pub sleep: sleep::Sleep,
    pub screen: Screen,
    #[cfg(windows)]
    pub updates: update::Updates,
    #[cfg(windows)]
    pub media_tx: Mutex<Option<std::sync::mpsc::Sender<media::Cmd>>>,
}

/// 상태창 화면이 소식을 들을 준비가 됐는지. 앱 아이콘과 앨범 그림은 한 번만 보내므로, 그 전에 보내면 다시 오지 않는다.
#[derive(Default)]
pub struct Screen(Mutex<bool>, std::sync::Condvar);

impl Screen {
    fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }

    pub fn ready(&self) -> bool {
        *self.0.lock().unwrap()
    }

    /// 준비될 때까지 기다린다. 화면이 끝내 알리지 않아도 most가 지나면 돌아온다.
    pub fn wait(&self, most: Duration) {
        drop(self.1.wait_timeout_while(self.0.lock().unwrap(), most, |ready| !*ready));
    }
}

fn settings_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}
fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .map(|p| {
            #[cfg(windows)]
            old::bring_settings(&p, &old::ids());
            read_settings(&p)
        })
        .unwrap_or_default()
}
fn save_settings(app: &AppHandle, s: &Settings) {
    if let Some(p) = settings_path(app) {
        write_settings(&p, s);
    }
}

fn read_settings(path: &std::path::Path) -> Settings {
    std::fs::read_to_string(path).map(|text| parse_settings(&text)).unwrap_or_default()
}
/// 못 읽는 값은 그 값만 기본값으로 둔다. 하나가 잘못됐다고 놓아 둔 자리까지 잊지 않게.
fn parse_settings(text: &str) -> Settings {
    use serde_json::{Value, from_value, json};
    let mut s = Settings::default();
    // 메모장은 파일 맨 앞에 보이지 않는 표시(BOM)를 붙여 저장하기도 한다
    if let Ok(Value::Object(saved)) = serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        let mut good = json!({});
        for (key, value) in saved {
            let old = good.clone();
            good[key] = value;
            if from_value::<Settings>(good.clone()).is_err() {
                good = old;
            }
        }
        s = from_value(good).unwrap_or_default();
    }
    if !["A", "B", "C"].contains(&s.mode.as_str()) {
        s.mode = Settings::default().mode;
    }
    if !["tray", "desk", "widget"].contains(&s.place.as_str()) {
        s.place = Settings::default().place;
    }
    if !["auto", "ko", "en"].contains(&s.lang.as_str()) {
        s.lang = Settings::default().lang;
    }
    s.nudge = s.nudge.clamp(-MAX_NUDGE, MAX_NUDGE);
    s
}
fn write_settings(path: &std::path::Path, s: &Settings) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // 쓰는 도중에 PC가 꺼져도 설정이 사라지지 않게, 옆에 다 쓴 뒤 바꿔 끼운다
    let new = path.with_extension("json.new");
    if std::fs::write(&new, serde_json::to_string_pretty(s).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&new, path);
    }
}

/// 저장된 설정을 한 번만 읽어 둔다. 창이 setup보다 먼저 만들어져, 화면이 설정을 먼저 물어볼 수 있다.
/// 그때 기본값을 주면 바탕화면에 둔 상태창이 작업 표시줄에 있는 줄 알고 클릭과 끌기를 버린다.
fn loaded_settings(app: &AppHandle) -> Settings {
    let shared = app.state::<Shared>();
    shared.loaded.get_or_init(|| {
        let s = load_settings(app);
        log::enable(s.log);
        lang::choose(&s.lang);
        *shared.settings.lock().unwrap() = s;
    });
    shared.settings.lock().unwrap().clone()
}

/// 설정을 바꾸고 저장한 뒤 바뀐 설정을 돌려준다
pub fn update_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Settings {
    let shared = app.state::<Shared>();
    let mut s = shared.settings.lock().unwrap();
    change(&mut s);
    save_settings(app, &s);
    s.clone()
}

/// 화면에 보내는 설정. ui는 실제로 쓸 언어, taskbar는 작업 표시줄이 밝은지 어두운지("light", "dark").
fn for_screen(s: &Settings) -> serde_json::Value {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    v["ui"] = lang::now().into();
    #[cfg(windows)]
    {
        v["taskbar"] = theme::Theme::default().taskbar().into();
    }
    v
}

/// 이름을 붙인 스레드. 어느 일이 CPU를 쓰는지 디버거나 측정 도구에서 바로 보인다.
pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(work);
}

/* ---------- 화면에서 부르는 명령 ---------- */

#[tauri::command]
fn set_hit_rects(state: State<Shared>, rects: Vec<[f64; 4]>) {
    *state.rects.lock().unwrap() = rects;
}

#[tauri::command]
fn get_settings(app: AppHandle) -> serde_json::Value {
    for_screen(&loaded_settings(&app))
}

#[tauri::command]
fn screen_ready(app: AppHandle, state: State<Shared>) {
    state.screen.open();
    // 다시 켜지며 이어받은 잠들기 타이머
    tell_sleep(&app);
}

/// [작업 표시줄 안에서 상태창의 자리(붙어 있지 않으면 null), 화면에 보이는지]
#[tauri::command]
fn pill_at() -> serde_json::Value {
    #[cfg(windows)]
    return serde_json::to_value(desk::pill_at()).unwrap_or_default();
    #[cfg(not(windows))]
    serde_json::Value::Null
}

/// 패널 창을 상태창 바로 위(자리가 없으면 아래)에 띄우거나 숨긴다. view: "panel" 자세히 보기 | "list" 목록, need: 내용 높이,
/// opened: 숨길 때, 몇 번째로 연 것을 숨기려는지 (그 뒤에 다시 열렸으면 숨기지 않는다)
#[tauri::command]
fn panel_show(app: AppHandle, open: bool, view: Option<String>, need: Option<f64>, opened: Option<u32>) {
    #[cfg(windows)]
    if !open && opened.is_some_and(|n| n != desk::opens()) {
        return;
    }
    #[cfg(windows)]
    desk::panel_show(&app, open, view.as_deref().unwrap_or("panel"), need.unwrap_or(PANEL_H));
    #[cfg(not(windows))]
    let _ = (app, open, view, need, opened);
}

/// 바탕화면에서 상태창을 끌기 시작한다. x, y: 상태창 안에서 잡은 곳
#[tauri::command]
fn pill_drag(app: AppHandle, x: f64, y: f64) {
    #[cfg(windows)]
    desk::pill_drag(app, x, y);
    #[cfg(not(windows))]
    let _ = (app, x, y);
}

/// 이 앱의 카드를 숨긴다. 메뉴에서 다시 보이게 할 수 있다.
#[tauri::command]
fn hide_app(app: AppHandle, app_id: String, name: String) {
    let s = update_settings(&app, |s| hide(s, &app_id, &name));
    if let Err(e) = rebuild_menu(&app, &s) {
        log::log(&format!("menu: {e}"));
    }
    let _ = app.emit("settings", for_screen(&s));
}

fn hide(s: &mut Settings, app: &str, name: &str) {
    if !s.hides(app, Some(name)) {
        s.hidden.push(HiddenApp { app: app.into(), name: name.into() });
    }
}

/// 잠들기 타이머. minutes: 0이면 끈다.
#[tauri::command]
fn sleep_cmd(app: AppHandle, minutes: u32) {
    set_sleep(&app, minutes, Duration::from_secs(minutes as u64 * 60));
}

fn set_sleep(app: &AppHandle, minutes: u32, after: Duration) {
    app.state::<Shared>().sleep.set(minutes, after, Instant::now());
    sleep_changed(app);
}

/// 탐색기가 다시 켜져 앱도 스스로 다시 켤 때, 잠들기 타이머를 다음 앱에 넘긴다. 환경 변수는 다시 켜지는 앱에만 전해지고 남지 않는다.
const SLEEP_NOTE: &str = "GLANCE_TRAY_SLEEP";

fn clock_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[cfg(windows)]
pub fn keep_sleep(app: &AppHandle) {
    if let Some(note) = app.state::<Shared>().sleep.note(Instant::now(), clock_ms()) {
        // Windows의 환경 변수는 여러 스레드에서 바꿔도 안전하다
        unsafe { std::env::set_var(SLEEP_NOTE, note) };
    }
}

fn resume_sleep(app: &AppHandle) {
    let Ok(note) = std::env::var(SLEEP_NOTE) else { return };
    unsafe { std::env::remove_var(SLEEP_NOTE) };
    if let Some((minutes, left)) = sleep::Sleep::from_note(&note, clock_ms()) {
        app.state::<Shared>().sleep.set(minutes, left, Instant::now());
    }
}

/// 타이머가 켜지거나 꺼진 것을 메뉴와 화면에 알린다. 화면에는 남은 초(꺼졌으면 null)를 보낸다.
pub fn sleep_changed(app: &AppHandle) {
    sync_menu(app);
    tell_sleep(app);
}

fn tell_sleep(app: &AppHandle) {
    let left = app.state::<Shared>().sleep.left(Instant::now()).map(|(_, left)| left.as_secs_f64());
    let _ = app.emit("sleep", left);
}

/// 화면이 준비되면 상태창을 보인다 (보여줄 작업이 없을 때도 안내 문구를 띄운다)
#[tauri::command]
fn set_pill_visible(visible: bool) {
    #[cfg(windows)]
    desk::set_pill_visible(visible);
    #[cfg(not(windows))]
    let _ = visible;
}

/// action: "toggle" | "next" | "prev" | "seek"(value = 초)
#[tauri::command]
fn media_cmd(state: State<Shared>, id: Option<String>, action: String, value: Option<f64>) {
    #[cfg(windows)]
    if let Some(tx) = state.media_tx.lock().unwrap().as_ref() {
        let _ = tx.send(media::Cmd::Playback { id, action, value });
    }
    #[cfg(not(windows))]
    let _ = (state, id, action, value);
}

#[tauri::command]
fn volume_cmd(state: State<Shared>, id: String, app_id: String, level: Option<u8>, muted: Option<bool>, seq: u32) -> Result<(), ()> {
    #[cfg(windows)]
    {
        let tx = state.media_tx.lock().unwrap();
        tx.as_ref().ok_or(())?.send(media::Cmd::Volume { id, app_id, level, muted, seq }).map_err(|_| ())
    }
    #[cfg(not(windows))]
    {
        let _ = (state, id, app_id, level, muted, seq);
        Err(())
    }
}

/// 받은 사이트 아이콘이 깨졌거나 비었을 때, 브라우저가 저장해 둔 같은 사이트의 아이콘들을 알맞은 순서로 돌려준다
#[tauri::command]
async fn site_icons(state: State<'_, Shared>, id: String, app_id: String, site: String) -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        let link = state.link.clone();
        tauri::async_runtime::spawn_blocking(move || {
            audio::com_ready();
            // 확장이 알려 준 탭이면 그 페이지의 아이콘부터 본다
            let url = media::tab_of(&id)
                .and_then(|(key, tab)| link.browsers().into_iter().find(|b| b.key == key)?.tabs.into_iter().find(|t| t.id == tab))
                .map_or(format!("https://{site}/"), |t| t.url);
            siteicon::saved_icons(&audio::Source::resolve(&app_id), &url)
        }).await.map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (state, id, app_id, site);
        Ok(vec![])
    }
}

/// 카드의 탭이나 창 하나를 정상적으로 닫는다. 돌려주는 값: "done" 닫음 | "missing" 못 찾음
/// 프로그램: "unknown" 어느 창인지 모름 | "confirm" 창이 아직 열려 있음 | "playing" 창은 닫혔는데 재생이 계속됨 | "nowindow" 창이 없음
/// 탭: "hidden" 탭 목록이 접혀 있음(wait_open으로 다시 부르면 펼칠 때까지 기다렸다 닫는다) | "essential"·"away" 닫을 수 없는 탭 | "unsure" 어느 탭인지 확실하지 않음
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn close_cmd(
    state: State<'_, Shared>, id: String, app_id: String, title: String, artist: String, playing: bool, wait_open: bool,
) -> Result<String, String> {
    #[cfg(windows)]
    {
        let link = state.link.clone();
        tauri::async_runtime::spawn_blocking(move || {
            audio::com_ready();
            let result = if media::tab_of(&id).is_some() {
                if media::send_tab(&link, &id, "close", serde_json::Value::Null) { quit::DONE } else { quit::MISSING }
            } else {
                let source = audio::Source::resolve(&app_id);
                if source.browser && !source.web { closetab::close(&source, &title, &artist, playing, wait_open) } else { quit::program(&source, &title, &artist, playing) }
            };
            log::log(&format!("close {}: {result}", log::app_name(&app_id)));
            result.to_string()
        }).await.map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (state, id, app_id, title, artist, playing, wait_open);
        Err("Windows에서만 사용할 수 있어요".into())
    }
}

/// 탐색기 복사 창 제어. 호출 결과를 돌려줘서 실패 시 화면을 즉시 복구한다.
#[tauri::command]
async fn copy_cmd(win: i64, token: String, action: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let result = taskprog::copy_cmd(win, &token, &action);
            if let Err(e) = &result {
                log::log(&format!("copy_cmd {action} 실패: {e}"));
            }
            result
        }).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (win, token, action);
        Err("Windows에서만 사용할 수 있어요".into())
    }
}

/* ---------- 알림 영역 메뉴 ---------- */

struct MenuItems {
    /// 알림 영역 아이콘에 끼워 둔 메뉴. 상태창에서 열 때도 이것을 띄운다.
    menu: Menu<tauri::Wry>,
    mode: Vec<(String, CheckMenuItem<tauri::Wry>)>,
    place: Vec<(String, CheckMenuItem<tauri::Wry>)>,
    lang: Vec<(String, CheckMenuItem<tauri::Wry>)>,
    sleep: Vec<(String, CheckMenuItem<tauri::Wry>)>,
    sleep_menu: Submenu<tauri::Wry>,
    autostart: CheckMenuItem<tauri::Wry>,
    show_idle: CheckMenuItem<tauri::Wry>,
    log: CheckMenuItem<tauri::Wry>,
    updates: CheckMenuItem<tauri::Wry>,
}

fn autostart_on() -> bool {
    #[cfg(windows)]
    return autostart::Startup::default().enabled();
    #[cfg(not(windows))]
    false
}

/// 메뉴를 열기 전에, 메뉴 밖에서 달라지는 것을 맞춘다: 타이머의 남은 시간, 작업 관리자에서도 바꿀 수 있는 자동 시작.
/// 창을 만든 스레드에서만 부른다.
fn sync_menu(app: &AppHandle) {
    if let Some(items) = app.try_state::<Mutex<MenuItems>>() {
        let items = items.lock().unwrap();
        let _ = items.autostart.set_checked(autostart_on());
        let (minutes, title) = sleep_title(app);
        let _ = items.sleep_menu.set_text(title);
        for (v, item) in &items.sleep {
            let _ = item.set_checked(*v == minutes);
        }
    }
}

/// 상태창이나 목록에서 설정 메뉴를 연다. 알림 영역 아이콘의 메뉴와 같은 것이 마우스 자리에 뜬다.
#[tauri::command]
fn show_menu() {
    #[cfg(windows)]
    desk::ask_menu();
}

/// 지금의 메뉴와, 메뉴에서 고른 것을 받는 창(알림 영역 아이콘의 창). 창을 만든 스레드에서만 부른다.
#[cfg(windows)]
fn menu_now(app: &AppHandle) -> Option<(isize, isize)> {
    use tauri::menu::ContextMenu;
    sync_menu(app);
    let menu = app.try_state::<Mutex<MenuItems>>()?.lock().unwrap().menu.clone();
    let owner = app.tray_by_id("main")?.with_inner_tray_icon(|t| t.window_handle() as isize).ok()?;
    Some((menu.hpopupmenu().ok()?, owner))
}

/// (고른 값, 메뉴 제목)
fn sleep_title(app: &AppHandle) -> (String, String) {
    match app.state::<Shared>().sleep.left(Instant::now()) {
        Some((minutes, left)) => (minutes.to_string(), tr("menu.sleep-left").replace("{n}", &left.as_secs().div_ceil(60).max(1).to_string())),
        None => ("0".into(), tr("menu.sleep").into()),
    }
}

type TrayMenu = (Menu<tauri::Wry>, MenuItems);

fn build_menu(app: &AppHandle, s: &Settings) -> tauri::Result<TrayMenu> {
    let check = |id: &str, text: &str, on: bool| CheckMenuItem::with_id(app, id, text, true, on, None::<&str>);
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    // 하나만 고르는 묶음. 항목 이름은 "묶음:값"이다.
    let choices = |group: &str, now: &str, all: &[(&str, &str)]| -> tauri::Result<Vec<(String, CheckMenuItem<tauri::Wry>)>> {
        all.iter().map(|&(v, text)| Ok((v.to_string(), check(&format!("{group}:{v}"), text, v == now)?))).collect()
    };

    let mode = choices("mode", &s.mode, &[("A", tr("menu.mode-a")), ("B", tr("menu.mode-b")), ("C", tr("menu.mode-c"))])?;
    let mode_menu = Submenu::with_items(app, tr("menu.mode"), true, &[&mode[0].1, &mode[1].1, &mode[2].1])?;

    let place = choices("place", &s.place, &[("tray", tr("menu.place-tray")), ("desk", tr("menu.place-desk")), ("widget", tr("menu.place-widget"))])?;
    let place_menu = Submenu::with_items(app, tr("menu.place"), true, &[
        &place[0].1, &place[1].1, &place[2].1, &PredefinedMenuItem::separator(app)?,
        &item("nudge:-8", tr("menu.left"))?, &item("nudge:8", tr("menu.right"))?, &item("nudge:0", tr("menu.reset"))?,
    ])?;

    let lang = choices("lang", &s.lang, &[("auto", tr("menu.language-auto")), ("ko", tr("menu.language-ko")), ("en", tr("menu.language-en"))])?;
    let lang_menu = Submenu::with_items(app, tr("menu.language"), true, &[&lang[0].1, &lang[1].1, &lang[2].1])?;

    let (minutes, title) = sleep_title(app);
    let sleep = choices("sleep", &minutes, &[
        ("0", tr("menu.sleep-off")), ("15", tr("menu.sleep-15")), ("30", tr("menu.sleep-30")), ("60", tr("menu.sleep-60")), ("120", tr("menu.sleep-120")),
    ])?;
    let sleep_menu = Submenu::with_items(app, title, true, &[&sleep[0].1, &sleep[1].1, &sleep[2].1, &sleep[3].1, &sleep[4].1])?;

    let autostart = check("autostart", tr("menu.autostart"), autostart_on())?;
    let show_idle = check("show-idle", tr("menu.show-idle"), s.show_idle)?;
    let log = check("log", tr("menu.log"), s.log)?;
    let updates = check("updates", tr("menu.updates"), s.updates)?;
    // 숨긴 앱이 있을 때만 나온다
    let hidden = Submenu::new(app, tr("menu.hidden"), true)?;
    for h in &s.hidden {
        hidden.append(&item(&format!("show-app:{}", h.app), &tr("menu.show-app").replace("{app}", &menu_name(&h.name)))?)?;
    }
    if s.hidden.len() > 1 {
        hidden.append_items(&[&PredefinedMenuItem::separator(app)?, &item("show-all", tr("menu.show-all"))?])?;
    }
    let menu = Menu::with_items(app, &[
        &mode_menu, &place_menu, &sleep_menu, &show_idle, &autostart, &item("extension", tr("menu.extension"))?, &lang_menu, &updates, &log,
        &PredefinedMenuItem::separator(app)?, &item("about", tr("menu.about"))?, &item("quit", tr("menu.quit"))?,
    ])?;
    if !s.hidden.is_empty() {
        menu.insert(&hidden, 4)?;
    }
    // 새 버전이 있으면 맨 위에 나온다
    #[cfg(windows)]
    if let Some(version) = app.state::<Shared>().updates.version() {
        menu.insert_items(&[&item("update", &update::menu_text(&version))?, &PredefinedMenuItem::separator(app)?], 0)?;
    }
    Ok((menu.clone(), MenuItems { menu, mode, place, lang, sleep, sleep_menu, autostart, show_idle, log, updates }))
}

/// 메뉴 글자에서 &는 다음 글자에 밑줄을 긋는 표시라, 이름에 든 것은 두 번 쓴다
fn menu_name(name: &str) -> String {
    name.replace('&', "&&")
}

fn build_tray(app: &AppHandle, s: &Settings) -> tauri::Result<MenuItems> {
    let (menu, items) = build_menu(app, s)?;
    let mut builder = TrayIconBuilder::with_id("main").menu(&menu).tooltip(APP_NAME)
        .on_tray_icon_event(|tray, event| if let TrayIconEvent::Enter { .. } | TrayIconEvent::Click { .. } = event { sync_menu(tray.app_handle()) });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    name_windows(app);
    Ok(items)
}

/// 로그인 직후처럼 탐색기가 바쁘면 Windows가 알림 영역 아이콘을 받지 않고, 다시 넣어 주지도 않는다.
/// 그러면 메뉴를 열 수 없으므로, 처음 몇 분 동안 아이콘이 있는지 보고 없으면 다시 넣는다.
#[cfg(windows)]
fn keep_tray(app: AppHandle) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{RegisterWindowMessageW, SendMessageW};
    spawn("tray", move || {
        for wait in [3, 5, 10, 20, 40, 80, 160] {
            std::thread::sleep(Duration::from_secs(wait));
            let Some(tray) = app.tray_by_id("main") else { return };
            // 없는 아이콘은 바꿀 수 없다고 한다
            if tray.set_tooltip(Some(APP_NAME)).is_err() {
                log::log("tray: 아이콘을 다시 넣음");
                // 작업 표시줄이 새로 생겼다고 아이콘의 창에만 알리면 tray-icon이 아이콘을 다시 넣는다
                let _ = tray.with_inner_tray_icon(|t| unsafe {
                    SendMessageW(HWND(t.window_handle().cast()), RegisterWindowMessageW(windows::core::w!("TaskbarCreated")), Some(WPARAM(0)), Some(LPARAM(0)));
                });
            }
        }
    });
}

/// 상태창과 패널의 창 제목은 화면에 보이지 않고, 화면 읽기 프로그램이 읽는다
fn name_windows(app: &AppHandle) {
    for (label, title) in [("pill", APP_NAME.into()), ("panel", format!("{APP_NAME} - {}", tr("panel"))), (about::LABEL, about::title()), (connect::LABEL, connect::title())] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.set_title(&title);
        }
    }
}

/// 언어가 바뀌거나 숨긴 앱이 달라지면 메뉴를 새로 만들어 끼운다. 화면은 설정을 받아 스스로 바뀐다.
fn rebuild_menu(app: &AppHandle, s: &Settings) -> tauri::Result<()> {
    lang::choose(&s.lang);
    name_windows(app);
    let (menu, items) = build_menu(app, s)?;
    if let Some(tray) = app.tray_by_id("main") {
        tray.set_menu(Some(menu))?;
    }
    if let Some(old) = app.try_state::<Mutex<MenuItems>>() {
        *old.lock().unwrap() = items;
    }
    Ok(())
}

const MAX_NUDGE: i32 = 400;

/// 좌우 미세 조정. 0이면 원래 자리로: 바탕화면에서는 오른쪽 아래.
fn nudge(s: &mut Settings, by: i32) {
    #[cfg(windows)]
    if s.place != "tray" {
        let pos = if s.place == "widget" { &mut s.widget_pos } else { &mut s.desk_pos };
        *pos = (by != 0).then(|| desk::nudged(*pos, by));
        return;
    }
    s.nudge = if by == 0 { 0 } else { (s.nudge + by).clamp(-MAX_NUDGE, MAX_NUDGE) };
}

/// 메뉴 항목이 바꾸는 설정. 설정이 아닌 항목이면 None.
fn setting_of(id: &str) -> Option<Box<dyn FnOnce(&mut Settings)>> {
    Some(if let Some(v) = id.strip_prefix("mode:") {
        let v = v.to_string();
        Box::new(|s| s.mode = v)
    } else if let Some(v) = id.strip_prefix("place:") {
        let v = v.to_string();
        Box::new(|s| s.place = v)
    } else if let Some(v) = id.strip_prefix("lang:") {
        let v = v.to_string();
        Box::new(|s| s.lang = v)
    } else if let Some(v) = id.strip_prefix("nudge:") {
        let d: i32 = v.parse().unwrap_or(0);
        Box::new(move |s| nudge(s, d))
    } else if let Some(v) = id.strip_prefix("show-app:") {
        let v = v.to_string();
        Box::new(move |s| s.hidden.retain(|h| h.app != v))
    } else if id == "show-all" {
        Box::new(|s| s.hidden.clear())
    } else if id == "show-idle" {
        Box::new(|s| s.show_idle = !s.show_idle)
    } else if id == "log" {
        Box::new(|s| s.log = !s.log)
    } else if id == "updates" {
        Box::new(|s| s.updates = !s.updates)
    } else {
        return None;
    })
}

fn on_menu(app: &AppHandle, id: &str) {
    if id == "quit" {
        app.exit(0);
        return;
    }
    if id == "autostart" {
        #[cfg(windows)]
        if let Ok(exe) = std::env::current_exe() {
            autostart::Startup::default().set(!autostart_on(), &exe);
        }
        sync_menu(app);
        return;
    }
    if let Some(minutes) = id.strip_prefix("sleep:") {
        sleep_cmd(app.clone(), minutes.parse().unwrap_or(0));
        return;
    }
    if id == "extension" {
        connect::open(app);
        return;
    }
    if id == "about" {
        about::open(app);
        return;
    }
    #[cfg(windows)]
    if id == "update" {
        update::install(app);
        return;
    }
    let Some(change) = setting_of(id) else { return };
    let s = update_settings(app, change);
    #[cfg(windows)]
    if id == "updates" {
        app.state::<Shared>().updates.switched(s.updates);
        update::changed(app);
    }
    log::enable(s.log);
    if ["lang:", "show-app:", "show-all"].iter().any(|p| id.starts_with(p)) {
        if let Err(e) = rebuild_menu(app, &s) {
            log::log(&format!("menu: {e}"));
        }
    }
    if let Some(items) = app.try_state::<Mutex<MenuItems>>() {
        let items = items.lock().unwrap();
        // 같은 묶음에서는 체크 표시를 하나만 남긴다
        for (group, now) in [(&items.mode, &s.mode), (&items.place, &s.place), (&items.lang, &s.lang)] {
            for (v, item) in group {
                let _ = item.set_checked(v == now);
            }
        }
        let _ = items.show_idle.set_checked(s.show_idle);
        let _ = items.log.set_checked(s.log);
        let _ = items.updates.set_checked(s.updates);
    }
    let _ = app.emit("settings", for_screen(&s));
    #[cfg(windows)]
    desk::request_relayout();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if link::launched_by_browser() {
        return link::host();
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(old::SETUP) {
        return old::setup();
    }
    // 브라우저가 띄운 중계는 위에서 끝난다. link.json을 새로 쓰기 전에 확인해야 켜져 있는 앱의 연결이 끊기지 않는다.
    #[cfg(windows)]
    if !single::hold() { return }
    log::watch_panics();
    let link = link::Link::start();
    crate::spawn("register", || { link::install(); });
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        let startup = autostart::Startup::default();
        old::take_over_autostart(&startup, &exe);
        startup.repair(&exe);
    }
    tauri::Builder::default()
        .manage(Shared { link, ..Default::default() })
        .invoke_handler(tauri::generate_handler![set_hit_rects, get_settings, screen_ready, show_menu, media_cmd, volume_cmd, site_icons, close_cmd, panel_show, pill_at, pill_drag, hide_app, sleep_cmd, set_pill_visible, copy_cmd, about::about, about::open_page, about::open_sponsor, update::update_cmd, connect::connect_list, connect::connect_icon, connect::connect_open])
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = loaded_settings(&handle);
            resume_sleep(&handle);
            let items = build_tray(&handle, &settings)?;
            app.manage(Mutex::new(items));
            #[cfg(windows)]
            keep_tray(handle.clone());

            #[cfg(windows)]
            {
                let pill = app.get_webview_window("pill").expect("pill 창이 없음");
                let panel = app.get_webview_window("panel").expect("panel 창이 없음");
                desk::start(handle.clone(), &pill, &panel)?;
                let tx = media::start(handle.clone(), app.state::<Shared>().link.clone());
                taskprog::start(handle.clone());
                update::start(handle.clone());
                let to = handle.clone();
                crate::spawn("theme", move || {
                    let _ = theme::Theme::default().watch(|| {
                        let _ = to.emit("settings", for_screen(&loaded_settings(&to)));
                    });
                });
                *app.state::<Shared>().media_tx.lock().unwrap() = Some(tx);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("상태창 앱을 실행하지 못했습니다")
        .run(|app, event| if let tauri::RunEvent::Exit = event { app.state::<Shared>().link.leave() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_waits_for_the_screen() {
        let screen = std::sync::Arc::new(Screen::default());
        let start = Instant::now();
        screen.wait(Duration::from_millis(50));
        assert!(!screen.ready() && start.elapsed() >= Duration::from_millis(50), "알리지 않아도 영영 기다리지는 않는다");
        let page = screen.clone();
        let opened = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            page.open();
        });
        screen.wait(Duration::from_secs(20));
        assert!(screen.ready() && start.elapsed() < Duration::from_secs(10));
        opened.join().unwrap();
        screen.wait(Duration::from_secs(20));
    }

    #[test]
    fn settings_from_older_versions_still_load() {
        let s: Settings = serde_json::from_str(r#"{ "mode": "B", "place": "desk", "nudge": 16 }"#).unwrap();
        assert_eq!((s.mode.as_str(), s.place.as_str(), s.nudge, s.desk_pos), ("B", "desk", 16, None));
    }

    /// 설정 파일을 읽은 결과
    fn read(text: &[u8]) -> Settings {
        let dir = std::env::temp_dir().join(format!("tsb-settings-{}-{:?}", std::process::id(), std::thread::current().id()));
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, text).unwrap();
        let s = read_settings(&path);
        std::fs::remove_dir_all(&dir).unwrap();
        s
    }

    #[test]
    fn new_options_have_safe_defaults() {
        let s = read(br#"{ "mode": "B", "place": "desk", "nudge": 16 }"#);
        assert!(s.show_idle && !s.log && s.lang == "auto" && s.updates && s.later.is_empty());
        assert_eq!(read_settings(std::path::Path::new("Z:/없는/settings.json")).mode, "C");
        for broken in [&b""[..], b"{", b"null", b"[1]", b"\"x\"", &[0; 200], &[0xff, 0xfe, 0x7b]] {
            assert_eq!((read(broken).mode.as_str(), read(broken).place.as_str()), ("C", "tray"));
        }
    }

    #[test]
    fn settings_saved_with_notepad_still_load() {
        assert_eq!(read("\u{feff}{ \"mode\": \"B\" }".as_bytes()).mode, "B");
    }

    #[test]
    fn one_bad_value_does_not_reset_the_others() {
        let s = read(br#"{ "mode": "B", "place": 5, "nudge": "x", "desk_pos": [10, 20], "widget_pos": [1], "show_idle": "no", "later": {} }"#);
        assert_eq!((s.mode.as_str(), s.place.as_str(), s.nudge, s.desk_pos, s.widget_pos, s.show_idle), ("B", "tray", 0, Some([10, 20]), None, true));
        // 모르는 값과 지나친 값은 화면 밖으로 보내거나 메뉴의 체크를 없앤다
        let s = read(br#"{ "mode": "Z", "place": "moon", "nudge": 99999, "lang": "xx" }"#);
        assert_eq!((s.mode.as_str(), s.place.as_str(), s.nudge, s.lang.as_str()), ("C", "tray", 400, "auto"));
    }

    #[test]
    fn saving_never_leaves_half_a_file() {
        let dir = std::env::temp_dir().join(format!("tsb-save-{}", std::process::id()));
        let path = dir.join("new").join("settings.json");
        write_settings(&path, &Settings { mode: "A".into(), ..Default::default() });
        // 읽는 중인 프로그램이 있어도 옛 내용이나 새 내용 중 하나만 보인다: 파일을 고쳐 쓰지 않고 통째로 바꾼다
        let mut open = std::fs::File::open(&path).unwrap();
        write_settings(&path, &Settings { mode: "B".into(), ..Default::default() });
        let mut old = String::new();
        std::io::Read::read_to_string(&mut open, &mut old).unwrap();
        assert!(old.contains("\"A\""), "{old}");
        assert_eq!(read_settings(&path).mode, "B");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn menu_switches_one_option_at_a_time() {
        let mut s = Settings::default();
        for (id, want) in [("show-idle", (false, false)), ("log", (false, true)), ("show-idle", (true, true)), ("log", (true, false))] {
            setting_of(id).unwrap()(&mut s);
            assert_eq!((s.show_idle, s.log), want);
        }
        setting_of("mode:A").unwrap()(&mut s);
        setting_of("place:widget").unwrap()(&mut s);
        setting_of("lang:en").unwrap()(&mut s);
        assert_eq!((s.mode.as_str(), s.place.as_str(), s.lang.as_str()), ("A", "widget", "en"));
        setting_of("updates").unwrap()(&mut s);
        assert!(!s.updates);
        assert!(setting_of("about").is_none() && setting_of("quit").is_none() && setting_of("update").is_none());
    }

    #[test]
    fn hidden_apps_come_back_from_the_menu() {
        let mut s = Settings::default();
        hide(&mut s, "Spotify.exe", "Spotify");
        hide(&mut s, r"C:\Zen\zen.exe", "Zen");
        hide(&mut s, "Spotify.exe", "Spotify");
        assert_eq!(s.hidden.len(), 2, "두 번 눌러도 하나");
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.hidden, s.hidden);
        // 확장 프로그램이 알려 준 탭과 Windows가 알려 준 재생은 앱 ID가 달라 이름으로도 알아본다
        assert!(s.hides("F0DC", Some("Zen")) && s.hides("Spotify.exe", None) && !s.hides("F0DC", None) && !s.hides("Other", Some("Other")));
        setting_of(r"show-app:C:\Zen\zen.exe").unwrap()(&mut s);
        assert_eq!(s.hidden.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["Spotify"]);
        setting_of("show-all").unwrap()(&mut s);
        assert!(s.hidden.is_empty());
        // 메뉴에서 &는 다음 글자에 밑줄을 긋는 표시라 두 번 써야 보인다
        assert_eq!(menu_name("Tom & Jerry"), "Tom && Jerry");
    }

    #[test]
    fn broken_hidden_list_is_ignored() {
        let s = read(r#"{ "mode": "B", "hidden": [{ "app": 5 }], "log": true }"#.as_bytes());
        assert!(s.hidden.is_empty() && s.mode == "B" && s.log);
    }

    #[test]
    fn dropped_place_survives_a_restart() {
        let s = Settings { desk_pos: Some([-1080, 300]), ..Default::default() };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.desk_pos, Some([-1080, 300]));
    }

    #[test]
    fn tray_adjustment_does_not_touch_the_desktop_place() {
        let mut s = Settings { desk_pos: Some([100, 100]), ..Default::default() };
        nudge(&mut s, 8);
        nudge(&mut s, 8);
        assert_eq!((s.nudge, s.desk_pos), (16, Some([100, 100])));
        nudge(&mut s, 0);
        assert_eq!((s.nudge, s.desk_pos), (0, Some([100, 100])));
    }

    #[cfg(windows)]
    #[test]
    fn desktop_adjustment_moves_from_the_saved_place() {
        let mut s = Settings { place: "desk".into(), nudge: 24, desk_pos: Some([200, 200]), ..Default::default() };
        nudge(&mut s, 8);
        let [x, y] = s.desk_pos.unwrap();
        assert!(x > 200 && x <= 200 + 8 * 4 && y == 200, "{x} {y}");
        assert_eq!(s.nudge, 24);
        // 원래 자리로: 오른쪽 아래로 되돌린다
        nudge(&mut s, 0);
        assert_eq!((s.desk_pos, s.nudge), (None, 24));
        s.desk_pos = Some([250, 250]);
        s.place = "widget".into();
        nudge(&mut s, -8);
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.widget_pos.is_some());
        nudge(&mut s, 0);
        assert_eq!((s.widget_pos, s.desk_pos), (None, Some([250, 250])));
    }
}
