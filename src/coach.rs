//! Position analysis, game plan, explanations, hints and gentle alerts.
//!
//! Everything here is factual: it reads the position and the solver's
//! solution, and turns them into teaching sentences. The solver decides what
//! is legal; this module decides what is worth saying.

use crate::cards::{self, rank, Card, ACE, KING};
use crate::moves::{describe_move, moved_card, Move};
use crate::state::{safe_for_foundation, State, TABLEAU_COLUMNS};

#[derive(Clone, Debug)]
pub struct CardSpot {
    pub card: Card,
    pub column: Option<usize>,
    pub depth: usize,
    pub in_waste: bool,
    pub in_stock: bool,
}

impl CardSpot {
    pub fn where_text(&self) -> String {
        if self.in_waste {
            "in the waste".to_string()
        } else if self.in_stock {
            "in the stock".to_string()
        } else if let Some(column) = self.column {
            format!("column {}", column + 1)
        } else {
            "on the foundation".to_string()
        }
    }
}

#[derive(Clone, Debug)]
pub struct ColumnReport {
    pub index: usize,
    pub length: usize,
    pub face_down: usize,
    pub top: Option<Card>,
    pub run: usize,
    pub empty: bool,
    pub low_cards: Vec<CardSpot>,
}

impl ColumnReport {
    /// Rough number of moves needed to empty the column.
    pub fn empty_cost(&self) -> usize {
        if self.empty {
            0
        } else {
            self.length.saturating_sub(self.run) + 1
        }
    }
}

#[derive(Clone, Debug)]
pub struct Analysis {
    pub low_cards: Vec<CardSpot>,
    pub buried_low: Vec<CardSpot>,
    pub columns: Vec<ColumnReport>,
    pub misplaced_kings: Vec<CardSpot>,
    pub empty_columns: Vec<usize>,
    pub foundation_total: u32,
    pub foundation_counts: [u8; 4],
    pub total_face_down: usize,
    pub stock_count: usize,
    pub waste_count: usize,
    pub waste_top: Option<Card>,
    pub longest_run: usize,
}

impl Analysis {
    pub fn aces_in_play(&self) -> usize {
        self.low_cards.iter().filter(|s| rank(s.card) == ACE).count()
    }

    pub fn twos_in_play(&self) -> usize {
        self.low_cards.iter().filter(|s| rank(s.card) == 2).count()
    }

    pub fn most_urgent(&self) -> Option<&CardSpot> {
        self.buried_low
            .iter()
            .max_by_key(|spot| (spot.depth, 2u8.saturating_sub(rank(spot.card))))
    }

    pub fn easiest_column(&self) -> Option<&ColumnReport> {
        self.columns
            .iter()
            .filter(|column| !column.empty)
            .min_by_key(|column| (column.empty_cost(), column.face_down))
    }
}

pub fn analyze(state: &State) -> Analysis {
    let mut low_cards = Vec::new();
    let mut buried_low = Vec::new();
    let mut columns = Vec::new();
    let mut misplaced_kings = Vec::new();

    for (index, column) in state.columns.iter().enumerate() {
        let face_down = state.face_down_count(index);
        let mut column_low = Vec::new();
        for (card_index, &c) in column.iter().enumerate() {
            let depth = column.len() - card_index - 1;
            if rank(c) <= 2 {
                let spot = CardSpot {
                    card: c,
                    column: Some(index),
                    depth,
                    in_waste: false,
                    in_stock: false,
                };
                low_cards.push(spot.clone());
                column_low.push(spot.clone());
                if depth > 0 {
                    buried_low.push(spot);
                }
            }
            if rank(c) == KING && depth > 0 {
                misplaced_kings.push(CardSpot {
                    card: c,
                    column: Some(index),
                    depth,
                    in_waste: false,
                    in_stock: false,
                });
            }
        }
        columns.push(ColumnReport {
            index,
            length: column.len(),
            face_down,
            top: column.last().copied(),
            run: state.run_length(index),
            empty: column.is_empty(),
            low_cards: column_low,
        });
    }

    for &c in &state.waste {
        if rank(c) <= 2 {
            low_cards.push(CardSpot {
                card: c,
                column: None,
                depth: 0,
                in_waste: true,
                in_stock: false,
            });
        }
    }

    buried_low.sort_by_key(|spot| std::cmp::Reverse(spot.depth));

    Analysis {
        low_cards,
        buried_low,
        columns,
        misplaced_kings,
        empty_columns: state.empty_columns(),
        foundation_total: state.foundation_total(),
        foundation_counts: state.foundations,
        total_face_down: state.total_face_down(),
        stock_count: state.stock.len(),
        waste_count: state.waste.len(),
        waste_top: state.waste_top(),
        longest_run: (0..TABLEAU_COLUMNS)
            .map(|c| state.run_length(c))
            .max()
            .unwrap_or(0),
    }
}

