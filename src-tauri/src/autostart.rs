//! Windows를 시작할 때 켜기.
//!
//! HKCU의 Run 값 하나로 한다. 작업 관리자의 '시작 앱'에서 끄면 Windows는 Run 값을 두고 StartupApproved에만 적어 두므로 둘 다 본다.
//! 기본은 꺼짐이고, 알림 영역 메뉴에서 고를 때만 등록한다.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::core::HSTRING;

/// 제거 프로그램(windows/hooks.nsh)도 같은 이름을 쓴다
const NAME: &str = crate::APP_ID;

pub struct Startup {
    name: HSTRING,
    run: HSTRING,
    approved: HSTRING,
}

impl Default for Startup {
    fn default() -> Self {
        Self::under(&format!(r"{}\Microsoft\Windows\CurrentVersion", crate::SOFTWARE))
    }
}

impl Startup {
    fn under(root: &str) -> Self {
        Self { name: NAME.into(), run: format!(r"{root}\Run").into(), approved: format!(r"{root}\Explorer\StartupApproved\Run").into() }
    }

    /// 같은 자리의 다른 이름
    fn named(&self, name: &str) -> Self {
        Self { name: name.into(), run: self.run.clone(), approved: self.approved.clone() }
    }

    /// 다음에 로그인하면 정말 켜지는지
    pub fn enabled(&self) -> bool {
        self.registered().is_some() && !self.turned_off()
    }

    /// 메뉴에서 직접 고른 것이므로, 켤 때는 작업 관리자에서 끈 표시도 함께 지운다
    pub fn set(&self, on: bool, exe: &Path) {
        if on {
            self.write(exe);
        } else {
            self.remove(&self.run);
        }
        self.remove(&self.approved);
    }

    /// 예전 이름으로 등록된 것을 이 앱으로 옮긴다. 작업 관리자에서 꺼 둔 것은 옮기지 않고 지우기만 한다.
    pub fn take_over(&self, old: &str, exe: &Path) {
        let old = self.named(old);
        if old.registered().is_none() || exe.starts_with(std::env::temp_dir()) {
            return;
        }
        if old.enabled() && self.registered().is_none() {
            self.set(true, exe);
            if self.registered().is_none() {
                return;     // 쓰지 못했으면 예전 것이라도 남긴다
            }
        }
        old.remove(&old.run);
        old.remove(&old.approved);
    }

    /// 앱을 옮긴 뒤 처음 켰으면 등록된 위치를 바로잡는다. 켜기·끄기는 바꾸지 않는다.
    /// 등록된 앱이 그 자리에 있으면 이 exe는 다른 사본이므로 건드리지 않는다. 임시 폴더에서 켠 사본과 이름이 다른 exe(백업, 시험용)도 마찬가지다.
    pub fn repair(&self, exe: &Path) {
        let Some(old) = self.registered() else { return };
        if !old.exists() && old.file_name() == exe.file_name() && !exe.starts_with(std::env::temp_dir()) {
            self.write(exe);
        }
    }

    fn registered(&self) -> Option<PathBuf> {
        let mut buf = [0u16; 1024];
        let n = self.read(&self.run, RRF_RT_REG_SZ, buf.as_mut_ptr().cast(), size_of_val(&buf))? / 2;
        let value = String::from_utf16_lossy(&buf[..n]);
        let value = value.trim_end_matches('\0').trim();
        // "C:\…\앱.exe" 인자. 우리는 늘 따옴표로 묶어 쓴다.
        let path = value.strip_prefix('"').map_or(value, |v| v.split('"').next().unwrap_or(v));
        (!path.is_empty()).then(|| path.into())
    }

    /// StartupApproved: 첫 바이트가 홀수면 꺼 둔 것
    fn turned_off(&self) -> bool {
        let mut buf = [0u8; 64];
        self.read(&self.approved, RRF_RT_REG_BINARY, buf.as_mut_ptr().cast(), buf.len()).is_some_and(|n| n > 0 && buf[0] & 1 == 1)
    }

