//! The typing drill itself: run state, timing, and scoring.
//!
//! Scoring follows the convention used by standard typing assessments:
//!   * a "word" is 5 characters, including spaces;
//!   * gross WPM = (all typed chars / 5) / minutes elapsed;
//!   * net WPM   = ((all typed chars - incorrect chars) / 5) / minutes elapsed;
//!   * accuracy  = correct chars / all typed chars.
//!
//! # Two ways to time a run
//!
//! [`Timing::Forward`] is the default and the one training happens in. The
//! clock counts *up* and the run ends when the passage is finished. The score
//! is the completion time, and because the text is fixed and stored, that
//! number is directly comparable to the last time you typed the same thing.
//! A countdown cannot do that: it stops you mid-passage at an arbitrary point,
//! so two runs of "60 seconds" are two different amounts of work and the only
//! thing left to compare is a rate.
//!
//! [`Timing::Countdown`] is kept because a real employment assessment is a
//! countdown, and a practice run that does not resemble the test is worth
//! less on the day. It is a mode you choose, not the mode you live in.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Length of a countdown run. One minute matches the assessments this
/// practises for, so the scores stay directly comparable.
pub const DEFAULT_SECONDS: u64 = 60;

/// Characters per "word" under the standard WPM convention.
const CHARS_PER_WORD: f64 = 5.0;

/// Ceiling applied to the gap between two keystrokes before it is recorded.
/// Without it, one pause to scratch your nose lands as a 4-second "latency"
/// against whatever letter happened to be next, and that letter is then
/// reported as a weakness forever. Anything above this is a break, not typing.
pub const LATENCY_CAP: Duration = Duration::from_millis(1200);

/// How a run is timed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Timing {
    /// Count up. No limit; the run ends when the passage is finished and the
    /// elapsed time is the result. The default, and where training happens.
    #[default]
    Forward,
    /// Count down from this many seconds, assessment style. The run ends when
    /// the clock does, wherever in the passage that lands.
    Countdown(u64),
}

impl Timing {
    pub fn limit(self) -> Option<Duration> {
        match self {
            Timing::Forward => None,
            Timing::Countdown(s) => Some(Duration::from_secs(s)),
        }
    }

    pub fn is_forward(self) -> bool {
        matches!(self, Timing::Forward)
    }

