//! Windows 미디어 세션(작업 표시줄 미디어 컨트롤과 같은 정보)에서 재생 정보를 읽고 조작한다.
//! Spotify, 브라우저(YouTube 등) 같은 세션을 전부 읽어 각각 상태창 작업 하나로 보여준다.
//!
//! 화면으로 보내는 이벤트
//! - "media": 0.5초마다 읽는 세션 목록(제목·아티스트·재생 여부·위치). 달라진 것이 없으면 2초마다. Spotify가 맨 앞. 없으면 빈 목록.
//! - "media-art": 세션의 곡이나 그림이 바뀔 때만 앨범 아트(data URL). 큰 문자열을 매번 보내지 않으려고 나눴다.
//! - "media-icon": 처음 보는 앱일 때 한 번 앱 아이콘.
//!
//! 확장 프로그램이 연결된 브라우저는 미디어 세션 대신 확장이 알려 주는 탭들을 쓴다 (link.rs).
//! 탭마다 카드가 하나씩 생기고 음량도 탭마다 따로다.

use crate::audio::{self, Source, Volume};
use crate::link::{self, Link, Tab};
use crate::siteicon::{Finder, Found, Site, host_of, is_youtube, shown_title, title_score, without_count};
use serde::Serialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager as _};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
};
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::RPC_E_TIMEOUT;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::core::AgileReference;

pub enum Cmd {
    Playback { id: Option<String>, action: String, value: Option<f64> },
    Volume { id: String, app_id: String, level: Option<u8>, muted: Option<bool>, seq: u32 },
}

#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct MediaState {
    /// 세션 구분용: 앱 id + 같은 앱 안에서의 번호 (Slots). 확장이 알려 준 탭은 "tab:연결:탭"
    id: String,
    key: String,
    app: String,
    name: Option<String>,
    browser: bool,
    /// 브라우저에서 앱으로 설치한 사이트면 그 브라우저 이름. 음량은 그 브라우저 전체의 것이다.
    within: Option<String>,
    youtube: bool,
    /// 브라우저 미디어의 사이트 (예: "soundcloud.com"). 아이콘은 "site-icon"으로 따로 온다.
    site: Option<String>,
    volume: Option<Volume>,
    title: String,
    artist: String,
    playing: bool,
    position: f64,
    duration: f64,
    /// 재생 배속. 화면이 다음 소식까지 시간을 이만큼씩 이어 그린다.
    rate: f64,
    /// 앱이 위치를 마지막으로 알린 시각 (ms). 이동 직후에 온 위치가 이동 전 것인지 화면이 가려낸다.
    updated: f64,
    can_seek: bool,
    /// 확장이 알려 준 탭이면 음량과 끄기가 이 탭에만 적용된다
    tab: bool,
    /// 이전·재생·다음 버튼 중 쓸 수 있는 것. 모르거나 믿을 수 없으면 None.
    buttons: Option<[bool; 3]>,
}

/// 앱 아이콘. url(바로 쓸 수 있는 data URL) 또는 rgba(base64)+w+h 중 하나가 온다.
#[derive(Serialize, Clone)]
pub struct MediaIcon {
    app: String,
    url: Option<String>,
    rgba: Option<String>,
    w: u32,
    h: u32,
}

#[derive(Serialize, Clone)]
struct MediaArt {
    id: String,
    key: String,
    art: Option<String>,
}

pub fn start(app: AppHandle, link: Link) -> Sender<Cmd> {
    let (tx, rx) = mpsc::channel();
    crate::spawn("media", move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        app.state::<crate::Shared>().screen.wait(Duration::from_secs(30));
        run(app, link, rx);
    });
    tx
}

/// 곡이 바뀐 뒤 앨범 그림을 다시 확인하는 때 (ms). 앱은 제목을 먼저 알리고 그림은 뒤늦게 넣는 일이 많다.
const ART_CHECKS: [u64; 4] = [500, 1500, 3500, 8000];

/// 카드마다 화면에 보낸 앨범 그림
#[derive(Default)]
struct Arts {
    cards: HashMap<String, Art>,
    /// 앱 → 사라진 카드에 마지막으로 있던 그림
    gone: HashMap<String, Past>,
}

struct Art {
    key: String,
    since: Instant,
    checks: usize,
    track: Track,
    /// 마지막으로 읽은 그림의 해시
    pic: Option<u64>,
    /// 이 곡이 시작되기 전에 있던 그림
    before: Option<Past>,
    /// 남은 그림이라 숨겼는지
    hidden: bool,
    /// 보낸 그림의 해시. 아직 아무것도 안 보냈으면 None, 그림이 없다고 보냈으면 Some(None).
    sent: Option<Option<u64>>,
}

/// 그림이 이 곡의 것인지 가리는 데 쓰는 것
#[derive(Clone, Default)]
struct Track {
    /// 그림 없는 페이지로 넘어갈 때 앞 그림을 지우지 않는 브라우저인지 (Firefox 계열)
    gecko: bool,
    artist: bool,
    /// 아직 모르면 None
    site: Option<String>,
    /// 사이트가 곡 정보를 주지 않아 브라우저가 탭 제목을 그대로 쓴 것인지. 아직 모르면 None.
    bare: Option<bool>,
}

/// 앞서 나온 그림과 그 그림의 진짜 주인
#[derive(Clone)]
struct Past {
    pic: u64,
    artist: bool,
    site: Option<String>,
}

impl Art {
    /// 앞 곡의 그림이 Windows에 남아 있는 것인지. 같은 앨범의 다음 곡처럼 그림이 정말 같을 수도 있어,
    /// 같은 그림인데 아티스트가 없어졌거나 사이트가 달라졌을 때만 남은 것으로 본다.
    fn leftover(&self) -> bool {
        let Some(pic) = self.pic.filter(|_| self.track.gecko) else { return false };
        match &self.before {
            Some(old) if old.pic == pic => {
                let moved = old.site.is_some() && self.track.site.is_some() && old.site != self.track.site;
                moved || (old.artist && !self.track.artist)
            }
            Some(_) => false,
            // 상태창을 켜기 전부터 있던 그림. 브라우저가 탭 제목으로 채운 재생에는 원래 그림이 없다.
            None => !self.track.artist && self.track.bare != Some(false),
        }
    }

    /// 다음 곡이 견줄 그림. 남은 그림이었으면 그 주인을 그대로 물려준다.
    fn past(&self) -> Option<Past> {
        match self.pic {
            Some(pic) if !self.leftover() => Some(Past { pic, artist: self.track.artist, site: self.track.site.clone() }),
            _ => self.before.clone(),
        }
    }
}

impl Arts {
    /// 지금 그림을 읽어 볼 때인지
    fn due(&mut self, id: &str, key: &str, track: Track, now: Instant) -> bool {
        match self.cards.get_mut(id).filter(|a| a.key == key) {
            Some(a) => {
                a.track = track;
                let due = ART_CHECKS.iter().filter(|ms| now.duration_since(a.since) >= Duration::from_millis(**ms)).count();
                // 사이트를 뒤늦게 알아내 판단이 달라졌을 때도 다시 읽는다
                let more = due > a.checks || a.leftover() != a.hidden;
                a.checks = due;
                more
            }
            None => {
                // 카드가 사라졌다 다시 생겨도 Windows에는 앞 그림이 남아 있을 수 있다
                let before = self.cards.get(id).map_or_else(|| self.gone.get(app_of(id)).cloned(), Art::past);
                self.cards.insert(id.to_string(), Art { key: key.to_string(), since: now, checks: 0, track, pic: None, before, hidden: false, sent: None });
                true
            }
        }
    }

    /// 방금 읽은 그림을 화면에 보내야 하는지. 보낸 뒤 잠깐 못 읽은 것(None)은 무시한다.
    /// 남은 그림이면(hides) 그림이 없다고 보내야 한다.
    fn changed(&mut self, id: &str, art: Option<&str>) -> bool {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Some(a) = self.cards.get_mut(id) else { return false };
        let new = art.map(|s| {
            let mut h = DefaultHasher::new();
            s.hash(&mut h);
            h.finish()
        });
        a.pic = new.or(a.pic);
        a.hidden = a.leftover();
        let new = new.filter(|_| !a.hidden);
        if a.sent.is_some() && ((new.is_none() && !a.hidden) || a.sent == Some(new)) {
            return false;
        }
        a.sent = Some(new);
        true
    }

    fn hides(&self, id: &str) -> bool {
        self.cards.get(id).is_some_and(|a| a.hidden)
    }

    fn keep(&mut self, on: impl Fn(&str) -> bool) {
        let gone = &mut self.gone;
        self.cards.retain(|id, a| {
            let on = on(id);
            if let Some(past) = a.past().filter(|_| !on && a.track.gecko) {
                gone.insert(app_of(id).to_string(), past);
            }
            on
        });
    }
}

/// 화면은 재생 위치를 스스로 이어 그린다. 그래서 달라진 것이 없으면 가끔만 보낸다.
struct Sent {
    last: Option<Vec<MediaState>>,
    at: Instant,
    /// 이때까지는 늘 보낸다 (켠 직후, 조작한 직후)
    hurry: Instant,
}

impl Sent {
    const REPEAT: Duration = Duration::from_secs(2);
    const HURRY: Duration = Duration::from_secs(10);

