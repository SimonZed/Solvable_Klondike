//! Solvable Klondike: a Klondike solitaire game where every deal is solvable.
//!
//! This file is the desktop application: the window, the game in progress
//! (moves, undo and redo, restart, win detection), the board layout, painting
//! and input, the sidebar with the deal summary, the valid moves (a click on
//! their panel shows them on the board) and the deal status,
//! and the New deal, Statistics, Settings, Restart and Reset confirmation and Win dialogs.
//! The Tutorial dialog is in `tutorial.rs` and the music player in `audio.rs`.
//! The rules, solver, deal pool, statistics, theme and the music itself live in the library modules.
//!
//! Deals come from the pool of verified deals, or are solved on request in a
//! background thread. When a deal is won, with or without the walkthrough, it
//! is retired from the pool and the pool is saved at once; a deal that is
//! started, lost, abandoned or restarted stays in the pool. A won deal can
//! still be played again by entering its number. The Settings dialog shows how
//! full the pool is; its options scroll when the window is too short.
//!
//! The deal status tells whether the position on the board can still be won. A
//! background thread works it out after each change, and stops when the position
//! changes again. The status under the board only says "In play" or "Won".
//!
//! The game in progress is saved after every move and on closing, with its undo
//! history and playing time, and resumes at the next launch. A won game is not:
//! the next launch starts a new deal.
//!
//! Settings has two separate resets, each with its own confirmation. "Reset
//! preferences" restores the default theme, auto-play, card animation, both sidebar panels, music, draw
//! mode and level, and touches nothing else. "Reset all progress" erases the won
//! deals, statistics and recent games, puts the pool back to the starter deals,
//! drops the game in progress without recording it and starts a new deal; it
//! keeps the preferences.

// Release builds run without a console window; debug builds keep it for messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod tutorial;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use solvable_klondike::cards;
use solvable_klondike::deals::{new_random_seed, Deal};
use solvable_klondike::difficulty::{level_blurb, level_name};
use solvable_klondike::moves::{
    apply, auto_play, describe_move, is_legal, legal_moves, replay, Move,
};
use solvable_klondike::outlook::{analyse, rewound, Outlook, MAX_POSITIONS};
use solvable_klondike::pool::{start_worker, Pool, PoolItem, WorkerHandle, POOL_TARGETS};
use solvable_klondike::saved_game::{saved_game_path, SavedGame};
use solvable_klondike::solver::{solve, SolveConfig, SolveResult};
use solvable_klondike::state::{State, DRAW_ONE, DRAW_THREE, TABLEAU_COLUMNS};
use solvable_klondike::stats::{Profile, Settings};
use solvable_klondike::theme::{self, Palette};
use solvable_klondike::tunes::TUNES;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 620.0])
            .with_min_inner_size([1000.0, 580.0])
            .with_position([40.0, 40.0])
            .with_title("Solvable Klondike")
            .with_icon(std::sync::Arc::new(app_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "Solvable Klondike",
        options,
        Box::new(|cc| Ok(Box::new(KlondikeApp::new(cc)))),
    )
}

