//! Plays the background music in a thread of its own, so that neither the
//! preparation of the piece nor a slow sound device can hold up the game.
//!
//! Turning the music off closes the sound device; turning it back on goes on
//! from the same place. Without a sound device, or when it is unplugged, the
//! game stays silent and tries again every few seconds.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use rodio::cpal::ErrorKind;
use rodio::{ChannelCount, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};

use solvable_klondike::music;

/// Kept low: the music stays behind the game.
const VOLUME: f32 = 0.22;
const RETRY: Duration = Duration::from_secs(3);

enum Event {
    Switch(bool),
    /// The sound device with this number stopped working.
    Lost(u32),
}

pub struct Music {
    on: bool,
    events: Sender<Event>,
}

impl Music {
    pub fn new() -> Self {
        let (events, inbox) = mpsc::channel();
        let lost = events.clone();
        thread::spawn(move || run(inbox, lost));
        Self { on: false, events }
    }

    /// Called at each frame with the player's choice; only a change does something.
    pub fn set(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            let _ = self.events.send(Event::Switch(on));
        }
    }
}

fn run(inbox: Receiver<Event>, lost: Sender<Event>) {
    let mut on = false;
    let mut piece: Option<Arc<[i16]>> = None;
    let place = Arc::new(AtomicUsize::new(0));
    let mut output: Option<(MixerDeviceSink, Player)> = None;
    let mut number = 0;
    loop {
        let event = if on && output.is_none() {
            inbox.recv_timeout(RETRY)
        } else {
            inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match event {
            Ok(Event::Switch(choice)) => on = choice,
            Ok(Event::Lost(which)) => {
                if which == number {
                    output = None;
                }
                // The device is opened again after a pause, not at once.
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !on {
            if let Some((_, player)) = &output {
                fade(player, VOLUME, 0.0);
            }
            output = None;
        } else if output.is_none() {
            let samples = piece.get_or_insert_with(|| music::render().into()).clone();
            number += 1;
            output = open(Looped { samples, place: place.clone() }, number, lost.clone());
            if let Some((_, player)) = &output {
                fade(player, 0.0, VOLUME);
            }
        }
    }
}

fn open(source: Looped, number: u32, lost: Sender<Event>) -> Option<(MixerDeviceSink, Player)> {
    let mut device = DeviceSinkBuilder::from_default_device()
        .ok()?
        .with_error_callback(move |error| {
            let harmless =
                [ErrorKind::DeviceChanged, ErrorKind::RealtimeDenied, ErrorKind::Xrun];
            if !harmless.contains(&error.kind()) {
                let _ = lost.send(Event::Lost(number));
            }
        })
        .open_stream()
        .ok()?;
    device.log_on_drop(false);
    let player = Player::connect_new(device.mixer());
    player.set_volume(0.0);
    player.append(source);
    Some((device, player))
}

/// A sudden start or stop would click.
fn fade(player: &Player, from: f32, to: f32) {
    const STEPS: u16 = 30;
    for step in 1..=STEPS {
        player.set_volume(from + (to - from) * step as f32 / STEPS as f32);
        thread::sleep(Duration::from_millis(20));
    }
    // Let the device play what it was already given.
    thread::sleep(Duration::from_millis(100));
}

/// The piece, again and again, from `place`, which outlives the sound device.
struct Looped {
    samples: Arc<[i16]>,
    place: Arc<AtomicUsize>,
}

impl Iterator for Looped {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let at = self.place.load(Ordering::Relaxed);
        let sample = self.samples[at];
        self.place.store((at + 1) % self.samples.len(), Ordering::Relaxed);
        Some(sample as f32 / 32_768.0)
    }
}

impl Source for Looped {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(music::CHANNELS).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(music::SAMPLE_RATE).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_piece_starts_again_and_keeps_its_place() {
        let samples: Arc<[i16]> = Arc::from([0, 8_192, 16_384, -16_384]);
        let place = Arc::new(AtomicUsize::new(0));
        let source = || Looped { samples: samples.clone(), place: place.clone() };
        let first: Vec<f32> = source().take(6).collect();
        assert_eq!(first, [0.0, 0.25, 0.5, -0.5, 0.0, 0.25]);
        assert_eq!(source().next(), Some(0.5));
    }
}