    fn write(&self, exe: &Path) {
        let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
        let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.run, &self.name, REG_SZ.0, Some(value.as_ptr().cast()), size_of_val(&value[..]) as u32) };
    }

    fn read(&self, key: &HSTRING, kind: windows::Win32::System::Registry::REG_ROUTINE_FLAGS, to: *mut core::ffi::c_void, size: usize) -> Option<usize> {
        let mut size = size as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, &self.name, kind, None, Some(to), Some(&mut size)) };
        (r == ERROR_SUCCESS).then_some(size as usize)
    }

    fn remove(&self, key: &HSTRING) {
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &self.name) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    /// 진짜 Run 자리를 건드리지 않는 시험용 자리
    struct Test(Startup, String);
    impl Test {
        fn new(case: &str) -> Self {
            let root = format!(r"Software\taskbar-status-test-{}-{case}", std::process::id());
            Self(Startup::under(&root), root)
        }
        fn task_manager(&self, first: u8) {
            self.task_manager_for(NAME, first);
        }
        fn task_manager_for(&self, name: &str, first: u8) {
            let mut value = [0u8; 12];
            value[0] = first;
            let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.0.approved, &HSTRING::from(name), REG_BINARY.0, Some(value.as_ptr().cast()), 12) };
            assert_eq!(r, ERROR_SUCCESS);
        }
        fn raw(&self, value: &str) {
            let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
            let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.0.run, &HSTRING::from(NAME), REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32) };
            assert_eq!(r, ERROR_SUCCESS);
        }
    }
    impl Drop for Test {
        fn drop(&mut self) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.1.as_str())) };
        }
    }

    /// 있는 파일과 없는 파일 (임시 폴더가 아닌 곳)
    fn here(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
    }

    #[test]
    fn off_until_chosen_and_follows_the_menu() {
        let t = Test::new("menu");
        assert!(!t.0.enabled());
        let exe = here("한글 폴더 & 빈칸").join("taskbar-status.exe");
        t.0.set(true, &exe);
        assert!(t.0.enabled());
        assert_eq!(t.0.registered(), Some(exe.clone()));
        t.0.set(false, &exe);
        assert!(!t.0.enabled() && t.0.registered().is_none());
    }

    #[test]
    fn respects_task_manager() {
        let t = Test::new("taskmgr");
        let exe = here("Cargo.toml");
        t.0.set(true, &exe);
        for (first, on) in [(3, false), (2, true), (7, false), (6, true), (1, false)] {
            t.task_manager(first);
            assert_eq!(t.0.enabled(), on, "{first}");
        }
        // 앱을 켜는 것만으로는 되살아나지 않는다
        t.0.repair(&exe);
        assert!(!t.0.enabled());
        // 메뉴에서 직접 고르면 켜진다
        t.0.set(true, &exe);
        assert!(t.0.enabled());
    }

    #[test]
    fn repairs_only_a_moved_app() {
        let t = Test::new("repair");
        let (gone, now) = (here("옛 자리").join("Cargo.toml"), here("Cargo.toml"));
        // 등록한 적이 없으면 켜도 등록하지 않는다
        t.0.repair(&now);
        assert!(t.0.registered().is_none());
        t.0.set(true, &gone);
        // 임시 폴더의 사본, 이름이 다른 백업 exe
        t.0.repair(&std::env::temp_dir().join("x").join("Cargo.toml"));
        t.0.repair(&here("before-Cargo.toml"));
        assert_eq!(t.0.registered(), Some(gone.clone()));
        t.0.repair(&now);
        assert_eq!(t.0.registered(), Some(now.clone()));
        // 등록된 앱이 제자리에 있으면 다른 폴더의 빌드가 가로채지 않는다
        t.0.repair(&here("다른 폴더").join("Cargo.toml"));
        assert_eq!(t.0.registered(), Some(now.clone()));
        // 옮겨도 작업 관리자에서 끈 것은 그대로
        t.0.set(true, &gone);
        t.task_manager(3);
        t.0.repair(&now);
        assert_eq!((t.0.registered(), t.0.enabled()), (Some(now), false));
    }

    /// 예전 이름으로 켜지던 것을 이어받는다. 둘 다 등록되어 로그인할 때 두 번 켜지는 일은 없다.
    #[test]
    fn takes_over_from_the_old_name() {
        let exe = here("Cargo.toml");
        // (예전에 등록함, 작업 관리자에서 끔, 새 이름으로 이미 등록함) → 켜지는지
        for (i, (had, off, already, on)) in [(true, false, false, true), (true, true, false, false), (false, false, false, false), (true, false, true, true)].into_iter().enumerate() {
            let t = Test::new(&format!("old{i}"));
            let old = t.0.named("com.example.old");
            if had { old.set(true, &here("옛 자리").join("taskbar-status.exe")) }
            if off { t.task_manager_for("com.example.old", 3) }
            if already { t.0.set(true, &here("build.rs")) }
            t.0.take_over("com.example.old", &exe);
            t.0.take_over("com.example.old", &exe);
            assert_eq!(t.0.enabled(), on, "{i}");
            assert!(old.registered().is_none() && !old.turned_off(), "{i}: 예전 값이 남았다");
            if on { assert_eq!(t.0.registered(), Some(if already { here("build.rs") } else { exe.clone() })) }
        }
        // 임시 폴더에서 켠 사본은 가로채지 않는다
        let t = Test::new("oldtemp");
        let old = t.0.named("com.example.old");
        old.set(true, &exe);
        t.0.take_over("com.example.old", &std::env::temp_dir().join("taskbar-status.exe"));
        assert!(old.enabled() && !t.0.enabled());
    }

    #[test]
    fn reads_values_written_by_others() {
        let t = Test::new("raw");
        for (value, path) in [(r#""C:\a b\x.exe" --quiet"#, Some(r"C:\a b\x.exe")), (r"C:\plain\x.exe", Some(r"C:\plain\x.exe")), ("", None), ("\"", None)] {
            t.raw(value);
            assert_eq!(t.0.registered(), path.map(PathBuf::from), "{value}");
        }
        t.raw(&format!("\"{}\"", "x".repeat(3000)));
        assert_eq!(t.0.registered(), None);
    }
}