    fn new(now: Instant) -> Self {
        Sent { last: None, at: now, hurry: now + Self::HURRY }
    }

    fn hurry(&mut self, now: Instant) {
        self.hurry = now + Self::HURRY;
    }

    /// 마지막으로 보낸 카드. 그동안 흐른 시간을 더한다.
    fn shown(&self, id: &str, now: Instant) -> Option<MediaState> {
        let mut s = self.last.as_ref()?.iter().find(|s| s.id == id)?.clone();
        if s.playing {
            s.position += now.duration_since(self.at).as_secs_f64() * s.rate;
            if s.duration > 0.0 {
                s.position = s.position.min(s.duration);
            }
        }
        Some(s)
    }

    /// 지금 보내야 하는지
    fn news(&mut self, states: &[MediaState], now: Instant) -> bool {
        let same = self.last.as_ref().is_some_and(|last| last.len() == states.len() && last.iter().zip(states).all(|(a, b)| a.same(b)));
        if same && (states.is_empty() || (now >= self.hurry && now.duration_since(self.at) < Self::REPEAT)) {
            return false;
        }
        self.last = Some(states.to_vec());
        self.at = now;
        true
    }
}

impl MediaState {
    /// 흐른 시간 말고는 달라진 것이 없는지
    fn same(&self, other: &Self) -> bool {
        let flowing = self.playing && self.updated > 0.0;
        (flowing || self.position == other.position) && *self == Self { position: self.position, ..other.clone() }
    }
}

/// 버튼을 눌렀을 때 앱이 새 상태를 알릴 때까지 기다리는 시간
const SETTLE: Duration = Duration::from_millis(120);

fn run(app: AppHandle, link: Link, rx: Receiver<Cmd>) {
    let mut mgr = Windows::default();
    let mut arts = Arts::default();
    let mut icons = Icons::default();
    let mut sources: HashMap<String, Source> = HashMap::new();
    // 읽을 때만 출력 목록을 잠깐 재사용한다. 음량 변경 대상은 명령을 받을 때마다 새로 확인한다.
    let mut outputs = Vec::new();
    let mut refresh_outputs = Instant::now();
    let finder = Finder::start(app.clone());
    let mut last_sites: HashMap<String, Site> = HashMap::new();
    let mut tabs = Tabs::default();
    let mut slots = Slots::default();
    let mut frozen = Frozen::default();
    let mut played = Played::default();
    let mut sent = Sent::new(Instant::now());
    let interval = Duration::from_millis(500);
    let mut next_poll = Instant::now() + interval;
    // 잠들기 타이머가 울린 뒤, 확장 프로그램이 알려 준 탭까지 살필 때
    let mut quiet_tabs: Option<Instant> = None;
    let mut hush: Option<Hush> = None;
    loop {
        let cmd = rx.recv_timeout(next_poll.saturating_duration_since(Instant::now()));
        if cmd.is_ok() {
            sent.hurry(Instant::now());
        }
        match cmd {
            Ok(Cmd::Volume { id, app_id, level, muted, seq }) if tab_of(&id).is_some() => {
                let level = level.is_none_or(|v| send_tab(&link, &id, "volume", json!(v)));
                let muted = muted.is_none_or(|v| send_tab(&link, &id, "mute", json!(v)));
                let _ = app.emit("volume-result", (app_id, seq, level && muted));
                if Instant::now() < next_poll { continue; }
            }
            Ok(Cmd::Playback { id: Some(id), action, value }) if tab_of(&id).is_some() => {
                if !send_tab(&link, &id, &action, json!(value)) {
                    failed(&app, &id, &action, value);
                }
                next_poll = Instant::now() + SETTLE;
                continue;
            }
            Ok(Cmd::Volume { id, app_id, level, muted, seq }) => {
                // 조작 직전에 미디어 세션과 오디오 출력을 다시 확인한다. 사라진 앱을 다른 앱으로 대체하지 않는다.
                let valid = sessions(&mut mgr, &mut slots, &mut frozen).iter().any(|(sid, s)| sid == &id &&
                    s.SourceAppUserModelId().is_ok_and(|v| v.to_string() == app_id));
                let ok = valid && sources.get(&app_id).is_some_and(|src| src.set(&audio::streams(), level, muted));
                let _ = app.emit("volume-result", (app_id, seq, ok));
                refresh_outputs = Instant::now();
                // 슬라이더를 움직이는 동안 무거운 앨범 아트·메타데이터 조회로 다음 입력을 늦추지 않는다.
                if Instant::now() < next_poll { continue; }
            }
            Ok(Cmd::Playback { id, action, value }) => {
                let list = sessions(&mut mgr, &mut slots, &mut frozen);
                let target = match &id {
                    Some(id) => list.into_iter().find(|(sid, _)| sid == id),
                    None => list.into_iter().next(),
                };
                let ok = target.is_some_and(|(sid, s)| apply(&s, &mut frozen, app_of(&sid), &action, value).unwrap_or(false));
                if let (false, Some(id)) = (ok, &id) {
                    failed(&app, id, &action, value);
                }
                // 앱이 상태를 반영할 시간을 조금 준 뒤 바로 새로 읽는다. 그사이 누른 다른 버튼은 기다리지 않는다.
                next_poll = Instant::now() + SETTLE;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        note_nap();
        let shared = app.state::<crate::Shared>();
        if shared.sleep.due(Instant::now()) {
            hush = Some(Hush::new(Instant::now()));
            quiet_tabs = Some(Instant::now() + Duration::from_secs(1));
            // 메뉴는 창을 만든 스레드에서만 고친다. 여기서 기다리면 서로 기다리게 될 수 있다.
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || crate::sleep_changed(&handle));
        }
        if let Some(h) = hush.as_mut() {
            for (sid, s) in sessions(&mut mgr, &mut slots, &mut frozen) {
                let id = app_of(&sid);
                let name = sources.get(id).and_then(|s| s.name.clone());
                let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Status::Playing);
                if playing && h.wants(&sid) && !shared.settings.lock().unwrap().hides(id, name.as_deref()) {
                    h.told(&sid, &apply(&s, &mut frozen, id, "pause", None));
                }
            }
            sent.hurry(Instant::now());
        }
        hush.take_if(|h| h.over(Instant::now()));
        // Windows가 대표 하나만 알려 주는 브라우저의 나머지 탭. 위에서 멈춘 탭이 멈췄다고 알려 올 시간을 준 뒤에 본다.
        if quiet_tabs.take_if(|t| Instant::now() >= *t).is_some() {
            for b in link.browsers() {
                let name = sources.get(&b.app).and_then(|s| s.name.clone());
                if !shared.settings.lock().unwrap().hides(&b.app, name.as_deref()) {
                    for t in b.tabs.iter().filter(|t| t.playing) {
                        link.send(b.key, t.id, "pause", serde_json::Value::Null);
                    }
                }
            }
        }
        let mut active_sources = HashSet::new();
        let linked: Vec<_> = link.browsers().into_iter().map(|b| {
            active_sources.insert(b.app.clone());
            let src = sources.entry(b.app.clone()).or_insert_with(|| Source::resolve(&b.app));
            (src.clone(), b)
        }).collect();
        let mut states = Vec::new();
        let list = sessions(&mut mgr, &mut slots, &mut frozen);
        let mut needs_audio = false;
        tabs.forget(|id| list.iter().any(|(sid, _)| sid == id));
        played.0.retain(|id| list.iter().any(|(sid, _)| sid == id));
        for (sid, s) in list {
            let (mut state, props) = match read(&s, &mut frozen, app_of(&sid)) {
                Ok(v) => v,
                Err(_) => {
                    if let Some(old) = frozen.lately(app_of(&sid)).then(|| sent.shown(&sid, Instant::now())).flatten() {
                        active_sources.insert(old.app.clone());
                        states.push(old);
                    }
                    continue;
                }
            };
            slots.note(&state.app, &sid, &state.key);
            // 제목이 없는 세션(멈춘 브라우저 탭 등)은 보여줄 게 없으니 뺀다
            if state.title.trim().is_empty() {
                continue;
            }
            state.id = sid.clone();
            active_sources.insert(state.app.clone());
            let src = sources.entry(state.app.clone()).or_insert_with(|| Source::resolve(&state.app));
            state.name = src.name.clone();
            state.browser = src.browser && !src.web;
            state.within = src.web.then(|| src.exe().and_then(crate::browsers::identify)).flatten().map(|b| b.name);
            if played.never(&sid, &state) {
                continue;
            }
            state.buttons = trusted(src.browser, state.buttons);
            let known: Vec<_> = linked.iter().filter(|(s, _)| src.may_be(s)).collect();
            if !known.is_empty() && tabs.covers(&sid, src, &known, &state) {
                continue;
            }
            if !needs_audio && Instant::now() >= refresh_outputs {
                outputs = audio::streams();
                refresh_outputs = Instant::now() + Duration::from_millis(1500);
            }
            if src.follow(audio::webview_apps(&outputs)) {
                state.name = src.name.clone();
                icons.forget(&state.app);
            }
            needs_audio = true;
            state.volume = src.read(&outputs);
            let mut track = Track { gecko: src.gecko, artist: !state.artist.trim().is_empty(), ..Default::default() };
            if state.browser {
                let site = match finder.get(&state.key, src, &state.title, &state.artist, state.duration, state.playing) {
                    Found::Site(site) => {
                        (track.site, track.bare) = (Some(site.host.clone()), Some(site.bare));
                        last_sites.insert(sid.clone(), site.clone());
                        Some(site)
                    }
                    // 다음 곡으로 막 넘어간 동안은 앞 사이트를 그대로 둬 아이콘이 깜박이지 않게 한다
                    Found::Waiting => last_sites.get(&sid).map(|s| Site { title: None, ..s.clone() }),
                    Found::Missing => {
                        track.bare = Some(false);
                        last_sites.remove(&sid);
                        None
                    }
                };
                state.youtube = site.as_ref().is_some_and(|s| s.youtube);
                if let Some(site) = site {
                    state.title = site.title.unwrap_or(state.title);
                    state.site = Some(site.host);
                }
            }
            // 막 켜진 프로그램이라 실행 파일도 몰랐으면 다음에 그것부터 다시 알아본다. 모르면 음량과 끄기도 안 된다.
            let lost = src.exe().is_none() && !state.app.contains('!');
            if icons.send(&app, &state.app) == Some(false) && lost {
                sources.remove(&state.app);
            }
            if arts.due(&sid, &state.key, track, Instant::now()) {
                let art = thumbnail(&props, &mut frozen, app_of(&sid)).ok().flatten();
                if arts.changed(&sid, art.as_deref()) {
                    let art = art.filter(|_| !arts.hides(&sid));
                    let _ = app.emit("media-art", MediaArt { id: sid.clone(), key: state.key.clone(), art });
                }
            }
            states.push(state);
        }
        // Spotify 다음 자리에 탭들을 넣는다
        let at = states.iter().take_while(|s: &&MediaState| s.app.to_lowercase().contains("spotify")).count();
        states.splice(at..at, tabs.read(&app, &link, &linked));
        for s in states.iter().filter(|s| s.tab) {
            icons.send(&app, &s.app);
        }
        arts.keep(|id| states.iter().any(|s| s.id == id));
        last_sites.retain(|sid, _| states.iter().any(|s| &s.id == sid));
        sources.retain(|id, _| active_sources.contains(id));
        if !needs_audio {
            outputs.clear();
            refresh_outputs = Instant::now();
        }
        icons.keep(|id| states.iter().any(|s| s.app == id));
        if sent.news(&states, Instant::now()) {
            let _ = app.emit("media", states);
        }
        next_poll = Instant::now() + interval;
    }
}

