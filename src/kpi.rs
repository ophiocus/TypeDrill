//! The numbers every exercise reports, however it runs.
//!
//! Each exercise mode measures typing its own way — a passage copy tracks a
//! cursor through fixed text, a word bag reveals one word at a time — but the
//! headline numbers have to mean the same thing everywhere, or a 60 WPM word
//! bag and a 60 WPM passage are two different claims wearing one label.
//!
//! So the split is: a mode implements the *primitives* (what was typed, what
//! was correct, how long it took), and the *derived* numbers — net WPM, gross
//! WPM, accuracy — are provided methods computed here, once, from those
//! primitives under the standard 5-characters-per-word convention. A mode
//! cannot have its own opinion about what a WPM is.

use crate::drill::Phase;
use std::time::Duration;

/// Characters per "word" under the standard WPM convention.
pub const CHARS_PER_WORD: f64 = 5.0;

pub trait Kpis {
    // ── Primitives: every mode measures these itself ─────────────────────
    fn phase(&self) -> Phase;
    /// The whole target was actually finished (not stopped, not expired).
    fn completed(&self) -> bool;
    fn elapsed(&self) -> Duration;
    /// Seconds left in a countdown; `None` under forward timing.
    fn remaining(&self) -> Option<Duration>;
    /// Characters currently standing as typed.
    fn typed_chars(&self) -> usize;
    /// Of those, how many are correct.
    fn correct_chars(&self) -> usize;
    /// Total characters the exercise asks for.
    fn target_chars(&self) -> usize;

    // ── Derived: one definition for every mode ───────────────────────────

    fn wrong_chars(&self) -> usize {
        self.typed_chars().saturating_sub(self.correct_chars())
    }

    /// Minutes elapsed, floored so an instant keystroke does not divide by
    /// zero and report an absurd WPM.
    fn minutes(&self) -> f64 {
        (self.elapsed().as_secs_f64() / 60.0).max(1.0 / 600.0)
    }

    fn gross_wpm(&self) -> f64 {
        (self.typed_chars() as f64 / CHARS_PER_WORD) / self.minutes()
    }

    fn net_wpm(&self) -> f64 {
        ((self.correct_chars() as f64 / CHARS_PER_WORD) / self.minutes()).max(0.0)
    }

    /// Correct characters as a share of everything typed, 0-100. An untouched
    /// run reads 100: no evidence is not evidence of failure.
    fn accuracy(&self) -> f64 {
        if self.typed_chars() == 0 {
            return 100.0;
        }
        (self.correct_chars() as f64 / self.typed_chars() as f64) * 100.0
    }

    /// How far through the exercise, 0.0 to 1.0.
    fn progress(&self) -> f32 {
        if self.target_chars() == 0 {
            return 1.0;
        }
        (self.typed_chars() as f32 / self.target_chars() as f32).clamp(0.0, 1.0)
    }

    fn remaining_chars(&self) -> usize {
        self.target_chars().saturating_sub(self.typed_chars())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed-value mode: only the primitives, so every number checked here
    /// comes from the trait's provided methods.
    struct Fixture {
        typed: usize,
        correct: usize,
        target: usize,
        secs: f64,
    }

    impl Kpis for Fixture {
        fn phase(&self) -> Phase {
            Phase::Running
        }
        fn completed(&self) -> bool {
            false
        }
        fn elapsed(&self) -> Duration {
            Duration::from_secs_f64(self.secs)
        }
        fn remaining(&self) -> Option<Duration> {
            None
        }
        fn typed_chars(&self) -> usize {
            self.typed
        }
        fn correct_chars(&self) -> usize {
            self.correct
        }
        fn target_chars(&self) -> usize {
            self.target
        }
    }

    #[test]
    fn derived_numbers_follow_the_standard_convention() {
        // 300 chars in 60s = 60 gross WPM; 250 correct = 50 net.
        let f = Fixture {
            typed: 300,
            correct: 250,
            target: 600,
            secs: 60.0,
        };
        assert!((f.gross_wpm() - 60.0).abs() < 1e-9);
        assert!((f.net_wpm() - 50.0).abs() < 1e-9);
        assert!((f.accuracy() - (250.0 / 3.0)).abs() < 1e-9);
        assert_eq!(f.wrong_chars(), 50);
        assert!((f.progress() - 0.5).abs() < 1e-6);
        assert_eq!(f.remaining_chars(), 300);
    }

    #[test]
    fn an_untouched_run_reports_cleanly() {
        let f = Fixture {
            typed: 0,
            correct: 0,
            target: 100,
            secs: 0.0,
        };
        assert!((f.accuracy() - 100.0).abs() < f64::EPSILON);
        assert!(f.net_wpm().is_finite());
        assert!(f.gross_wpm().is_finite());
        assert!(f.progress().abs() < f32::EPSILON);
    }

    #[test]
    fn an_empty_target_counts_as_fully_progressed() {
        let f = Fixture {
            typed: 0,
            correct: 0,
            target: 0,
            secs: 1.0,
        };
        assert!((f.progress() - 1.0).abs() < f32::EPSILON);
    }
}
