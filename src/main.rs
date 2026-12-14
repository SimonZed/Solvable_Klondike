//! The Klondike Coach window and all of its screens.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use klondike_coach::cards::{self};
use klondike_coach::coach::{
    self, Analysis, Hint, HintLevel, PlanPoint,
};
use klondike_coach::deals::{new_random_seed, Deal};
use klondike_coach::difficulty::{self, level_blurb, level_name};
use klondike_coach::lessons::{self, Lesson, LESSONS};
use klondike_coach::moves::{
    apply, auto_play, is_legal, replay, Move,
};
use klondike_coach::pool::{
    start_worker, Pool, PoolItem, WorkerHandle, POOL_TARGETS,
};
use klondike_coach::solver::{solve, SolveConfig, SolveResult};
use klondike_coach::state::{State, DRAW_ONE, DRAW_THREE, TABLEAU_COLUMNS};
use klondike_coach::stats::Profile;
use klondike_coach::theme::{self, Palette};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 620.0])
            .with_min_inner_size([1000.0, 580.0])
            .with_position([40.0, 40.0])
            .with_title("Klondike Coach")
            .with_icon(std::sync::Arc::new(app_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "Klondike Coach",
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
enum Tab {
    Coach,
    Analysis,
    Journal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NewDealTab {
    ByLevel,
    Numbered,
    Random,
    Import,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modal {
    None,
    NewDeal,
    Stats,
    Lessons,
    Settings,
    Abandon,
    Win,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Column { column: usize, count: usize },
    Waste,
    Foundation(usize),
}

#[derive(Clone)]
struct JournalEntry {
    text: String,
    auto: bool,
    alerts: Vec<String>,
}

#[derive(Clone)]
struct HistoryEntry {
    before: State,
    after: State,
    moves: Vec<Move>,
    journal_start: usize,
    journal_added: Vec<JournalEntry>,
}

#[derive(Clone)]
struct LastMove {
    text: String,
    alerts: Vec<String>,
}

#[derive(Clone)]
struct HintState {
    level: HintLevel,
    hint: Hint,
}

#[derive(Clone)]
struct CheckState {
    text: String,
    ok: bool,
    busy: bool,
}

#[derive(Clone)]
struct Walkthrough {
    moves: Vec<Move>,
    index: usize,
}

struct Game {
    state: State,
    initial: State,
    label: String,
    source: String,
    level: u8,
    score: u32,
    solution_length: u32,
    verified: Vec<Move>,
    solution: Option<Vec<Move>>,
    history: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    journal: Vec<JournalEntry>,
    alert_history: Vec<String>,
    last_move: Option<LastMove>,
    last_player_move: Option<Move>,
    selected: Option<Selection>,
    hints: u32,
    errors: u32,
    started: Instant,
    ended: Option<u64>,
    won: bool,
    recorded: bool,
    /// Abandoned games are over for good: no undo, redo or hints.
    abandoned: bool,
    /// The player did something in this deal; leaving it then counts as a loss.
    touched: bool,
    walkthrough_used: bool,
    check: CheckState,
    walkthrough: Option<Walkthrough>,
    plan: Vec<PlanPoint>,
    plan_summary: String,
    analysis: Analysis,
    hint: Option<HintState>,
}

struct PlayReport {
    alerts: Vec<String>,
    won: bool,
    auto_played: usize,
    total_moves: usize,
}

impl Game {
    fn new(item: &PoolItem, state: State) -> Option<Game> {
        let moves = item.moves().ok()?;
        replay(&state, &moves).ok()?;
        let analysis = coach::analyze(&state);
        let (plan, plan_summary) = coach::build_plan(&state, &analysis);
        let label = if item.number == 0 {
            "Imported position".to_string()
        } else {
            item.label()
        };
        let source = if item.number == 0 {
            "Imported".to_string()
        } else {
            format!("Verified · deal #{}", item.number)
        };
        Some(Game {
            initial: state.clone(),
            state,
            label,
            source,
            level: item.level.clamp(1, 5),
            score: item.score,
            solution_length: item.solution_length,
            verified: moves.clone(),
            solution: Some(moves),
            history: Vec::new(),
            redo: Vec::new(),
            journal: Vec::new(),
            alert_history: Vec::new(),
            last_move: None,
            last_player_move: None,
            selected: None,
            hints: 0,
            errors: 0,
            started: Instant::now(),
            ended: None,
            won: false,
            recorded: false,
            abandoned: false,
            touched: false,
            walkthrough_used: false,
            check: CheckState {
                text: "Winnable".into(),
                ok: true,
                busy: false,
            },
            walkthrough: None,
            plan,
            plan_summary,
            analysis,
            hint: None,
        })
    }

    fn elapsed(&self) -> u64 {
        self.ended
            .unwrap_or_else(|| self.started.elapsed().as_secs())
    }

    fn recompute(&mut self) {
        self.analysis = coach::analyze(&self.state);
        let (plan, summary) = coach::build_plan(&self.state, &self.analysis);
        self.plan = plan;
        self.plan_summary = summary;
    }

    fn play(&mut self, mv: Move, safe_autoplay: bool, no_net: bool) -> Option<PlayReport> {
        if self.won || self.ended.is_some() || !is_legal(&self.state, &mv) {
            return None;
        }
        self.walkthrough = None;
        self.selected = None;
        self.touched = true;
        let before = self.state.clone();
        let expected = self.solution.as_ref().and_then(|moves| moves.first()).copied();
        let after = apply(&before, &mv)?;
        let alerts = coach::move_alerts(
            &before,
            &mv,
            &after,
            self.last_player_move.as_ref(),
            expected.as_ref(),
            no_net,
        );
        self.last_player_move = Some(mv);
        let description = klondike_coach::moves::describe_move(&before, &mv);
        let journal_start = self.journal.len();
        self.journal.push(JournalEntry {
            text: description.clone(),
            auto: false,
            alerts: alerts.clone(),
        });
        self.state = after;
        let mut total_moves = 1usize;
        let mut auto_played = 0usize;
        let mut auto_moves: Vec<Move> = Vec::new();
        // A card brought back from the foundation must stay on the tableau long
        // enough to be used.
        if safe_autoplay && !matches!(mv, Move::FoundationToColumn { .. }) {
            let (next, autos) = auto_play(&self.state);
            if !autos.is_empty() {
                for auto in &autos {
                    self.journal.push(JournalEntry {
                        text: format!(
                            "Auto: {}",
                            klondike_coach::moves::describe_move(&self.state, auto)
                        ),
                        auto: true,
                        alerts: vec![],
                    });
                }
                auto_moves = autos.clone();
                auto_played = autos.len();
                total_moves += auto_played;
                self.state = next;
            }
        }
        if !alerts.is_empty() {
            self.errors += 1;
            self.alert_history.extend(alerts.clone());
        }
        let journal_added = self.journal[journal_start..].to_vec();
        let remaining = self.remaining_solution(mv, &auto_moves);
        let mut all_moves = vec![mv];
        all_moves.extend(auto_moves);
        self.history.push(HistoryEntry {
            before,
            after: self.state.clone(),
            moves: all_moves,
            journal_start,
            journal_added,
        });
        self.redo.clear();
        self.last_move = Some(LastMove {
            text: description,
            alerts: alerts.clone(),
        });
        self.check = if remaining.is_some() {
            CheckState {
                text: "Winnable".into(),
                ok: true,
                busy: false,
            }
        } else {
            CheckState {
                text: "Checking…".into(),
                ok: false,
                busy: true,
            }
        };
        self.solution = remaining;
        self.hint = None;
        self.recompute();
        if self.state.is_won() {
            self.won = true;
            self.ended = Some(self.elapsed());
            self.check = CheckState {
                text: "Won".into(),
                ok: true,
                busy: false,
            };
        }
        Some(PlayReport {
            alerts,
            won: self.state.is_won(),
            auto_played,
            total_moves,
        })
    }

    /// What is left of the known solution after the player followed its next
    /// move. It is replayed from the new position, so it is only kept when it
    /// still wins, auto-played cards included.
    fn remaining_solution(&self, mv: Move, autos: &[Move]) -> Option<Vec<Move>> {
        let mut rest = self.solution.as_ref()?.clone();
        if rest.first() != Some(&mv) {
            return None;
        }
        rest.remove(0);
        for auto in autos {
            if let Some(at) = rest.iter().position(|next| next == auto) {
                rest.remove(at);
            }
        }
        replay(&self.state, &rest).ok()?;
        Some(rest)
    }

    fn undo(&mut self) -> bool {
        if self.abandoned {
            return false;
        }
        let Some(entry) = self.history.pop() else {
            return false;
        };
        self.state = entry.before.clone();
        self.journal.truncate(entry.journal_start);
        self.redo.push(entry);
        self.solution = None;
        self.hint = None;
        self.last_move = None;
        self.last_player_move = None;
        self.ended = None;
        self.won = false;
        self.check = CheckState {
            text: "Not checked".into(),
            ok: false,
            busy: false,
        };
        self.selected = None;
        self.recompute();
        true
    }

    fn redo(&mut self) -> bool {
        if self.abandoned {
            return false;
        }
        let Some(entry) = self.redo.pop() else {
            return false;
        };
        self.state = entry.after.clone();
        self.journal.extend(entry.journal_added.clone());
        self.history.push(entry);
        self.solution = None;
        self.hint = None;
        self.selected = None;
        self.walkthrough = None;
        self.check = CheckState {
            text: "Not checked".into(),
            ok: false,
            busy: false,
        };
        self.recompute();
        if self.state.is_won() {
            self.won = true;
            self.ended = Some(self.elapsed());
            self.check = CheckState {
                text: "Won".into(),
                ok: true,
                busy: false,
            };
        }
        true
    }

    fn restart(&mut self) {
        self.state = self.initial.clone();
        self.history.clear();
        self.redo.clear();
        self.journal.clear();
        self.alert_history.clear();
        self.last_move = None;
        self.last_player_move = None;
        self.selected = None;
        self.hints = 0;
        self.errors = 0;
        self.started = Instant::now();
        self.ended = None;
        self.won = false;
        self.walkthrough_used = false;
        self.solution = Some(self.verified.clone());
        self.hint = None;
        self.check = CheckState {
            text: "Winnable".into(),
            ok: true,
            busy: false,
        };
        self.walkthrough = None;
        self.recompute();
    }

    fn start_walkthrough(&mut self, moves: Vec<Move>) {
        if moves.is_empty() {
            return;
        }
        self.walkthrough_used = true;
        self.touched = true;
        self.selected = None;
        self.walkthrough = Some(Walkthrough { moves, index: 0 });
    }

    fn walk_next(&mut self) -> Option<PlayReport> {
        let walk = self.walkthrough.clone()?;
        if walk.index >= walk.moves.len() {
            return None;
        }
        let mv = walk.moves[walk.index];
        if !is_legal(&self.state, &mv) {
            self.walkthrough = None;
            return None;
        }
        let before = self.state.clone();
        let after = apply(&before, &mv)?;
        let journal_start = self.journal.len();
        self.journal.push(JournalEntry {
            text: format!(
                "Walkthrough: {}",
                klondike_coach::moves::describe_move(&before, &mv)
            ),
            auto: true,
            alerts: vec![],
        });
        self.state = after;
        self.solution = None;
        self.hint = None;
        // The redo stack belongs to the line of play this step just left.
        self.redo.clear();
        self.history.push(HistoryEntry {
            before,
            after: self.state.clone(),
            moves: vec![mv],
            journal_start,
            journal_added: self.journal[journal_start..].to_vec(),
        });
        self.recompute();
        let index = (walk.index + 1).min(walk.moves.len());
        self.walkthrough = Some(Walkthrough {
            moves: walk.moves,
            index,
        });
        if self.state.is_won() {
            self.won = true;
            self.ended = Some(self.elapsed());
        }
        Some(PlayReport {
            alerts: vec![],
            won: self.state.is_won(),
            auto_played: 1,
            total_moves: 1,
        })
    }

    fn walk_prev(&mut self) -> bool {
        // Never step back past the position the walkthrough started from: the
        // remaining moves would no longer match the board.
        if self.walkthrough.as_ref().map_or(true, |walk| walk.index == 0) {
            return false;
        }
        if self.undo() {
            if let Some(walk) = &mut self.walkthrough {
                walk.index = walk.index.saturating_sub(1);
            }
            true
        } else {
            false
        }
    }
}

struct PendingDeal {
    rx: Receiver<Result<DealOutcome, String>>,
}

struct DealOutcome {
    item: PoolItem,
    state: State,
}

#[derive(Clone, Copy, Default)]
struct SolveWants {
    refresh: bool,
    hint: Option<HintLevel>,
    walkthrough: bool,
    check: bool,
}

impl SolveWants {
    fn any(&self) -> bool {
        self.refresh || self.hint.is_some() || self.walkthrough || self.check
    }
    fn merge(&mut self, other: SolveWants) {
        self.refresh |= other.refresh;
        self.check |= other.check;
        self.walkthrough |= other.walkthrough;
        if other.hint.is_some() {
            self.hint = other.hint;
        }
    }
}

struct SolveJob {
    rx: Receiver<(State, SolveResult)>,
    wants: SolveWants,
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
    tab: Tab,
    modal: Modal,
    new_deal_tab: NewDealTab,
    new_level: u8,
    new_draw: u8,
    number_text: String,
    import_text: String,
    new_deal_error: Option<String>,
    pending_deal: Option<PendingDeal>,
    solve_job: Option<SolveJob>,
    queued: SolveWants,
    pool_cursor: usize,
    toasts: Vec<Toast>,
    lesson_open: Option<u8>,
    lesson_answers: Vec<Option<usize>>,
    lesson_result: Option<(usize, usize)>,
    started_once: bool,
    last_dark: bool,
    drag_pos: Option<Pos2>,
    walk_playing: bool,
    walk_last_step: Instant,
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
            tab: Tab::Coach,
            modal: Modal::None,
            new_deal_tab: NewDealTab::ByLevel,
            number_text: String::new(),
            import_text: String::new(),
            new_deal_error: None,
            pending_deal: None,
            solve_job: None,
            queued: SolveWants::default(),
            // A random start, so each launch does not deal the same cards.
            pool_cursor: (new_random_seed() >> 32) as usize,
            toasts: Vec::new(),
            lesson_open: None,
            lesson_answers: Vec::new(),
            lesson_result: None,
            started_once: false,
            drag_pos: None,
            walk_playing: false,
            walk_last_step: Instant::now(),
        };
        if !app.start_pool_deal() {
            app.request_new_deal(DealRequest::Level {
                level: app.new_level,
                draw: app.new_draw,
            });
        }
        app.started_once = true;
        app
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

    fn begin_game(&mut self, item: PoolItem, state: State) {
        if let Some(old) = &mut self.game {
            if old.touched && !old.recorded && !old.won && old.ended.is_none() {
                old.recorded = true;
                let label = old.label.clone();
                let alerts = old.alert_history.clone();
                let (level, seconds, hints, errors) =
                    (old.level, old.elapsed(), old.hints, old.errors);
                self.profile
                    .record(false, level, seconds, hints, errors, label, &alerts);
            }
        }
        let Some(game) = Game::new(&item, state) else {
            self.toast("That deal failed its final check and was set aside.", ToastKind::Warn);
            return;
        };
        let level = game.level;
        let label = game.label.clone();
        self.game = Some(game);
        self.modal = Modal::None;
        self.tab = Tab::Coach;
        self.solve_job = None;
        self.queued = SolveWants::default();
        self.new_deal_error = None;
        self.profile.settings.level = level;
        self.profile.settings.draw = item.draw;
        self.profile.save();
        self.toast(format!("{} · verified", label), ToastKind::Good);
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
                        self.toast("The deal could not be verified.", ToastKind::Warn);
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

    fn request_solve(&mut self, wants: SolveWants) {
        if self.game.is_none() {
            return;
        }
        if self.solve_job.is_some() {
            self.queued.merge(wants);
            return;
        }
        let Some(game) = &self.game else {
            return;
        };
        if game.won {
            return;
        }
        let state = game.state.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let result = solve(
                &state,
                SolveConfig {
                    max_nodes: 110_000,
                    max_ms: 2_400,
                },
            );
            let _ = tx.send((state, result));
        });
        self.solve_job = Some(SolveJob { rx, wants });
    }

    fn poll_solve(&mut self) {
        let Some(job) = &self.solve_job else {
            return;
        };
        match job.rx.try_recv() {
            Ok((state, result)) => {
                let wants = job.wants;
                self.solve_job = None;
                self.apply_solve(state, result, wants);
                if self.queued.any() && self.solve_job.is_none() {
                    let wants = std::mem::take(&mut self.queued);
                    self.request_solve(wants);
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.solve_job = None;
            }
        }
    }

    fn apply_solve(&mut self, solved: State, result: SolveResult, wants: SolveWants) {
        let mut toast_text: Option<String> = None;
        let Some(game) = &mut self.game else {
            return;
        };
        // Compare the positions themselves: the solver's moves name columns, so
        // a position with two columns swapped is not good enough.
        if game.state != solved {
            return;
        }
        // A search that runs out of budget does not erase a solution already
        // known for this position, such as the verified one of a fresh deal.
        let known = game
            .solution
            .clone()
            .or_else(|| (game.state == game.initial).then(|| game.verified.clone()));
        let solution = result
            .solution
            .into_iter()
            .chain(known)
            .find(|moves| replay(&game.state, moves).is_ok());
        let has_solution = solution.is_some();
        if has_solution {
            game.solution = solution.clone();
            game.check = CheckState {
                text: "Winnable".into(),
                ok: true,
                busy: false,
            };
        } else {
            game.solution = None;
            if wants.refresh || wants.check {
                game.check = CheckState {
                    text: "Uncertain".into(),
                    ok: false,
                    busy: false,
                };
            }
        }

        if let Some(level) = wants.hint {
            if let Some(moves) = &solution {
                let hint = coach::build_hint(
                    &game.state,
                    Some(moves),
                    level,
                    &game.analysis,
                );
                game.hint = Some(HintState { level, hint });
            } else {
                game.hint = Some(HintState {
                    level,
                    hint: Hint {
                        text: "No solution found within the search budget. The analysis is uncertain."
                            .into(),
                        mv: None,
                        labels: vec![],
                    },
                });
            }
        }
        if wants.walkthrough {
            if let Some(moves) = solution {
                game.start_walkthrough(moves);
                self.walk_playing = false;
            } else {
                game.walkthrough = None;
                toast_text = Some(
                    "No walkthrough is available from this position within the search budget."
                        .to_string(),
                );
            }
        }
        if wants.check && !has_solution {
            game.check = CheckState {
                text: "Uncertain".into(),
                ok: false,
                busy: false,
            };
        }
        if let Some(text) = toast_text {
            self.toast(text, ToastKind::Warn);
        }
    }

    fn ask_hint(&mut self, level: HintLevel) {
        let Some(game) = &mut self.game else {
            return;
        };
        if game.won || game.ended.is_some() {
            return;
        }
        game.hints += 1;
        game.touched = true;
        if let Some(solution) = &game.solution {
            let hint = coach::build_hint(&game.state, Some(solution), level, &game.analysis);
            game.hint = Some(HintState { level, hint });
            return;
        }
        match level {
            HintLevel::Light => {
                let column = coach::focus_text(&game.analysis);
                game.hint = Some(HintState {
                    level,
                    hint: Hint {
                        text: format!("Look at {}.", column),
                        mv: None,
                        labels: vec![],
                    },
                });
            }
            HintLevel::Medium => {
                let text = game
                    .plan
                    .first()
                    .map(|point| point.text.clone())
                    .unwrap_or_else(|| "Focus on the low cards first.".into());
                game.hint = Some(HintState {
                    level,
                    hint: Hint {
                        text,
                        mv: None,
                        labels: vec!["Plan".into()],
                    },
                });
            }
            HintLevel::Full => {
                game.hint = Some(HintState {
                    level,
                    hint: Hint {
                        text: "The coach is looking for a solution from this position…".into(),
                        mv: None,
                        labels: vec![],
                    },
                });
                self.request_solve(SolveWants {
                    hint: Some(level),
                    ..Default::default()
                });
            }
        }
    }

    fn start_walkthrough_click(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if let Some(solution) = &game.solution {
            let moves = solution.clone();
            game.start_walkthrough(moves);
            self.walk_playing = false;
        } else if game.state == game.initial {
            let moves = game.verified.clone();
            game.start_walkthrough(moves);
            self.walk_playing = false;
        } else {
            self.toast("Looking for a solution from this position…", ToastKind::Info);
            self.request_solve(SolveWants {
                walkthrough: true,
                ..Default::default()
            });
        }
    }

    fn handle_win(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.won {
            return;
        }
        if !game.recorded {
            game.recorded = true;
            let walkthrough = game.walkthrough_used;
            let alerts = game.alert_history.clone();
            let label = game.label.clone();
            let (level, seconds, hints, errors) =
                (game.level, game.elapsed(), game.hints, game.errors);
            if !walkthrough {
                self.profile
                    .record(true, level, seconds, hints, errors, label, &alerts);
            }
        }
        if self.modal == Modal::None {
            self.modal = Modal::Win;
        }
    }

    fn abandon(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.recorded {
            game.recorded = true;
            let label = game.label.clone();
            let alerts = game.alert_history.clone();
            let (level, seconds, hints, errors) =
                (game.level, game.elapsed(), game.hints, game.errors);
            self.profile
                .record(false, level, seconds, hints, errors, label, &alerts);
        }
        game.ended = Some(game.elapsed());
        game.won = false;
        game.abandoned = true;
        game.selected = None;
        game.walkthrough = None;
        self.walk_playing = false;
        self.modal = Modal::NewDeal;
        self.new_deal_error = None;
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
                                if state.movable_run(column, state.columns[column].len().saturating_sub(index)) {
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
                } else if state.movable_run(column, state.columns[column].len().saturating_sub(index)) {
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
        let no_net = self.profile.settings.no_net;
        let Some(report) = self
            .game
            .as_mut()
            .and_then(|game| game.play(mv, safe, no_net))
        else {
            return;
        };
        if !report.alerts.is_empty() {
            self.toast(report.alerts[0].clone(), ToastKind::Warn);
        }
        if report.won {
            self.handle_win();
        } else {
            self.request_solve(SolveWants {
                refresh: true,
                ..Default::default()
            });
        }
    }

    fn complete_walkthrough_move(&mut self) {
        let Some(report) = self.game.as_mut().and_then(|game| game.walk_next()) else {
            self.walk_playing = false;
            return;
        };
        if report.won {
            self.walk_playing = false;
            self.handle_win();
        }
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
    empty: Rect,
}

impl ColumnGeom {
    /// The rectangle of one card, or nothing when a position changed after the
    /// layout was measured (for example right after a drop).
    fn card_rect(&self, index: usize) -> Option<Rect> {
        self.cards.get(index).copied()
    }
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
        let mut needed = 0.0f32;
        for (index, column) in state.columns.iter().enumerate() {
            if column.is_empty() {
                continue;
            }
            let down = state.face_down_count(index);
            let up = state.face_up[index] as usize;
            let h = down as f32 * card_h * 0.18
                + up.saturating_sub(1) as f32 * card_h * 0.27
                + card_h;
            needed = needed.max(h);
        }
        // Only the offsets shrink; the last card of a column keeps its height.
        let scale = if needed > avail {
            ((avail - card_h) / (needed - card_h)).clamp(0.22, 1.0)
        } else {
            1.0
        };
        let down_off = (card_h * 0.18).max(5.0) * scale;
        let up_off = (card_h * 0.27).max(7.0) * scale;

        let mut columns = Vec::with_capacity(7);
        for index in 0..TABLEAU_COLUMNS {
            let x = start_x + index as f32 * (card_w + gap);
            let mut cards = Vec::new();
            let mut y = tableau_top;
            let column = &state.columns[index];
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
            columns.push(ColumnGeom { x, cards, empty });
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

fn paint_card_face(painter: &egui::Painter, rect: Rect, card: u8, p: &Palette, outline: bool) {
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
    let suit_size = (rect.width() * 0.23).clamp(9.0, 21.0);
    let center_size = (rect.width() * 0.52).clamp(14.0, 52.0);
    let pad = (rect.width() * 0.09).max(3.0);
    let rank_label = cards::rank_label(card);
    let suit_symbol = cards::SUIT_SYMBOLS[cards::suit(card) as usize];
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Align2::LEFT_TOP,
        rank_label,
        FontId::new(rank_size, egui::FontFamily::Proportional),
        color,
    );
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + pad + rank_size * 0.92),
        Align2::LEFT_TOP,
        suit_symbol,
        FontId::new(suit_size, egui::FontFamily::Proportional),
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
            "Preparing a verified deal…",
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
    if let Some(&top) = state.stock.last() {
        let _ = top;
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
        paint_card_face(painter, layout.waste, card, p, outline);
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
                paint_card_face(painter, rect, card, p, outline);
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
        for (card_index, &card) in column.iter().enumerate() {
            let Some(card_rect) = geom.card_rect(card_index) else {
                continue;
            };
            let mut rect = card_rect;
            if let Some((start, _)) = selected_range {
                if card_index >= start && animations {
                    rect = rect.translate(Vec2::new(0.0, -7.0));
                }
            }
            let outline = if let Some((start, _)) = selected_range {
                card_index >= start
            } else {
                matches!(hover, Some(Hit::Column { column, index: at }) if column == index && at == card_index && state.is_face_up(index, card_index))
            };
            if state.is_face_up(index, card_index) {
                paint_card_face(painter, rect, card, p, outline);
            } else {
                paint_card_back(painter, rect, p, false);
            }
        }
        if selected_range.is_some() {
            if let Some(top) = geom.cards.last() {
                let glow = top.translate(Vec2::new(0.0, if animations { -7.0 } else { 0.0 }));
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
        let top = pointer.y - 18.0;
        for (offset, &card) in dragged.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(pointer.x - layout.card_w / 2.0, top + offset as f32 * 22.0),
                Vec2::new(layout.card_w, layout.card_h),
            );
            paint_card_face(painter, rect, card, p, true);
        }
    }
}

fn draw_metrics(painter: &egui::Painter, rect: Rect, game: Option<&Game>, p: &Palette) {
    let Some(game) = game else {
        return;
    };
    let items = [
        ("MOVES", game.history.len().to_string(), p.gold_soft),
        (
            "TIME",
            coach::format_time(game.elapsed()),
            p.gold_soft,
        ),
        ("HINTS", game.hints.to_string(), p.gold_soft),
        ("SLIPS", game.errors.to_string(), p.gold_soft),
        (
            "CHECK",
            game.check.text.clone(),
            if game.check.ok { p.green } else { p.amber },
        ),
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

fn button(ui: &mut Ui, text: &str, primary: bool, p: &Palette, height: f32) -> egui::Response {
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
                .font(theme::sans(12.5))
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

fn ghost_button(ui: &mut Ui, text: &str, p: &Palette, height: f32) -> egui::Response {
    let _ = p;
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .font(theme::sans(12.5))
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

fn card_tag(ui: &mut Ui, card: u8, p: &Palette) {
    let color = if cards::is_red(card) { p.red } else { p.ink };
    Frame::new()
        .fill(p.paper2)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(cards::symbol(card))
                    .font(theme::sans(12.0))
                    .color(color)
                    .strong(),
            );
        });
}

fn section_head(ui: &mut Ui, title: &str, note: &str, p: &Palette) {
    ui.horizontal(|ui| {
        ui.label(theme::heading(title, 15.0, p.ink));
        if !note.is_empty() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::body(note, 10.5, p.muted));
            });
        }
    });
}

fn progress_bar(ui: &mut Ui, width: f32, fraction: f32, p: &Palette, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same((height / 2.0) as u8),
        p.line,
    );
    let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction.clamp(0.0, 1.0), rect.height()));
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
            let (mark, _) = ui.allocate_exact_size(Vec2::new(42.0, 42.0), Sense::hover());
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
                FontId::new(23.0, egui::FontFamily::Proportional),
                p.gold_soft,
            );
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(theme::heading("Klondike", 21.0, Color32::from_rgb(0xf5, 0xef, 0xe2)));
                ui.label(
                    RichText::new("Coach")
                        .font(theme::serif(18.0))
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
                if button(ui, "New deal", true, p, 32.0).clicked() {
                    self.modal = Modal::NewDeal;
                    self.new_deal_error = None;
                }
                if ghost_button(ui, "Settings", p, 30.0).clicked() {
                    self.modal = Modal::Settings;
                }
                if ghost_button(ui, "Lessons", p, 30.0).clicked() {
                    self.modal = Modal::Lessons;
                    self.lesson_open = None;
                }
                if ghost_button(ui, "Statistics", p, 30.0).clicked() {
                    self.modal = Modal::Stats;
                }
            });
        });
    }

    fn left_column(&mut self, ui: &mut Ui, p: &Palette) {
        let width = ui.available_width();
        let screen_h = ui.ctx().screen_rect().height();
        let board_h = (screen_h - 150.0).clamp(540.0, 760.0);
        self.board(ui, width, board_h, p);
        if self
            .game
            .as_ref()
            .and_then(|game| game.walkthrough.as_ref())
            .is_some()
        {
            ui.add_space(8.0);
            self.walkthrough_bar(ui, p);
        }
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
                if ghost_button(ui, "⚑ Abandon", p, 29.0).clicked() && game_ready {
                    self.modal = Modal::Abandon;
                }
                if button(ui, "▶ Solution", false, p, 29.0).clicked() && game_ready {
                    self.start_walkthrough_click();
                }
                if button(ui, "↺ Restart", false, p, 29.0).clicked() && game_ready {
                    if let Some(game) = &mut self.game {
                        game.restart();
                    }
                    self.walk_playing = false;
                    self.solve_job = None;
                    self.queued = SolveWants::default();
                }
                if button(ui, "✦ Hint", false, p, 29.0).clicked() && game_ready {
                    self.ask_hint(HintLevel::Medium);
                }
                let can_redo = self
                    .game
                    .as_ref()
                    .map(|game| !game.abandoned && !game.redo.is_empty())
                    .unwrap_or(false);
                let can_undo = self
                    .game
                    .as_ref()
                    .map(|game| !game.abandoned && !game.history.is_empty())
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

    fn undo_move(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.undo() {
            return;
        }
        game.walkthrough = None;
        self.walk_playing = false;
        self.request_solve(SolveWants {
            refresh: true,
            ..Default::default()
        });
    }

    fn redo_move(&mut self) {
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.redo() {
            return;
        }
        self.walk_playing = false;
        if game.won {
            self.handle_win();
        } else {
            self.request_solve(SolveWants {
                refresh: true,
                ..Default::default()
            });
        }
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
            Selection::Column { column, count } if count == 1 => Move::ColumnToFoundation(column),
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
            section_head(
                ui,
                "Player's memo",
                "Three habits that change everything",
                p,
            );
            ui.add_space(8.0);
            let width = ui.available_width();
            let items = [
                (
                    "Free the low cards",
                    "A freed Ace opens a whole suit. Count the cards covering it.",
                ),
                (
                    "Turn a card face up",
                    "When two moves look equal, prefer the one that reveals a hidden card.",
                ),
                (
                    "Save an empty column",
                    "An empty column holds a King and lets long runs move. Spend it deliberately.",
                ),
            ];
            if width > 760.0 {
                ui.columns(3, |columns| {
                    for (index, (title, text)) in items.iter().enumerate() {
                        memo_item(&mut columns[index], index + 1, title, text, p);
                    }
                });
            } else {
                for (index, (title, text)) in items.iter().enumerate() {
                    memo_item(ui, index + 1, title, text, p);
                }
            }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                for (key, text) in [
                    ("Ctrl+Z", "undo"),
                    ("Ctrl+Y", "redo"),
                    ("H", "hint"),
                    ("N", "new deal"),
                ] {
                    Frame::new()
                        .fill(p.paper2)
                        .stroke(Stroke::new(1.0_f32, p.line))
                        .corner_radius(5)
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}  {}", key, text))
                                    .font(theme::sans(10.5))
                                    .color(p.muted),
                            );
                        });
                }
            });
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Palette) {
        if self.game.is_none() {
            paper_frame(p).show(ui, |ui| {
                ui.label(theme::heading("Preparing your first verified deal", 19.0, p.ink));
                ui.label(theme::body(
                    "The solver is checking a deal before it is offered.",
                    13.0,
                    p.muted,
                ));
                ui.add_space(8.0);
                ui.spinner();
            });
            ui.add_space(12.0);
            self.pool_panel(ui, p);
            return;
        }
        self.deal_summary(ui, p);
        ui.add_space(12.0);
        self.coach_panel(ui, p);
        ui.add_space(12.0);
        self.pool_panel(ui, p);
    }

    fn deal_summary(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let level = game.level;
        let score = game.score;
        let label = game.label.clone();
        let solution_length = game.solution_length;
        let face_down = game.analysis.total_face_down;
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
            ui.columns(3, |columns| {
                meta_cell(&mut columns[0], "SOLUTION", &format!("{} moves", solution_length), p);
                meta_cell(&mut columns[1], "FACE DOWN", &face_down.to_string(), p);
                meta_cell(&mut columns[2], "SOURCE", &source, p);
            });
        });
    }

    fn coach_panel(&mut self, ui: &mut Ui, p: &Palette) {
        paper_frame(p).show(ui, |ui| {
            let tab = self.tab;
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 8.0) / 3.0;
                for (label, value) in [
                    ("Coach", Tab::Coach),
                    ("Analysis", Tab::Analysis),
                    ("Journal", Tab::Journal),
                ] {
                    let active = tab == value;
                    let response = ui.add_sized(
                        Vec2::new(width, 30.0),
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
                        .corner_radius(7),
                    );
                    if response.clicked() {
                        self.tab = value;
                    }
                }
            });
            ui.add_space(8.0);
            match tab {
                Tab::Coach => self.coach_tab(ui, p),
                Tab::Analysis => self.analysis_tab(ui, p),
                Tab::Journal => self.journal_tab(ui, p),
            }
        });
    }

    fn coach_tab(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let summary = game.plan_summary.clone();
        let plan = game.plan.clone();
        let last_move = game.last_move.clone();
        let hint = game.hint.clone();
        let check = game.check.clone();
        ui.horizontal(|ui| {
            ui.label(theme::heading("Game plan", 15.0, p.ink));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::body("cards in sight only", 9.5, p.muted));
            });
        });
        ui.add(
            egui::Label::new(theme::body(summary, 10.0, p.muted)).wrap(),
        );
        ui.add_space(4.0);
        for (index, point) in plan.iter().enumerate() {
            Frame::new()
                .fill(p.paper2)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(9)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let (badge, _) =
                            ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::hover());
                        ui.painter().circle_filled(badge.center(), 9.0, p.amber_soft);
                        ui.painter().text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            (index + 1).to_string(),
                            theme::sans(10.0),
                            p.amber,
                        );
                        ui.add(
                            egui::Label::new(theme::body(point.text.clone(), 12.0, p.ink))
                                .wrap(),
                        );
                    });
                });
            ui.add_space(4.0);
        }
        if let Some(last) = last_move {
            ui.add_space(6.0);
            ui.separator();
            section_head(ui, "Last move", "", p);
            ui.label(theme::body(last.text, 12.0, p.ink));
            for alert in last.alerts {
                ui.label(
                    RichText::new(format!("! {}", alert))
                        .font(theme::sans(11.0))
                        .color(p.amber),
                );
            }
        }
        ui.add_space(8.0);
        ui.separator();
        section_head(ui, "Ask for a hint", "3 levels", p);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 12.0) / 3.0;
            for (label, level) in [
                ("Light", HintLevel::Light),
                ("Medium", HintLevel::Medium),
                ("Full", HintLevel::Full),
            ] {
                let is_full = level == HintLevel::Full;
                let fill = if hint.as_ref().map(|h| h.level == level).unwrap_or(false) {
                    p.amber_soft
                } else if is_full {
                    p.gold
                } else {
                    p.paper2
                };
                let fg = if is_full {
                    Color32::from_rgb(0x1c, 0x24, 0x1f)
                } else {
                    p.ink
                };
                let response = ui.add_sized(
                    Vec2::new(width, 30.0),
                    egui::Button::new(
                        RichText::new(label)
                            .font(theme::sans(12.0))
                            .color(fg)
                            .strong(),
                    )
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, p.line_strong))
                    .corner_radius(7),
                );
                if response.clicked() {
                    self.ask_hint(level);
                }
            }
        });
        ui.add_space(5.0);
        Frame::new()
            .fill(if hint.is_some() { p.amber_soft } else { p.paper2 })
            .stroke(Stroke::new(1.0_f32, p.line))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                if let Some(hint) = &hint {
                    ui.label(
                        RichText::new(format!("{} · {}", hint.level.label(), hint.hint.text))
                            .font(theme::sans(11.5))
                            .color(p.ink),
                    );
                } else {
                    ui.label(theme::body(
                        "Need a hint? The coach helps without playing for you.",
                        11.5,
                        p.muted,
                    ));
                }
            });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let color = if check.ok { p.green } else { p.amber };
            let (dot, _) = ui.allocate_exact_size(Vec2::new(9.0, 9.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, color);
            ui.label(theme::body(check.text, 11.0, p.muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Check position")
                                .font(theme::sans(10.5))
                                .color(p.ink),
                        )
                        .fill(p.paper2)
                        .stroke(Stroke::new(1.0_f32, p.line))
                        .corner_radius(6),
                    )
                    .clicked()
                {
                    if let Some(game) = self.game.as_mut().filter(|game| !game.won) {
                        game.check = CheckState {
                            text: "Checking…".into(),
                            ok: false,
                            busy: true,
                        };
                        self.request_solve(SolveWants {
                            check: true,
                            ..Default::default()
                        });
                    }
                }
            });
        });
    }

    fn analysis_tab(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let analysis = game.analysis.clone();
        let state = game.state.clone();
        ui.horizontal(|ui| {
            ui.label(theme::heading("Reading the position", 15.0, p.ink));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Copy position")
                                .font(theme::sans(10.0))
                                .color(p.ink),
                        )
                        .fill(p.paper2)
                        .stroke(Stroke::new(1.0_f32, p.line))
                        .corner_radius(5),
                    )
                    .clicked()
                {
                    ui.ctx().copy_text(state.to_json());
                    self.toast("Position copied to the clipboard.", ToastKind::Good);
                }
            });
        });
        ui.add_space(4.0);
        ui.columns(3, |cols| {
            mini_stat(&mut cols[0], "EMPTY COLUMNS", &analysis.empty_columns.len().to_string(), p);
            mini_stat(&mut cols[1], "FACE DOWN", &analysis.total_face_down.to_string(), p);
            mini_stat(
                &mut cols[2],
                "STOCK",
                &format!("{} / {}", analysis.stock_count, analysis.waste_count),
                p,
            );
        });
        ui.add_space(8.0);
        ui.label(theme::small_caps("Low cards in sight", 9.5, p.muted));
        if analysis.low_cards.is_empty() {
            if analysis.all_aces_home() && analysis.all_twos_home() {
                ui.label(theme::body("Every Ace and 2 is already home.", 11.5, p.muted));
            } else if analysis.total_face_down > 0 {
                ui.label(theme::body(
                    format!(
                        "None yet: {} card{} still face down, and nobody can tell what they hold.",
                        analysis.total_face_down,
                        if analysis.total_face_down == 1 { " is" } else { "s are" }
                    ),
                    11.5,
                    p.muted,
                ));
            } else {
                ui.label(theme::body("No Ace or 2 is in sight.", 11.5, p.muted));
            }
        } else {
            for spot in analysis.low_cards.iter().take(8) {
                ui.horizontal(|ui| {
                    card_tag(ui, spot.card, p);
                    let location = spot.where_text();
                    if spot.ready {
                        ui.label(theme::body(
                            format!("{} · ready for the foundation", location),
                            11.0,
                            p.green,
                        ));
                    } else if spot.depth > 0 {
                        ui.label(theme::body(
                            format!("{} · {} above", location, spot.depth),
                            11.0,
                            p.ink,
                        ));
                    } else if let Some(missing) = spot.missing_card() {
                        ui.label(theme::body(
                            format!(
                                "{} · waits for the {}",
                                location,
                                cards::symbol(missing)
                            ),
                            11.0,
                            p.ink,
                        ));
                    } else {
                        ui.label(theme::body(format!("{} · not ready", location), 11.0, p.ink));
                    }
                });
            }
        }
        ui.add_space(8.0);
        ui.label(theme::small_caps("Columns", 9.5, p.muted));
        for (index, column) in analysis.columns.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}", index + 1))
                        .font(theme::sans(10.5))
                        .color(p.muted),
                );
                let bar_w = (ui.available_width() - 108.0).max(40.0);
                let fraction = column.length as f32 / 12.0;
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(bar_w, 7.0), Sense::hover());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(3),
                    p.line,
                );
                let hidden = if column.length > 0 {
                    column.face_down as f32 / column.length as f32
                } else {
                    0.0
                };
                let hidden_rect = Rect::from_min_size(
                    rect.min,
                    Vec2::new(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
                );
                ui.painter().rect_filled(hidden_rect, CornerRadius::same(3), p.line_strong);
                let visible = Rect::from_min_size(
                    hidden_rect.min + Vec2::new(hidden_rect.width() * hidden, 0.0),
                    Vec2::new(hidden_rect.width() * (1.0 - hidden), rect.height()),
                );
                ui.painter().rect_filled(visible, CornerRadius::same(3), p.gold);
                ui.label(theme::body(
                    format!(
                        "{} · {} hidden",
                        column.length, column.face_down
                    ),
                    10.0,
                    p.muted,
                ));
            });
        }
        ui.add_space(6.0);
        if !analysis.misplaced_kings.is_empty() {
            ui.label(theme::small_caps("Covered kings", 9.5, p.muted));
            for king in analysis.misplaced_kings.iter().take(4) {
                ui.horizontal(|ui| {
                    card_tag(ui, king.card, p);
                    ui.label(theme::body(
                        format!("column {} · {} above", king.column.unwrap_or(0) + 1, king.depth),
                        11.0,
                        p.ink,
                    ));
                });
            }
        }
    }

    fn journal_tab(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label(theme::heading("Move journal", 15.0, p.ink));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::body(
                    format!(
                        "{} move{}",
                        game.journal.len(),
                        if game.journal.len() == 1 { "" } else { "s" }
                    ),
                    10.5,
                    p.muted,
                ));
            });
        });
        ui.add_space(4.0);
        if game.journal.is_empty() {
            ui.label(theme::body("No moves played yet.", 11.5, p.muted));
            return;
        }
        ScrollArea::vertical()
            .id_salt("journal")
            .max_height(360.0)
            .show(ui, |ui| {
                for (index, entry) in game.journal.iter().enumerate() {
                    ui.horizontal_top(|ui| {
                        ui.label(
                            RichText::new(format!("{}.", index + 1))
                                .font(theme::sans(10.0))
                                .color(p.muted),
                        );
                        ui.vertical(|ui| {
                            let mut text = RichText::new(&entry.text)
                                .font(theme::sans(11.0))
                                .color(if entry.auto { p.muted } else { p.ink });
                            if entry.auto {
                                text = text.italics();
                            }
                            ui.label(text);
                            for alert in &entry.alerts {
                                ui.label(
                                    RichText::new(format!("! {}", alert))
                                        .font(theme::sans(10.0))
                                        .color(p.amber),
                                );
                            }
                        });
                    });
                }
            });
    }

    fn pool_panel(&mut self, ui: &mut Ui, p: &Palette) {
        let pool = self.pool.lock().unwrap();
        let total = pool.total();
        let counts1 = pool.counts(DRAW_ONE);
        let counts3 = pool.counts(DRAW_THREE);
        drop(pool);
        paper_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::body("Verified deal pool", 12.0, p.ink).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::body(format!("{} deals", total), 10.5, p.muted));
                });
            });
            ui.add_space(6.0);
            for (label, counts) in [("Draw 1", counts1), ("Draw 3", counts3)] {
                ui.horizontal(|ui| {
                    ui.label(theme::body(label, 10.0, p.muted));
                    for (index, count) in counts.iter().enumerate() {
                        let frac = (*count as f32 / POOL_TARGETS[if label == "Draw 1" { 0 } else { 1 }][index] as f32)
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
                "The verifier fills the pool in the background while you play.",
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
        .inner_margin(Margin::symmetric(12, 5))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(theme::sans(12.0))
                    .color(fg)
                    .strong(),
            );
        });
}