fn app_icon() -> egui::IconData {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 - 32.0;
            let fy = y as f32 - 32.0;
            let radius = (fx * fx + fy * fy).sqrt();
            let index = ((y * size + x) * 4) as usize;
            if radius <= 31.0 {
                rgba[index] = 0x0f;
                rgba[index + 1] = 0x38;
                rgba[index + 2] = 0x2a;
                rgba[index + 3] = 255;
            }
            if (radius - 28.0).abs() < 1.6 {
                rgba[index] = 0xef;
                rgba[index + 1] = 0xd9;
                rgba[index + 2] = 0xa7;
                rgba[index + 3] = 255;
            }
            // A spade-like gold diamond with a short stem.
            let diamond = (fx.abs() / 13.0) + (fy.abs() / 15.0) <= 1.0;
            let stem = x >= 29 && x <= 35 && y >= 39 && y <= 51;
            if (diamond && fy <= 6.0) || stem {
                rgba[index] = 0xef;
                rgba[index + 1] = 0xd9;
                rgba[index + 2] = 0xa7;
                rgba[index + 3] = 255;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NewDealTab {
    ByLevel,
    Numbered,
    Random,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modal {
    None,
    NewDeal,
    Stats,
    Settings,
    Tutorial,
    ConfirmRestart,
    ConfirmReset(ResetKind),
    Win,
}

/// The two independent resets offered in the Settings dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResetKind {
    Progress,
    Preferences,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Column { column: usize, count: usize },
    Waste,
    Foundation(usize),
}

#[derive(Clone)]
struct HistoryEntry {
    before: State,
    after: State,
}

struct Game {
    state: State,
    initial: State,
    /// The deal number, or 0 for a position that is not a numbered deal.
    number: u64,
    label: String,
    source: String,
    level: u8,
    score: u32,
    solution_length: u32,
    history: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    selected: Option<Selection>,
    /// Playing time from earlier launches, before `started`.
    earlier_seconds: u64,
    started: Instant,
    ended: Option<u64>,
    won: bool,
    recorded: bool,
    /// The player did something in this deal; leaving it then counts as a loss.
    touched: bool,
    walkthrough_used: bool,
}

impl Game {
    fn new(item: &PoolItem, state: State) -> Option<Game> {
        let moves = item.moves().ok()?;
        replay(&state, &moves).ok()?;
        let label = item.label();
        let source = format!("Solvable · deal #{}", item.number);
        Some(Game {
            initial: state.clone(),
            state,
            number: item.number,
            label,
            source,
            level: item.level.clamp(1, 5),
            score: item.score,
            solution_length: item.solution_length,
            history: Vec::new(),
            redo: Vec::new(),
            selected: None,
            earlier_seconds: 0,
            started: Instant::now(),
            ended: None,
            won: false,
            recorded: false,
            touched: false,
            walkthrough_used: false,
        })
    }

    /// What to write to the disk, or nothing when the game is won.
    fn to_saved(&self) -> Option<SavedGame> {
        if self.won {
            return None;
        }
        // Each entry starts where the previous one ends, so the positions form
        // one line: the played moves, then the undone ones, next redo first.
        let mut positions = vec![self.initial.clone()];
        positions.extend(self.history.iter().map(|entry| entry.after.clone()));
        positions.extend(self.redo.iter().rev().map(|entry| entry.after.clone()));
        Some(SavedGame {
            number: self.number,
            label: self.label.clone(),
            source: self.source.clone(),
            level: self.level,
            score: self.score,
            solution_length: self.solution_length,
            positions,
            current: self.history.len(),
            seconds: self.elapsed(),
            recorded: self.recorded,
            touched: self.touched,
            walkthrough_used: self.walkthrough_used,
        })
    }

    /// Rebuild a game from a validated save. The clock starts again from the
    /// saved playing time.
    fn from_saved(saved: SavedGame) -> Game {
        let mut history: Vec<HistoryEntry> = saved
            .positions
            .windows(2)
            .map(|pair| HistoryEntry {
                before: pair[0].clone(),
                after: pair[1].clone(),
            })
            .collect();
        let mut redo = history.split_off(saved.current);
        redo.reverse();
        Game {
            state: saved.positions[saved.current].clone(),
            initial: saved.positions[0].clone(),
            number: saved.number,
            label: saved.label,
            source: saved.source,
            level: saved.level.clamp(1, 5),
            score: saved.score,
            solution_length: saved.solution_length,
            history,
            redo,
            selected: None,
            earlier_seconds: saved.seconds,
            started: Instant::now(),
            ended: None,
            won: false,
            recorded: saved.recorded,
            touched: saved.touched,
            walkthrough_used: saved.walkthrough_used,
        }
    }

    fn elapsed(&self) -> u64 {
        self.ended
            .unwrap_or_else(|| self.earlier_seconds + self.started.elapsed().as_secs())
    }

    fn play(&mut self, mv: Move, safe_autoplay: bool) -> bool {
        if self.won || self.ended.is_some() || !is_legal(&self.state, &mv) {
            return false;
        }
        self.selected = None;
        self.touched = true;
        let before = self.state.clone();
        let Some(after) = apply(&before, &mv) else {
            return false;
        };
        self.state = after;
        // A card brought back from the foundation must stay on the tableau long
        // enough to be used.
        if safe_autoplay && !matches!(mv, Move::FoundationToColumn { .. }) {
            let (next, autos) = auto_play(&self.state);
            if !autos.is_empty() {
                self.state = next;
            }
        }
        self.history.push(HistoryEntry {
            before,
            after: self.state.clone(),
        });
        self.redo.clear();
        if self.state.is_won() {
            self.won = true;
            self.ended = Some(self.elapsed());
        }
        true
    }

    fn undo(&mut self) -> bool {
        let Some(entry) = self.history.pop() else {
            return false;
        };
        self.state = entry.before.clone();
        self.redo.push(entry);
        self.ended = None;
        self.won = false;
        self.selected = None;
        true
    }

    fn redo(&mut self) -> bool {
        let Some(entry) = self.redo.pop() else {
            return false;
        };
        self.state = entry.after.clone();
        self.history.push(entry);
        self.selected = None;
        if self.state.is_won() {
            self.won = true;
            self.ended = Some(self.elapsed());
        }
        true
    }

    fn restart(&mut self) {
        self.state = self.initial.clone();
        self.history.clear();
        self.redo.clear();
        self.selected = None;
        self.earlier_seconds = 0;
        self.started = Instant::now();
        self.ended = None;
        self.won = false;
        self.walkthrough_used = false;
    }
}

/// Take a won game's deal out of the pool. Returns true when the pool changed
/// and must be saved. A game in progress, a position without a deal number and
/// a win that is already recorded change nothing.
fn retire_won_deal(pool: &mut Pool, game: &Game) -> bool {
    game.won && game.number > 0 && pool.mark_won(game.number, game.state.draw)
}

struct PendingDeal {
    rx: Receiver<Result<DealOutcome, String>>,
}

struct DealOutcome {
    item: PoolItem,
    state: State,
}

struct SolveJob {
    rx: Receiver<(State, SolveResult)>,
}

/// Whether the positions of the current deal can still be won. Each answer comes
/// from a background search, or from what is known of the positions before and
/// after it, and is kept for the next undo, redo or restart.
#[derive(Default)]
struct OutlookWatch {
    known: HashMap<State, Outlook>,
    job: Option<OutlookJob>,
}

struct OutlookJob {
    state: State,
    rx: Receiver<Outlook>,
    cancel: Arc<AtomicBool>,
}

impl Drop for OutlookJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl OutlookWatch {
    /// The answer for the position on the board, or `None` while it is being
    /// worked out; `ctx` is then repainted when the answer is ready.
    fn answer(&mut self, game: &Game, ctx: &egui::Context) -> Option<Outlook> {
        let state = rewound(&game.state);
        let mut answer = self.known.get(&state).copied();
        if matches!(answer, None | Some(Outlook::Uncertain)) {
            answer = self.deduce(game).or(answer);
        }
        if answer.is_none() {
            answer = self.search(&state, ctx);
        }
        if let Some(outlook) = answer {
            self.job = None;
            self.known.insert(state, outlook);
        }
        answer
    }

    /// Every deal is solved before it is offered, nothing leads out of a blocked
    /// position, and a position that leads to a winnable one is winnable.
    fn deduce(&self, game: &Game) -> Option<Outlook> {
        let is = |state: &State, outlook| self.known.get(&rewound(state)) == Some(&outlook);
        if game.state == game.initial
            || game.redo.iter().any(|entry| is(&entry.after, Outlook::Winnable))
        {
            Some(Outlook::Winnable)
        } else if game.history.iter().any(|entry| is(&entry.before, Outlook::Blocked)) {
            Some(Outlook::Blocked)
        } else {
            None
        }
    }

    fn search(&mut self, state: &State, ctx: &egui::Context) -> Option<Outlook> {
        if let Some(job) = self.job.as_ref().filter(|job| job.state == *state) {
            return match job.rx.try_recv() {
                Ok(outlook) => Some(outlook),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Outlook::Uncertain),
            };
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (position, stop, ctx) = (state.clone(), cancel.clone(), ctx.clone());
        thread::spawn(move || {
            if let Some(outlook) = analyse(&position, MAX_POSITIONS, &stop) {
                let _ = tx.send(outlook);
                ctx.request_repaint();
            }
        });
        // Most answers take a few milliseconds: waiting for them avoids a flash
        // of "Checking" at each move.
        let quick = rx.recv_timeout(Duration::from_millis(12)).ok();
        self.job = Some(OutlookJob { state: state.clone(), rx, cancel });
        quick
    }
}

#[derive(Clone)]
struct Toast {
    text: String,
    kind: ToastKind,
    at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Good,
    Info,
    Warn,
}

struct KlondikeApp {
    profile: Profile,
    pool: Arc<Mutex<Pool>>,
    worker: Option<WorkerHandle>,
    game: Option<Game>,
    modal: Modal,
    new_deal_tab: NewDealTab,
    new_level: u8,
    new_draw: u8,
    number_text: String,
    new_deal_error: Option<String>,
    pending_deal: Option<PendingDeal>,
    solve_job: Option<SolveJob>,
    pool_cursor: usize,
    toasts: Vec<Toast>,
    last_dark: bool,
    drag_pos: Option<Pos2>,
    /// The position whose valid moves are shown on the board. Any other
    /// position hides them.
    moves_shown_for: Option<State>,
    outlook: OutlookWatch,
    tutorial: tutorial::Place,
    music: audio::Music,
}

impl KlondikeApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply_fonts(&cc.egui_ctx);
        let profile = Profile::load();
        theme::apply_visuals(&cc.egui_ctx, &profile.settings);
        if let Some(monitor) = cc.egui_ctx.input(|input| input.viewport().monitor_size) {
            let height = (monitor.y - 260.0).clamp(600.0, 820.0);
            let width = (monitor.x - 80.0).clamp(1000.0, 1280.0);
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(width, height)));
        }
        cc.egui_ctx.style_mut(|style| {
            style.spacing.item_spacing = Vec2::new(8.0, 8.0);
            style.spacing.button_padding = Vec2::new(10.0, 5.0);
        });
        let pool = Arc::new(Mutex::new(Pool::load_or_default()));
        let worker = Some(start_worker(pool.clone()));
        let mut app = Self {
            last_dark: profile.settings.dark,
            new_level: profile.settings.level.clamp(1, 5),
            new_draw: profile.settings.draw,
            profile,
            pool,
            worker,
            game: None,
            modal: Modal::None,
            new_deal_tab: NewDealTab::ByLevel,
            number_text: String::new(),
            new_deal_error: None,
            pending_deal: None,
            solve_job: None,
            // A random start, so each launch does not deal the same cards.
            pool_cursor: (new_random_seed() >> 32) as usize,
            toasts: Vec::new(),
            drag_pos: None,
            moves_shown_for: None,
            outlook: OutlookWatch::default(),
            tutorial: tutorial::Place::default(),
            music: audio::Music::new(),
        };
        if let Some(saved) = SavedGame::load(&saved_game_path()) {
            app.game = Some(Game::from_saved(saved));
            app.toast("Your game was resumed.", ToastKind::Info);
        } else if !app.start_pool_deal() {
            app.request_new_deal(DealRequest::Level {
                level: app.new_level,
                draw: app.new_draw,
            });
        }
        app
    }

    /// Write the game in progress to the disk, or remove the saved one when
    /// there is nothing to resume.
    fn save_game(&self) {
        let path = saved_game_path();
        match self.game.as_ref().and_then(Game::to_saved) {
            Some(saved) => saved.save(&path),
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast {
            text: text.into(),
            kind,
            at: Instant::now(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn start_pool_deal(&mut self) -> bool {
        let draw = self.profile.settings.draw;
        let level = self.profile.settings.level.clamp(1, 5);
        let mut guard = self.pool.lock().unwrap();
        for _ in 0..6 {
            let Some(item) = guard.pick(draw, level, self.pool_cursor) else {
                return false;
            };
            self.pool_cursor = self.pool_cursor.wrapping_add(1);
            if !item.verify() {
                guard.remove(item.number, item.draw);
                continue;
            }
            let state = match item.state() {
                Ok(state) => state,
                Err(_) => {
                    guard.remove(item.number, item.draw);
                    continue;
                }
            };
            drop(guard);
            self.begin_game(item, state);
            return true;
        }
        false
    }

    /// Erase the won deals, the statistics and the recent games, refill the pool
    /// from the starter pack and start a new deal. Preferences are kept.
    fn reset_progress(&mut self) {
        // Dropped first: a deal still being checked must not arrive after the
        // reset, and the game in progress must not be recorded as a loss.
        self.pending_deal = None;
        self.game = None;
        self.save_game();
        {
            let mut pool = self.pool.lock().unwrap();
            pool.reset();
            pool.save();
        }
        self.profile.reset_statistics();
        self.profile.save();
        self.modal = Modal::None;

        // Starting a deal stores its level and draw mode as the defaults. The
        // starter pack may lack the preferred level, so put the choice back.
        let (level, draw) = (self.profile.settings.level, self.profile.settings.draw);
        if self.start_pool_deal() {
            self.profile.settings.level = level;
            self.profile.settings.draw = draw;
            self.profile.save();
        } else {
            self.request_new_deal(DealRequest::Level { level, draw });
        }
        self.toast("All progress was reset.", ToastKind::Info);
    }

    /// Put every preference back to its default and go back to the settings.
    /// The statistics, the pool, the won deals and the current game are kept.
    /// `update` applies the default theme on the next frame.
    fn reset_preferences(&mut self) {
        self.profile.reset_settings();
        self.profile.save();
        self.new_level = self.profile.settings.level;
        self.new_draw = self.profile.settings.draw;
        self.modal = Modal::Settings;
        self.toast("Preferences are back to their defaults.", ToastKind::Info);
    }

    fn begin_game(&mut self, item: PoolItem, state: State) {
        if let Some(old) = &mut self.game {
            if old.touched && !old.recorded && !old.won && old.ended.is_none() {
                old.recorded = true;
                let label = old.label.clone();
                let (level, seconds) = (old.level, old.elapsed());
                self.profile.record(false, level, seconds, label);
            }
        }
        let Some(game) = Game::new(&item, state) else {
            self.toast("That deal failed its final check and was set aside.", ToastKind::Warn);
            return;
        };
        let level = game.level;
        let label = game.label.clone();
        self.game = Some(game);
        self.outlook = OutlookWatch::default();
        self.save_game();
        self.modal = Modal::None;
        self.new_deal_error = None;
        self.profile.settings.level = level;
        self.profile.settings.draw = item.draw;
        self.profile.save();
        self.toast(format!("{} · solvable", label), ToastKind::Good);
    }

    fn request_new_deal(&mut self, request: DealRequest) {
        if self.pending_deal.is_some() {
            return;
        }
        self.new_deal_error = None;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(create_deal(request));
        });
        self.pending_deal = Some(PendingDeal { rx });
    }

    fn poll_deal(&mut self) {
        let Some(pending) = &self.pending_deal else {
            return;
        };
        match pending.rx.try_recv() {
            Ok(result) => {
                self.pending_deal = None;
                match result {
                    Ok(outcome) => {
                        if outcome.item.number > 0 {
                            let mut guard = self.pool.lock().unwrap();
                            guard.insert(outcome.item.clone());
                            guard.save();
                        }
                        self.begin_game(outcome.item, outcome.state);
                    }
                    Err(error) => {
                        self.new_deal_error = Some(error);
                        if self.game.is_none() {
                            self.modal = Modal::NewDeal;
                        }
                        self.toast("That deal could not be verified.", ToastKind::Warn);
                    }
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending_deal = None;
                self.new_deal_error = Some("The verifier stopped unexpectedly.".into());
            }
        }
    }

    fn poll_solve(&mut self) {
        let Some(job) = &self.solve_job else {
            return;
        };
        match job.rx.try_recv() {
            Ok((state, _result)) => {
                self.solve_job = None;
                let _ = state;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.solve_job = None;
            }
        }
    }

    fn handle_win(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.won {
            return;
        }
        {
            let mut pool = self.pool.lock().unwrap();
            if retire_won_deal(&mut pool, game) {
                pool.save();
            }
        }
        if game.recorded {
            return;
        }
        game.recorded = true;
        let walkthrough = game.walkthrough_used;
        let label = game.label.clone();
        let (level, seconds) = (game.level, game.elapsed());
        if !walkthrough {
            self.profile.record(true, level, seconds, label);
        }
        if self.modal == Modal::None {
            self.modal = Modal::Win;
        }
    }

    fn handle_hit(&mut self, hit: Hit) {
        let Some(game) = &self.game else {
            return;
        };
        if game.won || game.ended.is_some() {
            return;
        }
        let state = game.state.clone();
        let selected = game.selected;
        match hit {
            Hit::Stock => {
                if selected.is_some() {
                    if let Some(g) = &mut self.game {
                        g.selected = None;
                    }
                }
                let mv = if !state.stock.is_empty() {
                    Some(Move::Draw)
                } else if !state.waste.is_empty() {
                    Some(Move::Recycle)
                } else {
                    None
                };
                if let Some(mv) = mv {
                    self.play_move(mv);
                } else {
                    self.toast("The stock and the waste are empty.", ToastKind::Info);
                }
            }
            Hit::Waste => match selected {
                Some(Selection::Waste) => {
                    if let Some(g) = &mut self.game {
                        g.selected = None;
                    }
                }
                Some(_) => {
                    self.toast("That card cannot go onto the waste.", ToastKind::Info);
                }
                None => {
                    if state.waste_top().is_some() {
                        if let Some(g) = &mut self.game {
                            g.selected = Some(Selection::Waste);
                        }
                    }
                }
            },
            Hit::Foundation(suit) => {
                if let Some(sel) = selected {
                    let mv = match sel {
                        Selection::Waste => Some(Move::WasteToFoundation),
                        Selection::Column { column, count } if count == 1 => {
                            Some(Move::ColumnToFoundation(column))
                        }
                        _ => None,
                    };
                    if let Some(mv) = mv {
                        if is_legal(&state, &mv) {
                            self.play_move(mv);
                        } else {
                            self.toast("The foundation does not accept that card.", ToastKind::Info);
                        }
                    } else if sel == Selection::Foundation(suit) {
                        if let Some(g) = &mut self.game {
                            g.selected = None;
                        }
                    }
                } else if state.foundations[suit] > 0 {
                    // Standard Klondike allows a card to come back down.
                    if let Some(g) = &mut self.game {
                        g.selected = Some(Selection::Foundation(suit));
                    }
                }
            }
            Hit::Column { column, index } => {
                if let Some(sel) = selected {
                    match sel {
                        Selection::Column { column: src, count } if src == column => {
                            if index + count >= state.columns[column].len() {
                                if let Some(g) = &mut self.game {
                                    g.selected = None;
                                }
                            } else {
                                self.select_run(column, index);
                            }
                        }
                        _ => {
                            if !self.move_selection_to_column(column) {
                                if state.movable_run(
                                    column,
                                    state.columns[column].len().saturating_sub(index),
                                ) {
                                    self.select_run(column, index);
                                } else {
                                    self.toast(
                                        "That card is not part of a movable run.",
                                        ToastKind::Info,
                                    );
                                }
                            }
                        }
                    }
                } else if state
                    .movable_run(column, state.columns[column].len().saturating_sub(index))
                {
                    self.select_run(column, index);
                } else {
                    self.toast("That card is not part of a movable run.", ToastKind::Info);
                }
            }
            Hit::EmptyColumn(column) => {
                if selected.is_some() && !self.move_selection_to_column(column) {
                    self.toast("Only a King can start an empty column.", ToastKind::Info);
                }
            }
            Hit::None => {
                if let Some(g) = &mut self.game {
                    g.selected = None;
                }
            }
        }
    }

    fn select_run(&mut self, column: usize, index: usize) {
        let Some(game) = &mut self.game else {
            return;
        };
        let len = game.state.columns[column].len();
        if index >= len {
            return;
        }
        let count = len - index;
        if game.state.is_face_up(column, index) && game.state.movable_run(column, count) {
            game.selected = Some(Selection::Column { column, count });
        }
    }

    fn move_selection_to_column(&mut self, dest: usize) -> bool {
        let Some(game) = &self.game else {
            return false;
        };
        let Some(sel) = game.selected else {
            return false;
        };
        let mv = match sel {
            Selection::Waste => Move::WasteToColumn(dest),
            Selection::Foundation(suit) => Move::FoundationToColumn { suit, dest },
            Selection::Column { column, count } => Move::ColumnToColumn {
                src: column,
                count,
                dest,
            },
        };
        if is_legal(&game.state, &mv) {
            self.play_move(mv);
            true
        } else {
            false
        }
    }

    fn play_move(&mut self, mv: Move) {
        let safe = self.profile.settings.safe_autoplay;
        let Some(game) = self.game.as_mut() else {
            return;
        };
        if !game.play(mv, safe) {
            return;
        }
        if game.won {
            self.handle_win();
        }
        self.save_game();
    }

    fn undo_move(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if game.undo() {
            self.save_game();
        }
    }

    fn redo_move(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.redo() {
            return;
        }
        if game.won {
            self.handle_win();
        }
        self.save_game();
    }
}

// ---------------------------------------------------------------------------
// Board geometry and painting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Stock,
    Waste,
    Foundation(usize),
    Column { column: usize, index: usize },
    EmptyColumn(usize),
    None,
}

struct ColumnGeom {
    x: f32,
    cards: Vec<Rect>,
    /// How much of a covered face-up card stays visible.
    strip: f32,
    empty: Rect,
}

impl ColumnGeom {
    /// The rectangle of one card, or nothing when a position changed after the
    /// layout was measured (for example right after a drop).
    fn card_rect(&self, index: usize) -> Option<Rect> {
        self.cards.get(index).copied()
    }
}

/// Vertical offsets below a face-down and below a face-up card, for a column
/// with `room` to spread under its first card. A long column squeezes its card
/// backs first, so the rank and suit of the face-up cards stay readable.
fn column_offsets(card_h: f32, room: f32, down: usize, up: usize) -> (f32, f32) {
    let (down_full, up_full) = (card_h * 0.18, card_h * 0.27);
    let min_off = card_h * 0.06;
    let covered = up.saturating_sub(1) as f32;
    let down = down as f32;
    let down_off = if down > 0.0 {
        ((room - covered * up_full) / down).clamp(min_off, down_full)
    } else {
        down_full
    };
    let up_off = if covered > 0.0 {
        ((room - down * down_off) / covered).clamp(min_off, up_full)
    } else {
        up_full
    };
    (down_off, up_off)
}

struct BoardLayout {
    stock: Rect,
    waste: Rect,
    foundations: [Rect; 4],
    columns: Vec<ColumnGeom>,
    card_w: f32,
    card_h: f32,
}

impl BoardLayout {
    fn compute(area: Rect, state: &State, animations: bool) -> BoardLayout {
        let _ = animations;
        let inner = area.shrink2(Vec2::new(16.0, 12.0));
        let gap = 9.0;
        let col_w = ((inner.width() - gap * 6.0) / 7.0).max(28.0);
        // Keep room for an opening seven-card column, so the tableau never
        // runs into the footer on a short window.
        let by_height = ((inner.height() - 70.0) / 3.1).max(34.0);
        let card_w = col_w.min(106.0).min(by_height / 1.42);
        let card_h = card_w * 1.42;
        let total_w = card_w * 7.0 + gap * 6.0;
        let start_x = inner.center().x - total_w / 2.0;
        let row_y = inner.top() + 24.0;
        let stock = Rect::from_min_size(Pos2::new(start_x, row_y), Vec2::new(card_w, card_h));
        let waste = Rect::from_min_size(
            Pos2::new(stock.right() + 12.0, row_y),
            Vec2::new(card_w, card_h),
        );
        let found_gap = 8.0;
        let found_start = inner.right() - (card_w * 4.0 + found_gap * 3.0);
        let mut foundations = [Rect::NOTHING; 4];
        for (index, rect) in foundations.iter_mut().enumerate() {
            *rect = Rect::from_min_size(
                Pos2::new(found_start + index as f32 * (card_w + found_gap), row_y),
                Vec2::new(card_w, card_h),
            );
        }
        let tableau_top = row_y + card_h + 30.0;
        let avail = (inner.bottom() - tableau_top).max(60.0);
        let mut columns = Vec::with_capacity(7);
        for index in 0..TABLEAU_COLUMNS {
            let x = start_x + index as f32 * (card_w + gap);
            let mut cards = Vec::new();
            let mut y = tableau_top;
            let column = &state.columns[index];
            let (down_off, up_off) = column_offsets(
                card_h,
                avail - card_h,
                state.face_down_count(index) as usize,
                state.face_up[index] as usize,
            );
            for card_index in 0..column.len() {
                cards.push(Rect::from_min_size(
                    Pos2::new(x, y),
                    Vec2::new(card_w, card_h),
                ));
                if state.is_face_up(index, card_index) {
                    y += up_off;
                } else {
                    y += down_off;
                }
            }
            let empty = Rect::from_min_size(
                Pos2::new(x, tableau_top),
                Vec2::new(card_w, card_h),
            );
            columns.push(ColumnGeom { x, cards, strip: up_off, empty });
        }

        BoardLayout {
            stock,
            waste,
            foundations,
            columns,
            card_w,
            card_h,
        }
    }

    fn hit(&self, state: &State, pos: Pos2) -> Hit {
        if self.stock.contains(pos) {
            return Hit::Stock;
        }
        if self.waste.contains(pos) {
            return Hit::Waste;
        }
        for (index, rect) in self.foundations.iter().enumerate() {
            if rect.contains(pos) {
                return Hit::Foundation(index);
            }
        }
        for (column, geom) in self.columns.iter().enumerate() {
            if pos.x < geom.x || pos.x > geom.x + self.card_w {
                continue;
            }
            let Some(cards) = state.columns.get(column) else {
                continue;
            };
            if cards.is_empty() {
                if pos.y >= geom.empty.top() - 4.0 {
                    return Hit::EmptyColumn(column);
                }
                continue;
            }
            for (index, rect) in geom.cards.iter().enumerate().rev() {
                if rect.contains(pos) {
                    return Hit::Column { column, index };
                }
            }
        }
        Hit::None
    }
}

/// Which card or pile sits under the pointer, if any.
fn hover_hit(layout: &BoardLayout, state: &State, pos: Option<Pos2>) -> Option<Hit> {
    let pos = pos?;
    match layout.hit(state, pos) {
        Hit::None => None,
        hit => Some(hit),
    }
}

/// Paints a face-up card. The rank and suit sit side by side at the top, sized
/// to fit in `strip`, the height left visible when another card covers this one.
fn paint_card_face(
    painter: &egui::Painter,
    rect: Rect,
    strip: f32,
    card: u8,
    p: &Palette,
    outline: bool,
) {
    let radius = (rect.width() * 0.08).clamp(4.0, 9.0) as u8;
    let shadow = Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + 3.0),
        Pos2::new(rect.right() + 1.0, rect.bottom() + 4.0),
    );
    painter.rect_filled(shadow, CornerRadius::same(radius), Color32::from_black_alpha(38));
    let stroke = if outline {
        Stroke::new(2.2_f32, p.gold)
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(0xd8, 0xcd, 0xb8))
    };
    painter.rect(
        rect,
        CornerRadius::same(radius),
        p.card,
        stroke,
        StrokeKind::Inside,
    );
    let color = if cards::is_red(card) { p.red } else { Color32::from_rgb(0x20, 0x26, 0x24) };
    let rank_size = (rect.width() * 0.21).clamp(9.0, 20.0);
    let center_size = (rect.width() * 0.52).clamp(14.0, 52.0);
    let pad = (rect.width() * 0.09).max(3.0);
    let rank_label = cards::rank_label(card);
    let suit_symbol = cards::SUIT_SYMBOLS[cards::suit(card) as usize];
    let corner_size = rank_size.min(strip * 0.9);
    let corner_y = rect.top() + (pad + rank_size * 0.6).min(strip * 0.5);
    let corner_font = FontId::new(corner_size, egui::FontFamily::Proportional);
    let rank_rect = painter.text(
        Pos2::new(rect.left() + pad, corner_y),
        Align2::LEFT_CENTER,
        rank_label,
        corner_font.clone(),
        color,
    );
    painter.text(
        Pos2::new(rank_rect.right() + corner_size * 0.2, corner_y),
        Align2::LEFT_CENTER,
        suit_symbol,
        corner_font,
        color,
    );
    if rect.height() > 40.0 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            suit_symbol,
            FontId::new(center_size, egui::FontFamily::Proportional),
            color,
        );
        painter.text(
            Pos2::new(rect.right() - pad, rect.bottom() - pad),
            Align2::RIGHT_BOTTOM,
            format!("{}{}", rank_label, suit_symbol),
            FontId::new(rank_size * 0.9, egui::FontFamily::Proportional),
            color,
        );
    }
}

