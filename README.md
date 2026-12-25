# Solvable Klondike

> **Version 1.0.0** — See the [CHANGELOG](CHANGELOG.md).

A local Klondike solitaire game where every deal is solvable. It is a native
desktop application written in Rust with egui: there is no server, no account
and no network call.

![Solvable Klondike screenshot](docs/screenshot.png)

## Play online

**[Play in your browser](https://simonzed.github.io/Solvable_Klondike_WEB/)** — on
a computer, with nothing to install. The web version has its own
[repository](https://github.com/SimonZed/Solvable_Klondike_WEB).

## Download and play (Windows)

1. Download `SolvableKlondike-v1.0.0-win64.zip` from the
   [latest release](https://github.com/SimonZed/Solvable_Klondike/releases/latest).
2. Extract the whole folder wherever you want.
3. Double-click **`solvable-klondike.exe`**. There is nothing to install.

It needs 64-bit Windows 10 or 11 and a graphics driver with OpenGL support. The
executable is not code-signed, so Windows SmartScreen may show a warning: click
**More info → Run anyway**.

New to Klondike? Open **Tutorial** in the top bar.

To uninstall, delete the folder and, if you wish, `%APPDATA%\SolvableKlondike`,
which holds your games and statistics.

## The promise: only solvable deals

Every deal is solved by the built-in Klondike solver before it is offered.
The solver returns a complete list of moves, and that list is replayed from the
opening position to a won game. Only a deal whose solution replays to 52 cards
on the foundations can enter the pool or be dealt.

- The pool is generated in the background and stored in your user data folder.
- A deal leaves the pool when you win it, and only then. A deal you start, lose,
  abandon or restart stays available. The background solver replaces each won
  deal, and a won deal never returns to the pool, even after a restart of the
  application, unless you reset all progress. You can still replay it by
  entering its number.
- A numbered or random deal is verified on request; if no
  solution is found within the search budget, the deal is refused rather than
  offered.
- A failed search is reported as **uncertain**, not as proof that a deal is
  impossible. The solver reports "proven unsolvable" only when its whole
  reachable search space has been exhausted.

This is deliberately conservative: some solvable deals may be rejected because
the solver did not find their solution in time, but an unverified deal is never
presented as playable.

## Features

- A Tutorial, opened from the top bar, with pictures and examples. Part 1
  explains how to play Klondike, part 2 how to use the program.
- Klondike draw-one and draw-three, unlimited passes through the stock.
- Click-click and drag-and-drop play, double-click to send a card to its
  foundation, safe auto-play for Aces, 2s and cards that cannot block a run.
- Solvable pool with five difficulty levels for each draw mode. A background
  worker fills it to a target per level, then waits and replaces the deals you
  win. The Settings dialog shows how many deals are ready.
- The game in progress is saved as you play. Close the application and it
  resumes at the same place next time, with its undo history and playing time.
  After a win, the next launch starts a new deal.
- Unlimited undo and redo, and restart.
- A Deal status panel that says whether the deal can still be won from the
  position on the board. "Blocked" is always a proof; when the search ends
  without an answer, the panel says "Uncertain".
- Statistics dashboard: games, win rate, average time, per-level record and
  recent games.
- Light felt and dark felt themes, adjustable auto-play.
- Quiet background music: five tunes to choose from in the Settings dialog, with
  an On/Off switch. The choices are kept.
- **Reset all progress** in the Settings dialog, with a confirmation. It
  permanently erases the list of won deals, all statistics and recent games and
  the game in progress, and puts the pool back to its starter deals, which the
  background worker then completes. Your preferences are kept: theme, auto-play,
  card animation, music, default draw mode and level.
- **Reset preferences**, a separate button with its own confirmation. It puts
  those preferences back to their defaults and leaves the won deals, the pool,
  the statistics and the game in progress alone.
- Numbered deals are reproducible with this application's
  generator (they are not Microsoft Klondike deal numbers).

## Build and run

Requirements: a recent Rust toolchain (2021 edition). On Linux, the sound also
needs the ALSA development files (`libasound2-dev` on Debian and Ubuntu).

```powershell
cargo run --release
```

Or build the executable:

```powershell
cargo build --release
.\target\release\solvable-klondike.exe
```

To make the ZIP to distribute, with its SHA-256 checksum, run `.\build.ps1` on
Windows. It runs the tests, builds the executable and writes the package to
`dist\`.

The first launch already contains a small starter pack of solvable deals, so
you can play immediately. The background solver then extends the pool and keeps
it full for as long as the application is open.

## Data

Everything stays on this computer:

- `%APPDATA%\SolvableKlondike\pool.json` — the solvable deal pool, its
  solutions and the list of deals you have won;
- `%APPDATA%\SolvableKlondike\profile.json` — settings and statistics;
- `%APPDATA%\SolvableKlondike\game.json` — the game in progress.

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
| Click the Valid moves panel | Show or hide the possible moves on the board |
| On/Off switch in the Valid moves panel | Turn that help on or off; the choice is kept |
| On/Off switch in the Deal status panel | Show or hide whether the deal can still be won; the choice is kept |
| `Ctrl+Z` | Undo |
| `Ctrl+Y` / `Ctrl+Shift+Z` | Redo |
| `N` | New deal |
| `Esc` | Close a dialog or deselect |

## Development

```powershell
cargo test --release
cargo run --release --example bench_solver -- 1 1 50
cargo run --release --example bench_outlook -- 1 1 30
cargo run --release --example gen_starter
cargo run --release --example export_music -- target
```

`bench_solver` measures the solver on a range of numbered deals.
`bench_outlook` measures the Deal status analysis on the positions of random
games.
`gen_starter` regenerates the embedded starter pack; it writes
`src/starter_deals.json`, and every generated solution is replay-checked
before it is kept.
`export_music` writes each piece of background music to a WAV file.

The solver is a depth-first search with move ordering, a transposition table
over canonical positions (column order does not matter) and a few randomized
restarts. Difficulty combines search effort, buried Aces and 2s, and solution
length, with thresholds calibrated separately for draw-one and draw-three.

## Credits and scope

The program is an independent Klondike implementation. Cards are drawn by the
application itself, and the interface uses system fonts when available. The
five pieces of background music are original, composed by Claude for this game:
their notes are in `src/tunes.rs` and their sound is made in `src/music.rs`, with
no recording or existing tune.

## License

Solvable Klondike is released under the **MIT license**; see the
[LICENSE](LICENSE) file. The licenses of the open-source components contained in
the Windows executable are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
