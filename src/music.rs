//! The background music: an original piece, written for this game as the note
//! lists below and turned into sound here. No recording, sample or existing
//! tune is used.
//!
//! The piece is slow and quiet, in F major: a held chord, a bass note, a few
//! broken-chord notes and a sparse melody. It lasts two minutes and loops. The
//! end of the last notes and of the echo is added to the beginning, so the loop
//! has no audible cut.

use std::f64::consts::TAU;

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;

/// 64 beats per minute.
const BEAT: usize = 45_000;
const BEATS_PER_BAR: usize = 4;
const BARS: usize = 32;
const FRAMES: usize = BARS * BEATS_PER_BAR * BEAT;

/// The loudest sample of the piece. The player lowers the volume further.
const PEAK: f32 = 0.8;

/// Notes are MIDI numbers: 60 is middle C, and 1 is a semitone.
struct Chord {
    bass: u8,
    notes: [u8; 4],
}

const F: Chord = Chord { bass: 41, notes: [57, 60, 64, 67] };
const AM: Chord = Chord { bass: 45, notes: [55, 60, 64, 67] };
const DM: Chord = Chord { bass: 38, notes: [53, 57, 60, 64] };
const BB: Chord = Chord { bass: 46, notes: [53, 57, 62, 65] };
const GM: Chord = Chord { bass: 43, notes: [53, 58, 62, 65] };
const C: Chord = Chord { bass: 36, notes: [52, 55, 60, 62] };
const C_E: Chord = Chord { bass: 40, notes: [55, 60, 62, 67] };
const C_SUS: Chord = Chord { bass: 36, notes: [53, 58, 60, 67] };

/// The melody of a bar: the beat where each note starts, and the note.
type Melody = &'static [(f32, u8)];

const PIECE: [(Chord, Melody); BARS] = [
    // The theme.
    (F, &[(0.0, 72), (1.5, 77), (2.0, 76)]),
    (AM, &[(0.0, 72), (2.0, 67)]),
    (DM, &[(0.0, 69), (1.0, 72), (2.0, 77)]),
    (BB, &[(0.0, 74)]),
    (F, &[(0.0, 72), (1.0, 69), (2.0, 72)]),
    (C_E, &[(0.0, 67), (2.0, 74)]),
    (BB, &[(0.0, 74), (1.5, 72), (2.0, 69)]),
    (C_SUS, &[(0.0, 67)]),
    // The theme again, a little higher, coming to rest.
    (F, &[(0.0, 72), (1.0, 77), (2.0, 79)]),
    (AM, &[(0.0, 76), (2.0, 72)]),
    (DM, &[(0.0, 77), (1.0, 76), (2.0, 72)]),
    (BB, &[(0.0, 74), (2.0, 69)]),
    (GM, &[(0.0, 70), (1.0, 74), (2.0, 77)]),
    (C_SUS, &[(0.0, 77), (2.0, 72)]),
    (F, &[(0.0, 69), (2.0, 72)]),
    (F, &[]),
    // The middle part.
    (DM, &[(0.0, 81), (2.0, 77)]),
    (BB, &[(0.0, 77), (2.0, 74)]),
    (F, &[(0.0, 76), (2.0, 72)]),
    (C, &[(0.0, 74), (2.0, 67)]),
    (DM, &[(0.0, 77), (1.5, 81)]),
    (GM, &[(0.0, 82), (2.0, 79)]),
    (BB, &[(0.0, 77), (1.0, 74), (2.0, 72)]),
    (C_SUS, &[(0.0, 72)]),
    // The theme, thinning out before the loop.
    (F, &[(0.0, 72), (1.5, 77), (2.0, 76)]),
    (AM, &[(0.0, 72)]),
    (DM, &[(0.0, 69), (1.0, 72), (2.0, 77)]),
    (BB, &[(0.0, 74)]),
    (GM, &[(0.0, 74), (2.0, 70)]),
    (C_SUS, &[(0.0, 72), (2.0, 67)]),
    (F, &[(0.0, 69)]),
    (C_SUS, &[]),
];

