//! The game in progress, kept on the disk between two launches.
//!
//! The whole line of play is stored, not only the current position, so undo and
//! redo still work after a relaunch. Only an unfinished game is ever saved: a
//! won game, or no game at all, removes the file. The file is `game.json`; an
//! unreadable or inconsistent one is copied to `game.json.bak` and ignored.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::deals::Deal;
use crate::pool::data_dir;
use crate::state::State;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedGame {
    /// The deal number, or 0 for a position that is not a numbered deal.
    pub number: u64,
    pub label: String,
    pub source: String,
    pub level: u8,
    pub score: u32,
    pub solution_length: u32,
    /// Every position from the opening one to the last one that can be redone.
    pub positions: Vec<State>,
    /// Index in `positions` of the position on the board.
    pub current: usize,
    /// Playing time so far; the time spent with the application closed is not
    /// part of it.
    pub seconds: u64,
    pub recorded: bool,
    pub touched: bool,
    pub walkthrough_used: bool,
}

impl SavedGame {
    /// Refuse a file that would put an impossible or finished game on the board.
    pub fn validate(&self) -> Result<(), String> {
        let initial = self.positions.first().ok_or("The saved game is empty.")?;
        let current = self
            .positions
            .get(self.current)
            .ok_or("The saved game has no current position.")?;
        if current.is_won() {
            return Err("The saved game is already won.".into());
        }
        for state in &self.positions {
            state.validate()?;
            if state.total_cards() != 52 || state.draw != initial.draw {
                return Err("The saved game has an inconsistent position.".into());
            }
        }
        if self.number > 0
            && Deal::numbered(self.number, initial.draw)?.initial_state()? != *initial
        {
            return Err("The saved game does not match its deal number.".into());
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let saved = serde_json::from_str::<Self>(&text)
            .ok()
            .filter(|saved| saved.validate().is_ok());
        if saved.is_none() {
            // Keep the unusable file: the next save would overwrite it.
            let _ = fs::copy(path, path.with_extension("json.bak"));
        }
        saved
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, text).is_ok() {
                let _ = fs::rename(&tmp, path);
            }
        }
    }
}

pub fn saved_game_path() -> PathBuf {
    data_dir().join("game.json")
}
