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
    /// Cards covering this one: in its column, or in the waste above it.
    pub depth: usize,
    pub in_waste: bool,
    pub in_stock: bool,
    /// The card is exposed (top of a column or top of the waste) and the
    /// foundation accepts it now.
    pub ready: bool,
    /// When the card cannot go home yet, the rank the foundation still needs.
    pub waits_for: Option<u8>,
    /// `safe_for_foundation`: moving it up cannot block the tableau.
    pub safe: bool,
}

impl CardSpot {
    pub fn where_text(&self) -> String {
        if self.in_waste {
            if self.depth == 0 {
                "on the waste".to_string()
            } else {
                "in the waste".to_string()
            }
        } else if self.in_stock {
            "in the stock".to_string()
        } else if let Some(column) = self.column {
            format!("column {}", column + 1)
        } else {
            "on the foundation".to_string()
        }
    }

    /// The card the foundation must receive before this one, in the same suit.
    pub fn missing_card(&self) -> Option<Card> {
        self.waits_for
            .map(|needed| cards::card(needed.min(KING), cards::suit(self.card)))
    }
}

#[derive(Clone, Debug)]
pub struct ColumnReport {
    pub index: usize,
    pub length: usize,
    pub face_down: usize,
    /// Cards the player can actually see in the column, bottom to top.
    pub visible: Vec<Card>,
    pub top: Option<Card>,
    pub run: usize,
    pub empty: bool,
    pub low_cards: Vec<CardSpot>,
    /// The whole visible stack is one run and can be moved away in one legal
    /// move, uncovering a face-down card.
    pub dig_ready: bool,
    pub dig_to: Option<usize>,
    /// The card the moving run lands on; `None` for an empty column.
    pub dig_onto: Option<Card>,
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

    /// Cards that must leave the column before the next hidden card is
    /// turned over. Every one of them is in sight.
    pub fn dig_cost(&self) -> usize {
        self.visible.len()
    }

    pub fn face_up(&self) -> usize {
        self.visible.len()
    }