#[derive(Clone, Debug)]
pub struct PlanPoint {
    pub kind: &'static str,
    pub text: String,
}

fn add_point(
    points: &mut Vec<PlanPoint>,
    seen: &mut Vec<String>,
    kind: &'static str,
    text: String,
) {
    if points.len() < 6 && !seen.contains(&text) {
        seen.push(text.clone());
        points.push(PlanPoint { kind, text });
    }
}

pub fn build_plan(state: &State, analysis: &Analysis) -> (Vec<PlanPoint>, String) {
    let mut points: Vec<PlanPoint> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    if let Some(spot) = analysis.most_urgent() {
        let name = cards::symbol(spot.card);
        if spot.in_waste {
            add_point(&mut points, &mut seen, 
                "low_card",
                format!("Take the {} from the waste when it is on top.", name),
            );
        } else if let Some(column) = spot.column {
            if spot.depth >= 2 {
                add_point(&mut points, &mut seen, 
                    "low_card",
                    format!(
                        "Priority: free the {} (column {}, {} cards above it).",
                        name,
                        column + 1,
                        spot.depth
                    ),
                );
            } else {
                add_point(&mut points, &mut seen, 
                    "low_card",
                    format!(
                        "The {} is one move away in column {}.",
                        name,
                        column + 1
                    ),
                );
            }
        }

        // Name the card that covers it, when it is a high card.
        if !spot.in_waste {
            if let Some(column) = spot.column {
                let cards = &state.columns[column];
                if spot.depth > 0 {
                    let blocker = cards[cards.len() - spot.depth];
                    if rank(blocker) >= 10 {
                        add_point(&mut points, &mut seen, 
                            "blocked",
                            format!(
                                "Warning: the {} is under the {} in column {}.",
                                name,
                                cards::symbol(blocker),
                                column + 1
                            ),
                        );
                    }
                }
            }
        }
    }

    if let Some(column) = analysis.easiest_column() {
        if column.length <= 5 && column.empty_cost() <= 4 && column.face_down > 0 {
            add_point(&mut points, &mut seen, 
                "empty_column",
                format!(
                    "Column {} can be emptied in about {} move{}: an empty column is valuable.",
                    column.index + 1,
                    column.empty_cost(),
                    if column.empty_cost() == 1 { "" } else { "s" }
                ),
            );
        }
    }

    if let Some(king) = analysis.misplaced_kings.first() {
        if let Some(column) = king.column {
            add_point(&mut points, &mut seen, 
                "king",
                format!(
                    "The {} is covered in column {}; keep an empty column for it.",
                    cards::symbol(king.card),
                    column + 1
                ),
            );
        }
    }

    if analysis.stock_count > 0 && analysis.aces_in_play() > 0 {
        add_point(&mut points, &mut seen, 
            "stock",
            format!(
                "{} card{} remain in the stock: drawing is part of the plan, not a last resort.",
                analysis.stock_count,
                if analysis.stock_count == 1 { "" } else { "s" }
            ),
        );
    }

    if analysis.empty_columns.is_empty() {
        add_point(&mut points, &mut seen, 
            "space",
            "No empty column yet: build runs to free one, and do not spend it on a weak King."
                .to_string(),
        );
    } else if analysis.empty_columns.len() > 1 {
        add_point(&mut points, &mut seen, 
            "space",
            format!(
                "{} empty columns: kings can wait, and long runs can move.",
                analysis.empty_columns.len()
            ),
        );
    }

    if points.len() < 4 {
        add_point(&mut points, &mut seen, 
            "foundation",
            "Build Aces and 2s first; each one opens its suit and steadies the board.".to_string(),
        );
    }
    if points.len() < 4 {
        add_point(&mut points, &mut seen, 
            "method",
            "Prefer a move that turns a hidden card face up over a move that only rearranges cards."
                .to_string(),
        );
    }

    let aces = analysis.aces_in_play();
    let twos = analysis.twos_in_play();
    let summary = format!(
        "Low cards: {} ace{}, {} two{} · {} empty column{} · {} cards face down",
        aces,
        if aces == 1 { "" } else { "s" },
        twos,
        if twos == 1 { "" } else { "s" },
        analysis.empty_columns.len(),
        if analysis.empty_columns.len() == 1 { "" } else { "s" },
        analysis.total_face_down
    );
    (points, summary)
}

#[derive(Clone, Debug)]
pub struct Explanation {
    pub title: &'static str,
    pub text: String,
}

