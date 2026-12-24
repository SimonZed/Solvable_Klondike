//! The Tutorial dialog, in two parts: how to play Klondike, and how to use this
//! program. It is written for someone who knows neither card games nor computers.
//!
//! Each part is a list of pages, and each page a list of blocks: text, numbered
//! or titled items, an example, or a picture. The pictures are painted with the
//! same functions as the real board, so they always look like the game. The
//! tests check that the moves shown in them follow the rules.
//!
//! Text that names a button or a panel must use the words seen on the screen:
//! update it here when the interface changes.

use eframe::egui::{
    self, text::LayoutJob, Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2,
};

use solvable_klondike::cards::{card, Card, CLUBS, DIAMONDS, HEARTS, SPADES};
use solvable_klondike::deals::Deal;
use solvable_klondike::moves::{apply, Move};
use solvable_klondike::state::{State, DRAW_ONE};
use solvable_klondike::theme::{self, Palette};

use super::{
    button, paint_arrow, paint_board, paint_card_back, paint_card_face, paint_empty_slot,
    paint_moves, BoardLayout, KlondikeApp, Modal,
};

enum Block {
    Text(&'static str),
    /// A short title, then its explanation.
    Item(Tone, &'static str, &'static str),
    /// A number in a circle, then the explanation. The number is a step, or the
    /// one shown in the picture above.
    Number(u8, &'static str),
    Example(&'static str),
    Picture(Picture),
    /// Buttons as they look in the program. They do nothing here.
    Buttons(&'static [&'static str]),
}

#[derive(Clone, Copy)]
enum Tone {
    Plain,
    Good,
    Bad,
    Doubt,
}

#[derive(Clone, Copy)]
enum Picture {
    Order,
    Board,
    Stacking,
    Run,
    HiddenAndEmpty,
    Stock,
    Foundations,
    Window,
    Selected,
    ValidMoves,
}

struct Page {
    title: &'static str,
    blocks: &'static [Block],
}

struct Part {
    title: &'static str,
    pages: &'static [Page],
}

use Block::{Buttons, Example, Item, Number, Text};
use Tone::{Bad, Doubt, Good, Plain};

const PARTS: [Part; 2] = [
    Part {
        title: "1. How to play Klondike",
        pages: &[
            Page {
                title: "The goal",
                blocks: &[
                    Text("Klondike is a card game for one person. You win when all 52 cards are sorted into four piles, one pile for each suit, from the Ace up to the King."),
                    Block::Picture(Picture::Order),
                    Text("There are four suits. Hearts ♥ and diamonds ♦ are red. Spades ♠ and clubs ♣ are black."),
                    Text("In each suit, the cards go in this order: A (Ace, the lowest), 2, 3, 4, 5, 6, 7, 8, 9, 10, J (Jack), Q (Queen), K (King, the highest)."),
                    Text("At the start most of the cards are hidden. The game is to uncover them, by moving the ones you can see."),
                ],
            },
            Page {
                title: "The board",
                blocks: &[
                    Block::Picture(Picture::Board),
                    Number(1, "The stock: cards still face down, waiting to be turned over. The small number tells how many are left."),
                    Number(2, "The waste: the cards you turned over from the stock. You can play the one on top."),
                    Number(3, "The foundations: the four piles to complete, one for each suit. They start empty."),
                    Number(4, "The seven columns: this is where you do most of the work. At the start, only the last card of each column is face up."),
                ],
            },
            Page {
                title: "Moving a card",
                blocks: &[
                    Text("You can put a card on the last card of another column when both of these are true: it is of the other color, and it is exactly one lower."),
                    Block::Picture(Picture::Stacking),
                    Example("The 6♥ is red. It can go on the 7♠ or on the 7♣, because they are black and one higher. It cannot go on the 7♦, which is also red."),
                    Text("In the columns, cards therefore go down and the colors alternate: red, black, red, black."),
                ],
            },
            Page {
                title: "Moving several cards",
                blocks: &[
                    Text("Face-up cards that already follow each other, going down with alternating colors, can move together. The first card of the group must fit where it lands."),
                    Block::Picture(Picture::Run),
                    Example("The 8♠, 7♦ and 6♣ follow each other. The 8♠ can go on the 9♥, so all three move at once."),
                    Text("You can also take only the end of the group. Here, the 7♦ and the 6♣ could go on an 8♣ and leave the 8♠ where it is."),
                ],
            },
            Page {
                title: "Hidden cards, empty columns",
                blocks: &[
                    Block::Picture(Picture::HiddenAndEmpty),
                    Item(Plain, "Hidden cards.", "When you take the last face-up card of a column, the hidden card under it turns over by itself. You can now use it."),
                    Example("On the left, the 5♦ goes on the 6♠. The card under it turns over: it is the J♣."),
                    Item(Plain, "Empty columns.", "When a column has no cards left, only a King can go there, alone or with the cards that follow it."),
                    Example("On the right, the K♥ moves to the empty column."),
                ],
            },
            Page {
                title: "The stock and the waste",
                blocks: &[
                    Text("When nothing useful can move in the columns, turn over cards from the stock. They land face up on the waste."),
                    Block::Picture(Picture::Stock),
                    Text("The card on top of the waste can go on a column or on a foundation. The card below it can then be played too."),
                    Item(Plain, "Draw 1.", "Cards are turned over one at a time. This is the easier way to play."),
                    Item(Plain, "Draw 3.", "Cards are turned over three at a time, and you only see the last one. You must play it to reach the one before."),
                    Text("When the stock is empty, the waste is turned back over and becomes the stock again. You can do this as many times as you like."),
                ],
            },
            Page {
                title: "The foundations",
                blocks: &[
                    Text("Each foundation holds one suit. It starts with the Ace, then takes the 2, the 3, and so on up to the King."),
                    Block::Picture(Picture::Foundations),
                    Example("The hearts foundation shows the 2♥. The next card it takes is the 3♥, and no other."),
                    Text("Only the last card of a column, or the top card of the waste, can go up to a foundation."),
                    Text("The top card of a foundation can also come back down to a column. This is rarely needed, but it sometimes helps to move another card."),
                ],
            },
            Page {
                title: "Playing well",
                blocks: &[
                    Number(1, "Look at the columns before you use the stock. A move that turns over a hidden card is often the best one."),
                    Number(2, "Empty a column only when you have a King to put there. Otherwise the space stays unused."),
                    Number(3, "Do not hurry to send high cards up to the foundations. You may still need them in the columns."),
                    Example("If you send the 6♥ up too early, a 5♠ that needed a red 6 may have nowhere to go."),
                    Item(Good, "You win", "when the four foundations go from the Ace to the King."),
                    Item(Bad, "You are stuck", "when no move helps any more. Every deal in this program can be won from the start, so you can go back a few moves and try another way. Part 2 shows how."),
                ],
            },
        ],
    },
    Part {
        title: "2. How to use this program",
        pages: &[
            Page {
                title: "The window",
                blocks: &[
                    Block::Picture(Picture::Window),
                    Number(1, "The top bar: the number and level of your deal, then four buttons: Tutorial, Statistics, Settings and New deal."),
                    Number(2, "The board, where you play."),
                    Number(3, "Under the cards: how many moves you made, your playing time, and the buttons Undo, Redo, Restart and New deal."),
                    Number(4, "On the right: three panels about your deal. The last two, Valid moves and Deal status, can help you."),
                    Number(5, "Controls: a short reminder. If you do not see it, turn the wheel of the mouse over the board."),
                ],
            },
            Page {
                title: "Moving cards with the mouse",
                blocks: &[
                    Text("Use the left button of the mouse. There are three ways to move a card. Use the one you like best."),
                    Item(Plain, "Click, then click.", "Press and release the button on the card: a gold line appears around it. Then click the place where it should go."),
                    Block::Picture(Picture::Selected),
                    Example("To put the 6♥ on the 7♠, click the 6♥, then click the 7♠. If you change your mind, click the 6♥ again."),
                    Item(Plain, "Drag.", "Press the button on the card and hold it down. Move the mouse to the new place, then release the button."),
                    Item(Plain, "Double-click.", "Click twice quickly on the last card of a column, or on the waste. The card goes up to its foundation, if it can."),
                    Text("To move several cards, click or drag the first one of the group: the ones on top of it follow."),
                    Text("To turn over cards, click the stock. When it is empty, click the same place to turn the waste back over."),
                    Text("Some cards go up to the foundations by themselves, such as the Aces and the 2s. This is Safe auto-play. You can turn it off in Settings."),
                ],
            },
            Page {
                title: "Going back: Undo, Restart",
                blocks: &[
                    Text("You cannot break anything: every move can be taken back. These buttons are under the cards."),
                    Buttons(&["↶ Undo", "↷ Redo", "↺ Restart"]),
                    Item(Plain, "Undo", "takes back your last move. Click again to take back the one before, as far as the start of the deal."),
                    Item(Plain, "Redo", "plays again the move you just took back. It works until you play something else."),
                    Example("You put the 6♥ on the 7♠, then see that the 7♣ was a better place. Click Undo: the 6♥ goes back. Now move it to the 7♣."),
                    Item(Plain, "Restart", "puts the same deal back to its beginning. The program asks you first, because this cannot be undone: your moves and your playing time are lost."),
                    Text("With the keyboard: hold down the Ctrl key and press Z to undo, or Y to redo."),
                ],
            },
            Page {
                title: "Starting a new deal",
                blocks: &[
                    Text("Click New deal, or press the N key. A box opens with three choices at the top. Make your choice, then click Play this deal."),
                    Item(Plain, "By level.", "Click a level, from 1 (Beginner) to 5 (Expert)."),
                    Item(Plain, "Numbered.", "Type a number from 1 to 1,000,000. The same number and the same draw mode always give the same cards."),
                    Item(Plain, "Random.", "The program picks any deal, at any level."),
                    Text("In all three, Draw mode sets how many cards the stock turns over: Draw 1 or Draw 3."),
                    Example("For an easy game: click New deal, By level, 1, Draw 1, then Play this deal."),
                    Text("The program always checks that a deal can be won before giving it to you. With Numbered and Random this can take a little while. If it finds no way to win, it tells you and you can try another number."),
                    Item(Bad, "Careful:", "if you already made a move in your current deal, starting another one counts as a loss in your statistics."),
                ],
            },
            Page {
                title: "Help: Valid moves",
                blocks: &[
                    Text("This panel, on the right, tells how many card moves are possible now. Click the panel to see them on the board. Click it again to hide them."),
                    Block::Picture(Picture::ValidMoves),
                    Example("Here the panel says 3. Arrow 2 shows that the 6♥ can go on the 7♣. The panel lists the same moves with the same numbers."),
                    Text("In that list, column 1 is the first one on the left and column 7 the last one on the right."),
                    Text("The panel shows what is allowed, not what is best. It does not count turning over the stock, or bringing a card back from a foundation."),
                    Text("The arrows go away when you play. To play without this help, click the On/Off switch in the corner of the panel. Your choice is kept."),
                ],
            },
            Page {
                title: "Help: Deal status",
                blocks: &[
                    Text("This panel, on the right, tells whether you can still win from where you are now. It never tells you which move to play."),
                    Item(Good, "Winnable:", "there is still at least one way to win. Keep going."),
                    Item(Bad, "Blocked:", "it is certain that you cannot win any more from here. Use Undo to go back, or Restart."),
                    Item(Doubt, "Uncertain:", "the program found no way to win, but there may still be one."),
                    Item(Plain, "Checking…", "the program is still looking. You can keep playing."),
                    Example("You make a move, and Winnable becomes Blocked. That move closed the last way to win. Click Undo until you see Winnable again, then try something else."),
                    Text("To play without this help, click the On/Off switch in the corner of the panel. Your choice is kept."),
                ],
            },
            Page {
                title: "Closing and coming back",
                blocks: &[
                    Text("You can close the window at any time, with the X in its top right corner. There is nothing to save: the program does it for you after each move."),
                    Example("You stop in the middle of a deal and turn off the computer. The next day, you open the program: your cards are where you left them, you can still use Undo, and the clock continues from where it was."),
                    Text("If your last deal was won, a new one is ready when you open the program."),
                    Text("The program keeps a reserve of deals ready to play. A deal leaves the reserve only when you win it. If you lose it or leave it, it may be given to you again another day."),
                    Text("To play again a deal you have won, note its number, then use New deal, Numbered, with the same draw mode."),
                ],
            },
            Page {
                title: "Settings and Statistics",
                blocks: &[
                    Text("These two buttons are in the top bar."),
                    Item(Plain, "Statistics", "shows how many games you played and won, your average time for a win, your results for each level, and your latest games."),
                    Item(Plain, "Settings", "lets you change how the program looks and plays:"),
                    Number(1, "Light felt or Dark felt: the colors of the program."),
                    Number(2, "Safe auto-play: lets cards that you no longer need go up by themselves."),
                    Number(3, "Card lift and drag preview: shows the card moving with the mouse."),
                    Number(4, "Background music: a quiet tune that plays while you play. Click the On/Off switch to stop it or to hear it again. Five tunes are listed below the switch: click a name to hear that one. After a click, wait a few seconds for the music to start. Your choices are kept."),
                    Number(5, "Default game: the draw mode and the level suggested for your next deals."),
                    Item(Plain, "Reset preferences", "puts these choices back as they were at first, and turns the music and both help panels back on. Your results are kept."),
                    Item(Bad, "Reset all progress", "erases your statistics, the list of deals you have won and your current deal, for good. The program asks you first."),
                    Text("To close any box, click its X, click outside it, or press the Esc key. The clock keeps running while a box is open, this one included."),
                ],
            },
        ],
    },
];

/// The page being read. It is kept while the program runs, so that closing the
/// tutorial to try something does not lose the place.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Place {
    part: usize,
    page: usize,
}

impl Place {
    fn next(self) -> Option<Place> {
        if self.page + 1 < PARTS[self.part].pages.len() {
            Some(Place { page: self.page + 1, ..self })
        } else if self.part + 1 < PARTS.len() {
            Some(Place { part: self.part + 1, page: 0 })
        } else {
            None
        }
    }