/// 이동 요청이 앱에 닿지 못했으면 화면의 막대를 되돌리게 한다.
/// 닿은 뒤 앱이 무시한 것은 Windows도 성공이라고 하므로, 화면이 다음 위치를 보고 알아챈다.
fn failed(app: &AppHandle, id: &str, action: &str, value: Option<f64>) {
    if action == "seek" {
        let _ = app.emit("seek-failed", (id, value));
    }
}

/// 한 번이라도 재생한 것을 본 세션들
#[derive(Default)]
struct Played(HashSet<String>);

impl Played {
    /// 듣는 것이 아닌데 Windows의 목록에 올라온 것인지. 라이엇 클라이언트처럼 화면을 꾸미는 짧은 영상을 멈춘 채 올려 두는 프로그램이 있다.
    /// 아티스트도 없이 0초에 멈춰 있으면 재생할 때까지 보여 주지 않는다. 브라우저의 탭은 사람이 연 것이라 그대로 보여 준다.
    fn never(&mut self, sid: &str, state: &MediaState) -> bool {
        if state.playing || state.position > 0.5 || state.browser || !state.artist.trim().is_empty() {
            self.0.insert(sid.to_string());
        }
        !self.0.contains(sid)
    }
}

/* ---------- 확장 프로그램이 알려 준 탭 ---------- */

/// "tab:연결:탭" → (연결, 탭)
pub fn tab_of(id: &str) -> Option<(u64, i64)> {
    let (key, tab) = id.strip_prefix("tab:")?.split_once(':')?;
    Some((key.parse().ok()?, tab.parse().ok()?))
}

pub fn send_tab(link: &Link, id: &str, what: &str, value: serde_json::Value) -> bool {
    tab_of(id).is_some_and(|(key, tab)| link.send(key, tab, what, value))
}

#[derive(Default)]
struct Tabs {
    /// 카드 → 마지막으로 보낸 (곡, 앨범 그림)
    arts: HashMap<String, (String, Option<Arc<str>>)>,
    /// 카드 → 마지막으로 보낸 (사이트, 아이콘). 못 쓰는 아이콘이 먼저 왔을 수 있어 바뀌면 다시 보낸다.
    icons: HashMap<String, (String, Arc<str>)>,
    /// 확장이 모르는 재생이 처음 보인 때
    strangers: HashMap<String, Instant>,
}

impl Tabs {
    /// 이 미디어 세션이 확장이 알려 준 탭과 같은 것인지. 같으면 카드가 두 장이 되므로 세션 쪽을 뺀다.
    fn covers(&mut self, sid: &str, source: &Source, browsers: &[&(Source, link::Browser)], state: &MediaState) -> bool {
        // 같은 브라우저인지 확실하지 않으면 제목이 맞을 때만 같은 것으로 본다
        let sure = browsers.iter().any(|(s, _)| s.same(source));
        let duration = if sure { state.duration } else { 0.0 };
        // 유튜브 목록의 미리보기는 듣는 것이 아니다. 확장도 탭으로 알리지 않는다.
        let preview = browsers.iter().flat_map(|(_, b)| &b.previews).any(|p| same_preview(p, &state.title, duration));
        if preview || browsers.iter().flat_map(|(_, b)| &b.tabs).any(|t| same_media(t, &state.title, duration)) {
            self.strangers.remove(sid);
            return true;
        }
        if !sure {
            return false;
        }
        // 탭 소식이 한 박자 늦을 수 있어 조금 기다렸다가, 그래도 모르는 재생(시크릿 창 등)이면 보여 준다
        self.just_seen(sid, Instant::now())
    }

    fn just_seen(&mut self, sid: &str, now: Instant) -> bool {
        now.duration_since(*self.strangers.entry(sid.to_string()).or_insert(now)) < Duration::from_secs(3)
    }

    /// 없어진 재생을 잊는다. 틀어 둔 시간으로 정하면 오래 본 영상의 카드가 다시 3초 숨는다.
    fn forget(&mut self, on: impl Fn(&str) -> bool) {
        self.strangers.retain(|sid, _| on(sid));
    }

    fn read(&mut self, app: &AppHandle, link: &Link, linked: &[(Source, link::Browser)]) -> Vec<MediaState> {
        let mut out = Vec::new();
        for (source, browser) in linked {
            for tab in link::recent(&browser.tabs, link::now_ms()) {
                let state = tab_state(source, browser, &tab);
                let art = link.picture("art", browser.key, tab.id);
                let sent = self.arts.get(&state.id);
                if !sent.is_some_and(|(key, a)| *key == state.key && a.as_deref() == art.as_deref()) {
                    self.arts.insert(state.id.clone(), (state.key.clone(), art.clone()));
                    let art = art.map(|a| a.to_string());
                    let _ = app.emit("media-art", MediaArt { id: state.id.clone(), key: state.key.clone(), art });
                }
                if let (Some(site), Some(icon)) = (&state.site, link.picture("icon", browser.key, tab.id)) {
                    if !self.icons.get(&state.id).is_some_and(|(s, i)| s == site && *i == icon) {
                        let _ = app.emit("site-icon", json!({ "site": site, "url": &*icon }));
                        self.icons.insert(state.id.clone(), (site.clone(), icon));
                    }
                }
                out.push(state);
            }
        }
        self.arts.retain(|id, _| out.iter().any(|s| &s.id == id));
        self.icons.retain(|id, _| out.iter().any(|s| &s.id == id));
        out
    }
}

fn same_preview(p: &link::Preview, title: &str, duration: f64) -> bool {
    title_score(&p.title, title) > 0 || (duration > 0.0 && (p.duration - duration).abs() < 1.0)
}

fn same_media(tab: &Tab, title: &str, duration: f64) -> bool {
    [&tab.name, &tab.title, &tab.frame].iter().any(|t| title_score(t, title) > 0)
        || (duration > 0.0 && (tab.duration - duration).abs() < 1.0)
}

fn tab_state(source: &Source, browser: &link::Browser, tab: &Tab) -> MediaState {
    let host = host_of(&tab.url).unwrap_or_default();
    let title = shown_title(&tab.name, without_count(&tab.title), &host);
    let id = format!("tab:{}:{}", browser.key, tab.id);
    MediaState {
        key: format!("{id}|{title}|{}", tab.artist),
        id,
        app: browser.app.clone(),
        name: source.name.clone(),
        browser: true,
        within: None,
        youtube: is_youtube(&host),
        site: Some(host.strip_prefix("www.").unwrap_or(&host).to_string()).filter(|h| !h.is_empty()),
        volume: Some(Volume { level: tab.level, muted: tab.muted }),
        title: title.to_string(),
        artist: tab.artist.clone(),
        playing: tab.playing,
        position: tab.position_now(),
        duration: real_length(tab.duration),
        rate: rate_of(Some(tab.rate)),
        updated: tab.at,
        can_seek: tab.can_seek,
        tab: true,
        buttons: Some([tab.prev, tab.can_toggle, tab.next]),
    }
}

