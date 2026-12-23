//! Developer tool: collect solver features for difficulty calibration.

use solvable_klondike::deals::Deal;
use solvable_klondike::solver::{buried_low_cards, solve, SolveConfig};
use std::io::Write;

fn main() {
    let draw: u8 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let count: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    let out = std::env::args().nth(3).unwrap_or_else(|| "dataset.jsonl".into());
    let config = SolveConfig {
        max_nodes: 200_000,
        max_ms: 4_000,
    };
    let mut file = std::fs::File::create(&out).unwrap();
    let mut solved = 0;
    for number in 1..=count {
        let state = Deal::numbered(number, draw).unwrap().initial_state().unwrap();
        let result = solve(&state, config);
        if let Some(moves) = &result.solution {
            solved += 1;
            let line = format!(
                "{{\"number\":{},\"draw\":{},\"expanded\":{},\"generated\":{},\"ms\":{},\"length\":{},\"buried\":{},\"stock_low\":{}}}\n",
                number,
                draw,
                result.expanded,
                result.generated,
                result.elapsed_ms,
                moves.len(),
                buried_low_cards(&state),
                state.stock.iter().filter(|&&c| solvable_klondike::cards::rank(c) <= 2).count(),
            );
            file.write_all(line.as_bytes()).unwrap();
        }
        if number % 10 == 0 {
            println!("#{} solved={}", number, solved);
        }
    }
    println!("draw={} solved={}/{} -> {}", draw, solved, count, out);
}
