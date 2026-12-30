//! 새 버전 알림: GitHub의 릴리스 목록을 하루에 한 번 보고, 새 버전이 있으면 상태창에 카드로 알린다.
//!
//! 저절로 바꾸지 않는다. 사용자가 누르면 설치 파일을 받아, GitHub가 알려 준 SHA-256과 같을 때만 연다.
//! 그다음은 설치 프로그램이 한다(hooks.nsh): 켜진 앱을 끄고, 그 자리에서 바꾸고, 다시 켠다.
//! 메뉴에서 끄면 접속하지 않는다. 평범한 웹 요청만 보내고, 버전이나 쓰는 사람을 알아볼 값은 넣지 않는다.

use crate::{APP_NAME, APP_PAGE, Settings, Shared, log, tr};
use semver::Version;
use serde_json::{Value, json};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::core::{HSTRING, PCWSTR, w};

/// 켠 직후에는 바쁘므로 조금 있다가 처음 본다
const FIRST: Duration = Duration::from_secs(60);
/// 볼 때가 됐는지 살피는 간격. PC가 잠든 시간은 기다린 것으로 치지 않아, 하루를 통째로 기다리지 않는다.
const LOOK: Duration = Duration::from_secs(30 * 60);
/// 목록과 설치 파일의 크기는 여기까지만 받는다
const MOST_LIST: usize = 4 << 20;
const MOST_FILE: usize = 64 << 20;

fn api() -> String {
    format!("{}/releases?per_page=10", APP_PAGE.replace("https://github.com/", "https://api.github.com/repos/"))
}

/// 이 앱의 설치 파일이 올라오는 곳
fn files() -> String {
    format!("{APP_PAGE}/releases/download/")
}

/// 새 버전 하나
#[derive(Clone, Debug, PartialEq)]
struct Found {
    version: Version,
    url: String,
    sha256: String,
    size: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Step {
    /// 알리기만 했다
    #[default]
    New,
    /// 받는 중 (퍼센트)
    Getting(u8),
    /// 설치 프로그램을 열었다. 곧 이 앱을 끈다.
    Starting,
    Failed,
}

impl Step {
    fn busy(self) -> bool {
        matches!(self, Step::Getting(_) | Step::Starting)
    }
}

#[derive(Default)]
struct State {
    found: Option<Found>,
    step: Step,
    /// 마지막으로 본 때와 잘 됐는지
    last: Option<(SystemTime, bool)>,
}

#[derive(Default)]
pub struct Updates(Mutex<State>, Condvar);

impl Updates {
    /// 메뉴에 적을 새 버전
    pub fn version(&self) -> Option<String> {
        self.0.lock().unwrap().found.as_ref().map(|f| f.version.to_string())
    }

    /// 메뉴에서 확인하기를 켜거나 껐다. 켜면 바로 보고, 끄면 알리던 것도 치운다.
    pub fn switched(&self, on: bool) {
        let mut s = self.0.lock().unwrap();
        if on {
            s.last = None;
        } else if !s.step.busy() {
            (s.found, s.step) = (None, Step::New);
        }
        self.1.notify_all();
    }
}

pub fn start(app: AppHandle) {
    crate::spawn("update", move || {
        let shared = app.state::<Shared>();
        shared.screen.wait(FIRST);
        let nap = |time| drop(shared.updates.1.wait_timeout(shared.updates.0.lock().unwrap(), time));
        nap(FIRST);
        loop {
            let wanted = shared.settings.lock().unwrap().updates;
            let ready = {
                let s = shared.updates.0.lock().unwrap();
                !s.step.busy() && due(SystemTime::now(), s.last)
            };
            if wanted && ready {
                look(&app);
            }
            nap(LOOK);
        }
    });
}

/// 새 버전이 있는지 한 번 본다
fn look(app: &AppHandle) {
    // 지난번에 받은 설치 파일은 이제 쓸 일이 없다
    if let Some(dir) = folder(app) {
        let _ = std::fs::remove_dir_all(dir);
    }
    let list = get(&api(), MOST_LIST, &mut |_| ()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()));
    if let Err(e) = &list {
        log::log(&format!("update: 목록을 못 받음 {e}"));
    }
    let shared = app.state::<Shared>();
    // 받는 사이에 껐으면 알리지 않는다
    let wanted = shared.settings.lock().unwrap().updates;
    {
        let mut s = shared.updates.0.lock().unwrap();
        s.last = Some((SystemTime::now(), list.is_ok()));
        if s.step.busy() || !wanted {
            return;
        }
        if let (Ok(list), Ok(now)) = (&list, Version::parse(env!("CARGO_PKG_VERSION"))) {
            let found = pick(list, &now, &files());
            if found == s.found {
                return;
            }
            (s.found, s.step) = (found, Step::New);
        } else {
            return;
        }
    }
    changed(app);
}