/// 앱 아이콘을 찾아 "media-icon" 이벤트로 한 번 보낸다 (작업 표시줄 진행률 쪽도 같이 쓴다).
/// 막 켜진 프로그램은 창과 실행 파일을 조금 뒤에야 찾을 수 있어, 못 찾았으면 점점 드물게 몇 번 더 본다.
#[derive(Default)]
pub struct Icons(HashMap<String, (usize, Option<Instant>)>);

impl Icons {
    const AGAIN: [u64; 4] = [2, 5, 15, 60];

    /// 찾아볼 때면 찾아서 보내고, 찾았는지 알려 준다
    pub fn send(&mut self, app: &AppHandle, app_id: &str) -> Option<bool> {
        self.due(app_id, Instant::now()).then(|| {
            let icon = icon(app_id);
            let found = icon.url.is_some() || icon.rgba.is_some();
            self.tried(app_id, found, Instant::now());
            let _ = app.emit("media-icon", icon);
            found
        })
    }

    fn due(&self, app_id: &str, now: Instant) -> bool {
        self.0.get(app_id).is_none_or(|(_, next)| next.is_some_and(|t| now >= t))
    }

    fn tried(&mut self, app_id: &str, found: bool, now: Instant) {
        let (tries, next) = self.0.entry(app_id.to_string()).or_default();
        *next = if found { None } else { Self::AGAIN.get(*tries).map(|s| now + Duration::from_secs(*s)) };
        *tries += 1;
    }

    pub fn keep(&mut self, on: impl Fn(&str) -> bool) {
        self.0.retain(|id, _| on(id));
    }

    /// 다음에 처음부터 다시 찾는다
    fn forget(&mut self, app_id: &str) {
        self.0.remove(app_id);
    }
}

pub fn icon(app_id: &str) -> MediaIcon {
    match crate::appicon::get(app_id) {
        Some(crate::appicon::Icon::Encoded(mime, bytes)) => MediaIcon {
            app: app_id.to_string(), url: Some(format!("data:{mime};base64,{}", base64(&bytes))), rgba: None, w: 0, h: 0,
        },
        Some(crate::appicon::Icon::Rgba(w, h, px)) => MediaIcon {
            app: app_id.to_string(), url: None, rgba: Some(base64(&px)), w, h,
        },
        None => MediaIcon { app: app_id.to_string(), url: None, rgba: None, w: 0, h: 0 },
    }
}

/* ---------- 잠들기 타이머가 울렸을 때 ---------- */

/// 재생마다 일시정지를 한 번 시킨다. 곡이 넘어가는 순간처럼 앱이 받아들이지 않으면 잠깐 동안 다시 시킨다.
/// 받아들인 것에는 다시 시키지 않는다. 그 뒤에 재생을 누른 것은 사람이다.
struct Hush {
    until: Instant,
    done: HashSet<String>,
}

impl Hush {
    fn new(now: Instant) -> Self {
        Hush { until: now + Duration::from_secs(5), done: HashSet::new() }
    }

    fn wants(&self, sid: &str) -> bool {
        !self.done.contains(sid)
    }

    fn told(&mut self, sid: &str, answer: &windows::core::Result<bool>) {
        // 대답이 없는 앱에는 이미 시켜 두었고, 앱이 풀리면 전해진다
        let sent = match answer {
            Ok(accepted) => *accepted,
            Err(e) => e.code() == RPC_E_TIMEOUT,
        };
        if sent {
            self.done.insert(sid.to_string());
        }
    }

    fn over(&self, now: Instant) -> bool {
        now >= self.until
    }
}

/* ---------- 응답 없는 앱 ---------- */

/// '응답 없음'이 된 앱. Windows는 그런 앱의 대답을 10초나 기다려 주므로, 그대로 기다리면 다른 재생의 표시와 버튼까지 멈춘다.
/// 그래서 잠깐만 기다리고, 물어본 것에 대답이 올 때까지는 다시 묻지 않는다.
#[derive(Default)]
struct Frozen(HashMap<String, Unanswered>);

struct Unanswered {
    since: Instant,
    /// 물어본 것에 이제 대답이 왔는지
    answered: Box<dyn Fn() -> bool>,
}

impl Frozen {
    /// 보통은 몇 ms 안에 답한다. 바쁜 PC에서도 0.1초 안팎이다.
    const PATIENCE: Duration = Duration::from_millis(700);

    /// 앱에 물어보고 잠깐 기다린다. start는 대답을 받을 곳을 받아 묻기 시작한다.
    fn ask<T: 'static>(&mut self, app: &str, start: impl FnOnce(Sender<windows::core::Result<T>>) -> windows::core::Result<()>) -> windows::core::Result<T> {
        if self.0.get(app).is_some_and(|u| !(u.answered)()) {
            return Err(RPC_E_TIMEOUT.into());
        }
        self.tell(app, start)
    }

    /// 대답이 없는 앱에도 일단 시킨다. 버튼을 누른 것은 앱이 풀리면 전해진다.
    fn tell<T: 'static>(&mut self, app: &str, start: impl FnOnce(Sender<windows::core::Result<T>>) -> windows::core::Result<()>) -> windows::core::Result<T> {
        let (tx, rx) = mpsc::channel();
        start(tx)?;
        match rx.recv_timeout(Self::PATIENCE) {
            Ok(answer) => {
                self.0.remove(app);
                answer
            }
            Err(_) => {
                let since = self.0.get(app).map_or_else(Instant::now, |u| u.since);
                let answered = Box::new(move || !matches!(rx.try_recv(), Err(TryRecvError::Empty)));
                self.0.insert(app.to_string(), Unanswered { since, answered });
                Err(RPC_E_TIMEOUT.into())
            }
        }
    }

    /// 꺼진 앱은 잊는다. on: 켜져 있는 앱인지
    fn keep(&mut self, on: impl Fn(&str) -> bool) {
        self.0.retain(|key, _| on(key.strip_suffix(ART).unwrap_or(key)));
    }

    /// 대답이 끊긴 지 얼마 안 됐는지. 그동안은 카드를 그대로 둔다.
    fn lately(&self, app: &str) -> bool {
        self.0.get(app).is_some_and(|u| u.since.elapsed() < Duration::from_secs(10))
    }
}

/// 앨범 그림은 곡 정보와 따로 센다. 그림만 늦는 앱의 카드까지 멈추지 않게.
const ART: &str = "#art";

/// "앱#번호" → 앱
fn app_of(sid: &str) -> &str {
    sid.rsplit_once('#').map_or(sid, |(app, _)| app)
}

/// Windows의 미디어 목록. 미디어 기능이 없는 Windows(N 에디션)에서는 끝내 얻지 못한다.
/// 그래도 확장 프로그램이 알려 준 탭은 보여 줘야 하므로 기다리지 않고, 가끔 다시 물어본다.
#[derive(Default)]
struct Windows {
    list: Option<Manager>,
    asked: Option<Instant>,
}

impl Windows {
    fn sessions(&mut self) -> Vec<(String, Session)> {
        if self.list.is_none() && self.asked.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
            self.asked = Some(Instant::now());
            self.list = Manager::RequestAsync().and_then(|op| op.join()).ok();
        }
        let found = self.list.as_ref().and_then(|m| all_sessions(m).ok());
        if found.is_none() {
            // Windows의 미디어 기능이 다시 시작되면 받아 둔 목록은 되살아나지 않는다. 다음에 새로 받는다.
            self.list = None;
        }
        found.unwrap_or_default()
    }
}

/// Windows가 알려 주는 세션 전부와 앱 ID
fn all_sessions(mgr: &Manager) -> windows::core::Result<Vec<(String, Session)>> {
    let list = mgr.GetSessions()?;
    Ok((0..list.Size().unwrap_or(0))
        .filter_map(|i| list.GetAt(i).ok())
        .map(|s| (s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default(), s))
        .collect())
}

/// 세션 목록과 각 세션의 구분 id. Spotify를 맨 앞으로.
fn sessions(mgr: &mut Windows, slots: &mut Slots, frozen: &mut Frozen) -> Vec<(String, Session)> {
    let mut apps: Vec<(String, Vec<Session>)> = Vec::new();
    for (app, s) in mgr.sessions() {
        match apps.iter_mut().find(|(a, _)| *a == app) {
            Some((_, list)) => list.push(s),
            None => apps.push((app, vec![s])),
        }
    }
    let mut out = Vec::new();
    for (app, list) in &apps {
        // 하나뿐일 때는 번호가 헷갈릴 일이 없으니 곡 정보를 읽지 않는다
        let keys: Vec<_> = if list.len() > 1 || slots.count(app) > 1 {
            list.iter().map(|s| read(s, frozen, app).ok().map(|(state, _)| state.key)).collect()
        } else {
            vec![None; list.len()]
        };
        out.extend(slots.assign(app, &keys).into_iter().zip(list).map(|(n, s)| (format!("{app}#{n}"), s.clone())));
    }
    for (app, (known, _)) in &mut slots.0 {
        if !apps.iter().any(|(a, _)| a == app) {
            known.clear();
        }
    }
    frozen.keep(|app| apps.iter().any(|(a, _)| a == app));
    out.sort_by_key(|(id, _)| !id.to_lowercase().contains("spotify"));
    out
}

