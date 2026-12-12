//! What is playing (music, video) and its transport buttons, through the Windows system media session.
use windows::core::Interface;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IInputStream};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Where it is and how long it is, in milliseconds; 0 when the player does not say (a live stream).
    pub position_ms: u64,
    pub duration_ms: u64,
    /// When the player reported `position_ms` (Unix ms), if it said; the position has moved on since while it plays.
    pub updated_ms: Option<u64>,
    /// The player lets the position be changed.
    pub can_seek: bool,
}

fn session() -> Option<GlobalSystemMediaTransportControlsSession> {
    // SAFETY: COM is initialised for this thread (a repeat call is harmless).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .join()
        .ok()?
        .GetCurrentSession()
        .ok()
}

/// Whether Windows answers for the media sessions at all, and the title of the current one if there is one.
pub fn probe() -> (bool, Option<String>) {
    // SAFETY: COM is initialised for this thread (a repeat call is harmless).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let reachable = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()
        .and_then(|a| a.join().ok())
        .is_some();
    (reachable, now_playing().map(|m| m.title))
}

/// The current media session, or None when nothing is playing or paused.
pub fn now_playing() -> Option<Media> {
    let s = session()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let playing = s
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok())
        .is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    // shortcut: assumes a playback rate of 1, upgrade when a player with another speed shows a drifting line.
    let (position_ms, duration_ms, updated_ms) = s
        .GetTimelineProperties()
        .ok()
        .map(|t| {
            let tick = |r: windows::core::Result<windows::Foundation::TimeSpan>| {
                r.map(|v| v.Duration).unwrap_or(0)
            };
            let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
            orbit_core::bar_items::media_timeline(
                tick(t.StartTime()),
                tick(t.EndTime()),
                tick(t.Position()),
                updated,
            )
        })
        .unwrap_or((0, 0, None));
    let can_seek = duration_ms > 0
        && s.GetPlaybackInfo()
            .ok()
            .and_then(|i| i.Controls().ok())
            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
            .unwrap_or(false);
    Some(Media {
        title,
        artist: props.Artist().map(|a| a.to_string()).unwrap_or_default(),
        playing,
        position_ms,
        duration_ms,
        updated_ms,
        can_seek,
    })
}

/// The cover picture of the current track as `(mime type, bytes)`, when the player gives one and it is not too big to send.
pub fn cover() -> Option<(String, Vec<u8>)> {
    let s = session()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 600_000 {
        return None;
    }
    let mime = stream.ContentType().ok()?.to_string();
    let reader = DataReader::CreateDataReader(&stream.cast::<IInputStream>().ok()?).ok()?;
    reader.LoadAsync(size as u32).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some((mime, bytes))
}

/// Moves the playback position (milliseconds), when the player allows it.
pub fn seek(ms: u64) {
    if let Some(s) = session() {
        let _ = s
            .TryChangePlaybackPositionAsync((ms.min(i64::MAX as u64 / 10_000) * 10_000) as i64)
            .and_then(|a| a.join());
    }
}

pub fn play_pause() {
    if let Some(s) = session() {
        let _ = s.TryTogglePlayPauseAsync().and_then(|a| a.join());
    }
}

pub fn next() {
    if let Some(s) = session() {
        let _ = s.TrySkipNextAsync().and_then(|a| a.join());
    }
}

pub fn previous() {
    if let Some(s) = session() {
        let _ = s.TrySkipPreviousAsync().and_then(|a| a.join());
    }
}
