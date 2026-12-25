//! 출력 장치의 앱별 세션만 사용한다. 미디어 ID를 확실히 연결하지 못하면 조절하지 않는다.
use serde::Serialize;
use windows::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, S_FALSE, S_OK},
    Media::Audio::*,
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::Com::{CLSCTX_ALL, CoCreateInstance},
    System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    },
};
use windows::core::{BOOL, Interface, PWSTR};

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Volume {
    pub level: u8,
    pub muted: bool,
}

#[derive(Clone)]
pub struct Source {
    id: String,
    path: Option<String>,
    pub name: Option<String>,
    pub browser: bool,
    /// Firefox에서 갈라져 나온 브라우저인지
    pub gecko: bool,
}

impl Source {
    pub fn resolve(id: &str) -> Self {
        let path = if id.contains('!') {
            None
        } else {
            crate::appicon::exe_path(id)
        };
        let exe = path
            .as_deref()
            .and_then(|p| p.rsplit('\\').next())
            .unwrap_or(id);
        let known = crate::browsers::identify(path.as_deref().unwrap_or(id));
        let (browser, gecko) = (known.is_some(), known.as_ref().is_some_and(|b| b.gecko));
        let name = known.map(|b| b.name).or_else(|| {
            path.as_ref()
                .map(|_| without_exe(exe).to_owned())
                .or_else(|| crate::appicon::store_name(id))
        });
        Self {
            id: id.into(),
            path,
            name,
            browser,
            gecko,
        }
    }

    /// Microsoft Store 앱이면 패키지 이름
    pub fn package(&self) -> Option<&str> {
        self.id.split_once('!').map(|(p, _)| p)
    }

    /// 같은 브라우저인지. 미디어 세션과 확장 프로그램이 알려 주는 앱 ID의 모양이 서로 다르다.
    pub fn same(&self, other: &Source) -> bool {
        self.id.eq_ignore_ascii_case(&other.id)
            || matches!((&self.path, &other.path), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
    }

    /// 확장이 연결된 브라우저의 미디어 세션일 수 있는지. 앱 ID에서 실행 파일을 알아내지 못한 것은 다른 앱이라고
    /// 단정할 수 없다. 그럴 때는 부르는 쪽에서 탭 제목까지 맞는지 본다.
    pub fn may_be(&self, browser: &Source) -> bool {
        self.same(browser) || (self.path.is_none() && !self.id.contains('!'))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn exe(&self) -> Option<&str> {
        self.path.as_deref()
    }

    fn matches(&self, owner: &Owner) -> bool {
        if self.id.contains('!') {
            return owner
                .aumid
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(&self.id));
        }
        self.path
            .as_ref()
            .is_some_and(|p| p.eq_ignore_ascii_case(&owner.path))
    }

    fn controls<'a>(&self, sessions: &'a [Stream]) -> impl Iterator<Item = &'a Stream> {
        sessions.iter().filter(|s| self.matches(&s.owner))
    }

    pub fn read(&self, sessions: &[Stream]) -> Option<Volume> {
        // 같은 브라우저에서 여러 세션이 열리면 사용 중인 세션의 값부터 보여 준다.
        let mut controls: Vec<_> = self.controls(sessions).collect();
        if controls.iter().any(|s| s.active) {
            controls.retain(|s| s.active);
        }
        controls
            .into_iter()
            .filter_map(|s| s.read())
            .reduce(|a, b| Volume {
                level: a.level.max(b.level),
                muted: a.muted && b.muted,
            })
    }

    pub fn set(&self, sessions: &[Stream], level: Option<u8>, muted: Option<bool>) -> bool {
        if level.is_some_and(|v| v > 100) || (level.is_none() && muted.is_none()) {
            return false;
        }
        change_all(self.controls(sessions), |stream| unsafe {
            if let Some(l) = level {
                stream.volume.SetMasterVolume(l as f32 / 100., std::ptr::null())?;
            }
            match muted {
                Some(m) => stream.volume.SetMute(m, std::ptr::null()),
                None => Ok(()),
            }
        })
    }

    /// 이 앱의 프로세스인지
    pub fn owns(&self, pid: u32) -> bool {
        owner(pid).is_some_and(|o| self.matches(&o))
    }

    /// 실행 중인 이 앱의 프로세스들
    pub fn processes(&self) -> Vec<u32> {
        let all = crate::appicon::processes().into_iter().map(|p| p.pid);
        all.filter(|pid| self.owns(*pid)).collect()
    }

    /// 이 앱의 보이는 창과 제목. 브라우저의 창 제목은 지금 보는 탭의 제목이다.
    pub fn windows(&self) -> Vec<(HWND, String)> {
        struct Search<'a> {
            source: &'a Source,
            found: Vec<(HWND, String)>,
        }
        unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
            unsafe {
                let search = &mut *(param.0 as *mut Search);
                if !IsWindowVisible(hwnd).as_bool() {
                    return BOOL(1);
                }
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if owner(pid).is_some_and(|o| search.source.matches(&o)) {
                    let mut buf = [0u16; 1024];
                    let n = GetWindowTextW(hwnd, &mut buf);
                    let title = String::from_utf16_lossy(&buf[..n as usize]);
                    search.found.push((hwnd, title));
                }
                BOOL(1)
            }
        }
        let mut query = Search { source: self, found: Vec::new() };
        unsafe {
            let _ = EnumWindows(Some(visit), LPARAM(std::ptr::addr_of_mut!(query) as isize));
        }
        query.found
    }

    // 인터넷 조회 없이, 해당 브라우저 창 제목에서 재생 중인 영상과 사이트가 모두 일치할 때만.
    pub fn youtube(&self, title: &str) -> bool {
        self.browser
            && !title.trim().is_empty()
            && self.windows().iter().any(|(_, window)| youtube_title(window, title))
    }
}

