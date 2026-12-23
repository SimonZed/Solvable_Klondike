//! Klondike solver used to verify deals before they are offered.
//!
//! The search is a depth-first exploration with move ordering and a
//! transposition table over canonical positions (column order does not
//! matter). If a search exhausts every reachable state it proves the position
//! unsolvable; if it merely runs out of budget, the result is "uncertain",
//! never "unsolvable".

use std::collections::{BinaryHeap, HashMap, HashSet};
use std::time::Instant;

use crate::cards::{rank, Card, KING};
use crate::moves::{apply, legal_moves, Move};
use crate::state::{State, TABLEAU_COLUMNS};

#[derive(Clone, Copy, Debug)]
pub struct SolveConfig {
    pub max_nodes: usize,
    pub max_ms: u128,
}

impl Default for SolveConfig {
    fn default() -> Self {
        Self {
            max_nodes: 180_000,
            max_ms: 4_000,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SolveResult {
    pub solution: Option<Vec<Move>>,
    pub expanded: usize,
    pub generated: usize,
    pub elapsed_ms: u128,
    pub exhausted: bool,
    pub timed_out: bool,
}

impl SolveResult {
    pub fn solved(&self) -> bool {
        self.solution.is_some()
    }
}

struct Node {
    state: State,
    parent: usize,
    mv: Move,
    g: u32,
}

/// Score a position: higher is closer to a win.
pub fn evaluate(state: &State) -> i32 {
    let mut score = state.foundation_total() as i32 * 22;
    score -= state.total_face_down() as i32 * 9;
    score += state.empty_columns().len() as i32 * 11;

    for column in 0..TABLEAU_COLUMNS {
        let cards = &state.columns[column];
        let visible_start = cards.len().saturating_sub(state.face_up[column] as usize);
        for (index, &c) in cards.iter().enumerate() {
            if rank(c) <= 2 && index < visible_start {
                let depth = cards.len() - index - 1;
                score -= depth as i32 * 3;
            }
        }
        let run = state.run_length(column) as i32;
        if run > 1 {
            score += run * 2;
        }
    }

    if let Some(top) = state.waste_top() {
        if state.foundation_accepts(top) {
            score += 9;
        }
    }
    if state.stock.is_empty() && !state.waste.is_empty() {
        score -= 2;
    }
    score
}

fn reconstruct(arena: &[Node], index: usize) -> Vec<Move> {
    let mut moves = Vec::new();
    let mut cursor = index;
    while arena[cursor].parent != usize::MAX {
        moves.push(arena[cursor].mv);
        cursor = arena[cursor].parent;
    }
    moves.reverse();
    moves
}

/// Solve with a depth-first search. Move ordering decides almost everything:
/// foundation moves first, then moves that reveal a face-down card or empty a
/// column, then ordinary tableau moves, and drawing last.
///
/// A few restarts with slightly different move ordering get the search out of
/// an early bad branch; the best result of all attempts is kept. A single
/// attempt that exhausts the reachable states still proves unsolvability.
pub fn solve(state: &State, config: SolveConfig) -> SolveResult {
    let started = Instant::now();
    const ATTEMPTS: usize = 4;
    let per_attempt = (config.max_nodes / ATTEMPTS).max(24_000);
    let mut expanded = 0usize;
    let mut generated = 0usize;

    for attempt in 0..ATTEMPTS {
        let remaining_ms = config.max_ms.saturating_sub(started.elapsed().as_millis());
        if remaining_ms == 0 {
            break;
        }
        let mut result = solve_once(
            state,
            SolveConfig {
                max_nodes: per_attempt,
                max_ms: remaining_ms,
            },
            attempt,
        );
        expanded += result.expanded;
        generated += result.generated;
        if result.solution.is_some() {
            result.expanded = expanded;
            result.generated = generated;
            result.elapsed_ms = started.elapsed().as_millis();
            return result;
        }
        if result.exhausted {
            result.expanded = expanded;
            result.generated = generated;
            result.elapsed_ms = started.elapsed().as_millis();
            return result;
        }
    }

    SolveResult {
        solution: None,
        expanded,
        generated,
        elapsed_ms: started.elapsed().as_millis(),
        exhausted: false,
        timed_out: started.elapsed().as_millis() >= config.max_ms,
    }
}

fn solve_once(state: &State, config: SolveConfig, attempt: usize) -> SolveResult {
    let started = Instant::now();
    let mut arena: Vec<Node> = Vec::with_capacity(8192);
    let mut stack: Vec<usize> = Vec::with_capacity(8192);
    let mut visited: HashSet<u64> = HashSet::with_capacity(8192);
    let mut generated = 0usize;
    let mut expanded = 0usize;
    let mut timed_out = false;
    let mut limit_hit = false;
    let mut exhausted = false;

    arena.push(Node {
        state: state.clone(),
        parent: usize::MAX,
        mv: Move::Draw,
        g: 0,
    });
    visited.insert(state.canonical_key());
    stack.push(0);

    // Deterministic but different ordering for each restart.
    let mut noise = crate::deals::SplitMix64::new(
        0xA24B_AED4_963E_E407 ^ (attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );

    while let Some(index) = stack.pop() {
        if arena[index].state.is_won() {
            return SolveResult {
                solution: Some(reconstruct(&arena, index)),
                expanded,
                generated,
                elapsed_ms: started.elapsed().as_millis(),
                exhausted: false,
                timed_out: false,
            };
        }
        expanded += 1;
        if expanded >= config.max_nodes {
            limit_hit = true;
            break;
        }
        if expanded % 512 == 0 && started.elapsed().as_millis() >= config.max_ms {
            timed_out = true;
            break;
        }

        let current = &arena[index];
        let g = current.g;
        let mut children: Vec<(i32, Move, State)> = Vec::with_capacity(32);
        let cur_face_down = current.state.total_face_down();
        let cur_empty = current.state.empty_columns().len();
        let cur_foundation = current.state.foundation_total();

        for mv in legal_moves(&current.state) {
            // Moving a card from the foundation back down is rarely useful and
            // is the main source of cycles; the search keeps it as a late
            // option rather than a normal move.
            let penalty = match mv {
                Move::FoundationToColumn { .. } => 900,
                Move::Recycle => 60,
                Move::Draw => 40,
                _ => 0,
            };
            let Some(next) = apply(&current.state, &mv) else {
                continue;
            };
            generated += 1;
            let key = next.canonical_key();
            if visited.contains(&key) {
                continue;
            }
            let mut score = evaluate(&next);
            if next.foundation_total() > cur_foundation {
                score += 120;
            }
            if next.total_face_down() < cur_face_down {
                score += 260;
            }
            if next.empty_columns().len() > cur_empty {
                score += 150;
            }
            score -= penalty;
            if attempt > 0 {
                score += (noise.next_range(161) as i32) - 80;
            }
            children.push((score, mv, next));
        }

        children.sort_by(|a, b| b.0.cmp(&a.0));
        // Insert children in reverse so the best one is popped first.
        for (_, mv, next) in children.into_iter().rev() {
            let key = next.canonical_key();
            if !visited.insert(key) {
                continue;
            }
            let child_index = arena.len();
            arena.push(Node {
                state: next,
                parent: index,
                mv,
                g: g + 1,
            });
            stack.push(child_index);
        }

        if arena.len() > 1_500_000 {
            limit_hit = true;
            break;
        }
        if stack.is_empty() && !timed_out {
            exhausted = true;
        }
    }

    if stack.is_empty() && !timed_out && !limit_hit {
        exhausted = true;
    }
    SolveResult {
        solution: None,
        expanded,
        generated,
        elapsed_ms: started.elapsed().as_millis(),
        exhausted,
        timed_out,
    }
}

#[derive(Clone, Copy)]
struct Item {
    score: i64,
    g: u32,
    index: usize,
}

impl PartialEq for Item {
    fn eq(&self, other: &Self) -> bool {
        self.score == other.score && self.g == other.g
    }
}
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Item {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.g.cmp(&self.g))
    }
}

/// A best-first search, kept as a fallback for deals where depth-first search
/// dives into a bad branch.
pub fn solve_best_first(state: &State, config: SolveConfig) -> SolveResult {
    let started = Instant::now();
    let mut arena: Vec<Node> = Vec::with_capacity(4096);
    let mut heap: BinaryHeap<Item> = BinaryHeap::new();
    let mut visited: HashMap<u64, u32> = HashMap::with_capacity(4096);
    let mut generated = 0usize;

    arena.push(Node {
        state: state.clone(),
        parent: usize::MAX,
        mv: Move::Draw,
        g: 0,
    });
    heap.push(Item {
        score: evaluate(state) as i64 * 1000,
        g: 0,
        index: 0,
    });
    visited.insert(state.canonical_key(), 0);

    let mut expanded = 0usize;
    let mut timed_out = false;
    let mut limit_hit = false;

    while let Some(item) = heap.pop() {
        let node_index = item.index;
        if arena[node_index].state.is_won() {
            return SolveResult {
                solution: Some(reconstruct(&arena, node_index)),
                expanded,
                generated,
                elapsed_ms: started.elapsed().as_millis(),
                exhausted: false,
                timed_out: false,
            };
        }
        expanded += 1;
        if expanded >= config.max_nodes {
            limit_hit = true;
            break;
        }
        if expanded % 512 == 0 && started.elapsed().as_millis() >= config.max_ms {
            timed_out = true;
            break;
        }

        let g = arena[node_index].g;
        let mut children: Vec<(i64, u32, Move, State)> = Vec::with_capacity(32);
        for mv in legal_moves(&arena[node_index].state) {
            let Some(next) = apply(&arena[node_index].state, &mv) else {
                continue;
            };
            generated += 1;
            let next_g = g + 1;
            let key = next.canonical_key();
            if let Some(&best) = visited.get(&key) {
                if best <= next_g {
                    continue;
                }
            }
            visited.insert(key, next_g);
            let h = evaluate(&next) as i64;
            children.push((h * 1000 - next_g as i64 * 12, next_g, mv, next));
        }

        children.sort_by(|a, b| b.0.cmp(&a.0));
        for (score, next_g, mv, next) in children {
            let child_index = arena.len();
            arena.push(Node {
                state: next,
                parent: node_index,
                mv,
                g: next_g,
            });
            heap.push(Item {
                score,
                g: next_g,
                index: child_index,
            });
        }

        if arena.len() > 1_500_000 {
            limit_hit = true;
            break;
        }
    }

    let exhausted = heap.is_empty() && !timed_out && !limit_hit;
    SolveResult {
        solution: None,
        expanded,
        generated,
        elapsed_ms: started.elapsed().as_millis(),
        exhausted,
        timed_out,
    }
}

/// Convenience: solve and replay-check the returned solution.
pub fn verify(state: &State, config: SolveConfig) -> (SolveResult, bool) {
    let result = solve(state, config);
    let mut replay_ok = false;
    if let Some(moves) = &result.solution {
        replay_ok = crate::moves::replay(state, moves).is_ok();
    }
    (result, replay_ok)
}

/// How many hidden cards cover an Ace or a 2, a simple difficulty signal.
pub fn buried_low_cards(state: &State) -> i32 {
    let mut total = 0;
    for column in &state.columns {
        for (index, &c) in column.iter().enumerate() {
            if rank(c) <= 2 {
                total += (column.len() - index - 1) as i32;
            } else if rank(c) == KING && index + 1 < column.len() {
                total += 1;
            }
        }
    }
    total
}

/// A quick check whether a card sits in a run that cannot move at all.
pub fn is_dead_card(state: &State, column: usize, card: Card) -> bool {
    if rank(card) == KING {
        return false;
    }
    let cards = &state.columns[column];
    !cards.iter().any(|&c| crate::cards::can_stack(card, c))
}