pub fn explain_move(before: &State, mv: &Move, _after: &State) -> Explanation {
    let card = moved_card(before, mv);
    let card_name = card.map(cards::symbol).unwrap_or_else(|| "card".to_string());

    match *mv {
        Move::WasteToFoundation | Move::ColumnToFoundation(_) => {
            let safe = card.map(|c| safe_for_foundation(before, c)).unwrap_or(false);
            if safe {
                Explanation {
                    title: "Safe foundation move",
                    text: format!(
                        "The {} goes up without blocking anything: both opposite-colour cards below it are already home.",
                        card_name
                    ),
                }
            } else {
                Explanation {
                    title: "Foundation move",
                    text: format!(
                        "The {} moves up. This is legal, but check that no tableau run needs it first.",
                        card_name
                    ),
                }
            }
        }
        Move::ColumnToColumn { src, count, dest } => {
            let emptied = state_col_len(before, src) == count;
            let exposed = exposed_after(before, mv);
            if emptied {
                Explanation {
                    title: "Empty column",
                    text: format!(
                        "Column {} is freed. An empty column can hold a King and lets long runs move.",
                        src + 1
                    ),
                }
            } else if let Some(c) = exposed {
                if rank(c) <= 2 {
                    Explanation {
                        title: "Free a low card",
                        text: format!(
                            "Moving {} exposes the {} — a low card that can soon reach its foundation.",
                            card_name,
                            cards::symbol(c)
                        ),
                    }
                } else {
                    Explanation {
                        title: "Reveal a card",
                        text: format!(
                            "Moving {} turns the {} face up in column {}.",
                            card_name,
                            cards::symbol(c),
                            src + 1
                        ),
                    }
                }
            } else if before.columns[dest].is_empty() {
                Explanation {
                    title: "Place a king",
                    text: format!(
                        "{} starts a new column. Only a King may sit on an empty space.",
                        card_name
                    ),
                }
            } else {
                Explanation {
                    title: "Build the tableau",
                    text: format!(
                        "{} lands on {} and keeps the descending colour pattern intact.",
                        card_name,
                        before
                            .top(dest)
                            .map(cards::symbol)
                            .unwrap_or_else(|| "the column".into())
                    ),
                }
            }
        }
        Move::WasteToColumn(dest) => Explanation {
            title: "Use the waste",
            text: format!(
                "{} leaves the waste for column {} — a drawn card put to work.",
                card_name,
                dest + 1
            ),
        },
        Move::Draw => Explanation {
            title: "Draw",
            text: if before.draw == 3 {
                "Turn over three more cards. Draw-three hides two cards at a time, so plan around it."
                    .to_string()
            } else {
                "Turn over the next card from the stock.".to_string()
            },
        },
        Move::Recycle => Explanation {
            title: "Recycle the stock",
            text: "The waste is turned back over so the stock can be read again.".to_string(),
        },
        Move::FoundationToColumn { suit, dest } => Explanation {
            title: "Bring a card back",
            text: format!(
                "{} comes back from the foundation to column {} to unblock the tableau.",
                before
                    .foundation_top(suit as u8)
                    .map(cards::symbol)
                    .unwrap_or_else(|| "A card".into()),
                dest + 1
            ),
        },
    }
}

fn state_col_len(state: &State, column: usize) -> usize {
    state.columns.get(column).map(Vec::len).unwrap_or(0)
}

