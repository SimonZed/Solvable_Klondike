//! The verified deal pool, its list of won deals and its background worker.
//!
//! No deal enters the pool without a solution found by the solver and replayed
//! to a win. A pool item stores that solution, so a deal can be re-verified
//! instantly when it is offered.
//!
//! A deal leaves the pool when the player wins it, and only then: starting,
//! losing, abandoning or restarting a deal keeps it available. (An item whose
//! stored solution no longer replays is also dropped, as a safety check.) Won
//! deals are remembered by number and draw mode, and `insert` refuses them, so
//! neither the starter pack imported at each launch, nor the worker, nor a deal
//! requested by number can put one back. The same number in the other draw mode
//! is a different deal and is not affected.
//!
//! The worker runs for as long as the application does. It solves new numbered
//! deals while a level is below its target in `POOL_TARGETS`, and idles when
//! every target is met, until a won deal leaves a gap to fill.
//!
//! `reset` forgets the won deals and puts the starter pack back; the worker
//! then fills the pool again.
//!
//! The pool and the list of won deals are saved together in `pool.json`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::deals::{seed_from_number, Deal};
use crate::difficulty::{self, Difficulty};
use crate::moves::{decode_solution, encode_solution, replay, Move};
use crate::solver::{solve, SolveConfig};
use crate::state::{normalize_draw, State, DRAW_ONE, DRAW_THREE};

pub const POOL_TARGETS: [[usize; 5]; 2] = [
    [6, 8, 8, 6, 4], // draw one
    [5, 6, 6, 5, 3], // draw three
];

pub const STARTER_JSON: &str = include_str!("starter_deals.json");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PoolItem {
    pub number: u64,
    pub draw: u8,
    pub level: u8,
    pub score: u32,
    pub expanded: u32,
    pub solution_length: u32,
    pub solution: String,
    #[serde(default)]
    pub source: String,
}

impl PoolItem {
    pub fn moves(&self) -> Result<Vec<Move>, String> {
        decode_solution(&self.solution)
    }

    pub fn state(&self) -> Result<State, String> {
        Deal::numbered(self.number, self.draw)?.initial_state()
    }

    /// Replay the stored solution; this is the last check before offering it.
    pub fn verify(&self) -> bool {
        match (self.state(), self.moves()) {
            (Ok(state), Ok(moves)) => {
                !moves.is_empty() && replay(&state, &moves).is_ok()
            }
            _ => false,
        }
    }

    pub fn difficulty(&self) -> Difficulty {
        Difficulty {
            score: self.score,
            level: self.level.max(1).min(5),
        }
    }

    pub fn label(&self) -> String {
        format!("Solvable deal #{}", self.number)
    }
}

/// A deal the player has won. The draw mode is part of its identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WonDeal {
    pub number: u64,
    pub draw: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pool {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_next_number")]
    pub next_number: u64,
    #[serde(default)]
    pub items: Vec<PoolItem>,
    /// Deals already won; they never return to `items`.
    #[serde(default)]
    pub won: Vec<WonDeal>,
    #[serde(skip)]
    pub dirty: bool,
}

fn default_version() -> u32 {
    1
}
fn default_next_number() -> u64 {
    2024
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            version: 1,
            next_number: default_next_number(),
            items: Vec::new(),
            won: Vec::new(),
            dirty: false,
        }
    }
}

