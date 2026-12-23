//! 작업 표시줄이 밝은지 어두운지.
//!
//! Windows는 앱 모드와 Windows 모드를 따로 고를 수 있고, 웹 화면(prefers-color-scheme)은 앱 모드만 안다.
//! 작업 표시줄 안의 상태창은 바탕이 비치므로 Windows 모드를 따라야 글자가 보인다. 색은 index.html의 #pill.on-light, #pill.on-dark가 정한다.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{HSTRING, Owned, w};

pub struct Theme(HSTRING);

impl Default for Theme {
    fn default() -> Self {
        Self(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize".into())
    }
}

impl Theme {
    /// "light" 또는 "dark"
    pub fn taskbar(&self) -> &'static str {
        let (mut light, mut size) = (0u32, 4u32);
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &self.0, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut light).cast()), Some(&mut size)) };
        // 값이 없는 Windows(1903 이전)의 작업 표시줄은 늘 어둡다
        if r == ERROR_SUCCESS && light != 0 { "light" } else { "dark" }
    }

    /// 바뀔 때마다 changed를 부르며 계속 기다린다. 처음에도 한 번 부른다.
    pub fn watch(&self, mut changed: impl FnMut()) -> windows::core::Result<()> {
        unsafe {
            let mut key = Owned::new(HKEY::default());
            RegOpenKeyExW(HKEY_CURRENT_USER, &self.0, None, KEY_NOTIFY, &mut *key).ok()?;
            let event = Owned::new(CreateEventW(None, false, false, None)?);
            let mut told = "";
            loop {
                // 알림을 먼저 걸고 읽는다. 그 사이에 바뀐 것을 놓치지 않게.
                RegNotifyChangeKeyValue(*key, false, REG_NOTIFY_CHANGE_LAST_SET, Some(*event), true).ok()?;
                let now = self.taskbar();
                if now != told {
                    told = now;
                    changed();
                }
                WaitForSingleObject(*event, INFINITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;
    use windows::Win32::System::Registry::{REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegDeleteTreeW, RegSetKeyValueW};

    /// 진짜 색 설정을 건드리지 않는 시험용 자리
    struct Test(String);
    impl Test {
        fn new(case: &str) -> Self {
            Self(format!(r"Software\taskbar-status-test-{}-{case}", std::process::id()))
        }
        fn theme(&self) -> Theme {
            Theme(self.0.as_str().into())
        }
        fn put(&self, name: &str, kind: REG_VALUE_TYPE, value: &[u8]) {
            let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str()), &HSTRING::from(name), kind.0, Some(value.as_ptr().cast()), value.len() as u32) };
            assert_eq!(r, ERROR_SUCCESS);
        }
        fn set(&self, name: &str, value: u32) {
            self.put(name, REG_DWORD, &value.to_le_bytes());
        }
    }
    impl Drop for Test {
        fn drop(&mut self) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str())) };
        }
    }

    #[test]
    fn reads_windows_mode_not_app_mode() {
        let t = Test::new("mode");
        for (apps, system, taskbar) in [(1, 0, "dark"), (0, 1, "light"), (1, 1, "light"), (0, 0, "dark")] {
            t.set("AppsUseLightTheme", apps);
            t.set("SystemUsesLightTheme", system);
            assert_eq!(t.theme().taskbar(), taskbar, "앱 {apps}, Windows {system}");
        }
    }

    /// Windows 모드가 생기기 전(1903 이전)의 작업 표시줄은 늘 어둡다
    #[test]
    fn is_dark_when_unknown() {
        let t = Test::new("unknown");
        assert_eq!(t.theme().taskbar(), "dark", "자리가 없음");
        t.set("AppsUseLightTheme", 1);
        assert_eq!(t.theme().taskbar(), "dark", "값이 없음");
        t.put("SystemUsesLightTheme", REG_SZ, &[b'1', 0, 0, 0]);
        assert_eq!(t.theme().taskbar(), "dark", "숫자가 아님");
    }

    #[test]
    fn tells_only_when_the_taskbar_changes() {
        let t = Test::new("watch");
        t.set("SystemUsesLightTheme", 0);
        let (tx, rx) = channel();
        let theme = t.theme();
        let watcher = std::thread::spawn(move || {
            let read = Theme(theme.0.clone());
            theme.watch(|| tx.send(read.taskbar()).unwrap())
        });
        let next = || rx.recv_timeout(Duration::from_secs(5));
        assert_eq!(next(), Ok("dark"), "처음");
        for (value, taskbar) in [(1, "light"), (0, "dark"), (1, "light")] {
            t.set("SystemUsesLightTheme", value);
            assert_eq!(next(), Ok(taskbar));
        }
        // 앱 모드나 강조 색만 바뀌면 알리지 않는다
        t.set("AppsUseLightTheme", 0);
        t.set("ColorPrevalence", 1);
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
        // 볼 수 없게 되면 돌지 않고 끝난다
        drop(t);
        while rx.recv_timeout(Duration::from_secs(5)).is_ok() {}
        assert!(watcher.join().unwrap().is_err());
    }
}
