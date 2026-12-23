//! 문제 기록. 메뉴의 ‘문제 기록 남기기’를 켰을 때만 %TEMP%\taskbar-status.log에 짧게 적는다(기본은 꺼짐).
//! 재생 제목, 사이트 주소, 파일 이름, 사용자 폴더 이름은 적지 않는다. 창은 종류(클래스 이름)만, 프로그램은 실행 파일 이름만 적는다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
const MAX: u64 = 64 * 1024;

pub fn path() -> PathBuf {
    std::env::temp_dir().join("taskbar-status.log")
}

/// 켜거나 끈다. 켜면 버전과 Windows 빌드를 먼저 적는다.
pub fn enable(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on && on {
        log(&format!("on version={} windows={}", env!("CARGO_PKG_VERSION"), windows_build()));
    }
}

pub fn log(msg: &str) {
    write_if(ON.load(Ordering::Relaxed), &path(), msg);
}

/// 앱이 비정상으로 꺼지면 코드의 어느 줄이었는지 적는다. 오류 문구에는 재생 제목이 섞일 수 있어 적지 않는다.
pub fn watch_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(at) = info.location() {
            log(&panic_line(at.file(), at.line()));
        }
        before(info);
    }));
}

fn windows_build() -> u32 {
    #[cfg(windows)]
    return crate::taskprog::windows_build().unwrap_or(0);
    #[cfg(not(windows))]
    0
}

fn write_if(on: bool, path: &Path, msg: &str) {
    if on {
        write(path, msg);
    }
}

/// 64KB를 넘으면 새로 쓴다
fn write(path: &Path, msg: &str) {
    use std::io::Write;
    let fresh = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).write(true).append(!fresh).truncate(fresh).open(path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let _ = writeln!(f, "{t} {msg}");
    }
}

/// 앱 ID가 전체 경로면 사용자 폴더 이름이 섞일 수 있어 실행 파일 이름만 남긴다
pub fn app_name(app_id: &str) -> &str {
    app_id.rsplit(['\\', '/']).next().unwrap_or_default()
}

/// 비정상 종료 한 줄
fn panic_line(file: &str, line: u32) -> String {
    format!("panic {}:{line}", app_name(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("tsb-log-{name}-{}.log", std::process::id()));
            let _ = std::fs::remove_file(&p);
            Temp(p)
        }
        fn text(&self) -> String {
            std::fs::read_to_string(&self.0).unwrap_or_default()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn nothing_is_written_until_turned_on() {
        let t = Temp::new("off");
        write_if(false, &t.0, "a");
        assert!(!t.0.exists());
        write_if(true, &t.0, "b");
        assert!(t.text().ends_with(" b\n"), "{}", t.text());
        assert!(!ON.load(Ordering::Relaxed), "켠 적이 없으면 꺼져 있다");
    }

    #[test]
    fn starts_over_when_it_gets_long() {
        let t = Temp::new("long");
        for i in 0..2000 {
            write_if(true, &t.0, &format!("{i} {}", "x".repeat(80)));
        }
        let text = t.text();
        assert!(text.len() as u64 <= MAX + 200, "{}", text.len());
        assert!(text.contains(" 1999 ") && !text.contains(" 0 x"));
    }

    #[test]
    fn names_only_the_program() {
        assert_eq!(app_name(r"C:\Users\someone\AppData\Local\Player\player.exe"), "player.exe");
        assert_eq!(app_name("C:/Users/someone/player.exe"), "player.exe");
        assert_eq!(app_name("Spotify.exe"), "Spotify.exe");
        assert_eq!(app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify");
        // 만든 사람 PC의 폴더 이름도 남기지 않는다
        assert_eq!(panic_line(r"C:\Users\someone\.cargo\registry\src\serde-1.0\src\de.rs", 12), "panic de.rs:12");
        assert_eq!(panic_line("src/media.rs", 7), "panic media.rs:7");
    }
}
