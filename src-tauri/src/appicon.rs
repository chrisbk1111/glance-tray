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
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{
    IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::{HSTRING, PWSTR};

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

/// "18496Starpine.Screenbox_rm8wvch11q4my" → "Screenbox"
fn package_name(package: &str) -> Option<String> {
    let name = package.split('_').next()?.rsplit('.').find(|s| !s.is_empty())?;
    Some(name.to_owned())
}

/// "Spotify.exe", "Chrome", "MSEdge", "C:\...\foo.exe" 같은 앱 ID에서 실행 중인 exe의 전체 경로를 찾는다.
pub fn exe_path(app_id: &str) -> Option<String> {
    // Firefox·Zen은 실행 파일명 대신 설치 위치별 ID를 쓴다. Windows의 실제 바로 가기를 따른다.
    let app_id = app_id.strip_suffix(";PrivateBrowsingAUMID").unwrap_or(app_id);
    if !app_id.is_empty() && !app_id.contains(['\\', '/', '!', ':']) {
        if let Some(path) = shortcut_target(app_id) {
            return Some(path);
        }
    }
    if app_id.contains('\\') {
        return app_id.to_ascii_lowercase().ends_with(".exe").then(|| app_id.to_owned());
    }
    let tail = app_id.rsplit(['\\', '!']).next().unwrap_or(app_id).to_lowercase();
    let want = if tail.ends_with(".exe") { tail } else { format!("{tail}.exe") };
    let mut found: Option<String> = None;
    for p in processes().into_iter().filter(|p| p.name.to_lowercase() == want) {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.pid) else { continue };
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(h);
            if !ok {
                continue;
            }
            let path = String::from_utf16_lossy(&buf[..n as usize]);
            // 같은 이름의 실행 파일이 여러 위치에 있으면 임의로 하나를 고르지 않는다.
            if found.as_ref().is_some_and(|p| !p.eq_ignore_ascii_case(&path)) {
                return None;
            }
            found = Some(path);
        }
    }
    found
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
        let name = HSTRING::from(format!(r"shell:AppsFolder\{id}"));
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
}
