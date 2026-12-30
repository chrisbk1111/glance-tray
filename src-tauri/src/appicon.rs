//! 미디어 세션 앱 ID로 실제 앱 아이콘을 가져온다.
//! - 스토어(패키지) 앱: AppInfo의 로고 (PNG 바이트)
//! - 일반 데스크톱 앱(예: "Spotify.exe", "Chrome"): 실행 중인 프로세스의 exe 경로를 찾아
//!   셸이 쓰는 아이콘을 64px 비트맵으로 받아온다 (RGBA 원본 바이트)

use windows::ApplicationModel::AppInfo;
use windows::Foundation::Size;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{CloseHandle, SIZE};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HGDIOBJ, ReleaseDC,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Shell::{
    IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::HSTRING;

pub enum Icon {
    /// 그대로 data URL로 쓸 수 있는 이미지 바이트와 MIME
    Encoded(String, Vec<u8>),
    /// 가로·세로와 RGBA(알파 곱하기 전) 픽셀
    Rgba(u32, u32, Vec<u8>),
}

pub fn get(app_id: &str) -> Option<Icon> {
    if app_id.contains('!') {
        if let Some(i) = packaged(app_id) {
            return Some(i);
        }
    }
    // 브라우저에서 앱으로 설치한 사이트. 바로 가기가 여는 것은 브라우저라, 그 파일의 아이콘은 이 앱의 것이 아니다.
    if app_id.contains("._crx_") {
        if let Some(i) = shell_icon(&in_menu(app_id)) {
            return Some(i);
        }
    }
    let path = exe_path(app_id)?;
    shell_icon(&path)
}

fn packaged(app_id: &str) -> Option<Icon> {
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(app_id)).ok()?;
    let logo = info.DisplayInfo().ok()?.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok()?;
    let stream = logo.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 2_000_000 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size as u32).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(Icon::Encoded("image/png".into(), buf))
}

/// Store 앱("패키지!App")이 Windows에 등록한 이름. 읽지 못하면 패키지 이름에서 알아볼 수 있는 부분을 쓴다.
pub fn store_name(app_id: &str) -> Option<String> {
    let (package, _) = app_id.split_once('!')?;
    let shown = AppInfo::GetFromAppUserModelId(&HSTRING::from(app_id))
        .and_then(|info| info.DisplayInfo()?.DisplayName())
        .map(|name| name.to_string().trim().to_owned());
    shown.ok().filter(|name| !name.is_empty()).or_else(|| package_name(package))
}

/// 시작 메뉴에서 이 앱 ID의 자리
fn in_menu(app_id: &str) -> String {
    format!(r"shell:AppsFolder\{app_id}")
}

/// 시작 메뉴에 나오는 이름
pub fn menu_name(app_id: &str) -> Option<String> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(in_menu(app_id)), None).ok()?;
        let raw = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        name.ok().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty())
    }
}

/// "18496Starpine.Screenbox_rm8wvch11q4my" → "Screenbox"
fn package_name(package: &str) -> Option<String> {
    let name = package.split('_').next()?.rsplit('.').find(|s| !s.is_empty())?;
    Some(name.to_owned())
}

/// "Spotify.exe", "Chrome", "MSEdge", "C:\...\foo.exe" 같은 앱 ID에서 실행 중인 exe의 전체 경로를 찾는다.
pub fn exe_path(app_id: &str) -> Option<String> {
    // Firefox·Zen은 실행 파일명 대신 설치 위치별 ID를 쓴다. Windows의 실제 바로 가기를 따른다.
    let app_id = app_id.strip_suffix(";PrivateBrowsingAUMID").unwrap_or(app_id);
    if crate::audio::is_webview(app_id) {
        return crate::audio::webview_app();
    }
    if !app_id.is_empty() && !app_id.contains(['\\', '/', '!', ':']) {
        if let Some(path) = shortcut_target(app_id) {
            return Some(path);
        }
    }
    if app_id.starts_with('{') && app_id.contains('\\') {
        return shortcut_target(app_id).or_else(|| in_known_folder(app_id)).filter(|p| std::path::Path::new(p).is_file());
    }
    if app_id.contains('\\') {
        return app_id.to_ascii_lowercase().ends_with(".exe").then(|| app_id.to_owned());
    }
    let tail = app_id.rsplit(['\\', '!']).next().unwrap_or(app_id).to_lowercase();
    let want = if tail.ends_with(".exe") { tail } else { format!("{tail}.exe") };
    let all = processes();
    let running = |fits: &dyn Fn(&str) -> bool| {
        let pids = all.iter().filter(|p| fits(&p.name)).map(|p| p.pid);
        only_one(pids.filter_map(crate::audio::path))
    };
    let found = running(&|name| name.to_lowercase() == want);
    if found.is_some() || app_id.contains('!') {
        return found;
    }
    // 창에 적힌 앱 ID로 찾고, 적어 두지 않은 프로그램은 이름으로 찾는다
    only_one(crate::quit::windows_of(app_id).into_iter().filter_map(crate::audio::path))
        .or_else(|| running(&|name| named_after(app_id, name)))
}

