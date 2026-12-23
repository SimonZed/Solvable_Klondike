//! Developer benchmark: solve a range of deals and report success/time.

use solvable_klondike::deals::Deal;
use solvable_klondike::moves::replay;
use solvable_klondike::solver::{solve, SolveConfig};
use solvable_klondike::state::normalize_draw;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let draw = normalize_draw(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1));
    let start: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(50);
    let nodes: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(250_000);
    let ms: u128 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(5_000);
    let config = SolveConfig {
        max_nodes: nodes,
        max_ms: ms,
    };

    let overall = Instant::now();
    let mut solved = 0;
    let mut total_ms = 0u128;
    let mut max_ms = 0u128;
    let mut worst = 0u64;
    for number in start..start + count {
        let state = Deal::numbered(number, draw).unwrap().initial_state().unwrap();
        let t = Instant::now();
        let result = solve(&state, config);
        let elapsed = t.elapsed().as_millis();
        total_ms += elapsed;
        if elapsed > max_ms {
            max_ms = elapsed;
            worst = number;
        }
        let ok = result
            .solution
            .as_ref()
            .map(|moves| replay(&state, moves).is_ok())
            .unwrap_or(false);
        if ok {
            solved += 1;
        } else {
            println!(
                "FAIL #{} nodes={} expanded={} ms={} exhausted={} timeout={}",
                number,
                state.total_cards(),
                result.expanded,
                result.elapsed_ms,
                result.exhausted,
                result.timed_out
            );
        }
        if number % 10 == 0 {
            println!(
                "  #{} solved={}/{} avg={}ms",
                number,
                solved,
                number - start + 1,
                total_ms / (number - start + 1) as u128
            );
        }
    }
    println!(
        "draw={} range={}..{} solved={}/{} avg={}ms max={}ms (#{}) total={}ms",
        draw,
        start,
        start + count - 1,
        solved,
        count,
        total_ms / count as u128,
        max_ms,
        worst,
        overall.elapsed().as_millis()
    );
}