fn paint_card_back(painter: &egui::Painter, rect: Rect, p: &Palette, outline: bool) {
    let radius = (rect.width() * 0.08).clamp(4.0, 9.0) as u8;
    let shadow = Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + 3.0),
        Pos2::new(rect.right() + 1.0, rect.bottom() + 4.0),
    );
    painter.rect_filled(shadow, CornerRadius::same(radius), Color32::from_black_alpha(38));
    let stroke = if outline {
        Stroke::new(2.2_f32, p.gold)
    } else {
        Stroke::new(1.0_f32, p.card_back_line)
    };
    painter.rect(
        rect,
        CornerRadius::same(radius),
        p.card_back,
        stroke,
        StrokeKind::Inside,
    );
    let inset = rect.shrink((rect.width() * 0.10).max(3.0));
    painter.rect_stroke(
        inset,
        CornerRadius::same(radius),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 50)),
        StrokeKind::Inside,
    );
    let step = (rect.width() * 0.16).max(4.0);
    let mut x = inset.left() - inset.height();
    while x < inset.right() {
        painter.line_segment(
            [
                Pos2::new(x.max(inset.left()), inset.top() + (x - inset.left()).max(0.0)),
                Pos2::new(
                    (x + inset.height()).min(inset.right()),
                    inset.top() + (inset.height() - (inset.right() - x)).clamp(0.0, inset.height()),
                ),
            ],
            Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 32)),
        );
        x += step;
    }
    painter.circle_filled(
        rect.center(),
        (rect.width() * 0.13).max(4.0),
        Color32::from_rgba_unmultiplied(239, 217, 167, 90),
    );
}

fn paint_empty_slot(painter: &egui::Painter, rect: Rect, _p: &Palette, symbol: Option<&str>) {
    let radius = (rect.width() * 0.08).clamp(4.0, 9.0) as u8;
    painter.rect(
        rect,
        CornerRadius::same(radius),
        Color32::from_rgba_unmultiplied(0, 0, 0, 12),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(190, 205, 190, 80)),
        StrokeKind::Inside,
    );
    if let Some(symbol) = symbol {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            symbol,
            FontId::new((rect.width() * 0.36).clamp(14.0, 36.0), egui::FontFamily::Proportional),
            Color32::from_rgba_unmultiplied(190, 205, 190, 70),
        );
    }
}

fn felt_label(painter: &egui::Painter, pos: Pos2, text: &str, color: Color32) {
    painter.text(
        pos,
        Align2::LEFT_TOP,
        text.to_uppercase(),
        FontId::new(10.0, egui::FontFamily::Proportional),
        color,
    );
}

fn paint_board(
    painter: &egui::Painter,
    panel: Rect,
    layout: &BoardLayout,
    state: Option<&State>,
    selected: Option<Selection>,
    p: &Palette,
    animations: bool,
    hover: Option<Hit>,
    drag_ghost: Option<(&State, Selection, Pos2)>,
) {
    theme::panel(painter, panel, p.board, p.board_line, theme::RADIUS);
    let label_color = Color32::from_rgba_unmultiplied(214, 228, 214, 190);
    felt_label(painter, Pos2::new(layout.stock.left(), layout.stock.top() - 18.0), "Stock", label_color);
    felt_label(painter, Pos2::new(layout.waste.left(), layout.waste.top() - 18.0), "Waste", label_color);
    let foundations_label = Pos2::new(layout.foundations[0].left(), layout.foundations[0].top() - 18.0);
    felt_label(painter, foundations_label, "Foundations", label_color);

    let Some(state) = state else {
        painter.text(
            panel.center(),
            Align2::CENTER_CENTER,
            "Preparing a solvable deal…",
            theme::serif(22.0),
            p.gold_soft,
        );
        return;
    };
    let foundation_count = state.foundation_total();
    painter.text(
        Pos2::new(layout.foundations[3].right(), layout.foundations[0].top() - 18.0),
        Align2::RIGHT_TOP,
        format!("{}/52", foundation_count),
        FontId::new(10.5, egui::FontFamily::Proportional),
        label_color,
    );

    // Stock.
    if state.stock.last().is_some() {
        let outline = matches!(hover, Some(Hit::Stock));
        paint_card_back(painter, layout.stock, p, outline);
        let count = state.stock.len();
        painter.text(
            Pos2::new(layout.stock.right() - 6.0, layout.stock.bottom() - 5.0),
            Align2::RIGHT_BOTTOM,
            count.to_string(),
            FontId::new((layout.card_w * 0.16).clamp(9.0, 15.0), egui::FontFamily::Proportional),
            p.gold_soft,
        );
    } else {
        paint_empty_slot(painter, layout.stock, p, Some("↻"));
    }

    // Waste.
    if let Some(card) = state.waste_top() {
        let outline = matches!(hover, Some(Hit::Waste)) || selected == Some(Selection::Waste);
        if state.waste.len() > 1 {
            let behind = Rect::from_min_size(
                Pos2::new(layout.waste.left() - 5.0, layout.waste.top() + 2.0),
                layout.waste.size(),
            );
            painter.rect(
                behind,
                CornerRadius::same(6),
                p.card,
                Stroke::new(1.0_f32, Color32::from_rgb(0xd8, 0xcd, 0xb8)),
                StrokeKind::Inside,
            );
        }
        paint_card_face(painter, layout.waste, layout.card_h, card, p, outline);
    } else {
        paint_empty_slot(painter, layout.waste, p, None);
    }

    // Foundations.
    for suit in 0..4usize {
        let rect = layout.foundations[suit];
        match state.foundation_top(suit as u8) {
            Some(card) => {
                let outline = matches!(hover, Some(Hit::Foundation(index)) if index == suit)
                    || selected == Some(Selection::Foundation(suit));
                paint_card_face(painter, rect, layout.card_h, card, p, outline);
                painter.text(
                    Pos2::new(rect.right() - 5.0, rect.bottom() + 3.0),
                    Align2::RIGHT_TOP,
                    format!("{}", state.foundations[suit]),
                    FontId::new(9.5, egui::FontFamily::Proportional),
                    label_color,
                );
            }
            None => {
                let symbol = cards::SUIT_SYMBOLS[suit];
                paint_empty_slot(painter, rect, p, Some(symbol));
            }
        }
    }

    // Tableau.
    for (index, geom) in layout.columns.iter().enumerate() {
        let Some(column) = state.columns.get(index) else {
            continue;
        };
        if column.is_empty() {
            paint_empty_slot(painter, geom.empty, p, None);
            continue;
        }
        let len = column.len();
        let selected_range = match selected {
            Some(Selection::Column { column: selected, count }) if selected == index => {
                Some((len.saturating_sub(count), len))
            }
            _ => None,
        };
        // A raised run must not hide the corner of the card it rests on.
        let lift = if animations { (geom.strip * 0.16).min(7.0) } else { 0.0 };
        for (card_index, &card) in column.iter().enumerate() {
            let Some(card_rect) = geom.card_rect(card_index) else {
                continue;
            };
            let mut rect = card_rect;
            if let Some((start, _)) = selected_range {
                if card_index >= start {
                    rect = rect.translate(Vec2::new(0.0, -lift));
                }
            }
            let outline = if let Some((start, _)) = selected_range {
                card_index >= start
            } else {
                matches!(hover, Some(Hit::Column { column, index: at }) if column == index && at == card_index && state.is_face_up(index, card_index))
            };
            if state.is_face_up(index, card_index) {
                let strip = if card_index + 1 == len { layout.card_h } else { geom.strip };
                paint_card_face(painter, rect, strip, card, p, outline);
            } else {
                paint_card_back(painter, rect, p, false);
            }
        }
        if selected_range.is_some() {
            if let Some(top) = geom.cards.last() {
                let glow = top.translate(Vec2::new(0.0, -lift));
                painter.rect_stroke(
                    glow,
                    CornerRadius::same(7),
                    Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(201, 154, 69, 140)),
                    StrokeKind::Outside,
                );
            }
        }
    }

    // A dragged card or run follows the pointer.
    if let Some((ghost_state, source, pointer)) = drag_ghost {
        let dragged: Vec<u8> = match source {
            Selection::Column { column, count } => ghost_state
                .columns
                .get(column)
                .map(|cards| cards[cards.len().saturating_sub(count)..].to_vec())
                .unwrap_or_default(),
            Selection::Waste => ghost_state.waste_top().into_iter().collect(),
            Selection::Foundation(suit) => {
                ghost_state.foundation_top(suit as u8).into_iter().collect()
            }
        };
        let step = match source {
            Selection::Column { column, .. } => layout.columns[column].strip,
            _ => layout.card_h,
        };
        let top = pointer.y - 18.0;
        for (offset, &card) in dragged.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(pointer.x - layout.card_w / 2.0, top + offset as f32 * step),
                Vec2::new(layout.card_w, layout.card_h),
            );
            let strip = if offset + 1 == dragged.len() { layout.card_h } else { step };
            paint_card_face(painter, rect, strip, card, p, true);
        }
    }
}

fn draw_metrics(painter: &egui::Painter, rect: Rect, game: Option<&Game>, p: &Palette) {
    let Some(game) = game else {
        return;
    };
    let items = [
        ("MOVES", game.history.len().to_string(), p.gold_soft),
        ("TIME", format_time(game.elapsed()), p.gold_soft),
        ("STATUS", if game.won { "Won" } else { "In play" }.to_string(), p.green),
    ];
    let width = rect.width() / items.len() as f32;
    for (index, (label, value, color)) in items.iter().enumerate() {
        let x = rect.left() + index as f32 * width;
        painter.text(
            Pos2::new(x, rect.top()),
            Align2::LEFT_TOP,
            *label,
            FontId::new(9.0, egui::FontFamily::Proportional),
            Color32::from_rgba_unmultiplied(200, 215, 200, 165),
        );
        painter.text(
            Pos2::new(x, rect.top() + 13.0),
            Align2::LEFT_TOP,
            value,
            FontId::new(13.5, egui::FontFamily::Proportional),
            *color,
        );
    }
}

/// The title of a sidebar panel. Returns the place kept for its switch.
fn panel_header(ui: &mut Ui, title: &str, p: &Palette) -> Rect {
    ui.horizontal(|ui| {
        ui.label(theme::small_caps(title, 11.0, p.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.allocate_exact_size(Vec2::new(74.0, 24.0), Sense::hover()).0
        })
        .inner
    })
    .inner
}

/// A switch with its state written beside it. Returns whether it was clicked.
fn on_off_switch(ui: &Ui, rect: Rect, id: Id, on: bool, name: &str, p: &Palette) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, name)
    });
    let track = Rect::from_min_max(
        Pos2::new(rect.right() - 42.0, rect.center().y - 11.0),
        Pos2::new(rect.right(), rect.center().y + 11.0),
    );
    let painter = ui.painter();
    painter.text(
        Pos2::new(track.left() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        if on { "On" } else { "Off" },
        FontId::new(13.0, egui::FontFamily::Proportional),
        p.ink,
    );
    let edge = if response.hovered() || response.has_focus() { p.ink } else { p.muted };
    painter.rect(
        track,
        CornerRadius::same(11),
        if on { p.gold } else { p.paper2 },
        Stroke::new(1.0_f32, edge),
        StrokeKind::Inside,
    );
    let x = if on { track.right() - 11.0 } else { track.left() + 11.0 };
    painter.circle_filled(Pos2::new(x, track.center().y), 7.0, if on { p.paper } else { p.muted });
    response.clicked()
}

