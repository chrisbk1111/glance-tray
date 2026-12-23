//! 다른 상태창 앱과 겹치지 않기: 예전 앱 ID로 깔린 앱을 닫고 설정을 이어받는다.
//!
//! 새 앱은 앱 ID가 달라 예전 앱을 저절로 알아보지 못한다. 그대로 두면 상태창이 두 개 뜨고 설정도 처음으로 돌아간다.
//! 예전 ID는 두 가지다(ids).
//! - OLD_ID: 예전 이름(Taskbar Status, 0.2.0-beta.6까지)
//! - 공개 전 시험판: 지금 ID에서 만든 사람 부분만 다르다. 어떤 이름이었는지는 적어 두지 않고, 이 PC에서 찾는다.
//!   이 앱이 있는 바로 이 폴더에 깔렸던 것만 받아들인다. 누가 고쳐서 따로 낸 앱은 자기 폴더에 있으므로 건드리지 않는다.
//!
//! 예전 폴더(%APPDATA%, %LOCALAPPDATA%)는 읽기만 하고 고치거나 지우지 않는다. 옮기는 것은 셋이다.
//! - 설정 파일: bring_settings
//! - Windows 시작할 때 켜기: autostart.rs의 take_over
//! - 브라우저 확장 연결: link.rs의 refresh

use crate::{APP_ID, OLD_GECKO_ID, OLD_ID};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ENDSESSION_CLOSEAPP, GetPropW, PostMessageW, SetPropW, WM_ENDSESSION};
use windows::core::{HSTRING, w};

const GECKO_ID: &str = env!("GECKO_ID");

/// 앱 ID에서 만든 사람 부분 (io.github.여기.taskbarstatus)
fn owner(id: &str) -> &str {
    id.split('.').nth(2).unwrap_or_default()
}

/// like와 같은 꼴이면서 만든 사람 부분만 다른 이름이면, 그 부분
fn other_owner<'a>(name: &'a str, like: &str) -> Option<&'a str> {
    let (head, tail) = like.split_once(owner(APP_ID))?;
    let found = name.strip_prefix(head)?.strip_suffix(tail)?;
    let plain = !found.is_empty() && found.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    (plain && !found.eq_ignore_ascii_case(owner(APP_ID))).then_some(found)
}

/// 그 사람의 이름으로 나온 설치 프로그램이 이 앱을 설치한 폴더. 제거한 뒤에도 남아 있다.
fn installed_in(owner: &str) -> Option<PathBuf> {
    let key = HSTRING::from(format!(r"{}\{owner}\{}", crate::SOFTWARE, crate::APP_NAME));
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&buf[..size as usize / 2]).trim_end_matches('\0').into())
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// 이 앱의 예전 ID들. 최근에 켠 것부터.
pub fn ids() -> Vec<String> {
    let here = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    let folders = crate::link::local().and_then(|d| std::fs::read_dir(d).ok());
    let mut found: Vec<(SystemTime, String)> = folders.zip(here).into_iter().flat_map(|(folders, here)| {
        folders.flatten().filter_map(move |f| {
            let id = f.file_name().into_string().ok()?;
            installed_in(other_owner(&id, APP_ID)?).filter(|at| same_folder(at, &here))?;
            // 켤 때마다 새로 쓰는 파일
            let used = f.path().join("link.json").metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            Some((used, id))
        })
    }).collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().map(|f| f.1).chain([OLD_ID.into()]).collect()
}

/// 예전 ID로 나간 Firefox 확장 프로그램의 id
pub fn gecko_of(id: &str) -> String {
    match other_owner(id, APP_ID) {
        Some(other) => GECKO_ID.replace(owner(APP_ID), other),
        None => OLD_GECKO_ID.into(),
    }
}

/// 그 확장 프로그램이 예전 것인지
pub fn is_old_gecko(id: &str) -> bool {
    id == OLD_GECKO_ID || other_owner(id, GECKO_ID).is_some()
}

/// 설치 프로그램이 파일을 놓기 전(깔려 있던 앱)과 놓은 뒤(새 앱)에 이 인자로 부른다(windows/hooks.nsh)
pub const SETUP: &str = "--setup";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// 같은 앱 (다른 폴더에 있는 것도)
    Same,
    /// 예전 이름의 앱
    Old,
}