impl Pool {
    pub fn load_or_default() -> Self {
        let path = pool_path();
        let mut pool = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Pool>(&text).unwrap_or_else(|_| {
                // Keep the unreadable file: the next save would overwrite it.
                let _ = fs::copy(&path, path.with_extension("json.bak"));
                Pool::default()
            }),
            Err(_) => Pool::default(),
        };
        pool.items.retain(|item| item.verify());
        pool.import_starter();
        pool.dirty = true;
        pool
    }

    pub fn import_starter(&mut self) {
        let mut starter: Vec<PoolItem> = serde_json::from_str(STARTER_JSON).unwrap_or_default();
        starter.retain(|item| item.verify());
        for item in starter {
            self.insert(item);
        }
    }

    /// Go back to the pool of a first launch: starter deals only, no won deals
    /// and the first deal number for the worker. Does not write to the disk.
    pub fn reset(&mut self) {
        *self = Pool::default();
        self.import_starter();
        self.dirty = true;
    }

    pub fn contains(&self, number: u64, draw: u8) -> bool {
        self.items
            .iter()
            .any(|item| item.number == number && item.draw == normalize_draw(draw))
    }

    pub fn remove(&mut self, number: u64, draw: u8) {
        let draw = normalize_draw(draw);
        self.items
            .retain(|item| !(item.number == number && item.draw == draw));
        self.dirty = true;
    }

    pub fn is_won(&self, number: u64, draw: u8) -> bool {
        let draw = normalize_draw(draw);
        self.won
            .iter()
            .any(|deal| deal.number == number && deal.draw == draw)
    }

    /// Record a won deal and take it out of the pool. Returns false, and
    /// changes nothing, when the win was already recorded.
    pub fn mark_won(&mut self, number: u64, draw: u8) -> bool {
        if self.is_won(number, draw) {
            return false;
        }
        self.won.push(WonDeal {
            number,
            draw: normalize_draw(draw),
        });
        self.remove(number, draw);
        true
    }

    /// Add a deal whose solution replays. A deal already in the pool, or
    /// already won, is refused.
    pub fn insert(&mut self, item: PoolItem) -> bool {
        if self.is_won(item.number, item.draw) {
            return false;
        }
        if !item.verify() {
            return false;
        }
        if self.contains(item.number, item.draw) {
            return false;
        }
        self.items.push(item);
        self.dirty = true;
        true
    }

    pub fn count(&self, draw: u8, level: u8) -> usize {        let draw = normalize_draw(draw);
        self.items
            .iter()
            .filter(|item| item.draw == draw && item.level == level)
            .count()
    }

    pub fn counts(&self, draw: u8) -> [usize; 5] {
        let mut counts = [0usize; 5];
        for level in 1..=5u8 {
            counts[(level - 1) as usize] = self.count(draw, level);
        }
        counts
    }

    /// The draw mode of the level furthest below its target, or nothing when
    /// every target is met.
    pub fn most_needed_draw(&self) -> Option<u8> {
        let mut best: Option<(u8, usize)> = None;
        for (targets, draw) in POOL_TARGETS.iter().zip([DRAW_ONE, DRAW_THREE]) {
            for (want, have) in targets.iter().zip(self.counts(draw)) {
                let deficit = want.saturating_sub(have);
                if deficit > best.map_or(0, |(_, most)| most) {
                    best = Some((draw, deficit));
                }
            }
        }
        best.map(|(draw, _)| draw)
    }

    pub fn total(&self) -> usize {
        self.items.len()
    }

    pub fn pick(&self, draw: u8, level: u8, cursor: usize) -> Option<PoolItem> {
        let draw = normalize_draw(draw);
        let mut matches: Vec<&PoolItem> = self
            .items
            .iter()
            .filter(|item| item.draw == draw && item.level == level)
            .collect();
        if matches.is_empty() {
            // Fall back to any verified deal of the same draw mode.
            matches = self.items.iter().filter(|item| item.draw == draw).collect();
        }
        if matches.is_empty() {
            return None;
        }
        matches.sort_by_key(|item| item.score);
        let index = cursor % matches.len();
        Some(matches[index].clone())
    }

    /// Like `pick`, but never falls back to another level.
    pub fn pick_exact(&self, draw: u8, level: u8, cursor: usize) -> Option<PoolItem> {
        let draw = normalize_draw(draw);
        let mut matches: Vec<&PoolItem> = self
            .items
            .iter()
            .filter(|item| item.draw == draw && item.level == level)
            .collect();
        if matches.is_empty() {
            return None;
        }
        matches.sort_by_key(|item| item.score);
        Some(matches[cursor % matches.len()].clone())
    }

    pub fn any(&self, draw: u8) -> Option<PoolItem> {
        self.items
            .iter()
            .filter(|item| item.draw == normalize_draw(draw))
            .min_by_key(|item| item.score)
            .cloned()
    }

    pub fn save(&mut self) {
        let path = pool_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, text).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
        self.dirty = false;
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("SolvableKlondike");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("solvable-klondike");
    }
    PathBuf::from("data")
}