    /// "the 4♦ and 9♦", or "the 4 cards above them" when the list is long.
    pub fn visible_phrase(&self) -> String {
        match self.visible.len() {
            0 => "nothing".to_string(),
            1 => format!("the {}", cards::symbol(self.visible[0])),
            2 => format!(
                "the {} and {}",
                cards::symbol(self.visible[0]),
                cards::symbol(self.visible[1])
            ),
            3 => format!(
                "the {}, {} and {}",
                cards::symbol(self.visible[0]),
                cards::symbol(self.visible[1]),
                cards::symbol(self.visible[2])
            ),
            count => format!("the {} cards above them", count),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Analysis {
    pub low_cards: Vec<CardSpot>,
    pub buried_low: Vec<CardSpot>,
    /// Every exposed card the foundation accepts right now, safe ones first.
    pub foundation_ready: Vec<CardSpot>,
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

    /// The most useful low card the player can act on.
    ///
    /// Aces come first because an Ace opens a whole suit. Among Aces, the one
    /// closest to the top is the cheapest to free. Otherwise a 2 in sight is
    /// named, even when its Ace is still missing: the sentence built from it
    /// explains that it has to wait instead of pretending it can go home.
    pub fn most_urgent(&self) -> Option<&CardSpot> {
        self.low_cards
            .iter()
            .filter(|spot| rank(spot.card) == ACE && !spot.ready)
            .min_by_key(|spot| (spot.depth, spot.column.unwrap_or(usize::MAX)))
            .or_else(|| {
                self.low_cards
                    .iter()
                    .filter(|spot| !spot.ready)
                    .min_by_key(|spot| (rank(spot.card), spot.depth))
            })
    }

    /// The Ace of a suit, when it is in sight and not home yet.
    pub fn ace_of(&self, suit: u8) -> Option<&CardSpot> {
        self.low_cards
            .iter()
            .find(|spot| rank(spot.card) == ACE && cards::suit(spot.card) == suit)
    }

    pub fn easiest_column(&self) -> Option<&ColumnReport> {
        self.columns
            .iter()
            .filter(|column| !column.empty)
            .min_by_key(|column| (column.empty_cost(), column.face_down))
    }

    /// The column where turning over a hidden card costs the fewest visible
    /// cards. Columns with a concrete legal dig come first.
    pub fn cheapest_dig(&self) -> Option<&ColumnReport> {
        self.columns
            .iter()
            .filter(|column| column.face_down > 0)
            .min_by_key(|column| (!column.dig_ready, column.dig_cost(), column.index))
    }

    /// A column whose visible stack can be moved away in one legal move.
    pub fn first_dig(&self) -> Option<&ColumnReport> {
        self.columns
            .iter()
            .filter(|column| column.dig_ready)
            .min_by_key(|column| (column.dig_cost(), column.index))
    }

    pub fn all_aces_home(&self) -> bool {
        self.foundation_counts.iter().all(|&count| count >= 1)
    }

    pub fn all_twos_home(&self) -> bool {
        self.foundation_counts.iter().all(|&count| count >= 2)
    }

    /// A low card in sight that the foundation accepts right now: on top of a
    /// column, or on top of the waste.
    pub fn ready_low(&self) -> Option<&CardSpot> {
        self.low_cards
            .iter()
            .filter(|spot| spot.ready)
            .min_by_key(|spot| (rank(spot.card), spot.depth))
    }

    /// The exposed card the coach would send home first: safe cards before
    /// cards that a run may still need, then the lowest rank.
    pub fn first_ready(&self) -> Option<&CardSpot> {
        self.foundation_ready
            .iter()
            .min_by_key(|spot| (!spot.safe, rank(spot.card), spot.depth))
    }

    pub fn ready_count(&self) -> usize {
        self.foundation_ready.len()
    }

    pub fn safe_ready_count(&self) -> usize {
        self.foundation_ready
            .iter()
            .filter(|spot| spot.safe)
            .count()
    }
}

/// Read the position the way the player sees it.
///
/// Only face-up tableau cards, the waste and the foundations are read. Cards
/// under a face-down stack are never inspected: the coach must not name a card
/// the player cannot see. The hidden cards are only counted.
pub fn analyze(state: &State) -> Analysis {
    let mut low_cards = Vec::new();
    let mut buried_low = Vec::new();
    let mut foundation_ready = Vec::new();
    let mut columns = Vec::new();
    let mut misplaced_kings = Vec::new();

    for (index, column) in state.columns.iter().enumerate() {
        let face_down = state.face_down_count(index);
        let visible = column[face_down.min(column.len())..].to_vec();
        let dig = dig_move(state, index, visible.len());
        let mut column_low = Vec::new();
        for (card_index, &c) in column.iter().enumerate().skip(face_down) {
            let depth = column.len() - card_index - 1;
            let spot = card_spot(state, c, Some(index), depth, false, false);
            if rank(c) <= 2 {
                low_cards.push(spot.clone());
                column_low.push(spot.clone());
                if depth > 0 {
                    buried_low.push(spot.clone());
                }
            }
            if spot.ready {
                foundation_ready.push(spot.clone());
            }
            if rank(c) == KING && depth > 0 {
                misplaced_kings.push(spot);
            }
        }
        columns.push(ColumnReport {
            index,
            length: column.len(),
            face_down,
            visible: visible.clone(),
            top: column.last().copied(),
            run: state.run_length(index),
            empty: column.is_empty(),
            low_cards: column_low,
            dig_ready: dig.0,
            dig_to: dig.1,
            dig_onto: dig.2,
        });
    }

    // The waste is drawn as a stack: only its top card is visible and
    // playable, so a buried waste card is never named by the coach.
    if let Some(&c) = state.waste.last() {
        let spot = card_spot(state, c, None, 0, true, false);
        if rank(c) <= 2 {
            low_cards.push(spot.clone());
        }
        if spot.ready {
            foundation_ready.push(spot);
        }
    }

    // Keep the most useful legal foundation move in front: aces first, then
    // the lowest rank, with safe cards ahead of cards that may be needed below.
    foundation_ready.sort_by_key(|spot| (!spot.safe, rank(spot.card), spot.depth));
    buried_low.sort_by_key(|spot| std::cmp::Reverse(spot.depth));

    Analysis {
        low_cards,
        buried_low,
        foundation_ready,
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

fn card_spot(
    state: &State,
    card: Card,
    column: Option<usize>,
    depth: usize,
    in_waste: bool,
    in_stock: bool,
) -> CardSpot {
    let exposed = depth == 0;
    let ready = exposed && state.foundation_accepts(card);
    let waits_for = if state.foundation_accepts(card) {
        None
    } else {
        Some((state.foundations[cards::suit(card) as usize] + 1).min(KING))
    };
    CardSpot {
        card,
        column,
        depth,
        in_waste,
        in_stock,
        ready,
        waits_for,
        safe: ready && safe_for_foundation(state, card),
    }
}

/// Can the whole visible stack of a column be moved away in one legal move,
/// uncovering a face-down card? Returns the destination and the card it lands
/// on (no card for an empty column).
fn dig_move(state: &State, column: usize, visible_len: usize) -> (bool, Option<usize>, Option<Card>) {
    if visible_len == 0 || state.face_down_count(column) == 0 {
        return (false, None, None);
    }
    // Every visible card must belong to the same movable run.
    if state.run_length(column) != visible_len {
        return (false, None, None);
    }
    let cards = &state.columns[column];
    let moving = cards[cards.len() - visible_len];
    let mut empty_dest = None;
    for dest in 0..TABLEAU_COLUMNS {
        if dest == column {
            continue;
        }
        if state.columns[dest].is_empty() {
            if rank(moving) == KING && empty_dest.is_none() {
                empty_dest = Some(dest);
            }
        } else if state.column_accepts(dest, moving) {
            return (true, Some(dest), state.top(dest));
        }
    }
    if let Some(dest) = empty_dest {
        return (true, Some(dest), None);
    }
    (false, None, None)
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

/// A sentence for a dig that is legal with the cards in sight: which run
/// moves, where it lands, and that it turns a hidden card over.
fn dig_action(column: &ColumnReport) -> Option<String> {
    let dest = column.dig_to?;
    let bottom = column.visible.first().copied()?;
    let subject = if column.visible.len() == 1 {
        format!("the {}", cards::symbol(bottom))
    } else {
        format!(
            "the {}-card run starting with the {}",
            column.visible.len(),
            cards::symbol(bottom)
        )
    };
    Some(if let Some(onto) = column.dig_onto {
        format!(
            "{} can move onto the {} in column {}, turning a new card over",
            subject,
            cards::symbol(onto),
            dest + 1
        )
    } else {
        format!(
            "{} can move to empty column {}, turning a new card over",
            subject,
            dest + 1
        )
    })
}

pub fn build_plan(_state: &State, analysis: &Analysis) -> (Vec<PlanPoint>, String) {
    let mut points: Vec<PlanPoint> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let hidden = analysis.total_face_down;
    let low_in_sight = !analysis.low_cards.is_empty();
    let ready = analysis.ready_count();
    let safe_ready = analysis.safe_ready_count();

    // First point: a move the rules actually allow right now. The foundation
    // starts with an Ace, so a 2 is never announced before its Ace is home.
    if let Some(spot) = analysis.first_ready() {
        let name = cards::symbol(spot.card);
        if spot.safe {
            if safe_ready == 1 {
                add_point(
                    &mut points,
                    &mut seen,
                    "foundation",
                    format!("The {} can go to its foundation safely now.", name),
                );
            } else {
                add_point(
                    &mut points,
                    &mut seen,
                    "foundation",
                    format!(
                        "{} cards can go home safely now: start with the {}.",
                        safe_ready, name
                    ),
                );
            }
            // A legal but unsafe card is worth a warning, not a push.
            if let Some(unsafe_spot) = analysis.foundation_ready.iter().find(|other| !other.safe) {
                add_point(
                    &mut points,
                    &mut seen,
                    "foundation",
                    format!(
                        "The {} can also go up, but it is not safe yet: a tableau run may still need it.",
                        cards::symbol(unsafe_spot.card)
                    ),
                );
            }
        } else {
            add_point(
                &mut points,
                &mut seen,
                "foundation",
                format!(
                    "The {} can go up now, but it is not safe yet: a tableau run may still need it. Check the board before sending it.",
                    name
                ),
            );
        }
    } else if let Some(spot) = analysis.most_urgent() {
        // No legal foundation move, but a low card is in sight. Say where it
        // is and what it is waiting for instead of inventing a move.
        let name = cards::symbol(spot.card);
        let mut text = if rank(spot.card) == ACE {
            if spot.in_waste {
                format!(
                    "The {} is in the waste with {} card{} over it: cycle the waste until it reaches the top, then it opens the {} foundation.",
                    name,
                    spot.depth,
                    if spot.depth == 1 { "" } else { "s" },
                    cards::SUIT_NAMES[cards::suit(spot.card) as usize]
                )
            } else if let Some(column) = spot.column {
                format!(
                    "Free the {} in column {}: {} card{} cover{} it, and it opens the {} foundation.",
                    name,
                    column + 1,
                    spot.depth,
                    if spot.depth == 1 { "" } else { "s" },
                    if spot.depth == 1 { "s" } else { "" },
                    cards::SUIT_NAMES[cards::suit(spot.card) as usize]
                )
            } else {
                format!("The {} is in sight: free it to open its foundation.", name)
            }
        } else if let (None, Some(column)) = (spot.waits_for, spot.column) {
            // The Ace is already home: this 2 only needs to be uncovered.
            format!(
                "Free the {} in column {}: {} card{} cover{} it, and its Ace is already home.",
                name,
                column + 1,
                spot.depth,
                if spot.depth == 1 { "" } else { "s" },
                if spot.depth == 1 { "s" } else { "" }
            )
        } else {
            // Any other blocked 2 is waiting for its Ace, because the
            // foundation only accepts the next card of the suit.
            let missing = spot
                .missing_card()
                .map(cards::symbol)
                .unwrap_or_else(|| "Ace".to_string());
            if spot.in_waste {
                format!(
                    "The {} is in sight in the waste, but it cannot go home yet: the {} is not on the foundation. Keep it in play and look for the Ace.",
                    name, missing
                )
            } else if let Some(column) = spot.column {
                if spot.depth > 0 {
                    format!(
                        "The {} is in sight in column {}, but it cannot go home yet: the {} is not on the foundation. Free it when the Ace appears.",
                        name,
                        column + 1,
                        missing
                    )
                } else {
                    format!(
                        "The {} is in sight on top of column {}, but it cannot go home yet: the {} is not on the foundation. Keep it on the board and look for the Ace.",
                        name,
                        column + 1,
                        missing
                    )
                }
            } else {
                format!(
                    "The {} is in sight, but it cannot go home yet: the {} is not on the foundation.",
                    name, missing
                )
            }
        };

        // If the same suit's 2 is already in sight, say that it follows the
        // Ace. This is the missing link the old plan skipped.
        if rank(spot.card) == ACE {
            if let Some(two) = analysis
                .low_cards
                .iter()
                .find(|other| rank(other.card) == 2 && cards::suit(other.card) == cards::suit(spot.card))
            {
                if !two.ready {
                    text.push_str(&format!(
                        " The {} can follow once the Ace is home.",
                        cards::symbol(two.card)
                    ));
                }
            }
        }
        add_point(&mut points, &mut seen, "low_card", text);
    } else if !analysis.all_aces_home() {
        // Nothing low is visible at all, so the plan is honest about unknown
        // cards instead of naming one.
        if let Some(column) = analysis.first_dig() {
            if let Some(action) = dig_action(column) {
                add_point(
                    &mut points,
                    &mut seen,
                    "dig",
                    format!(
                        "No Ace or 2 is in sight: {} face-down card{} unknown. Column {} hides {} under {}: {}.",
                        hidden,
                        if hidden == 1 { " is" } else { "s are" },
                        column.index + 1,
                        if column.face_down == 1 {
                            "one of them".to_string()
                        } else {
                            format!("{} of them", column.face_down)
                        },
                        column.visible_phrase(),
                        action
                    ),
                );
            }
        } else {
            if hidden == 0 {
                let source = if analysis.stock_count > 0 {
                    "the stock"
                } else {
                    "the waste"
                };
                add_point(
                    &mut points,
                    &mut seen,
                    "dig",
                    format!(
                        "No Ace or 2 is in sight, and no tableau card is face down: the next low card has to come from {}.",
                        source
                    ),
                );
            } else {
                let next = if analysis.stock_count > 0 {
                    "draw from the stock and look for an Ace"
                } else {
                    "rearrange the tableau to free a hidden card"
                };
                add_point(
                    &mut points,
                    &mut seen,
                    "dig",
                    format!(
                        "No Ace or 2 is in sight: {} face-down card{} unknown. No column can be uncovered in one move right now: {}.",
                        hidden,
                        if hidden == 1 { " is" } else { "s are" },
                        next
                    ),
                );
            }
        }
    } else {
        add_point(
            &mut points,
            &mut seen,
            "foundation",
            "All four Aces are home: keep building safe cards and turn over hidden cards when you can."
                .to_string(),
        );
    }

    // A concrete dig the player can make in one move, described with the cards
    // in sight and the card it lands on.
    if hidden > 0 && low_in_sight {
        if let Some(column) = analysis.first_dig() {
            if let Some(action) = dig_action(column) {
                add_point(
                    &mut points,
                    &mut seen,
                    "dig",
                    format!(
                        "Column {} hides {} card{} under {}: {}.",
                        column.index + 1,
                        column.face_down,
                        if column.face_down == 1 { "" } else { "s" },
                        column.visible_phrase(),
                        action
                    ),
                );
            }
        }
    }

    if let Some(column) = analysis.easiest_column() {
        if column.length <= 5 && column.face_down > 0 {
            add_point(
                &mut points,
                &mut seen,
                "empty_column",
                format!(
                    "Column {} holds only {} card{}: emptying it would give you a valuable free space.",
                    column.index + 1,
                    column.length,
                    if column.length == 1 { "" } else { "s" }
                ),
            );
        }
    }

    if let Some(king) = analysis.misplaced_kings.first() {
        if let Some(column) = king.column {
            add_point(
                &mut points,
                &mut seen,
                "king",
                format!(
                    "The {} is covered in column {}; keep an empty column for it.",
                    cards::symbol(king.card),
                    column + 1
                ),
            );
        }
    }

    if analysis.stock_count > 0 && analysis.foundation_total < 52 && points.len() < 5 {
        add_point(
            &mut points,
            &mut seen,
            "stock",
            format!(
                "{} card{} in the stock: drawing is part of the plan, not a last resort.",
                analysis.stock_count,
                if analysis.stock_count == 1 { " remains" } else { "s remain" }
            ),
        );
    }

    if analysis.empty_columns.is_empty() {
        add_point(
            &mut points,
            &mut seen,
            "space",
            "No empty column yet: build runs to free one, and do not spend it on a weak King."
                .to_string(),
        );
    } else if analysis.empty_columns.len() > 1 {
        add_point(
            &mut points,
            &mut seen,
            "space",
            format!(
                "{} empty columns: kings can wait, and long runs can move.",
                analysis.empty_columns.len()
            ),
        );
    } else {
        add_point(
            &mut points,
            &mut seen,
            "space",
            "One empty column: keep it for a King or a run that needs room.".to_string(),
        );
    }

    if points.len() < 3 {
        if analysis.all_aces_home() {
            add_point(
                &mut points,
                &mut seen,
                "foundation",
                "All four Aces are home: send up the next safe card of each suit."
                    .to_string(),
            );
        } else {
            add_point(
                &mut points,
                &mut seen,
                "foundation",
                "Build Aces and 2s first; each one opens its suit and steadies the board."
                    .to_string(),
            );
        }
    }
    if points.len() < 3 {
        add_point(
            &mut points,
            &mut seen,
            "method",
            "Prefer a move that turns a hidden card face up over a move that only rearranges cards."
                .to_string(),
        );
    }

    let aces = analysis.aces_in_play();
    let twos = analysis.twos_in_play();
    let summary = format!(
        "In sight: {} ace{}, {} two{} · {} ready for the foundation · {} empty column{} · {} card{} face down",
        aces,
        if aces == 1 { "" } else { "s" },
        twos,
        if twos == 1 { "" } else { "s" },
        ready,
        analysis.empty_columns.len(),
        if analysis.empty_columns.len() == 1 { "" } else { "s" },
        hidden,
        if hidden == 1 { "" } else { "s" }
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
            let r = card.map(rank).unwrap_or(0);
            if safe {
                if r == ACE {
                    Explanation {
                        title: "Start the suit",
                        text: format!(
                            "The {} goes home first: it opens the {} foundation and no card below it needs it.",
                            card_name,
                            card.map(|c| cards::SUIT_NAMES[cards::suit(c) as usize])
                                .unwrap_or("suit")
                        ),
                    }
                } else if r == 2 {
                    Explanation {
                        title: "Safe foundation move",
                        text: format!(
                            "The {} goes up on its Ace. The coach treats Aces and 2s as safe to send home.",
                            card_name
                        ),
                    }
                } else {
                    Explanation {
                        title: "Safe foundation move",
                        text: format!(
                            "The {} goes up safely: both opposite-colour suits are already at least one rank below it, so no run still needs it.",
                            card_name
                        ),
                    }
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
            let exposed = exposure_after(before, mv);
            if emptied {
                Explanation {
                    title: "Empty column",
                    text: format!(
                        "Column {} is freed. An empty column can hold a King and lets long runs move.",
                        src + 1
                    ),
                }
            } else if let Exposure::Visible(c) = exposed {
                if rank(c) <= 2 {
                    Explanation {
                        title: "Free a low card",
                        text: format!(
                            "Moving {} exposes the {} — a low card. An Ace can go home at once; a 2 follows its Ace.",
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
            } else if exposed == Exposure::Hidden {
                Explanation {
                    title: "Turn a card over",
                    text: format!(
                        "Moving {} turns the next card face up in column {}; nobody can tell yet what it is.",
                        card_name,
                        src + 1
                    ),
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

/// What a tableau move uncovers: a card in sight, a face-down card whose value
/// the coach must not name, or nothing at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exposure {
    None,
    Visible(Card),
    Hidden,
}

fn exposure_after(state: &State, mv: &Move) -> Exposure {
    if let Move::ColumnToColumn { src, count, .. } = *mv {
        let cards = &state.columns[src];
        if cards.len() > count {
            let index = cards.len() - count - 1;
            if state.is_face_up(src, index) {
                return Exposure::Visible(cards[index]);
            }
            return Exposure::Hidden;
        }
    }
    Exposure::None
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
                let moving = moved_card(state, &first);
                if text.len() < 150 && moving != Some(spot.card) {
                    let name = cards::symbol(spot.card);
                    if rank(spot.card) == ACE {
                        if spot.in_waste {
                            text.push_str(&format!(
                                " The {} is still in the waste: cycle back to it when you can.",
                                name
                            ));
                        } else if let Some(column) = spot.column {
                            text.push_str(&format!(
                                " Next, free the {} in column {}.",
                                name,
                                column + 1
                            ));
                        }
                    } else if spot.waits_for.is_some() {
                        text.push_str(&format!(
                            " The {} can follow once its Ace is home.",
                            name
                        ));
                    }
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
        (Move::ColumnToFoundation(src), Move::FoundationToColumn { dest, .. }) => src == dest,
        (Move::FoundationToColumn { dest, .. }, Move::ColumnToFoundation(src)) => src == dest,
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

/// Where a light hint should send the player's eyes: a legal card in sight,
/// then the cheapest column to dig, then any column with cards.
pub fn focus_text(analysis: &Analysis) -> String {
    if let Some(spot) = analysis.first_ready() {
        return spot
            .column
            .map(|column| format!("column {}", column + 1))
            .unwrap_or_else(|| "the waste".to_string());
    }
    if let Some(spot) = analysis.most_urgent() {
        if let Some(column) = spot.column {
            return format!("column {}", column + 1);
        }
        return "the waste".to_string();
    }
    if let Some(column) = analysis.first_dig() {
        return format!("column {}", column.index + 1);
    }
    if analysis.stock_count > 0 {
        return "the stock".to_string();
    }
    if let Some(column) = analysis.cheapest_dig() {
        return format!("column {}", column.index + 1);
    }
    analysis
        .columns
        .iter()
        .find(|column| !column.empty)
        .map(|column| format!("column {}", column.index + 1))
        .unwrap_or_else(|| "the stock".to_string())
}

pub fn focus_column(analysis: &Analysis) -> usize {
    if let Some(spot) = analysis.first_ready() {
        if let Some(column) = spot.column {
            return column;
        }
    }
    if let Some(column) = analysis.most_urgent().and_then(|spot| spot.column) {
        return column;
    }
    if let Some(column) = analysis.first_dig() {
        return column.index;
    }
    if let Some(column) = analysis.cheapest_dig() {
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

    fn board(columns: &[&[(u8, u8)]], face_up: &[u8]) -> State {
        let mut state = State::new_empty(DRAW_ONE);
        for (index, cards) in columns.iter().enumerate() {
            state.columns[index] = cards
                .iter()
                .map(|&(r, s)| crate::cards::card(r, s))
                .collect();
        }
        for (index, &count) in face_up.iter().enumerate() {
            state.face_up[index] = count;
        }
        state
    }

    #[test]
    fn the_plan_only_names_cards_in_sight() {
        use crate::cards::{CLUBS, DIAMONDS, HEARTS, SPADES};
        // Column 1: 9♣ in sight, an Ace of spades and a 9♥ face down under it.
        // Column 2: a visible 2♦ under a 3♣.
        // Column 3: a 5♦ in sight over a face-down King of hearts.
        let state = board(
            &[
                &[(1, SPADES), (9, HEARTS), (9, CLUBS)],
                &[(2, DIAMONDS), (3, CLUBS)],
                &[(13, HEARTS), (5, DIAMONDS)],
                &[(10, DIAMONDS)],
                &[],
                &[],
                &[],
            ],
            &[1, 2, 1, 1, 0, 0, 0],
        );
        let analysis = analyze(&state);
        assert_eq!(analysis.low_cards.len(), 1, "only the 2♦ is in sight");
        assert_eq!(analysis.low_cards[0].card, crate::cards::card(2, DIAMONDS));
        assert!(analysis.misplaced_kings.is_empty(), "the K♥ is face down");

        let (plan, summary) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!text.contains("A♠"), "plan named a hidden ace: {text}");
        assert!(!text.contains("K♥"), "plan named a hidden king: {text}");
        assert!(
            text.contains("cannot go home yet"),
            "plan should explain the wait: {text}"
        );
        assert!(text.contains("the A♦ is not on the foundation"), "{text}");
        assert!(text.contains("Column 1 hides 2 cards"), "plan should count the backs: {text}");
        assert!(summary.contains("0 aces"), "summary counted a hidden ace: {summary}");
        assert!(summary.contains("1 two"));
        assert!(summary.contains("3 cards face down"));
        assert!(summary.contains("0 ready for the foundation"), "{summary}");
    }

    #[test]
    fn a_hidden_ace_is_never_announced() {
        use crate::cards::{HEARTS, SPADES};
        let state = board(&[&[(1, SPADES), (9, HEARTS)]], &[1]);
        let analysis = analyze(&state);
        let (plan, summary) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("No Ace or 2 is in sight"), "{text}");
        assert!(!text.contains("A♠"));
        assert!(summary.contains("0 aces"));
    }

    #[test]
    fn a_low_card_in_sight_is_never_called_absent() {
        use crate::cards::{CLUBS, HEARTS};
        // 9♥ is buried; the 2♣ is alone on top of column 2 and its Ace is missing.
        let state = board(&[&[(4, HEARTS), (9, HEARTS)], &[(2, CLUBS)]], &[1, 1]);
        let analysis = analyze(&state);
        let (plan, summary) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("2♣ is in sight"),
            "plan should notice the visible 2♣: {text}"
        );
        assert!(
            text.contains("cannot go home yet"),
            "plan must not send a 2 up before its Ace: {text}"
        );
        assert!(
            text.contains("the A♣ is not on the foundation"),
            "plan should name the missing Ace: {text}"
        );
        assert!(
            !text.contains("No Ace or 2 is in sight"),
            "plan contradicted a card in sight: {text}"
        );
        assert!(summary.contains("1 two"));
        assert!(summary.contains("0 ready for the foundation"));
    }

    #[test]
    fn a_two_without_its_ace_is_never_sent_to_the_foundation() {
        use crate::cards::{CLUBS, HEARTS, SPADES};
        // The picture's case: an empty foundation and a 2♣ alone on a column.
        let state = board(
            &[
                &[(6, CLUBS)],
                &[(2, CLUBS)],
                &[(9, HEARTS)],
                &[(4, SPADES)],
            ],
            &[1, 1, 1, 1],
        );
        let analysis = analyze(&state);
        let (plan, summary) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !text.contains("send it to its foundation"),
            "plan sent a blocked 2 home: {text}"
        );
        assert!(
            !text.contains("can go to its foundation"),
            "plan called a blocked 2 legal: {text}"
        );
        assert!(
            text.contains("cannot go home yet"),
            "plan should explain why the 2 waits: {text}"
        );
        assert!(analysis.foundation_ready.is_empty());
        assert_eq!(analysis.low_cards[0].waits_for, Some(1));
        assert!(summary.contains("0 ready for the foundation"), "{summary}");
    }

    #[test]
    fn an_ace_on_top_is_recommended_before_a_blocked_two() {
        use crate::cards::{CLUBS, HEARTS};
        // The A♣ is visible under the 9♥; the 2♣ is alone on top of column 2.
        let state = board(
            &[&[(1, CLUBS), (9, HEARTS)], &[(2, CLUBS)]],
            &[2, 1],
        );
        let analysis = analyze(&state);
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("Free the A♣ in column 1"),
            "the Ace is the key card: {text}"
        );
        assert!(
            text.contains("The 2♣ can follow once the Ace is home"),
            "the plan should link the 2 to the Ace: {text}"
        );
        assert!(
            !text.contains("cannot go home yet: the A♣"),
            "the 2 should not be the first target while its Ace is in sight: {text}"
        );
    }

    #[test]
    fn a_buried_waste_card_is_never_named() {
        use crate::cards::{CLUBS, HEARTS};
        let mut state = board(&[&[(9, HEARTS)]], &[1]);
        state.waste = vec![crate::cards::card(1, CLUBS), crate::cards::card(6, HEARTS)];
        let analysis = analyze(&state);
        assert!(
            analysis.low_cards.is_empty(),
            "the buried A♣ is not on top of the waste"
        );
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !text.contains("A♣"),
            "the coach named a waste card the player cannot see: {text}"
        );

        state.waste = vec![crate::cards::card(6, HEARTS), crate::cards::card(1, CLUBS)];
        let analysis = analyze(&state);
        let ace = analysis
            .low_cards
            .iter()
            .find(|spot| rank(spot.card) == 1)
            .expect("the A♣ is on top of the waste");
        assert!(ace.ready, "the top waste card is playable");
        assert!(ace.safe);
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("The A♣ can go to its foundation safely now."),
            "the top waste Ace should be offered: {text}"
        );
    }

    #[test]
    fn a_ready_foundation_card_is_never_called_illegal() {
        use crate::cards::{CLUBS, HEARTS};
        // The A♣ is home, so the 2♣ on top of column 2 is legal.
        let mut state = board(&[&[(2, CLUBS)], &[(9, HEARTS)]], &[1, 1]);
        state.foundations[CLUBS as usize] = 1;
        let analysis = analyze(&state);
        assert_eq!(analysis.ready_count(), 1);
        let (plan, summary) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("The 2♣ can go to its foundation safely now."),
            "a legal 2 should be offered: {text}"
        );
        assert!(summary.contains("1 ready for the foundation"), "{summary}");
    }

    #[test]
    fn safe_foundation_cards_come_before_unsafe_ones() {
        use crate::cards::{CLUBS, SPADES};
        // The 3♣ is legal (its 2 is home) but a tableau run may need it.
        // The A♠ is always safe.
        let mut state = board(&[&[(3, CLUBS)], &[(1, SPADES)]], &[1, 1]);
        state.foundations[CLUBS as usize] = 2;
        let analysis = analyze(&state);
        assert_eq!(analysis.ready_count(), 2);
        assert_eq!(analysis.safe_ready_count(), 1);
        assert_eq!(
            analysis.first_ready().map(|spot| spot.card),
            Some(crate::cards::card(1, SPADES))
        );
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("The A♠ can go to its foundation safely now."),
            "{text}"
        );
        assert!(
            text.contains("The 3♣ can also go up, but it is not safe yet"),
            "{text}"
        );
    }

    #[test]
    fn an_ace_explanation_does_not_invent_cards_below_it() {
        use crate::cards::{CLUBS, HEARTS};
        let state = board(&[&[(1, CLUBS)], &[(9, HEARTS)]], &[1, 1]);
        let mv = Move::ColumnToFoundation(0);
        let after = crate::moves::apply(&state, &mv).unwrap();
        let explanation = explain_move(&state, &mv, &after);
        assert_eq!(explanation.title, "Start the suit");
        assert!(!explanation.text.contains("both opposite"), "{}", explanation.text);
        assert!(explanation.text.contains("opens the clubs foundation"));
    }

    #[test]
    fn the_plan_promises_only_a_legal_dig() {
        use crate::cards::{CLUBS, DIAMONDS, HEARTS, SPADES};
        // Column 1: 6♣ over a hidden card, but no 7 is visible, so it cannot
        // move. Column 2: 2♣ can move onto the 3♦ in column 3.
        let state = board(
            &[
                &[(7, HEARTS), (6, CLUBS)],
                &[(9, SPADES), (2, CLUBS)],
                &[(3, DIAMONDS)],
            ],
            &[1, 1, 1, 0, 0, 0, 0],
        );
        let analysis = analyze(&state);
        assert!(analysis.columns[0].dig_ready == false);
        assert!(analysis.columns[1].dig_ready);
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("the 2♣ can move onto the 3♦ in column 3"),
            "the plan should name the legal dig: {text}"
        );
        assert!(
            !text.contains("cheapest place"),
            "the plan should not guess at an unplayable column: {text}"
        );
    }

    #[test]
    fn a_column_that_cannot_be_dug_is_not_announced_as_a_dig() {
        use crate::cards::{CLUBS, HEARTS};
        // The 6♣ has no 7 to land on, and there is no empty column.
        let state = board(&[&[(7, HEARTS), (6, CLUBS)]], &[1]);
        let analysis = analyze(&state);
        assert!(!analysis.columns[0].dig_ready);
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !text.contains("turning a new card over"),
            "the plan invented a dig: {text}"
        );
    }

    #[test]
    fn a_buried_two_with_its_ace_home_is_not_said_to_wait_for_it() {
        use crate::cards::{CLUBS, HEARTS};
        let mut state = board(&[&[(2, CLUBS), (9, HEARTS)]], &[2]);
        state.foundations[CLUBS as usize] = 1;
        let analysis = analyze(&state);
        let (plan, _) = build_plan(&state, &analysis);
        let text = plan
            .iter()
            .map(|point| point.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("1 card covers it, and its Ace is already home"), "{text}");
        assert!(!text.contains("cannot go home yet"), "{text}");
    }

    #[test]
    fn a_foundation_reverse_is_noticed() {
        let there = Move::ColumnToFoundation(2);
        let back = Move::FoundationToColumn {
            suit: 1,
            dest: 2,
        };
        assert!(is_reverse(&there, &back));
        assert!(is_reverse(&back, &there));
    }

    #[test]
    fn explanations_do_not_reveal_the_card_below() {
        use crate::cards::{HEARTS, SPADES};
        let state = board(
            &[&[(1, SPADES), (12, HEARTS)], &[(13, SPADES)]],
            &[1, 1],
        );
        let mv = Move::ColumnToColumn {
            src: 0,
            count: 1,
            dest: 1,
        };
        let explanation = explain_move(&state, &mv, &state);
        assert_eq!(explanation.title, "Turn a card over");
        assert!(!explanation.text.contains("A♠"), "{}", explanation.text);
    }

    #[test]
    fn explanations_still_name_a_card_that_is_already_visible() {
        use crate::cards::{CLUBS, HEARTS};
        let state = board(
            &[&[(8, CLUBS), (12, HEARTS)], &[(13, CLUBS)]],
            &[2, 1],
        );
        let mv = Move::ColumnToColumn {
            src: 0,
            count: 1,
            dest: 1,
        };
        let explanation = explain_move(&state, &mv, &state);
        assert_eq!(explanation.title, "Reveal a card");
        assert!(explanation.text.contains("8♣"), "{}", explanation.text);
    }
}
