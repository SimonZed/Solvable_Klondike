//! Persistent player profile: settings and statistics.
//!
//! Settings are the player's preferences: theme, auto-play, card animations,
//! background music, default draw mode and default level. Statistics are the game and win
//! counts, in total and per level, the total time of the won games and the 30
//! most recent games. `reset_statistics` clears the statistics and keeps the
//! settings; `reset_settings` does the opposite. Settings and statistics are saved together in `profile.json`; an unreadable file is
//! copied to `profile.json.bak` before defaults replace it.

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
    /// Show the number of valid moves beside the board.
    #[serde(default = "yes")]
    pub valid_moves: bool,
    /// Say beside the board whether the deal can still be won.
    #[serde(default = "yes")]
    pub deal_status: bool,
    /// Play the background music.
    #[serde(default = "yes")]
    pub music: bool,
    /// The piece to play, from 1.
    #[serde(default = "one")]
    pub tune: u8,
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
            valid_moves: true,
            deal_status: true,
            music: true,
            tune: 1,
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

    /// Clear every statistic and recent game, and keep the settings. Does not
    /// write to the disk.
    pub fn reset_statistics(&mut self) {
        *self = Self {
            settings: self.settings.clone(),
            ..Self::default()
        };
    }

    /// Put every setting back to its default, and keep the statistics. Does not
    /// write to the disk.
    pub fn reset_settings(&mut self) {
        self.settings = Settings::default();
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

    #[test]
    fn the_panel_and_music_choices_are_kept_and_start_on() {
        // A profile saved before the switches existed.
        let old: Settings = serde_json::from_str(r#"{"dark":true,"draw":3}"#).unwrap();
        assert!(old.valid_moves && old.deal_status && old.music);
        assert_eq!(old.tune, 1);
        let off = Settings { valid_moves: false, deal_status: false, music: false, tune: 3, ..old };
        let text = serde_json::to_string(&off).unwrap();
        let kept: Settings = serde_json::from_str(&text).unwrap();
        assert!(!kept.valid_moves && !kept.deal_status && !kept.music);
        assert_eq!(kept.tune, 3);
    }

    fn used_profile() -> Profile {
        Profile {
            settings: Settings {
                dark: true,
                safe_autoplay: false,
                animations: false,
                valid_moves: false,
                deal_status: false,
                music: false,
                tune: 5,
                draw: 3,
                level: 4,
            },
            games: 7,
            wins: 3,
            total_seconds: 600,
            wins_by_level: [1, 0, 2, 0, 0],
            games_by_level: [2, 1, 4, 0, 0],
            recent: vec![GameRecord {
                won: true,
                level: 3,
                seconds: 200,
                label: "Solvable deal #1".into(),
                at_ms: 1,
            }],
        }
    }

    #[test]
    fn resetting_settings_restores_defaults_and_keeps_statistics() {
        let mut profile = used_profile();
        profile.reset_settings();

        let settings = &profile.settings;
        assert!(!settings.dark && settings.safe_autoplay && settings.animations);
        assert!(settings.valid_moves && settings.deal_status && settings.music);
        assert_eq!(settings.tune, 1);
        assert_eq!((settings.draw, settings.level), (1, 1));
        assert_eq!((profile.games, profile.wins, profile.total_seconds), (7, 3, 600));
        assert_eq!(profile.wins_by_level, [1, 0, 2, 0, 0]);
        assert_eq!(profile.games_by_level, [2, 1, 4, 0, 0]);
        assert_eq!(profile.recent.len(), 1);
    }

    #[test]
    fn a_reset_clears_statistics_and_keeps_settings() {
        let mut profile = used_profile();
        profile.reset_statistics();

        assert_eq!((profile.games, profile.wins, profile.total_seconds), (0, 0, 0));
        assert_eq!(profile.wins_by_level, [0; 5]);
        assert_eq!(profile.games_by_level, [0; 5]);
        assert!(profile.recent.is_empty());
        let settings = &profile.settings;
        assert!(settings.dark && !settings.safe_autoplay && !settings.animations);
        assert!(!settings.music);
        assert_eq!(settings.tune, 5);
        assert_eq!((settings.draw, settings.level), (3, 4));
    }
}
