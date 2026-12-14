# Klondike Coach

A local Klondike solitaire training program, rebuilt from the FreeCell Coach
idea for the seven-column game. It is a native desktop application written in
Rust with egui: there is no server, no account and no network call.

## The promise: only verified deals

Every deal is solved by the built-in Klondike solver before it is offered.
The solver returns a complete list of moves, and that list is replayed from the
opening position to a won game. Only a deal whose solution replays to 52 cards
on the foundations can enter the pool or be dealt.

- The pool is generated in the background and stored in your user data folder.
- A numbered, random or imported position is verified on request; if no
  solution is found within the search budget, the deal is refused rather than
  offered.
- A failed search is reported as **uncertain**, not as proof that a deal is
  impossible. The solver reports "proven unsolvable" only when its whole
  reachable search space has been exhausted.

This is deliberately conservative: some solvable deals may be rejected because
the solver did not find their solution in time, but an unverified deal is never
presented as playable.

## Features

- Klondike draw-one and draw-three, unlimited passes through the stock.
- Click-click and drag-and-drop play, double-click to send a card to its
  foundation, safe auto-play for Aces, 2s and cards that cannot block a run.
- Verified pool with five difficulty levels, filled by a background worker.
- Coach panel: a short game plan, position reading, move journal and three
  hint levels (light, medium, full).
- The coach reads the board the way the player does: face-down cards are
  counted but never named, only the top of the waste is read, and the plan
  recommends only moves the rules allow (a 2 waits until its Ace is home).
- Solution walkthrough with previous / next / play controls.
- Unlimited undo and redo, restart and abandon, with a position check that
  reports a winnable position or an uncertain one from the current search
  budget.
- Nine progressive lessons with quizzes, unlocked one at a time.
- Dashboard: games, win rate, average time, per-level record, common slips,
  suggested level and recent games.
- Light felt and dark felt themes, adjustable auto-play and no-net mode.
- Position export/import through the clipboard, using this application's own
  position format. Numbered deals are reproducible with this application's
  generator (they are not Microsoft Klondike deal numbers).

## Build and run

Requirements: a recent Rust toolchain (2021 edition).

```powershell
cargo run --release
```

Or build the executable:

```powershell
cargo build --release
.\target\release\klondike-coach.exe
```

The first launch already contains a small starter pack of verified deals, so
you can play immediately. The background verifier then extends the pool.

## Data

Everything stays on this computer:

- `%APPDATA%\KlondikeCoach\pool.json` — the verified deal pool and its
  solutions;
- `%APPDATA%\KlondikeCoach\profile.json` — settings, statistics and lesson
  progress.

On Linux or macOS the same files live under
`~/.local/share/klondike-coach/`.

## Controls

| Input | Action |
|---|---|
| Click a card / column | Select a run, then click its destination |
| Double-click a top card or the waste | Send it to its foundation |
| Click or drag a foundation card | Bring it back down onto a column |
| Drag a run or the waste card | Drop it on a column or a foundation |
| Click the stock | Draw, or turn the waste back over when the stock is empty |
| `Ctrl+Z` | Undo |
| `Ctrl+Y` / `Ctrl+Shift+Z` | Redo |
| `H` | Medium hint |
| `N` | New deal |
| `Esc` | Close a dialog, stop the walkthrough or deselect |
| `←` / `→` | Previous / next walkthrough move |

## Development

```powershell
cargo test --release
cargo run --release --example bench_solver -- 1 1 50
cargo run --release --example gen_starter
```

`bench_solver` measures the solver on a range of numbered deals.
`gen_starter` regenerates the embedded starter pack; it writes
`src/starter_deals.json`, and every generated solution is replay-checked
before it is kept.

The solver is a depth-first search with move ordering, a transposition table
over canonical positions (column order does not matter) and a few randomized
restarts. Difficulty combines search effort, buried Aces and 2s, and solution
length, with thresholds calibrated separately for draw-one and draw-three.

## Credits and scope

The program is an independent Klondike implementation inspired by the
FreeCell Coach training concept. It does not include the original FreeCell
Coach code, artwork, card files or branding. Cards are drawn by the application
itself, and the interface uses system fonts when available.
