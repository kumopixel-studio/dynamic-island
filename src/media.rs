//! Background worker for Windows SMTC (GlobalSystemMediaTransportControls).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamWithContentType};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::state::{MediaInfo, RgbaImage};

#[derive(Debug, Clone, Copy)]
pub enum MediaCommand {
    TogglePlayPause,
    Next,
    Previous,
}

pub enum MediaEvent {
    Updated(MediaInfo),
}

pub struct MediaWorker {
    pub tx_cmd: Sender<MediaCommand>,
    pub rx_event: Receiver<MediaEvent>,
}

pub fn spawn_media_worker(hwnd_raw: isize, notify_msg: u32) -> MediaWorker {
    let (tx_cmd, rx_cmd) = channel::<MediaCommand>();
    let (tx_event, rx_event) = channel::<MediaEvent>();

    thread::Builder::new()
        .name("smtc-worker".to_string())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            run_media_loop(hwnd_raw, notify_msg, rx_cmd, tx_event);
            CoUninitialize();
        })
        .expect("failed to spawn SMTC worker thread");

    MediaWorker { tx_cmd, rx_event }
}

fn run_media_loop(
    hwnd_raw: isize,
    notify_msg: u32,
    rx_cmd: Receiver<MediaCommand>,
    tx_event: Sender<MediaEvent>,
) {
    let manager = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .and_then(|op| op.join())
    {
        Ok(m) => m,
        Err(_) => return,
    };

    let mut last_signature = String::new();
    let mut last_thumb_hash: u64 = 0;
    let mut cached_thumb: Option<RgbaImage> = None;
    let mut cached_dominant: Option<u32> = None;
    let mut last_progress_bucket: i32 = -1;

    loop {
        while let Ok(cmd) = rx_cmd.try_recv() {
            if let Ok(session) = manager.GetCurrentSession() {
                match cmd {
                    MediaCommand::TogglePlayPause => {
                        let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.join());
                    }
                    MediaCommand::Next => {
                        let _ = session.TrySkipNextAsync().and_then(|op| op.join());
                    }
                    MediaCommand::Previous => {
                        let _ = session.TrySkipPreviousAsync().and_then(|op| op.join());
                    }
                }
            }
        }

        let info = read_current_media(
            &manager,
            &mut last_thumb_hash,
            &mut cached_thumb,
            &mut cached_dominant,
        );
        let progress_bucket = info
            .progress
            .map(|p| (p * 200.0).round() as i32)
            .unwrap_or(-1);
        let sig = format!(
            "{}|{}|{}|{}|{}",
            info.active, info.playing, info.title, info.artist, info.thumbnail_id
        );

        if sig != last_signature || progress_bucket != last_progress_bucket {
            last_signature = sig;
            last_progress_bucket = progress_bucket;
            if tx_event.send(MediaEvent::Updated(info)).is_err() {
                break;
            }
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd_raw as _)), notify_msg, WPARAM(0), LPARAM(0));
            }
        }

        match rx_cmd.recv_timeout(Duration::from_millis(750)) {
            Ok(cmd) => {
                if let Ok(session) = manager.GetCurrentSession() {
                    match cmd {
                        MediaCommand::TogglePlayPause => {
                            let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.join());
                        }
                        MediaCommand::Next => {
                            let _ = session.TrySkipNextAsync().and_then(|op| op.join());
                        }
                        MediaCommand::Previous => {
                            let _ = session.TrySkipPreviousAsync().and_then(|op| op.join());
                        }
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn read_current_media(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    last_thumb_hash: &mut u64,
    cached_thumb: &mut Option<RgbaImage>,
    cached_dominant: &mut Option<u32>,
) -> MediaInfo {
    let session = match manager.GetCurrentSession() {
        Ok(s) => s,
        Err(_) => {
            *last_thumb_hash = 0;
            *cached_thumb = None;
            *cached_dominant = None;
            return MediaInfo::default();
        }
    };

    let playing = session
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let progress = read_timeline_progress(&session);

    let props = match session.TryGetMediaPropertiesAsync().and_then(|op| op.join()) {
        Ok(p) => p,
        Err(_) => return MediaInfo::default(),
    };

    let title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();

    if title.is_empty() && artist.is_empty() {
        *last_thumb_hash = 0;
        *cached_thumb = None;
        *cached_dominant = None;
        return MediaInfo::default();
    }

    let mut track_hasher = DefaultHasher::new();
    title.hash(&mut track_hasher);
    artist.hash(&mut track_hasher);
    let track_hash = track_hasher.finish();

    if track_hash != *last_thumb_hash {
        *last_thumb_hash = track_hash;
        *cached_thumb = props
            .Thumbnail()
            .ok()
            .and_then(|thumb_ref| thumb_ref.OpenReadAsync().ok()?.join().ok())
            .and_then(|stream| decode_thumbnail_stream(&stream));
        *cached_dominant = cached_thumb.as_ref().and_then(extract_dominant_rgb);
    }

    MediaInfo {
        active: true,
        playing,
        title,
        artist,
        progress,
        thumbnail_id: if cached_thumb.is_some() {
            track_hash
        } else {
            0
        },
        thumbnail: cached_thumb.clone(),
        dominant_rgb: *cached_dominant,
    }
}

/// Samples a premultiplied BGRA image to extract a tasteful dominant accent color (`0xRRGGBB`).
pub fn extract_dominant_rgb(img: &RgbaImage) -> Option<u32> {
    let total_px = (img.width as usize).saturating_mul(img.height as usize);
    if total_px == 0 || img.bgra.len() < total_px * 4 {
        return None;
    }
    let step = (total_px / 400).max(1);

    let mut sat_r = 0u64;
    let mut sat_g = 0u64;
    let mut sat_b = 0u64;
    let mut sat_n = 0u64;

    let mut all_r = 0u64;
    let mut all_g = 0u64;
    let mut all_b = 0u64;
    let mut all_n = 0u64;

    let mut idx = 0usize;
    while idx < total_px {
        let base = idx * 4;
        let a = img.bgra[base + 3] as u32;
        if a > 180 {
            let b = ((img.bgra[base] as u32 * 255) / a).min(255);
            let g = ((img.bgra[base + 1] as u32 * 255) / a).min(255);
            let r = ((img.bgra[base + 2] as u32 * 255) / a).min(255);
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = max_c - min_c;
            let lum = (r * 299 + g * 587 + b * 114) / 1000;

            if lum > 22 && lum < 238 {
                all_r += r as u64;
                all_g += g as u64;
                all_b += b as u64;
                all_n += 1;
            }
            if sat >= 28 && lum >= 35 && lum <= 225 {
                sat_r += r as u64;
                sat_g += g as u64;
                sat_b += b as u64;
                sat_n += 1;
            }
        }
        idx += step;
    }

    let (r, g, b) = if sat_n >= 4 {
        (sat_r / sat_n, sat_g / sat_n, sat_b / sat_n)
    } else if all_n > 0 {
        (all_r / all_n, all_g / all_n, all_b / all_n)
    } else {
        return None;
    };

    Some(((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
}

fn read_timeline_progress(session: &GlobalSystemMediaTransportControlsSession) -> Option<f32> {
    let timeline = session.GetTimelineProperties().ok()?;
    let start = timeline.StartTime().ok()?.duration;
    let end = timeline.EndTime().ok()?.duration;
    let pos = timeline.Position().ok()?.duration;
    let total = end - start;
    if total <= 0 {
        return None;
    }
    Some(((pos - start) as f64 / total as f64).clamp(0.0, 1.0) as f32)
}

pub fn decode_thumbnail_stream(stream: &IRandomAccessStreamWithContentType) -> Option<RgbaImage> {
    let size = stream.Size().ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;

    decode_image_bytes_to_pbgra(&bytes)
}

pub fn decode_image_bytes_to_pbgra(bytes: &[u8]) -> Option<RgbaImage> {
    unsafe {
        let mem_stream = SHCreateMemStream(Some(bytes))?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&mem_stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let mut width = 0u32;
        let mut height = 0u32;
        converter.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 || width > 2048 || height > 2048 {
            return None;
        }

        let stride = width.checked_mul(4)?;
        let total = stride.checked_mul(height)?;
        let mut bgra = vec![0u8; total as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut bgra)
            .ok()?;

        Some(RgbaImage {
            width,
            height,
            bgra,
        })
    }
}