    fn back(self) -> Option<Place> {
        if self.page > 0 {
            Some(Place { page: self.page - 1, ..self })
        } else if self.part > 0 {
            let part = self.part - 1;
            Some(Place { part, page: PARTS[part].pages.len() - 1 })
        } else {
            None
        }
    }
}

impl KlondikeApp {
    pub(super) fn modal_tutorial(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut close = false;
        let place = &mut self.tutorial;
        let response = egui::Modal::new(Id::new("modal_tutorial"))
            .backdrop_color(p.overlay)
            .frame(Self::modal_frame(p))
            .show(ctx, |ui| {
                ui.set_width(880.0);
                let subtitle = "Read it in order with Next, or click a title. If a page is long, turn the wheel of the mouse.";
                close |= Self::modal_header(ui, "Tutorial", subtitle, p);
                ui.add_space(4.0);
                close |= contents(ui, place, p);
            });
        if close || response.backdrop_response.clicked() {
            self.modal = Modal::None;
        }
    }
}

/// Everything under the header. Returns whether the last button closed it.
fn contents(ui: &mut Ui, place: &mut Place, p: &Palette) -> bool {
    let mut close = false;
    ui.spacing_mut().button_padding = Vec2::new(12.0, 5.0);
    ui.horizontal(|ui| {
        for (index, part) in PARTS.iter().enumerate() {
            if choice(ui, part.title, place.part == index, 15.0, Vec2::new(250.0, 34.0), p) {
                *place = Place { part: index, page: 0 };
            }
        }
    });
    ui.separator();

    // The same height for every page, so that the buttons never move.
    let height = (ui.ctx().screen_rect().height() - 260.0).clamp(300.0, 540.0);
    ui.horizontal_top(|ui| {
        let list = Layout::top_down_justified(Align::LEFT);
        ui.allocate_ui_with_layout(Vec2::new(212.0, height), list, |ui| {
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing.y = 4.0;
            for (index, page) in PARTS[place.part].pages.iter().enumerate() {
                if choice(ui, page.title, place.page == index, 13.0, Vec2::new(0.0, 30.0), p) {
                    place.page = index;
                }
            }
        });
        ui.add_space(6.0);
        ui.vertical(|ui| {
            // A bar that is always visible when there is more to read.
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                foreground_color: true,
                ..egui::style::ScrollStyle::solid()
            };
            ScrollArea::vertical()
                .id_salt(("tutorial", place.part, place.page))
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 8.0);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    let page = &PARTS[place.part].pages[place.page];
                    ui.label(theme::heading(page.title, 21.0, p.ink));
                    for block in page.blocks {
                        paint_block(ui, block, p);
                    }
                });
        });
    });

    ui.add_space(4.0);
    // As tall as the buttons, so that the page number lines up with them.
    ui.spacing_mut().interact_size.y = 34.0;
    ui.horizontal(|ui| {
        let pages = PARTS[place.part].pages.len();
        ui.label(theme::body(format!("Page {} of {}", place.page + 1, pages), 13.0, p.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (back, next) = (place.back(), place.next());
            let label = match next {
                Some(next) if next.part != place.part => "Go to part 2",
                Some(_) => "Next",
                None => "Close",
            };
            if button(ui, label, true, p, 34.0).clicked() {
                match next {
                    Some(next) => *place = next,
                    None => close = true,
                }
            }
            if let Some(back) = back {
                if button(ui, "Previous", false, p, 34.0).clicked() {
                    *place = back;
                }
            }
        });
    });
    close
}