/// 모두 같은 파일이면 그 경로. 같은 이름의 실행 파일이 여러 위치에 있으면 임의로 하나를 고르지 않는다.
pub fn only_one(paths: impl Iterator<Item = String>) -> Option<String> {
    let mut found: Option<String> = None;
    for path in paths {
        if found.as_ref().is_some_and(|p| !p.eq_ignore_ascii_case(&path)) {
            return None;
        }
        found = Some(path);
    }
    found
}

/// "com.회사.RiotClient"처럼 지은 ID의 마지막 이름이 실행 파일 이름(Riot Client.exe)과 같은지. 띄어쓰기와 기호는 보지 않는다.
/// 짧은 이름(app 등)은 상관없는 프로그램과 겹치기 쉬워 믿지 않는다.
fn named_after(app_id: &str, exe: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let Some((_, last)) = app_id.rsplit_once('.') else { return false };
    let last = plain(last);
    last.chars().count() >= 5 && last == plain(crate::audio::without_exe(exe))
}

/// Program Files 등에 깔린 앱의 ID는 "{폴더의 GUID}\Atlas\atlas.exe" 꼴이다. 시작 메뉴에 없는 것은 폴더를 직접 찾는다.
fn in_known_folder(app_id: &str) -> Option<String> {
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let (guid, rest) = app_id.strip_prefix('{')?.split_once("}\\")?;
    let guid = windows::core::GUID::try_from(guid).ok()?;
    unsafe {
        let raw = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
        let folder = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        Some(format!("{}\\{rest}", folder.ok()?)).filter(|p| p.to_ascii_lowercase().ends_with(".exe"))
    }
}

pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// 실행 파일 이름 (예: "chrome.exe")
    pub name: String,
}

pub fn processes() -> Vec<Process> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            out.push(Process { pid: e.th32ProcessID, parent: e.th32ParentProcessID, name });
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn shortcut_target(id: &str) -> Option<String> {
    unsafe {
        let name = HSTRING::from(in_menu(id));
        let item: IShellItem2 = SHCreateItemFromParsingName(&name, None).ok()?;
        let raw = item.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        path.ok().filter(|s| s.to_ascii_lowercase().ends_with(".exe"))
    }
}

const E_PENDING: windows::core::HRESULT = windows::core::HRESULT(0x8000_000Au32 as i32);

/// Windows는 아이콘을 아직 읽는 중이면 E_PENDING으로 답한다(켠 지 얼마 안 되어 여러 개를 한꺼번에 물을 때). 그러면 조금 뒤에 다시 묻는다.
fn when_ready<T>(ask: impl Fn() -> windows::core::Result<T>) -> windows::core::Result<T> {
    for _ in 0..20 {
        match ask() {
            Err(e) if e.code() == E_PENDING => std::thread::sleep(std::time::Duration::from_millis(50)),
            answer => return answer,
        }
    }
    ask()
}

