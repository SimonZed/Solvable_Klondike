//! The background music. The pieces of `tunes.rs` are turned into sound here:
//! no recording, sample or existing tune is used.
//!
//! Each piece has a held chord, a bass note, broken chords and a sparse melody.
//! It lasts about two minutes and loops. The end of the last notes and of the
//! echo is added to the beginning, so the loop has no audible cut.

use std::f64::consts::TAU;
use std::thread;

use crate::tunes::{Bell, Chord, Melody, Pad, Tune};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;

/// No note, with its release, lasts longer than this many seconds after the
/// start of the next bar.
const LONGEST_NOTE: usize = 6;

/// How a note starts and ends, in seconds.
struct Shape {
    attack: f32,
    /// From the start of the note to the start of its release.
    hold: f32,
    release: f32,
    /// The time in which the note loses about two thirds of its strength.
    decay: f32,
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn frequency(note: u8) -> f64 {
    440.0 * 2f64.powf((note as f64 - 69.0) / 12.0)
}

/// Add a pure tone. `pan` goes from 0 (left) to 1 (right).
fn add_tone(out: &mut [[f32; 2]], start: usize, freq: f64, level: f32, pan: f32, shape: &Shape) {
    let rate = SAMPLE_RATE as f32;
    // A note that dies away early is not computed to its end.
    let end = (shape.hold + shape.release).min(shape.decay * 12.0);
    let length = (end * rate) as usize;
    let (left, right) = ((1.0 - pan).sqrt() * level, pan.sqrt() * level);
    let fade = (-1.0 / (shape.decay * rate)).exp();
    let (turn_sin, turn_cos) = (TAU * freq / SAMPLE_RATE as f64).sin_cos();
    let (mut sin, mut cos) = (0.0f64, 1.0f64);
    let mut strength = 1.0f32;
    for (i, slot) in out[start..start + length].iter_mut().enumerate() {
        let t = i as f32 / rate;
        let edge = if t < shape.attack || t > shape.hold {
            smooth(t / shape.attack) * smooth((shape.hold + shape.release - t) / shape.release)
        } else {
            1.0
        };
        let value = sin as f32 * edge * strength;
        slot[0] += value * left;
        slot[1] += value * right;
        (sin, cos) = (sin * turn_cos + cos * turn_sin, cos * turn_cos - sin * turn_sin);
        strength *= fade;
    }
}

/// A soft bell, for the melody and the broken chords.
fn add_bell(out: &mut [[f32; 2]], start: usize, note: u8, level: f32, pan: f32, bell: &Bell) {
    for &(harmonic, share, decay) in bell.partials {
        let shape = Shape { attack: bell.attack, hold: 3.5, release: 1.5, decay };
        add_tone(out, start, frequency(note) * harmonic, level * share, pan, &shape);
    }
}

fn add_held_chord(out: &mut [[f32; 2]], start: usize, chord: &Chord, bar: f32, pad: &Pad) {
    let shape = Shape { attack: pad.attack, hold: bar, release: pad.release, decay: 12.0 };
    for (i, &note) in chord.notes.iter().enumerate() {
        // Two copies very slightly out of tune, one on each side, sound wider.
        for (detune, pan) in [(0.9988, 0.2), (1.0012, 0.8)] {
            for (harmonic, share) in [(1.0, 1.0), (2.0, 0.2), (3.0, 0.07)] {
                let level = pad.level * share * if i == 3 { 0.7 } else { 1.0 };
                add_tone(out, start, frequency(note) * harmonic * detune, level, pan, &shape);
            }
        }
    }
}

fn add_bass(out: &mut [[f32; 2]], start: usize, note: u8, level: f32, length: f32) {
    let shape = Shape { attack: 0.09, hold: length - 0.3, release: 0.7, decay: 2.5 };
    // The harmonics let small speakers suggest the low note.
    for (harmonic, share) in [(1.0, 1.0), (2.0, 0.35), (3.0, 0.1)] {
        add_tone(out, start, frequency(note) * harmonic, level * share, 0.5, &shape);
    }
}

/// The echo of a large room, alone. It hears the last seconds of the piece
/// before the start, so that the beginning holds the echo of the end.
fn echo(dry: &[[f32; 2]]) -> Vec<[f32; 2]> {
    const LENGTHS: [usize; 4] = [2_203, 2_713, 3_253, 3_719];
    const SUSTAIN: f32 = 0.86;
    const DARKNESS: f32 = 0.55;
    let mut lines = LENGTHS.map(|length| vec![0.0f32; length]);
    let mut spots = [0usize; 4];
    let mut dull = [0.0f32; 4];
    let mut step = |input: &[f32; 2]| {
        for i in 0..4 {
            dull[i] += (lines[i][spots[i]] - dull[i]) * (1.0 - DARKNESS);
        }
        let half = dull.iter().sum::<f32>() * 0.5;
        for i in 0..4 {
            lines[i][spots[i]] = input[i % 2] + (dull[i] - half) * SUSTAIN;
            spots[i] += 1;
            if spots[i] == LENGTHS[i] {
                spots[i] = 0;
            }
        }
        [dull[0] + dull[2], dull[1] + dull[3]]
    };
    let before = dry.len().saturating_sub(8 * SAMPLE_RATE as usize);
    for input in &dry[before..] {
        step(input);
    }
    dry.iter().map(step).collect()
}

/// The notes of some bars, without the echo. The sound starts at the first of
/// these bars and goes on after the last one, until the notes have died away.
fn play_bars(tune: &Tune, first: usize, bars: &[&(Chord, Melody)]) -> Vec<[f32; 2]> {
    let bar = tune.beats_per_bar * tune.beat;
    let seconds = |samples: usize| samples as f32 / SAMPLE_RATE as f32;
    let mut out = vec![[0.0f32; 2]; bars.len() * bar + LONGEST_NOTE * SAMPLE_RATE as usize];
    for (index, (chord, melody)) in bars.iter().enumerate() {
        let start = index * bar;
        let at = |beat: f32| start + (beat * tune.beat as f32) as usize;
        add_held_chord(&mut out, start, chord, seconds(bar), &tune.pad);
        for (i, &beat) in tune.bass_beats.iter().enumerate() {
            let end = tune.bass_beats.get(i + 1).map_or(start + bar, |&next| at(next));
            add_bass(&mut out, at(beat), chord.bass, tune.bass_level, seconds(end - at(beat)));
        }
        for &(beat, note) in tune.broken[(first + index) % 2] {
            let pan = if note % 2 == 0 { 0.3 } else { 0.7 };
            let note = chord.notes[note] + 12;
            add_bell(&mut out, at(beat), note, tune.broken_level, pan, &tune.bell);
        }
        for &(beat, note) in *melody {
            let level = tune.melody_level * if beat == 0.0 { 1.0 } else { 0.8 };
            add_bell(&mut out, at(beat), note, level, 0.5, &tune.bell);
        }
    }
    out
}

/// The whole piece, ready to loop: left and right samples in turn. The work is
/// shared between a few threads, because the player waits for it.
pub fn render(tune: &Tune) -> Vec<i16> {
    let bar = tune.beats_per_bar * tune.beat;
    let bars: Vec<_> = tune.sections.iter().copied().flatten().collect();
    let length = bars.len() * bar;
    let mut dry = vec![[0.0f32; 2]; length];
    let share = bars.len().div_ceil(4);
    thread::scope(|scope| {
        let parts: Vec<_> = bars
            .chunks(share)
            .enumerate()
            .map(|(i, part)| (i * share, scope.spawn(move || play_bars(tune, i * share, part))))
            .collect();
        for (first, part) in parts {
            let start = first * bar;
            for (i, [left, right]) in part.join().unwrap().into_iter().enumerate() {
                // What goes past the end continues at the beginning.
                let at = (start + i) % length;
                dry[at][0] += left;
                dry[at][1] += right;
            }
        }
    });
    let wet = echo(&dry);
    let mixed: Vec<f32> = dry
        .iter()
        .zip(&wet)
        .flat_map(|(dry, wet)| [dry[0] + wet[0] * tune.echo, dry[1] + wet[1] * tune.echo])
        .collect();
    let peak = mixed.iter().fold(f32::MIN_POSITIVE, |peak, sample| peak.max(sample.abs()));
    let gain = tune.peak / peak * i16::MAX as f32;
    mixed.iter().map(|sample| (sample * gain).round() as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tunes::TUNES;

    #[test]
    fn the_pieces_are_long_never_silent_and_loop_without_a_jump() {
        for tune in &TUNES {
            let piece = render(tune);
            let name = tune.name;
            let second = SAMPLE_RATE as usize * CHANNELS as usize;
            assert!((90 * second..=125 * second).contains(&piece.len()), "{name}");
            let peak = piece.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!((peak as f32 / i16::MAX as f32 - tune.peak).abs() < 0.001, "{name}");
            for part in piece.chunks(second) {
                assert!(part.iter().any(|s| s.unsigned_abs() > 1_000), "{name}");
            }
            // From the last sample to the first is no bigger a step than elsewhere.
            for side in 0..2 {
                let step = |a: i16, b: i16| (a as i32 - b as i32).abs();
                let samples: Vec<i16> = piece.iter().skip(side).step_by(2).copied().collect();
                let largest = samples.windows(2).map(|w| step(w[0], w[1])).max().unwrap();
                assert!(step(samples[samples.len() - 1], samples[0]) <= largest, "{name}");
            }
        }
    }
}