/// 창에 앱 ID를 이름표로 달아 둔다. 나중에 켜진 설치 프로그램이나 새 앱이 이것으로 알아본다.
pub fn mark(h: HWND) {
    let _ = unsafe { SetPropW(h, &HSTRING::from(APP_ID), Some(HANDLE(1 as _))) };
}

/// 창 하나가 어떤 앱의 것인지. 예전 앱은 이름표가 없거나 달라서, 실행 파일의 이름과 그 안에 적힌 제품 이름으로 알아본다.
fn kind(marked: bool, exe: &str, product: impl FnOnce(&str) -> Option<String>) -> Option<Kind> {
    if marked {
        return Some(Kind::Same);
    }
    let named = crate::log::app_name(exe).eq_ignore_ascii_case("taskbar-status.exe");
    (named && product(exe).is_some_and(|p| p == "Taskbar Status" || p == crate::APP_NAME)).then_some(Kind::Old)
}

/// 실행 파일에 적힌 제품 이름
fn product(exe: &str) -> Option<String> {
    let path = HSTRING::from(exe);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        // 적힌 언어마다 글이 따로 있다. 첫 번째 언어의 것을 읽는다.
        if !VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut at, &mut len).as_bool() || len < 4 {
            return None;
        }
        let [lang, page] = at.cast::<[u16; 2]>().read_unaligned();
        let name = HSTRING::from(format!(r"\StringFileInfo\{lang:04x}{page:04x}\ProductName"));
        if !VerQueryValueW(data.as_ptr().cast(), &name, &mut at, &mut len).as_bool() || len == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(at.cast::<u16>(), len as usize);
        Some(String::from_utf16_lossy(text).trim_end_matches('\0').into())
    }
}

/// 켜져 있는 다른 상태창 앱들을 끈다. which가 None이면 같은 앱과 예전 앱 모두.
pub fn close(which: Option<Kind>) {
    let mut found: HashMap<u32, (HWND, Kind)> = HashMap::new();
    let windows = crate::quit::all_windows(None);
    for &h in &windows {
        let pid = crate::quit::pid_of(h);
        if pid == unsafe { GetCurrentProcessId() } || crate::quit::class(h) != "Tauri Window" {
            continue;
        }
        let marked = !unsafe { GetPropW(h, &HSTRING::from(APP_ID)) }.is_invalid();
        let exe = crate::audio::path(pid).unwrap_or_default();
        let Some(kind) = kind(marked, &exe, product) else { continue };
        // 정보 창처럼 이름표가 없는 창이 있어도, 하나라도 있으면 같은 앱이다
        let app = found.entry(pid).or_insert((h, kind));
        if kind == Kind::Same {
            app.1 = kind;
        }
    }
    for (pid, (h, kind)) in found {
        if which.is_none_or(|w| w == kind) {
            // 이 말을 알아듣는 것은 상태창이 아니라 Tauri의 보이지 않는 창이다
            end(pid, windows.iter().copied().find(|&w| crate::quit::pid_of(w) == pid && crate::quit::class(w) == "Tao Thread Event Target").unwrap_or(h));
        }
    }
}

/// Windows의 다시 시작 관리자가 설치 전에 앱을 닫을 때 보내는 것과 같은 말로 부탁한다. 알림 영역 아이콘까지 치우고 끝난다.
/// 대답이 없으면 끝낸다. 관리자 권한으로 켠 앱은 닫을 수 없다.
fn end(pid: u32, h: HWND) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) else { return };
        let _ = PostMessageW(Some(h), WM_ENDSESSION, WPARAM(1), LPARAM(ENDSESSION_CLOSEAPP as isize));
        if WaitForSingleObject(p, 5000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(p, 0);
            WaitForSingleObject(p, 2000);
        }
        let _ = CloseHandle(p);
    }
}

fn ours(exe: &str) -> bool {
    kind(false, exe, product).is_some()
}

/// 브라우저가 띄운 중계(link.rs의 host)를 끝낸다. 창이 없어 닫으라는 말을 듣지 못하고, 그대로 두면 설치 프로그램이 파일을 바꾸려고
/// 30초를 기다린다. 옮기던 말은 다시 연결될 때 새로 보내므로 잃는 것이 없다.
fn end_relays() {
    for p in crate::appicon::processes() {
        if p.pid == std::process::id() || !crate::audio::path(p.pid).is_some_and(|exe| ours(&exe)) {
            continue;
        }
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, p.pid) else { continue };
            let _ = TerminateProcess(h, 0);
            WaitForSingleObject(h, 2000);
            let _ = CloseHandle(h);
        }
    }
}