/// 같은 앱의 재생들에 붙이는 번호. Windows는 순서만 알려 주므로, 하나가 꺼지면 뒤의 것이 앞 번호로 밀린다.
/// 그러면 누른 버튼이 다른 영상에 가므로, 곡이 같은 것끼리 이어 번호를 지킨다. 꺼진 번호는 다시 쓰지 않는다.
#[derive(Default)]
struct Slots(HashMap<String, (Vec<(u32, String)>, u32)>);

impl Slots {
    fn count(&self, app: &str) -> usize {
        self.0.get(app).map_or(0, |(known, _)| known.len())
    }

    /// 지금 보이는 곡을 적어 둔다
    fn note(&mut self, app: &str, id: &str, key: &str) {
        if let Some((known, _)) = self.0.get_mut(app) {
            if let Some(slot) = known.iter_mut().find(|(n, _)| id.strip_prefix(app).and_then(|s| s.strip_prefix('#')) == Some(n.to_string().as_str())) {
                slot.1 = key.to_string();
            }
        }
    }

    /// 지금 있는 재생들의 번호. keys: 곡 정보 (모르면 None)
    fn assign(&mut self, app: &str, keys: &[Option<String>]) -> Vec<u32> {
        let (known, next) = self.0.entry(app.to_string()).or_default();
        let mut left = std::mem::take(known);
        let mut out: Vec<Option<(u32, String)>> = keys
            .iter()
            .map(|key| left.iter().position(|(_, k)| Some(k) == key.as_ref()).map(|i| left.remove(i)))
            .collect();
        // 곡이 바뀐 것은 순서대로 잇는다. 꺼진 것까지 있으면 어느 쪽인지 알 수 없으니 새 번호를 준다.
        let changed = out.iter().filter(|s| s.is_none()).count();
        let mut rest = if left.len() <= changed { left } else { vec![] }.into_iter();
        for (slot, key) in out.iter_mut().zip(keys).filter(|(slot, _)| slot.is_none()) {
            let (n, old) = rest.next().unwrap_or_else(|| {
                *next += 1;
                (*next - 1, String::new())
            });
            *slot = Some((n, key.clone().unwrap_or(old)));
        }
        *known = out.into_iter().flatten().collect();
        known.iter().map(|(n, _)| *n).collect()
    }
}

/// 한 앱의 재생 하나 (창을 닫을 때 어느 창인지 알아내는 데 쓴다)
pub struct Card {
    session: Session,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

impl Card {
    /// 재생하거나 멈춘다
    pub fn play(&self, on: bool) -> bool {
        Frozen::default().tell("", |tx| {
            let op = if on { self.session.TryPlayAsync() } else { self.session.TryPauseAsync() };
            op?.when(move |r| _ = tx.send(r))
        }).unwrap_or(false)
    }
}

/// 이 앱의 재생들. COM MTA로 초기화된 스레드에서 부른다.
pub fn cards(app_id: &str) -> Vec<Card> {
    let Ok(mgr) = Manager::RequestAsync().and_then(|op| op.join()) else { return vec![] };
    let mut frozen = Frozen::default();
    all_sessions(&mgr)
        .unwrap_or_default()
        .into_iter()
        .filter(|(app, _)| app == app_id)
        .filter_map(|(_, session)| {
            let (state, _) = read(&session, &mut frozen, app_id).ok()?;
            Some(Card { session, title: state.title, artist: state.artist, playing: state.playing })
        })
        .collect()
}

fn now_filetime() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    (((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64) as i64
}

fn read(s: &Session, frozen: &mut Frozen, app: &str) -> windows::core::Result<(MediaState, Props)> {
    let props: Props = frozen.ask(app, |tx| s.TryGetMediaPropertiesAsync()?.when(move |r| _ = tx.send(r)))?;
    let title = props.Title()?.to_string();
    let artist = props.Artist()?.to_string();
    let app = s.SourceAppUserModelId()?.to_string();
    let info = s.GetPlaybackInfo()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let controls = info.Controls();
    let can_seek = controls.as_ref().is_ok_and(|c| c.IsPlaybackPositionEnabled().unwrap_or(false));
    let buttons = controls.and_then(|c| Ok([
        c.IsPreviousEnabled()?,
        c.IsPlayPauseToggleEnabled()? || c.IsPlayEnabled()? || c.IsPauseEnabled()?,
        c.IsNextEnabled()?,
    ])).ok();

    let rate = rate_of(info.PlaybackRate().and_then(|r| r.Value()).ok());

    let (position, duration, updated) = timeline(s, playing.then_some(rate)).unwrap_or_default();
    let key = format!("{app}|{title}|{artist}");
    Ok((MediaState { id: String::new(), key, app, name:None, browser:false, within:None, youtube:false, site:None,
        volume:None, title, artist, playing, position, duration, rate, updated, can_seek, tab:false, buttons }, props))
}

/// 못 쓴다고 알린 버튼을 믿을 수 있는지. 브라우저는 사이트가 등록한 것만 정확히 알린다(Chrome·Edge·Firefox·Zen에서 확인).
/// 등록하지 않은 이전·다음은 눌러도 아무 일이 없는데 Windows는 성공이라고 하므로, 흐리게 보여 주는 수밖에 없다.
/// 다른 앱은 잘못 알릴 수 있어, 되던 버튼을 막지 않게 모르는 것으로 둔다.
fn trusted(browser: bool, buttons: Option<[bool; 3]>) -> Option<[bool; 3]> {
    buttons.filter(|_| browser)
}

/// 앱이 알려 준 배속. 모르거나 이상한 값이면(멈춘 동안 0을 주는 앱도 있다) 1배속으로 본다.
fn rate_of(rate: Option<f64>) -> f64 {
    rate.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0)
}

/// 생방송의 길이로 아주 큰 수(예: 2의 30제곱 초)를 적는 곳이 있다. 그런 것은 길이가 없는 것으로 본다.
fn real_length(seconds: f64) -> f64 {
    if seconds > 0.0 && seconds < 1e7 { seconds } else { 0.0 }
}

/// PC가 잠들어 있던 때들. 앱은 깨어난 뒤에도 잠들기 전에 알린 위치와 시각을 그대로 두므로, 잠든 시간은 흐른 것으로 치지 않는다.
#[derive(Default)]
struct Naps {
    /// 마지막으로 본 (시각, 깨어 있던 시간). 100ns 단위
    last: Option<(i64, i64)>,
    /// (잠들기 직전에 본 시각, 잠든 길이)
    list: Vec<(i64, i64)>,
}

impl Naps {
    /// 이보다 짧은 차이는 시계를 맞춘 것일 수 있다
    const LEAST: i64 = 20_000_000;

    fn note(&mut self, wall: i64, awake: i64) {
        if let Some((w, a)) = self.last.replace((wall, awake)) {
            let slept = (wall - w) - (awake - a);
            if slept > Self::LEAST {
                self.list.push((w, slept));
                if self.list.len() > 16 {
                    self.list.remove(0);
                }
            }
        }
    }

    /// at 이후로 잠들어 있던 시간
    fn since(&self, at: i64) -> i64 {
        self.list.iter().filter(|(start, _)| at <= *start).map(|(_, slept)| slept).sum()
    }
}

static NAPS: Mutex<Naps> = Mutex::new(Naps { last: None, list: Vec::new() });

/// PC가 잠들었다 깼는지 본다. 미디어 스레드가 계속 부른다.
fn note_nap() {
    let mut awake = 0;
    if unsafe { QueryUnbiasedInterruptTime(&mut awake) }.as_bool() {
        NAPS.lock().unwrap().note(now_filetime(), awake as i64);
    }
}

/// 마지막으로 알린 위치에서 지금까지 흐른 위치 (초). last, now: 100ns 단위 시각
fn flowed(position: f64, last: i64, now: i64, rate: f64) -> f64 {
    if last > 0 && now > last { position + (now - last) as f64 / 1e7 * rate } else { position }
}

/// (위치, 길이, 앱이 위치를 알린 시각). rate: 재생 중이면 배속
fn timeline(s: &Session, rate: Option<f64>) -> windows::core::Result<(f64, f64, f64)> {
    let tl = s.GetTimelineProperties()?;
    let start = tl.StartTime()?.Duration as f64 / 1e7;
    let end = tl.EndTime()?.Duration as f64 / 1e7;
    let mut pos = tl.Position()?.Duration as f64 / 1e7 - start;
    // 위치는 상태가 바뀔 때만 갱신되는 앱이 많아서, 재생 중이면 마지막 갱신 이후 흐른 시간을 배속만큼 더한다
    let last = tl.LastUpdatedTime()?.UniversalTime;
    if let Some(rate) = rate {
        pos = flowed(pos, last, now_filetime() - NAPS.lock().unwrap().since(last), rate);
    }
    let duration = real_length(end - start);
    if duration > 0.0 {
        pos = pos.clamp(0.0, duration);
    }
    // 1601년부터 센 100ns → 1970년부터 센 ms
    Ok((pos.max(0.0), duration, last as f64 / 1e4 - 11_644_473_600_000.0))
}

/// 이보다 큰 앨범 그림은 줄여서 화면에 보낸다 (바이트)
const BIG_ART: u64 = 4_000_000;
/// 이보다 크면 읽지 않는다
const MAX_ART: u64 = 64_000_000;

/// 큰 그림을 긴 쪽이 512픽셀인 PNG로 줄인다. 읽을 수 없는 그림이면 오류.
fn smaller(image: &[u8]) -> windows::core::Result<Vec<u8>> {
    const SIDE: u32 = 512;
    let from = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&from)?;
    writer.WriteBytes(image)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    from.Seek(0)?;
    let picture = BitmapDecoder::CreateAsync(&from)?.join()?;
    let (w, h) = (picture.PixelWidth()?.max(1), picture.PixelHeight()?.max(1));
    let long = w.max(h);
    let fit = |n: u32| if long > SIDE { (n as u64 * SIDE as u64 / long as u64).max(1) as u32 } else { n };
    let (w, h) = (fit(w), fit(h));
    let scale = BitmapTransform::new()?;
    scale.SetScaledWidth(w)?;
    scale.SetScaledHeight(h)?;
    scale.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let pixels = picture.GetPixelDataTransformedAsync(
        BitmapPixelFormat::Rgba8, BitmapAlphaMode::Straight, &scale, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage,
    )?.join()?.DetachPixelData()?;
    let to = InMemoryRandomAccessStream::new()?;
    let png = BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &to)?.join()?;
    png.SetPixelData(BitmapPixelFormat::Rgba8, BitmapAlphaMode::Straight, w, h, 96.0, 96.0, &pixels)?;
    png.FlushAsync()?.join()?;
    to.Seek(0)?;
    let size = to.Size()? as u32;
    let reader = DataReader::CreateDataReader(&to)?;
    reader.LoadAsync(size)?.join()?;
    let mut out = vec![0u8; size as usize];
    reader.ReadBytes(&mut out)?;
    Ok(out)
}

