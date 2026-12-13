//! Legal Klondike moves, their application and their descriptions.

use serde::{Deserialize, Serialize};

use crate::cards::{self, rank, Card, KING};
use crate::state::{safe_for_foundation, State, TABLEAU_COLUMNS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Move {
    /// Turn `draw` cards from the stock to the waste.
    Draw,
    /// Turn the waste pile back over to form a new stock.
    Recycle,
    WasteToFoundation,
    WasteToColumn(usize),
    ColumnToFoundation(usize),
    ColumnToColumn { src: usize, count: usize, dest: usize },
    FoundationToColumn { suit: usize, dest: usize },
}

impl Move {
    /// Compact code used to store verified solutions and saved games.
    pub fn code(&self) -> String {
        match self {
            Move::Draw => "D".to_string(),
            Move::Recycle => "R".to_string(),
            Move::WasteToFoundation => "WF".to_string(),
            Move::WasteToColumn(d) => format!("W{}", d + 1),
            Move::ColumnToFoundation(s) => format!("{}F", s + 1),
            Move::ColumnToColumn { src, count, dest } => {
                format!("{}:{}+{}", src + 1, count, dest + 1)
            }
            Move::FoundationToColumn { suit, dest } => format!("F{}>{}", suit + 1, dest + 1),
        }
    }

    pub fn from_code(text: &str) -> Option<Move> {
        let value = text.trim().to_uppercase();
        if value == "D" {
            return Some(Move::Draw);
        }
        if value == "R" {
            return Some(Move::Recycle);
        }
        if value == "WF" {
            return Some(Move::WasteToFoundation);
        }
        if let Some(rest) = value.strip_prefix('W') {
            let d: usize = rest.parse().ok()?;
            if (1..=TABLEAU_COLUMNS).contains(&d) {
                return Some(Move::WasteToColumn(d - 1));
            }
        }
        if let Some(rest) = value.strip_prefix('F') {
            if let Some((suit, dest)) = rest.split_once('>') {
                let s: usize = suit.parse().ok()?;
                let d: usize = dest.parse().ok()?;
                if (1..=4).contains(&s) && (1..=TABLEAU_COLUMNS).contains(&d) {
                    return Some(Move::FoundationToColumn {
                        suit: s - 1,
                        dest: d - 1,
                    });
                }
            }
        }
        if let Some((left, dest)) = value.split_once('+') {
            let d: usize = dest.parse().ok()?;
            if let Some((src, count)) = left.split_once(':') {
                let s: usize = src.parse().ok()?;
                let c: usize = count.parse().ok()?;
                if (1..=TABLEAU_COLUMNS).contains(&s) && (1..=TABLEAU_COLUMNS).contains(&d) {
                    return Some(Move::ColumnToColumn {
                        src: s - 1,
                        count: c,
                        dest: d - 1,
                    });
                }
            }
        }
        if let Some(rest) = value.strip_suffix('F') {
            let s: usize = rest.parse().ok()?;
            if (1..=TABLEAU_COLUMNS).contains(&s) {
                return Some(Move::ColumnToFoundation(s - 1));
            }
        }
        None
    }
}

/// All legal moves, with the practical ones first.
pub fn legal_moves(state: &State) -> Vec<Move> {
    let mut moves = Vec::with_capacity(40);

    // Foundation moves first: they are simple and usually useful.
    for column in 0..TABLEAU_COLUMNS {
        if let Some(c) = state.top(column) {
            if state.foundation_accepts(c) {
                moves.push(Move::ColumnToFoundation(column));
            }
        }
    }
    if let Some(c) = state.waste_top() {
        if state.foundation_accepts(c) {
            moves.push(Move::WasteToFoundation);
        }
    }

    // Tableau moves.
    for src in 0..TABLEAU_COLUMNS {
        let column = &state.columns[src];
        if column.is_empty() {
            continue;
        }
        let run = state.run_length(src);
        if run == 0 {
            continue;
        }
        let run_start = column.len() - run;
        for dest in 0..TABLEAU_COLUMNS {
            if dest == src {
                continue;
            }
            let dest_empty = state.columns[dest].is_empty();
            if dest_empty {
                if let Some(king_at) = (run_start..column.len()).find(|&i| rank(column[i]) == KING)
                {
                    let count = column.len() - king_at;
                    // Moving a whole column to another empty column changes
                    // nothing real; leave it out.
                    if count < column.len() {
                        moves.push(Move::ColumnToColumn { src, count, dest });
                    }
                }
            } else if let Some(dest_top) = state.top(dest) {
                let wanted = rank(dest_top).saturating_sub(1);
                if wanted == 0 {
                    continue;
                }
                if let Some(at) = (run_start..column.len())
                    .find(|&i| rank(column[i]) == wanted && cards::is_red(column[i]) != cards::is_red(dest_top))
                {
                    let count = column.len() - at;
                    moves.push(Move::ColumnToColumn { src, count, dest });
                }
            }
        }
    }

    // Waste to tableau.
    if let Some(c) = state.waste_top() {
        for dest in 0..TABLEAU_COLUMNS {
            if state.column_accepts(dest, c) {
                moves.push(Move::WasteToColumn(dest));
            }
        }
    }

    // Foundation back to the tableau (allowed in standard Klondike and needed
    // by a few deals).
    for suit in 0..4usize {
        let count = state.foundations[suit];
        if count == 0 {
            continue;
        }
        let c = cards::card(count, suit as u8);
        for dest in 0..TABLEAU_COLUMNS {
            if state.column_accepts(dest, c) {
                moves.push(Move::FoundationToColumn { suit, dest });
            }
        }
    }

    // Stock actions.
    if !state.stock.is_empty() {
        moves.push(Move::Draw);
    } else if !state.waste.is_empty() {
        moves.push(Move::Recycle);
    }

    moves
}

pub fn is_legal(state: &State, mv: &Move) -> bool {
    match *mv {
        Move::Draw => !state.stock.is_empty(),
        Move::Recycle => state.stock.is_empty() && !state.waste.is_empty(),
        Move::WasteToFoundation => state
            .waste_top()
            .map(|c| state.foundation_accepts(c))
            .unwrap_or(false),
        Move::WasteToColumn(dest) => dest < TABLEAU_COLUMNS
            && state
                .waste_top()
                .map(|c| state.column_accepts(dest, c))
                .unwrap_or(false),
        Move::ColumnToFoundation(src) => src < TABLEAU_COLUMNS
            && state
                .top(src)
                .map(|c| state.foundation_accepts(c))
                .unwrap_or(false),
        Move::ColumnToColumn { src, count, dest } => {
            src < TABLEAU_COLUMNS
                && dest < TABLEAU_COLUMNS
                && src != dest
                && state.movable_run(src, count)
                && state
                    .columns[src]
                    .get(state.columns[src].len().wrapping_sub(count))
                    .map(|&c| state.column_accepts(dest, c))
                    .unwrap_or(false)
        }
        Move::FoundationToColumn { suit, dest } => {
            suit < 4
                && dest < TABLEAU_COLUMNS
                && state.foundations[suit] > 0
                && state
                    .foundation_top(suit as u8)
                    .map(|c| state.column_accepts(dest, c))
                    .unwrap_or(false)
        }
    }
}

/// Apply a move, or return `None` if it is not legal.
pub fn apply(state: &State, mv: &Move) -> Option<State> {
    if !is_legal(state, mv) {
        return None;
    }
    let mut next = state.clone();
    match *mv {
        Move::Draw => {
            let n = (state.draw as usize).min(state.stock.len());
            for _ in 0..n {
                let c = next.stock.pop()?;
                next.waste.push(c);
            }
        }
        Move::Recycle => {
            next.stock = next.waste.iter().rev().copied().collect();
            next.waste.clear();
        }
        Move::WasteToFoundation => {
            let c = next.waste.pop()?;
            next.foundations[cards::suit(c) as usize] += 1;
        }
        Move::WasteToColumn(dest) => {
            let c = next.waste.pop()?;
            next.columns[dest].push(c);
            next.face_up[dest] += 1;
        }
        Move::ColumnToFoundation(src) => {
            let c = next.columns[src].pop()?;
            next.face_up[src] = next.face_up[src].saturating_sub(1);
            if next.face_up[src] == 0 && !next.columns[src].is_empty() {
                next.face_up[src] = 1;
            }
            next.foundations[cards::suit(c) as usize] += 1;
        }
        Move::ColumnToColumn { src, count, dest } => {
            let len = next.columns[src].len();
            if count == 0 || count > len {
                return None;
            }
            let moved: Vec<Card> = next.columns[src].split_off(len - count);
            next.face_up[src] = next.face_up[src].saturating_sub(count as u8);
            if next.face_up[src] == 0 && !next.columns[src].is_empty() {
                next.face_up[src] = 1;
            }
            next.columns[dest].extend(moved);
            next.face_up[dest] += count as u8;
        }
        Move::FoundationToColumn { suit, dest } => {
            if next.foundations[suit] == 0 {
                return None;
            }
            next.foundations[suit] -= 1;
            let c = cards::card(next.foundations[suit] + 1, suit as u8);
            next.columns[dest].push(c);
            next.face_up[dest] += 1;
        }
    }
    Some(next)
}

/// Apply every move in a solution and check that the game is won.
pub fn replay(state: &State, moves: &[Move]) -> Result<State, String> {
    let mut current = state.clone();
    for (index, mv) in moves.iter().enumerate() {
        current = apply(&current, mv)
            .ok_or_else(|| format!("Illegal move {} ({}) in solution.", index + 1, mv.code()))?;
    }
    if !current.is_won() {
        return Err("The solution does not finish the game.".into());
    }
    Ok(current)
}

/// Move cards to the foundations while it is unquestionably safe.
pub fn auto_play(state: &State) -> (State, Vec<Move>) {
    let mut current = state.clone();
    let mut applied = Vec::new();
    loop {
        let mut found: Option<Move> = None;
        for column in 0..TABLEAU_COLUMNS {
            if let Some(c) = current.top(column) {
                if safe_for_foundation(&current, c) {
                    found = Some(Move::ColumnToFoundation(column));
                    break;
                }
            }
        }
        if found.is_none() {
            if let Some(c) = current.waste_top() {
                if safe_for_foundation(&current, c) {
                    found = Some(Move::WasteToFoundation);
                }
            }
        }
        match found {
            Some(mv) => {
                match apply(&current, &mv) {
                    Some(next) => {
                        current = next;
                        applied.push(mv);
                    }
                    None => break,
                }
            }
            None => break,
        }
    }
    (current, applied)
}

pub fn moved_card(state: &State, mv: &Move) -> Option<Card> {
    match *mv {
        Move::WasteToFoundation | Move::WasteToColumn(_) => state.waste_top(),
        Move::ColumnToFoundation(src) => state.top(src),
        Move::ColumnToColumn { src, count, .. } => state
            .columns
            .get(src)
            .and_then(|c| c.get(c.len().wrapping_sub(count)))
            .copied(),
        Move::FoundationToColumn { suit, .. } => state.foundation_top(suit as u8),
        _ => None,
    }
}

pub fn describe_move(state: &State, mv: &Move) -> String {
    let card_text = |c: Option<Card>| c.map(cards::symbol).unwrap_or_else(|| "card".into());
    match *mv {
        Move::Draw => {
            if state.draw == 3 {
                format!("Draw {} cards", (state.draw as usize).min(state.stock.len()))
            } else {
                "Draw a card".to_string()
            }
        }
        Move::Recycle => "Turn the waste back over".to_string(),
        Move::WasteToFoundation => format!(
            "{} from the waste to the foundation",
            card_text(state.waste_top())
        ),
        Move::WasteToColumn(dest) => format!(
            "{} from the waste to column {}",
            card_text(state.waste_top()),
            dest + 1
        ),
        Move::ColumnToFoundation(src) => format!(
            "{} from column {} to the foundation",
            card_text(state.top(src)),
            src + 1
        ),
        Move::ColumnToColumn { src, count, dest } => {
            let c = moved_card(state, mv);
            if count > 1 {
                format!(
                    "{}–{} from column {} to column {}",
                    card_text(c),
                    card_text(state.top(src)),
                    src + 1,
                    dest + 1
                )
            } else {
                format!(
                    "{} from column {} to column {}",
                    card_text(c),
                    src + 1,
                    dest + 1
                )
            }
        }
        Move::FoundationToColumn { suit, dest } => format!(
            "{} from the foundation to column {}",
            card_text(state.foundation_top(suit as u8)),
            dest + 1
        ),
    }
}

/// Solver-friendly code list, joined with spaces.
pub fn encode_solution(moves: &[Move]) -> String {
    moves.iter().map(Move::code).collect::<Vec<_>>().join(" ")
}

pub fn decode_solution(text: &str) -> Result<Vec<Move>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    text.split_whitespace()
        .map(|word| Move::from_code(word).ok_or_else(|| format!("Unknown move code: {}", word)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deals::shuffle_for_seed;
    use crate::state::DRAW_ONE;

    #[test]
    fn draw_and_recycle_round_trip() {
        let deck = shuffle_for_seed(3);
        let state = State::from_deal(&deck, DRAW_ONE).unwrap();
        let original = state.stock.clone();
        let mut current = state;
        while !current.stock.is_empty() {
            current = apply(&current, &Move::Draw).unwrap();
        }
        assert_eq!(current.stock.len(), 0);
        current = apply(&current, &Move::Recycle).unwrap();
        assert_eq!(current.stock, original);
        assert!(current.waste.is_empty());
    }

    #[test]
    fn column_move_flips_exposed_card() {
        let deck = shuffle_for_seed(5);
        let mut state = State::from_deal(&deck, DRAW_ONE).unwrap();
        state.columns[0] = vec![cards::card(13, 0), cards::card(12, 1), cards::card(11, 0)];
        state.face_up[0] = 2;
        state.columns[1] = vec![cards::card(13, 3)];
        state.face_up[1] = 1;
        let mv = Move::ColumnToColumn {
            src: 0,
            count: 2,
            dest: 1,
        };
        let next = apply(&state, &mv).unwrap();
        assert_eq!(next.face_up[0], 1);
        assert!(next.is_face_up(0, 1));
    }

    #[test]
    fn solution_codes_round_trip() {
        let moves = vec![
            Move::Draw,
            Move::Recycle,
            Move::WasteToFoundation,
            Move::WasteToColumn(2),
            Move::ColumnToFoundation(4),
            Move::ColumnToColumn {
                src: 0,
                count: 3,
                dest: 5,
            },
            Move::FoundationToColumn { suit: 2, dest: 1 },
        ];
        let encoded = encode_solution(&moves);
        assert_eq!(decode_solution(&encoded).unwrap(), moves);
    }
}
