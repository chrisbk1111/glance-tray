//! 시험용 재생기 (tests/app_test.py가 켠다). 창과 소리 없이 Windows 미디어 세션만 만든다.
//! 받은 버튼을 한 줄씩 적고, 표준 입력으로 받은 말대로 한다: "title 제목", "stop"(정지로 알림), 입력이 끝나면 꺼진다.

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{HSTRING, Result};

fn main() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let title = std::env::args().nth(1).unwrap_or_default();
    let player = MediaPlayer::new()?;
    player.SetIsMuted(true)?;
    player.CommandManager()?.SetIsEnabled(false)?;
    let controls = player.SystemMediaTransportControls()?;
    controls.SetIsEnabled(true)?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsNextEnabled(true)?;
    controls.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
    let art = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&art)?;
    writer.WriteBytes(include_bytes!("../icons/32x32.png"))?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    let show = |title: &str| -> Result<()> {
        let display = controls.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        display.MusicProperties()?.SetTitle(&HSTRING::from(title))?;
        display.MusicProperties()?.SetArtist(&HSTRING::from("시험 가수"))?;
        display.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&art)?)?;
        display.Update()
    };
    show(&title)?;
    let length = TimeSpan { Duration: 200 * 10_000_000 };
    let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
    timeline.SetEndTime(length)?;
    timeline.SetMaxSeekTime(length)?;
    controls.UpdateTimelineProperties(&timeline)?;
    controls.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(|c, e| {
        if let (Some(c), Some(e)) = (c.as_ref(), e.as_ref()) {
            match e.Button()? {
                Button::Play => { println!("play"); c.SetPlaybackStatus(MediaPlaybackStatus::Playing)?; }
                Button::Pause => { println!("pause"); c.SetPlaybackStatus(MediaPlaybackStatus::Paused)?; }
                Button::Next => println!("next"),
                other => println!("{other:?}"),
            }
        }
        Ok(())
    }))?;
    println!("ready");
    for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
        match line.split_once(' ') {
            Some(("title", t)) => show(t)?,
            _ => controls.SetPlaybackStatus(MediaPlaybackStatus::Stopped)?,
        }
    }
    Ok(())
}