    pub fn label(self) -> String {
        match self {
            Timing::Forward => "timed forward — finish the passage".to_string(),
            Timing::Countdown(s) => format!("{s}-second countdown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for the first keystroke. The clock has not started.
    Ready,
    /// Clock running.
    Running,
    /// Passage completed, clock expired, or the run was stopped.
    Finished,
}

/// Per-character verdict, used to colour the passage as it is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharState {
    Pending,
    Correct,
    Wrong,
}

/// One recorded keystroke. This is the raw material the diagnosis works from,
/// so it keeps what the score throws away: a character that was typed wrong
/// and then fixed still leaves its event here, because the mistake is the
/// thing worth training even when the final text is clean.
#[derive(Debug, Clone)]
pub struct Keystroke {
    /// Position in the target passage this keystroke was aimed at.
    pub index: usize,
    /// The character that belonged there.
    pub expected: char,
    /// What was actually pressed.
    pub typed: char,
    /// Time from the start of the run.
    pub at: Duration,
    /// Time since the previous keystroke, capped at [`LATENCY_CAP`].
    /// `None` for the very first one, which has nothing to measure against.
    pub gap: Option<Duration>,
    pub correct: bool,
}

pub struct Drill {
    /// The passage the user is copying.
    pub target: Vec<char>,
    /// What the user has actually typed, in order.
    pub typed: Vec<char>,
    pub phase: Phase,
    /// Every keystroke of the run, in order, corrections included.
    pub events: Vec<Keystroke>,
    /// How many times backspace was used.
    pub backspaces: usize,
    /// Set on the first keystroke, not on screen load.
    started: Option<Instant>,
    /// Elapsed time of the previous keystroke, for gap measurement.
    last_at: Option<Duration>,
    /// Frozen elapsed time once the run finishes.
    finished_elapsed: Option<Duration>,
    pub timing: Timing,
    /// True only when the whole passage was typed. A countdown that expires
    /// mid-passage, and a run stopped by hand, both leave this false — and an
    /// unfinished run has no completion time to record.
    pub completed: bool,
}

impl Drill {
    pub fn new(passage: &str, timing: Timing) -> Self {
        Self {
            target: passage.chars().collect(),
            typed: Vec::new(),
            phase: Phase::Ready,
            events: Vec::new(),
            backspaces: 0,
            started: None,
            last_at: None,
            finished_elapsed: None,
            timing,
            completed: false,
        }
    }

    pub fn limit(&self) -> Option<Duration> {
        self.timing.limit()
    }

    /// Seconds remaining in a countdown, clamped at zero. `None` in forward
    /// timing, where there is nothing to run out of.
    pub fn remaining(&self) -> Option<Duration> {
        self.limit().map(|l| l.saturating_sub(self.elapsed()))
    }

    pub fn elapsed(&self) -> Duration {
        match (self.finished_elapsed, self.started) {
            (Some(d), _) => d,
            (None, Some(t)) => t.elapsed(),
            (None, None) => Duration::ZERO,
        }
    }

    /// How far through the passage the typist is, 0.0 to 1.0.
    pub fn progress(&self) -> f32 {
        if self.target.is_empty() {
            return 1.0;
        }
        (self.typed.len() as f32 / self.target.len() as f32).clamp(0.0, 1.0)
    }

    /// Characters still to type.
    pub fn remaining_chars(&self) -> usize {
        self.target.len().saturating_sub(self.typed.len())
    }

    /// Projected completion time at the current pace, for forward runs in
    /// flight. Honest about being a projection: it assumes the rest of the
    /// passage goes like the part already typed.
    pub fn projected_total(&self) -> Option<Duration> {
        if !self.timing.is_forward() || self.typed.is_empty() {
            return None;
        }
        let done = self.progress() as f64;
        if done <= 0.0 {
            return None;
        }
        Some(Duration::from_secs_f64(self.elapsed().as_secs_f64() / done))
    }

    /// Call once per frame. Ends a countdown run when the clock runs out; a
    /// forward run has no clock to expire, so this does nothing to it.
    pub fn tick(&mut self) {
        let Some(limit) = self.limit() else { return };
        if self.phase == Phase::Running && self.elapsed() >= limit {
            // Freeze at the limit rather than at whatever the frame happened
            // to catch, so a 60-second run always scores over 60 seconds.
            let e = self.elapsed().min(limit);
            self.end(e, false);
        }
    }

    /// Stop a run by hand. Recorded as an attempt, but never as a completion:
    /// giving up at 40% is history, not a time.
    pub fn stop(&mut self) {
        let e = self.elapsed();
        self.end(e, false);
    }

    fn end(&mut self, elapsed: Duration, completed: bool) {
        if self.phase == Phase::Finished {
            return;
        }
        self.finished_elapsed = Some(elapsed);
        self.completed = completed;
        self.phase = Phase::Finished;
    }

    /// Accept one typed character.
    pub fn push(&mut self, c: char) {
        if self.phase == Phase::Finished {
            return;
        }
        if self.phase == Phase::Ready {
            self.started = Some(Instant::now());
            self.phase = Phase::Running;
        }
        let index = self.typed.len();
        if index < self.target.len() {
            let at = self.elapsed();
            let gap = self
                .last_at
                .map(|prev| at.saturating_sub(prev).min(LATENCY_CAP));
            self.last_at = Some(at);
            let expected = self.target[index];
            self.events.push(Keystroke {
                index,
                expected,
                typed: c,
                at,
                gap,
                correct: c == expected,
            });
            self.typed.push(c);
        }
        if self.typed.len() == self.target.len() {
            // The completion time is the moment the last character landed.
            let at = self.elapsed();
            self.end(at, true);
        }
    }

    /// Backspace. Permitted, and corrections count: a fixed character is
    /// scored on its final state, which is how the real assessments behave.
    /// The event log keeps the original mistake either way — the score
    /// forgives a correction, the diagnosis does not.
    pub fn backspace(&mut self) {
        if self.phase == Phase::Finished {
            return;
        }
        if self.typed.pop().is_some() {
            self.backspaces += 1;
        }
    }

    /// Verdict for every character of the target passage.
    pub fn states(&self) -> Vec<CharState> {
        self.target
            .iter()
            .enumerate()
            .map(|(i, t)| match self.typed.get(i) {
                None => CharState::Pending,
                Some(c) if c == t => CharState::Correct,
                Some(_) => CharState::Wrong,
            })
            .collect()
    }

    pub fn correct_chars(&self) -> usize {
        self.typed
            .iter()
            .zip(self.target.iter())
            .filter(|(a, b)| a == b)
            .count()
    }

    pub fn wrong_chars(&self) -> usize {
        self.typed.len() - self.correct_chars()
    }

    /// Every wrong key pressed during the run, including ones backspaced away.
    /// Always >= `wrong_chars`, and the gap between the two is the count of
    /// mistakes that cost time without costing score.
    pub fn mistakes_made(&self) -> usize {
        self.events.iter().filter(|e| !e.correct).count()
    }

    /// Minutes elapsed, floored at a small value so an instant keystroke does
    /// not divide by zero and report an absurd WPM.
    fn minutes(&self) -> f64 {
        (self.elapsed().as_secs_f64() / 60.0).max(1.0 / 600.0)
    }

    pub fn gross_wpm(&self) -> f64 {
        (self.typed.len() as f64 / CHARS_PER_WORD) / self.minutes()
    }

    /// The rate number: gross WPM with incorrect characters removed. Still
    /// worth reporting in forward timing, because it is what an assessment
    /// would have said about the same run.
    pub fn net_wpm(&self) -> f64 {
        let net = (self.correct_chars() as f64) / CHARS_PER_WORD;
        (net / self.minutes()).max(0.0)
    }

    /// Correct characters as a share of everything typed, 0-100.
    pub fn accuracy(&self) -> f64 {
        if self.typed.is_empty() {
            return 100.0;
        }
        (self.correct_chars() as f64 / self.typed.len() as f64) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(d: &mut Drill, s: &str) {
        for c in s.chars() {
            d.push(c);
        }
    }

    fn forward(passage: &str) -> Drill {
        Drill::new(passage, Timing::Forward)
    }

    fn countdown(passage: &str, secs: u64) -> Drill {
        Drill::new(passage, Timing::Countdown(secs))
    }

    #[test]
    fn perfect_copy_scores_full_accuracy() {
        let mut d = forward("hello world");
        typed(&mut d, "hello world");
        assert_eq!(d.correct_chars(), 11);
        assert_eq!(d.wrong_chars(), 0);
        assert!((d.accuracy() - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn wrong_characters_are_counted_and_lower_accuracy() {
        let mut d = forward("hello");
        typed(&mut d, "hallo");
        assert_eq!(d.correct_chars(), 4);
        assert_eq!(d.wrong_chars(), 1);
        assert!((d.accuracy() - 80.0).abs() < 1e-9);
    }

    #[test]
    fn net_wpm_is_never_above_gross_wpm() {
        let mut d = forward("the quick brown fox");
        typed(&mut d, "the quick brawn fox");
        assert!(d.net_wpm() <= d.gross_wpm());
    }

    #[test]
    fn backspace_lets_a_correction_score_as_correct() {
        let mut d = forward("cat");
        typed(&mut d, "cx");
        assert_eq!(d.wrong_chars(), 1);
        d.backspace();
        typed(&mut d, "at");
        assert_eq!(d.correct_chars(), 3);
        assert_eq!(d.wrong_chars(), 0);
    }

    #[test]
    fn typing_cannot_run_past_the_end_of_the_passage() {
        let mut d = forward("ab");
        typed(&mut d, "abcdef");
        assert_eq!(d.typed.len(), 2);
        assert_eq!(d.phase, Phase::Finished);
    }

    #[test]
    fn finishing_the_passage_completes_the_run_and_stops_the_clock() {
        let mut d = forward("done");
        assert_eq!(d.phase, Phase::Ready);
        typed(&mut d, "don");
        assert_eq!(d.phase, Phase::Running);
        assert!(!d.completed);
        typed(&mut d, "e");
        assert_eq!(d.phase, Phase::Finished);
        assert!(d.completed, "a finished passage is a completed run");
        let frozen = d.elapsed();
        assert_eq!(
            d.elapsed(),
            frozen,
            "the clock kept moving after the run ended"
        );
    }

    #[test]
    fn a_forward_run_has_no_clock_to_run_out_of() {
        let mut d = forward("a long passage that will not be finished");
        typed(&mut d, "a long");
        assert_eq!(d.remaining(), None);
        assert_eq!(d.limit(), None);
        d.tick();
        assert_eq!(d.phase, Phase::Running, "forward timing must not expire");
    }

    #[test]
    fn a_stopped_run_is_finished_but_not_completed() {
        let mut d = forward("a passage nobody finishes");
        typed(&mut d, "a pass");
        d.stop();
        assert_eq!(d.phase, Phase::Finished);
        assert!(!d.completed, "bailing out is not a completion time");
        // And it stays stopped.
        typed(&mut d, "more");
        assert_eq!(d.typed.len(), 6);
    }

    #[test]
    fn a_countdown_still_counts_down_and_expires_incomplete() {
        let mut d = countdown("a passage far too long to finish in no time at all", 0);
        assert_eq!(d.remaining().unwrap(), Duration::ZERO);
        typed(&mut d, "a");
        d.tick();
        assert_eq!(d.phase, Phase::Finished);
        assert!(!d.completed);
    }

    #[test]
    fn clock_does_not_start_until_the_first_keystroke() {
        let d = countdown("later", 60);
        assert_eq!(d.phase, Phase::Ready);
        assert_eq!(d.elapsed(), Duration::ZERO);
        assert_eq!(d.remaining().unwrap().as_secs(), 60);

        let f = forward("later");
        assert_eq!(f.elapsed(), Duration::ZERO);
        assert_eq!(f.phase, Phase::Ready);
    }

    #[test]
    fn progress_tracks_how_much_of_the_passage_is_left() {
        let mut d = forward("abcd");
        assert_eq!(d.remaining_chars(), 4);
        assert!(d.progress().abs() < f32::EPSILON);
        typed(&mut d, "ab");
        assert_eq!(d.remaining_chars(), 2);
        assert!((d.progress() - 0.5).abs() < 1e-6);
        typed(&mut d, "cd");
        assert_eq!(d.remaining_chars(), 0);
        assert!((d.progress() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_projection_needs_a_forward_run_that_has_actually_started() {
        let mut c = countdown("abcdefgh", 60);
        for ch in "abcd".chars() {
            c.push(ch);
        }
        assert!(c.projected_total().is_none(), "countdowns do not project");

        let mut f = forward("abcdefgh");
        assert!(
            f.projected_total().is_none(),
            "nothing typed, nothing to project"
        );
        f.push('a');
        let p = f.projected_total().expect("a started forward run projects");
        assert!(
            p >= f.elapsed(),
            "the projection cannot be shorter than the time already spent"
        );
    }

    #[test]
    fn states_mark_pending_correct_and_wrong() {
        let mut d = forward("abc");
        typed(&mut d, "ax");
        let s = d.states();
        assert_eq!(s[0], CharState::Correct);
        assert_eq!(s[1], CharState::Wrong);
        assert_eq!(s[2], CharState::Pending);
    }

    #[test]
    fn empty_run_reports_full_accuracy_not_a_divide_by_zero() {
        let d = forward("untouched");
        assert!(d.accuracy().is_finite());
        assert!((d.accuracy() - 100.0).abs() < f64::EPSILON);
        assert!(d.net_wpm().is_finite());
    }

    #[test]
    fn timing_defaults_to_forward() {
        assert_eq!(Timing::default(), Timing::Forward);
        assert!(Timing::default().is_forward());
        assert!(!Timing::Countdown(60).is_forward());
    }
}
