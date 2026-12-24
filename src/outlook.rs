//! Can the position on the board still be won?
//!
//! The deal solver in `solver` looks for one solution of a fresh deal. This
//! search answers a harder question in the middle of a game, where "no" matters
//! as much as "yes", so it works on a smaller set of positions:
//!
//! - going through the stock is not a move: a talon card that some number of
//!   draws and recycles brings to the top of the waste is directly playable;
//! - columns are interchangeable;
//! - a card that nothing can ever need again goes to its foundation at once;
//! - a position where some face-down card can never be uncovered is dropped.
//!
//! None of this removes a win: the rules are those of `moves`, including cards
//! that come back from a foundation. "Blocked" is therefore a proof, given only
//! when every reachable position was seen. A search that runs out of budget is
//! "uncertain".

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::cards::{card, can_stack, is_red, rank, suit, Card, KING};
use crate::deals::SplitMix64;
use crate::state::{State, DRAW_ONE, TABLEAU_COLUMNS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outlook {
    /// A way to win was found.
    Winnable,
    /// Every line of play was followed, and none wins.
    Blocked,
    /// The search stopped before finding a win or ruling it out.
    Uncertain,
}

/// Short searches in different orders, which find most wins.
const QUICK_ATTEMPTS: u64 = 6;
const QUICK_POSITIONS: usize = 40_000;
/// The last search, long enough to prove most lost positions lost.
pub const MAX_POSITIONS: usize = 2_000_000;

/// Six face-down cards, then a run from King to Ace.
const COLUMN_CAPACITY: usize = 19;
const TALON_CAPACITY: usize = 24;

const ALL_CARDS: u64 = (1 << 52) - 1;

#[derive(Clone, Copy)]
struct Column {
    cards: [Card; COLUMN_CAPACITY],
    len: u8,
    /// Face-down cards; the face-up ones above them always form a single run.
    down: u8,
}

impl Column {
    fn cards(&self) -> &[Card] {
        &self.cards[..self.len as usize]
    }

    fn face_up(&self) -> &[Card] {
        &self.cards[self.down as usize..self.len as usize]
    }

    fn top(&self) -> Option<Card> {
        self.cards().last().copied()
    }

    fn accepts(&self, c: Card) -> bool {
        match self.top() {
            Some(top) => can_stack(c, top),
            None => rank(c) == KING,
        }
    }

    fn push(&mut self, cards: &[Card]) {
        let len = self.len as usize;
        self.cards[len..len + cards.len()].copy_from_slice(cards);
        self.len += cards.len() as u8;
    }

    /// Remove the top cards, and turn over the card they covered.
    fn remove(&mut self, count: usize) {
        self.len -= count as u8;
        if self.len > 0 && self.down == self.len {
            self.down -= 1;
        }
    }
}

#[derive(Clone, Copy)]
struct Position {
    columns: [Column; TABLEAU_COLUMNS],
    foundations: [u8; 4],
    /// Stock and waste in drawing order; the first `turned` cards are the waste.
    talon: [Card; TALON_CAPACITY],
    talon_len: u8,
    turned: u8,
    draw: u8,
}

#[derive(Clone, Copy)]
enum Step {
    ColumnToFoundation(u8),
    ColumnToColumn { src: u8, count: u8, dest: u8 },
    /// Talon cards are named by their index in drawing order.
    TalonToFoundation(u8),
    TalonToColumn { index: u8, dest: u8 },
    FoundationToColumn { suit: u8, dest: u8 },
}

impl Position {
    /// `None` for a position that no deal can lead to.
    fn new(state: &State) -> Option<Position> {
        state.validate().ok()?;
        if state.total_cards() != 52 {
            return None;
        }
        let mut columns = [Column { cards: [0; COLUMN_CAPACITY], len: 0, down: 0 }; TABLEAU_COLUMNS];
        for (index, column) in columns.iter_mut().enumerate() {
            let down = state.face_down_count(index);
            if down >= TABLEAU_COLUMNS || state.run_length(index) != state.face_up[index] as usize {
                return None;
            }
            column.push(&state.columns[index]);
            column.down = down as u8;
        }
        let talon_len = state.waste.len() + state.stock.len();
        if talon_len > TALON_CAPACITY {
            return None;
        }
        let mut talon = [0; TALON_CAPACITY];
        let in_order = state.waste.iter().chain(state.stock.iter().rev());
        for (slot, &c) in talon.iter_mut().zip(in_order) {
            *slot = c;
        }
        Some(Position {
            columns,
            foundations: state.foundations,
            talon,
            talon_len: talon_len as u8,
            turned: state.waste.len() as u8,
            draw: state.draw,
        })
    }

    fn accepts(&self, c: Card) -> bool {
        self.foundations[suit(c) as usize] + 1 == rank(c)
    }

    /// A win, or a position that only needs patience: when every card is face up
    /// and the draw reaches the whole talon, the lowest card left always goes up.
    fn is_won(&self) -> bool {
        self.columns.iter().all(|column| column.down == 0)
            && (self.draw == DRAW_ONE || self.talon_len == 0)
    }

    /// The same as `turned`, with one value for all the places in the talon from
    /// which the same cards can be reached.
    fn talon_phase(&self) -> u8 {
        if self.draw == DRAW_ONE || self.turned % self.draw == 0 || self.turned == self.talon_len {
            0
        } else {
            self.turned
        }
    }

    /// The talon cards that drawing and recycling can bring to the top.
    fn reachable_talon(&self) -> u32 {
        let len = self.talon_len;
        let mut found = 0u32;
        for start in [self.draw, self.talon_phase()] {
            let mut turned = start;
            while turned > 0 && turned < len {
                found |= 1 << (turned - 1);
                turned += self.draw;
            }
        }
        if len > 0 {
            found |= 1 << (len - 1);
        }
        found
    }

    fn take_from_talon(&mut self, index: u8) -> Card {
        let index = index as usize;
        let c = self.talon[index];
        self.talon.copy_within(index + 1..self.talon_len as usize, index);
        self.talon_len -= 1;
        self.turned = index as u8;
        c
    }

    fn play(&mut self, step: Step) {
        match step {
            Step::ColumnToFoundation(src) => {
                let column = &mut self.columns[src as usize];
                if let Some(c) = column.top() {
                    self.foundations[suit(c) as usize] += 1;
                    column.remove(1);
                }
            }
            Step::ColumnToColumn { src, count, dest } => {
                let from = self.columns[src as usize];
                let start = (from.len - count) as usize;
                self.columns[dest as usize].push(&from.cards()[start..]);
                self.columns[src as usize].remove(count as usize);
            }
            Step::TalonToFoundation(index) => {
                let c = self.take_from_talon(index);
                self.foundations[suit(c) as usize] += 1;
            }
            Step::TalonToColumn { index, dest } => {
                let c = self.take_from_talon(index);
                self.columns[dest as usize].push(&[c]);
            }
            Step::FoundationToColumn { suit, dest } => {
                let c = card(self.foundations[suit as usize], suit);
                self.foundations[suit as usize] -= 1;
                self.columns[dest as usize].push(&[c]);
            }
        }
    }

    /// Can this card go up without any later regret? Only lower cards could ever
    /// rest on it, directly or through a run, and all of them are home. This is
    /// stricter than the rule of the auto-play, which ignores that a lower card
    /// may come back from its foundation to carry another one.
    fn never_needed(&self, c: Card) -> bool {
        let (r, s) = (rank(c), suit(c));
        self.accepts(c)
            && (r <= 2
                || (0..4u8).filter(|&other| other != s).all(|other| {
                    let gap = if is_red(card(1, other)) == is_red(c) { 2 } else { 1 };
                    self.foundations[other as usize] + gap >= r
                }))
    }

    /// Play every card that is never needed again.
    fn settle(&mut self) {
        loop {
            let from_column = (0..TABLEAU_COLUMNS)
                .find(|&i| self.columns[i].top().is_some_and(|c| self.never_needed(c)));
            if let Some(index) = from_column {
                self.play(Step::ColumnToFoundation(index as u8));
                continue;
            }
            // With three cards at a time, taking a card shifts the ones after it,
            // which may be a loss.
            if self.draw == DRAW_ONE {
                let from_talon =
                    (0..self.talon_len).find(|&i| self.never_needed(self.talon[i as usize]));
                if let Some(index) = from_talon {
                    self.play(Step::TalonToFoundation(index));
                    continue;
                }
            }
            return;
        }
    }

    /// Is some face-down card out of reach whatever is played? Everything is
    /// made easier here: a card that can be seen once counts as available for
    /// good. If a column still cannot be dug out, the position is lost.
    fn is_stuck(&self) -> bool {
        let mut available = 0u64;
        for (s, &count) in self.foundations.iter().enumerate() {
            for r in 1..=count {
                available |= 1 << card(r, s as u8);
            }
        }
        for &c in &self.talon[..self.talon_len as usize] {
            available |= 1 << c;
        }
        // The lowest face-up card of each column, and `None` once it is dug out.
        let mut bases = [None; TABLEAU_COLUMNS];
        let mut has_empty = false;
        for (base, column) in bases.iter_mut().zip(&self.columns) {
            for &c in column.face_up() {
                available |= 1 << c;
            }
            if column.len == 0 {
                has_empty = true;
            } else {
                *base = Some(column.down as usize);
            }
        }
        loop {
            let mut progress = false;
            for (base, column) in bases.iter_mut().zip(&self.columns) {
                while let Some(index) = *base {
                    if !can_leave(column.cards[index], available, has_empty) {
                        break;
                    }
                    progress = true;
                    if index == 0 {
                        *base = None;
                        has_empty = true;
                    } else {
                        *base = Some(index - 1);
                        available |= 1 << column.cards[index - 1];
                    }
                }
            }
            if available == ALL_CARDS {
                return false;
            }
            if !progress {
                return true;
            }
        }
    }

    /// The stock and waste need no place in the key: their cards are the ones
    /// that are nowhere else, in an order that never changes.
    fn key(&self) -> u64 {
        let mut sum = 0u64;
        for column in &self.columns {
            let mut hash = column.down as u64 + 1;
            for &c in column.cards() {
                hash = (hash ^ (c as u64 + 1)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                hash ^= hash >> 29;
            }
            sum = sum.wrapping_add(scramble(hash));
        }
        let rest = u32::from_le_bytes(self.foundations) as u64 | (self.talon_phase() as u64) << 32;
        scramble(sum ^ scramble(rest))
    }

    /// Every useful step, the most promising last.
    fn steps(&self, noise: &mut Option<SplitMix64>) -> Vec<Step> {
        let mut steps: Vec<(i32, Step)> = Vec::with_capacity(16);
        let mut add = |score: i32, step: Step| {
            let extra = noise.as_mut().map_or(0, |noise| noise.next_range(60) as i32);
            steps.push((score + extra, step));
        };
        // Empty columns are all alike.
        let first_empty = self.columns.iter().position(|column| column.len == 0);
        let open = |dest: usize| self.columns[dest].len > 0 || Some(dest) == first_empty;

        for (src, column) in self.columns.iter().enumerate() {
            let Some(top) = column.top() else {
                continue;
            };
            let uncovers = |count: usize| match (count == column.face_up().len(), column.down) {
                (true, 0) => 40,
                (true, down) => 100 + down as i32,
                (false, _) => 0,
            };
            if self.accepts(top) {
                add(70 + uncovers(1), Step::ColumnToFoundation(src as u8));
            }
            for dest in (0..TABLEAU_COLUMNS).filter(|&dest| dest != src && open(dest)) {
                let run = column.face_up();
                let Some(at) = run.iter().position(|&c| self.columns[dest].accepts(c)) else {
                    continue;
                };
                let count = run.len() - at;
                // A whole column moved to an empty one changes nothing.
                if self.columns[dest].len == 0 && count == column.len as usize {
                    continue;
                }
                let step = Step::ColumnToColumn {
                    src: src as u8,
                    count: count as u8,
                    dest: dest as u8,
                };
                add(uncovers(count), step);
            }
        }

        let reachable = self.reachable_talon();
        for index in (0..self.talon_len).filter(|&index| reachable & (1 << index) != 0) {
            let c = self.talon[index as usize];
            if self.accepts(c) {
                add(60, Step::TalonToFoundation(index));
            }
            for dest in (0..TABLEAU_COLUMNS).filter(|&dest| open(dest)) {
                if self.columns[dest].accepts(c) {
                    add(20, Step::TalonToColumn { index, dest: dest as u8 });
                }
            }
        }

        for s in 0..4u8 {
            let count = self.foundations[s as usize];
            if count == 0 {
                continue;
            }
            for dest in (0..TABLEAU_COLUMNS).filter(|&dest| open(dest)) {
                if self.columns[dest].accepts(card(count, s)) {
                    add(-60, Step::FoundationToColumn { suit: s, dest: dest as u8 });
                }
            }
        }

        steps.sort_by_key(|&(score, _)| score);
        steps.into_iter().map(|(_, step)| step).collect()
    }
}

/// Could this card move away, given the cards that can be seen at some point?
fn can_leave(c: Card, available: u64, has_empty: bool) -> bool {
    let (r, s) = (rank(c), suit(c));
    if (1..r).all(|lower| available & (1 << card(lower, s)) != 0) {
        return true;
    }
    if r == KING {
        return has_empty;
    }
    (0..4u8)
        .map(|other| card(r + 1, other))
        .any(|host| can_stack(c, host) && available & (1 << host) != 0)
}

fn scramble(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Depth-first search. `None` when it is cancelled.
fn search(
    start: Position,
    max_positions: usize,
    mut noise: Option<SplitMix64>,
    cancel: &AtomicBool,
) -> Option<Outlook> {
    let mut seen = HashSet::new();
    seen.insert(start.key());
    let steps = start.steps(&mut noise);
    let mut path = vec![(start, steps)];
    while let Some((position, steps)) = path.last_mut() {
        let Some(step) = steps.pop() else {
            path.pop();
            continue;
        };
        let mut next = *position;
        next.play(step);
        next.settle();
        if !seen.insert(next.key()) {
            continue;
        }
        if next.is_won() {
            return Some(Outlook::Winnable);
        }
        if seen.len() >= max_positions {
            return Some(Outlook::Uncertain);
        }
        if seen.len() % 1024 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        if !next.is_stuck() {
            let steps = next.steps(&mut noise);
            path.push((next, steps));
        }
    }
    Some(Outlook::Blocked)
}

/// The same position with the waste turned back over, when that takes nothing but
/// draws and a recycle. Positions that only differ by this have the same answer.
pub fn rewound(state: &State) -> State {
    let mut state = state.clone();
    let whole_draws = state.waste.len() % state.draw as usize == 0;
    if whole_draws || state.stock.is_empty() {
        state.stock.extend(state.waste.drain(..).rev());
    }
    state
}

/// Analyse a position. `None` when `cancel` was set before the answer was known.
pub fn analyse(state: &State, max_positions: usize, cancel: &AtomicBool) -> Option<Outlook> {
    let Some(mut start) = Position::new(state) else {
        return Some(Outlook::Uncertain);
    };
    start.settle();
    if start.is_won() {
        return Some(Outlook::Winnable);
    }
    if start.is_stuck() {
        return Some(Outlook::Blocked);
    }
    for attempt in 0..QUICK_ATTEMPTS {
        let noise = (attempt > 0).then(|| SplitMix64::new(attempt));
        let outlook = search(start, QUICK_POSITIONS.min(max_positions), noise, cancel)?;
        if outlook != Outlook::Uncertain {
            return Some(outlook);
        }
    }
    search(start, max_positions, None, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::{CLUBS, DIAMONDS, HEARTS, SPADES};
    use crate::deals::Deal;
    use crate::moves::{apply, legal_moves, Move};
    use crate::solver::{solve, SolveConfig};
    use crate::state::DRAW_THREE;

    fn outlook(state: &State) -> Outlook {
        analyse(state, 200_000, &AtomicBool::new(false)).unwrap()
    }

    /// The deal solver plays the plain rules one move at a time. Wherever it
    /// reaches a conclusion, the shortcuts taken here must not contradict it.
    #[test]
    fn the_answers_agree_with_the_deal_solver() {
        let config = SolveConfig { max_nodes: 80_000, max_ms: 60_000 };
        let games: u64 = std::env::var("OUTLOOK_GAMES").map_or(6, |n| n.parse().unwrap());
        let first: u64 = std::env::var("OUTLOOK_FIRST").map_or(1, |n| n.parse().unwrap());
        let (mut wins, mut losses) = (0, 0);
        for number in first..first + games {
            for draw in [DRAW_ONE, DRAW_THREE] {
                let mut state = Deal::numbered(number, draw).unwrap().initial_state().unwrap();
                let mut random = SplitMix64::new(number);
                for turn in 1..=400 {
                    let moves = legal_moves(&state);
                    if moves.is_empty() || state.is_won() {
                        break;
                    }
                    let mv = moves[random.next_range(moves.len() as u64) as usize];
                    state = apply(&state, &mv).unwrap();
                    if turn % 50 != 0 {
                        continue;
                    }
                    let reference = solve(&state, config);
                    let answer = outlook(&state);
                    if reference.solved() {
                        wins += 1;
                        assert_ne!(answer, Outlook::Blocked, "{}", state.to_json());
                    } else if reference.exhausted {
                        losses += 1;
                        assert_ne!(answer, Outlook::Winnable, "{}", state.to_json());
                    }
                }
            }
        }
        println!("{wins} wins and {losses} losses compared");
        assert!(wins > 0 && losses > 0);
    }

    #[test]
    fn three_cards_at_a_time_can_bury_a_card_for_good() {
        // Only the clubs are left. The first three are in the talon, the three on
        // top, and every column shows a club that waits for them.
        let mut state = State::new_empty(DRAW_THREE);
        state.foundations = [0, 13, 13, 13];
        state.stock = vec![card(3, CLUBS), card(2, CLUBS), card(1, CLUBS)];
        for r in (4..=KING).rev() {
            let column = (KING - r) as usize % TABLEAU_COLUMNS;
            state.columns[column].push(card(r, CLUBS));
            state.face_up[column] = 1;
        }
        assert_eq!(outlook(&state), Outlook::Blocked);
        assert_eq!(outlook(&State { draw: DRAW_ONE, ..state }), Outlook::Winnable);
    }

    #[test]
    fn a_rewound_talon_gives_the_same_answer() {
        let mut state = Deal::numbered(3, DRAW_THREE).unwrap().initial_state().unwrap();
        let start = state.clone();
        for _ in 0..3 {
            state = apply(&state, &Move::Draw).unwrap();
            assert_eq!(rewound(&state), start);
        }
        // Once a card is taken, the next draws show other cards than a new pass.
        state.foundations[suit(state.waste.pop().unwrap()) as usize] = 0;
        assert_eq!(rewound(&state), state);
        state.draw = DRAW_ONE;
        assert_eq!(rewound(&state).stock.len(), 23);
    }

    #[test]
    fn a_card_under_the_cards_it_waits_for_is_blocked() {
        // The ace of clubs lies under a king that has no column to go to: each
        // of the seven columns hides a card its own king needs.
        let mut state = State::new_empty(DRAW_ONE);
        state.foundations = [0, 7, 7, 0];
        let mut hidden = (1..=13).flat_map(|r| [card(r, CLUBS), card(r, SPADES)]);
        let bases = [
            card(8, DIAMONDS),
            card(8, HEARTS),
            card(10, DIAMONDS),
            card(10, HEARTS),
            card(12, DIAMONDS),
            card(12, HEARTS),
            card(13, HEARTS),
        ];
        for (column, &base) in bases.iter().enumerate() {
            state.columns[column] = hidden.by_ref().take(4).collect();
            state.columns[column].push(base);
            state.face_up[column] = 1;
        }
        state.stock = (0..52)
            .filter(|c| state.columns.iter().all(|column| !column.contains(c)))
            .filter(|&c| rank(c) > state.foundations[suit(c) as usize])
            .collect();
        assert_eq!(state.total_cards(), 52);
        assert_eq!(outlook(&state), Outlook::Blocked);
    }

    #[test]
    fn a_short_search_is_uncertain_and_a_cancelled_one_says_nothing() {
        let state = Deal::numbered(1, DRAW_ONE).unwrap().initial_state().unwrap();
        let never = AtomicBool::new(false);
        assert_eq!(analyse(&state, 5, &never), Some(Outlook::Uncertain));
        let hard = (1..200)
            .map(|number| Deal::numbered(number, DRAW_ONE).unwrap().initial_state().unwrap())
            .find(|state| analyse(state, 1_500, &never) == Some(Outlook::Uncertain))
            .unwrap();
        assert_eq!(analyse(&hard, MAX_POSITIONS, &AtomicBool::new(true)), None);
    }
}
