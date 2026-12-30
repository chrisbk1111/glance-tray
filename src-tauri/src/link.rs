//! 브라우저 확장 프로그램(extension 폴더)과 상태창 앱 사이의 연결.
//!
//! 브라우저는 확장이 부탁하면 정해 둔 프로그램을 띄워 표준 입출력으로만 이야기하게 해 준다(네이티브 메시징).
//! 그 프로그램도 이 exe다. 브라우저가 띄운 쪽(host)은 창 없이 이미 켜져 있는 앱에 말을 옮기기만 한다.
//!
//!   확장 ⇄ (표준 입출력) ⇄ host ⇄ (127.0.0.1) ⇄ 앱
//!
//! 앱은 이 PC 안에서만 열리는 임의의 포트를 쓰고, 포트와 암호를 사용자 폴더의 link.json에 적어 둔다.
//! 암호를 모르는 다른 프로그램이나 웹 페이지의 연결은 바로 끊는다.
//! 거꾸로 host도 앱의 답(link.json의 answer)을 받은 뒤에만 말을 옮긴다. 앱이 꺼진 뒤 그 포트를 우연히 다른 프로그램이 쓰고 있을 수 있다.
//! 메시지는 브라우저 규격 그대로 "길이(4바이트) + JSON"이다.

use crate::{APP_ID, SOFTWARE, old};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 폴더로 불러온 확장의 Chrome·Edge용 id. extension/manifest.json의 key로 정해진다. 스토어가 정한 id는 stores.json에 적는다.
const FOLDER_ID: &str = "bogibcdjmjjblmoaplpfjdlkgfcjfdog";
/// extension/manifest.json에서 온다(build.rs)
const GECKO_ID: &str = env!("GECKO_ID");
const MAX_FRAME: usize = 8 * 1024 * 1024;
/// 암호를 확인하기 전에 받는 인사의 크기
const MAX_HELLO: usize = 4096;

fn dir() -> Option<PathBuf> {
    dir_of(APP_ID)
}

fn dir_of(id: &str) -> Option<PathBuf> {
    Some(local()?.join(id))
}

/// 앱마다 자기 ID로 폴더를 만드는 곳
pub fn local() -> Option<PathBuf> {
    if cfg!(test) {
        // 켜져 있는 앱이나 나란히 도는 다른 시험의 link.json을 덮어쓰지 않게
        return Some(std::env::temp_dir().join("taskbar-status-test").join(format!("{:?}", std::thread::current().id())));
    }
    std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "XDG_RUNTIME_DIR" }).map(PathBuf::from)
}

fn read_frame(from: &mut impl Read, max: usize) -> Option<Vec<u8>> {
    let mut n = [0u8; 4];
    from.read_exact(&mut n).ok()?;
    let n = u32::from_le_bytes(n) as usize;
    if n > max {
        return None;
    }
    let mut body = vec![0; n];
    from.read_exact(&mut body).ok()?;
    Some(body)
}

fn write_frame(to: &mut impl Write, body: &[u8]) -> std::io::Result<()> {
    let mut out = (body.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(body);
    to.write_all(&out)?;
    to.flush()
}

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/* ---------- 브라우저가 띄운 쪽 ---------- */

/// 브라우저가 확장과 이어 주려고 띄운 것인지. Chrome은 확장 주소를, Firefox는 등록 파일 경로와 확장 id를 넘긴다.
pub fn launched_by_browser() -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(2).collect();
    caller(&args).is_some()
}

/// 이 exe를 띄운 확장이 예전 id의 것인지. 확장이 띄운 것이 아니면 None
fn caller(args: &[String]) -> Option<bool> {
    if args.get(1).is_some_and(|a| old::is_old_gecko(a)) {
        return Some(true);
    }
    if args.first().is_some_and(|a| a.starts_with("chrome-extension://")) || args.get(1).is_some_and(|a| a == GECKO_ID) {
        return Some(false);
    }
    None
}

