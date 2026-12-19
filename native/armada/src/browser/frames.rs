use super::protocol::Frame;
use crate::state::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use rune::{AppHandle, Pixels};
use rune_jpeg::{DecodeLimits, decode_rgba8};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;

fn decode(data: &str) -> Option<Pixels> {
    let limits = DecodeLimits {
        max_width: 7680,
        max_height: 4320,
        max_pixels: 3840 * 2160,
        max_bytes: 64 * 1024 * 1024,
        ..Default::default()
    };
    if data.len() > 12 * 1024 * 1024 {
        return None;
    }
    let frame = decode_rgba8(&STANDARD.decode(data).ok()?, limits).ok()?;
    Some(Pixels::from_rgba(
        frame.info.width,
        frame.info.height,
        frame.pixels,
    ))
}

pub fn decoder(window: AppHandle<State>) -> SyncSender<Frame> {
    let (send, requests) = sync_channel::<Frame>(1);
    thread::spawn(move || {
        for Frame { id, sequence, data } in requests {
            let pixels = decode(&data);
            window.update(move |s, _| s.browser_frame(id, sequence, pixels));
        }
    });
    send
}
