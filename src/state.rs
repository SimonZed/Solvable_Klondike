//! Immutable state of a Klondike game.
//!
//! Columns are stored bottom to top. `face_up[i]` is the number of visible
//! cards at the top of column `i`. The stock and waste piles are vectors whose
//! **last** element is the card on top. Foundations are four counters (0-13).

use serde::{Deserialize, Serialize};

use crate::cards::{card, rank, Card, ACE, KING};

pub const TABLEAU_COLUMNS: usize = 7;
pub const FOUNDATIONS: usize = 4;
pub const DRAW_ONE: u8 = 1;
pub const DRAW_THREE: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct State {
    pub columns: Vec<Vec<Card>>,
    pub face_up: Vec<u8>,
    pub stock: Vec<Card>,
    pub waste: Vec<Card>,
    pub foundations: [u8; FOUNDATIONS],
    pub draw: u8,
}

impl State {
    pub fn new_empty(draw: u8) -> Self {
        Self {
            columns: vec![Vec::new(); TABLEAU_COLUMNS],
            face_up: vec![0; TABLEAU_COLUMNS],
            stock: Vec::new(),
            waste: Vec::new(),
            foundations: [0; FOUNDATIONS],
            draw: normalize_draw(draw),
        }
    }

    /// Build the opening tableau from 52 shuffled cards.
    pub fn from_deal(deck: &[Card], draw: u8) -> Result<Self, String> {
        if deck.len() != 52 {
            return Err("A deal must contain exactly 52 cards.".into());
        }
        let mut seen = [false; 52];
        for &c in deck {
            if c >= 52 || seen[c as usize] {
                return Err("The deal contains an invalid or duplicate card.".into());
            }
            seen[c as usize] = true;
        }
        let mut columns: Vec<Vec<Card>> = vec![Vec::new(); TABLEAU_COLUMNS];
        let mut index = 0usize;
        for row in 0..TABLEAU_COLUMNS {
            for column in columns.iter_mut().take(row + 1) {
                column.push(deck[index]);
                index += 1;
            }
        }
        let stock = deck[index..].to_vec();
        let state = Self {
            columns,
            face_up: vec![1; TABLEAU_COLUMNS],
            stock,
            waste: Vec::new(),
            foundations: [0; FOUNDATIONS],
            draw: normalize_draw(draw),
        };
        state.validate()?;
        Ok(state)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.columns.len() != TABLEAU_COLUMNS || self.face_up.len() != TABLEAU_COLUMNS {
            return Err("The tableau must have seven columns.".into());
        }
        if self.draw != DRAW_ONE && self.draw != DRAW_THREE {
            return Err("The draw mode must be 1 or 3.".into());
        }
        let mut seen = [false; 52];
        let mut total = 0usize;
        for (index, column) in self.columns.iter().enumerate() {
            if column.len() > 52 {
                return Err("A column is too long.".into());
            }
            if self.face_up[index] as usize > column.len() {
                return Err("Too many face-up cards in a column.".into());
            }
            if !column.is_empty() && self.face_up[index] == 0 {
                return Err("The top card of a column must be face up.".into());
            }
            for &c in column {
                if c >= 52 || seen[c as usize] {
                    return Err("Invalid or duplicate card.".into());
                }
                seen[c as usize] = true;
                total += 1;
            }
        }
        for &c in self.stock.iter().chain(self.waste.iter()) {
            if c >= 52 || seen[c as usize] {
                return Err("Invalid or duplicate card.".into());
            }
            seen[c as usize] = true;
            total += 1;
        }
        for (suit, &count) in self.foundations.iter().enumerate() {
            if count > 13 {
                return Err("Invalid foundation.".into());
            }
            for r in 1..=count {
                let c = card(r, suit as u8);
                if seen[c as usize] {
                    return Err("A card is both on the tableau and in a foundation.".into());
                }
                seen[c as usize] = true;
                total += 1;
            }
        }
        if total > 52 {
            return Err("More than 52 cards in the position.".into());
        }
        Ok(())
    }

    pub fn total_cards(&self) -> usize {
        self.columns.iter().map(Vec::len).sum::<usize>()
            + self.stock.len()
            + self.waste.len()
            + self.foundations.iter().map(|&v| v as usize).sum::<usize>()
    }

    pub fn foundation_total(&self) -> u32 {
        self.foundations.iter().map(|&v| v as u32).sum()
    }

    pub fn is_won(&self) -> bool {
        self.foundations.iter().all(|&v| v == KING)
    }

    pub fn top(&self, column: usize) -> Option<Card> {
        self.columns.get(column).and_then(|c| c.last().copied())
    }

    pub fn waste_top(&self) -> Option<Card> {
        self.waste.last().copied()
    }

    pub fn stock_top(&self) -> Option<Card> {
        self.stock.last().copied()
    }

    pub fn foundation_top(&self, suit: u8) -> Option<Card> {
        let count = self.foundations[suit as usize];
        if count == 0 {
            None
        } else {
            Some(card(count, suit))
        }
    }

    pub fn is_face_up(&self, column: usize, index: usize) -> bool {
        let len = self.columns[column].len();
        index + (self.face_up[column] as usize) >= len
    }

    pub fn face_down_count(&self, column: usize) -> usize {
        self.columns[column].len() - self.face_up[column] as usize
    }

    pub fn total_face_down(&self) -> usize {
        (0..TABLEAU_COLUMNS)
            .map(|c| self.face_down_count(c))
            .sum()
    }

    pub fn empty_columns(&self) -> Vec<usize> {
        (0..TABLEAU_COLUMNS)
            .filter(|&c| self.columns[c].is_empty())
            .collect()
    }