/// The music switch and the choice of the piece. Choosing a piece also turns the
/// music on, to hear it. Returns whether something changed.
fn music_settings(ui: &mut Ui, settings: &mut Settings, p: &Palette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::body("Background music", 12.0, p.ink));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(76.0, 24.0), Sense::hover());
        if on_off_switch(ui, rect, Id::new("music_switch"), settings.music, "Background music", p) {
            settings.music = !settings.music;
            changed = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (number, tune) in (1u8..).zip(&TUNES) {
            let active = settings.tune == number;
            let text = RichText::new(tune.name)
                .font(theme::sans(12.0))
                .color(if active { p.ink } else { p.muted });
            let button = egui::Button::new(text)
                .fill(if active { p.amber_soft } else { p.paper2 })
                .stroke(Stroke::new(1.0_f32, if active { p.gold } else { p.line_strong }))
                .corner_radius(7)
                .min_size(Vec2::new(0.0, 28.0));
            if ui.add(button).clicked() {
                settings.tune = number;
                settings.music = true;
                changed = true;
            }
        }
    });
    changed
}

/// Legal moves that move a card, one for each destination. Drawing from the
/// stock and turning the waste over are left out, and so is bringing a card back
/// from a foundation: the rules allow it, but it is hardly ever an advantage.
/// Empty columns are all alike, so a king gets only the first one.
fn card_moves(state: &State) -> Vec<Move> {
    let first_empty = state.columns.iter().position(|column| column.is_empty());
    legal_moves(state)
        .into_iter()
        .filter(|mv| match *mv {
            Move::Draw | Move::Recycle | Move::FoundationToColumn { .. } => false,
            Move::WasteToColumn(dest) | Move::ColumnToColumn { dest, .. } => {
                !state.columns[dest].is_empty() || Some(dest) == first_empty
            }
            Move::WasteToFoundation | Move::ColumnToFoundation(_) => true,
        })
        .collect()
}

/// The cards a move picks up and the place they land on. `None` for a stock
/// action, or for a card the layout does not know.
fn move_rects(layout: &BoardLayout, state: &State, mv: &Move) -> Option<(Rect, Rect)> {
    let landing = |column: usize| {
        let geom = layout.columns.get(column)?;
        Some(geom.cards.last().copied().unwrap_or(geom.empty))
    };
    let run = |column: usize, count: usize| {
        let cards = &layout.columns.get(column)?.cards;
        let first = cards.get(cards.len().checked_sub(count)?)?;
        Some(first.union(*cards.last()?))
    };
    let foundation = |card: Option<u8>| {
        layout.foundations.get(cards::suit(card?) as usize).copied()
    };
    match *mv {
        Move::Draw | Move::Recycle => None,
        Move::WasteToFoundation => Some((layout.waste, foundation(state.waste_top())?)),
        Move::WasteToColumn(dest) => Some((layout.waste, landing(dest)?)),
        Move::ColumnToFoundation(src) => Some((run(src, 1)?, foundation(state.top(src))?)),
        Move::ColumnToColumn { src, count, dest } => Some((run(src, count)?, landing(dest)?)),
        Move::FoundationToColumn { suit, dest } => {
            Some((*layout.foundations.get(suit)?, landing(dest)?))
        }
    }
}

/// A gold arrow with a dark edge, readable on the cards and on the felt.
fn paint_arrow(painter: &egui::Painter, start: Pos2, end: Pos2, p: &Palette) {
    let dark = Color32::from_rgb(0x1c, 0x24, 0x1f);
    let direction = (end - start).normalized();
    let side = direction.rot90();
    let neck = end - direction * 15.0;
    for (width, head, color) in [(8.0_f32, 12.0_f32, dark), (4.0, 9.0, p.gold)] {
        painter.line_segment([start, neck], Stroke::new(width, color));
        let tip = end + direction * (head - 9.0);
        let back = neck - direction * (head - 9.0);
        painter.add(egui::Shape::convex_polygon(
            vec![tip, back + side * head, back - side * head],
            color,
            Stroke::NONE,
        ));
    }
}

/// Draw every valid card move as a numbered arrow; the numbers are those of the
/// list in the sidebar.
fn paint_moves(painter: &egui::Painter, layout: &BoardLayout, state: &State, p: &Palette) {
    let dark = Color32::from_rgb(0x1c, 0x24, 0x1f);
    let mut arrows = Vec::new();
    for mv in card_moves(state) {
        let Some((from, to)) = move_rects(layout, state, &mv) else {
            continue;
        };
        for rect in [from, to] {
            painter.rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(3.0_f32, p.gold),
                StrokeKind::Outside,
            );
        }
        // From the first card picked up: in a run, only its top edge shows.
        let is_run = from.height() > layout.card_h + 1.0;
        let down = if is_run { 9.0 } else { layout.card_h * 0.5 };
        let start = Pos2::new(from.center().x, from.top() + down);
        arrows.push((start, to.center()));
    }
    for &(start, end) in &arrows {
        paint_arrow(painter, start, end, p);
    }
    // The numbers go last, so that no arrow covers them. They sit at the start
    // of the arrow, one after the other when a card has several destinations.
    for (index, &(start, end)) in arrows.iter().enumerate() {
        let earlier = arrows[..index].iter().filter(|(other, _)| *other == start).count();
        let along = (0.28 + 0.2 * earlier as f32).min(0.7);
        let at = start + (end - start) * along;
        painter.circle(at, 12.0, p.gold, Stroke::new(2.0_f32, dark));
        painter.text(
            at,
            Align2::CENTER_CENTER,
            (index + 1).to_string(),
            theme::sans(14.0),
            dark,
        );
    }
}

fn format_time(seconds: u64) -> String {
    let minutes = seconds / 60;
    format!("{}:{:02}", minutes, seconds % 60)
}

fn button(ui: &mut Ui, text: &str, primary: bool, p: &Palette, height: f32) -> egui::Response {
    button_sized(ui, text, primary, p, height, 12.5)
}

fn button_sized(
    ui: &mut Ui,
    text: &str,
    primary: bool,
    p: &Palette,
    height: f32,
    font_size: f32,
) -> egui::Response {
    let (fill, fg, stroke) = if primary {
        (p.gold, Color32::from_rgb(0x1c, 0x24, 0x1f), p.gold)
    } else {
        (
            p.paper2,
            p.ink,
            Color32::from_rgba_unmultiplied(205, 191, 165, 120),
        )
    };
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .font(theme::sans(font_size))
                .color(fg)
                .strong(),
        )
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(theme::RADIUS_XS)
        .min_size(Vec2::new(0.0, height)),
    )
}

fn quiet_button(
    ui: &mut Ui,
    text: &str,
    enabled: bool,
    p: &Palette,
    height: f32,
) -> egui::Response {
    let fill = if enabled {
        p.paper2
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 10)
    };
    let fg = if enabled { p.ink } else { p.muted };
    ui.add(
        egui::Button::new(RichText::new(text).font(theme::sans(12.5)).color(fg))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, p.line_strong))
            .corner_radius(theme::RADIUS_XS)
            .min_size(Vec2::new(0.0, height)),
    )
}

fn ghost_button(ui: &mut Ui, text: &str, height: f32, font_size: f32) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .font(theme::sans(font_size))
                .color(Color32::from_rgb(0xf3, 0xec, 0xdd)),
        )
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 18))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(239, 217, 167, 100),
        ))
        .corner_radius(theme::RADIUS_XS)
        .min_size(Vec2::new(0.0, height)),
    )
}

fn paper_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.paper)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::same(16))
}

fn progress_bar(ui: &mut Ui, width: f32, fraction: f32, p: &Palette, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same((height / 2.0) as u8),
        p.line,
    );
    let fill = Rect::from_min_size(
        rect.min,
        Vec2::new(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
    );
    ui.painter().rect_filled(
        fill,
        CornerRadius::same((height / 2.0) as u8),
        p.gold,
    );
}

// ---------------------------------------------------------------------------
// Screens
// ---------------------------------------------------------------------------

