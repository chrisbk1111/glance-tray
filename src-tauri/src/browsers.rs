//! 어느 브라우저인지와, 그 브라우저가 방문 기록·아이콘을 두는 곳.
//!
//! 이름표를 끝없이 늘리는 대신 브라우저가 스스로 지키는 규칙을 따른다. 그래서 베타·Canary 같은 다른 채널과
//! 목록에 없는 브라우저도 대부분 된다.
//! - Chromium 계열: "회사\제품\Application\실행파일"로 설치되고, 자료는 %LOCALAPPDATA%\회사\제품\User Data에 있다.
//! - Firefox 계열: 설치 폴더의 application.ini에 자료 폴더 이름이 적혀 있다.
//! - 목록에 없는 실행 파일은 Windows에 웹 브라우저로 등록돼 있을 때만 브라우저로 본다.

use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{HKEY, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW};
use windows::core::{HSTRING, PWSTR};

#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    pub name: String,
    /// Firefox에서 갈라져 나온 브라우저인지
    pub gecko: bool,
}

/// (실행 파일, 이름, Firefox 계열)
const KNOWN: [(&str, &str, bool); 11] = [
    ("chrome", "Chrome", false),
    ("msedge", "Edge", false),
    ("brave", "Brave", false),
    ("vivaldi", "Vivaldi", false),
    ("opera", "Opera", false),
    ("whale", "Whale", false),
    ("firefox", "Firefox", true),
    ("zen", "Zen", true),
    ("waterfox", "Waterfox", true),
    ("librewolf", "LibreWolf", true),
    ("floorp", "Floorp", true),
];

/// app: 실행 파일 경로나 이름, Microsoft Store 앱이면 앱 ID
pub fn identify(app: &str) -> Option<Browser> {
    let lower = app.to_ascii_lowercase();
    if app.contains('!') {
        // Arc는 같은 이름의 다른 프로그램이 있어 Store 앱일 때만 믿는다
        let (name, gecko) = if lower.starts_with("thebrowsercompany.arc_") {
            ("Arc", false)
        } else if lower.starts_with("mozilla.firefox") || lower.starts_with("mozilla.mozillafirefox") {
            let channel = lower.split('_').next().unwrap_or_default();
            let of = |s: &str| channel.ends_with(s);
            (if of("nightly") { "Firefox Nightly" } else if of("beta") { "Firefox Beta" } else { "Firefox" }, true)
        } else {
            return None;
        };
        return Some(Browser { name: name.into(), gecko });
    }
    let exe = lower.rsplit('\\').next().unwrap_or_default();
    let exe = exe.strip_suffix(".exe").unwrap_or(exe);
    let Some((_, name, gecko)) = KNOWN.iter().find(|(e, ..)| *e == exe) else { return registered(app) };
    let folder = folders(app).rev().find(|f| !f.eq_ignore_ascii_case("Application")).unwrap_or_default();
    let name = match (*name, folder) {
        ("Chrome", "Chromium") => "Chromium".into(),
        ("Opera", "Opera GX") => folder.into(),
        ("Firefox", "Firefox Nightly" | "Firefox Developer Edition") => folder.into(),
        _ => format!("{name}{}", if *gecko { "" } else { channel(folder) }),
    };
    Some(Browser { name, gecko: *gecko })
}

/// "Chrome SxS", "Brave-Browser-Beta" 같은 설치 폴더 이름의 채널
fn channel(folder: &str) -> &'static str {
    match folder.rsplit([' ', '-']).next() {
        Some("Beta") => " Beta",
        Some("Dev") => " Dev",
        Some("SxS") => " Canary",
        Some("Nightly") => " Nightly",
        _ => "",
    }
}

/// 실행 파일이 든 폴더들, 바깥쪽부터
fn folders(exe: &str) -> impl DoubleEndedIterator<Item = &str> {
    exe.rsplit_once('\\').map_or("", |(dir, _)| dir).split('\\')
}

/* ---------- 자료 폴더 ---------- */

/// 프로필 폴더들의 위 폴더. 방문 기록과 아이콘 DB는 프로필마다 하나씩 있다.
pub fn data_roots(exe: &str, gecko: bool) -> Vec<PathBuf> {
    let env = |k| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    if gecko {
        let ini = Path::new(exe).with_file_name("application.ini");
        let folder = std::fs::read_to_string(ini).ok().and_then(|ini| gecko_folder(&ini));
        return folder.map(|f| env("APPDATA").join(f).join("Profiles")).into_iter().collect();
    }
    chromium_roots(exe, &env("LOCALAPPDATA"), &env("APPDATA"))
}

