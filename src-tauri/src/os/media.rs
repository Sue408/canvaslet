//! SMTC 媒体会话原语（OS 接口层）：会话快照 / 封面原始数据 / 媒体控制。
//!
//! WinRT 调用集中在常驻 MTA 线程 `os.media.mta`（STA 线程直接同步等待 WinRT 异步会死锁）；
//! 调用方只等应答，不关心 COM 套间。只返回事实与错误，缓存 / 推送裁剪归 data/media。

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Foundation::TimeSpan;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::HSTRING;

/// 封面原始数据上限（异常大图直接放弃）。
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;
/// 采样应答超时：SMTC 卡住时按无会话降级，不把调用方拖死。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// 会话管理器空闲重建周期。
const MANAGER_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
    Closed,
    Changing,
    Opened,
}

impl PlaybackStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
            Self::Closed => "closed",
            Self::Changing => "changing",
            Self::Opened => "opened",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaOp {
    PlayPause,
    Next,
    Previous,
    Stop,
}

/// 当前媒体会话快照（不含封面字节；封面由 `thumbnail` 单独按需拉取）。
#[derive(Debug, Clone)]
pub(crate) struct SessionSnapshot {
    pub(crate) source_app_id: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) artist: Option<String>,
    pub(crate) album: Option<String>,
    pub(crate) status: PlaybackStatus,
    pub(crate) position_ms: i64,
    pub(crate) duration_ms: i64,
}

/// 封面缩略图原始数据（MIME 已识别或嗅探）。
#[derive(Debug, Clone)]
pub(crate) struct CoverData {
    pub(crate) mime: String,
    pub(crate) bytes: Vec<u8>,
}

enum Request {
    Snapshot(Sender<Option<SessionSnapshot>>),
    Thumbnail(Sender<Option<CoverData>>),
    Control(MediaOp, Sender<Result<(), String>>),
}

static WORKER: OnceLock<Mutex<Sender<Request>>> = OnceLock::new();

/// 当前会话快照；无会话 / 超时 / 线程不可用 → None。
pub(crate) fn snapshot() -> Option<SessionSnapshot> {
    let (reply, answer) = mpsc::channel();
    send(Request::Snapshot(reply))?;
    answer.recv_timeout(REQUEST_TIMEOUT).ok().flatten()
}

/// 当前会话封面原始数据；按需调用（热窗缓存由 data/media 决定何时探测）。
pub(crate) fn thumbnail() -> Option<CoverData> {
    let (reply, answer) = mpsc::channel();
    send(Request::Thumbnail(reply))?;
    answer.recv_timeout(REQUEST_TIMEOUT).ok().flatten()
}

/// 媒体控制；无会话 / 操作未生效 → Err（英文原因）。
pub(crate) fn control(op: MediaOp) -> Result<(), String> {
    let (reply, answer) = mpsc::channel();
    send(Request::Control(op, reply)).ok_or_else(|| "media worker unavailable".to_string())?;
    answer
        .recv_timeout(REQUEST_TIMEOUT)
        .map_err(|_| "media control timed out".to_string())?
}

fn send(request: Request) -> Option<()> {
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Request>();
        if let Err(err) = std::thread::Builder::new()
            .name("os.media.mta".to_string())
            .spawn(move || worker_loop(rx))
        {
            let _ = err;
        }
        Mutex::new(tx)
    });
    let sender = tx.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    sender.send(request).ok()
}

fn worker_loop(rx: Receiver<Request>) {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let mut manager: Option<SessionManager> = None;
    let mut manager_at = Instant::now()
        .checked_sub(MANAGER_TTL)
        .unwrap_or_else(Instant::now);
    let mut live = false;
    while let Ok(request) = rx.recv() {
        match request {
            Request::Snapshot(reply) => {
                if manager.is_none() || (!live && manager_at.elapsed() >= MANAGER_TTL) {
                    manager = SessionManager::RequestAsync()
                        .ok()
                        .and_then(|operation| operation.join().ok());
                    manager_at = Instant::now();
                }
                let snapshot = manager.as_ref().and_then(read_session);
                live = snapshot.is_some();
                let _ = reply.send(snapshot);
            }
            Request::Thumbnail(reply) => {
                let cover = manager.as_ref().and_then(read_current_thumbnail);
                let _ = reply.send(cover);
            }
            Request::Control(op, reply) => {
                let outcome = perform_control(op);
                let _ = reply.send(outcome);
            }
        }
    }
}