impl KlondikeApp {
    fn topbar(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::new(52.0, 52.0), Sense::hover());
            ui.painter().rect(
                mark,
                CornerRadius::same(12),
                Color32::from_black_alpha(35),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(239, 217, 167, 140)),
                StrokeKind::Inside,
            );
            ui.painter().text(
                mark.center(),
                Align2::CENTER_CENTER,
                "♠",
                FontId::new(29.0, egui::FontFamily::Proportional),
                p.gold_soft,
            );
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(theme::heading("Solvable", 26.0, Color32::from_rgb(0xf5, 0xef, 0xe2)));
                ui.label(
                    RichText::new("Klondike")
                        .font(theme::serif(22.0))
                        .color(p.gold_soft)
                        .italics(),
                );
            });
            ui.add_space(14.0);
            let deal_label = self
                .game
                .as_ref()
                .map(|game| game.label.clone())
                .unwrap_or_else(|| "No deal".into());
            chip(ui, &deal_label, p.ink, p.paper, p.line, p);
            if let Some(game) = &self.game {
                chip(
                    ui,
                    &format!("Lv. {}", game.level),
                    p.ink,
                    p.amber_soft,
                    p.line,
                    p,
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().button_padding.x = 14.0;
                if button_sized(ui, "New deal", true, p, 40.0, 15.5).clicked() {
                    self.modal = Modal::NewDeal;
                    self.new_deal_error = None;
                }
                if ghost_button(ui, "Settings", 40.0, 15.5).clicked() {
                    self.modal = Modal::Settings;
                }
                if ghost_button(ui, "Statistics", 40.0, 15.5).clicked() {
                    self.modal = Modal::Stats;
                }
                if ghost_button(ui, "Tutorial", 40.0, 15.5).clicked() {
                    self.modal = Modal::Tutorial;
                }
            });
        });
    }

    fn left_column(&mut self, ui: &mut Ui, p: &Palette) {
        let width = ui.available_width();
        let screen_h = ui.ctx().screen_rect().height();
        // Leave room for the controls card, which takes two lines when narrow.
        let below = if width < 1130.0 { 214.0 } else { 178.0 };
        let board_h = (screen_h - below).clamp(540.0, 760.0);
        self.board(ui, width, board_h, p);
        ui.add_space(14.0);
        self.memo(ui, p);
    }

    fn board(&mut self, ui: &mut Ui, width: f32, height: f32, p: &Palette) {
        let (panel, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let footer = Rect::from_min_max(
            Pos2::new(panel.left() + 16.0, panel.bottom() - 104.0),
            Pos2::new(panel.right() - 16.0, panel.bottom() - 10.0),
        );
        let card_area = Rect::from_min_max(
            Pos2::new(panel.left(), panel.top()),
            Pos2::new(panel.right(), footer.top() - 6.0),
        );
        let animations = self.profile.settings.animations;

        if self.game.is_some() {
            let layout = {
                let game = self.game.as_ref().expect("a game is loaded");
                BoardLayout::compute(card_area, &game.state, animations)
            };
            let response = ui.interact(card_area, Id::new("board_cards"), Sense::click_and_drag());
            if let Some(game) = &self.game {
                if response.double_clicked() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let hit = layout.hit(&game.state, pos);
                        let double_source = match (game.selected, hit) {
                            (
                                Some(Selection::Column { column, .. }),
                                Hit::Column { column: hit_column, .. },
                            ) => column == hit_column,
                            (Some(Selection::Waste), Hit::Waste) => true,
                            _ => false,
                        };
                        if hit == Hit::Stock {
                            // Quick successive clicks on the stock each draw.
                            self.handle_hit(hit);
                        } else if double_source {
                            self.double_click(hit);
                        } else if game.selected.is_some() {
                            // The second click landed on a destination while a run
                            // was selected: treat it as the click-click move, not
                            // as an auto-play on the clicked card.
                            self.handle_hit(hit);
                        } else {
                            self.double_click(hit);
                        }
                    }
                } else if response.drag_started() {
                    // The card under the press, not under the pointer once it
                    // has moved far enough to count as a drag.
                    let origin = ui
                        .input(|input| input.pointer.press_origin())
                        .or_else(|| response.interact_pointer_pos());
                    if let Some(pos) = origin {
                        let hit = layout.hit(&game.state, pos);
                        self.start_drag(hit);
                    }
                } else if response.drag_stopped() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let hit = layout.hit(&game.state, pos);
                        match hit {
                            Hit::Column { column, .. } | Hit::EmptyColumn(column) => {
                                self.move_selection_to_column(column);
                            }
                            Hit::Foundation(_suit) => {
                                self.selection_to_foundation();
                            }
                            _ => {}
                        }
                    }
                    self.drag_pos = None;
                } else if response.clicked() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let hit = layout.hit(&game.state, pos);
                        self.handle_hit(hit);
                    }
                }
                if response.dragged() && animations {
                    self.drag_pos = response.interact_pointer_pos();
                } else if !response.dragged() {
                    self.drag_pos = None;
                }
            }

            // A click, double-click or drop can change the position after the
            // layout above was measured. Measure it again from the current
            // state before painting, so the painter never reads a card the
            // layout does not know about.
            if let Some(game) = self.game.as_ref() {
                let layout = BoardLayout::compute(card_area, &game.state, animations);
                let hover = hover_hit(&layout, &game.state, response.hover_pos());
                let painter = ui.painter_at(panel);
                let ghost = self
                    .drag_pos
                    .and_then(|pos| game.selected.map(|selected| (&game.state, selected, pos)));
                paint_board(
                    &painter,
                    panel,
                    &layout,
                    Some(&game.state),
                    game.selected,
                    p,
                    animations,
                    hover,
                    ghost,
                );
                if self.moves_shown_for.as_ref() == Some(&game.state) {
                    paint_moves(&painter, &layout, &game.state, p);
                } else {
                    self.moves_shown_for = None;
                }
            }
        } else {
            let layout = BoardLayout::compute(
                card_area,
                &State::new_empty(DRAW_ONE),
                animations,
            );
            paint_board(
                &ui.painter_at(panel),
                panel,
                &layout,
                None,
                None,
                p,
                animations,
                None,
                None,
            );
        }

        // Footer.
        let painter = ui.painter_at(panel);
        painter.line_segment(
            [
                Pos2::new(footer.left(), footer.top() - 10.0),
                Pos2::new(footer.right(), footer.top() - 10.0),
            ],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
        );
        let metrics_rect = Rect::from_min_size(
            footer.min,
            Vec2::new(footer.width().min(390.0), 38.0),
        );
        draw_metrics(&painter, metrics_rect, self.game.as_ref(), p);

        let controls = Rect::from_min_max(
            Pos2::new(footer.left(), footer.top() + 42.0),
            Pos2::new(footer.right(), footer.bottom()),
        );
        let game_ready = self
            .game
            .as_ref()
            .map(|game| !game.won && game.ended.is_none())
            .unwrap_or(false);
        let ui_builder = egui::UiBuilder::new().max_rect(controls);
        ui.scope_builder(ui_builder, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "＋ New deal", true, p, 29.0).clicked() {
                    self.modal = Modal::NewDeal;
                    self.new_deal_error = None;
                }
                if button(ui, "↺ Restart", false, p, 29.0).clicked() && game_ready {
                    self.modal = Modal::ConfirmRestart;
                }
                let can_redo = self
                    .game
                    .as_ref()
                    .map(|game| !game.redo.is_empty())
                    .unwrap_or(false);
                let can_undo = self
                    .game
                    .as_ref()
                    .map(|game| !game.history.is_empty())
                    .unwrap_or(false);
                if quiet_button(ui, "↷ Redo", can_redo, p, 29.0).clicked() && can_redo {
                    self.redo_move();
                }
                if quiet_button(ui, "↶ Undo", can_undo, p, 29.0).clicked() && can_undo {
                    self.undo_move();
                }
            });
        });
    }

    /// A drag only ever moves what was picked up: an earlier click selection
    /// must not travel with a drag that started somewhere else.
    fn start_drag(&mut self, hit: Hit) {
        let Some(game) = &mut self.game else {
            return;
        };
        game.selected = None;
        if game.won || game.ended.is_some() {
            return;
        }
        match hit {
            Hit::Column { column, index } => self.select_run(column, index),
            Hit::Waste if game.state.waste_top().is_some() => {
                game.selected = Some(Selection::Waste);
            }
            Hit::Foundation(suit) if game.state.foundations[suit] > 0 => {
                game.selected = Some(Selection::Foundation(suit));
            }
            _ => {}
        }
    }

    fn selection_to_foundation(&mut self) {
        let Some(game) = &self.game else {
            return;
        };
        let Some(sel) = game.selected else {
            return;
        };
        let mv = match sel {
            Selection::Waste => Move::WasteToFoundation,
            Selection::Column { column, count } if count == 1 => {
                Move::ColumnToFoundation(column)
            }
            // Dropped back where it came from.
            Selection::Foundation(_) => return,
            _ => {
                self.toast("Only the top card can go to a foundation.", ToastKind::Info);
                return;
            }
        };
        if is_legal(&game.state, &mv) {
            self.play_move(mv);
        } else {
            self.toast("That foundation is not ready for this card.", ToastKind::Info);
        }
    }

    fn double_click(&mut self, hit: Hit) {
        match hit {
            Hit::Column { column, index } => {
                let top = self
                    .game
                    .as_ref()
                    .map(|game| index + 1 == game.state.columns[column].len())
                    .unwrap_or(false);
                if top {
                    self.play_move(Move::ColumnToFoundation(column));
                }
            }
            Hit::Waste => {
                self.play_move(Move::WasteToFoundation);
            }
            _ => {}
        }
    }

    fn memo(&mut self, ui: &mut Ui, p: &Palette) {
        paper_frame(p).show(ui, |ui| {
            ui.label(theme::heading("Controls", 19.0, p.ink));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding = Vec2::new(9.0, 4.0);
                for (key, text) in [
                    ("Click", "select a card, click again to move"),
                    ("Double-click", "send to the foundation"),
                    ("Drag", "drop a card or run on a column"),
                    ("Ctrl+Z", "undo"),
                    ("Ctrl+Y", "redo"),
                    ("N", "new deal"),
                ] {
                    // A button that ignores clicks: unlike a frame, it moves whole
                    // to the next line when the window is narrow.
                    ui.add(
                        egui::Button::new(
                            RichText::new(format!("{}  {}", key, text))
                                .font(theme::sans(14.0))
                                .color(p.ink),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .sense(Sense::hover())
                        .fill(p.paper2)
                        .stroke(Stroke::new(1.0_f32, p.line_strong))
                        .corner_radius(5)
                        .min_size(Vec2::new(0.0, 28.0)),
                    );
                }
            });
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Palette) {
        if self.game.is_none() {
            paper_frame(p).show(ui, |ui| {
                ui.label(theme::heading("Preparing your first solvable deal", 19.0, p.ink));
                ui.label(theme::body(
                    "The solver is checking a deal before it is offered.",
                    13.0,
                    p.muted,
                ));
                ui.add_space(8.0);
                ui.spinner();
            });
            return;
        }
        self.deal_summary(ui, p);
        ui.add_space(6.0);
        self.valid_moves_panel(ui, p);
        ui.add_space(6.0);
        self.deal_status_panel(ui, p);
    }

    /// Whether the deal can still be won from the position on the board. The
    /// switch hides the answer and stops the search for it.
    fn deal_status_panel(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let on = self.profile.settings.deal_status;
        let (title, note, color) = if !on {
            self.outlook.job = None;
            ("", "", p.ink)
        } else if game.won {
            self.outlook.job = None;
            ("Won", "The game is won.", p.green)
        } else {
            match self.outlook.answer(game, ui.ctx()) {
                Some(Outlook::Winnable) => {
                    ("Winnable", "This deal can still be won from here.", p.green)
                }
                Some(Outlook::Blocked) => {
                    ("Blocked", "No way to win is left. Undo or restart.", p.red)
                }
                Some(Outlook::Uncertain) => (
                    "Uncertain",
                    "No way to win was found, but there may still be one.",
                    p.amber,
                ),
                None => ("Checking…", "Looking for a way to win from here.", p.muted),
            }
        };
        let panel = paper_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let switch_rect = panel_header(ui, "Deal status", p);
            if on {
                ui.label(theme::heading(title, 26.0, color));
                ui.label(theme::body(note, 13.0, p.muted));
            }
            switch_rect
        });
        if on_off_switch(ui, panel.inner, Id::new("deal_status_switch"), on, "Deal status", p) {
            self.profile.settings.deal_status = !on;
            self.profile.save();
            ui.ctx().request_repaint();
        }
    }

    /// How many cards can legally move right now, with the stock apart: turning
    /// it over is nearly always possible and would hide that nothing else is.
    /// A click shows or hides these moves, listed here and drawn on the board.
    /// The switch turns all of it off, which leaves only the title and itself.
    fn valid_moves_panel(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let on = self.profile.settings.valid_moves;
        let moves = if on { card_moves(&game.state) } else { Vec::new() };
        let count = moves.len();
        let shown = count > 0 && self.moves_shown_for.as_ref() == Some(&game.state);
        let note = if game.won {
            "The game is won."
        } else if !game.state.stock.is_empty() {
            "You can also draw from the stock."
        } else if !game.state.waste.is_empty() {
            "You can also turn the waste back over."
        } else if count == 0 && !legal_moves(&game.state).is_empty() {
            "You can only bring a card back from a foundation."
        } else if count == 0 {
            "No moves left. Undo or restart."
        } else {
            "The stock and the waste are empty."
        };
        let panel = paper_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let switch_rect = panel_header(ui, "Valid moves", p);
            if !on {
                return switch_rect;
            }
            ui.horizontal(|ui| {
                ui.label(theme::heading(count.to_string(), 40.0, p.ink));
                ui.label(theme::body(
                    if count == 1 {
                        "card move available"
                    } else {
                        "card moves available"
                    },
                    15.0,
                    p.ink,
                ));
            });
            if shown {
                for (index, mv) in moves.iter().enumerate() {
                    ui.label(theme::body(
                        format!("{}.  {}", index + 1, describe_move(&game.state, mv)),
                        14.0,
                        p.ink,
                    ));
                }
                ui.add_space(4.0);
            }
            ui.label(theme::body(note, 13.0, p.muted));
            if count > 0 {
                ui.label(theme::body(
                    if shown {
                        "Click here to hide the moves."
                    } else {
                        "Click here to show the moves."
                    },
                    13.0,
                    p.ink,
                ));
            }
            switch_rect
        });
        if count > 0 {
            // Registered after the labels, so a click on the text counts too.
            let rect = panel.response.rect;
            let response = ui
                .interact(rect, Id::new("valid_moves"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if shown || response.hovered() {
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(theme::RADIUS),
                    Stroke::new(2.0_f32, p.gold),
                    StrokeKind::Inside,
                );
            }
            if response.clicked() {
                self.moves_shown_for = if shown { None } else { Some(game.state.clone()) };
                ui.ctx().request_repaint();
            }
        }
        // Registered last, so it takes its own clicks from the panel under it.
        if on_off_switch(ui, panel.inner, Id::new("valid_moves_switch"), on, "Valid moves", p) {
            self.profile.settings.valid_moves = !on;
            self.profile.save();
            self.moves_shown_for = None;
            ui.ctx().request_repaint();
        }
    }

    fn deal_summary(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let level = game.level;
        let score = game.score;
        let label = game.label.clone();
        let solution_length = game.solution_length;
        let source = game.source.clone();
        paper_frame(p).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label(theme::small_caps("Deal", 9.5, p.muted));
                    ui.label(theme::heading(label, 21.0, p.ink));
                    ui.label(theme::body(level_blurb(level), 12.0, p.muted));
                });
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(54.0, 54.0), Sense::hover());
                    ui.painter().circle(
                        rect.center(),
                        25.0,
                        p.paper2,
                        Stroke::new(1.5_f32, p.gold),
                    );
                    ui.painter().text(
                        rect.center() - Vec2::new(0.0, 5.0),
                        Align2::CENTER_CENTER,
                        level.to_string(),
                        theme::serif(21.0),
                        p.ink,
                    );
                    ui.painter().text(
                        rect.center() + Vec2::new(0.0, 12.0),
                        Align2::CENTER_CENTER,
                        "LVL",
                        theme::sans(8.0),
                        p.muted,
                    );
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::body(level_name(level), 12.0, p.ink).strong());
                for dot in 1..=5u8 {
                    let color = if dot <= level { p.gold } else { p.line };
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, color);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::body(format!("{}/100", score), 12.0, p.muted));
                });
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            ui.columns(2, |columns| {
                meta_cell(&mut columns[0], "SOLUTION", &format!("{} moves", solution_length), p);
                meta_cell(&mut columns[1], "SOURCE", &source, p);
            });
        });
    }

    /// How many verified deals are ready per draw mode and level, and what the
    /// background solver is doing about it. Shown in the Settings dialog.
    fn pool_panel(&mut self, ui: &mut Ui, p: &Palette) {
        let pool = self.pool.lock().unwrap();
        let total = pool.total();
        let counts1 = pool.counts(DRAW_ONE);
        let counts3 = pool.counts(DRAW_THREE);
        let full = pool.most_needed_draw().is_none();
        drop(pool);
        // The worker changes the counts without any input from the player.
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        paper_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::body("Solvable deal pool", 12.0, p.ink).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::body(format!("{} deals", total), 10.5, p.muted));
                });
            });
            ui.add_space(6.0);
            for (label, counts) in [("Draw 1", counts1), ("Draw 3", counts3)] {
                ui.horizontal(|ui| {
                    ui.label(theme::body(label, 10.0, p.muted));
                    for (index, count) in counts.iter().enumerate() {
                        let frac = (*count as f32
                            / POOL_TARGETS[if label == "Draw 1" { 0 } else { 1 }][index] as f32)
                            .clamp(0.0, 1.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(count.to_string())
                                    .font(theme::sans(9.0))
                                    .color(p.muted),
                            );
                            progress_bar(ui, 18.0, frac, p, 5.0);
                            ui.label(
                                RichText::new(format!("{}", index + 1))
                                    .font(theme::sans(8.0))
                                    .color(p.muted),
                            );
                        });
                    }
                });
            }
            ui.add_space(2.0);
            ui.label(theme::body(
                if full {
                    "The pool is full. Each deal you win is replaced by a new one."
                } else {
                    "The solver is adding deals in the background. Each deal you win is replaced by a new one."
                },
                10.0,
                p.muted,
            ));
        });
    }
}

fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32, line: Color32, _p: &Palette) {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, line))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(14, 7))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(theme::sans(15.0))
                    .color(fg)
                    .strong(),
            );
        });
}

fn meta_cell(ui: &mut Ui, label: &str, value: &str, p: &Palette) {
    ui.label(theme::small_caps(label, 8.5, p.muted));
    ui.label(theme::body(value, 11.0, p.ink).strong());
}

enum DealRequest {
    Level { level: u8, draw: u8 },
    Number { number: u64, draw: u8 },
    Random { draw: u8 },
}

fn make_item(
    state: &State,
    number: u64,
    source: &str,
    config: SolveConfig,
) -> Result<PoolItem, (String, bool)> {
    let result = solve(state, config);
    let Some(moves) = result.solution else {
        let message = if result.exhausted {
            "The solver proved that this deal cannot be won.".to_string()
        } else {
            "The solver could not verify this deal within the search budget.".to_string()
        };
        return Err((message, result.exhausted));
    };
    if moves.is_empty() {
        return Err(("This position is already won.".to_string(), false));
    }
    if replay(state, &moves).is_err() {
        return Err(("The solver's solution did not replay correctly.".into(), false));
    }
    let difficulty = solvable_klondike::difficulty::score(state, result.expanded, moves.len());
    Ok(PoolItem {
        number,
        draw: state.draw,
        level: difficulty.level,
        score: difficulty.score,
        expanded: result.expanded.min(u32::MAX as usize) as u32,
        solution_length: moves.len() as u32,
        solution: solvable_klondike::moves::encode_solution(&moves),
        source: source.to_string(),
    })
}