/// 없을 수도 있는 후보를 모두 돌려준다
fn chromium_roots(exe: &str, local: &Path, roaming: &Path) -> Vec<PathBuf> {
    let file = exe.rsplit('\\').next().unwrap_or_default().to_ascii_lowercase();
    if file == "opera.exe" {
        // Opera만 자료를 다른 곳에 두고, GX·베타 등은 이 안의 폴더로 나뉜다
        let editions = std::fs::read_dir(roaming.join("Opera Software"));
        return editions.map(|l| l.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    }
    let dirs: Vec<_> = folders(exe).collect();
    let places = match dirs[..] {
        [.., company, product, last] if last.eq_ignore_ascii_case("Application") => {
            // Vivaldi와 Chromium은 회사 폴더가 없다
            vec![format!(r"{company}\{product}"), product.to_string()]
        }
        _ => match file.as_str() {
            "chrome.exe" => vec![r"Google\Chrome".to_string()],
            "msedge.exe" => vec![r"Microsoft\Edge".to_string()],
            "brave.exe" => vec![r"BraveSoftware\Brave-Browser".to_string()],
            "vivaldi.exe" => vec!["Vivaldi".to_string()],
            "whale.exe" => vec![r"Naver\Naver Whale".to_string()],
            _ => vec![],
        },
    };
    places.into_iter().map(|p| local.join(p).join("User Data")).collect()
}

/// application.ini에서 %APPDATA% 아래 자료 폴더. Firefox와 같은 순서로 정한다: Profile, 없으면 Vendor\Name.
fn gecko_folder(ini: &str) -> Option<PathBuf> {
    let app = ini.lines().map(str::trim).skip_while(|l| *l != "[App]").skip(1).take_while(|l| !l.starts_with('['));
    let app: Vec<_> = app.filter_map(|l| l.split_once('=')).collect();
    let get = |key: &str| app.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).filter(|v| !v.is_empty());
    let folder = match get("Profile") {
        Some(p) => PathBuf::from(p),
        None => Path::new(get("Vendor").unwrap_or_default()).join(get("Name")?),
    };
    folder.components().all(|c| matches!(c, std::path::Component::Normal(_))).then_some(folder)
}

/* ---------- 설치된 브라우저 ---------- */

pub struct Installed {
    pub browser: Browser,
    pub exe: PathBuf,
    /// 아이콘을 찾을 때 쓰는 이름. Microsoft Store 앱이면 앱 ID, 아니면 실행 파일 경로
    pub app: String,
}

/// 이 PC의 브라우저들. 이름이 같은 것은 하나만, 이름 순서로.
pub fn installed() -> Vec<Installed> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut out: Vec<Installed> = Vec::new();
    let mut add = |browser: Browser, exe: PathBuf, app: &str| {
        if !out.iter().any(|o| o.browser.name == browser.name) {
            out.push(Installed { browser, exe, app: app.into() });
        }
    };
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key in subkeys(root, CLIENTS) {
            let Some(command) = text(root, &format!(r"{CLIENTS}\{key}\shell\open\command")) else { continue };
            let exe = command_exe(&command);
            // Internet Explorer는 확장 프로그램을 쓸 수 없다
            if exe.to_ascii_lowercase().ends_with(r"\iexplore.exe") || !Path::new(exe).is_file() {
                continue;
            }
            if let Some(b) = identify(exe) {
                add(b, exe.into(), exe);
            }
        }
    }
    // Microsoft Store 앱은 위 목록에 없고, 대신 실행용 별명이 있다
    let alias = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join(r"Microsoft\WindowsApps");
    for (file, app) in [("firefox.exe", "Mozilla.Firefox_n80bbvh6b1yt2!App"), ("Arc.exe", "TheBrowserCompany.Arc_ttt1ap7aakyb4!Arc")] {
        let exe = alias.join(file);
        if let (Ok(_), Some(b)) = (exe.symlink_metadata(), identify(app)) {
            add(b, exe, app);
        }
    }
    out.sort_by(|a, b| a.browser.name.cmp(&b.browser.name));
    out
}

/* ---------- 목록에 없는 브라우저 ---------- */

