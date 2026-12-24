//! Cards, suits and notation.
//!
//! A card is an integer from 0 to 51: `code = (rank - 1) * 4 + suit`,
//! with ranks 1 (Ace) to 13 (King) and suits 0=clubs, 1=diamonds, 2=hearts,
//! 3=spades.

pub type Card = u8;

pub const CLUBS: u8 = 0;
pub const DIAMONDS: u8 = 1;
pub const HEARTS: u8 = 2;
pub const SPADES: u8 = 3;

pub const ACE: u8 = 1;
pub const KING: u8 = 13;

pub const SUITS: [u8; 4] = [CLUBS, DIAMONDS, HEARTS, SPADES];
pub const SUIT_LETTERS: [char; 4] = ['C', 'D', 'H', 'S'];
pub const SUIT_SYMBOLS: [&str; 4] = ["♣", "♦", "♥", "♠"];
pub const SUIT_NAMES: [&str; 4] = ["clubs", "diamonds", "hearts", "spades"];
pub const RANKS: [&str; 13] = [
    "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
];

#[inline]
pub const fn card(rank: u8, suit: u8) -> Card {
    (rank - 1) * 4 + suit
}

#[inline]
pub fn rank(c: Card) -> u8 {
    c / 4 + 1
}

#[inline]
pub fn suit(c: Card) -> u8 {
    c % 4
}

#[inline]
pub fn is_red(c: Card) -> bool {
    matches!(suit(c), DIAMONDS | HEARTS)
}

#[inline]
pub fn is_black(c: Card) -> bool {
    !is_red(c)
}

pub fn rank_label(c: Card) -> &'static str {
    RANKS[(rank(c) - 1) as usize]
}

pub fn symbol(c: Card) -> String {
    format!("{}{}", rank_label(c), SUIT_SYMBOLS[suit(c) as usize])
}

/// Long English label: "Ace of hearts", "10 of spades".
pub fn label(c: Card) -> String {
    let rank_name = match rank(c) {
        1 => "Ace".to_string(),
        11 => "Jack".to_string(),
        12 => "Queen".to_string(),
        13 => "King".to_string(),
        n => n.to_string(),
    };
    format!("{} of {}", rank_name, SUIT_NAMES[suit(c) as usize])
}

/// Stable text code, for example "AC", "10H", "KS".
pub fn code(c: Card) -> String {
    let letter = SUIT_LETTERS[suit(c) as usize];
    format!("{}{}", rank_label(c), letter)
}

pub fn parse_code(text: &str) -> Option<Card> {
    let value = text.trim().to_uppercase();
    let (at, _) = value.char_indices().next_back()?;
    let (rank_part, suit_part) = value.split_at(at);
    let rank_value = match rank_part {
        "A" => 1,
        "J" => 11,
        "Q" => 12,
        "K" => 13,
        "10" | "T" => 10,
        other => other.parse::<u8>().ok()?,
    };
    if !(1..=13).contains(&rank_value) {
        return None;
    }
    let suit_value = match suit_part {
        "C" | "♣" => CLUBS,
        "D" | "♦" => DIAMONDS,
        "H" | "♥" => HEARTS,
        "S" | "♠" => SPADES,
        _ => return None,
    };
    Some(card(rank_value, suit_value))
}

pub fn full_deck() -> Vec<Card> {
    (0..52).collect()
}

/// Can this card be placed on that card on the tableau?
#[inline]
pub fn can_stack(moving: Card, on: Card) -> bool {
    rank(moving) + 1 == rank(on) && is_red(moving) != is_red(on)
}

/// The two suits of the opposite colour (used by safe auto-play).
#[inline]
pub fn opposite_suits(s: u8) -> [u8; 2] {
    if is_red(card(1, s)) {
        [CLUBS, SPADES]
    } else {
        [DIAMONDS, HEARTS]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_roundtrip() {
        let c = card(10, HEARTS);
        assert_eq!(rank(c), 10);
        assert_eq!(suit(c), HEARTS);
        assert!(is_red(c));
        assert_eq!(code(c), "10H");
        assert_eq!(parse_code("10h"), Some(c));
        assert_eq!(parse_code("TH"), Some(c));
        assert_eq!(parse_code("10♥"), Some(c));
        assert_eq!(parse_code("♥"), None);
    }

    #[test]
    fn stacking_rules() {
        assert!(can_stack(card(7, DIAMONDS), card(8, CLUBS)));
        assert!(!can_stack(card(7, DIAMONDS), card(8, HEARTS)));
        assert!(!can_stack(card(6, DIAMONDS), card(8, CLUBS)));
    }
}
