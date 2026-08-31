//! Sudden death — the passage copy with no forgiveness: the first wrong
//! keystroke ends the run.
//!
//! The ordinary modes let backspace absorb a mistake, which is the right
//! contract for building speed but lets sloppy hands hide behind fast
//! corrections. Here a mistake is final. Only a perfect run completes; an
//! error ends the run where it happened, and the score is how far you got.
//!
//! Deliberately implemented as a thin wrapper over [`Drill`] rather than a
//! fork of it: the target handling, event log, clock and KPI arithmetic are
//! all the inner drill's. The only new rule is the death, which is one `if`.
//! This is the template for how cheap a new mode should be when the shared
//! pieces are pulled out properly.

use crate::drill::{CharState, Drill, Keystroke, Phase, Timing};
use crate::kpi::Kpis;
use std::time::Duration;

pub struct SuddenDeath {
    drill: Drill,
    /// Where the fatal keystroke landed, if one did.
    pub died_at: Option<usize>,
}

impl SuddenDeath {
    pub fn new(passage: &str, timing: Timing) -> Self {
        Self {
            drill: Drill::new(passage, timing),
            died_at: None,
        }
    }

    pub fn push(&mut self, c: char) {
        if self.drill.phase == Phase::Finished {
            return;
        }
        self.drill.push(c);
        if let Some(last) = self.drill.events.last() {
            if !last.correct {
                self.died_at = Some(last.index);
                // stop() freezes the clock and marks the run finished but
                // not completed — a death can never hold a completion time.
                self.drill.stop();
            }
        }
    }

    /// Backspace is accepted but has nothing to fix: an error has already
    /// ended the run, so the only thing it can ever remove is a correct
    /// character, which is the typist's own affair.
    pub fn backspace(&mut self) {
        self.drill.backspace();
    }

    pub fn tick(&mut self) {
        self.drill.tick();
    }

    pub fn stop(&mut self) {
        self.drill.stop();
    }

    pub fn states(&self) -> Vec<CharState> {
        self.drill.states()
    }

    pub fn target(&self) -> &[char] {
        &self.drill.target
    }

    pub fn typed_len(&self) -> usize {
        self.drill.typed.len()
    }

    pub fn events(&self) -> &[Keystroke] {
        &self.drill.events
    }

    pub fn backspaces(&self) -> usize {
        self.drill.backspaces
    }

    pub fn echo(&self) -> String {
        self.drill.typed.iter().collect()
    }
}

impl Kpis for SuddenDeath {
    fn phase(&self) -> Phase {
        self.drill.phase
    }

    fn completed(&self) -> bool {
        // The inner drill claims completion whenever the last char lands;
        // here a run that ever erred did not complete, whatever the state of
        // the final text.
        self.drill.completed && self.died_at.is_none()
    }

    fn elapsed(&self) -> Duration {
        self.drill.elapsed()
    }

    fn remaining(&self) -> Option<Duration> {
        self.drill.remaining()
    }

    fn typed_chars(&self) -> usize {
        self.drill.typed_chars()
    }

    fn correct_chars(&self) -> usize {
        self.drill.correct_chars()
    }

    fn target_chars(&self) -> usize {
        self.drill.target_chars()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &mut SuddenDeath, text: &str) {
        for c in text.chars() {
            s.push(c);
        }
    }

    #[test]
    fn a_perfect_run_completes() {
        let mut s = SuddenDeath::new("clean hands", Timing::Forward);
        typed(&mut s, "clean hands");
        assert_eq!(s.phase(), Phase::Finished);
        assert!(s.completed());
        assert!(s.died_at.is_none());
    }

    #[test]
    fn the_first_wrong_key_ends_the_run_where_it_happened() {
        let mut s = SuddenDeath::new("abcdef", Timing::Forward);
        typed(&mut s, "abx");
        assert_eq!(s.phase(), Phase::Finished);
        assert!(!s.completed());
        assert_eq!(s.died_at, Some(2));
        // Dead means dead: further input is ignored.
        typed(&mut s, "cdef");
        assert_eq!(s.typed_chars(), 3);
    }

    #[test]
    fn distance_survived_is_the_score_of_a_failed_run() {
        let mut s = SuddenDeath::new("abcdef", Timing::Forward);
        typed(&mut s, "abcx");
        assert_eq!(s.correct_chars(), 3);
        assert_eq!(s.typed_chars(), 4);
        assert!(s.progress() > 0.5 && s.progress() < 0.7);
    }

    #[test]
    fn backspace_cannot_resurrect_a_dead_run() {
        let mut s = SuddenDeath::new("abc", Timing::Forward);
        typed(&mut s, "ax");
        s.backspace();
        typed(&mut s, "bc");
        assert_eq!(s.phase(), Phase::Finished);
        assert!(!s.completed());
    }

    #[test]
    fn finishing_the_passage_with_a_prior_death_is_still_not_completion() {
        // Cannot actually happen through push() since death stops the run,
        // but the completed() definition must not trust the inner drill's
        // opinion alone.
        let mut s = SuddenDeath::new("ab", Timing::Forward);
        typed(&mut s, "ab");
        assert!(s.completed());
        s.died_at = Some(0);
        assert!(!s.completed());
    }

    #[test]
    fn the_event_log_survives_for_the_diagnosis() {
        let mut s = SuddenDeath::new("winter", Timing::Forward);
        typed(&mut s, "wo");
        assert_eq!(s.events().len(), 2);
        assert!(!s.events()[1].correct);
        assert_eq!(s.events().iter().filter(|e| !e.correct).count(), 1);
    }
}
