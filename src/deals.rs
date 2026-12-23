//! Reproducible deal generation.
//!
//! Numbered deals use a deterministic shuffle (SplitMix64): the same number
//! always produces the same deal. Every deal is then checked by the solver
//! before it is offered.

use serde::{Deserialize, Serialize};

use crate::cards::full_deck;
use crate::state::{normalize_draw, State};

pub const DEAL_MIN: u64 = 1;
pub const DEAL_MAX: u64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DealSource {
    Pool,
    Number,
    Random,
    Import,
}

impl DealSource {
    pub fn label(&self) -> &'static str {
        match self {
            DealSource::Pool => "Solvable",
            DealSource::Number => "Numbered",
            DealSource::Random => "Random",
            DealSource::Import => "Imported",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Deal {
    pub source: DealSource,
    pub number: Option<u64>,
    pub seed: u64,
    pub draw: u8,
}

impl Deal {
    pub fn numbered(number: u64, draw: u8) -> Result<Self, String> {
        if !(DEAL_MIN..=DEAL_MAX).contains(&number) {
            return Err(format!(
                "The deal number must be between {} and {}.",
                DEAL_MIN, DEAL_MAX
            ));
        }
        Ok(Self {
            source: DealSource::Number,
            number: Some(number),
            seed: seed_from_number(number),
            draw: normalize_draw(draw),
        })
    }

    pub fn random(seed: u64, draw: u8) -> Self {
        Self {
            source: DealSource::Random,
            number: None,
            seed,
            draw: normalize_draw(draw),
        }
    }

    pub fn pool(seed: u64, draw: u8) -> Self {
        Self {
            source: DealSource::Pool,
            number: None,
            seed,
            draw: normalize_draw(draw),
        }
    }

    pub fn initial_state(&self) -> Result<State, String> {
        let deck = shuffle_for_seed(self.seed);
        State::from_deal(&deck, self.draw)
    }

    pub fn label(&self, pool_id: Option<u64>) -> String {
        match self.source {
            DealSource::Number => format!("Deal #{}", self.number.unwrap_or(self.seed)),
            DealSource::Pool => match pool_id {
                Some(id) => format!("Solvable deal #{}", id),
                None => format!("Solvable deal (seed {})", self.seed),
            },
            DealSource::Random => format!("Random deal (seed {})", self.seed),
            DealSource::Import => "Imported position".to_string(),
        }
    }

    pub fn source_label(&self) -> &'static str {
        self.source.label()
    }
}

/// Deterministic shuffle: Fisher-Yates with a SplitMix64 generator.
pub fn shuffle_for_seed(seed: u64) -> Vec<u8> {
    let mut deck = full_deck();
    let mut rng = SplitMix64::new(seed ^ 0x9E37_79B9_7F4A_7C15);
    for i in (1..deck.len()).rev() {
        let j = (rng.next_u64() % (i as u64 + 1)) as usize;
        deck.swap(i, j);
    }
    deck
}

pub fn seed_from_number(number: u64) -> u64 {
    number
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .rotate_left(17)
        ^ 0xD1B5_4A32_D192_ED03
}

/// Stable generator, independent of the version of any `rand` crate.
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_range(&mut self, max_exclusive: u64) -> u64 {
        if max_exclusive == 0 {
            0
        } else {
            self.next_u64() % max_exclusive
        }
    }
}

/// A fresh random seed for a new deal.
pub fn new_random_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678);
    let mut rng = SplitMix64::new(now ^ ((std::process::id() as u64) << 32));
    rng.next_u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_number_same_deal() {
        let a = Deal::numbered(1234, 1).unwrap().initial_state().unwrap();
        let b = Deal::numbered(1234, 1).unwrap().initial_state().unwrap();
        assert_eq!(a, b);
        let c = Deal::numbered(1235, 1).unwrap().initial_state().unwrap();
        assert_ne!(a, c);
    }

    #[test]
    fn deck_is_a_permutation() {
        let deck = shuffle_for_seed(99);
        let mut sorted = deck.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..52).collect::<Vec<_>>());
    }
}
