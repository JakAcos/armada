use super::Kind;
use crate::state::State;
use rune::{AppHandle, AudioClip, AudioClipPlayer};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

const COMPLETION: &[u8] =
    include_bytes!("../../../../apps/web/src/assets/notification-completion.mp3");
const INPUT: &[u8] = include_bytes!("../../../../apps/web/src/assets/notification-input.mp3");

fn decode(kind: Kind) -> Option<AudioClip> {
    let bytes = match kind {
        Kind::Completion => COMPLETION,
        Kind::Input => INPUT,
    };
    AudioClip::decode(bytes.to_vec()).ok()
}

pub(super) fn start(handle: AppHandle<State>) -> Option<SyncSender<Kind>> {
    let (sender, requests) = sync_channel::<Kind>(2);
    rune::task::spawn("armada-alert", move || {
        let mut players = [None, None];
        loop {
            let kind = match requests.recv_timeout(Duration::from_secs(8)) {
                Ok(kind) => kind,
                Err(RecvTimeoutError::Timeout) => {
                    players = [None, None];
                    let Ok(kind) = requests.recv() else { break };
                    kind
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let slot = &mut players[kind as usize];
            if slot.is_none() {
                *slot = decode(kind).and_then(|clip| AudioClipPlayer::open(clip).ok());
                let failed = slot.is_none();
                handle.update(move |s, _| s.alerts.audio_failed = failed);
            }
            if let Some(player) = slot
                && !player.is_playing()
            {
                player.play();
            }
        }
    })
    .ok()?;
    Some(sender)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_player_accepts_both_bundled_mp3_cues() {
        for kind in [Kind::Input, Kind::Completion] {
            let clip = decode(kind).expect("audio clip");
            assert!(!clip.samples().is_empty());
            assert!(clip.samples().iter().any(|sample| sample.abs() > 0.01));
            let player = AudioClipPlayer::open_silent(clip).expect("audio backend");
            player.play();
            assert!(player.is_playing());
        }
    }
}