/// 확장이 연결을 끊을 때까지 말을 옮긴다. 앱이 꺼져 있으면 켜질 때까지 기다린다.
pub fn host() {
    let browser = browser().unwrap_or_default();
    let old = caller(&std::env::args().skip(1).take(2).collect::<Vec<_>>()).unwrap_or_default();
    let up: Arc<Mutex<Option<TcpStream>>> = Arc::default();
    let sender = up.clone();
    std::thread::spawn(move || {
        loop {
            if let Some(mut app) = dial(&browser, old) {
                *sender.lock().unwrap() = app.try_clone().ok();
                let _ = write_frame(&mut std::io::stdout(), br#"{"type":"hello"}"#);
                while let Some(body) = read_frame(&mut app, MAX_FRAME) {
                    if write_frame(&mut std::io::stdout(), &body).is_err() {
                        std::process::exit(0);
                    }
                }
                *sender.lock().unwrap() = None;
                // 확장이 줄여 둔 탭 음량을 되돌리게 한다
                let _ = write_frame(&mut std::io::stdout(), br#"{"type":"bye"}"#);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    let mut input = std::io::stdin().lock();
    while let Some(body) = read_frame(&mut input, MAX_FRAME) {
        if let Some(app) = up.lock().unwrap().as_mut() {
            let _ = write_frame(app, &body);
        }
    }
    std::process::exit(0);
}

#[derive(Serialize, Deserialize)]
struct Door {
    port: u16,
    /// 연결하는 쪽이 대는 암호
    token: String,
    /// 앱이 답으로 대는 암호. 0.2.0-beta.20까지의 앱은 적지 않는다.
    #[serde(default)]
    answer: String,
}

/// 앱이 답할 때까지 기다리는 시간
const PATIENCE: Duration = Duration::from_secs(3);

fn dial(browser: &str, old: bool) -> Option<TcpStream> {
    let door: Door = serde_json::from_slice(&std::fs::read(dir()?.join("link.json")).ok()?).ok()?;
    let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, door.port).into(), Duration::from_secs(1)).ok()?;
    let _ = s.set_nodelay(true);
    write_frame(&mut s, json!({ "token": door.token, "browser": browser, "old": old }).to_string().as_bytes()).ok()?;
    let _ = s.set_read_timeout(Some(PATIENCE));
    let answer: Value = serde_json::from_slice(&read_frame(&mut s, MAX_HELLO)?).ok()?;
    if door.answer.is_empty() || answer["answer"].as_str() != Some(&door.answer) {
        return None;
    }
    let _ = s.set_read_timeout(None);
    Some(s)
}

/// 이 프로세스를 띄운 브라우저
#[cfg(windows)]
fn browser() -> Option<String> {
    crate::audio::launcher()
}
#[cfg(not(windows))]
fn browser() -> Option<String> {
    Some("test-browser".into())
}

/* ---------- 앱 쪽 ---------- */

/// 확장이 알려 준, 소리 나는(또는 났던) 탭 하나
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Tab {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub muted: bool,
    pub level: u8,
    /// 마지막으로 소리가 난 시각 (ms)
    pub active: f64,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub rate: f64,
    /// position을 잰 시각 (ms)
    pub at: f64,
    pub can_toggle: bool,
    pub can_seek: bool,
    pub prev: bool,
    pub next: bool,
    /// 사이트가 알려 준 곡 제목 (없으면 빈 문자열)
    pub name: String,
    pub artist: String,
    /// 플레이어가 끼워 넣은 페이지에 있으면 그 페이지의 제목
    pub frame: String,
}

/// 유튜브 목록에서 썸네일에 마우스를 올리면 나오는 미리보기. Windows의 미디어 목록에서 알아보고 빼는 데만 쓴다.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Preview {
    pub title: String,
    pub duration: f64,
}

#[derive(Deserialize, Clone)]
struct Download {
    progress: Option<f64>,
}

struct Conn {
    browser: String,
    /// 이름을 바꾸기 전의 확장. Firefox 계열에서는 새 확장과 따로 깔려 둘 다 연결될 수 있다.
    old: bool,
    out: TcpStream,
    download: Option<Download>,
    tabs: Vec<Tab>,
    previews: Vec<Preview>,
    /// ("art" | "icon", 탭) → data URL
    pictures: HashMap<(String, i64), Arc<str>>,
}

impl Conn {
    /// 같은 브라우저에 새 확장도 연결되어 있어, 이 예전 확장의 탭을 또 보여 주면 겹치는지
    fn replaced(&self, all: &HashMap<u64, Conn>) -> bool {
        self.old && all.values().any(|c| !c.old && c.browser == self.browser)
    }
}

/// 확장이 연결된 브라우저(프로필) 하나. key는 연결마다 다르다.
pub struct Browser {
    pub key: u64,
    /// Microsoft Store 앱이면 앱 ID, 아니면 실행 파일 경로
    pub app: String,
    pub tabs: Vec<Tab>,
    pub previews: Vec<Preview>,
}

#[derive(Clone, Default)]
pub struct Link {
    conns: Arc<Mutex<HashMap<u64, Conn>>>,
    /// link.json에 적은 암호. 앱을 끌 때 내가 적은 것인지 본다.
    token: Arc<str>,
}

impl Link {
    pub fn start() -> Self {
        let (token, answer) = (token(), token());
        let link = Link { token: token.as_str().into(), ..Default::default() };
        let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else { return link };
        let Some(dir) = dir() else { return link };
        let door = listener.local_addr().ok().map(|a| Door { port: a.port(), token, answer: answer.clone() });
        let _ = std::fs::create_dir_all(&dir);
        if std::fs::write(dir.join("link.json"), json!(door).to_string()).is_err() {
            return link;
        }
        let shared = link.clone();
        crate::spawn("link", move || {
            for (key, s) in listener.incoming().enumerate() {
                if let Ok(s) = s {
                    let (shared, answer) = (shared.clone(), answer.clone());
                    crate::spawn("link-tab", move || shared.serve(key as u64, s, &answer));
                }
            }
        });
        link
    }

    /// 앱이 꺼진다. 받을 곳이 없어진 주소를 남겨 두지 않는다. 그사이 새로 켜진 앱이 적은 것이면 그대로 둔다.
    pub fn leave(&self) {
        let Some(file) = dir().map(|d| d.join("link.json")) else { return };
        let door = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Door>(&b).ok());
        if door.is_some_and(|d| *d.token == *self.token) {
            let _ = std::fs::remove_file(file);
        }
    }

    fn serve(&self, key: u64, mut s: TcpStream, answer: &str) {
        let _ = s.set_nodelay(true);
        let _ = s.set_read_timeout(Some(PATIENCE));
        let Some(hello) = read_frame(&mut s, MAX_HELLO).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
        if hello["token"].as_str() != Some(&*self.token) {
            return;
        }
        let _ = s.set_read_timeout(None);
        let Ok(mut out) = s.try_clone() else { return };
        let _ = out.set_write_timeout(Some(Duration::from_secs(1)));
        // 업데이트하기 전에 떠 있던 중계는 이 말을 확장에 그대로 옮긴다. 확장은 모르는 말이라 무시한다.
        if write_frame(&mut out, json!({ "type": "ready", "answer": answer }).to_string().as_bytes()).is_err() {
            return;
        }
        let browser = hello["browser"].as_str().unwrap_or_default().to_string();
        remember(&browser);
        self.conns.lock().unwrap().insert(key, Conn { browser, old: hello["old"] == true, out, download: None, tabs: vec![], previews: vec![], pictures: HashMap::new() });
        while let Some(body) = read_frame(&mut s, MAX_FRAME) {
            let Ok(mut msg) = serde_json::from_slice::<Value>(&body) else { continue };
            let mut conns = self.conns.lock().unwrap();
            let Some(c) = conns.get_mut(&key) else { break };
            match msg["type"].as_str() {
                Some("download") => {
                    c.download = serde_json::from_value(msg["active"].take()).unwrap_or_default();
                }
                Some("tabs") => {
                    c.tabs = tabs(msg["tabs"].take());
                    c.previews = previews(msg["previews"].take());
                    c.pictures.retain(|(_, id), _| c.tabs.iter().any(|t| t.id == *id));
                }
                Some(kind @ ("art" | "icon")) => {
                    let Some(id) = msg["id"].as_i64() else { continue };
                    let slot = (kind.to_string(), id);
                    match msg["data"].as_str().filter(|d| is_image(d)) {
                        Some(d) => c.pictures.insert(slot, d.into()),
                        None => c.pictures.remove(&slot),
                    };
                }
                _ => {}
            }
        }
        self.conns.lock().unwrap().remove(&key);
    }

    /// 지금 확장이 연결된 브라우저들의 이름
    pub fn connected(&self) -> Vec<String> {
        self.conns.lock().unwrap().values().filter_map(|c| Some(crate::browsers::identify(&c.browser)?.name)).collect()
    }

    /// 프로필마다 진행 중인 다운로드의 합계 하나. 크기를 모르면 진행률도 비운다.
    pub fn downloads(&self) -> Vec<(u64, String, Option<f64>)> {
        let mut active = Vec::new();
        let conns = self.conns.lock().unwrap();
        for (&key, conn) in conns.iter().filter(|(_, c)| !c.replaced(&conns)) {
            if let Some(download) = &conn.download {
                active.push((key, conn.browser.clone(), download.progress.map(|p| p.clamp(0.0, 1.0))));
            }
        }
        active.sort_by_key(|item| item.0);
        active
    }

    pub fn browsers(&self) -> Vec<Browser> {
        let conns = self.conns.lock().unwrap();
        let mut out: Vec<Browser> = conns
            .iter()
            .filter(|(_, c)| !c.replaced(&conns))
            .map(|(k, c)| Browser { key: *k, app: c.browser.clone(), tabs: c.tabs.clone(), previews: c.previews.clone() })
            .collect();
        out.sort_by_key(|b| b.key);
        out
    }

    /// kind: "art" 앨범 그림 | "icon" 사이트 아이콘
    pub fn picture(&self, kind: &str, key: u64, tab: i64) -> Option<Arc<str>> {
        self.conns.lock().unwrap().get(&key)?.pictures.get(&(kind.to_string(), tab)).cloned()
    }

    /// what: "volume"(0~100) | "mute" | "toggle" | "next" | "prev" | "seek"(초) | "close"
    pub fn send(&self, key: u64, tab: i64, what: &str, value: Value) -> bool {
        let mut conns = self.conns.lock().unwrap();
        let Some(c) = conns.get_mut(&key) else { return false };
        let Some(i) = c.tabs.iter().position(|t| t.id == tab) else { return false };
        if write_frame(&mut c.out, json!({ "tab": tab, "do": what, "value": value }).to_string().as_bytes()).is_err() {
            // 반쪽만 보냈을 수 있다. 이어서 보내면 뒤의 말까지 깨지므로 끊는다. 중계가 곧 다시 잇는다.
            // 이쪽에서 읽던 것은 Windows가 바로 깨워 주지 않아, 목록에서도 여기서 뺀다.
            let _ = c.out.shutdown(Shutdown::Both);
            conns.remove(&key);
            return false;
        }
        // 확장이 새 상태를 보내오기 전에도 화면이 옛 값으로 되돌아가지 않게 미리 반영한다
        let t = &mut c.tabs[i];
        match what {
            "volume" => t.level = value.as_f64().unwrap_or(100.0).clamp(0.0, 100.0) as u8,
            "mute" => t.muted = value.as_bool().unwrap_or(t.muted),
            "close" => {
                c.tabs.remove(i);
            }
            _ => {}
        }
        true
    }
}

/// 확장이 보낸 탭 목록. 값의 꼴이 맞지 않는 탭만 빼고 나머지는 살린다.
/// 0.1.11까지의 확장은 보내지 않는다
fn previews(list: Value) -> Vec<Preview> {
    let Value::Array(list) = list else { return vec![] };
    list.into_iter().take(50).filter_map(|p| serde_json::from_value(p).ok()).collect()
}

fn tabs(list: Value) -> Vec<Tab> {
    let Value::Array(list) = list else { return vec![] };
    list.into_iter().filter(|t| t["id"].is_i64()).filter_map(|t| serde_json::from_value(t).ok()).collect()
}

/// 보여 줄 만한 탭들. 멈춘 지 오래된 탭은 빼되, 가장 최근에 듣던 것 하나는 남긴다.
pub fn recent(tabs: &[Tab], now: f64) -> Vec<Tab> {
    const KEEP_MS: f64 = 10.0 * 60.0 * 1000.0;
    let last = tabs.iter().map(|t| t.active).fold(0.0, f64::max);
    tabs.iter().filter(|t| t.playing || t.active == last || now - t.active < KEEP_MS).cloned().collect()
}

impl Tab {
    pub fn position_now(&self) -> f64 {
        let moved = if self.playing { (now_ms() - self.at).max(0.0) / 1000.0 * self.rate } else { 0.0 };
        let p = self.position + moved;
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p }
    }
}

/// 화면에 바로 넣을 그림이므로 "data:image/종류;base64,내용" 꼴인지 확인한다
fn is_image(url: &str) -> bool {
    let Some((kind, body)) = url.strip_prefix("data:image/").and_then(|r| r.split_once(";base64,")) else { return false };
    let all = |s: &str, more: &[u8]| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || more.contains(&c));
    all(kind, b"+.-") && all(body, b"+/=")
}

