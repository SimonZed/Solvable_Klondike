//! Developer benchmark: analyse the positions of clumsy games and report the
//! answers and the time they take.

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use solvable_klondike::deals::{Deal, SplitMix64};
use solvable_klondike::moves::{apply, auto_play, legal_moves, Move};
use solvable_klondike::outlook::{analyse, Outlook, MAX_POSITIONS};
use solvable_klondike::state::normalize_draw;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let draw = normalize_draw(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1));
    let start: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(30);
    let never = AtomicBool::new(false);
    println!("moves  winnable  blocked  uncertain   avg ms   max ms");
    for length in [0, 20, 40, 80, 160] {
        let mut answers = [0usize; 3];
        let (mut total, mut worst) = (0u128, 0u128);
        for number in start..start + count {
            let mut state = Deal::numbered(number, draw).unwrap().initial_state().unwrap();
            let mut random = SplitMix64::new(number);
            for _ in 0..length {
                let moves: Vec<Move> = legal_moves(&state)
                    .into_iter()
                    .filter(|mv| !matches!(mv, Move::FoundationToColumn { .. }))
                    .collect();
                if moves.is_empty() {
                    break;
                }
                let mv = moves[random.next_range(moves.len() as u64) as usize];
                state = auto_play(&apply(&state, &mv).unwrap()).0;
            }
            let clock = Instant::now();
            let outlook = analyse(&state, MAX_POSITIONS, &never).unwrap();
            let elapsed = clock.elapsed().as_millis();
            total += elapsed;
            worst = worst.max(elapsed);
            answers[match outlook {
                Outlook::Winnable => 0,
                Outlook::Blocked => 1,
                Outlook::Uncertain => 2,
            }] += 1;
        }
        println!(
            "{:>5}  {:>8}  {:>7}  {:>9}  {:>7}  {:>7}",
            length, answers[0], answers[1], answers[2], total / count as u128, worst
        );
    }
}
