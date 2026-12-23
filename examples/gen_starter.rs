//! Developer tool: generate the embedded starter pack of verified deals.
//!
//! Run with: cargo run --release --example gen_starter

use solvable_klondike::deals::Deal;
use solvable_klondike::difficulty;
use solvable_klondike::moves::{encode_solution, replay};
use solvable_klondike::pool::PoolItem;
use solvable_klondike::solver::{solve, SolveConfig};
use std::collections::VecDeque;

fn main() {
    let config = SolveConfig {
        max_nodes: 200_000,
        max_ms: 4_000,
    };
    let mut items: Vec<PoolItem> = Vec::new();
    let mut counts = [[0usize; 5]; 2];
    let targets = [[5usize; 5], [4usize; 5]];
    let mut queues: VecDeque<u64> = VecDeque::new();
    for number in 1..=2000u64 {
        queues.push_back(number);
    }

    for (draw_index, targets) in targets.iter().enumerate() {
        let draw = if draw_index == 0 { 1 } else { 3 };
        println!("draw {} targets {:?}", draw, targets);
        let mut attempts = 0;
        let mut numbers = queues.clone();
        while counts[draw_index].iter().sum::<usize>() < targets.iter().sum::<usize>()
            && attempts < 900
        {
            let Some(number) = numbers.pop_front() else {
                break;
            };
            attempts += 1;
            let state = Deal::numbered(number, draw).unwrap().initial_state().unwrap();
            let result = solve(&state, config);
            let Some(moves) = result.solution else {
                continue;
            };
            if replay(&state, &moves).is_err() {
                continue;
            }
            let difficulty = difficulty::score(&state, result.expanded, moves.len());
            let level = difficulty.level as usize;
            if counts[draw_index][level - 1] >= targets[level - 1] {
                continue;
            }
            counts[draw_index][level - 1] += 1;
            println!(
                "  #{} draw {} level {} score {} len {} expanded {}",
                number,
                draw,
                level,
                difficulty.score,
                moves.len(),
                result.expanded
            );
            items.push(PoolItem {
                number,
                draw,
                level: difficulty.level,
                score: difficulty.score,
                expanded: result.expanded.min(u32::MAX as usize) as u32,
                solution_length: moves.len() as u32,
                solution: encode_solution(&moves),
                source: "starter".into(),
            });
            if items.len() % 5 == 0 {
                save(&items);
            }
        }
        println!("draw {} counts {:?} after {} attempts", draw, counts[draw_index], attempts);
    }
    save(&items);
    println!("total items {} -> src/starter_deals.json", items.len());
    println!("counts {:?}", counts);
}

fn save(items: &[PoolItem]) {
    let text = serde_json::to_string_pretty(items).unwrap();
    std::fs::write("src/starter_deals.json", text + "\n").unwrap();
}