/// 새 버전이 생기거나 없어졌다: 메뉴와 화면에 알린다
pub fn changed(app: &AppHandle) {
    let to = app.clone();
    let _ = app.run_on_main_thread(move || {
        let s = to.state::<Shared>().settings.lock().unwrap().clone();
        if let Err(e) = crate::rebuild_menu(&to, &s) {
            log::log(&format!("menu: {e}"));
        }
    });
    tell(app);
}

fn tell(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let settings = shared.settings.lock().unwrap().clone();
    let now = {
        let s = shared.updates.0.lock().unwrap();
        card(s.found.as_ref(), s.step, &settings)
    };
    let _ = app.emit("update", now);
}

fn step(app: &AppHandle, to: Step) {
    app.state::<Shared>().updates.0.lock().unwrap().step = to;
    tell(app);
}

/// 메뉴에 넣을 글
pub fn menu_text(version: &str) -> String {
    tr("menu.update").replace("{version}", version)
}

/// 카드의 버튼. action: "start" 받아서 설치 | "later" 이 버전은 그만 알리기 | "notes" 바뀐 점을 브라우저로
#[tauri::command]
pub fn update_cmd(app: AppHandle, action: String) {
    match action.as_str() {
        "start" => install(&app),
        "later" => {
            let Some(version) = app.state::<Shared>().updates.version() else { return };
            crate::update_settings(&app, |s| s.later = version);
            {
                let shared = app.state::<Shared>();
                let mut s = shared.updates.0.lock().unwrap();
                if !s.step.busy() {
                    s.step = Step::New;
                }
            }
            tell(&app);
        }
        "notes" => {
            if let Some(version) = app.state::<Shared>().updates.version() {
                crate::about::browse(&format!("{APP_PAGE}/releases/tag/v{version}"));
            }
        }
        _ => {}
    }
}

/// 새 버전을 받아 설치 프로그램을 연다
pub fn install(app: &AppHandle) {
    let found = {
        let shared = app.state::<Shared>();
        let mut s = shared.updates.0.lock().unwrap();
        let Some(found) = s.found.clone().filter(|_| !s.step.busy()) else { return };
        s.step = Step::Getting(0);
        found
    };
    tell(app);
    let app = app.clone();
    crate::spawn("install", move || {
        // 잘 되면 설치 프로그램이 이 앱을 끄므로 돌아오지 않는다
        let ended = run(&app, &found);
        log::log(&format!("update {}: {ended:?}", found.version));
        step(&app, Step::Failed);
    });
}

fn run(app: &AppHandle, found: &Found) -> Result<std::process::ExitStatus, String> {
    let dir = folder(app).ok_or("폴더를 모름")?;
    let mut last = 0;
    let file = get(&found.url, MOST_FILE, &mut |n| {
        let percent = (n * 100 / found.size.max(1)).min(100) as u8;
        if percent != last {
            last = percent;
            step(app, Step::Getting(percent));
        }
    })?;
    let exe = save(&dir, &file, &found.sha256)?;
    step(app, Step::Starting);
    // 오류 글에는 폴더 이름이 들어갈 수 있어 종류만 남긴다
    std::process::Command::new(exe).current_dir(&dir).status().map_err(|e| e.kind().to_string())
}

fn folder(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok().map(|d| d.join("update"))
}

/// 릴리스 목록에서 now보다 새롭고 받을 수 있는 가장 높은 버전. files: 설치 파일의 주소가 시작해야 하는 곳
fn pick(list: &Value, now: &Version, files: &str) -> Option<Found> {
    let usable = |r: &Value| {
        let version = Version::parse(r["tag_name"].as_str()?.trim_start_matches('v')).ok()?;
        // 정식 버전을 쓰는 사람에게 시험판을 권하지 않는다
        if r["draft"] != false || version <= *now || (now.pre.is_empty() && !version.pre.is_empty()) {
            return None;
        }
        let a = r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with("_x64-setup.exe")))?;
        let (url, size) = (a["browser_download_url"].as_str()?, a["size"].as_u64()? as usize);
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?;
        let good = url.starts_with(files) && size <= MOST_FILE && sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit());
        good.then(|| Found { version, url: url.into(), sha256: sha256.into(), size })
    };
    list.as_array()?.iter().filter_map(usable).max_by(|a, b| a.version.cmp(&b.version))
}