/// 하나가 안 되어도 나머지는 바꾼다. 하나라도 바꿨으면 true.
fn change_all<T>(list: impl Iterator<Item = T>, change: impl Fn(T) -> windows::core::Result<()>) -> bool {
    list.fold(false, |changed, one| change(one).is_ok() || changed)
}

/// 일을 맡은 스레드에서 Windows 기능을 쓰기 전에 부른다. 빠뜨리면 처음 쓰는 스레드에서만 아이콘이나 창 찾기가 실패한다.
pub fn com_ready() {
    unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
}

/// 실행 파일 이름에서 .exe를 뗀다. .EXE로 적는 프로그램도 있다.
pub fn without_exe(file: &str) -> &str {
    match file.len().checked_sub(4).and_then(|at| file.split_at_checked(at)) {
        Some((name, end)) if end.eq_ignore_ascii_case(".exe") => name,
        _ => file,
    }
}

pub fn youtube_title(window: &str, title: &str) -> bool {
    let window = window
        .strip_prefix('(')
        .and_then(|s| s.split_once(") "))
        .filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(window, |(_, s)| s);
    window
        .strip_prefix(title)
        .and_then(|s| s.strip_prefix(" - YouTube"))
        .is_some_and(|s| {
            s.is_empty() || s.starts_with(" — ") || s.starts_with(" - ") || s.starts_with(" Music")
        })
}

struct Owner {
    path: String,
    aumid: Option<String>,
}

fn owner(pid: u32) -> Option<Owner> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let path =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n)
                .ok()
                .map(|_| String::from_utf16_lossy(&buf[..n as usize]));
        n = buf.len() as u32;
        let aumid = GetApplicationUserModelId(h, &mut n, Some(PWSTR(buf.as_mut_ptr())))
            .is_ok()
            .then(|| String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize]));
        let _ = CloseHandle(h);
        Some(Owner { path: path?, aumid })
    }
}

/// 프로세스의 실행 파일 경로
pub fn path(pid: u32) -> Option<String> {
    owner(pid).map(|o| o.path)
}

/// Store 앱 프로세스의 앱 ID
pub fn app_id(pid: u32) -> Option<String> {
    owner(pid)?.aumid
}

/// 지금 소리를 내보내는 프로세스들
pub fn sounding() -> Vec<u32> {
    streams().iter().filter(|s| s.active).map(|s| s.pid).collect()
}

