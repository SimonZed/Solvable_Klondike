//! Persistent player profile: settings and statistics.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::pool::{now_ms, profile_path};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub dark: bool,
    #[serde(default = "yes")]
    pub safe_autoplay: bool,
    #[serde(default = "yes")]
    pub animations: bool,
    #[serde(default = "one")]
    pub draw: u8,
    #[serde(default = "one")]
    pub level: u8,
}

fn yes() -> bool {
    true
}
fn one() -> u8 {
    1
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: false,
            safe_autoplay: true,
            animations: true,
            draw: 1,
            level: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameRecord {
    pub won: bool,
    pub level: u8,
    pub seconds: u64,
    pub label: String,
    pub at_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub games: u32,
    #[serde(default)]
    pub wins: u32,
    #[serde(default)]
    pub total_seconds: u64,
    #[serde(default)]
    pub wins_by_level: [u32; 5],
    #[serde(default)]
    pub games_by_level: [u32; 5],
    #[serde(default)]
    pub recent: Vec<GameRecord>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            games: 0,
            wins: 0,
            total_seconds: 0,
            wins_by_level: [0; 5],
            games_by_level: [0; 5],
            recent: Vec::new(),
        }
    }
}

impl Profile {
    pub fn load() -> Self {
        let Ok(text) = fs::read_to_string(profile_path()) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            // Keep the unreadable file: the next save would overwrite it.
            let _ = fs::copy(profile_path(), profile_backup_path());
            Self::default()
        })
    }

    pub fn save(&self) {
        let path = profile_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, text).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn win_rate(&self) -> f32 {
        if self.games == 0 {
            0.0
        } else {
            self.wins as f32 / self.games as f32
        }
    }

    pub fn average_time(&self) -> u64 {
        if self.wins == 0 {
            0
        } else {
            self.total_seconds / self.wins as u64
        }
    }

    pub fn record(&mut self, won: bool, level: u8, seconds: u64, label: String) {
        self.games += 1;
        let level_index = (level.clamp(1, 5) - 1) as usize;
        self.games_by_level[level_index] += 1;
        if won {
            self.wins += 1;
            self.wins_by_level[level_index] += 1;
            self.total_seconds += seconds;
        }
        self.recent.push(GameRecord {
            won,
            level,
            seconds,
            label,
            at_ms: now_ms(),
        });
        if self.recent.len() > 30 {
            let drop = self.recent.len() - 30;
            self.recent.drain(0..drop);
        }
        self.save();
    }
}

pub fn profile_backup_path() -> PathBuf {
    profile_path().with_extension("json.bak")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_rate_is_safe_without_games() {
        let profile = Profile::default();
        assert_eq!(profile.win_rate(), 0.0);
        assert_eq!(profile.average_time(), 0);
    }
}
