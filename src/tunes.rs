//! The scores of the background music: five original pieces written for this
//! game. `music.rs` turns them into sound.
//!
//! Notes are MIDI numbers: 60 is middle C, and 1 is a semitone. Times are in
//! beats from the start of the bar.

/// A held chord and the bass note under it.
pub struct Chord {
    pub bass: u8,
    pub notes: [u8; 4],
}

const fn chord(bass: u8, notes: [u8; 4]) -> Chord {
    Chord { bass, notes }
}

/// The melody of a bar: when each note starts, and the note.
pub type Melody = &'static [(f32, u8)];
pub type Section = &'static [(Chord, Melody)];

/// The sound of the notes that are struck.
pub struct Bell {
    pub attack: f32,
    /// Pitch relative to the note, strength, and the time in seconds in which
    /// it loses about two thirds of that strength.
    pub partials: &'static [(f64, f32, f32)],
}

/// The sound of the held chords.
pub struct Pad {
    pub level: f32,
    pub attack: f32,
    pub release: f32,
}

pub struct Tune {
    /// The name shown in the Settings dialog.
    pub name: &'static str,
    /// The length of a beat, in samples.
    pub beat: usize,
    pub beats_per_bar: usize,
    pub sections: &'static [Section],
    /// The broken chords, alternating by bar: when, and which note of the chord.
    /// They sound an octave above the held chord.
    pub broken: [&'static [(f32, usize)]; 2],
    pub broken_level: f32,
    pub melody_level: f32,
    pub bell: Bell,
    pub pad: Pad,
    /// When the bass note is played.
    pub bass_beats: &'static [f32],
    pub bass_level: f32,
    pub echo: f32,
    /// The loudest sample, chosen so that all the pieces sound about as loud.
    pub peak: f32,
}

pub static TUNES: [Tune; 5] =
    [QUIET_EVENING, SLOW_WALTZ, RAINY_WINDOW, STARRY_SKY, SUNDAY_MORNING];

/// Slow, in F major.
const QUIET_EVENING: Tune = {
    const F: Chord = chord(41, [57, 60, 64, 67]);
    const AM: Chord = chord(45, [55, 60, 64, 67]);
    const DM: Chord = chord(38, [53, 57, 60, 64]);
    const BB: Chord = chord(46, [53, 57, 62, 65]);
    const GM: Chord = chord(43, [53, 58, 62, 65]);
    const C: Chord = chord(36, [52, 55, 60, 62]);
    const C_E: Chord = chord(40, [55, 60, 62, 67]);
    const C_SUS: Chord = chord(36, [53, 58, 60, 67]);
    const THEME: Section = &[
        (F, &[(0.0, 72), (1.5, 77), (2.0, 76)]),
        (AM, &[(0.0, 72), (2.0, 67)]),
        (DM, &[(0.0, 69), (1.0, 72), (2.0, 77)]),
        (BB, &[(0.0, 74)]),
        (F, &[(0.0, 72), (1.0, 69), (2.0, 72)]),
        (C_E, &[(0.0, 67), (2.0, 74)]),
        (BB, &[(0.0, 74), (1.5, 72), (2.0, 69)]),
        (C_SUS, &[(0.0, 67)]),
    ];
    // The theme again, a little higher, coming to rest.
    const ANSWER: Section = &[
        (F, &[(0.0, 72), (1.0, 77), (2.0, 79)]),
        (AM, &[(0.0, 76), (2.0, 72)]),
        (DM, &[(0.0, 77), (1.0, 76), (2.0, 72)]),
        (BB, &[(0.0, 74), (2.0, 69)]),
        (GM, &[(0.0, 70), (1.0, 74), (2.0, 77)]),
        (C_SUS, &[(0.0, 77), (2.0, 72)]),
        (F, &[(0.0, 69), (2.0, 72)]),
        (F, &[]),
    ];
    const MIDDLE: Section = &[
        (DM, &[(0.0, 81), (2.0, 77)]),
        (BB, &[(0.0, 77), (2.0, 74)]),
        (F, &[(0.0, 76), (2.0, 72)]),
        (C, &[(0.0, 74), (2.0, 67)]),
        (DM, &[(0.0, 77), (1.5, 81)]),
        (GM, &[(0.0, 82), (2.0, 79)]),
        (BB, &[(0.0, 77), (1.0, 74), (2.0, 72)]),
        (C_SUS, &[(0.0, 72)]),
    ];
    // The theme, thinning out before the loop.
    const END: Section = &[
        (F, &[(0.0, 72), (1.5, 77), (2.0, 76)]),
        (AM, &[(0.0, 72)]),
        (DM, &[(0.0, 69), (1.0, 72), (2.0, 77)]),
        (BB, &[(0.0, 74)]),
        (GM, &[(0.0, 74), (2.0, 70)]),
        (C_SUS, &[(0.0, 72), (2.0, 67)]),
        (F, &[(0.0, 69)]),
        (C_SUS, &[]),
    ];
    Tune {
        name: "Quiet evening",
        beat: 45_000,
        beats_per_bar: 4,
        sections: &[THEME, ANSWER, MIDDLE, END],
        broken: [
            &[(0.5, 0), (1.0, 1), (2.5, 2), (3.0, 3), (3.5, 1)],
            &[(0.5, 1), (1.5, 2), (3.0, 0), (3.5, 2)],
        ],
        broken_level: 0.045,
        melody_level: 0.15,
        bell: Bell {
            attack: 0.012,
            partials: &[(1.0, 1.0, 1.5), (2.0, 0.22, 0.7), (4.0, 0.05, 0.25)],
        },
        pad: Pad { level: 0.05, attack: 1.4, release: 2.2 },
        bass_beats: &[0.0],
        bass_level: 0.2,
        echo: 0.28,
        peak: 0.8,
    }
};

/// A music box in three-four time, in G major.
const SLOW_WALTZ: Tune = {
    const G: Chord = chord(43, [55, 59, 62, 66]);
    const AM: Chord = chord(45, [52, 57, 60, 67]);
    const BM: Chord = chord(47, [54, 57, 62, 66]);
    const C: Chord = chord(36, [52, 55, 60, 67]);
    const D: Chord = chord(38, [54, 57, 60, 62]);
    const EM: Chord = chord(40, [55, 59, 62, 64]);
    const THEME: Section = &[
        (G, &[(0.0, 74)]),
        (BM, &[(0.0, 71), (2.0, 74)]),
        (C, &[(0.0, 76), (2.0, 74)]),
        (G, &[(0.0, 71)]),
        (AM, &[(0.0, 72), (1.0, 76), (2.0, 74)]),
        (D, &[(0.0, 72), (2.0, 69)]),
        (G, &[(0.0, 71), (2.0, 67)]),
        (D, &[(0.0, 69)]),
        (G, &[(0.0, 74), (2.0, 79)]),
        (BM, &[(0.0, 78), (2.0, 74)]),
        (C, &[(0.0, 76), (1.0, 79)]),
        (EM, &[(0.0, 76), (2.0, 71)]),
        (AM, &[(0.0, 72), (2.0, 76)]),
        (D, &[(0.0, 74), (2.0, 72)]),
        (G, &[(0.0, 71)]),
        (G, &[]),
    ];
    const MIDDLE: Section = &[
        (EM, &[(0.0, 79), (2.0, 78)]),
        (BM, &[(0.0, 78), (2.0, 74)]),
        (C, &[(0.0, 76), (2.0, 79)]),
        (G, &[(0.0, 74)]),
        (AM, &[(0.0, 76), (1.0, 72)]),
        (EM, &[(0.0, 71), (2.0, 76)]),
        (D, &[(0.0, 74), (1.0, 78), (2.0, 81)]),
        (D, &[(0.0, 78)]),
        (EM, &[(0.0, 83), (2.0, 79)]),
        (BM, &[(0.0, 78), (2.0, 83)]),
        (C, &[(0.0, 79), (2.0, 76)]),
        (G, &[(0.0, 74), (2.0, 71)]),
        (AM, &[(0.0, 72), (2.0, 69)]),
        (D, &[(0.0, 74), (2.0, 78)]),
        (G, &[(0.0, 79)]),
        (D, &[(0.0, 69)]),
    ];
    Tune {
        name: "Slow waltz",
        beat: 32_000,
        beats_per_bar: 3,
        sections: &[THEME, MIDDLE, THEME],
        broken: [&[(1.0, 1), (1.0, 2), (2.0, 3)], &[(1.0, 2), (2.0, 1), (2.0, 3)]],
        broken_level: 0.045,
        melody_level: 0.16,
        bell: Bell {
            attack: 0.006,
            partials: &[(1.0, 1.0, 1.1), (3.0, 0.14, 0.4), (5.4, 0.035, 0.12)],
        },
        pad: Pad { level: 0.03, attack: 0.7, release: 1.0 },
        bass_beats: &[0.0],
        bass_level: 0.15,
        echo: 0.24,
        peak: 0.8,
    }
};

/// A steady flow of soft piano notes, in A minor.
const RAINY_WINDOW: Tune = {
    const AM: Chord = chord(45, [52, 57, 60, 67]);
    const C: Chord = chord(36, [55, 60, 64, 67]);
    const DM: Chord = chord(38, [53, 57, 60, 65]);
    const EM: Chord = chord(40, [55, 59, 62, 64]);
    const F: Chord = chord(41, [53, 57, 60, 64]);
    const G: Chord = chord(43, [55, 59, 62, 69]);
    const THEME: Section = &[
        (AM, &[(0.0, 76)]),
        (F, &[(0.0, 72), (2.0, 69)]),
        (C, &[(0.0, 67), (2.0, 72)]),
        (G, &[(0.0, 74), (2.0, 71)]),
        (AM, &[(0.0, 72), (3.0, 76)]),
        (F, &[(0.0, 77), (2.0, 76)]),
        (DM, &[(0.0, 74), (2.0, 69)]),
        (EM, &[(0.0, 71)]),
    ];
    const ANSWER: Section = &[
        (AM, &[(0.0, 81), (2.0, 76)]),
        (F, &[(0.0, 77), (2.0, 72)]),
        (C, &[(0.0, 76)]),
        (G, &[(0.0, 74), (2.0, 79)]),
        (AM, &[(0.0, 76), (2.0, 72)]),
        (F, &[(0.0, 69), (2.0, 72)]),
        (DM, &[(0.0, 77), (2.0, 74)]),
        (EM, &[(0.0, 76)]),
    ];
    const MIDDLE: Section = &[
        (F, &[(0.0, 81), (2.0, 79)]),
        (G, &[(0.0, 79), (2.0, 74)]),
        (AM, &[(0.0, 76), (2.0, 81)]),
        (C, &[(0.0, 79), (2.0, 76)]),
        (DM, &[(0.0, 77), (1.0, 76), (2.0, 74)]),
        (AM, &[(0.0, 72), (2.0, 69)]),
        (F, &[(0.0, 69), (2.0, 72)]),
        (EM, &[(0.0, 71), (2.0, 67)]),
    ];
    Tune {
        name: "Rainy window",
        beat: 40_000,
        beats_per_bar: 4,
        sections: &[THEME, ANSWER, MIDDLE, THEME],
        broken: [
            &[(0.0, 0), (0.5, 1), (1.0, 2), (1.5, 3), (2.0, 2), (2.5, 1), (3.0, 2), (3.5, 1)],
            &[(0.0, 0), (0.5, 2), (1.0, 1), (1.5, 3), (2.0, 1), (2.5, 2), (3.0, 3), (3.5, 2)],
        ],
        broken_level: 0.06,
        melody_level: 0.15,
        bell: Bell {
            attack: 0.008,
            partials: &[
                (1.0, 1.0, 1.2),
                (2.0, 0.38, 0.8),
                (3.0, 0.15, 0.5),
                (4.0, 0.08, 0.35),
                (5.0, 0.03, 0.2),
            ],
        },
        pad: Pad { level: 0.022, attack: 1.2, release: 1.6 },
        bass_beats: &[0.0],
        bass_level: 0.16,
        echo: 0.24,
        peak: 0.8,
    }
};

/// Very slow, mostly long chords and a few high notes, in D major.
const STARRY_SKY: Tune = {
    const D: Chord = chord(38, [57, 62, 64, 66]);
    const EM: Chord = chord(40, [55, 59, 62, 66]);
    const FSM: Chord = chord(42, [52, 57, 61, 64]);
    const G: Chord = chord(43, [55, 59, 62, 66]);
    const A: Chord = chord(45, [52, 57, 59, 64]);
    const BM: Chord = chord(47, [54, 57, 62, 64]);
    const FIRST: Section = &[
        (D, &[(0.0, 81), (2.5, 78)]),
        (G, &[(0.0, 83)]),
        (D, &[(0.0, 86), (3.0, 81)]),
        (A, &[(0.0, 88)]),
        (BM, &[(0.0, 86), (2.0, 78)]),
        (G, &[(0.0, 79), (2.0, 83)]),
        (EM, &[(0.0, 78)]),
        (A, &[(0.0, 76)]),
    ];
    const SECOND: Section = &[
        (G, &[(0.0, 86), (2.0, 83)]),
        (D, &[(0.0, 81)]),
        (FSM, &[(0.0, 85), (3.0, 81)]),
        (BM, &[(0.0, 78)]),
        (G, &[(0.0, 83), (2.0, 86)]),
        (EM, &[(0.0, 88)]),
        (A, &[(0.0, 83), (2.0, 85)]),
        (A, &[(0.0, 81)]),
    ];
    const LAST: Section = &[
        (D, &[(0.0, 78)]),
        (G, &[(0.0, 74), (2.0, 79)]),
        (D, &[(0.0, 81)]),
        (A, &[]),
        (BM, &[(0.0, 83)]),
        (G, &[(0.0, 86)]),
        (EM, &[(0.0, 83), (2.0, 78)]),
        (A, &[(0.0, 76)]),
    ];
    Tune {
        name: "Starry sky",
        beat: 57_600,
        beats_per_bar: 4,
        sections: &[FIRST, SECOND, LAST],
        broken: [&[(1.0, 3), (2.5, 1)], &[(1.5, 2), (3.0, 0)]],
        broken_level: 0.03,
        melody_level: 0.08,
        bell: Bell {
            attack: 0.04,
            partials: &[(1.0, 1.0, 2.0), (2.0, 0.1, 1.2), (3.0, 0.04, 0.5)],
        },
        pad: Pad { level: 0.06, attack: 2.2, release: 3.2 },
        bass_beats: &[0.0],
        bass_level: 0.13,
        echo: 0.4,
        peak: 0.8,
    }
};

/// Light and a little faster, with the short notes of a marimba, in C major.
const SUNDAY_MORNING: Tune = {
    const AM: Chord = chord(45, [55, 60, 64, 67]);
    const C: Chord = chord(36, [52, 55, 59, 64]);
    const DM: Chord = chord(38, [53, 57, 60, 64]);
    const EM: Chord = chord(40, [50, 55, 59, 62]);
    const F: Chord = chord(41, [53, 57, 60, 64]);
    const G: Chord = chord(43, [53, 57, 59, 62]);
    const THEME: Section = &[
        (C, &[(0.0, 76), (1.5, 79), (3.0, 76)]),
        (AM, &[(0.5, 72), (2.0, 69)]),
        (DM, &[(0.0, 74), (1.5, 77), (3.0, 74)]),
        (G, &[(0.5, 71), (2.0, 67)]),
        (C, &[(0.0, 76), (1.5, 74), (2.5, 79)]),
        (AM, &[(0.5, 81), (2.0, 79)]),
        (DM, &[(0.0, 77), (1.5, 76), (2.5, 74)]),
        (G, &[(0.0, 74)]),
    ];
    const ANSWER: Section = &[
        (C, &[(0.0, 79), (1.5, 76)]),
        (AM, &[(0.0, 76), (1.5, 72), (3.0, 69)]),
        (DM, &[(0.0, 69), (1.5, 72), (3.0, 77)]),
        (G, &[(0.5, 74), (2.0, 71)]),
        (C, &[(0.0, 76), (2.5, 74)]),
        (AM, &[(0.0, 72)]),
        (DM, &[(0.0, 74), (1.0, 77), (2.5, 76)]),
        (G, &[(0.0, 71), (2.0, 74)]),
    ];
    const MIDDLE: Section = &[
        (F, &[(0.0, 81), (1.5, 79), (3.0, 77)]),
        (EM, &[(0.0, 79), (2.0, 76)]),
        (DM, &[(0.0, 77), (1.5, 76), (3.0, 74)]),
        (C, &[(0.0, 72), (2.0, 76)]),
        (F, &[(0.0, 72), (1.5, 77), (2.5, 81)]),
        (EM, &[(0.0, 83), (2.0, 79)]),
        (DM, &[(0.0, 77), (2.5, 74)]),
        (G, &[(0.0, 79)]),
    ];
    Tune {
        name: "Sunday morning",
        beat: 32_000,
        beats_per_bar: 4,
        sections: &[THEME, ANSWER, MIDDLE, THEME, ANSWER],
        broken: [
            &[(0.5, 1), (1.5, 2), (2.0, 3), (3.0, 1), (3.5, 2)],
            &[(0.5, 2), (1.5, 3), (2.5, 1), (3.5, 3)],
        ],
        broken_level: 0.07,
        melody_level: 0.17,
        bell: Bell {
            attack: 0.006,
            partials: &[(1.0, 1.0, 0.55), (4.0, 0.1, 0.14), (10.0, 0.012, 0.05)],
        },
        pad: Pad { level: 0.03, attack: 0.8, release: 1.2 },
        bass_beats: &[0.0, 2.5],
        bass_level: 0.15,
        echo: 0.2,
        peak: 0.8,
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_melodies_fit_the_chords_and_the_scale() {
        const F: [u8; 7] = [5, 7, 9, 10, 0, 2, 4];
        const G: [u8; 7] = [7, 9, 11, 0, 2, 4, 6];
        const C: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
        const D: [u8; 7] = [2, 4, 6, 7, 9, 11, 1];
        for (tune, scale) in TUNES.iter().zip([F, G, C, D, C]) {
            let last = tune.beats_per_bar as f32;
            for (chord, melody) in tune.sections.iter().copied().flatten() {
                assert!(scale.contains(&(chord.bass % 12)), "{}", tune.name);
                assert!(chord.notes.iter().all(|note| scale.contains(&(note % 12))), "{}", tune.name);
                for &(beat, note) in *melody {
                    assert!(beat < last && scale.contains(&(note % 12)), "{} {note}", tune.name);
                    if beat == 0.0 {
                        let same = |other: &u8| other % 12 == note % 12;
                        let fits = same(&chord.bass) || chord.notes.iter().any(same);
                        assert!(fits, "{} {note}", tune.name);
                    }
                }
            }
        }
    }
}