fn create_deal(request: DealRequest) -> Result<DealOutcome, String> {
    let config = SolveConfig {
        max_nodes: 240_000,
        max_ms: 5_000,
    };
    match request {
        DealRequest::Level { level, draw } => {
            for attempt in 0..24 {
                let number = 1 + (new_random_seed() % 999_000);
                let state = Deal::numbered(number, draw)?.initial_state()?;
                let result = solve(
                    &state,
                    SolveConfig {
                        max_nodes: 180_000,
                        max_ms: 3_500,
                    },
                );
                if let Some(moves) = result.solution {
                    if replay(&state, &moves).is_ok() {
                        let difficulty =
                            solvable_klondike::difficulty::score(&state, result.expanded, moves.len());
                        if difficulty.level == level {
                            return Ok(DealOutcome {
                                item: PoolItem {
                                    number,
                                    draw: state.draw,
                                    level: difficulty.level,
                                    score: difficulty.score,
                                    expanded: result.expanded.min(u32::MAX as usize) as u32,
                                    solution_length: moves.len() as u32,
                                    solution: solvable_klondike::moves::encode_solution(&moves),
                                    source: "level".into(),
                                },
                                state,
                            });
                        }
                    }
                }
                if attempt == 23 {
                    break;
                }
            }
            Err(format!(
                "No solvable Level {} deal was ready yet. The pool is still filling; try again in a moment.",
                level
            ))
        }
        DealRequest::Number { number, draw } => {
            let state = Deal::numbered(number, draw)?.initial_state()?;
            let item = make_item(&state, number, "number", config)
                .map_err(|(message, _)| message)?;
            Ok(DealOutcome { item, state })
        }
        DealRequest::Random { draw } => {
            let mut last_error = String::new();
            for _ in 0..18 {
                let number = 1 + (new_random_seed() % 999_000);
                let state = Deal::numbered(number, draw)?.initial_state()?;
                match make_item(&state, number, "random", config) {
                    Ok(item) => return Ok(DealOutcome { item, state }),
                    Err((message, _)) => last_error = message,
                }
            }
            Err(if last_error.is_empty() {
                "No solvable random deal was found. Please try again.".into()
            } else {
                last_error
            })
        }
    }
}

impl KlondikeApp {
    fn try_pool_for(&mut self, level: u8, draw: u8) -> bool {
        let mut guard = self.pool.lock().unwrap();
        for _ in 0..8 {
            let Some(item) = guard.pick_exact(draw, level, self.pool_cursor) else {
                return false;
            };
            self.pool_cursor = self.pool_cursor.wrapping_add(1);
            if !item.verify() {
                guard.remove(item.number, item.draw);
                continue;
            }
            let state = match item.state() {
                Ok(state) => state,
                Err(_) => {
                    guard.remove(item.number, item.draw);
                    continue;
                }
            };
            drop(guard);
            self.begin_game(item, state);
            return true;
        }
        false
    }

    fn launch_new_deal(&mut self) {
        self.new_deal_error = None;
        match self.new_deal_tab {
            NewDealTab::ByLevel => {
                let level = self.new_level.clamp(1, 5);
                let draw = self.new_draw;
                self.profile.settings.level = level;
                self.profile.settings.draw = draw;
                self.profile.save();
                if self.try_pool_for(level, draw) {
                    return;
                }
                self.request_new_deal(DealRequest::Level { level, draw });
            }
            NewDealTab::Numbered => {
                let text = self.number_text.trim().replace(',', "");
                let number: u64 = match text.parse() {
                    Ok(number) => number,
                    Err(_) => {
                        self.new_deal_error = Some("Enter a deal number between 1 and 1,000,000.".into());
                        return;
                    }
                };
                if !(1..=1_000_000).contains(&number) {
                    self.new_deal_error =
                        Some("Enter a deal number between 1 and 1,000,000.".into());
                    return;
                }
                self.profile.settings.draw = self.new_draw;
                self.profile.save();
                self.request_new_deal(DealRequest::Number {
                    number,
                    draw: self.new_draw,
                });
            }
            NewDealTab::Random => {
                self.profile.settings.draw = self.new_draw;
                self.profile.save();
                self.request_new_deal(DealRequest::Random {
                    draw: self.new_draw,
                });
            }
        }
    }

    fn modal_frame(p: &Palette) -> Frame {
        Frame::new()
            .fill(p.paper)
            .stroke(Stroke::new(1.0_f32, p.line))
            .corner_radius(theme::RADIUS)
            .inner_margin(Margin::same(22))
    }

    fn modal_header(ui: &mut Ui, title: &str, subtitle: &str, p: &Palette) -> bool {
        let mut close = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(theme::heading(title, 23.0, p.ink));
                if !subtitle.is_empty() {
                    ui.label(theme::body(subtitle, 12.5, p.muted));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("✕").font(theme::sans(15.0)).color(p.muted),
                        )
                        .fill(p.paper2)
                        .stroke(Stroke::new(1.0_f32, p.line))
                        .corner_radius(16)
                        .min_size(Vec2::new(32.0, 32.0)),
                    )
                    .clicked()
                {
                    close = true;
                }
            });
        });
        close
    }

    fn show_modals(&mut self, ctx: &egui::Context, p: &Palette) {
        match self.modal {
            Modal::None => {}
            Modal::NewDeal => self.modal_new_deal(ctx, p),
            Modal::Stats => self.modal_stats(ctx, p),
            Modal::Settings => self.modal_settings(ctx, p),
            Modal::Tutorial => self.modal_tutorial(ctx, p),
            Modal::ConfirmRestart => self.modal_confirm_restart(ctx, p),
            Modal::ConfirmReset(kind) => self.modal_confirm_reset(ctx, p, kind),
            Modal::Win => self.modal_win(ctx, p),
        }
    }

    fn modal_new_deal(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let response = egui::Modal::new(Id::new("modal_new_deal"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(760.0);
                if Self::modal_header(
                    ui,
                    "New deal",
                    "Choose a difficulty, a deal number or a random deal.",
                    p,
                ) {
                    close = true;
                }
                ui.add_space(10.0);
                let tabs = [
                    ("By level", NewDealTab::ByLevel),
                    ("Numbered", NewDealTab::Numbered),
                    ("Random", NewDealTab::Random),
                ];
                ui.horizontal(|ui| {
                    for (label, tab) in tabs {
                        let active = self.new_deal_tab == tab;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label)
                                        .font(theme::sans(12.0))
                                        .color(if active { p.ink } else { p.muted })
                                        .strong(),
                                )
                                .fill(if active { p.paper2 } else { p.paper })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if active { p.gold } else { p.line },
                                ))
                                .corner_radius(8)
                                .min_size(Vec2::new(104.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.new_deal_tab = tab;
                            self.new_deal_error = None;
                        }
                    }
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                match self.new_deal_tab {
                    NewDealTab::ByLevel => {
                        ui.label(theme::body(
                            "Every deal is solved and replayed before it is offered. The pool fills in the background.",
                            12.0,
                            p.muted,
                        ));
                        ui.add_space(8.0);
                        let counts = {
                            let pool = self.pool.lock().unwrap();
                            pool.counts(self.new_draw)
                        };
                        ui.columns(5, |columns| {
                            for level in 1..=5u8 {
                                let selected = self.new_level == level;
                                let count = counts[(level - 1) as usize];
                                if level_card(
                                    &mut columns[(level - 1) as usize],
                                    level,
                                    count,
                                    selected,
                                    p,
                                ) {
                                    self.new_level = level;
                                }
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::body("Draw mode", 12.0, p.ink).strong());
                            for draw in [DRAW_ONE, DRAW_THREE] {
                                let label = if draw == DRAW_ONE { "Draw 1" } else { "Draw 3" };
                                let active = self.new_draw == draw;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .font(theme::sans(12.0))
                                                .color(if active {
                                                    Color32::from_rgb(0x1c, 0x24, 0x1f)
                                                } else {
                                                    p.ink
                                                })
                                                .strong(),
                                        )
                                        .fill(if active { p.gold } else { p.paper2 })
                                        .stroke(Stroke::new(1.0_f32, p.line_strong))
                                        .corner_radius(7)
                                        .min_size(Vec2::new(90.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    self.new_draw = draw;
                                }
                            }
                            ui.label(theme::body(level_blurb(self.new_level), 11.0, p.muted));
                        });
                        ui.add_space(8.0);
                        ui.checkbox(
                            &mut self.profile.settings.safe_autoplay,
                            theme::body(
                                "Safe auto-play (Aces, 2s and cards that cannot block a run)",
                                12.0,
                                p.ink,
                            ),
                        );
                    }
                    NewDealTab::Numbered => {
                        ui.label(theme::body(
                            "Pick a number from 1 to 1,000,000. The deal is only offered if the solver finds and replays a solution.",
                            12.0,
                            p.muted,
                        ));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::body("Deal number", 12.0, p.ink).strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.number_text)
                                    .char_limit(9)
                                    .desired_width(140.0)
                                    .hint_text("e.g. 2024"),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::body("Draw mode", 12.0, p.ink).strong());
                            for draw in [DRAW_ONE, DRAW_THREE] {
                                let label = if draw == DRAW_ONE { "Draw 1" } else { "Draw 3" };
                                let active = self.new_draw == draw;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .font(theme::sans(12.0))
                                                .color(if active { p.ink } else { p.muted }),
                                        )
                                        .fill(if active { p.amber_soft } else { p.paper2 })
                                        .stroke(Stroke::new(1.0_f32, p.line_strong))
                                        .corner_radius(7)
                                        .min_size(Vec2::new(82.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    self.new_draw = draw;
                                }
                            }
                        });
                    }
                    NewDealTab::Random => {
                        ui.label(theme::body(
                            "A fresh deal is generated, solved and replayed before it is dealt. Unsolvable deals are discarded and another is tried.",
                            12.0,
                            p.muted,
                        ));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::body("Draw mode", 12.0, p.ink).strong());
                            for draw in [DRAW_ONE, DRAW_THREE] {
                                let label = if draw == DRAW_ONE { "Draw 1" } else { "Draw 3" };
                                let active = self.new_draw == draw;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .font(theme::sans(12.0))
                                                .color(if active { p.ink } else { p.muted }),
                                        )
                                        .fill(if active { p.amber_soft } else { p.paper2 })
                                        .stroke(Stroke::new(1.0_f32, p.line_strong))
                                        .corner_radius(7)
                                        .min_size(Vec2::new(82.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    self.new_draw = draw;
                                }
                            }
                        });
                    }
                }
                ui.add_space(10.0);
                if let Some(error) = &self.new_deal_error {
                    ui.label(
                        RichText::new(error)
                            .font(theme::sans(11.5))
                            .color(p.danger),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if let Some(pending) = &self.pending_deal {
                        ui.spinner();
                        let _ = pending;
                        ui.label(theme::body(
                            "Checking the deal before dealing it…",
                            11.5,
                            p.amber,
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Cancel", false, p, 32.0).clicked() {
                                self.pending_deal = None;
                                close = true;
                            }
                        });
                    } else {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Play this deal", true, p, 32.0).clicked() {
                                self.launch_new_deal();
                            }
                            if button(ui, "Cancel", false, p, 32.0).clicked() {
                                close = true;
                            }
                        });
                    }
                });
            });
        if close || response.backdrop_response.clicked() {
            self.pending_deal = None;
            self.modal = Modal::None;
        }
    }

    fn modal_stats(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let profile = &self.profile;
        let games = profile.games;
        let wins = profile.wins;
        let win_rate = (profile.win_rate() * 100.0).round() as u32;
        let average = format_time(profile.average_time());
        let games_by_level = profile.games_by_level;
        let wins_by_level = profile.wins_by_level;
        let recent = profile.recent.clone();
        let response = egui::Modal::new(Id::new("modal_stats"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(720.0);
                if Self::modal_header(
                    ui,
                    "Statistics",
                    "Your games and your progress.",
                    p,
                ) {
                    close = true;
                }
                ui.add_space(8.0);
                ui.columns(3, |cols| {
                    stat_card(&mut cols[0], "GAMES", &games.to_string(), &format!("{} won", wins), p);
                    stat_card(
                        &mut cols[1],
                        "WIN RATE",
                        &format!("{} %", win_rate),
                        &format!("over {} game{}", games, if games == 1 { "" } else { "s" }),
                        p,
                    );
                    stat_card(&mut cols[2], "AVERAGE TIME", &average, "won games", p);
                });
                ui.add_space(12.0);
                ui.label(theme::small_caps("By level", 9.5, p.muted));
                for level in 1..=5u8 {
                    let idx = (level - 1) as usize;
                    let games = games_by_level[idx];
                    let wins = wins_by_level[idx];
                    let fraction = if games > 0 {
                        wins as f32 / games as f32
                    } else {
                        0.0
                    };
                    ui.horizontal(|ui| {
                        ui.label(theme::body(
                            format!("Lv. {} · {}", level, level_name(level)),
                            11.5,
                            p.ink,
                        ));
                        let width = (ui.available_width() - 100.0).max(60.0);
                        progress_bar(ui, width, fraction, p, 8.0);
                        ui.label(theme::body(
                            format!("{} / {}", wins, games),
                            10.5,
                            p.muted,
                        ));
                    });
                }
                ui.add_space(10.0);
                ui.label(theme::small_caps("Recent games", 9.5, p.muted));
                if recent.is_empty() {
                    ui.label(theme::body("Your first game will appear here.", 11.5, p.muted));
                } else {
                    ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for record in recent.iter().rev().take(12) {
                            Frame::new()
                                .fill(p.paper2)
                                .stroke(Stroke::new(1.0_f32, p.line))
                                .corner_radius(6)
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let color = if record.won { p.green } else { p.muted };
                                        ui.label(
                                            RichText::new(if record.won { "Win" } else { "Loss" })
                                                .font(theme::sans(10.5))
                                                .color(color)
                                                .strong(),
                                        );
                                        ui.label(theme::body(
                                            format!("Lv. {} · {}", record.level, format_time(record.seconds)),
                                            10.5,
                                            p.ink,
                                        ));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(theme::body(
                                                record.label.clone(),
                                                9.5,
                                                p.muted,
                                            ));
                                        });
                                    });
                                });
                        }
                    });
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Close", false, p, 32.0).clicked() {
                        close = true;
                    }
                });
            });
        if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    fn modal_settings(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let mut reset = None;
        let response = egui::Modal::new(Id::new("modal_settings"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(500.0);
                if Self::modal_header(
                    ui,
                    "Settings",
                    "Everything stays on this computer.",
                    p,
                ) {
                    close = true;
                }
                ui.add_space(8.0);
                // The header and the bottom buttons stay in view; only the options
                // scroll when the window is too short for all of them.
                let options_height = (ctx.screen_rect().height() - 220.0).max(120.0);
                ScrollArea::vertical()
                    .max_height(options_height)
                    .show(ui, |ui| {
                        ui.label(theme::small_caps("Appearance", 9.5, p.muted));
                        ui.horizontal(|ui| {
                            let dark = self.profile.settings.dark;
                            if ui
                                .add(egui::Button::new(RichText::new("Light felt").font(theme::sans(12.0)))
                                    .fill(if !dark { p.paper2 } else { p.paper })
                                    .stroke(Stroke::new(1.0_f32, if !dark { p.gold } else { p.line }))
                                    .corner_radius(7)
                                    .min_size(Vec2::new(120.0, 30.0)))
                                .clicked()
                            {
                                self.profile.settings.dark = false;
                                self.profile.save();
                            }
                            if ui
                                .add(egui::Button::new(RichText::new("Dark felt").font(theme::sans(12.0)))
                                    .fill(if dark { p.paper2 } else { p.paper })
                                    .stroke(Stroke::new(1.0_f32, if dark { p.gold } else { p.line }))
                                    .corner_radius(7)
                                    .min_size(Vec2::new(120.0, 30.0)))
                                .clicked()
                            {
                                self.profile.settings.dark = true;
                                self.profile.save();
                            }
                        });
                        ui.add_space(10.0);
                        ui.label(theme::small_caps("Play", 9.5, p.muted));
                        if ui
                            .checkbox(
                                &mut self.profile.settings.safe_autoplay,
                                theme::body("Safe auto-play", 12.0, p.ink),
                            )
                            .changed()
                        {
                            self.profile.save();
                        }
                        ui.label(theme::body(
                            "Aces, 2s and cards that cannot block a tableau run go up automatically.",
                            10.5,
                            p.muted,
                        ));
                        if ui
                            .checkbox(
                                &mut self.profile.settings.animations,
                                theme::body("Card lift and drag preview", 12.0, p.ink),
                            )
                            .changed()
                        {
                            self.profile.save();
                        }
                        ui.add_space(10.0);
                        ui.label(theme::small_caps("Sound", 9.5, p.muted));
                        if music_settings(ui, &mut self.profile.settings, p) {
                            self.profile.save();
                        }
                        ui.add_space(10.0);
                        ui.label(theme::small_caps("Default game", 9.5, p.muted));
                        ui.horizontal(|ui| {
                            ui.label(theme::body("Draw mode", 12.0, p.ink));
                            for draw in [DRAW_ONE, DRAW_THREE] {
                                let label = if draw == DRAW_ONE { "Draw 1" } else { "Draw 3" };
                                let active = self.profile.settings.draw == draw;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .font(theme::sans(12.0))
                                                .color(if active { p.ink } else { p.muted }),
                                        )
                                        .fill(if active { p.amber_soft } else { p.paper2 })
                                        .stroke(Stroke::new(1.0_f32, p.line_strong))
                                        .corner_radius(7)
                                        .min_size(Vec2::new(80.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    self.profile.settings.draw = draw;
                                    self.new_draw = draw;
                                    self.profile.save();
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(theme::body("Level", 12.0, p.ink));
                            for level in 1..=5u8 {
                                let active = self.profile.settings.level == level;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(level.to_string())
                                                .font(theme::sans(12.0))
                                                .color(if active { p.ink } else { p.muted }),
                                        )
                                        .fill(if active { p.amber_soft } else { p.paper2 })
                                        .stroke(Stroke::new(1.0_f32, p.line))
                                        .corner_radius(6)
                                        .min_size(Vec2::new(34.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    self.profile.settings.level = level;
                                    self.new_level = level;
                                    self.profile.save();
                                }
                            }
                        });
                        ui.add_space(10.0);
                        self.pool_panel(ui, p);
                        ui.add_space(2.0);
                        ui.label(theme::body(
                            "Statistics and the solvable deal pool live in your user data folder. Nothing is sent over the network.",
                            10.5,
                            p.muted,
                        ));
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button(ui, "Reset all progress...", false, p, 32.0).clicked() {
                        reset = Some(ResetKind::Progress);
                    }
                    if button(ui, "Reset preferences...", false, p, 32.0).clicked() {
                        reset = Some(ResetKind::Preferences);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Close", true, p, 32.0).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        } else if let Some(kind) = reset {
            self.modal = Modal::ConfirmReset(kind);
        }
    }

    /// The game restarts only when the gold button is clicked here. Cancel, the X,
    /// a click outside and Esc go back to the game as it was.
    fn modal_confirm_restart(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let mut confirm = false;
        let response = egui::Modal::new(Id::new("modal_confirm_restart"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                if Self::modal_header(ui, "Restart this deal?", "This cannot be undone.", p) {
                    close = true;
                }
                ui.add_space(8.0);
                ui.label(theme::body(
                    "The same deal starts over from the beginning. Your moves, the undo history and the playing time are lost.",
                    12.0,
                    p.ink,
                ));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false, p, 32.0).clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Restart", true, p, 32.0).clicked() {
                            confirm = true;
                        }
                    });
                });
            });
        if confirm {
            if let Some(game) = &mut self.game {
                game.restart();
            }
            self.save_game();
            self.modal = Modal::None;
        } else if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    /// Nothing is reset until the gold button is clicked here. Cancel goes back to the
    /// settings; the X, a click outside and Esc close the dialog.
    fn modal_confirm_reset(&mut self, ctx: &egui::Context, p: &Palette, kind: ResetKind) {
        let (title, subtitle, sections, action) = match kind {
            ResetKind::Progress => (
                "Reset all progress?",
                "This cannot be undone.",
                [
                    (
                        "Erased",
                        "The list of deals you have won, all statistics and recent games, and the game in progress. The pool goes back to its starter deals and the solver fills it again.",
                    ),
                    (
                        "Kept",
                        "Your preferences: theme, auto-play, card animation, music, default draw mode and level.",
                    ),
                ],
                "Reset progress",
            ),
            ResetKind::Preferences => (
                "Reset preferences?",
                "Your progress is not affected.",
                [
                    (
                        "Back to defaults",
                        "Theme, auto-play, card animation, Valid moves and Deal status panels, music, default draw mode and level.",
                    ),
                    (
                        "Kept",
                        "The deals you have won, the deal pool, all statistics and the game in progress.",
                    ),
                ],
                "Reset preferences",
            ),
        };
        let mut close = false;
        let mut cancel = false;
        let mut confirm = false;
        let response = egui::Modal::new(Id::new("modal_confirm_reset"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                if Self::modal_header(ui, title, subtitle, p) {
                    close = true;
                }
                ui.add_space(8.0);
                for (heading, text) in sections {
                    ui.label(theme::small_caps(heading, 9.5, p.muted));
                    ui.label(theme::body(text, 12.0, p.ink));
                    ui.add_space(6.0);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false, p, 32.0).clicked() {
                        cancel = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, action, true, p, 32.0).clicked() {
                            confirm = true;
                        }
                    });
                });
            });
        if confirm {
            match kind {
                ResetKind::Progress => self.reset_progress(),
                ResetKind::Preferences => self.reset_preferences(),
            }
        } else if cancel {
            self.modal = Modal::Settings;
        } else if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    fn modal_win(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let mut new_deal = false;
        let Some(game) = &self.game else {
            self.modal = Modal::None;
            return;
        };
        let moves = game.history.len();
        let seconds = game.elapsed();
        let moves_line = format!("{} moves · {} · {}", moves, format_time(seconds), "won");
        let response = egui::Modal::new(Id::new("modal_win"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.vertical_centered(|ui| {
                    let (circle, _) = ui.allocate_exact_size(Vec2::new(74.0, 74.0), Sense::hover());
                    ui.painter().circle_filled(circle.center(), 34.0, p.amber_soft);
                    ui.painter().circle_stroke(
                        circle.center(),
                        34.0,
                        Stroke::new(2.0_f32, p.gold),
                    );
                    ui.painter().text(
                        circle.center(),
                        Align2::CENTER_CENTER,
                        "♛",
                        FontId::new(36.0, egui::FontFamily::Proportional),
                        p.gold,
                    );
                    ui.add_space(6.0);
                    ui.label(theme::heading("Deal won!", 25.0, p.ink));
                    ui.add_space(8.0);
                    ui.label(theme::body(moves_line.clone(), 12.0, p.ink));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if button(ui, "New deal", true, p, 34.0).clicked() {
                            new_deal = true;
                        }
                        if button(ui, "Look at the board", false, p, 34.0).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if new_deal {
            self.modal = Modal::NewDeal;
            self.new_deal_tab = NewDealTab::ByLevel;
            self.new_level = self.profile.settings.level.clamp(1, 5);
            self.new_draw = self.profile.settings.draw;
        } else if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (undo, redo, new_deal, escape) = ctx.input_mut(|input| {
            // egui ignores an extra Shift when matching, so Ctrl+Shift+Z has to
            // be consumed before Ctrl+Z.
            let redo_shift = input.consume_key(
                egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                egui::Key::Z,
            );
            (
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Z),
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Y) || redo_shift,
                input.key_pressed(egui::Key::N),
                input.key_pressed(egui::Key::Escape),
            )
        });
        if escape {
            if self.modal != Modal::None {
                if self.modal == Modal::NewDeal {
                    // Same as Cancel: a deal still being checked is dropped.
                    self.pending_deal = None;
                }
                self.modal = Modal::None;
            } else if let Some(game) = &mut self.game {
                game.selected = None;
            }
            return;
        }
        if self.modal != Modal::None {
            return;
        }
        if new_deal {
            self.modal = Modal::NewDeal;
            self.new_deal_error = None;
            return;
        }
        if undo {
            self.undo_move();
        }
        if redo {
            self.redo_move();
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context, p: &Palette) {
        self.toasts
            .retain(|toast| toast.at.elapsed().as_secs_f32() < 3.6);
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(Id::new("toasts"))
            .anchor(Align2::LEFT_BOTTOM, Vec2::new(20.0, -18.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    for toast in &self.toasts {
                        let (fill, line) = match toast.kind {
                            ToastKind::Good => (p.green_soft, p.green),
                            ToastKind::Info => (p.paper2, p.line_strong),
                            ToastKind::Warn => (p.amber_soft, p.amber),
                        };
                        Frame::new()
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, line))
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&toast.text)
                                        .font(theme::sans(11.5))
                                        .color(p.ink),
                                );
                            });
                    }
                });
            });
    }
}