/// 이 프로세스를 띄운 프로그램의 앱 ID나 경로. 브라우저가 cmd.exe를 거쳐 띄우기도 해서 몇 단계 올라가 본다.
pub fn launcher() -> Option<String> {
    let parents = crate::appicon::processes();
    let mut pid = std::process::id();
    for _ in 0..4 {
        pid = parents.iter().find(|p| p.pid == pid)?.parent;
        let owner = owner(pid)?;
        if !owner.path.to_ascii_lowercase().ends_with("\\cmd.exe") {
            return Some(owner.aumid.unwrap_or(owner.path));
        }
    }
    None
}

pub struct Stream {
    pid: u32,
    owner: Owner,
    active: bool,
    volume: ISimpleAudioVolume,
}

impl Stream {
    fn read(&self) -> Option<Volume> {
        unsafe {
            let level = (self.volume.GetMasterVolume().ok()? * 100.).round() as u8;
            let muted = self.volume.GetMute().ok()?.as_bool();
            Some(Volume { level, muted })
        }
    }

    fn from(session: IAudioSessionControl) -> Option<Self> {
        unsafe {
            let control: IAudioSessionControl2 = session.cast().ok()?;
            let state = control.GetState().ok()?;
            if state == AudioSessionStateExpired || control.IsSystemSoundsSession() != S_FALSE {
                return None;
            }
            // GetProcessId 래퍼는 여러 프로세스가 공유하는 세션의 성공 코드까지 Ok로 바꾼다.
            // 소유자가 한 프로세스인 경우(S_OK)에만 PID를 믿는다.
            let mut pid = 0;
            if (control.vtable().GetProcessId)(control.as_raw(), &mut pid) != S_OK {
                return None;
            }
            Some(Self {
                pid,
                owner: owner(pid)?,
                active: state == AudioSessionStateActive,
                volume: session.cast().ok()?,
            })
        }
    }
}

