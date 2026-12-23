//! Difficulty scoring and levels 1-5.
//!
//! The score combines how much search the solver needed, how deeply Aces and
//! 2s are buried, and the length of the solution. Thresholds are calibrated
//! separately for draw-one and draw-three deals so that both variants offer a
//! full range from Beginner to Expert.

use serde::{Deserialize, Serialize};

use crate::moves::Move;
use crate::solver::buried_low_cards;
use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difficulty {
    pub score: u32,
    pub level: u8,
}

impl Difficulty {
    pub fn label(&self) -> &'static str {
        level_name(self.level)
    }
}

pub fn level_name(level: u8) -> &'static str {
    match level {
        1 => "Beginner",
        2 => "Intermediate",
        3 => "Skilled",
        4 => "Advanced",
        _ => "Expert",
    }
}

pub fn level_blurb(level: u8) -> &'static str {
    match level {
        1 => "Low cards are close to the top, relaxed pace.",
        2 => "A few buried cards, straightforward planning.",
        3 => "Real choices, but the board stays readable.",
        4 => "Deeply buried cards and long solutions.",
        _ => "Tough deal: low cards are buried deep.",
    }
}

/// Calibrated on a sample of 165 solver-verified deals.
fn thresholds(state: &State) -> [f32; 4] {
    if state.draw == 3 {
        [48.0, 53.0, 57.0, 61.0]
    } else {
        [33.0, 39.0, 43.0, 47.0]
    }
}

pub fn raw_score(state: &State, expanded: usize, solution_length: usize) -> f32 {
    let base = if state.draw == 3 { 12.0 } else { 0.0 };
    let effort = ((expanded.max(1) as f32).log10() * 8.0).min(28.0);
    let buried = (buried_low_cards(state) as f32 * 1.2).min(20.0);
    let length = ((solution_length as f32 - 70.0) / 15.0).clamp(0.0, 10.0);
    (base + effort + buried + length).min(100.0)
}

pub fn score(state: &State, expanded: usize, solution_length: usize) -> Difficulty {
    let raw = raw_score(state, expanded, solution_length);
    let limits = thresholds(state);
    let level = if raw < limits[0] {
        1
    } else if raw < limits[1] {
        2
    } else if raw < limits[2] {
        3
    } else if raw < limits[3] {
        4
    } else {
        5
    };
    Difficulty {
        score: raw.round().clamp(0.0, 100.0) as u32,
        level,
    }
}

pub fn score_solution(state: &State, expanded: usize, moves: &[Move]) -> Difficulty {
    score(state, expanded, moves.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deals::{shuffle_for_seed, Deal};
    use crate::state::DRAW_ONE;

    #[test]
    fn levels_are_ordered() {
        assert_eq!(level_name(1), "Beginner");
        assert_eq!(level_name(5), "Expert");
        let state = Deal::numbered(10, DRAW_ONE)
            .unwrap()
            .initial_state()
            .unwrap();
        let easy = score(&state, 100, 100);
        let hard = score(&state, 100_000, 300);
        assert!(hard.score >= easy.score);
    }

    #[test]
    fn a_known_deck_scores_in_range() {
        let state = crate::state::State::from_deal(&shuffle_for_seed(1), DRAW_ONE).unwrap();
        let d = score(&state, 500, 180);
        assert!((1..=5).contains(&d.level));
        assert!(d.score <= 100);
    }
}