fn meta_cell(ui: &mut Ui, label: &str, value: &str, p: &Palette) {
    ui.label(theme::small_caps(label, 8.5, p.muted));
    ui.label(theme::body(value, 11.0, p.ink).strong());
}

fn mini_stat(ui: &mut Ui, label: &str, value: &str, p: &Palette) {
    Frame::new()
        .fill(p.paper2)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.label(theme::small_caps(label, 8.0, p.muted));
            ui.label(theme::heading(value, 16.0, p.ink));
        });
}

fn memo_item(ui: &mut Ui, number: usize, title: &str, text: &str, p: &Palette) {
    ui.horizontal_top(|ui| {
        let (badge, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
        ui.painter().circle_filled(badge.center(), 10.0, p.amber_soft);
        ui.painter().text(
            badge.center(),
            Align2::CENTER_CENTER,
            number.to_string(),
            theme::sans(10.0),
            p.amber,
        );
        ui.vertical(|ui| {
            ui.label(theme::body(title, 12.0, p.ink).strong());
            ui.add(
                egui::Label::new(theme::body(text, 11.0, p.muted)).wrap(),
            );
        });
    });
}

enum DealRequest {
    Level { level: u8, draw: u8 },
    Number { number: u64, draw: u8 },
    Random { draw: u8 },
    Import { text: String },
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
    let difficulty = difficulty::score(state, result.expanded, moves.len());
    Ok(PoolItem {
        number,
        draw: state.draw,
        level: difficulty.level,
        score: difficulty.score,
        expanded: result.expanded.min(u32::MAX as usize) as u32,
        solution_length: moves.len() as u32,
        solution: klondike_coach::moves::encode_solution(&moves),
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
                            difficulty::score(&state, result.expanded, moves.len());
                        if difficulty.level == level {
                            return Ok(DealOutcome {
                                item: PoolItem {
                                    number,
                                    draw: state.draw,
                                    level: difficulty.level,
                                    score: difficulty.score,
                                    expanded: result.expanded.min(u32::MAX as usize) as u32,
                                    solution_length: moves.len() as u32,
                                    solution: klondike_coach::moves::encode_solution(&moves),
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
                "No verified Level {} deal was ready yet. The pool is still filling; try again in a moment.",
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
                "No verifiable random deal was found. Please try again.".into()
            } else {
                last_error
            })
        }
        DealRequest::Import { text } => {
            let state = State::from_json(&text)
                .map_err(|error| format!("This position could not be read: {}", error))?;
            if state.total_cards() != 52 {
                return Err("An imported position must contain all 52 cards.".into());
            }
            let item = make_item(&state, 0, "import", config)
                .map_err(|(message, _)| message)?;
            Ok(DealOutcome { item, state })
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
            NewDealTab::Import => {
                if self.import_text.trim().is_empty() {
                    self.new_deal_error =
                        Some("Paste a position copied with \"Copy position\" first.".into());
                    return;
                }
                self.request_new_deal(DealRequest::Import {
                    text: self.import_text.clone(),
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
            Modal::Lessons => self.modal_lessons(ctx, p),
            Modal::Settings => self.modal_settings(ctx, p),
            Modal::Abandon => self.modal_abandon(ctx, p),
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
                    "Choose a difficulty, a deal number, a random deal or a position.",
                    p,
                ) {
                    close = true;
                }
                ui.add_space(10.0);
                let tabs = [
                    ("By level", NewDealTab::ByLevel),
                    ("Numbered", NewDealTab::Numbered),
                    ("Random", NewDealTab::Random),
                    ("Import", NewDealTab::Import),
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
                            "Every deal is verified by the solver before it is offered. The pool fills in the background.",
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
                        ui.checkbox(
                            &mut self.profile.settings.no_net,
                            theme::body(
                                "No-net mode (no move alerts during the game)",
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
                            "A fresh deal is generated, solved and replayed before it is dealt. Unverifiable deals are discarded and another is tried.",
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
                    NewDealTab::Import => {
                        ui.label(theme::body(
                            "Paste a position copied with the Analysis tab's \"Copy position\" button. It must contain all 52 cards. The solver checks it before the game starts.",
                            12.0,
                            p.muted,
                        ));
                        ui.add_space(8.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.import_text)
                                .desired_rows(7)
                                .desired_width(f32::INFINITY)
                                .hint_text("Paste the position here…"),
                        );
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
                            "Verifying the deal before dealing it…",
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
        let average = coach::format_time(profile.average_time());
        let suggested = profile.suggested_level();
        let games_by_level = profile.games_by_level;
        let wins_by_level = profile.wins_by_level;
        let common = profile
            .most_common_error()
            .map(|(text, count)| (text.clone(), count));
        let recent = profile.recent.clone();
        let lessons_done = profile.lessons_done.len();
        let response = egui::Modal::new(Id::new("modal_stats"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(720.0);
                if Self::modal_header(
                    ui,
                    "Dashboard",
                    "Your games, your progress, the habits to work on.",
                    p,
                ) {
                    close = true;
                }
                ui.add_space(8.0);
                ui.columns(4, |cols| {
                    stat_card(&mut cols[0], "GAMES", &games.to_string(), &format!("{} won", wins), p);
                    stat_card(
                        &mut cols[1],
                        "WIN RATE",
                        &format!("{} %", win_rate),
                        &format!("over {} game{}", games, if games == 1 { "" } else { "s" }),
                        p,
                    );
                    stat_card(&mut cols[2], "AVERAGE TIME", &average, "won games", p);
                    stat_card(
                        &mut cols[3],
                        "SUGGESTED LEVEL",
                        &suggested.to_string(),
                        level_name(suggested),
                        p,
                    );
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
                ui.label(theme::small_caps("Most common slips", 9.5, p.muted));
                if let Some((text, count)) = common {
                    Frame::new()
                        .fill(p.amber_soft)
                        .stroke(Stroke::new(1.0_f32, p.line))
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.label(theme::body(format!("{} · {} time(s)", text, count), 11.5, p.ink));
                        });
                } else if games == 0 {
                    ui.label(theme::body("No games recorded yet.", 11.5, p.muted));
                } else {
                    ui.label(theme::body("No slips recorded. Clean play.", 11.5, p.muted));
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
                                            format!(
                                                "Lv. {} · {} · {} hints",
                                                record.level,
                                                coach::format_time(record.seconds),
                                                record.hints
                                            ),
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
                ui.label(theme::body(
                    format!("Learning path: {}/9 lessons complete.", lessons_done),
                    10.5,
                    p.muted,
                ));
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

    fn modal_lessons(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let mut next_lesson: Option<u8> = None;
        let completed = self.profile.lessons_done.clone();
        if self.lesson_open.is_none() {
            self.lesson_open = Some(1);
            self.lesson_answers =
                vec![None; lessons::lesson(1).map(|l| l.questions.len()).unwrap_or(0)];
            self.lesson_result = None;
        }
        let response = egui::Modal::new(Id::new("modal_lessons"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(840.0);
                if Self::modal_header(
                    ui,
                    "Lessons",
                    "Nine short lessons, each with a quick quiz. Finish one to unlock the next.",
                    p,
                ) {
                    close = true;
                }
                ui.add_space(6.0);
                let body_h = (ctx.screen_rect().height() - 270.0).clamp(300.0, 560.0);
                let shorts = [
                    "Rules", "Foundations", "Stock", "Tableau", "Low cards", "Planning",
                    "Kings", "Ahead", "Variants",
                ];
                ScrollArea::vertical()
                    .id_salt("lesson_body")
                    .max_height(body_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for lesson in LESSONS {
                                let unlocked = lessons::unlocked(lesson.id, &completed);
                                let done = completed.contains(&lesson.id);
                                let active = self.lesson_open == Some(lesson.id);
                                let label = format!(
                                    "{} {}{}",
                                    lesson.id,
                                    shorts[(lesson.id - 1) as usize],
                                    if done { " ✓" } else { "" }
                                );
                                let fill = if active { p.amber_soft } else { p.paper2 };
                                let fg = if unlocked { p.ink } else { p.muted };
                                let button = egui::Button::new(
                                    RichText::new(label)
                                        .font(theme::sans(11.0))
                                        .color(fg),
                                )
                                .fill(fill)
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if active { p.gold } else { p.line },
                                ))
                                .corner_radius(7)
                                .min_size(Vec2::new(104.0, 30.0));
                                let response = ui.add_enabled(unlocked, button);
                                if response.clicked() {
                                    self.lesson_open = Some(lesson.id);
                                    self.lesson_answers =
                                        vec![None; lesson.questions.len()];
                                    self.lesson_result = None;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        let Some(id) = self.lesson_open else {
                            return;
                        };
                        let Some(lesson) = lessons::lesson(id) else {
                            return;
                        };
                        self.lesson_detail(ui, lesson, p, &mut next_lesson);
                    });
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Close", false, p, 32.0).clicked() {
                        close = true;
                    }
                });
            });
        if let Some(id) = next_lesson {
            self.lesson_open = Some(id);
            self.lesson_answers =
                vec![None; lessons::lesson(id).map(|l| l.questions.len()).unwrap_or(0)];
            self.lesson_result = None;
        }
        if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    fn lesson_detail(
        &mut self,
        ui: &mut Ui,
        lesson: &'static Lesson,
        p: &Palette,
        next_lesson: &mut Option<u8>,
    ) {
        ui.label(theme::heading(lesson.title, 21.0, p.ink));
        ui.label(theme::body(lesson.subtitle, 12.0, p.muted));
        ui.add_space(8.0);
        for paragraph in lesson.paragraphs {
            ui.add(
                egui::Label::new(theme::body(*paragraph, 12.5, p.ink)).wrap(),
            );
            ui.add_space(5.0);
        }
        ui.add_space(4.0);
        Frame::new()
            .fill(p.amber_soft)
            .stroke(Stroke::new(1.0_f32, p.line))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Tip · {}", lesson.tip))
                        .font(theme::sans(11.5))
                        .color(p.ink),
                );
            });
        ui.add_space(10.0);
        ui.label(theme::heading("Check your understanding", 16.0, p.ink));
        ui.add_space(4.0);
        for (q_index, question) in lesson.questions.iter().enumerate() {
            Frame::new()
                .fill(p.paper2)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.label(theme::body(
                        format!("{}. {}", q_index + 1, question.prompt),
                        12.0,
                        p.ink,
                    ).strong());
                    ui.add_space(4.0);
                    for (option_index, option) in question.options.iter().enumerate() {
                        let selected = self
                            .lesson_answers
                            .get(q_index)
                            .and_then(|answer| *answer)
                            == Some(option_index);
                        if ui
                            .selectable_label(
                                selected,
                                RichText::new(*option)
                                    .font(theme::sans(11.5))
                                    .color(if selected { p.ink } else { p.muted }),
                            )
                            .clicked()
                        {
                            if let Some(slot) = self.lesson_answers.get_mut(q_index) {
                                *slot = Some(option_index);
                            }
                            self.lesson_result = None;
                        }
                    }
                    if let Some((correct, total)) = self.lesson_result {
                        let is_correct = self
                            .lesson_answers
                            .get(q_index)
                            .and_then(|answer| *answer)
                            == Some(question.correct);
                        if is_correct {
                            ui.label(
                                RichText::new("Correct.")
                                    .font(theme::sans(10.5))
                                    .color(p.green)
                                    .strong(),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!(
                                    "Not quite — the answer is \"{}\". {}",
                                    question.options[question.correct], question.explanation
                                ))
                                .font(theme::sans(10.5))
                                .color(p.red),
                            );
                        }
                        let _ = (correct, total);
                    }
                });
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        let mut submitted_now = false;
        ui.horizontal(|ui| {
            let answered = self
                .lesson_answers
                .iter()
                .all(|answer| answer.is_some());
            let submit = ui.add_enabled(
                answered,
                egui::Button::new(
                    RichText::new(if self.lesson_result.is_some() {
                        "Check again"
                    } else {
                        "Submit my answers"
                    })
                    .font(theme::sans(12.0))
                    .color(Color32::from_rgb(0x1c, 0x24, 0x1f))
                    .strong(),
                )
                .fill(p.gold)
                .stroke(Stroke::new(1.0_f32, p.gold))
                .corner_radius(8)
                .min_size(Vec2::new(0.0, 30.0)),
            );
            if submit.clicked() {
                submitted_now = true;
                let answers: Vec<usize> = self
                    .lesson_answers
                    .iter()
                    .map(|answer| answer.unwrap_or(usize::MAX))
                    .collect();
                let (correct, total) = lessons::grade(lesson, &answers);
                self.lesson_result = Some((correct, total));
                if correct == total {
                    self.profile.complete_lesson(lesson.id);
                }
            }
            if let Some((correct, total)) = self.lesson_result {
                ui.label(theme::body(
                    format!("{}/{} correct", correct, total),
                    12.0,
                    if correct == total { p.green } else { p.amber },
                ).strong());
                if correct == total {
                    ui.label(theme::body("Lesson complete.", 11.5, p.green));
                    if lesson.id < 9 {
                        if button(ui, "Next lesson →", false, p, 30.0).clicked() {
                            *next_lesson = Some(lesson.id + 1);
                        }
                    }
                }
            }
        });
        if submitted_now {
            ui.scroll_to_cursor(Some(Align::BOTTOM));
        }
    }

    fn modal_settings(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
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
                        &mut self.profile.settings.no_net,
                        theme::body("No-net mode", 12.0, p.ink),
                    )
                    .changed()
                {
                    self.profile.save();
                }
                ui.label(theme::body(
                    "No move alerts while you play. The deal is still verified.",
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
                ui.separator();
                ui.label(theme::body(
                    "Saved games, statistics and the verified pool live in your user data folder. Nothing is sent over the network.",
                    10.5,
                    p.muted,
                ));
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Close", true, p, 32.0).clicked() {
                        close = true;
                    }
                });
            });
        if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    fn modal_abandon(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let mut do_abandon = false;
        let response = egui::Modal::new(Id::new("modal_abandon"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(theme::heading("Abandon this game?", 21.0, p.ink));
                ui.add_space(6.0);
                ui.label(theme::body(
                    "The game is recorded as a loss. You can start a new verified deal right away.",
                    12.0,
                    p.muted,
                ));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let abandon = ui.add(
                        egui::Button::new(
                            RichText::new("Abandon")
                                .font(theme::sans(12.0))
                                .color(p.danger)
                                .strong(),
                        )
                        .fill(p.danger_soft)
                        .stroke(Stroke::new(1.0_f32, p.danger))
                        .corner_radius(8)
                        .min_size(Vec2::new(0.0, 32.0)),
                    );
                    if abandon.clicked() {
                        do_abandon = true;
                    }
                    if button(ui, "Keep playing", true, p, 32.0).clicked() {
                        close = true;
                    }
                });
            });
        if do_abandon {
            self.abandon();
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
        let walkthrough = game.walkthrough_used;
        let lines = coach::win_summary(
            game.history.len(),
            game.elapsed(),
            game.hints,
            game.errors,
            Some(game.level),
        );
        let title = if walkthrough {
            "Solution complete"
        } else {
            "Deal won!"
        };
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
                        if walkthrough { "★" } else { "♛" },
                        FontId::new(36.0, egui::FontFamily::Proportional),
                        p.gold,
                    );
                    ui.add_space(6.0);
                    ui.label(theme::heading(title, 25.0, p.ink));
                    if walkthrough {
                        ui.label(theme::body(
                            "This was a walkthrough; it does not count as a win in your statistics.",
                            11.0,
                            p.muted,
                        ));
                    }
                    ui.add_space(8.0);
                    for line in &lines {
                        ui.label(theme::body(line.clone(), 12.0, p.ink));
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if button(ui, "New verified deal", true, p, 34.0).clicked() {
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
            self.new_level = self.profile.suggested_level();
            self.new_draw = self.profile.settings.draw;
        } else if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }

    fn walkthrough_bar(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(game) = &self.game else {
            return;
        };
        let Some(walk) = &game.walkthrough else {
            return;
        };
        let index = walk.index;
        let total = walk.moves.len();
        Frame::new()
            .fill(p.paper2)
            .stroke(Stroke::new(1.0_f32, p.line))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::small_caps("Walkthrough", 9.0, p.amber));
                    ui.label(theme::body(
                        format!("Move {} / {}", index.min(total), total),
                        11.5,
                        p.ink,
                    ).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("✕").font(theme::sans(13.0)).color(p.muted),
                                )
                                .fill(p.paper)
                                .stroke(Stroke::new(1.0_f32, p.line))
                                .corner_radius(6),
                            )
                            .clicked()
                        {
                            if let Some(game) = &mut self.game {
                                game.walkthrough = None;
                            }
                            self.walk_playing = false;
                        }
                        let next = ui
                            .add(
                                egui::Button::new(
                                    RichText::new("→").font(theme::sans(15.0)).color(p.ink),
                                )
                                .fill(p.paper)
                                .stroke(Stroke::new(1.0_f32, p.line))
                                .corner_radius(6),
                            );
                        if next.clicked() {
                            self.complete_walkthrough_move();
                        }
                        let play_label = if self.walk_playing { "❚❚" } else { "▶" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(play_label)
                                        .font(theme::sans(13.0))
                                        .color(Color32::from_rgb(0x1c, 0x24, 0x1f)),
                                )
                                .fill(p.gold)
                                .stroke(Stroke::new(1.0_f32, p.gold))
                                .corner_radius(6),
                            )
                            .clicked()
                        {
                            self.walk_playing = !self.walk_playing;
                            self.walk_last_step = Instant::now();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("←").font(theme::sans(15.0)).color(p.ink),
                                )
                                .fill(p.paper)
                                .stroke(Stroke::new(1.0_f32, p.line))
                                .corner_radius(6),
                            )
                            .clicked()
                        {
                            if let Some(game) = &mut self.game {
                                game.walk_prev();
                            }
                        }
                    });
                });
            });
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (undo, redo, hint, new_deal, escape) = ctx.input_mut(|input| {
            // egui ignores an extra Shift when matching, so Ctrl+Shift+Z has to
            // be consumed before Ctrl+Z.
            let redo_shift = input.consume_key(
                egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                egui::Key::Z,
            );
            (
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Z),
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Y) || redo_shift,
                input.key_pressed(egui::Key::H),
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
                if game.walkthrough.is_some() {
                    game.walkthrough = None;
                    self.walk_playing = false;
                } else {
                    game.selected = None;
                }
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
        if hint {
            self.ask_hint(HintLevel::Medium);
        }
        if let Some(game) = &self.game {
            if game.walkthrough.is_some() {
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                    self.complete_walkthrough_move();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                    if let Some(game) = &mut self.game {
                        game.walk_prev();
                    }
                }
            }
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

        if self.walk_playing {
            if self.walk_last_step.elapsed() > Duration::from_millis(650) {
                self.walk_last_step = Instant::now();
                if self.modal == Modal::None {
                    self.complete_walkthrough_move();
                }
            }
        }

        self.show_modals(ctx, &p);
        self.show_toasts(ctx, &p);

        if self.pending_deal.is_some()
            || self.solve_job.is_some()
            || !self.toasts.is_empty()
            || self
                .game
                .as_ref()
                .map(|game| game.ended.is_none())
                .unwrap_or(false)
        {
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
    }
}

