# Solvable Klondike

A local Klondike solitaire game where every deal is solvable. It is a native
desktop application written in Rust with egui: there is no server, no account
and no network call.

## The promise: only solvable deals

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
- Solvable pool with five difficulty levels, filled by a background worker.
- Unlimited undo and redo, restart, with a status line that reports whether the
  position is winnable or has been won.
- Statistics dashboard: games, win rate, average time, per-level record and
  recent games.
- Light felt and dark felt themes, adjustable auto-play.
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
.\target\release\solvable-klondike.exe
```

The first launch already contains a small starter pack of solvable deals, so
you can play immediately. The background solver then extends the pool.

## Data

Everything stays on this computer:

- `%APPDATA%\SolvableKlondike\pool.json` — the solvable deal pool and its
  solutions;
- `%APPDATA%\SolvableKlondike\profile.json` — settings and statistics.

On Linux or macOS the same files live under
`~/.local/share/solvable-klondike/`.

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
| `N` | New deal |
| `Esc` | Close a dialog or deselect |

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

The program is an independent Klondike implementation. Cards are drawn by the
application itself, and the interface uses system fonts when available.