/// The beats and the chord notes of the broken chords, alternating by bar.
const BROKEN: [&[(f32, usize)]; 2] = [
    &[(0.5, 0), (1.0, 1), (2.5, 2), (3.0, 3), (3.5, 1)],
    &[(0.5, 1), (1.5, 2), (3.0, 0), (3.5, 2)],
];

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

/// Add a pure tone to the piece. `pan` goes from 0 (left) to 1 (right). What
/// goes past the end continues at the beginning.
fn add_tone(out: &mut [[f32; 2]], start: usize, freq: f64, level: f32, pan: f32, shape: &Shape) {
    let rate = SAMPLE_RATE as f32;
    let length = ((shape.hold + shape.release) * rate) as usize;
    let (left, right) = ((1.0 - pan).sqrt() * level, pan.sqrt() * level);
    let fade = (-1.0 / (shape.decay * rate)).exp();
    let (turn_sin, turn_cos) = (TAU * freq / SAMPLE_RATE as f64).sin_cos();
    let (mut sin, mut cos) = (0.0f64, 1.0f64);
    let mut strength = 1.0f32;
    let mut at = start % out.len();
    for i in 0..length {
        let t = i as f32 / rate;
        let edge = smooth(t / shape.attack) * smooth((shape.hold + shape.release - t) / shape.release);
        let value = sin as f32 * edge * strength;
        out[at][0] += value * left;
        out[at][1] += value * right;
        (sin, cos) = (sin * turn_cos + cos * turn_sin, cos * turn_cos - sin * turn_sin);
        strength *= fade;
        at += 1;
        if at == out.len() {
            at = 0;
        }
    }
}

/// A soft bell, for the melody and the broken chords.
fn add_bell(out: &mut [[f32; 2]], start: usize, note: u8, level: f32, pan: f32) {
    for (harmonic, share, decay) in [(1.0, 1.0, 1.5), (2.0, 0.22, 0.7), (4.0, 0.05, 0.25)] {
        let shape = Shape { attack: 0.012, hold: 3.5, release: 1.5, decay };
        add_tone(out, start, frequency(note) * harmonic, level * share, pan, &shape);
    }
}

fn add_held_chord(out: &mut [[f32; 2]], start: usize, chord: &Chord, bar: f32) {
    let shape = Shape { attack: 1.4, hold: bar, release: 2.2, decay: 12.0 };
    for (i, &note) in chord.notes.iter().enumerate() {
        // Two copies very slightly out of tune, one on each side, sound wider.
        for (detune, pan) in [(0.9988, 0.2), (1.0012, 0.8)] {
            for (harmonic, share) in [(1.0, 1.0), (2.0, 0.2), (3.0, 0.07)] {
                let level = 0.05 * share * if i == 3 { 0.7 } else { 1.0 };
                add_tone(out, start, frequency(note) * harmonic * detune, level, pan, &shape);
            }
        }
    }
}

fn add_bass(out: &mut [[f32; 2]], start: usize, note: u8, bar: f32) {
    let shape = Shape { attack: 0.09, hold: bar - 0.3, release: 0.7, decay: 2.5 };
    // The harmonics let small speakers suggest the low note.
    for (harmonic, share) in [(1.0, 1.0), (2.0, 0.35), (3.0, 0.1)] {
        add_tone(out, start, frequency(note) * harmonic, 0.2 * share, 0.5, &shape);
    }
}