/// 추측할 수 없는 암호. HashMap이 쓰는 운영체제 난수를 빌린다.
fn token() -> String {
    use std::hash::{BuildHasher, RandomState};
    (0..4).map(|i| format!("{:016x}", RandomState::new().hash_one((i, now_ms().to_bits())))).collect()
}

/* ---------- 브라우저에 등록 ---------- */

const FILES: [(&str, &[u8]); 14] = [
    ("_locales/en/messages.json", include_bytes!("../../extension/_locales/en/messages.json")),
    ("_locales/ko/messages.json", include_bytes!("../../extension/_locales/ko/messages.json")),
    ("manifest.json", include_bytes!("../../extension/manifest.json")),
    ("background.js", include_bytes!("../../extension/background.js")),
    ("bridge.js", include_bytes!("../../extension/bridge.js")),
    ("page.js", include_bytes!("../../extension/page.js")),
    ("설치 방법.txt", include_bytes!("../../extension/설치 방법.txt")),
    ("How to install.txt", include_bytes!("../../extension/How to install.txt")),
    ("welcome.html", include_bytes!("../../extension/welcome.html")),
    ("welcome.js", include_bytes!("../../extension/welcome.js")),
    ("icons/16.png", include_bytes!("../../extension/icons/16.png")),
    ("icons/32.png", include_bytes!("../../extension/icons/32.png")),
    ("icons/48.png", include_bytes!("../../extension/icons/48.png")),
    ("icons/128.png", include_bytes!("../../extension/icons/128.png")),
];