/// COM MTA로 초기화된 미디어 스레드에서만 사용한다. 장치가 바뀌면 다음 조회 때 다시 찾는다.
pub fn streams() -> Vec<Stream> {
    let mut out = Vec::new();
    unsafe {
        let Ok(devices): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return out;
        };
        let Ok(outputs) = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return out;
        };
        for i in 0..outputs.GetCount().unwrap_or(0) {
            let Ok(device) = outputs.Item(i) else {
                continue;
            };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = manager.GetSessionEnumerator() else {
                continue;
            };
            for j in 0..list.GetCount().unwrap_or(0) {
                if let Some(stream) = list.GetSession(j).ok().and_then(Stream::from) {
                    out.push(stream);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

    #[test]
    fn site_requires_both_title_and_site() {
        assert!(youtube_title("(168) 영상 - YouTube — Zen Browser", "영상"));
        assert!(youtube_title("영상 - YouTube - Google Chrome", "영상"));
        assert!(!youtube_title("다른 영상 - YouTube — Zen Browser", "영상"));
        assert!(!youtube_title("영상 - YouTubeX - Google Chrome", "영상"));
    }

    #[test]
    fn exact_identity_only() {
        let source = Source {
            id: "Chrome".into(),
            path: Some(r"C:\Chrome\chrome.exe".into()),
            name: None,
            browser: true,
            gecko: false,
        };
        let owner = |s: &str| Owner {
            path: s.into(),
            aumid: None,
        };
        assert!(source.matches(&owner(r"c:\chrome\CHROME.EXE")));
        assert!(!source.matches(&owner(r"C:\other\chrome.exe")));
        assert!(!source.matches(&owner(r"C:\Chrome\chrome_helper.exe")));
        let packaged = Source::resolve("Vendor_123!Music");
        assert!(!packaged.matches(&owner(r"C:\Music.exe")));
        assert!(packaged.matches(&Owner {
            path: String::new(),
            aumid: Some("Vendor_123!Music".into())
        }));
        assert!(!source.set(&[], Some(23), None));
    }

    /// 앱이 소리를 여러 갈래로 낼 때, 그중 하나가 막 없어졌어도 나머지는 조절된다
    #[test]
    fn one_gone_output_does_not_stop_the_others() {
        let run = |list: &[bool]| {
            let done = std::cell::Cell::new(0);
            let ok = change_all(list.iter(), |ok| {
                done.set(done.get() + *ok as u32);
                ok.then_some(()).ok_or(windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED.into())
            });
            (ok, done.get())
        };
        assert_eq!(run(&[false, true, true]), (true, 2));
        assert_eq!(run(&[true, false]), (true, 1));
        assert_eq!(run(&[false, false]), (false, 0));
        assert_eq!(run(&[]), (false, 0));
    }

    #[test]
    fn name_comes_without_the_extension() {
        assert_eq!(["foobar2000.exe", "GOM64.EXE", "a.exe.Exe", "exe", "이름"].map(without_exe), ["foobar2000", "GOM64", "a.exe", "exe", "이름"]);
    }

    #[test]
    fn unresolved_session_may_belong_to_linked_browser() {
        let source = |id: &str, path: Option<&str>| Source {
            id: id.into(),
            path: path.map(String::from),
            name: None,
            browser: false,
            gecko: false,
        };
        let linked = source(r"C:\New\new.exe", Some(r"C:\New\new.exe"));
        assert!(source("NewBrowser", Some(r"c:\new\NEW.exe")).may_be(&linked));
        assert!(source("NewBrowser.X1Y2", None).may_be(&linked));
        // 다른 프로그램인 것이 분명하면 아니다
        assert!(!source("Spotify", Some(r"C:\Spotify\Spotify.exe")).may_be(&linked));
        assert!(!source("Vendor.Music_1!App", None).may_be(&linked));
    }

    #[test]
    #[ignore = "Windows 출력 장치에 테스트 전용 무음 세션을 만든다"]
    fn isolated_volume() {
        use windows::Win32::System::Com::CoCreateGuid;
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let output = devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .unwrap();
            let client: IAudioClient = output.Activate(CLSCTX_ALL, None).unwrap();
            let format = client.GetMixFormat().unwrap();
            let result = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_NOPERSIST,
                1_000_000,
                0,
                format,
                Some(&CoCreateGuid().unwrap()),
            );
            windows::Win32::System::Com::CoTaskMemFree(Some(format.cast()));
            result.unwrap();
            let v: ISimpleAudioVolume = client.GetService().unwrap();
            let source = Source::resolve(std::env::current_exe().unwrap().to_str().unwrap());
            let streams = streams();
            assert_eq!(source.controls(&streams).count(), 1);
            assert!(source.set(&streams, Some(37), Some(false)));
            assert!((v.GetMasterVolume().unwrap() - 0.37).abs() < 0.001);
            assert!(source.set(&streams, None, Some(true)));
            assert!(v.GetMute().unwrap().as_bool());
            assert!(!source.set(&streams, Some(101), None));
            assert!(source.set(&streams, None, Some(false)));
            assert_eq!(
                source.read(&streams),
                Some(Volume {
                    level: 37,
                    muted: false
                })
            );
        }
    }

    #[test]
    #[ignore = "Windows에서 실행 중인 미디어의 연결 상태를 읽기만 한다"]
    fn live_read() {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
        let sessions = streams();
        let list = Manager::RequestAsync()
            .unwrap()
            .join()
            .unwrap()
            .GetSessions()
            .unwrap();
        for i in 0..list.Size().unwrap() {
            let session = list.GetAt(i).unwrap();
            let id = session.SourceAppUserModelId().unwrap().to_string();
            let source = Source::resolve(&id);
            let title = session
                .TryGetMediaPropertiesAsync()
                .unwrap()
                .join()
                .unwrap()
                .Title()
                .unwrap()
                .to_string();
            println!(
                "name={:?} icon={} youtube={} controls={} volume={:?}",
                source.name,
                crate::appicon::get(&id).is_some(),
                source.youtube(&title),
                source.controls(&sessions).count(),
                source.read(&sessions)
            );
        }
    }
}