pub fn pool_path() -> PathBuf {
    data_dir().join("pool.json")
}

pub fn profile_path() -> PathBuf {
    data_dir().join("profile.json")
}

pub struct WorkerHandle {
    pub stop: Arc<AtomicBool>,
    pub pool: Arc<Mutex<Pool>>,
}

impl WorkerHandle {
    pub fn stop_now(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How long the worker sleeps before it looks at a full pool again.
const IDLE_WAIT: Duration = Duration::from_millis(500);

/// Start the background verifier. It adds solved deals while a level is below
/// its target, idles without holding the pool lock when every target is met,
/// and runs until its stop flag is set.
pub fn start_worker(pool: Arc<Mutex<Pool>>) -> WorkerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let pool_thread = pool.clone();
    thread::Builder::new()
        .name("deal-verifier".into())
        .spawn(move || {
            let config = SolveConfig {
                max_nodes: 200_000,
                max_ms: 4_000,
            };
            while !stop_thread.load(Ordering::Relaxed) {
                // Pick the draw mode with the largest deficit. The lock is
                // released at the end of this statement, before any sleep.
                let needed = pool_thread.lock().unwrap().most_needed_draw();
                let Some(draw) = needed else {
                    thread::sleep(IDLE_WAIT);
                    continue;
                };

                let number = {
                    let mut guard = pool_thread.lock().unwrap();
                    let number = guard.next_number;
                    guard.next_number = if number >= 1_000_000 { 1 } else { number + 1 };
                    if guard.is_won(number, draw) {
                        continue;
                    }
                    number
                };

                let state = match Deal::numbered(number, draw).and_then(|d| d.initial_state()) {
                    Ok(state) => state,
                    Err(_) => continue,
                };
                let result = solve(&state, config);
                let Some(moves) = result.solution else {
                    continue;
                };
                if replay(&state, &moves).is_err() {
                    continue;
                }
                let difficulty = difficulty::score(&state, result.expanded, moves.len());
                let level = difficulty.level;
                let item = PoolItem {
                    number,
                    draw,
                    level,
                    score: difficulty.score,
                    expanded: result.expanded.min(u32::MAX as usize) as u32,
                    solution_length: moves.len() as u32,
                    solution: encode_solution(&moves),
                    source: "worker".into(),
                };
                let mut guard = pool_thread.lock().unwrap();
                // Keep the deal only if its own level is still short.
                let draw_index = usize::from(draw != 1);
                if guard.count(draw, level) < POOL_TARGETS[draw_index][usize::from(level - 1)]
                    && guard.insert(item)
                {
                    guard.save();
                }
                // Be kind to the machine while the player is using it.
                thread::sleep(Duration::from_millis(15));
            }
        })
        .ok();

    WorkerHandle { stop, pool }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Verify an arbitrary state and return a pool item when a solution is found.
pub fn verify_state(
    state: &State,
    number: u64,
    config: SolveConfig,
) -> Result<PoolItem, String> {
    let result = solve(state, config);
    let moves = result
        .solution
        .ok_or_else(|| "No solution found within the search budget.".to_string())?;
    replay(state, &moves)?;
    let difficulty = difficulty::score(state, result.expanded, moves.len());
    Ok(PoolItem {
        number,
        draw: state.draw,
        level: difficulty.level,
        score: difficulty.score,
        expanded: result.expanded.min(u32::MAX as usize) as u32,
        solution_length: moves.len() as u32,
        solution: encode_solution(&moves),
        source: "single".into(),
    })
}

/// Seed of a numbered pool deal, kept here so other modules do not need to
/// know how numbering is derived.
pub fn seed_for(item: &PoolItem) -> u64 {
    seed_from_number(item.number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_deals_are_solvable() {
        let items: Vec<PoolItem> = serde_json::from_str(STARTER_JSON).unwrap();
        assert!(!items.is_empty(), "starter deals must be present");
        for item in items.iter().take(8) {
            assert!(item.verify(), "starter deal {} must replay", item.number);
        }
    }

    fn starter_items() -> Vec<PoolItem> {
        serde_json::from_str(STARTER_JSON).unwrap()
    }

    #[test]
    fn winning_removes_the_deal_and_records_it_once() {
        let mut pool = Pool::default();
        pool.import_starter();
        let total = pool.total();
        let item = pool.items[0].clone();
        pool.dirty = false;

        assert!(pool.mark_won(item.number, item.draw));
        assert!(pool.dirty);
        assert!(!pool.contains(item.number, item.draw));
        assert_eq!(pool.total(), total - 1);

        assert!(!pool.mark_won(item.number, item.draw));
        assert_eq!(pool.won.len(), 1);
        assert_eq!(pool.total(), total - 1);
    }

    #[test]
    fn a_won_starter_deal_does_not_come_back_after_a_reload() {
        let mut pool = Pool::default();
        pool.import_starter();
        let total = pool.total();
        let item = pool.items[0].clone();
        pool.mark_won(item.number, item.draw);

        // The same steps as a save and a launch, without touching the disk.
        let text = serde_json::to_string(&pool).unwrap();
        let mut reloaded: Pool = serde_json::from_str(&text).unwrap();
        reloaded.import_starter();
        assert!(reloaded.is_won(item.number, item.draw));
        assert!(!reloaded.contains(item.number, item.draw));
        assert_eq!(reloaded.total(), total - 1);
    }

    #[test]
    fn insert_refuses_a_won_deal() {
        let item = starter_items().remove(0);
        let mut pool = Pool::default();
        assert!(pool.mark_won(item.number, item.draw));
        assert!(!pool.insert(item));
        assert_eq!(pool.total(), 0);
    }

    #[test]
    fn winning_in_one_draw_mode_leaves_the_other_alone() {
        let item = starter_items().remove(0);
        let other = if item.draw == DRAW_ONE { DRAW_THREE } else { DRAW_ONE };
        let mut pool = Pool::default();
        assert!(pool.insert(item.clone()));
        assert!(pool.mark_won(item.number, other));
        assert!(pool.contains(item.number, item.draw));
        assert!(!pool.is_won(item.number, item.draw));
    }

    #[test]
    fn a_pool_saved_without_won_deals_still_loads() {
        let item = serde_json::to_string(&starter_items()[0]).unwrap();
        let text = format!(r#"{{"version":1,"next_number":3000,"items":[{item}]}}"#);
        let pool: Pool = serde_json::from_str(&text).unwrap();
        assert_eq!(pool.next_number, 3000);
        assert_eq!(pool.total(), 1);
        assert!(pool.won.is_empty());
    }

    #[test]
    fn a_reset_restores_the_starter_pool() {
        let mut fresh = Pool::default();
        fresh.import_starter();

        let mut pool = fresh.clone();
        let won = pool.items[0].clone();
        pool.mark_won(won.number, won.draw);
        // Stands for a deal the worker added.
        let mut extra = pool.items[0].clone();
        extra.number = 999_999;
        pool.items.push(extra);
        pool.next_number = 5000;
        pool.dirty = false;

        pool.reset();
        assert!(pool.dirty);
        assert!(pool.won.is_empty());
        assert!(pool.contains(won.number, won.draw));
        assert_eq!(pool.next_number, fresh.next_number);
        let keys = |pool: &Pool| -> Vec<(u64, u8)> {
            pool.items.iter().map(|item| (item.number, item.draw)).collect()
        };
        assert_eq!(keys(&pool), keys(&fresh));
    }

    #[test]
    fn a_win_in_a_full_pool_asks_for_a_replacement() {
        // Only counts matter here, so the items need no real solution.
        let mut pool = Pool::default();
        let mut number = 0;
        for (targets, draw) in POOL_TARGETS.iter().zip([DRAW_ONE, DRAW_THREE]) {
            for (level, want) in (1u8..).zip(targets) {
                for _ in 0..*want {
                    number += 1;
                    pool.items.push(PoolItem {
                        number,
                        draw,
                        level,
                        score: 0,
                        expanded: 0,
                        solution_length: 0,
                        solution: String::new(),
                        source: String::new(),
                    });
                }
            }
        }
        assert_eq!(pool.most_needed_draw(), None);
        // The last item is a draw-three deal.
        assert!(pool.mark_won(number, DRAW_THREE));
        assert_eq!(pool.most_needed_draw(), Some(DRAW_THREE));
    }
}