fn exposed_after(state: &State, mv: &Move) -> Option<Card> {
    if let Move::ColumnToColumn { src, count, .. } = *mv {
        let cards = &state.columns[src];
        if cards.len() > count {
            return Some(cards[cards.len() - count - 1]);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintLevel {
    Light,
    Medium,
    Full,
}

impl HintLevel {
    pub fn label(&self) -> &'static str {
        match self {
            HintLevel::Light => "Light hint",
            HintLevel::Medium => "Medium hint",
            HintLevel::Full => "Full hint",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Hint {
    pub text: String,
    pub mv: Option<Move>,
    pub labels: Vec<&'static str>,
}

pub fn build_hint(
    state: &State,
    solution: Option<&[Move]>,
    level: HintLevel,
    analysis: &Analysis,
) -> Hint {
    let Some(moves) = solution else {
        return Hint {
            text: "The coach is still looking for a solution from this position.".to_string(),
            mv: None,
            labels: vec![],
        };
    };
    let Some(&first) = moves.first() else {
        return Hint {
            text: "No move is needed: the game is already won.".to_string(),
            mv: None,
            labels: vec![],
        };
    };
    let after = crate::moves::apply(state, &first).unwrap_or_else(|| state.clone());
    let explanation = explain_move(state, &first, &after);

    let focus = match first {
        Move::Draw | Move::Recycle => None,
        Move::WasteToFoundation | Move::WasteToColumn(_) | Move::FoundationToColumn { .. } => {
            Some("the waste".to_string())
        }
        Move::ColumnToFoundation(column) => Some(format!("column {}", column + 1)),
        Move::ColumnToColumn { src, .. } => Some(format!("column {}", src + 1)),
    };

    match level {
        HintLevel::Light => {
            let text = match focus {
                Some(area) => format!("Look at {}.", area),
                None => "Look at the stock and the waste.".to_string(),
            };
            Hint {
                text,
                mv: None,
                labels: vec![],
            }
        }
        HintLevel::Medium => Hint {
            text: format!(
                "{}. Look at {}.",
                explanation.title,
                focus.unwrap_or_else(|| "the stock".into())
            ),
            mv: None,
            labels: vec![explanation.title],
        },
        HintLevel::Full => {
            let mut text = format!("{}. {}", describe_move(state, &first), explanation.text);
            if let Some(spot) = analysis.most_urgent() {
                if text.len() < 150 {
                    text.push_str(&format!(
                        " The {} is the card to free next.",
                        cards::symbol(spot.card)
                    ));
                }
            }
            Hint {
                text,
                mv: Some(first),
                labels: vec![explanation.title],
            }
        }
    }
}

/// Gentle, non-blocking observations about a player's move.
pub fn move_alerts(
    before: &State,
    mv: &Move,
    _after: &State,
    previous: Option<&Move>,
    expected: Option<&Move>,
    no_net: bool,
) -> Vec<String> {
    if no_net {
        return vec![];
    }
    if let Some(exp) = expected {
        if same_move(exp, mv) {
            return vec![];
        }
    }
    let mut alerts = Vec::new();
    if let Some(prev) = previous {
        if is_reverse(prev, mv) {
            alerts.push("That move undoes the previous one.".to_string());
        }
    }
    if matches!(mv, Move::WasteToFoundation | Move::ColumnToFoundation(_)) {
        if let Some(card) = moved_card(before, mv) {
            if !safe_for_foundation(before, card) {
                alerts.push(
                    "Foundation move: the card may still be needed on the tableau.".to_string(),
                );
            }
        }
    }
    if let Move::ColumnToColumn { src, count, .. } = *mv {
        if before.run_length(src) > count
            && before.columns[src].len() > count
            && before.is_face_up(src, before.columns[src].len() - count - 1)
        {
            alerts.push("That breaks a run you had already built.".to_string());
        }
    }
    alerts
}

pub fn same_move(a: &Move, b: &Move) -> bool {
    a == b
}

pub fn is_reverse(previous: &Move, current: &Move) -> bool {
    match (previous, current) {
        (
            Move::ColumnToColumn { src, count, dest },
            Move::ColumnToColumn {
                src: src2,
                count: count2,
                dest: dest2,
            },
        ) => src == dest2 && dest == src2 && count == count2,
        _ => false,
    }
}

pub fn win_summary(
    moves: usize,
    seconds: u64,
    hints: u32,
    errors: u32,
    difficulty: Option<u8>,
) -> Vec<String> {
    let grade = if hints == 0 && errors <= 1 {
        "A"
    } else if hints <= 2 && errors <= 3 {
        "B"
    } else {
        "C"
    };
    let mut lines = vec![format!(
        "You won in {} move{} and {}.",
        moves,
        if moves == 1 { "" } else { "s" },
        format_time(seconds)
    )];
    if let Some(level) = difficulty {
        lines.push(format!(
            "Level {} · {}.",
            level,
            crate::difficulty::level_name(level)
        ));
    }
    lines.push(format!(
        "{} hint{} used, {} slip{} noted. Grade: {}.",
        hints,
        if hints == 1 { "" } else { "s" },
        errors,
        if errors == 1 { "" } else { "s" },
        grade
    ));
    lines.push(match grade {
        "A" => "Clean play: you found the plan without help.".to_string(),
        "B" => "Solid game: a hint or two, but the board never got away from you.".to_string(),
        _ => "Next time, free the low cards first and count the cards above them.".to_string(),
    });
    lines
}

pub fn format_time(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn focus_column(analysis: &Analysis) -> usize {
    if let Some(spot) = analysis.most_urgent() {
        if let Some(column) = spot.column {
            return column;
        }
    }
    if let Some(column) = analysis.easiest_column() {
        return column.index;
    }
    analysis
        .columns
        .iter()
        .find(|column| !column.empty)
        .map(|column| column.index)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deals::shuffle_for_seed;
    use crate::state::DRAW_ONE;

    #[test]
    fn analysis_counts_the_opening_board() {
        let state = State::from_deal(&shuffle_for_seed(9), DRAW_ONE).unwrap();
        let analysis = analyze(&state);
        assert_eq!(analysis.total_face_down, 21);
        assert_eq!(analysis.stock_count, 24);
        assert_eq!(analysis.columns.len(), 7);
        let (plan, summary) = build_plan(&state, &analysis);
        assert!(!plan.is_empty());
        assert!(summary.contains("faces") || summary.contains("face"));
    }
}