/// A tab or an entry of the page list. Returns whether it was clicked.
fn choice(ui: &mut Ui, text: &str, active: bool, size: f32, min: Vec2, p: &Palette) -> bool {
    let text = RichText::new(text).font(theme::sans(size)).color(p.ink);
    let line = if active { Stroke::new(2.0_f32, p.gold) } else { Stroke::new(1.0_f32, p.line) };
    ui.add(
        egui::Button::new(text)
            .fill(if active { p.paper2 } else { p.paper })
            .stroke(line)
            .corner_radius(8)
            .min_size(min),
    )
    .clicked()
}

const TEXT_SIZE: f32 = 15.5;

fn paint_block(ui: &mut Ui, block: &Block, p: &Palette) {
    match *block {
        Text(text) => {
            ui.label(theme::body(text, TEXT_SIZE, p.ink));
        }
        Item(tone, title, text) => {
            let color = match tone {
                Plain => p.ink,
                Good => p.green,
                Bad => p.red,
                Doubt => p.amber,
            };
            ui.label(titled(title, color, text, p));
        }
        Number(number, text) => {
            ui.horizontal_top(|ui| {
                let (spot, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                badge(ui.painter(), spot.center(), number);
                ui.vertical(|ui| ui.label(theme::body(text, TEXT_SIZE, p.ink)));
            });
        }
        Example(text) => {
            Frame::new()
                .fill(p.amber_soft)
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(titled("Example.", p.amber, text, p));
                });
        }
        Buttons(labels) => {
            ui.horizontal(|ui| {
                for label in labels {
                    let text = RichText::new(*label).font(theme::sans(13.0)).color(p.ink);
                    ui.add(
                        egui::Button::new(text)
                            .sense(Sense::hover())
                            .fill(p.paper2)
                            .stroke(Stroke::new(1.0_f32, p.line_strong))
                            .corner_radius(theme::RADIUS_XS)
                            .min_size(Vec2::new(0.0, 29.0)),
                    );
                }
            });
        }
        Block::Picture(picture) => {
            let size = Vec2::new(ui.available_width(), picture.height());
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            picture.paint(&ui.painter_at(rect), rect, p);
        }
    }
}