fn read_session(manager: &SessionManager) -> Option<SessionSnapshot> {
    let session = manager.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let playback = session.GetPlaybackInfo().ok()?;
    let timeline = session.GetTimelineProperties().ok()?;
    let status = playback
        .PlaybackStatus()
        .ok()
        .map(|status| status_from_winrt(&status))
        .unwrap_or(PlaybackStatus::Closed);
    let position_ms = timeline.Position().ok().map(ts_ms).unwrap_or(0);
    let start_ms = timeline.StartTime().ok().map(ts_ms).unwrap_or(0);
    let end_ms = timeline.EndTime().ok().map(ts_ms).unwrap_or(0);
    Some(SessionSnapshot {
        source_app_id: hstring_opt(session.SourceAppUserModelId()),
        title: hstring_opt(props.Title()),
        artist: hstring_opt(props.Artist()),
        album: hstring_opt(props.AlbumTitle()),
        status,
        position_ms,
        duration_ms: (end_ms - start_ms).max(0),
    })
}

fn read_current_thumbnail(manager: &SessionManager) -> Option<CoverData> {
    let session = manager.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let thumb = props.Thumbnail().ok()?;
    read_thumbnail(&thumb)
}

fn read_thumbnail(thumb: &IRandomAccessStreamReference) -> Option<CoverData> {
    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > MAX_COVER_BYTES {
        return None;
    }
    let mime = stream
        .ContentType()
        .ok()
        .map(|value| value.to_string())
        .filter(|value| value.starts_with("image/") && value.len() <= 32);
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let mut loaded = 0u32;
    while (loaded as usize) < size {
        let count = reader
            .LoadAsync((size - loaded as usize) as u32)
            .ok()?
            .join()
            .ok()?;
        if count == 0 {
            break;
        }
        loaded += count;
    }
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = mime.unwrap_or_else(|| sniff_image_mime(&bytes).to_string());
    Some(CoverData { mime, bytes })
}

fn sniff_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.starts_with(b"RIFF") && bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/png"
    }
}

fn perform_control(op: MediaOp) -> Result<(), String> {
    let manager = SessionManager::RequestAsync()
        .and_then(|operation| operation.join())
        .map_err(|err| format!("media session manager unavailable: {err}"))?;
    let session = manager
        .GetCurrentSession()
        .map_err(|_| "no active media session".to_string())?;
    let operation = match op {
        MediaOp::PlayPause => session.TryTogglePlayPauseAsync(),
        MediaOp::Next => session.TrySkipNextAsync(),
        MediaOp::Previous => session.TrySkipPreviousAsync(),
        MediaOp::Stop => session.TryStopAsync(),
    }
    .map_err(|err| format!("media control call failed: {err}"))?;
    let applied = operation
        .join()
        .map_err(|err| format!("media control wait failed: {err}"))?;
    if !applied {
        return Err("media control not applied (session may have changed)".to_string());
    }
    Ok(())
}

fn hstring_opt(raw: windows::core::Result<HSTRING>) -> Option<String> {
    let value = raw.ok()?.to_string();
    if value.is_empty() { None } else { Some(value) }
}

fn ts_ms(ts: TimeSpan) -> i64 {
    ts.Duration / 10_000
}

fn status_from_winrt(status: &PStatus) -> PlaybackStatus {
    if *status == PStatus::Playing {
        PlaybackStatus::Playing
    } else if *status == PStatus::Paused {
        PlaybackStatus::Paused
    } else if *status == PStatus::Stopped {
        PlaybackStatus::Stopped
    } else if *status == PStatus::Changing {
        PlaybackStatus::Changing
    } else if *status == PStatus::Closed {
        PlaybackStatus::Closed
    } else {
        PlaybackStatus::Opened
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniff_finds_common_formats() {
        assert_eq!(sniff_image_mime(&[0x89, b'P', b'N', b'G', 0]), "image/png");
        assert_eq!(sniff_image_mime(&[0xFF, 0xD8, 0xFF]), "image/jpeg");
        assert_eq!(sniff_image_mime(b"RIFF1234WEBPVP8 "), "image/webp");
        assert_eq!(sniff_image_mime(b"GIF89a"), "image/gif");
    }

    #[test]
    fn status_mapping_covers_all_variants() {
        assert_eq!(status_from_winrt(&PStatus::Playing).as_str(), "playing");
        assert_eq!(status_from_winrt(&PStatus::Paused).as_str(), "paused");
        assert_eq!(status_from_winrt(&PStatus::Stopped).as_str(), "stopped");
        assert_eq!(status_from_winrt(&PStatus::Changing).as_str(), "changing");
        assert_eq!(status_from_winrt(&PStatus::Closed).as_str(), "closed");
        assert_eq!(status_from_winrt(&PStatus::Opened).as_str(), "opened");
    }

    #[test]
    fn timespan_to_ms() {
        assert_eq!(ts_ms(TimeSpan { Duration: 10_000 }), 1);
        assert_eq!(
            ts_ms(TimeSpan {
                Duration: 123_456_789
            }),
            12_345
        );
    }
}