const CLIENTS: &str = r"Software\Clients\StartMenuInternet";

/// Windows의 웹 브라우저 목록(기본 앱 설정에 나오는 것)에 있는 실행 파일인지
fn registered(exe: &str) -> Option<Browser> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    if !exe.contains('\\') {
        return None;
    }
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        subkeys(root, CLIENTS).into_iter().find_map(|key| {
            let key = format!(r"{CLIENTS}\{key}");
            let command = text(root, &format!(r"{key}\shell\open\command"))?;
            if !command_exe(&command).eq_ignore_ascii_case(exe) {
                return None;
            }
            let file = crate::audio::without_exe(exe.rsplit('\\').next()?);
            let name = text(root, &key).filter(|n| !n.is_empty()).unwrap_or(file.to_string());
            Some(Browser { name, gecko: Path::new(exe).with_file_name("application.ini").exists() })
        })
    })
}

/// 등록된 실행 명령에서 실행 파일 경로만
fn command_exe(command: &str) -> &str {
    let command = command.trim();
    command.strip_prefix('"').and_then(|c| c.split('"').next()).unwrap_or(command)
}

fn subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key).is_err() {
            return out;
        }
        let mut name = [0u16; 256];
        for i in 0.. {
            let mut n = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// 키의 기본값
fn text(root: HKEY, path: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let out = Some(buf.as_mut_ptr().cast());
    unsafe { RegGetValueW(root, &HSTRING::from(path), None, RRF_RT_REG_SZ, None, out, Some(&mut size)) }.ok().ok()?;
    let len = buf.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&buf[..len]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이 PC에 있는 것을 읽기만 한다
    #[test]
    fn installed_browsers_can_be_started() {
        let list = installed();
        assert!(list.iter().all(|i| i.exe.symlink_metadata().is_ok() && !i.browser.name.is_empty() && !i.exe.ends_with("iexplore.exe")));
        assert!(list.windows(2).all(|w| w[0].browser.name < w[1].browser.name));
    }

    fn name(app: &str) -> Option<(String, bool)> {
        identify(app).map(|b| (b.name, b.gecko))
    }

    #[test]
    fn knows_browsers_and_their_channels() {
        for (app, want, gecko) in [
            (r"C:\Program Files\Google\Chrome\Application\chrome.exe", "Chrome", false),
            (r"C:\Program Files\Google\Chrome Beta\Application\chrome.exe", "Chrome Beta", false),
            (r"C:\Program Files\Google\Chrome Dev\Application\chrome.exe", "Chrome Dev", false),
            (r"C:\Users\a\AppData\Local\Google\Chrome SxS\Application\chrome.exe", "Chrome Canary", false),
            (r"C:\Users\a\AppData\Local\Chromium\Application\chrome.exe", "Chromium", false),
            (r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", "Edge", false),
            (r"C:\Users\a\AppData\Local\Microsoft\Edge SxS\Application\msedge.exe", "Edge Canary", false),
            (r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", "Brave", false),
            (r"C:\Program Files\BraveSoftware\Brave-Browser-Nightly\Application\brave.exe", "Brave Nightly", false),
            (r"C:\Users\a\AppData\Local\Vivaldi\Application\vivaldi.exe", "Vivaldi", false),
            (r"C:\Program Files\Naver\Naver Whale\Application\whale.exe", "Whale", false),
            (r"C:\Users\a\AppData\Local\Programs\Opera\opera.exe", "Opera", false),
            (r"C:\Users\a\AppData\Local\Programs\Opera GX\opera.exe", "Opera GX", false),
            ("TheBrowserCompany.Arc_ttt1ap7aakyb4!Arc", "Arc", false),
            (r"C:\Program Files\Mozilla Firefox\firefox.exe", "Firefox", true),
            (r"C:\Program Files\Firefox Developer Edition\firefox.exe", "Firefox Developer Edition", true),
            (r"C:\Program Files\Firefox Nightly\firefox.exe", "Firefox Nightly", true),
            ("Mozilla.Firefox_n80bbvh6b1yt2!App", "Firefox", true),
            ("Mozilla.MozillaFirefoxNightly_4gf61r4q480j0!App", "Firefox Nightly", true),
            (r"C:\Program Files\Zen Browser\zen.exe", "Zen", true),
            (r"C:\Program Files\Waterfox\waterfox.exe", "Waterfox", true),
            (r"C:\Program Files\LibreWolf\librewolf.exe", "LibreWolf", true),
            (r"C:\Program Files\Ablaze Floorp\floorp.exe", "Floorp", true),
            ("MSEdge", "Edge", false),
        ] {
            assert_eq!(name(app), Some((want.to_string(), gecko)), "{app}");
        }
    }

    #[test]
    fn other_programs_are_not_browsers() {
        // Arc라는 이름의 다른 프로그램이 있어 Store 앱일 때만 믿는다
        for app in ["Spotify.exe", r"C:\Tools\arc.exe", r"C:\Tools\chrome_helper.exe", "Vendor.Chrome_1!App", ""] {
            assert_eq!(name(app), None, "{app}");
        }
    }

    #[test]
    fn data_folder_follows_install_folder() {
        let (local, roaming) = (Path::new(r"L:\"), Path::new(r"R:\"));
        for (exe, want) in [
            (r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"L:\Google\Chrome\User Data"),
            (r"C:\Users\a\AppData\Local\Google\Chrome SxS\Application\chrome.exe", r"L:\Google\Chrome SxS\User Data"),
            (r"C:\Program Files (x86)\Microsoft\Edge Dev\Application\msedge.exe", r"L:\Microsoft\Edge Dev\User Data"),
            (r"C:\Program Files\BraveSoftware\Brave-Browser-Beta\Application\brave.exe", r"L:\BraveSoftware\Brave-Browser-Beta\User Data"),
            (r"C:\Program Files\Naver\Naver Whale\Application\whale.exe", r"L:\Naver\Naver Whale\User Data"),
            // 회사 폴더 없이 설치되는 것들
            (r"C:\Users\a\AppData\Local\Vivaldi\Application\vivaldi.exe", r"L:\Vivaldi\User Data"),
            (r"C:\Users\a\AppData\Local\Chromium\Application\chrome.exe", r"L:\Chromium\User Data"),
            // 다른 곳에 풀어 쓰는 Chrome도 자료는 원래 자리에 둔다
            (r"D:\apps\googlechrome\current\chrome.exe", r"L:\Google\Chrome\User Data"),
        ] {
            assert!(chromium_roots(exe, local, roaming).contains(&PathBuf::from(want)), "{exe}");
        }
        // 다른 채널의 방문 기록을 섞어 읽지 않는다
        let beta = chromium_roots(r"C:\Program Files\Google\Chrome Beta\Application\chrome.exe", local, roaming);
        assert!(!beta.contains(&PathBuf::from(r"L:\Google\Chrome\User Data")));
    }

    #[test]
    fn opera_keeps_every_edition_under_one_folder() {
        let dir = std::env::temp_dir().join("taskbar-status-test-opera");
        for edition in ["Opera Stable", "Opera GX Stable"] {
            std::fs::create_dir_all(dir.join("Opera Software").join(edition)).unwrap();
        }
        let mut found = chromium_roots(r"C:\Users\a\AppData\Local\Programs\Opera GX\opera.exe", Path::new("L:"), &dir);
        found.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, ["Opera GX Stable", "Opera Stable"].map(|e| dir.join("Opera Software").join(e)));
    }

    #[test]
    fn gecko_folder_is_written_in_application_ini() {
        let folder = |ini: &str| gecko_folder(ini).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(folder("; 설명\r\n[App]\r\nVendor=Mozilla\r\nName=Zen\r\nProfile=zen\r\n").as_deref(), Some("zen"));
        assert_eq!(folder("[App]\nVendor=Mozilla\nName=Firefox\n").as_deref(), Some(r"Mozilla\Firefox"));
        assert_eq!(folder("[App]\nVendor=\nName=LibreWolf\n[Gecko]\nMinVersion=1\n").as_deref(), Some("LibreWolf"));
        assert_eq!(folder("[Gecko]\nName=x\n"), None);
        assert_eq!(folder("[App]\nProfile=..\\..\\x\n"), None);
    }

    #[test]
    fn reads_registered_command() {
        assert_eq!(command_exe(r#""C:\Program Files\Thorium\thorium.exe" --x "y""#), r"C:\Program Files\Thorium\thorium.exe");
        assert_eq!(command_exe(r"C:\Program Files\Internet Explorer\iexplore.exe"), r"C:\Program Files\Internet Explorer\iexplore.exe");
    }
}