/// The echo of a large room, alone. It goes through the piece twice and keeps
/// the second pass, so that the beginning holds the echo of the end.
fn echo(dry: &[[f32; 2]]) -> Vec<[f32; 2]> {
    const LENGTHS: [usize; 4] = [2_203, 2_713, 3_253, 3_719];
    const SUSTAIN: f32 = 0.86;
    const DARKNESS: f32 = 0.55;
    let mut lines = LENGTHS.map(|length| vec![0.0f32; length]);
    let mut spots = [0usize; 4];
    let mut dull = [0.0f32; 4];
    let mut wet = vec![[0.0f32; 2]; dry.len()];
    for _pass in 0..2 {
        for (input, output) in dry.iter().zip(wet.iter_mut()) {
            for i in 0..4 {
                dull[i] += (lines[i][spots[i]] - dull[i]) * (1.0 - DARKNESS);
            }
            let half = dull.iter().sum::<f32>() * 0.5;
            for i in 0..4 {
                lines[i][spots[i]] = input[i % 2] + (dull[i] - half) * SUSTAIN;
                spots[i] = (spots[i] + 1) % LENGTHS[i];
            }
            *output = [dull[0] + dull[2], dull[1] + dull[3]];
        }
    }
    wet
}

/// The whole piece, ready to loop: left and right samples in turn.
pub fn render() -> Vec<i16> {
    let bar = (BEATS_PER_BAR * BEAT) as f32 / SAMPLE_RATE as f32;
    let mut dry = vec![[0.0f32; 2]; FRAMES];
    for (index, (chord, melody)) in PIECE.iter().enumerate() {
        let start = index * BEATS_PER_BAR * BEAT;
        let at = |beat: f32| start + (beat * BEAT as f32) as usize;
        add_held_chord(&mut dry, start, chord, bar);
        add_bass(&mut dry, start, chord.bass, bar);
        for &(beat, note) in BROKEN[index % 2] {
            let pan = if note % 2 == 0 { 0.3 } else { 0.7 };
            add_bell(&mut dry, at(beat), chord.notes[note] + 12, 0.045, pan);
        }
        for &(beat, note) in *melody {
            let level = if beat == 0.0 { 0.15 } else { 0.12 };
            add_bell(&mut dry, at(beat), note, level, 0.5);
        }
    }
    let wet = echo(&dry);
    let mixed: Vec<f32> = dry
        .iter()
        .zip(&wet)
        .flat_map(|(dry, wet)| [dry[0] + wet[0] * 0.28, dry[1] + wet[1] * 0.28])
        .collect();
    let peak = mixed.iter().fold(f32::MIN_POSITIVE, |peak, sample| peak.max(sample.abs()));
    let gain = PEAK / peak * i16::MAX as f32;
    mixed.iter().map(|sample| (sample * gain).round() as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_melody_fits_the_chords() {
        const F_MAJOR: [u8; 7] = [5, 7, 9, 10, 0, 2, 4];
        for (chord, melody) in &PIECE {
            for &(beat, note) in *melody {
                assert!(F_MAJOR.contains(&(note % 12)));
                if beat == 0.0 {
                    let same = |other: &u8| other % 12 == note % 12;
                    assert!(same(&chord.bass) || chord.notes.iter().any(same), "note {note}");
                }
            }
        }
    }

    #[test]
    fn the_piece_is_two_minutes_never_silent_and_loops_without_a_jump() {
        let piece = render();
        assert_eq!(piece.len(), 120 * SAMPLE_RATE as usize * CHANNELS as usize);
        let peak = piece.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((peak as f32 / i16::MAX as f32 - PEAK).abs() < 0.001);
        for second in piece.chunks(SAMPLE_RATE as usize * CHANNELS as usize) {
            assert!(second.iter().any(|s| s.unsigned_abs() > 1_000));
        }
        // From the last sample to the first is no bigger a step than elsewhere.
        for side in 0..2 {
            let step = |a: i16, b: i16| (a as i32 - b as i32).abs();
            let samples: Vec<i16> = piece.iter().skip(side).step_by(2).copied().collect();
            let largest = samples.windows(2).map(|w| step(w[0], w[1])).max().unwrap();
            assert!(step(samples[samples.len() - 1], samples[0]) <= largest);
        }
    }
}
