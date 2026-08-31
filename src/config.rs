use crate::drill::Timing;
use crate::session::Mode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Target length for a generated reinforcement drill, in characters. Long
/// enough to be work, short enough that a completion time is a number you are
/// willing to chase again this evening.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Length {
    Short,
    #[default]
    Standard,
    Long,
}

impl Length {
    pub fn chars(self) -> usize {
        match self {
            Length::Short => 240,
            Length::Standard => 460,
            Length::Long => 900,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Length::Short => "Short (~240 characters)",
            Length::Standard => "Standard (~460 characters)",
            Length::Long => "Long (~900 characters)",
        }
    }

    pub const ALL: [Length; 3] = [Length::Short, Length::Standard, Length::Long];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub dark_mode: bool,
    pub zoom: f32,
    /// How runs are timed. Forward by default — see [`Timing`].
    #[serde(default)]
    pub timing: Timing,
    /// Which exercise mode runs start in. Passage copy by default; configs
    /// written before modes existed load unchanged.
    #[serde(default)]
    pub mode: Mode,
    /// Countdown length, in seconds, for when [`Timing::Countdown`] is chosen.
    /// Remembered separately so switching to countdown and back does not lose
    /// the duration you picked.
    #[serde(default = "default_seconds")]
    pub seconds: u64,
    /// Size of generated reinforcement drills.
    #[serde(default)]
    pub length: Length,
    /// Exercise the app was last on, so it opens where you left off.
    #[serde(default)]
    pub last_exercise: Option<String>,
}

fn default_seconds() -> u64 {
    crate::drill::DEFAULT_SECONDS
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dark_mode: true,
            zoom: 1.0,
            timing: Timing::default(),
            mode: Mode::default(),
            seconds: default_seconds(),
            length: Length::default(),
            last_exercise: None,
        }
    }
}

impl Config {
    pub fn dir() -> Option<PathBuf> {
        dirs::config_dir().map(|p| p.join(crate::APP_NAME))
    }

    pub fn path() -> Option<PathBuf> {
        Self::dir().map(|p| p.join("config.json"))
    }

    pub fn load() -> Self {
        let Some(p) = Self::path() else {
            return Self::default();
        };
        std::fs::read_to_string(&p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(dir) = Self::dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        if let Some(p) = Self::path() {
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_config_times_forward() {
        assert_eq!(Config::default().timing, Timing::Forward);
    }

    #[test]
    fn a_config_written_before_forward_timing_existed_still_loads() {
        // The shape shipped by v0.1: no timing, no length, no last_exercise.
        let old = r#"{"dark_mode":true,"zoom":1.0,"seconds":120}"#;
        let c: Config = serde_json::from_str(old).expect("old config must still parse");
        assert_eq!(c.seconds, 120, "the chosen countdown length survives");
        assert_eq!(c.timing, Timing::Forward, "and it gains forward timing");
        assert_eq!(c.mode, Mode::Passage, "and it gains passage mode");
        assert_eq!(c.length, Length::Standard);
        assert!(c.last_exercise.is_none());
    }

    #[test]
    fn generated_lengths_are_ordered_and_usable() {
        let mut prev = 0;
        for l in Length::ALL {
            assert!(l.chars() > prev, "{l:?} is not longer than the one before");
            prev = l.chars();
        }
    }
}
