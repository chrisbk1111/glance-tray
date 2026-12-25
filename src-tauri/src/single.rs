//! 앱을 하나만 켜 두기.
//!
//! 두 번 켜면 상태창이 겹치고 link.json도 새로 써서 확장 프로그램 연결이 갈라진다.
//! 이름 있는 뮤텍스를 앱이 끝날 때까지 갖고 있어, 나중에 켠 쪽이 먼저 켜진 앱을 알아본다.

use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

/// 같은 Windows 로그인 안에서만 통하는 이름
fn name_of(id: &str) -> String {
    format!(r"Local\{id}.app")
}

/// 갖고 있는 동안 다른 쪽의 claim이 None이 된다
pub struct Only(Option<HANDLE>);

impl Drop for Only {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            let _ = unsafe { CloseHandle(h) };
        }
    }
}

/// HANDLE은 포인터라 정적으로 두지 못한다. 갖고만 있다가 닫으므로 어느 스레드에서 닫아도 된다.
struct Held(#[allow(dead_code)] Option<[Only; 2]>);
unsafe impl Send for Held {}
static HELD: Mutex<Held> = Mutex::new(Held(None));

/// 이 앱이 유일하면 끝날 때까지 자리를 갖는다. 이미 켜져 있으면 false
pub fn hold() -> bool {
    let both = take(&name_of(crate::APP_ID), &name_of(crate::OLD_ID), || crate::old::close(Some(crate::old::Kind::Old)));
    let first = both.is_some();
    HELD.lock().unwrap().0 = both;
    first
}

/// 스스로 다시 켤 때 새 앱이 들어올 수 있게 자리를 내준다
pub fn release() {
    HELD.lock().unwrap().0 = None;
}

/// 이 앱의 자리와 예전 이름의 자리를 함께 갖는다. 예전 앱이 켜져 있으면 닫고, 나중에 켜지는 예전 앱은 자리가 찬 것을 보고 스스로 꺼진다.
/// 예전 앱을 닫지 못하면(관리자 권한으로 켬) 상태창이 두 개 뜨지 않게 이쪽이 물러난다.
fn take(new: &str, old: &str, close_old: impl FnOnce()) -> Option<[Only; 2]> {
    // 방금 끈 앱은 창이 사라진 뒤에도 잠깐 자리를 갖고 있다. 바로 다시 켰을 때 말없이 꺼지지 않게 조금 기다려 본다.
    let own = (0..15).find_map(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        claim(new)
    })?;
    close_old();
    for _ in 0..80 {
        if let Some(old) = claim(old) {
            return Some([own, old]);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    None
}

/// 먼저 켜진 앱이 있으면 None. 뮤텍스를 만들 수 없는 다른 문제라면 앱이 아예 안 켜지는 것보다 나으므로 그냥 켠다.
fn claim(name: &str) -> Option<Only> {
    match unsafe { CreateMutexW(None, false, &HSTRING::from(name)) } {
        Ok(h) => {
            let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            let only = Only(Some(h));
            (!taken).then_some(only)
        }
        // 관리자 권한으로 켜진 앱의 뮤텍스는 열 수 없다. 있다는 뜻이므로 켜진 것으로 본다.
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => None,
        Err(_) => Some(Only(None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::{
        ACL, ACL_REVISION, InitializeAcl, InitializeSecurityDescriptor, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
        SetSecurityDescriptorDacl,
    };

    /// 켜져 있는 실제 앱과 겹치지 않는 시험용 이름
    fn name(case: &str) -> String {
        format!(r"Local\taskbar-status-test-{}-{case}", std::process::id())
    }

    #[test]
    fn second_launch_is_refused_while_first_is_running() {
        let name = name("held");
        let _first = claim(&name).expect("처음 켠 쪽은 켜져야 한다");
        assert!(claim(&name).is_none());
    }

    #[test]
    fn can_launch_again_after_quitting() {
        let name = name("again");
        let first = claim(&name);
        assert!(claim(&name).is_none());
        drop(first);
        assert!(claim(&name).is_some());
    }

    #[test]
    fn old_app_gives_way_and_stays_away() {
        let (new, old) = (name("new"), name("old"));
        // 예전 앱이 켜져 있으면 닫고 들어간다. 자리는 조금 늦게 빌 수도 있다.
        let running = Held(claim(&old).map(|o| [o, Only(None)]));
        let both = take(&new, &old, || {
            std::thread::spawn(move || {
                let running = running;
                std::thread::sleep(std::time::Duration::from_millis(300));
                drop(running);
            });
        }).expect("예전 앱이 꺼지면 켜져야 한다");
        // 나중에 켜지는 예전 앱과 두 번째 새 앱은 물러난다. 두 번째 새 앱은 아무것도 닫지 않는다.
        assert!(claim(&old).is_none());
        assert!(take(&new, &old, || panic!("닫으면 안 된다")).is_none());
        drop(both);
        // 닫지 못하면 새 앱이 물러나고 자리도 남기지 않는다
        let _stuck = claim(&old).unwrap();
        assert!(take(&new, &old, || ()).is_none());
        assert!(claim(&new).is_some());
    }

    /// 끄자마자 다시 켜면 꺼지는 중인 앱이 아직 자리를 갖고 있을 수 있다
    #[test]
    fn waits_for_an_app_that_is_just_quitting() {
        let (new, old) = (name("quitting"), name("quitting-old"));
        let running = Held(claim(&new).map(|o| [o, Only(None)]));
        std::thread::spawn(move || {
            let running = running;
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(running);
        });
        assert!(take(&new, &old, || ()).is_some());
    }

    /// 관리자 권한으로 켠 앱의 뮤텍스는 보통 권한으로 열 수 없다. 그래도 켜져 있는 것으로 봐야 한다.
    #[test]
    fn refused_when_running_app_cannot_be_opened() {
        let name = name("denied");
        let mut acl = ACL::default();
        let mut sd = SECURITY_DESCRIPTOR::default();
        let psd = PSECURITY_DESCRIPTOR(&raw mut sd as _);
        // 아무에게도 허락하지 않는 빈 목록
        let _held = unsafe {
            InitializeAcl(&mut acl, size_of::<ACL>() as u32, ACL_REVISION).unwrap();
            InitializeSecurityDescriptor(psd, 1).unwrap();
            SetSecurityDescriptorDacl(psd, true, Some(&acl), false).unwrap();
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: psd.0, bInheritHandle: false.into() };
            CreateMutexW(Some(&sa), false, &HSTRING::from(&name)).unwrap()
        };
        assert!(claim(&name).is_none());
    }
}