fn level_card(ui: &mut Ui, level: u8, count: usize, selected: bool, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 92.0), Sense::click());
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        if selected { p.paper2 } else { p.paper },
        Stroke::new(if selected { 2.0 } else { 1.0_f32 }, if selected { p.gold } else { p.line }),
        StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.center().x, rect.top() + 14.0),
        Align2::CENTER_TOP,
        level.to_string(),
        theme::serif(22.0),
        p.ink,
    );
    ui.painter().text(
        Pos2::new(rect.center().x, rect.top() + 42.0),
        Align2::CENTER_TOP,
        level_name(level),
        theme::sans(10.0),
        p.muted,
    );
    ui.painter().text(
        Pos2::new(rect.center().x, rect.top() + 58.0),
        Align2::CENTER_TOP,
        format!("{} available", count),
        theme::sans(9.0),
        p.amber,
    );
    let track = Rect::from_min_size(
        Pos2::new(rect.left() + 12.0, rect.bottom() - 14.0),
        Vec2::new(rect.width() - 24.0, 4.0),
    );
    ui.painter().rect_filled(track, CornerRadius::same(2), p.line);
    let frac = (count as f32 / 6.0).clamp(0.0, 1.0);
    ui.painter().rect_filled(
        Rect::from_min_size(track.min, Vec2::new(track.width() * frac, 4.0)),
        CornerRadius::same(2),
        p.gold,
    );
    response.clicked()
}

fn stat_card(ui: &mut Ui, label: &str, value: &str, note: &str, p: &Palette) {
    Frame::new()
        .fill(p.paper2)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.label(theme::small_caps(label, 8.5, p.muted));
            ui.label(theme::heading(value, 20.0, p.ink));
            ui.label(theme::body(note, 10.0, p.muted));
        });
}

impl eframe::App for KlondikeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_deal();
        self.poll_solve();
        let settings = &self.profile.settings;
        let tune = (settings.tune as usize).clamp(1, TUNES.len()) - 1;
        self.music.set(settings.music.then_some(tune));
        if self.profile.settings.dark != self.last_dark {
            theme::apply_visuals(ctx, &self.profile.settings);
            self.last_dark = self.profile.settings.dark;
        }
        let p = theme::palette(self.profile.settings.dark);
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        theme::paint_background(&painter, screen, &p);

        egui::TopBottomPanel::top("topbar")
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(18, 10)),
            )
            .show(ctx, |ui| {
                self.topbar(ui, &p);
            });

        let sidebar_w = (screen.width() * 0.285).clamp(318.0, 382.0);
        egui::SidePanel::right("sidebar")
            .resizable(false)
            .exact_width(sidebar_w)
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(8, 0)),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("sidebar_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.sidebar(ui, &p);
                        ui.add_space(16.0);
                    });
            });

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(18, 4)),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("left_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.left_column(ui, &p);
                        ui.add_space(18.0);
                    });
            });

        self.keyboard(ctx);
        self.show_modals(ctx, &p);
        self.show_toasts(ctx, &p);

        if self.pending_deal.is_some() || !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl Drop for KlondikeApp {
    fn drop(&mut self) {
        if let Some(worker) = &self.worker {
            worker.stop_now();
        }
        if let Ok(mut pool) = self.pool.lock() {
            pool.save();
        }
        self.profile.save();
        self.save_game();
    }
}

#[cfg(test)]
mod music_settings_tests {
    use super::*;

    /// Click at `at`, and tell whether something changed.
    fn click(ctx: &egui::Context, settings: &mut Settings, at: Pos2) -> bool {
        let p = theme::palette(false);
        let mut changed = false;
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 580.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(Frame::new()).show(ctx, |ui| {
                    // The dialog is this wide: the names must wrap inside it.
                    let shown = ui.allocate_ui(Vec2::new(500.0, 200.0), |ui| {
                        changed |= music_settings(ui, settings, &p);
                    });
                    let width = shown.response.rect.width();
                    assert!(width <= 500.5, "{width}");
                });
            });
        }
        changed
    }

    #[test]
    fn every_piece_can_be_chosen_and_the_music_turned_off() {
        let ctx = egui::Context::default();
        theme::apply_fonts(&ctx);
        let mut settings = Settings::default();
        let mut chosen = Vec::new();
        let mut turned_off = false;
        for y in (4..120).step_by(8) {
            for x in (4..500).step_by(16) {
                let before = settings.clone();
                if click(&ctx, &mut settings, Pos2::new(x as f32, y as f32)) {
                    if settings.music && !chosen.contains(&settings.tune) {
                        chosen.push(settings.tune);
                    }
                    turned_off |= before.music && !settings.music && before.tune == settings.tune;
                }
            }
        }
        chosen.sort();
        assert_eq!(chosen, [1, 2, 3, 4, 5]);
        assert!(turned_off);
    }
}

#[cfg(test)]
mod board_tests {
    use super::*;
    use solvable_klondike::cards::{card, Card, CLUBS, DIAMONDS, HEARTS, SPADES};

    fn state_with(columns: &[&[Card]]) -> State {
        let mut state = State::new_empty(DRAW_ONE);
        for (index, cards) in columns.iter().enumerate() {
            state.columns[index] = cards.to_vec();
            state.face_up[index] = cards.len() as u8;
        }
        state
    }