fn shell_icon(path: &str) -> Option<Icon> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let hbm = when_ready(|| factory.GetImage(SIZE { cx: 64, cy: 64 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)).ok()?;
        let obj = HGDIOBJ(hbm.0);
        let mut bm = BITMAP::default();
        let got = GetObjectW(obj, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut _));
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            let _ = DeleteObject(obj);
            return None;
        }
        let (w, h) = (bm.bmWidth as u32, bm.bmHeight as u32);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // 위에서 아래로
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, hbm, 0, h, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(obj);
        if lines == 0 {
            return None;
        }
        // BGRA(알파 곱해짐) → RGBA(알파 안 곱함). 알파가 전부 0이면 불투명한 아이콘으로 본다.
        let has_alpha = px.chunks(4).any(|p| p[3] != 0);
        for p in px.chunks_mut(4) {
            let (b, g, r, a) = (p[0], p[1], p[2], if has_alpha { p[3] } else { 255 });
            let un = |c: u8| if a == 0 || a == 255 { c } else { ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
            p[0] = un(r);
            p[1] = un(g);
            p[2] = un(b);
            p[3] = a;
        }
        Some(Icon::Rgba(w, h, px))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_an_icon_that_is_not_ready() {
        use windows::Win32::Foundation::E_FAIL;
        let run = |answers: &[Result<u8, windows::core::HRESULT>]| {
            let asked = std::cell::Cell::new(0);
            let got = when_ready(|| {
                asked.set(asked.get() + 1);
                answers[(asked.get() - 1).min(answers.len() - 1)].map_err(Into::into)
            });
            (got.map_err(|e| e.code()), asked.get())
        };
        assert_eq!(run(&[Err(E_PENDING), Err(E_PENDING), Ok(7)]), (Ok(7), 3));
        assert_eq!(run(&[Err(E_FAIL), Ok(7)]), (Err(E_FAIL), 1), "없는 아이콘은 기다리지 않는다");
        assert_eq!(run(&[Err(E_PENDING)]).0, Err(E_PENDING), "끝없이 기다리지 않는다");
    }

    /// 시작 메뉴의 앱 넷 중 하나는 ID가 이 꼴이다. 진짜 경로로 여기면 아이콘도 없고 끄기도 안 된다.
    #[test]
    fn finds_programs_by_known_folder() {
        crate::audio::com_ready();
        let system = std::env::var("SystemRoot").unwrap() + r"\System32\";
        // FOLDERID_System. 메모장은 시작 메뉴에 이 ID로 없을 수 있어 폴더로 찾는다.
        let id = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe";
        for found in [exe_path(id), in_known_folder(id)] {
            assert_eq!(found.map(|p| p.to_lowercase()), Some(format!("{system}cmd.exe").to_lowercase()));
        }
        assert!(matches!(get(id), Some(Icon::Rgba(..))));
        for bad in [r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\없는 앱.exe", r"{00000000-0000-0000-0000-000000000000}\cmd.exe", r"{이상함}\cmd.exe", r"{\cmd.exe", "{}"] {
            assert_eq!(exe_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn finds_programs_by_the_last_part_of_the_id() {
        assert!(named_after("com.riotgames.RiotGames.RiotClient", "Riot Client.exe"));
        for (id, exe) in [("com.riotgames.RiotGames.RiotClient", "RiotClientServices.exe"), ("com.some.app", "app.exe"), ("RiotClient", "Riot Client.exe"), ("a.b.", ".exe")] {
            assert!(!named_after(id, exe), "{id} {exe}");
        }
        let paths = |all: &[&str]| only_one(all.iter().map(|s| s.to_string()));
        assert_eq!(paths(&[r"C:\a\x.exe", r"c:\A\X.exe"]).as_deref(), Some(r"c:\A\X.exe"));
        assert_eq!((paths(&[r"C:\a\x.exe", r"C:\b\x.exe"]), paths(&[])), (None, None));
    }

    #[test]
    fn store_app_is_never_called_app() {
        for (id, name) in [
            ("18496Starpine.Screenbox_rm8wvch11q4my!App", "Screenbox"),
            ("Vendor.Missing.MusicBox_0000000000000!App", "MusicBox"),
            ("SingleName_0000000000000!App", "SingleName"),
        ] {
            assert_eq!(package_name(id.split_once('!').unwrap().0).as_deref(), Some(name));
        }
        // 설치되지 않은 앱이라 Windows에 이름이 없다
        assert_eq!(store_name("Vendor.Missing.MusicBox_0000000000000!App").as_deref(), Some("MusicBox"));
        assert_eq!(store_name("Spotify.exe"), None);
    }

    #[test]
    fn reads_names_from_the_start_menu() {
        crate::audio::com_ready();
        // Windows에 늘 있는 앱
        assert!(menu_name("Microsoft.Windows.Explorer").is_some_and(|n| !n.contains("Microsoft.Windows")));
        assert_eq!(menu_name("Chrome._crx_nothing"), None);
    }
}