    pub fn col(&self, c: Card) -> usize {
        crate::cards::suit(c) as usize
    }

    /// A stable hash used by the solver and saved games.
    pub fn key(&self) -> u64 {
        self.canonical_key()
    }

    /// Column order does not matter, so the solver may merge symmetrical
    /// positions. Stock and waste order does matter, and stays as is.
    pub fn canonical_key(&self) -> u64 {
        let mut encoded: Vec<Vec<u8>> = Vec::with_capacity(TABLEAU_COLUMNS);
        for (index, column) in self.columns.iter().enumerate() {
            let mut bytes = Vec::with_capacity(column.len() + 2);
            bytes.push(self.face_down_count(index) as u8);
            bytes.extend_from_slice(column);
            encoded.push(bytes);
        }
        encoded.sort();
        let mut hash: u64 = 0xcbf29ce484222325;
        let mut mix = |byte: u8| {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        };
        for bytes in &encoded {
            mix(bytes.len() as u8);
            for &b in bytes {
                mix(b);
            }
        }
        mix(0xFE);
        for &c in &self.stock {
            mix(c);
        }
        mix(0xFD);
        for &c in &self.waste {
            mix(c);
        }
        mix(0xFC);
        for &f in &self.foundations {
            mix(f);
        }
        mix(self.draw);
        hash
    }

    /// JSON export, used by the import tab and "Copy position".
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let state: State = serde_json::from_str(text).map_err(|e| e.to_string())?;
        state.validate()?;
        Ok(state)
    }

    pub fn column_text(&self, column: usize) -> String {
        self.columns[column]
            .iter()
            .map(|&c| crate::cards::code(c))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Is the run of `count` cards at the top of `column` movable?
    pub fn movable_run(&self, column: usize, count: usize) -> bool {
        let cards = &self.columns[column];
        if count == 0 || count > cards.len() || count > self.face_up[column] as usize {
            return false;
        }
        let start = cards.len() - count;
        for i in start + 1..cards.len() {
            if !crate::cards::can_stack(cards[i], cards[i - 1]) {
                return false;
            }
        }
        true
    }

    /// Length of the valid descending run at the top of a column.
    pub fn run_length(&self, column: usize) -> usize {
        let cards = &self.columns[column];
        let visible = self.face_up[column] as usize;
        if cards.is_empty() || visible == 0 {
            return 0;
        }
        let mut count = 1usize;
        while count < visible {
            let upper = cards[cards.len() - count];
            let lower = cards[cards.len() - count - 1];
            if !crate::cards::can_stack(upper, lower) {
                break;
            }
            count += 1;
        }
        count
    }

    /// Can this card go onto its foundation?
    pub fn foundation_accepts(&self, c: Card) -> bool {
        self.foundations[crate::cards::suit(c) as usize] + 1 == rank(c)
    }

    /// Can this card go on top of a column?
    pub fn column_accepts(&self, column: usize, c: Card) -> bool {
        match self.top(column) {
            Some(top) => crate::cards::can_stack(c, top),
            None => rank(c) == KING,
        }
    }

    /// Index of the first card of the longest valid run that starts with a
    /// King, if the column has one in its face-up area.
    pub fn king_run_start(&self, column: usize) -> Option<usize> {
        let cards = &self.columns[column];
        let run = self.run_length(column);
        let start = cards.len().saturating_sub(run);
        (start..cards.len()).find(|&i| rank(cards[i]) == KING)
    }
}

pub fn normalize_draw(draw: u8) -> u8 {
    if draw == DRAW_THREE {
        DRAW_THREE
    } else {
        DRAW_ONE
    }
}

/// Is it safe to send this card to its foundation automatically?
pub fn safe_for_foundation(state: &State, c: Card) -> bool {
    if !state.foundation_accepts(c) {
        return false;
    }
    let r = rank(c);
    if r <= 2 {
        return true;
    }
    let opposite = crate::cards::opposite_suits(crate::cards::suit(c));
    opposite
        .iter()
        .all(|&s| state.foundations[s as usize] >= r - 1)
}

pub fn initial_face_down_count() -> usize {
    // 28 cards on the tableau, one visible per column.
    28 - TABLEAU_COLUMNS
}

pub const _ACE: u8 = ACE;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deals::shuffle_for_seed;

    #[test]
    fn initial_deal_is_valid() {
        let deck = shuffle_for_seed(42);
        let state = State::from_deal(&deck, DRAW_ONE).unwrap();
        assert_eq!(state.columns.iter().map(Vec::len).sum::<usize>(), 28);
        assert_eq!(state.stock.len(), 24);
        assert!(state.waste.is_empty());
        assert_eq!(state.total_face_down(), 21);
        assert!(state.validate().is_ok());
    }

    #[test]
    fn run_detection() {
        let deck = shuffle_for_seed(7);
        let state = State::from_deal(&deck, DRAW_ONE).unwrap();
        for column in 0..TABLEAU_COLUMNS {
            assert!(state.run_length(column) >= 1);
            assert!(state.movable_run(column, 1));
        }
    }

    #[test]
    fn a_face_down_top_card_is_rejected() {
        let mut state = State::from_deal(&shuffle_for_seed(1), DRAW_ONE).unwrap();
        state.face_up[3] = 0;
        assert!(state.validate().is_err());
    }

    #[test]
    fn canonical_key_ignores_column_order() {
        let deck = shuffle_for_seed(12);
        let state = State::from_deal(&deck, DRAW_ONE).unwrap();
        let mut swapped = state.clone();
        swapped.columns.swap(0, 3);
        swapped.face_up.swap(0, 3);
        assert_eq!(state.canonical_key(), swapped.canonical_key());
    }
}