/// 켜져 있던 상태창을 모두 끄고 자동 시작을 옮긴다. 설치 프로그램은 이 뒤에 예전 앱을 지우고 새 앱을 켠다.
pub fn setup() {
    close(None);
    end_relays();
    if let Ok(exe) = std::env::current_exe() {
        take_over_autostart(&crate::autostart::Startup::default(), &exe);
    }
}

pub fn take_over_autostart(startup: &crate::autostart::Startup, exe: &Path) {
    ids().iter().for_each(|id| startup.take_over(id, exe));
}

/// 설정 파일이 아직 없으면 예전 앱의 것을 복사해 온다. path: 새 앱의 settings.json
/// ids: 예전 ID들. 앞의 것부터 찾는다.
pub fn bring_settings(path: &Path, ids: &[String]) {
    let Some(dir) = path.parent().filter(|_| !path.exists()) else { return };
    let Some(old) = ids.iter().map(|id| dir.with_file_name(id).join("settings.json")).find(|f| f.is_file()) else { return };
    // 복사하다 꺼져도 반쪽 파일이 설정이 되지 않게, 옆에 쓰고 이름을 바꾼다
    let part = path.with_extension("json.new");
    let _ = std::fs::create_dir_all(dir);
    if std::fs::copy(&old, &part).is_ok() {
        let _ = std::fs::rename(&part, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Registry::{REG_SZ, RegDeleteTreeW, RegSetKeyValueW};

    #[test]
    fn knows_the_old_app_from_others() {
        for name in ["Taskbar Status", crate::APP_NAME] {
            let product = |_: &str| Some(name.to_string());
            assert_eq!(kind(false, r"C:\Users\a\AppData\Local\Taskbar Status\taskbar-status.exe", product), Some(Kind::Old));
            assert_eq!(kind(false, r"D:\Taskbar-Status.exe", product), Some(Kind::Old));
        }
        // 이름표가 있으면 실행 파일 이름과 상관없이 같은 앱이다
        assert_eq!(kind(true, r"C:\any\before-x.exe", |_| None), Some(Kind::Same));
        for other in ["", r"C:\taskbar-status\other.exe", r"C:\x\my-taskbar-status.exe", r"C:\x\taskbar-status.exe.bak"] {
            assert_eq!(kind(false, other, |_| Some("Taskbar Status".into())), None, "{other}");
        }
        // 실행 파일 이름만 같은 남의 프로그램은 끄지 않는다
        for name in [None, Some("Server Status"), Some("")] {
            assert_eq!(kind(false, r"C:\x\taskbar-status.exe", |_| name.map(String::from)), None, "{name:?}");
        }
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(product(&format!(r"{windows}\explorer.exe")).is_some_and(|p| p.contains("Windows")));
        assert_eq!(product(r"C:\없는 파일.exe"), None);
    }

    /// 예전 설치 프로그램이 적어 둔 설치 폴더
    fn installed(owner: &str, at: &Path) {
        let value: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
        let key = HSTRING::from(format!(r"{}\{owner}\{}", crate::SOFTWARE, crate::APP_NAME));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, None, REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32) }.ok().unwrap();
    }

    /// 공개 전에 앱 ID의 이름 부분이 바뀌었다. 이 폴더에 깔렸던 것만 예전 것으로 본다.
    #[test]
    fn knows_earlier_ids_only_by_where_they_were_installed() {
        let local = crate::link::local().unwrap();
        let _ = std::fs::remove_dir_all(&local);
        let here = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        assert_eq!(ids(), [OLD_ID]);
        let name = |owner: &str| format!("io.github.{owner}.taskbarstatus");
        let now = APP_ID.split('.').nth(2).unwrap();
        for owner in ["tsbfirst", "tsbsecond", "tsbfork", "tsbnokey", "tsb.dots", "", now] {
            std::fs::create_dir_all(local.join(name(owner))).unwrap();
        }
        for other in ["io.github.tsbfirst.other", "com.tsbfirst.taskbarstatus", "io.github.tsbfirst.taskbarstatus.bak"] {
            std::fs::create_dir_all(local.join(other)).unwrap();
        }
        // 대소문자가 다르게 적혀 있어도 같은 폴더다
        installed("tsbfirst", Path::new(&here.to_string_lossy().to_uppercase()));
        installed("tsbsecond", &here);
        installed(now, &here);
        // 이름만 같은 다른 앱(누가 고쳐서 따로 낸 것 등)은 자기 폴더에 있다
        installed("tsbfork", &here.with_file_name("Somewhere Else"));
        std::fs::write(local.join(name("tsbfirst")).join("link.json"), "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(local.join(name("tsbsecond")).join("link.json"), "{}").unwrap();
        assert_eq!(ids(), [name("tsbsecond"), name("tsbfirst"), OLD_ID.into()], "최근에 켠 것부터");
        assert_eq!((gecko_of(&name("tsbfirst")).as_str(), gecko_of(OLD_ID).as_str()), ("taskbar-status@tsbfirst.github.io", crate::OLD_GECKO_ID));
        assert!(is_old_gecko(&gecko_of(OLD_ID)) && is_old_gecko(&gecko_of(&name("tsbfirst"))));
        assert!(!is_old_gecko(env!("GECKO_ID")) && !is_old_gecko("someone@tsbfirst.github.io") && !is_old_gecko(""));
        std::fs::remove_dir_all(&local).unwrap();
        // 시험 자리에는 진짜 설치 기록이 없으므로 모두 지워도 된다
        for owner in ["tsbfirst", "tsbsecond", "tsbfork", now] {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"{}\{owner}", crate::SOFTWARE))) };
        }
    }

    #[test]
    fn newest_settings_win() {
        let root = std::env::temp_dir().join(format!("tsb-newest-{}", std::process::id()));
        let put = |id: &str, mode: &str| {
            std::fs::create_dir_all(root.join(id)).unwrap();
            std::fs::write(root.join(id).join("settings.json"), format!(r#"{{ "mode": "{mode}" }}"#)).unwrap();
        };
        let new = root.join(APP_ID).join("settings.json");
        let ids: Vec<String> = ["second", "first", "oldest"].map(String::from).into();
        put("oldest", "A");
        put("first", "B");
        // 가장 최근 것에 설정 파일이 없으면 그 전 것
        bring_settings(&new, &ids);
        assert_eq!(crate::read_settings(&new).mode, "B");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn settings_come_along_once() {
        let root = std::env::temp_dir().join(format!("tsb-old-{}", std::process::id()));
        let (new, old) = (root.join(APP_ID).join("settings.json"), root.join(OLD_ID).join("settings.json"));
        // 예전 앱이 없던 PC
        bring_settings(&new, &[OLD_ID.into()]);
        assert!(!root.exists(), "아무것도 만들지 않는다");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        // 0.2.0-beta.6이 쓴 파일과 0.1.x가 쓴 파일
        let beta6 = r#"{ "mode": "A", "place": "widget", "nudge": 8, "desk_pos": [3180, 1954], "widget_pos": [-20, 62], "show_idle": false, "log": true, "lang": "en",
            "hidden": [{ "app": "Spotify.exe", "name": "Spotify" }] }"#;
        for (text, want) in [(beta6, ("A", "widget", 8, false, "en", 1)), (r#"{ "mode": "B", "place": "desk", "nudge": -16 }"#, ("B", "desk", -16, true, "auto", 0))] {
            std::fs::write(&old, text).unwrap();
            bring_settings(&new, &[OLD_ID.into()]);
            let s = crate::read_settings(&new);
            assert_eq!((s.mode.as_str(), s.place.as_str(), s.nudge, s.show_idle, s.lang.as_str(), s.hidden.len()), want);
            assert_eq!(std::fs::read_to_string(&old).unwrap(), text, "예전 파일은 그대로");
            assert_eq!(std::fs::read_dir(new.parent().unwrap()).unwrap().count(), 1);
            // 새 앱에서 바꾼 뒤에는 다시 덮어쓰지 않는다
            crate::write_settings(&new, &crate::Settings { mode: "C".into(), ..Default::default() });
            bring_settings(&new, &[OLD_ID.into()]);
            assert_eq!(crate::read_settings(&new).mode, "C");
            std::fs::remove_dir_all(new.parent().unwrap()).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