/// 앱에 이어질 수 있는 Chromium 계열 확장의 id
fn chromium_ids() -> Vec<String> {
    let stores = ["chrome", "edge"].iter().filter_map(|s| crate::connect::store(s, "id"));
    std::iter::once(FOLDER_ID.to_string()).chain(stores).collect()
}

/// 확장을 꺼내 놓는 폴더
pub fn folder() -> Option<PathBuf> {
    Some(dir()?.join("extension"))
}

/// 전에 확장이 연결된 적이 있는 브라우저들의 이름
pub fn before() -> Vec<String> {
    dir().and_then(|d| std::fs::read(d.join("connected.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn remember(app: &str) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let (Some(dir), Some(b), mut names) = (dir(), crate::browsers::identify(app), before()) else { return };
    if !names.contains(&b.name) {
        names.push(b.name);
        let _ = std::fs::write(dir.join("connected.json"), json!(names).to_string());
    }
}

/// 이 id로 확장을 연결한 적이 있는지
fn connected(id: &str) -> bool {
    dir_of(id).is_some_and(|d| d.join("host-chromium.json").exists())
}

/// 확장 폴더를 꺼내 놓고, 브라우저들이 이 exe를 찾을 수 있게 등록한다. 확장 폴더 경로를 돌려준다.
/// 앱이 켜질 때마다 부른다. 그래야 스토어나 파일로 확장만 설치해도 바로 이어지고, 앱을 옮기거나 새 버전을 깔아도 맞는다.
pub fn install() -> Option<PathBuf> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let (dir, ext) = (dir()?, folder()?);
    unpack(&ext).ok()?;
    let exe = std::env::current_exe().ok()?;
    let origins: Vec<_> = chromium_ids().iter().map(|id| format!("chrome-extension://{id}/")).collect();
    let register = |id: &str, prefix: &str, gecko_id: &str| -> Option<()> {
        let chromium = write_host(&dir, &format!("{prefix}host-chromium.json"), id, &exe, "allowed_origins", json!(origins))?;
        let gecko = write_host(&dir, &format!("{prefix}host-firefox.json"), id, &exe, "allowed_extensions", json!([gecko_id]))?;
        register(id, &chromium, &gecko);
        Some(())
    };
    register(APP_ID, "", GECKO_ID)?;
    // 앱 ID를 바꾸기 전에 연결해 둔 확장은 예전 ID로 앱을 찾는다. 예전 폴더의 파일은 두고, 등록만 이 앱으로 돌린다.
    for id in old::ids().iter().filter(|id| connected(id)) {
        register(id, &format!("{id}-"), &old::gecko_of(id))?;
    }
    Some(ext)
}

fn unpack(ext: &Path) -> std::io::Result<()> {
    for (name, body) in FILES {
        let path = ext.join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(ext))?;
        std::fs::write(path, body)?;
    }
    Ok(())
}

fn write_host(dir: &Path, file: &str, id: &str, exe: &Path, allow: &str, who: Value) -> Option<PathBuf> {
    let path = dir.join(file);
    let body = json!({ "name": id, "description": crate::APP_NAME, "path": exe, "type": "stdio", allow: who });
    std::fs::write(&path, serde_json::to_string_pretty(&body).ok()?).ok()?;
    Some(path)
}

/// 현재 사용자 영역(HKCU)에만 쓴다. Edge·Brave 등은 자기 자리가 비어 있으면 Chrome 자리를 본다.
#[cfg(windows)]
fn register(id: &str, chromium: &Path, gecko: &Path) {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::HSTRING;
    let places = [
        (r"Google\Chrome", chromium),
        (r"Microsoft\Edge", chromium),
        (r"Chromium", chromium),
        (r"Mozilla", gecko),
    ];
    for (root, manifest) in places {
        let key = HSTRING::from(format!(r"{SOFTWARE}\{root}\NativeMessagingHosts\{id}"));
        let value: Vec<u16> = manifest.to_string_lossy().encode_utf16().chain([0]).collect();
        unsafe {
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER, &key, None, REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32,
            );
        }
    }
}
#[cfg(not(windows))]
fn register(_: &str, _: &Path, _: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OLD_GECKO_ID, OLD_ID};

    fn tab(id: i64, playing: bool, active: f64) -> Tab {
        Tab { id, playing, active, ..Default::default() }
    }

    #[test]
    fn frames_round_trip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, "안녕".as_bytes()).unwrap();
        write_frame(&mut buf, b"{}").unwrap();
        let mut r = &buf[..];
        assert_eq!(read_frame(&mut r, MAX_FRAME).unwrap(), "안녕".as_bytes());
        assert_eq!(read_frame(&mut r, MAX_FRAME).unwrap(), b"{}");
        assert!(read_frame(&mut r, MAX_FRAME).is_none());
        assert!(read_frame(&mut &[255u8, 255, 255, 255, 0][..], MAX_FRAME).is_none());
    }

    #[test]
    fn keeps_playing_and_latest_tabs() {
        let min = 60_000.0;
        let now = 100.0 * min;
        let ids = |t: &[Tab]| recent(t, now).iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&[tab(1, true, 0.0), tab(2, false, now - min), tab(3, false, now - 30.0 * min)]), [1, 2]);
        assert_eq!(ids(&[tab(1, false, now - 50.0 * min), tab(2, false, now - 40.0 * min)]), [2]);
        assert!(ids(&[]).is_empty());
    }

    #[test]
    fn accepts_only_plain_images() {
        assert!(is_image("data:image/png;base64,iVBORw0KGgo="));
        assert!(is_image("data:image/svg+xml;base64,AAAA"));
        assert!(!is_image("data:text/html;base64,AAAA"));
        assert!(!is_image("data:image/png\" onload=;base64,AAAA"));
        assert!(!is_image("data:image/png;base64,A\") url(x"));
        assert!(!is_image("https://example.com/a.png"));
    }

    #[test]
    fn extension_ids_match_manifest() {
        let manifest = FILES.iter().find(|f| f.0 == "manifest.json").unwrap().1;
        let m: Value = serde_json::from_slice(manifest).unwrap();
        assert_eq!(m["browser_specific_settings"]["gecko"]["id"], GECKO_ID);
        assert!(m["key"].as_str().is_some_and(|k| k.len() > 300));
    }

    /// 이름을 바꾸기 전에 확장을 연결해 둔 사람은 다시 불러오지 않아도 그대로 이어진다
    #[cfg(windows)]
    #[test]
    fn old_extension_keeps_working() {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};
        use windows::core::{HSTRING, h};
        let key = |root: &str, id: &str| HSTRING::from(format!(r"{SOFTWARE}\{root}\NativeMessagingHosts\{id}"));
        let host = |root: &str, id: &str| -> Option<Value> {
            let mut buf = [0u16; 1024];
            let mut size = size_of_val(&buf) as u32;
            unsafe { RegGetValueW(HKEY_CURRENT_USER, &key(root, id), h!(""), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
            serde_json::from_slice(&std::fs::read(String::from_utf16_lossy(&buf[..size as usize / 2 - 1])).ok()?).ok()
        };
        assert!(SOFTWARE.contains("test"));
        let (new, old) = (dir().unwrap(), dir_of(OLD_ID).unwrap());
        let clean = || {
            let _ = std::fs::remove_dir_all(local().unwrap());
            for part in ["Google", "Microsoft", "Chromium", "Mozilla", "tsblinkold"] {
                let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"{SOFTWARE}\{part}"))) };
            }
        };
        clean();
        // 앱을 처음 켜도 등록한다. 확장만 설치하면 바로 이어지게.
        install().unwrap();
        assert!(new.join("extension/manifest.json").exists() && host("Mozilla", OLD_ID).is_none());
        // 폴더로 불러온 확장과 스토어에서 설치한 확장을 모두 받는다
        for root in [r"Google\Chrome", r"Microsoft\Edge"] {
            assert_eq!(host(root, APP_ID).unwrap()["allowed_origins"], json!([format!("chrome-extension://{FOLDER_ID}/"), "chrome-extension://ffkblppohckobpbckhmldkmknifgalgk/"]));
        }
        // 예전 앱이 만들어 둔 것
        std::fs::create_dir_all(&old).unwrap();
        for f in ["host-chromium.json", "host-firefox.json", "link.json"] {
            std::fs::write(old.join(f), "{}").unwrap();
        }
        let value: Vec<u16> = old.join("host-firefox.json").to_string_lossy().encode_utf16().chain([0]).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key("Mozilla", OLD_ID), None, REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32) }.ok().unwrap();
        // 공개 전의 시험판: 같은 폴더에 깔려 있었고 앱 ID의 이름 부분만 다르다
        let beta = "io.github.tsblinkold.taskbarstatus";
        std::fs::create_dir_all(dir_of(beta).unwrap()).unwrap();
        std::fs::write(dir_of(beta).unwrap().join("host-chromium.json"), "{}").unwrap();
        let place: Vec<u16> = std::env::current_exe().unwrap().parent().unwrap().to_string_lossy().encode_utf16().chain([0]).collect();
        let owner = HSTRING::from(format!(r"{SOFTWARE}\tsblinkold\{}", crate::APP_NAME));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &owner, None, REG_SZ.0, Some(place.as_ptr().cast()), (place.len() * 2) as u32) }.ok().unwrap();
        install().unwrap();
        let exe = json!(std::env::current_exe().unwrap());
        for root in [r"Google\Chrome", r"Microsoft\Edge", "Chromium", "Mozilla"] {
            for id in [APP_ID, OLD_ID, beta] {
                let h = host(root, id).unwrap_or_else(|| panic!("{root} {id}"));
                assert_eq!((h["name"].as_str(), &h["path"]), (Some(id), &exe));
            }
        }
        assert_eq!(host("Mozilla", APP_ID).unwrap()["allowed_extensions"], json!([GECKO_ID]));
        assert_eq!(host("Mozilla", OLD_ID).unwrap()["allowed_extensions"], json!([OLD_GECKO_ID]));
        assert_eq!(host("Mozilla", beta).unwrap()["allowed_extensions"], json!(["taskbar-status@tsblinkold.github.io"]));
        // 예전 폴더는 그대로 둔다
        assert_eq!(std::fs::read_dir(&old).unwrap().count(), 3);
        assert_eq!(std::fs::read_to_string(old.join("host-firefox.json")).unwrap(), "{}");
        clean();
        // 브라우저가 넘기는 인자로 새 확장과 예전 확장을 가린다
        let who = |args: &[&str]| caller(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(who(&["chrome-extension://abc/", "--parent-window=0"]), Some(false));
        assert_eq!((who(&["C:/a.json", GECKO_ID]), who(&["C:/a.json", OLD_GECKO_ID])), (Some(false), Some(true)));
        assert_eq!(who(&["C:/a.json", "taskbar-status@tsblinkold.github.io"]), Some(true));
        assert_eq!((who(&[]), who(&["--setup"]), who(&["C:/a.json", "x@y"])), (None, None, None));
    }

    /// Firefox와 Zen에서는 새 확장을 불러와도 예전 확장이 남아 있을 수 있다. 같은 탭이 두 장으로 보이지 않게 한다.
    #[test]
    fn old_and_new_extension_do_not_double_the_cards() {
        let link = Link::start();
        let tabs = br#"{"type":"tabs","tabs":[{"id":7,"title":"t"}]}"#;
        let download = br#"{"type":"download","active":{"progress":0.5}}"#;
        let join = |browser: &str, old: bool| {
            let mut s = dial(browser, old).unwrap();
            write_frame(&mut s, tabs).unwrap();
            write_frame(&mut s, download).unwrap();
            s
        };
        let seen = || (link.browsers().iter().filter(|b| b.tabs.len() == 1).count(), link.downloads().len());
        let _old = join("zen", true);
        assert!(wait(|| seen() == (1, 1)), "예전 확장만 있으면 그대로 쓴다");
        let _other = join("firefox", true);
        assert!(wait(|| seen() == (2, 2)));
        let new = join("zen", false);
        assert!(wait(|| link.conns.lock().unwrap().values().filter(|c| c.tabs.len() == 1 && c.download.is_some()).count() == 3));
        assert_eq!(seen(), (2, 2), "같은 브라우저에서는 새 확장만");
        drop(new);
        assert!(wait(|| link.conns.lock().unwrap().len() == 2));
        assert_eq!(seen(), (2, 2));
    }

    #[test]
    fn unpacks_every_file_for_the_browser() {
        let ext = std::env::temp_dir().join(format!("tsb-ext-{}", std::process::id()));
        for _ in 0..2 {
            // 새 버전으로 덮어쓸 때도 된다
            unpack(&ext).unwrap();
        }
        for (name, body) in FILES {
            assert_eq!(std::fs::read(ext.join(name)).unwrap(), body);
        }
        std::fs::remove_dir_all(&ext).unwrap();
    }

    #[test]
    fn talks_only_to_those_who_know_the_token() {
        let link = Link::start();
        let door: Door = serde_json::from_slice(&std::fs::read(dir().unwrap().join("link.json")).unwrap()).unwrap();
        let wait = |ok: &dyn Fn() -> bool| (0..100).any(|_| ok() || { std::thread::sleep(Duration::from_millis(20)); false });
        // 암호가 틀리면 바로 끊긴다
        let mut bad = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        write_frame(&mut bad, br#"{"token":"x","browser":"b"}"#).unwrap();
        assert!(read_frame(&mut bad, MAX_FRAME).is_none());
        assert!(link.browsers().is_empty());
        // 맞으면 탭 목록이 들어오고, 명령이 나간다
        let mut good = dial("C:\\b\\chrome.exe", false).unwrap();
        let msg = r#"{"type":"tabs","tabs":[{"id":7,"title":"t","url":"https://a.com/","level":40,"active":5,"playing":true,"canSeek":true}]}"#;
        write_frame(&mut good, msg.as_bytes()).unwrap();
        assert!(wait(&|| link.browsers().first().is_some_and(|b| b.tabs.len() == 1)));
        let b = &link.browsers()[0];
        assert_eq!((b.app.as_str(), b.tabs[0].level, b.tabs[0].can_seek), ("C:\\b\\chrome.exe", 40, true));
        assert!(link.send(b.key, 7, "volume", json!(25)));
        assert_eq!(link.browsers()[0].tabs[0].level, 25);
        let cmd: Value = serde_json::from_slice(&read_frame(&mut good, MAX_FRAME).unwrap()).unwrap();
        assert_eq!(cmd, json!({ "tab": 7, "do": "volume", "value": 25 }));
        assert!(!link.send(b.key, 8, "close", Value::Null));
        write_frame(&mut good, br#"{"type":"download","active":{"progress":0.29}}"#).unwrap();
        assert!(wait(&|| link.downloads() == [(b.key, b.app.clone(), Some(0.29))]));
        write_frame(&mut good, br#"{"type":"download","active":{"progress":null}}"#).unwrap();
        assert!(wait(&|| link.downloads() == [(b.key, b.app.clone(), None)]));
        write_frame(&mut good, br#"{"type":"download","active":null}"#).unwrap();
        assert!(wait(&|| link.downloads().is_empty()));
        drop(good);
        assert!(wait(&|| link.browsers().is_empty()));
    }

    fn wait(ok: impl Fn() -> bool) -> bool {
        (0..150).any(|_| ok() || { std::thread::sleep(Duration::from_millis(20)); false })
    }

    /// 앱이 꺼지거나 멎은 채 끝나면 link.json이 남고, 그 포트를 다른 프로그램이 쓸 수 있다. 앱인지 확인하기 전에는 재생 중인 탭을 알려 주지 않는다.
    #[test]
    fn says_nothing_to_a_stranger_on_the_old_port() {
        let file = dir().unwrap().join("link.json");
        std::fs::create_dir_all(dir().unwrap()).unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(dial("b", false).is_none());
        let answers = [Some(r#"{"type":"ready","answer":"other"}"#), Some(r#"{"answer":""}"#), Some("hi"), None];
        for (written, answer) in answers.iter().flat_map(|a| [("secret", a), ("", a)]) {
            let stranger = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = stranger.local_addr().unwrap().port();
            std::fs::write(&file, json!({ "port": port, "token": "t", "answer": written }).to_string()).unwrap();
            let answer = answer.map(str::to_string);
            let heard = std::thread::spawn(move || {
                let (mut s, _) = stranger.accept().unwrap();
                let hello = read_frame(&mut s, MAX_FRAME).unwrap();
                if let Some(a) = answer { write_frame(&mut s, a.as_bytes()).unwrap() } else { let _ = s.shutdown(Shutdown::Write); }
                (hello, read_frame(&mut s, MAX_FRAME))
            });
            assert!(dial("b", false).is_none(), "{written}");
            let (hello, more) = heard.join().unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&hello).unwrap(), json!({ "token": "t", "browser": "b", "old": false }));
            assert!(more.is_none());
        }
        // 예전 앱이 적은 것에는 답이 없다
        std::fs::write(&file, r#"{"port":1,"token":"t"}"#).unwrap();
        assert!(serde_json::from_slice::<Door>(&std::fs::read(&file).unwrap()).is_ok());
        // 앱을 끄면 자기가 적은 주소만 지운다
        let first = Link::start();
        let second = Link::start();
        first.leave();
        assert!(file.exists() && dial("b", false).is_some());
        second.leave();
        assert!(!file.exists() && dial("b", false).is_none());
    }

    #[test]
    fn web_pages_and_silent_programs_are_kept_out() {
        let link = Link::start();
        let door: Door = serde_json::from_slice(&std::fs::read(dir().unwrap().join("link.json")).unwrap()).unwrap();
        let call = || TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        // 말없이 붙어 있는 연결이 있어도 다른 연결은 바로 받는다
        let _silent: Vec<_> = (0..20).map(|_| call()).collect();
        // 웹 페이지가 보낼 수 있는 것은 HTTP 요청뿐이다. 암호를 알아도 이 꼴로는 들어오지 못한다.
        let body = json!({ "token": door.token, "browser": "b" }).to_string();
        for head in ["POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\n", "GET / HTTP/1.1\r\nUpgrade: websocket\r\n"] {
            let mut web = call();
            web.write_all(format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
            let mut answer = Vec::new();
            let _ = web.read_to_end(&mut answer);
            assert!(answer.is_empty());
        }
        for hello in ["{}", "[]", "null", "{\"token\":null}", "{\"token\":[\"x\"]}", "\u{0}", ""] {
            let mut s = call();
            write_frame(&mut s, hello.as_bytes()).unwrap();
            assert!(read_frame(&mut s, MAX_FRAME).is_none());
        }
        assert!(link.browsers().is_empty());
        let _good = dial("b", false).unwrap();
        assert!(wait(|| link.browsers().len() == 1));
    }

    #[test]
    fn broken_messages_do_not_end_the_connection() {
        let link = Link::start();
        let mut s = dial("b", false).unwrap();
        for bad in [&b"{"[..], b"", b"\xff\xfe", b"null", b"[]", b"{\"type\":5}", br#"{"type":"new thing"}"#, br#"{"type":"tabs"}"#, br#"{"type":"tabs","tabs":{}}"#,
            br#"{"type":"art"}"#, br#"{"type":"art","id":"7","data":"x"}"#, br#"{"type":"art","id":7,"data":"https://a.com/a.png"}"#, br#"{"type":"download","active":7}"#] {
            write_frame(&mut s, bad).unwrap();
        }
        write_frame(&mut s, br#"{"type":"tabs","tabs":[{"id":7,"title":"t"}]}"#).unwrap();
        assert!(wait(|| link.browsers().first().is_some_and(|b| b.tabs.len() == 1)));
        let key = link.browsers()[0].key;
        assert!(link.picture("art", key, 7).is_none() && link.downloads().is_empty());
        // 탭이 닫히면 그림도 지운다
        write_frame(&mut s, br#"{"type":"art","id":7,"data":"data:image/png;base64,AAAA"}"#).unwrap();
        assert!(wait(|| link.picture("art", key, 7).is_some()));
        write_frame(&mut s, br#"{"type":"tabs","tabs":[]}"#).unwrap();
        assert!(wait(|| link.picture("art", key, 7).is_none()));
    }

    #[test]
    fn browsers_that_vanish_leave_nothing_behind() {
        let link = Link::start();
        for i in 0..40 {
            let mut s = dial("b", false).unwrap();
            write_frame(&mut s, br#"{"type":"tabs","tabs":[{"id":1,"title":"t"}]}"#).unwrap();
            // 메시지 중간에 끊기거나, 너무 큰 메시지를 예고하기도 한다
            let _ = s.write_all(&if i % 2 == 0 { 100u32 } else { u32::MAX }.to_le_bytes());
            let _ = s.write_all(b"half");
        }
        assert!(wait(|| link.browsers().is_empty()));
        // 끊긴 브라우저에 보낸 명령은 실패로 알려, 화면이 버튼을 되돌린다
        assert!(!link.send(0, 1, "toggle", Value::Null));
        let mut s = dial("b", false).unwrap();
        write_frame(&mut s, br#"{"type":"tabs","tabs":[{"id":1,"title":"t"}]}"#).unwrap();
        assert!(wait(|| link.browsers().first().is_some_and(|b| b.tabs.len() == 1)), "다시 이으면 된다");
        assert!(link.send(link.browsers()[0].key, 1, "toggle", Value::Null));
    }

    /// 브라우저가 멎어 말을 받지 못하면 메시지가 중간에 잘린다. 이어서 보내면 뒤의 말까지 모두 깨지므로 끊고 새로 잇게 한다.
    #[test]
    fn half_sent_message_ends_the_connection() {
        let link = Link::start();
        let mut s = dial("b", false).unwrap();
        write_frame(&mut s, br#"{"type":"tabs","tabs":[{"id":1,"title":"t"}]}"#).unwrap();
        assert!(wait(|| link.browsers().first().is_some_and(|b| b.tabs.len() == 1)));
        let key = link.browsers()[0].key;
        let big = Value::from("x".repeat(1 << 20));
        if !(0..40).any(|_| !link.send(key, 1, "x", big.clone())) {
            // 이 PC의 다른 프로그램(광고 차단기 등)이 중간에서 모두 받아 두어 막히지 않는다. 보내기가 실패하는 것만 흉내 낸다.
            link.conns.lock().unwrap()[&key].out.shutdown(Shutdown::Write).unwrap();
            assert!(!link.send(key, 1, "x", big.clone()));
        }
        // 멎었던 브라우저가 풀려 밀린 것을 읽는다. 온전한 말만 있어야 한다.
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        while let Some(body) = read_frame(&mut s, MAX_FRAME) {
            assert!(serde_json::from_slice::<Value>(&body).is_ok());
        }
        assert!(wait(|| link.browsers().is_empty()), "반쪽만 보낸 연결이 남아 있다");
    }

    /// 웹 페이지가 보낸 이상한 값이 섞여 와도 나머지 탭은 그대로 보인다
    #[test]
    fn one_broken_tab_does_not_hide_the_others() {
        let msg = |tabs: Value| json!({ "type": "tabs", "tabs": tabs });
        let ids = |v: Value| tabs(msg(v)["tabs"].take()).iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(json!([{ "id": 1, "title": "a" }, { "id": 2, "title": 5 }, { "id": 3, "title": "c" }])), [1, 3]);
        assert_eq!(ids(json!([{ "id": 1, "duration": null }, 7, null, { "id": 3 }])), [3]);
        assert_eq!(ids(json!([{ "title": "번호 없음" }, { "id": 3 }])), [3]);
        assert!(ids(json!("탭 아님")).is_empty());
        // 미리보기를 보내지 않는 예전 확장도 있다
        let seen = |v: Value| previews(v).iter().map(|p| p.duration).collect::<Vec<_>>();
        assert_eq!(seen(json!([{ "title": "a", "duration": 30.5 }, { "title": 5 }, 7, { "duration": 9 }])), [30.5, 9.0]);
        assert!(seen(Value::Null).is_empty());
    }

    #[test]
    fn strangers_cannot_make_us_hold_much_memory() {
        // 암호를 확인하기 전에는 짧은 인사만 받는다
        let frame = |n: u32| { let mut f = n.to_le_bytes().to_vec(); f.resize(4 + n as usize, b' '); f };
        assert!(read_frame(&mut &frame(1000)[..], MAX_HELLO).is_some());
        assert!(read_frame(&mut &frame(100_000)[..], MAX_HELLO).is_none());
        assert!(read_frame(&mut &frame(100_000)[..], MAX_FRAME).is_some());
    }
}