    fn board_area() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))
    }

    fn deal_one_item() -> PoolItem {
        let deal = Deal::numbered(1, DRAW_ONE).unwrap().initial_state().unwrap();
        let moves = solve(&deal, SolveConfig::default())
            .solution
            .expect("deal 1 is solvable");
        PoolItem {
            number: 1,
            draw: DRAW_ONE,
            level: 1,
            score: 1,
            expanded: 1,
            solution_length: moves.len() as u32,
            solution: solvable_klondike::moves::encode_solution(&moves),
            source: String::new(),
        }
    }

    fn game(state: State) -> Game {
        let item = deal_one_item();
        let deal = item.state().unwrap();
        // Start from a real deal, then swap in the position under test.
        let mut game = Game::new(&item, deal).expect("the solution replays");
        game.initial = state.clone();
        game.state = state;
        game
    }

    /// Everything is home except two Kings, one in each of two columns.
    fn two_moves_from_winning() -> (State, Vec<Move>) {
        let mut state = state_with(&[&[card(13, CLUBS)], &[card(13, DIAMONDS)]]);
        state.foundations = [12, 12, 13, 13];
        let moves = vec![Move::ColumnToFoundation(0), Move::ColumnToFoundation(1)];
        (state, moves)
    }

    #[test]
    fn redoing_the_winning_move_wins_again() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state);
        for mv in moves {
            game.play(mv, false);
        }
        assert!(game.won);
        assert!(game.undo());
        assert!(!game.won);
        assert!(game.redo());
        assert!(game.won && game.ended.is_some());
    }

    fn wait_for_outlook(watch: &mut OutlookWatch, game: &Game) -> Outlook {
        let ctx = egui::Context::default();
        for _ in 0..3000 {
            if let Some(outlook) = watch.answer(game, &ctx) {
                return outlook;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("the search never answered");
    }

    #[test]
    fn the_outlook_follows_the_game_and_its_undo_history() {
        let item = deal_one_item();
        let mut game = Game::new(&item, item.state().unwrap()).unwrap();
        let mut watch = OutlookWatch::default();
        assert_eq!(wait_for_outlook(&mut watch, &game), Outlook::Winnable);
        for mv in item.moves().unwrap() {
            assert!(game.play(mv, false));
            assert_eq!(wait_for_outlook(&mut watch, &game), Outlook::Winnable);
            // Stop after a move that is more than a turn of the stock.
            if game.history.len() >= 20 && !matches!(mv, Move::Draw | Move::Recycle) {
                break;
            }
        }
        // What is known of one position settles those before and after it.
        let ctx = egui::Context::default();
        watch.known.clear();
        watch.known.insert(rewound(&game.state), Outlook::Winnable);
        assert!(game.undo());
        assert_eq!(watch.answer(&game, &ctx), Some(Outlook::Winnable));
        assert!(watch.job.is_none());
        watch.known.insert(rewound(&game.state), Outlook::Blocked);
        watch.known.remove(&rewound(&game.redo[0].after));
        assert!(game.redo());
        assert_eq!(watch.answer(&game, &ctx), Some(Outlook::Blocked));
        game.restart();
        assert_eq!(watch.answer(&game, &ctx), Some(Outlook::Winnable));
    }

    /// The same trip as closing and reopening the application.
    fn close_and_reopen(game: &Game, name: &str) -> Option<Game> {
        let dir = std::env::temp_dir().join(format!("klondike-{}-{}", name, std::process::id()));
        let path = dir.join("game.json");
        game.to_saved()?.save(&path);
        let loaded = SavedGame::load(&path);
        let _ = std::fs::remove_dir_all(dir);
        loaded.map(Game::from_saved)
    }

    #[test]
    fn a_reopened_game_resumes_with_its_undo_history_and_time() {
        let item = deal_one_item();
        let mut game = Game::new(&item, item.state().unwrap()).unwrap();
        for mv in item.moves().unwrap().into_iter().take(12) {
            game.play(mv, false);
        }
        assert!(game.undo() && game.undo() && game.undo());
        game.earlier_seconds = 754;

        let mut back = close_and_reopen(&game, "resume").expect("the game is restored");
        assert!(back.state == game.state && back.initial == game.initial);
        assert_eq!((back.history.len(), back.redo.len()), (9, 3));
        assert_eq!((back.number, back.level, back.score), (1, 1, 1));
        assert!((754..760).contains(&back.elapsed()));
        assert!(back.touched && !back.recorded && !back.won);

        // Both games then follow the same line to its end and back.
        while game.redo() {
            assert!(back.redo());
            assert!(back.state == game.state);
        }
        assert!(!back.redo());
        while game.undo() {
            assert!(back.undo());
            assert!(back.state == game.state);
        }
        assert!(!back.undo());
        assert!(back.state == back.initial);

        // A restart also forgets the time of the earlier launches.
        back.restart();
        assert!(back.elapsed() < 5);
    }

    #[test]
    fn a_won_game_is_not_saved() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state);
        for mv in moves {
            game.play(mv, false);
        }
        assert!(game.won);
        assert!(game.to_saved().is_none());
    }

    #[test]
    fn a_damaged_save_is_refused() {
        let item = deal_one_item();
        let game = Game::new(&item, item.state().unwrap()).unwrap();
        let saved = game.to_saved().unwrap();
        assert!(saved.validate().is_ok());

        let mut broken = saved.clone();
        broken.current = 1;
        assert!(broken.validate().is_err());
        let mut broken = saved.clone();
        broken.positions[0].stock.pop();
        assert!(broken.validate().is_err());
        let mut broken = saved.clone();
        broken.number = 2;
        assert!(broken.validate().is_err());
        let mut broken = saved;
        broken.positions.clear();
        assert!(broken.validate().is_err());
    }

    #[test]
    fn only_a_won_game_retires_its_deal() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state);
        let mut pool = Pool::default();
        assert!(pool.insert(deal_one_item()));

        // Started, played, undone and restarted: the deal stays.
        assert!(!retire_won_deal(&mut pool, &game));
        assert!(game.play(moves[0], false));
        assert!(!retire_won_deal(&mut pool, &game));
        assert!(game.undo());
        assert!(!retire_won_deal(&mut pool, &game));
        game.restart();
        assert!(!retire_won_deal(&mut pool, &game));
        assert!(pool.contains(1, DRAW_ONE));

        for mv in moves {
            assert!(game.play(mv, false));
        }
        game.walkthrough_used = true;
        assert!(retire_won_deal(&mut pool, &game));
        assert!(!pool.contains(1, DRAW_ONE));

        // Undoing and redoing the winning move changes nothing more.
        assert!(game.undo());
        assert!(!retire_won_deal(&mut pool, &game));
        assert!(game.redo());
        assert!(!retire_won_deal(&mut pool, &game));
        assert!(!pool.contains(1, DRAW_ONE));
        assert_eq!(pool.won.len(), 1);
    }

    #[test]
    fn a_position_without_a_deal_number_is_not_recorded() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state);
        game.number = 0;
        for mv in moves {
            game.play(mv, false);
        }
        let mut pool = Pool::default();
        assert!(game.won);
        assert!(!retire_won_deal(&mut pool, &game));
        assert!(pool.won.is_empty());
    }

    #[test]
    fn valid_moves_count_cards_but_not_the_stock() {
        // The 6 goes onto the black 7, and the 7 onto the red 8.
        let mut state = state_with(&[&[card(6, HEARTS)], &[card(7, CLUBS)], &[card(8, DIAMONDS)]]);
        assert_eq!(card_moves(&state).len(), 2);
        state.stock = vec![card(12, CLUBS)];
        assert_eq!(card_moves(&state).len(), 2);
        // Once drawn, the Queen has nowhere to go.
        let drawn = apply(&state, &Move::Draw).unwrap();
        assert_eq!(card_moves(&drawn).len(), 2);
    }

    #[test]
    fn a_king_counts_once_however_many_columns_are_empty() {
        // Columns 2 to 7 are empty; a king waits in column 1 and in the waste.
        let mut state = state_with(&[&[card(2, DIAMONDS), card(13, HEARTS)]]);
        state.waste = vec![card(13, CLUBS)];
        let to_last = Move::ColumnToColumn { src: 0, count: 1, dest: 6 };
        assert!(is_legal(&state, &to_last));
        assert_eq!(
            card_moves(&state),
            vec![
                Move::ColumnToColumn { src: 0, count: 1, dest: 1 },
                Move::WasteToColumn(1),
            ]
        );
    }

    #[test]
    fn equivalent_parents_are_both_counted() {
        // The 6 can leave one black 7 for the other.
        let state = state_with(&[&[card(7, CLUBS), card(6, HEARTS)], &[card(7, SPADES)]]);
        assert_eq!(
            card_moves(&state),
            vec![Move::ColumnToColumn { src: 0, count: 1, dest: 1 }]
        );
    }

    #[test]
    fn every_valid_move_can_be_drawn_on_the_board() {
        // A run, an empty column and the waste; the 2 of hearts could come back
        // from its foundation, which is legal but not shown.
        let mut state = state_with(&[
            &[card(9, CLUBS), card(8, HEARTS), card(7, CLUBS)],
            &[card(9, CLUBS)],
            &[card(2, DIAMONDS), card(13, HEARTS)],
            &[],
            &[card(8, DIAMONDS)],
            &[card(3, CLUBS)],
        ]);
        state.foundations[DIAMONDS as usize] = 1;
        state.foundations[HEARTS as usize] = 2;
        state.waste = vec![card(3, HEARTS)];
        let layout = BoardLayout::compute(board_area(), &state, true);
        let moves = card_moves(&state);
        assert!(moves.contains(&Move::WasteToFoundation));
        assert!(moves.contains(&Move::ColumnToColumn { src: 0, count: 2, dest: 1 }));
        assert!(moves.contains(&Move::ColumnToColumn { src: 2, count: 1, dest: 3 }));
        let back = Move::FoundationToColumn { suit: HEARTS as usize, dest: 5 };
        assert!(is_legal(&state, &back));
        assert!(!moves.contains(&back));
        for mv in &moves {
            let (from, to) = move_rects(&layout, &state, mv).expect("the move has a place");
            assert_ne!(from, to);
        }
        let (from, to) =
            move_rects(&layout, &state, &Move::ColumnToColumn { src: 0, count: 2, dest: 1 })
                .unwrap();
        assert_eq!(from.top(), layout.columns[0].cards[1].top());
        assert_eq!(to, layout.columns[1].cards[0]);
    }

    #[test]
    fn a_tall_column_stays_inside_the_board() {
        let cards: Vec<Card> = (0..19).collect();
        let state = state_with(&[&cards]);
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 430.0));
        let layout = BoardLayout::compute(area, &state, true);
        let last = layout.columns[0].cards.last().unwrap();
        assert!(last.bottom() <= area.bottom(), "{} > {}", last.bottom(), area.bottom());
    }

    #[test]
    fn a_drop_never_indexes_past_the_measured_layout() {
        // Column 2 holds 8♦ 7♣; the 6♥ on top of column 1 is dropped on it.
        let before = state_with(&[&[card(6, HEARTS)], &[card(8, DIAMONDS), card(7, CLUBS)]]);
        let layout = BoardLayout::compute(board_area(), &before, true);
        let mv = Move::ColumnToColumn {
            src: 0,
            count: 1,
            dest: 1,
        };
        let after = apply(&before, &mv).expect("the drop is a legal move");

        // The layout still describes the position before the drop...
        assert_eq!(layout.columns[1].cards.len(), 2);
        assert_eq!(after.columns[1].len(), 3);
        // ...so the new card has no rectangle, and painting must skip it
        // instead of reading past the end of the vector.
        assert!(layout.columns[1].card_rect(2).is_none());
        let painted = after.columns[1]
            .iter()
            .enumerate()
            .filter_map(|(index, _)| layout.columns[1].card_rect(index))
            .count();
        assert_eq!(painted, 2);

        // Measuring the new position gives a rectangle for every card.
        let fresh = BoardLayout::compute(board_area(), &after, true);
        assert_eq!(fresh.columns[1].cards.len(), 3);
    }

    #[test]
    fn a_long_column_squeezes_its_card_backs_before_its_faces() {
        let card_h = 150.0;
        assert_eq!(column_offsets(card_h, 400.0, 3, 3), (card_h * 0.18, card_h * 0.27));

        let (down, up) = column_offsets(card_h, 270.0, 6, 6);
        assert!(down < card_h * 0.18);
        assert_eq!(up, card_h * 0.27);

        // The longest column possible still fits.
        let (down, up) = column_offsets(card_h, 181.0, 6, 13);
        assert!(6.0 * down + 12.0 * up <= 181.5);
        assert!(up > down);
    }

    #[test]
    fn the_pointer_cannot_hit_a_card_the_layout_does_not_know() {
        let before = state_with(&[&[card(6, HEARTS)], &[card(8, DIAMONDS), card(7, CLUBS)]]);
        let layout = BoardLayout::compute(board_area(), &before, true);
        let after = apply(
            &before,
            &Move::ColumnToColumn {
                src: 0,
                count: 1,
                dest: 1,
            },
        )
        .expect("the drop is a legal move");
        let spot = layout.columns[1].cards[1].center();
        let hit = hover_hit(&layout, &after, Some(spot));
        assert!(matches!(
            hit,
            Some(Hit::Column { column: 1, index: 1 })
        ));
    }

    #[test]
    fn hit_testing_survives_a_state_missing_a_column() {
        let state = state_with(&[&[card(8, DIAMONDS)], &[card(3, CLUBS)]]);
        let layout = BoardLayout::compute(board_area(), &state, true);
        let mut short = state.clone();
        short.columns.truncate(1);
        let spot = Pos2::new(layout.columns[4].x + 2.0, 400.0);
        assert!(matches!(layout.hit(&short, spot), Hit::None));
    }

    #[test]
    fn painting_a_fresh_drop_with_the_old_layout_does_not_panic() {
        // Reproduces the reported crash: the layout was measured, a drop added
        // a card, and the board was painted with the old geometry.
        let before = state_with(&[&[card(6, HEARTS)], &[card(8, DIAMONDS), card(7, CLUBS)]]);
        let area = board_area();
        let layout = BoardLayout::compute(area, &before, true);
        let after = apply(
            &before,
            &Move::ColumnToColumn {
                src: 0,
                count: 1,
                dest: 1,
            },
        )
        .expect("the drop is a legal move");
        let palette = theme::palette(false);
        let selected = Selection::Column {
            column: 1,
            count: 1,
        };

        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(area);
        let _ = ctx.run(raw, |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            paint_board(
                &painter,
                area,
                &layout,
                Some(&after),
                Some(selected),
                &palette,
                true,
                None,
                Some((&after, selected, area.center())),
            );
        });
    }
}
