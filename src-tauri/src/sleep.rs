//! 잠들기 타이머. 정한 시간이 지나면 재생 중인 미디어를 한 번 일시정지한다 (멈추는 일은 media.rs의 반복이 한다).
//! 저장하지 않으므로 앱을 다시 켜면 사라진다.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Sleep(Mutex<Option<Timer>>);

#[derive(Clone, Copy)]
struct Timer {
    /// 메뉴에서 고른 값
    minutes: u32,
    until: Instant,
}

impl Sleep {
    /// after 뒤에 멈추게 한다. minutes가 0이면 끈다.
    pub fn set(&self, minutes: u32, after: Duration, now: Instant) {
        *self.0.lock().unwrap() = (minutes > 0).then(|| Timer { minutes, until: now + after });
    }

    /// 켜져 있으면 (고른 값, 남은 시간)
    pub fn left(&self, now: Instant) -> Option<(u32, Duration)> {
        self.0.lock().unwrap().map(|t| (t.minutes, t.until.saturating_duration_since(now)))
    }

    /// 시간이 다 됐는지. 다 됐다고 한 번만 알려 주고 꺼진다.
    pub fn due(&self, now: Instant) -> bool {
        self.0.lock().unwrap().take_if(|t| now >= t.until).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_once() {
        let (s, t0) = (Sleep::default(), Instant::now());
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        assert!(!s.due(at(9999)) && s.left(t0).is_none(), "처음에는 꺼져 있다");
        s.set(15, Duration::from_secs(900), t0);
        assert_eq!(s.left(at(60)), Some((15, Duration::from_secs(840))));
        assert!(!s.due(at(899)));
        assert!(s.due(at(900)) && !s.due(at(901)) && s.left(at(901)).is_none());
        // 다시 고르면 처음부터 센다
        s.set(15, Duration::from_secs(900), t0);
        s.set(30, Duration::from_secs(1800), at(600));
        assert!(!s.due(at(2399)) && s.due(at(2400)));
        // 끄기. 늦게 확인해도(PC가 자고 있었어도) 남은 시간은 0 아래로 가지 않는다.
        s.set(15, Duration::from_secs(900), t0);
        assert_eq!(s.left(at(5000)), Some((15, Duration::ZERO)));
        s.set(0, Duration::ZERO, at(10));
        assert!(!s.due(at(5000)));
    }
}