/// A title in the heading font, followed by normal text on the same line.
fn titled(title: &str, color: Color32, text: &str, p: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(title, 0.0, TextFormat::simple(theme::serif(TEXT_SIZE + 1.5), color));
    job.append(text, 6.0, TextFormat::simple(theme::sans(TEXT_SIZE), p.ink));
    job
}

/// Dark on gold in both themes, like the numbers of the valid moves.
fn badge(painter: &egui::Painter, center: Pos2, number: u8) {
    let dark = Color32::from_rgb(0x1c, 0x24, 0x1f);
    let gold = theme::palette(true).gold;
    painter.circle(center, 10.5, gold, Stroke::new(1.5_f32, dark));
    painter.text(center, Align2::CENTER_CENTER, number.to_string(), theme::sans(13.0), dark);
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

const CARD: Vec2 = Vec2::new(62.0, 88.0);
/// How much of a covered card stays visible in a picture.
const STRIP: f32 = 24.0;
const LIGHT: Color32 = Color32::from_rgb(0xf3, 0xec, 0xdd);

/// The card moved, the card it lands on, and whether the rules allow it.
const STACKING: [(Card, Card, bool, &str); 3] = [
    (card(6, HEARTS), card(7, SPADES), true, "Yes"),
    (card(6, HEARTS), card(7, DIAMONDS), false, "No: same color"),
    (card(5, HEARTS), card(7, SPADES), false, "No: not one lower"),
];
const RUN: [Card; 3] = [card(8, SPADES), card(7, DIAMONDS), card(6, CLUBS)];
const RUN_TARGET: Card = card(9, HEARTS);

/// The opening position of a real deal, after one click on the stock.
fn sample_board() -> Option<State> {
    let state = Deal::numbered(2024, DRAW_ONE).ok()?.initial_state().ok()?;
    apply(&state, &Move::Draw)
}

/// Three valid moves: 5♦ to its foundation, 6♥ on 7♣ and 7♣ on 8♦.
fn sample_moves() -> State {
    let mut state = State::new_empty(DRAW_ONE);
    let columns: [&[Card]; 7] = [
        &[card(9, HEARTS), card(6, HEARTS)],
        &[card(7, CLUBS)],
        &[card(3, CLUBS), card(8, DIAMONDS)],
        &[card(12, SPADES)],
        &[card(12, CLUBS)],
        &[card(2, SPADES), card(10, SPADES)],
        &[card(5, DIAMONDS)],
    ];
    for (index, cards) in columns.iter().enumerate() {
        state.columns[index] = cards.to_vec();
        state.face_up[index] = 1;
    }
    state.foundations[DIAMONDS as usize] = 4;
    state.stock = vec![card(4, HEARTS), card(11, CLUBS)];
    state
}

impl Picture {
    fn height(self) -> f32 {
        match self {
            Picture::Order => 112.0,
            Picture::Board => 300.0,
            Picture::Stacking => 160.0,
            Picture::Run => 204.0,
            Picture::HiddenAndEmpty => 176.0,
            Picture::Stock => 128.0,
            Picture::Foundations => 220.0,
            Picture::Window => 200.0,
            Picture::Selected => 118.0,
            Picture::ValidMoves => 290.0,
        }
    }

    fn paint(self, painter: &egui::Painter, rect: Rect, p: &Palette) {
        if !matches!(self, Picture::Board | Picture::ValidMoves | Picture::Window) {
            painter.rect(
                rect,
                CornerRadius::same(10),
                p.board,
                Stroke::new(1.0_f32, p.board_line),
                StrokeKind::Inside,
            );
        }
        let (mid, top) = (rect.center().x, rect.top() + 12.0);
        match self {
            Picture::Order => {
                let left = rect.left() + 14.0;
                let step = (rect.width() - 28.0 - CARD.x) / 12.0;
                for rank in 1..=13u8 {
                    let at = Pos2::new(left + step * (rank - 1) as f32, top);
                    face(painter, at, card(rank, HEARTS), p, false);
                }
            }
            Picture::Board => {
                let Some(state) = sample_board() else {
                    return;
                };
                let layout = small_board(painter, rect, &state, p);
                badge(painter, layout.stock.center(), 1);
                // Beside the cards, to leave their value readable.
                badge(painter, layout.waste.right_center() + Vec2::new(16.0, 0.0), 2);
                badge(painter, layout.foundations[0].left_center() - Vec2::new(14.0, 0.0), 3);
                badge(painter, layout.columns[0].empty.left_center() - Vec2::new(16.0, 0.0), 4);
            }
            Picture::Stacking => {
                let step = rect.width() / STACKING.len() as f32;
                for (index, &(moved, on, _, text)) in STACKING.iter().enumerate() {
                    let x = rect.left() + step * (index as f32 + 0.5);
                    column(painter, x - CARD.x / 2.0, top, 0, &[on, moved], p);
                    caption(painter, Pos2::new(x, rect.bottom() - 10.0), text);
                }
            }
            Picture::Run => {
                let at = |x: f32| mid + x - CARD.x / 2.0;
                let from = column(painter, at(-230.0), top, 1, &RUN, p);
                let to = column(painter, at(-120.0), top, 0, &[RUN_TARGET], p);
                let start = Pos2::new(from.right() - 14.0, from.top() + STRIP + 12.0);
                paint_arrow(painter, start, to.center(), p);
                let after = [RUN_TARGET, RUN[0], RUN[1], RUN[2]];
                column(painter, at(120.0), top, 1, &[], p);
                column(painter, at(230.0), top, 0, &after, p);
                caption(painter, Pos2::new(mid - 175.0, rect.bottom() - 10.0), "Before");
                caption(painter, Pos2::new(mid + 175.0, rect.bottom() - 10.0), "After");
            }
            Picture::HiddenAndEmpty => {
                let left = |x: f32| rect.left() + 24.0 + x;
                let from = column(painter, left(0.0), top, 1, &[card(5, DIAMONDS)], p);
                let to = column(painter, left(82.0), top, 0, &[card(6, SPADES)], p);
                let start = Pos2::new(from.center().x, from.bottom() - CARD.y * 0.3);
                paint_arrow(painter, start, to.center() + Vec2::new(0.0, 14.0), p);
                column(painter, left(190.0), top, 0, &[card(11, CLUBS)], p);
                column(painter, left(272.0), top, 0, &[card(6, SPADES), card(5, DIAMONDS)], p);
                caption(painter, Pos2::new(left(72.0), rect.bottom() - 10.0), "Before");
                caption(painter, Pos2::new(left(262.0), rect.bottom() - 10.0), "After");

                let right = rect.right() - 24.0 - CARD.x;
                let king = column(painter, right - 100.0, top, 1, &[card(13, HEARTS)], p);
                let empty = Rect::from_min_size(Pos2::new(right, top), CARD);
                paint_empty_slot(painter, empty, p, None);
                let start = Pos2::new(king.center().x, king.bottom() - CARD.y * 0.3);
                paint_arrow(painter, start, empty.center() + Vec2::new(0.0, 14.0), p);
                caption(painter, Pos2::new(right - 19.0, rect.bottom() - 10.0), "A King only");
            }
            Picture::Stock => {
                let y = rect.top() + 10.0;
                let stock = Rect::from_min_size(Pos2::new(mid - 120.0, y), CARD);
                paint_card_back(painter, stock, p, false);
                let waste = face(painter, Pos2::new(mid + 58.0, y), card(9, DIAMONDS), p, false);
                let gap = Vec2::new(12.0, 0.0);
                paint_arrow(painter, stock.right_center() + gap, waste.left_center() - gap, p);
                caption(painter, Pos2::new(stock.center().x, rect.bottom() - 7.0), "Stock");
                caption(painter, Pos2::new(waste.center().x, rect.bottom() - 7.0), "Waste");
            }
            Picture::Foundations => {
                let y = rect.top() + 10.0;
                let slot = |index: f32| Pos2::new(mid - 60.0 + index * (CARD.x + 8.0), y);
                face(painter, slot(0.0), card(4, CLUBS), p, false);
                let empty = Rect::from_min_size(slot(1.0), CARD);
                paint_empty_slot(painter, empty, p, Some("♦"));
                let hearts = face(painter, slot(2.0), card(2, HEARTS), p, false);
                face(painter, slot(3.0), card(1, SPADES), p, false);
                let below = slot(2.0) + Vec2::new(0.0, CARD.y + 24.0);
                let next = face(painter, below, card(3, HEARTS), p, false);
                let start = next.center_top() + Vec2::new(0.0, 18.0);
                paint_arrow(painter, start, hearts.center() + Vec2::new(0.0, 14.0), p);
                let beside = |rect: Rect| rect.left_center() - Vec2::new(16.0, 0.0);
                for (at, text) in [
                    (Pos2::new(slot(0.0).x - 16.0, hearts.center().y), "The four foundations"),
                    (beside(next), "The last card of a column"),
                ] {
                    painter.text(at, Align2::RIGHT_CENTER, text, theme::sans(13.0), LIGHT);
                }
            }
            Picture::Window => paint_window(painter, rect, p),
            Picture::Selected => {
                face(painter, Pos2::new(mid - 90.0, top + 2.0), card(6, HEARTS), p, true);
                face(painter, Pos2::new(mid + 28.0, top + 2.0), card(7, SPADES), p, false);
            }
            Picture::ValidMoves => {
                let state = sample_moves();
                let layout = small_board(painter, rect, &state, p);
                paint_moves(painter, &layout, &state, p);
            }
        }
    }
}

/// The real board, painted small in the middle of `rect`.
fn small_board(painter: &egui::Painter, rect: Rect, state: &State, p: &Palette) -> BoardLayout {
    let area = Rect::from_center_size(rect.center(), Vec2::new(rect.width().min(470.0), rect.height()));
    let layout = BoardLayout::compute(area, state, true);
    paint_board(painter, area, &layout, Some(state), None, p, true, None, None);
    layout
}

fn face(painter: &egui::Painter, at: Pos2, card: Card, p: &Palette, outline: bool) -> Rect {
    let rect = Rect::from_min_size(at, CARD);
    paint_card_face(painter, rect, CARD.y, card, p, outline);
    rect
}

/// A column with `hidden` face-down cards under the face-up ones. Returns the
/// space it takes.
fn column(painter: &egui::Painter, x: f32, top: f32, hidden: usize, cards: &[Card], p: &Palette) -> Rect {
    let total = hidden + cards.len();
    let mut area = Rect::from_min_size(Pos2::new(x, top), CARD);
    for index in 0..total {
        let rect = Rect::from_min_size(Pos2::new(x, top + STRIP * index as f32), CARD);
        area = area.union(rect);
        if index < hidden {
            paint_card_back(painter, rect, p, false);
        } else {
            let strip = if index + 1 == total { CARD.y } else { STRIP };
            paint_card_face(painter, rect, strip, cards[index - hidden], p, false);
        }
    }
    area
}

fn caption(painter: &egui::Painter, bottom: Pos2, text: &str) {
    painter.text(bottom, Align2::CENTER_BOTTOM, text, theme::sans(13.0), LIGHT);
}

/// A simplified plan of the window.
fn paint_window(painter: &egui::Painter, rect: Rect, p: &Palette) {
    let area = Rect::from_center_size(rect.center(), Vec2::new(rect.width().min(480.0), rect.height()));
    painter.rect_filled(area, CornerRadius::same(10), p.felt2);
    let zone = |x0: f32, y0: f32, x1: f32, y1: f32, fill: Color32| {
        let zone = Rect::from_min_max(
            area.min + Vec2::new(x0, y0) * area.size(),
            area.min + Vec2::new(x1, y1) * area.size(),
        );
        let line = Stroke::new(1.0_f32, p.board_line);
        painter.rect(zone, CornerRadius::same(5), fill, line, StrokeKind::Inside);
        zone
    };
    let label = |zone: Rect, number: u8, text: &str, color: Color32| {
        let at = Pos2::new(zone.left() + 18.0, zone.center().y);
        badge(painter, at, number);
        let at = at + Vec2::new(18.0, 0.0);
        painter.text(at, Align2::LEFT_CENTER, text, theme::sans(13.0), color);
    };
    label(zone(0.02, 0.03, 0.98, 0.17, p.felt1), 1, "Top bar", LIGHT);
    label(zone(0.02, 0.2, 0.68, 0.64, p.board), 2, "Board", LIGHT);
    label(zone(0.02, 0.64, 0.68, 0.8, p.board), 3, "Moves, time and buttons", LIGHT);
    label(zone(0.02, 0.84, 0.68, 0.97, p.paper), 5, "Controls", p.ink);
    zone(0.7, 0.2, 0.98, 0.42, p.paper);
    label(zone(0.7, 0.45, 0.98, 0.69, p.paper), 4, "Panels", p.ink);
    zone(0.7, 0.72, 0.98, 0.97, p.paper);
}

#[cfg(test)]
mod tests {
    use super::super::card_moves;
    use super::*;
    use solvable_klondike::cards::can_stack;

    #[test]
    fn the_buttons_go_through_every_page_and_back() {
        let total: usize = PARTS.iter().map(|part| part.pages.len()).sum();
        let mut seen = vec![Place::default()];
        while let Some(next) = seen[seen.len() - 1].next() {
            assert_eq!(next.back(), seen.last().copied());
            seen.push(next);
        }
        assert_eq!(seen.len(), total);
        assert_eq!(seen[0].back(), None);
    }

    #[test]
    fn the_examples_follow_the_rules() {
        for (moved, on, allowed, _) in STACKING {
            assert_eq!(can_stack(moved, on), allowed);
        }
        assert!(can_stack(RUN[0], RUN_TARGET));
        assert!(can_stack(RUN[1], RUN[0]) && can_stack(RUN[2], RUN[1]));
        assert!(can_stack(card(5, DIAMONDS), card(6, SPADES)));
        assert!(sample_board().is_some());
        // The page says that the panel counts 3, and what arrow 2 shows.
        let moves = card_moves(&sample_moves());
        assert_eq!(moves.len(), 3);
        assert_eq!(moves[1], Move::ColumnToColumn { src: 0, count: 1, dest: 1 });
    }

    #[test]
    fn every_page_can_be_painted_in_both_themes() {
        for dark in [false, true] {
            let p = theme::palette(dark);
            let ctx = egui::Context::default();
            theme::apply_fonts(&ctx);
            let mut place = Some(Place::default());
            while let Some(current) = place {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 580.0))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut shown = current;
                        assert!(!contents(ui, &mut shown, &p));
                    });
                });
                place = current.next();
            }
        }
    }
}