/// 다시 볼 때가 됐는지. last: 마지막으로 본 때와 잘 됐는지
fn due(now: SystemTime, last: Option<(SystemTime, bool)>) -> bool {
    let Some((at, ok)) = last else { return true };
    let wait = Duration::from_secs(if ok { 24 * 3600 } else { 3600 });
    now.duration_since(at).map_or(true, |passed| passed >= wait)
}

/// 상태창에 보낼 카드. 보일 것이 없으면 null
fn card(found: Option<&Found>, step: Step, s: &Settings) -> Value {
    let Some(version) = found.map(|f| f.version.to_string()) else { return Value::Null };
    let (name, done) = match step {
        Step::New if s.later == version => return Value::Null,
        Step::New => ("new", 0),
        Step::Getting(percent) => ("getting", percent),
        Step::Starting => ("starting", 100),
        Step::Failed => ("failed", 0),
    };
    json!({ "version": version, "step": name, "done": done as f64 / 100.0 })
}

/// WinHTTP의 손잡이
struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Self, String> {
        if h.is_null() { Err(failed(windows::core::Error::from_thread())) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn failed(e: windows::core::Error) -> String {
    format!("{:#x}", e.code().0)
}

/// 주소의 내용을 most 바이트까지 받는다. told: 지금까지 받은 바이트.
/// Windows의 프록시 설정과 인증서를 쓴다. https에서 http로 넘기는 답은 WinHTTP가 따르지 않는다.
/// 광고 차단처럼 사이에 낀 프로그램이 멀쩡한 연결을 가끔 끊으므로, 끊기면 두 번까지 다시 한다.
fn get(url: &str, most: usize, told: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
    let mut again = 2;
    loop {
        match get_once(url, most, told) {
            Ok(answer) => return answer,
            Err(e) if again == 0 => return Err(e),
            Err(_) => again -= 1,
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// 바깥 Err: 연결이 안 되거나 끊김. 안쪽 Err: 다시 물어도 같을 답.
fn get_once(url: &str, most: usize, told: &mut dyn FnMut(usize)) -> Result<Result<Vec<u8>, String>, String> {
    let (secure, rest) = match url.split_once("://") {
        Some(("https", rest)) => (true, rest),
        Some(("http", rest)) => (false, rest),
        _ => return Ok(Err("bad address".into())),
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = host.split_once(':').unwrap_or((host, if secure { "443" } else { "80" }));
    let Ok(port) = port.parse() else { return Ok(Err("bad address".into())) };
    unsafe {
        let session = Handle::new(WinHttpOpen(&HSTRING::from(APP_NAME.replace(' ', "-")), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000).map_err(failed)?;
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { Default::default() };
        let ask = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        WinHttpSetOption(Some(ask.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_COOKIES.to_ne_bytes())).map_err(failed)?;
        WinHttpSendRequest(ask.0, None, None, 0, 0, 0).map_err(failed)?;
        WinHttpReceiveResponse(ask.0, std::ptr::null_mut()).map_err(failed)?;
        let (mut status, mut size) = (0u32, 4);
        WinHttpQueryHeaders(ask.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, std::ptr::null_mut()).map_err(failed)?;
        if status != 200 {
            return Ok(Err(format!("HTTP {status}")));
        }
        let (mut all, mut part) = (vec![], vec![0u8; 64 << 10]);
        loop {
            let mut n = 0;
            WinHttpReadData(ask.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n).map_err(failed)?;
            if n == 0 {
                return Ok(Ok(all));
            }
            all.extend_from_slice(&part[..n as usize]);
            if all.len() > most {
                return Ok(Err("너무 큼".into()));
            }
            told(all.len());
        }
    }
}

/// 받은 설치 파일이 맞는지 보고 dir에 저장한다. 설치 프로그램은 자기 폴더의 DLL을 먼저 읽을 수 있어, 다른 파일이 없게 비우고 쓴다.
fn save(dir: &Path, file: &[u8], sha256: &str) -> Result<PathBuf, String> {
    let mut hash = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, file, &mut hash) }.ok().map_err(failed)?;
    if !hash.iter().map(|b| format!("{b:02x}")).collect::<String>().eq_ignore_ascii_case(sha256) {
        return Err("받은 파일이 GitHub에 적힌 것과 다름".into());
    }
    // 폴더 자체는 다른 프로그램이 쓰고 있어 지워지지 않을 수 있다. 안이 비기만 하면 된다.
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.kind().to_string())?;
    if std::fs::read_dir(dir).map_err(|e| e.kind().to_string())?.next().is_some() {
        return Err("폴더를 비우지 못함".into());
    }
    let exe = dir.join("setup.exe");
    std::fs::write(&exe, file).map_err(|e| e.kind().to_string())?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::sync::Arc;

    const FILES: &str = "https://github.com/someone/app/releases/download/";
    const SHA_OF_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    /// GitHub가 주는 모양의 릴리스 하나
    fn release(version: &str) -> Value {
        json!({ "tag_name": format!("v{version}"), "draft": false, "assets": [
            { "name": "SHA256SUMS.txt", "size": 202, "digest": format!("sha256:{}", "1".repeat(64)), "browser_download_url": format!("{FILES}v{version}/SHA256SUMS.txt") },
            { "name": format!("App_{version}_x64-setup.exe"), "size": 1_800_000, "digest": format!("sha256:{}", "a".repeat(64)), "browser_download_url": format!("{FILES}v{version}/App_{version}_x64-setup.exe") },
        ] })
    }
    fn best(list: Value, now: &str) -> Option<String> {
        pick(&list, &v(now), FILES).map(|f| f.version.to_string())
    }

    #[test]
    fn finds_the_newest_version() {
        let list = json!([release("0.2.0-beta.9"), release("0.2.0-beta.20"), release("0.2.0-beta.10")]);
        let found = pick(&list, &v("0.2.0-beta.19"), FILES).unwrap();
        assert_eq!(found, Found { version: v("0.2.0-beta.20"), url: format!("{FILES}v0.2.0-beta.20/App_0.2.0-beta.20_x64-setup.exe"), sha256: "a".repeat(64), size: 1_800_000 });
        for now in ["0.2.0-beta.20", "0.2.0-beta.21", "0.2.0", "1.0.0"] {
            assert_eq!(best(list.clone(), now), None, "{now}");
        }
        for nothing in [json!([]), json!(null), json!({ "message": "API rate limit exceeded" })] {
            assert_eq!(best(nothing, "0.1.0"), None);
        }
    }

    #[test]
    fn finished_versions_do_not_go_back_to_betas() {
        let list = json!([release("0.3.0-beta.1"), release("0.2.0")]);
        assert_eq!(best(list.clone(), "0.2.0-beta.19").as_deref(), Some("0.3.0-beta.1"));
        assert_eq!(best(list, "0.1.0").as_deref(), Some("0.2.0"));
        assert_eq!(best(json!([release("0.3.0-beta.1")]), "0.2.0"), None);
    }

    /// 받을 수 없거나 믿을 수 없는 릴리스는 없는 것으로 보고, 그다음 것을 고른다
    #[test]
    fn skips_releases_it_cannot_install() {
        let broken = |change: &dyn Fn(&mut Value)| {
            let mut r = release("0.9.0-beta.1");
            change(&mut r);
            best(json!([r, release("0.2.0-beta.20")]), "0.2.0-beta.19").unwrap()
        };
        assert_eq!(broken(&|_| ()), "0.9.0-beta.1");
        let cases: [(&str, &dyn Fn(&mut Value)); 9] = [
            ("공개 전", &|r| r["draft"] = json!(true)),
            ("버전이 아닌 태그", &|r| r["tag_name"] = json!("nightly")),
            ("설치 파일 없음", &|r| r["assets"] = json!([])),
            ("해시 없음", &|r| r["assets"][1]["digest"] = json!(null)),
            ("짧은 해시", &|r| r["assets"][1]["digest"] = json!("sha256:abcd")),
            ("다른 해시", &|r| r["assets"][1]["digest"] = json!(format!("sha512:{}", "a".repeat(64)))),
            ("다른 곳의 파일", &|r| r["assets"][1]["browser_download_url"] = json!("https://example.com/App_x64-setup.exe")),
            ("암호화하지 않은 주소", &|r| r["assets"][1]["browser_download_url"] = json!(format!("{}x_x64-setup.exe", FILES.replace("https", "http")))),
            ("너무 큼", &|r| r["assets"][1]["size"] = json!(900_000_000)),
        ];
        for (why, change) in cases {
            assert_eq!(broken(change), "0.2.0-beta.20", "{why}");
        }
    }

    #[test]
    fn looks_once_a_day() {
        let now = SystemTime::now();
        let ago = |hours: u64| now - Duration::from_secs(hours * 3600);
        assert!(due(now, None));
        assert!(!due(now, Some((ago(23), true))) && due(now, Some((ago(25), true))));
        // 인터넷이 끊겨 있었으면 더 일찍 다시 본다
        assert!(!due(now, Some((now, false))) && due(now, Some((ago(2), false))));
        // PC의 시계를 뒤로 돌려도 멈추지 않는다
        assert!(due(now, Some((now + Duration::from_secs(9 * 24 * 3600), true))));
    }

    #[test]
    fn tells_about_each_version_until_later() {
        let found = pick(&json!([release("0.2.0-beta.20")]), &v("0.2.0-beta.19"), FILES);
        let mut s = Settings::default();
        assert_eq!(card(None, Step::New, &s), Value::Null);
        assert_eq!(card(found.as_ref(), Step::New, &s), json!({ "version": "0.2.0-beta.20", "step": "new", "done": 0.0 }));
        s.later = "0.2.0-beta.20".into();
        assert_eq!(card(found.as_ref(), Step::New, &s), Value::Null, "나중에를 고른 버전");
        // 메뉴에서 설치를 고르면 다시 나온다
        assert_eq!(card(found.as_ref(), Step::Getting(43), &s), json!({ "version": "0.2.0-beta.20", "step": "getting", "done": 0.43 }));
        assert_eq!(card(found.as_ref(), Step::Starting, &s)["step"], "starting");
        assert_eq!(card(found.as_ref(), Step::Failed, &s)["step"], "failed");
        s.later = "0.2.0-beta.18".into();
        assert_ne!(card(found.as_ref(), Step::New, &s), Value::Null, "그 뒤에 나온 버전은 알린다");
    }

    /// 주소마다 정해 둔 답을 주는 이 PC 안의 서버. 받은 요청을 모아 둔다.
    /// 광고 차단 같은 프로그램이 사이에 끼면 연결을 더 맺기도 하므로, 몇 번이든 따로 받고 시험이 끝날 때까지 열어 둔다.
    fn serve(answers: Vec<(&'static str, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let home = format!("http://{}", server.local_addr().unwrap());
        let (asked, answers) = (Arc::new(Mutex::new(vec![])), Arc::new(answers));
        let all = asked.clone();
        std::thread::spawn(move || {
            for mut s in server.incoming().flatten() {
                let (all, answers) = (all.clone(), answers.clone());
                std::thread::spawn(move || {
                    let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
                    let (mut head, mut byte) = (vec![], [0]);
                    while !head.ends_with(b"\r\n\r\n") {
                        if !matches!(s.read(&mut byte), Ok(1)) {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8(head).unwrap();
                    let path = head.split(' ').nth(1).unwrap();
                    // 같은 주소에 답이 여럿이면 차례로, 다 쓰면 마지막 것을 준다
                    let answer = {
                        let mut all = all.lock().unwrap();
                        let line = format!("GET {path} ");
                        let before = all.iter().filter(|a: &&String| a.starts_with(&line)).count();
                        let mine: Vec<_> = answers.iter().filter(|a| a.0 == path).collect();
                        all.push(head.clone());
                        mine[before.min(mine.len() - 1)].1.clone()
                    };
                    let _ = s.write_all(&answer);
                    // 받는 쪽이 다 읽고 닫을 때까지 기다린다
                    let _ = s.shutdown(std::net::Shutdown::Write);
                    let _ = s.read_to_end(&mut vec![]);
                });
            }
        });
        (home, asked)
    }
    fn answer(status: &str, more: &str, body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{more}\r\n", body.len()).as_bytes(), body].concat()
    }

    #[test]
    fn downloads_and_tells_how_far() {
        let body: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        let (home, asked) = serve(vec![("/a?b=1", answer("302 Found", "Location: /real\r\nSet-Cookie: who=me\r\n", b"")), ("/real", answer("200 OK", "", &body))]);
        let mut seen = vec![];
        let got = get(&format!("{home}/a?b=1"), 400_000, &mut |n| seen.push(n)).unwrap();
        assert!(got == body);
        assert!(seen.len() > 1 && seen.last() == Some(&body.len()), "{seen:?}");
        let asked = asked.lock().unwrap();
        assert!(asked[0].starts_with("GET /a?b=1 ") && asked.last().unwrap().starts_with("GET /real "), "{}", asked.len());
        // 쓰는 사람을 알아볼 것은 보내지 않는다. (광고 차단 프로그램이 중간에서 쿠키를 끼워 넣는 PC가 있어, 받은 쿠키를 돌려주는지만 본다)
        let all = asked.concat().to_lowercase();
        assert!(!all.contains("who=me") && !all.contains(env!("CARGO_PKG_VERSION")) && all.contains("user-agent: glance-tray\r\n"), "{}", &all[..200]);
    }

    /// AdGuard처럼 사이에 낀 프로그램이 멀쩡한 연결을 가끔 끊는다. 서버가 정한 답(404 등)은 다시 묻지 않는다.
    #[test]
    fn tries_again_when_the_connection_drops() {
        let (home, asked) = serve(vec![("/flaky", vec![]), ("/flaky", answer("200 OK", "", b"file")), ("/no", answer("404 Not Found", "", b""))]);
        assert_eq!(get(&format!("{home}/flaky"), 4000, &mut |_| ()).unwrap(), b"file");
        assert_eq!(get(&format!("{home}/no"), 4000, &mut |_| ()).unwrap_err(), "HTTP 404");
        let asked = asked.lock().unwrap();
        assert!(asked.iter().filter(|a| a.starts_with("GET /flaky ")).count() >= 2, "{}", asked.len());
    }

    #[test]
    fn a_bad_answer_is_an_error() {
        let (home, _) = serve(vec![("/no", answer("404 Not Found", "", b"no")), ("/long", answer("200 OK", "", &[7; 5000]))]);
        assert!(get(&format!("{home}/no"), 4000, &mut |_| ()).is_err(), "404");
        assert!(get(&format!("{home}/long"), 4000, &mut |_| ()).is_err(), "너무 긴 답");
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert!(get(&format!("http://{closed}"), 4000, &mut |_| ()).is_err(), "꺼진 서버");
        assert!(get("file:///C:/Windows/win.ini", 4000, &mut |_| ()).is_err());
    }

    #[test]
    fn keeps_only_the_file_github_described() {
        let dir = std::env::temp_dir().join(format!("gt-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("version.dll"), "남이 놓은 파일").unwrap();
        assert!(save(&dir, b"abd", SHA_OF_ABC).is_err());
        assert!(!std::fs::read_dir(&dir).is_ok_and(|d| d.flatten().any(|f| f.path().extension().is_some_and(|e| e == "exe"))), "다르면 남기지 않는다");
        let exe = save(&dir, b"abc", SHA_OF_ABC).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"abc");
        // 설치 프로그램은 자기 폴더의 DLL을 먼저 읽으므로 다른 파일이 없어야 한다
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        save(&dir, b"abc", &SHA_OF_ABC.to_uppercase()).unwrap();
        // 지난번 설치 프로그램이 켠 앱처럼, 이 폴더를 현재 폴더로 쓰는 프로그램이 있으면 폴더는 지워지지 않는다
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = std::fs::OpenOptions::new().read(true).share_mode(3).custom_flags(0x0200_0000).open(&dir).unwrap();
            assert_eq!(std::fs::read(save(&dir, b"abc", SHA_OF_ABC).unwrap()).unwrap(), b"abc");
        }
        // 남의 파일을 치우지 못했으면 열지 않는다
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(dir.join("version.dll")).unwrap();
            assert!(save(&dir, b"abc", SHA_OF_ABC).is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 진짜 GitHub에서 받아 본다. 열지는 않는다. cargo test --lib -- --ignored real_release
    #[test]
    #[ignore = "인터넷이 필요하다"]
    fn real_release_can_be_downloaded() {
        let list = serde_json::from_slice(&get(&api(), MOST_LIST, &mut |_| ()).unwrap()).unwrap();
        let found = pick(&list, &v("0.2.0-beta.1"), &files()).unwrap();
        let mut last = 0;
        let file = get(&found.url, MOST_FILE, &mut |n| last = n).unwrap();
        assert_eq!((file.len(), last), (found.size, found.size));
        let dir = std::env::temp_dir().join(format!("gt-update-real-{}", std::process::id()));
        let exe = save(&dir, &file, &found.sha256).unwrap();
        println!("{} {} {}", found.version, exe.display(), file.len());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