fn thumbnail(props: &Props, frozen: &mut Frozen, app: &str) -> windows::core::Result<Option<String>> {
    let Ok(r) = props.Thumbnail() else { return Ok(None) };
    // 그림을 늦게 주는 것과 앱이 응답하지 않는 것은 다르다. 그림이 막혀도 카드는 그대로 두도록 따로 센다.
    let app = &format!("{app}{ART}");
    let stream = frozen.ask(app, |tx| r.OpenReadAsync()?.when(move |r| _ = tx.send(r.and_then(|s| AgileReference::new(&s)))))?.resolve()?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_ART {
        return Ok(None);
    }
    let ct = stream.ContentType().map(|h| h.to_string()).unwrap_or_default();
    let reader = DataReader::CreateDataReader(&stream)?;
    frozen.ask(app, |tx| reader.LoadAsync(size as u32)?.when(move |r| _ = tx.send(r)))?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf)?;
    if size > BIG_ART {
        return Ok(Some(format!("data:image/png;base64,{}", base64(&smaller(&buf)?))));
    }
    let mime = if ct.starts_with("image/") { ct } else { "image/png".to_string() };
    Ok(Some(format!("data:{mime};base64,{}", base64(&buf))))
}

fn apply(s: &Session, frozen: &mut Frozen, app: &str, action: &str, value: Option<f64>) -> windows::core::Result<bool> {
    frozen.tell(app, |tx| {
        match action {
            "toggle" => s.TryTogglePlayPauseAsync(),
            "pause" => s.TryPauseAsync(),
            "next" => s.TrySkipNextAsync(),
            "prev" => s.TrySkipPreviousAsync(),
            "seek" => {
                let start = s.GetTimelineProperties()?.StartTime()?.Duration;
                let ticks = start + (value.unwrap_or(0.0).max(0.0) * 1e7) as i64;
                s.TryChangePlaybackPositionAsync(ticks)
            }
            _ => return Ok(()),
        }?
        .when(move |r| _ = tx.send(r))
    })
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 라이엇 클라이언트는 화면을 꾸미는 10초짜리 영상을 멈춘 채 올려 둔다
    #[test]
    fn leaves_out_what_was_never_played() {
        let (source, browser, tab) = (Source::resolve("a.b.c"), link::Browser { key: 1, app: "x".into(), tabs: vec![], previews: vec![] }, Tab::default());
        let idle = MediaState { browser: false, playing: false, position: 0.0, duration: 10.0, artist: " ".into(), title: "Riot Client".into(), ..tab_state(&source, &browser, &tab) };
        let mut played = Played::default();
        assert!(played.never("r#0", &idle) && played.never("r#0", &idle));
        // 한 번 재생하면 처음으로 되감아 멈춰도 보인다
        assert!(!played.never("r#0", &MediaState { playing: true, ..idle.clone() }));
        assert!(!played.never("r#0", &idle));
        assert!(played.never("r#1", &idle), "다른 재생은 따로 본다");
        // 멈춘 채 켜진 음악 앱, 보다 만 영상, 브라우저의 탭
        for shown in [MediaState { artist: "가수".into(), ..idle.clone() }, MediaState { position: 3.0, ..idle.clone() }, MediaState { browser: true, ..idle.clone() }] {
            assert!(!Played::default().never("s#0", &shown));
        }
    }

    #[test]
    fn closing_one_video_keeps_the_other_card() {
        let keys = |list: &[&str]| list.iter().map(|k| Some(k.to_string())).collect::<Vec<_>>();
        let mut s = Slots::default();
        assert_eq!(s.assign("P", &[None]), [0]);
        s.note("P", "P#0", "바다");
        assert_eq!(s.assign("P", &keys(&["바다", "숲"])), [0, 1]);
        // Windows가 순서를 바꿔 알려 줘도, 앞의 것이 꺼져도 번호는 그대로
        assert_eq!(s.assign("P", &keys(&["숲", "바다"])), [1, 0]);
        assert_eq!(s.assign("P", &keys(&["숲"])), [1]);
        // 다음 곡으로 넘어감
        assert_eq!(s.assign("P", &keys(&["노을"])), [1]);
        // 새로 켠 것은 꺼진 번호를 물려받지 않는다
        assert_eq!(s.assign("P", &keys(&["비", "노을"])), [2, 1]);
        // 하나가 꺼지면서 다른 하나의 곡도 바뀌면 어느 쪽인지 모르니 새 번호
        assert_eq!(s.assign("P", &keys(&["눈"])), [3]);
        assert_eq!(s.assign("Q", &[None]), [0]);
    }

    #[test]
    fn sleep_timer_asks_again_until_it_is_accepted() {
        let now = Instant::now();
        let mut h = Hush::new(now);
        assert!(h.wants("A#0") && h.wants("B#0") && h.wants("C#0"));
        h.told("A#0", &Ok(true));
        h.told("B#0", &Ok(false));
        h.told("C#0", &Err(RPC_E_TIMEOUT.into()));
        assert!(!h.wants("A#0"), "받아들였으면 다시 시키지 않는다");
        assert!(h.wants("B#0"), "받아들이지 않았으면 다시 시킨다");
        assert!(!h.wants("C#0"), "응답 없는 앱에는 이미 전해 두었다");
        assert!(!h.over(now + Duration::from_secs(4)) && h.over(now + Duration::from_secs(5)));
    }

    #[test]
    fn endless_broadcast_has_no_length() {
        assert_eq!(real_length(600.0), 600.0);
        for fake in [1073741824.0, f64::INFINITY, f64::NAN, -5.0, 0.0] {
            assert_eq!(real_length(fake), 0.0, "{fake}");
        }
    }

    #[test]
    fn big_art_becomes_a_small_png() {
        // 1800×1200짜리 24비트 BMP (약 6.5MB)
        let (w, h) = (1800u32, 1200u32);
        let mut bmp = vec![b'B', b'M'];
        for n in [54 + w * h * 3, 0, 54, 40, w, h, 1 | 24 << 16, 0, w * h * 3, 0, 0, 0, 0] {
            bmp.extend(n.to_le_bytes());
        }
        bmp.resize(54 + (w * h * 3) as usize, 0x80);
        let png = smaller(&bmp).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        assert_eq!((side(16), side(20)), (512, 341));
        assert!(smaller(b"not a picture").is_err());
    }

    /// '응답 없음'이 된 앱은 한 번만 기다려 보고, 대답이 올 때까지 다시 묻지 않는다. 다른 앱은 그대로다.
    #[test]
    fn frozen_app_is_asked_once() {
        let mut f = Frozen::default();
        let mut held = Vec::new();
        assert!(f.ask("A", |tx| Ok(held.push(tx))).is_err());
        assert!(f.lately("A") && !f.lately("B"));
        let start = Instant::now();
        for _ in 0..50 {
            assert!(f.ask("A", |_: Sender<windows::core::Result<i32>>| panic!("대답이 오기 전에 또 물었다")).is_err());
            assert_eq!(f.ask("B", |tx| Ok(tx.send(Ok(1)).unwrap())), Ok(1));
        }
        assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
        // 10초 뒤 Windows가 실패라고 알려 오면 다시 묻는다. 처음 끊긴 때부터 센다.
        let since = f.0["A"].since;
        held.pop().unwrap().send(Err::<i32, _>(RPC_E_TIMEOUT.into())).unwrap();
        assert!(f.ask("A", |tx| Ok(held.push(tx))).is_err());
        assert_eq!(f.0["A"].since, since);
        // 풀리면 원래대로
        held.pop().unwrap().send(Ok(2)).unwrap();
        assert_eq!(f.ask("A", |tx| Ok(tx.send(Ok(3)).unwrap())), Ok(3));
        assert!(!f.lately("A"));
        // 버튼은 대답이 없는 앱에도 전한다
        assert!(f.ask("A", |tx| Ok(held.push(tx))).is_err());
        assert_eq!(f.tell("A", |tx| Ok(tx.send(Ok(4)).unwrap())), Ok(4));
        assert_eq!((app_of("P!App#2"), app_of("a#b.exe#0")), ("P!App", "a#b.exe"));
        // 대답이 없는 것은 앱이 켜져 있는 동안 기억한다. 잊으면 그림을 달라고 할 때마다 다시 기다린다.
        for key in ["B", "B#art", "C"] {
            assert!(f.ask(key, |tx| Ok(held.push(tx))).is_err());
        }
        f.keep(|app| app == "B");
        assert_eq!((f.0.contains_key("B"), f.0.contains_key("B#art"), f.0.contains_key("C")), (true, true, false));
    }

    #[test]
    fn looks_for_a_missing_icon_a_few_more_times() {
        let (mut icons, start) = (Icons::default(), Instant::now());
        let at = |secs| start + Duration::from_secs(secs);
        assert!(icons.due("a", start));
        icons.tried("a", false, start);
        assert!(!icons.due("a", at(1)) && icons.due("a", at(2)) && icons.due("b", start));
        // 찾으면 그만 찾는다
        icons.tried("a", true, at(2));
        assert!(!icons.due("a", at(9999)));
        // 끝내 없으면 그만둔다
        for (i, wait) in [0, 2, 7, 22, 82].into_iter().enumerate() {
            assert!(icons.due("c", at(wait)), "{i}번째");
            icons.tried("c", false, at(wait));
        }
        assert!(!icons.due("c", at(9999)));
        // 껐다 켜면 처음부터
        icons.keep(|id| id == "a");
        assert!(icons.due("c", start) && !icons.due("a", at(9999)));
    }

    /// 곡이 바뀐 직후 Windows는 앞 곡의 그림을 주거나 아직 그림이 없다고 한다. 뒤늦게 온 그림도 보여야 한다.
    #[test]
    fn late_album_art_is_picked_up() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut a = Arts::default();
        assert!(a.due("P#0", "노래 1", Track::default(), at(0)));
        assert!(a.changed("P#0", None), "그림이 없다는 것도 처음에는 알린다");
        assert!(!a.due("P#0", "노래 1", Track::default(), at(100)));
        // 조금 뒤 다시 읽어, 달라졌을 때만 보낸다
        assert!(a.due("P#0", "노래 1", Track::default(), at(600)));
        assert!(a.changed("P#0", Some("그림 1")));
        assert!(a.due("P#0", "노래 1", Track::default(), at(1600)));
        assert!(!a.changed("P#0", Some("그림 1")));
        assert!(a.due("P#0", "노래 1", Track::default(), at(4000)));
        assert!(!a.changed("P#0", None), "잠깐 못 읽었다고 있던 그림을 지우지 않는다");
        // 큰 그림을 계속 읽지는 않는다
        let late = (10..600).filter(|s| a.due("P#0", "노래 1", Track::default(), at(s * 1000))).count();
        assert_eq!(late, 1);
        // 다음 곡: 처음부터 다시
        assert!(a.due("P#0", "노래 2", Track::default(), at(700_000)));
        assert!(a.changed("P#0", Some("그림 1")));
        assert!(a.due("P#0", "노래 2", Track::default(), at(700_600)));
        assert!(a.changed("P#0", Some("그림 2")));
        // 카드가 사라졌다 다시 생기면 다시 보낸다
        a.keep(|_| false);
        assert!(a.due("P#0", "노래 2", Track::default(), at(701_000)));
        assert!(a.changed("P#0", Some("그림 2")));
    }

    /// Firefox 계열은 그림 없는 페이지로 넘어가도 앞 곡의 그림을 Windows에 남겨 둔다 (Zen으로 확인).
    #[test]
    fn leftover_art_is_not_shown() {
        let t0 = Instant::now();
        let mut a = Arts::default();
        let mut n = 0;
        // 새 곡이 처음 보였을 때 화면에 보내는 그림. None은 "그림 없음"
        let mut play = |a: &mut Arts, id: &str, artist: bool, site: &str, bare: bool, pic: Option<&str>| {
            n += 1;
            let track = Track { gecko: true, artist, site: Some(site.into()), bare: Some(bare) };
            assert!(a.due(id, &n.to_string(), track, t0));
            assert!(a.changed(id, pic));
            pic.filter(|_| !a.hides(id)).map(String::from)
        };
        let kept = |s: &str| Some(s.to_string());
        assert_eq!(play(&mut a, "Z#0", true, "youtube.com", false, Some("노을")), kept("노을"));
        // 강의로 넘어감, 다음 강의, 다시 앞 곡
        assert_eq!(play(&mut a, "Z#0", false, "lms.test", true, Some("노을")), None);
        assert_eq!(play(&mut a, "Z#0", false, "lms.test", true, Some("노을")), None);
        assert_eq!(play(&mut a, "Z#0", true, "youtube.com", false, Some("노을")), kept("노을"));
        // 같은 앨범의 다음 곡
        assert_eq!(play(&mut a, "Z#0", true, "youtube.com", false, Some("노을")), kept("노을"));
        // 아티스트가 있어도 사이트가 달라졌으면 앞 사이트의 그림이다
        assert_eq!(play(&mut a, "Z#0", true, "radio.test", false, Some("노을")), None);
        assert_eq!(play(&mut a, "Z#0", true, "radio.test", false, Some("라디오")), kept("라디오"));
        // 카드가 사라졌다가 다른 번호로 돌아와도 그림은 남아 있다
        a.keep(|_| false);
        assert_eq!(play(&mut a, "Z#1", false, "lms.test", true, Some("라디오")), None);
        a.keep(|_| false);
        assert_eq!(play(&mut a, "Z#2", true, "radio.test", false, Some("라디오")), kept("라디오"));
        // 아티스트를 적지 않는 사이트의 시리즈는 그림이 정말 같다
        assert_eq!(play(&mut a, "Z#2", false, "pod.test", false, Some("팟캐스트")), kept("팟캐스트"));
        assert_eq!(play(&mut a, "Z#2", false, "pod.test", false, Some("팟캐스트")), kept("팟캐스트"));
        // 상태창을 켰을 때 이미 있던 그림: 사이트가 곡 정보를 준 재생만 믿는다
        assert_eq!(play(&mut a, "Y#0", false, "lms.test", true, Some("모름")), None);
        assert_eq!(play(&mut a, "X#0", false, "pod.test", false, Some("모름")), kept("모름"));
        assert_eq!(play(&mut a, "W#0", true, "youtube.com", true, Some("모름")), kept("모름"));
    }

    /// 사이트는 그림보다 1~2초 늦게 알아낸다. 그림도 늦게 온다.
    #[test]
    fn leftover_art_is_judged_again() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let song = |site: Option<&str>| Track { gecko: true, artist: true, site: site.map(Into::into), bare: site.map(|_| false) };
        let mut a = Arts::default();
        assert!(a.due("Z#0", "1", song(Some("a.test")), at(0)) && a.changed("Z#0", Some("그림 1")));
        assert!(a.due("Z#0", "2", song(None), at(10_000)) && a.changed("Z#0", Some("그림 1")) && !a.hides("Z#0"));
        assert!(!a.due("Z#0", "2", song(None), at(10_100)));
        assert!(a.due("Z#0", "2", song(Some("b.test")), at(10_200)), "다른 사이트로 밝혀졌다");
        assert!(a.changed("Z#0", Some("그림 1")) && a.hides("Z#0"), "보냈던 그림을 거둔다");
        assert!(!a.due("Z#0", "2", song(Some("b.test")), at(10_300)));
        assert!(a.due("Z#0", "2", song(Some("b.test")), at(10_600)));
        assert!(!a.changed("Z#0", Some("그림 1")), "이미 거뒀다");
        assert!(a.due("Z#0", "2", song(Some("b.test")), at(11_600)));
        assert!(a.changed("Z#0", Some("그림 2")) && !a.hides("Z#0"), "늦게 온 진짜 그림");
        // 켰을 때 있던 재생은 사이트를 알아낼 때까지 숨겨 두었다가 보여 준다
        let bare = |bare: Option<bool>| Track { gecko: true, bare, ..Default::default() };
        assert!(a.due("Y#0", "1", bare(None), at(0)) && a.changed("Y#0", Some("그림")) && a.hides("Y#0"));
        assert!(a.due("Y#0", "1", bare(Some(false)), at(100)) && a.changed("Y#0", Some("그림")) && !a.hides("Y#0"));
        // 다른 앱은 그림을 스스로 바꾼다
        assert!(a.due("P#0", "1", Track { artist: true, ..Default::default() }, at(0)) && a.changed("P#0", Some("표지")));
        assert!(a.due("P#0", "2", Track::default(), at(100)) && a.changed("P#0", Some("표지")) && !a.hides("P#0"));
    }

    #[test]
    fn time_does_not_flow_while_the_pc_sleeps() {
        let sec = 10_000_000;
        let mut naps = Naps::default();
        // 깨어 있던 시각(awake)은 잠든 동안 멈춘다. 100초에 잠들어 700초에 깼다.
        for (wall, awake) in [(99, 9), (100, 10), (700, 10), (701, 11)] {
            naps.note(wall * sec, awake * sec);
        }
        assert_eq!(naps.since(40 * sec), 600 * sec);
        // 깬 뒤에 앱이 위치를 새로 알렸으면 빼지 않는다
        assert_eq!((naps.since(700 * sec), naps.since(701 * sec)), (0, 0));
        // PC가 바빠 늦게 본 것과 시계가 조금 맞춰진 것은 잠든 것이 아니다
        naps.note(731 * sec, 40 * sec);
        naps.note(725 * sec, 41 * sec);
        assert_eq!(naps.since(701 * sec), 0);
        assert_eq!(flowed(30.0, 40 * sec, 701 * sec - naps.since(40 * sec), 1.0), 91.0);
    }

    #[test]
    fn position_follows_the_playback_rate() {
        let sec = 10_000_000;
        assert_eq!(flowed(30.0, 5 * sec, 9 * sec, rate_of(Some(2.0))), 38.0);
        assert_eq!(flowed(30.0, 5 * sec, 9 * sec, rate_of(Some(0.5))), 32.0);
        assert_eq!(flowed(30.0, 5 * sec, 9 * sec, rate_of(Some(1.0))), 34.0);
        // 시각을 모르거나 시계가 뒤로 갔으면 알린 위치 그대로
        assert_eq!((flowed(30.0, 0, 9 * sec, 2.0), flowed(30.0, 9 * sec, 5 * sec, 2.0)), (30.0, 30.0));
        for odd in [None, Some(0.0), Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
            assert_eq!(rate_of(odd), 1.0, "{odd:?}");
        }
        // 응답 없는 앱의 카드를 그대로 두는 동안에도 배속대로 흐른다
        let t0 = Instant::now();
        let tab = Tab { id: 7, title: "강의".into(), duration: 600.0, playing: true, rate: 2.0, ..Default::default() };
        let browser = link::Browser { key: 3, app: r"C:\b\chrome.exe".into(), tabs: vec![], previews: vec![] };
        let card = MediaState { position: 100.0, ..tab_state(&Source::resolve(&browser.app), &browser, &tab) };
        let mut s = Sent::new(t0);
        s.news(std::slice::from_ref(&card), t0);
        assert_eq!(s.shown(&card.id, t0 + Duration::from_secs(5)).unwrap().position, 110.0);
        // 재생 중에 배속만 바뀌어도 화면에 바로 알린다
        let later = t0 + Sent::HURRY + Duration::from_secs(5);
        s.news(std::slice::from_ref(&card), later);
        assert!(!s.news(std::slice::from_ref(&card), later + Duration::from_millis(500)));
        assert!(s.news(&[MediaState { rate: 1.5, ..card }], later + Duration::from_millis(600)));
    }

    /// 유튜브 쇼츠처럼 이전·다음을 등록하지 않은 페이지의 버튼은 흐리게. 다른 앱의 버튼은 그대로 둔다.
    #[test]
    fn only_browsers_can_turn_buttons_off() {
        let shorts = Some([false, true, false]);
        assert_eq!(trusted(true, shorts), shorts);
        assert_eq!(trusted(false, shorts), None);
        assert_eq!(trusted(true, None), None);
        // 재생 중에 버튼만 달라져도 화면에 알린다
        let t0 = Instant::now();
        let tab = Tab { id: 7, title: "영상".into(), duration: 600.0, playing: true, ..Default::default() };
        let browser = link::Browser { key: 3, app: r"C:\b\chrome.exe".into(), tabs: vec![], previews: vec![] };
        let card = MediaState { buttons: shorts, ..tab_state(&Source::resolve(&browser.app), &browser, &tab) };
        let mut s = Sent::new(t0);
        let later = t0 + Sent::HURRY + Duration::from_secs(1);
        s.news(std::slice::from_ref(&card), later);
        assert!(!s.news(std::slice::from_ref(&card), later + Duration::from_millis(500)));
        assert!(s.news(&[MediaState { buttons: Some([true; 3]), ..card }], later + Duration::from_millis(600)));
    }

    #[test]
    fn repeats_only_what_changed() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let card = |position: f64, updated: f64, playing: bool| {
            let tab = Tab { id: 7, title: "노래".into(), url: "https://a.com/".into(), duration: 200.0, playing, ..Default::default() };
            let browser = link::Browser { key: 3, app: r"C:\b\chrome.exe".into(), tabs: vec![], previews: vec![] };
            vec![MediaState { position, updated, ..tab_state(&Source::resolve(&browser.app), &browser, &tab) }]
        };
        let mut s = Sent::new(at(0));
        // 켠 직후와 조작한 직후에는 화면이 놓치지 않게 늘 보낸다
        assert!((0..20).all(|i| s.news(&card(5.0, 1.0, false), at(i * 500))));
        let from = 20_000;
        s.news(&card(5.0, 1.0, false), at(from));
        // 멈춰 있으면 2초에 한 번
        assert_eq!((1..=16).filter(|i| s.news(&card(5.0, 1.0, false), at(from + i * 500))).count(), 4);
        // 재생 중: 위치는 흐른 시간만큼만 달라졌으니 새 소식이 아니다
        assert!(s.news(&card(5.0, 2.0, true), at(30_000)));
        assert!(!s.news(&card(5.5, 2.0, true), at(30_500)));
        assert!(s.news(&card(90.0, 3.0, true), at(31_000)), "앱이 새 위치를 알렸다");
        assert!(s.news(&card(90.0, 3.0, false), at(31_500)), "멈췄다");
        assert!(s.news(&card(80.0, 3.0, false), at(32_000)), "멈춘 채 옮겼다");
        s.hurry(at(32_100));
        assert!((0..18).all(|i| s.news(&card(80.0, 3.0, false), at(32_500 + i * 500))));
        assert!(s.news(&[], at(50_000)), "모두 꺼졌다");
        assert!(!s.news(&[], at(60_000)), "없다는 소식은 한 번만");
    }

    /// 확장이 모르는 재생(시크릿 창 등)은 처음에만 잠깐 기다린다. 오래 켜 두어도 카드가 다시 숨지 않는다.
    #[test]
    fn a_long_incognito_video_does_not_blink() {
        let t0 = Instant::now();
        let mut tabs = Tabs::default();
        let hidden = |tabs: &mut Tabs, s: u64, on: &[&str]| {
            let now = t0 + Duration::from_secs(s);
            tabs.forget(|id| on.contains(&id));
            on.contains(&"C#0") && tabs.just_seen("C#0", now)
        };
        assert!(hidden(&mut tabs, 0, &["C#0"]) && hidden(&mut tabs, 2, &["C#0"]));
        let again: Vec<_> = (3..20_000).filter(|s| hidden(&mut tabs, *s, &["C#0"])).collect();
        assert!(again.is_empty(), "{again:?}초에 카드가 사라졌다");
        // 꺼진 것은 잊는다
        hidden(&mut tabs, 20_001, &[]);
        assert!(tabs.strangers.is_empty());
    }

    /// 소리를 켜 둔 유튜브 미리보기는 Windows의 미디어 목록에도 올라온다. 3초가 지나도 카드로 보이면 안 된다.
    #[test]
    fn youtube_hover_previews_get_no_card() {
        let app = r"C:\b\chrome.exe";
        let preview = link::Preview { title: "숲의 하루".into(), duration: 600.4 };
        let linked = (Source::resolve(app), link::Browser { key: 3, app: app.into(), tabs: vec![], previews: vec![preview] });
        let card = |title: &str, duration| MediaState { title: title.into(), duration, ..tab_state(&linked.0, &linked.1, &Tab::default()) };
        let covered = |state: &MediaState| {
            let mut tabs = Tabs::default();
            tabs.strangers.insert("C#0".into(), Instant::now() - Duration::from_secs(10));
            tabs.covers("C#0", &linked.0, &[&linked], state)
        };
        assert!(covered(&card("숲의 하루", 0.0)));
        assert!(covered(&card("다른 이름", 600.0)));
        assert!(!covered(&card("시크릿 창의 영상", 90.0)), "확장이 모르는 재생은 그대로 보인다");
    }

    #[test]
    fn unknown_browser_gets_cards_for_its_tabs() {
        let app = r"C:\New Browser\new.exe";
        let tab = Tab { id: 7, title: "(2) 밤 산책 - 예시".into(), url: "https://www.example.com/1".into(), level: 40, ..Default::default() };
        let browser = link::Browser { key: 3, app: app.into(), tabs: vec![tab.clone()], previews: vec![] };
        let card = tab_state(&Source::resolve(app), &browser, &tab);
        // 탭 카드면 음량·재생·닫기가 모두 확장을 거쳐 이 탭에만 간다
        assert_eq!((tab_of(&card.id), card.tab, card.browser), (Some((3, 7)), true, true));
        assert_eq!((card.title.as_str(), card.site.as_deref()), ("밤 산책 - 예시", Some("example.com")));
        assert_eq!((card.volume, card.name.as_deref()), (Some(Volume { level: 40, muted: false }), Some("new")));
    }
}