#[cfg(test)]
mod board_tests {
    use super::*;
    use klondike_coach::cards::{card, Card, CLUBS, DIAMONDS, HEARTS};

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

    fn game(state: State, solution: Vec<Move>) -> Game {
        let deal = Deal::numbered(1, DRAW_ONE).unwrap().initial_state().unwrap();
        let moves = solve(&deal, SolveConfig::default())
            .solution
            .expect("deal 1 is solvable");
        let item = PoolItem {
            number: 1,
            draw: DRAW_ONE,
            level: 1,
            score: 1,
            expanded: 1,
            solution_length: moves.len() as u32,
            solution: klondike_coach::moves::encode_solution(&moves),
            source: String::new(),
        };
        // Start from a real deal, then swap in the position under test.
        let mut game = Game::new(&item, deal).expect("the solution replays");
        game.initial = state.clone();
        game.state = state;
        game.solution = Some(solution);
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
        let mut game = game(state, moves.clone());
        for mv in moves {
            game.play(mv, false, false).expect("legal");
        }
        assert!(game.won);
        assert!(game.undo());
        assert!(!game.won);
        assert!(game.redo());
        assert!(game.won && game.ended.is_some());
    }

    #[test]
    fn following_the_solution_keeps_the_position_winnable() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state, moves.clone());
        game.play(moves[0], false, false).expect("legal");
        assert_eq!(game.solution.as_deref(), Some(&moves[1..]));
        assert!(game.check.ok);
    }

    #[test]
    fn a_walkthrough_cannot_step_back_past_its_start() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state, moves.clone());
        game.play(moves[0], false, false).expect("legal");
        game.start_walkthrough(moves[1..].to_vec());
        let start = game.state.clone();
        assert!(!game.walk_prev());
        assert_eq!(game.state, start);
    }

    #[test]
    fn an_abandoned_game_cannot_be_resumed() {
        let (state, moves) = two_moves_from_winning();
        let mut game = game(state, moves.clone());
        game.play(moves[0], false, false).expect("legal");
        game.abandoned = true;
        assert!(!game.undo());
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


