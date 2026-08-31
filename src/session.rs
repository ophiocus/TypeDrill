//! A running exercise, whatever its mode.
//!
//! [`Mode`] is what the user picks; [`Session`] is the live run. The KPI
//! surface is the [`Kpis`] trait — one definition of the numbers, implemented
//! by every mode — so the stats row, the results screen and the recorded
//! attempt neither know nor care which mode produced them. What *does* differ
//! per mode is presentation and input flow, and the app matches on the
//! session for exactly those two things and nothing else.
//!
//! Adding a mode means: implement the mode with its own module and `Kpis`
//! impl, add a variant here, extend the small dispatch methods below, and
//! give the app a view for it. The scoring, timing, diagnosis, history and
//! record-keeping all come for free.

use crate::drill::{Drill, Keystroke, Phase, Timing};
use crate::kpi::Kpis;
use crate::strict::SuddenDeath;
use crate::wordbag::WordBag;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The exercise modes the app offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Copy the passage as written. The original exercise.
    #[default]
    Passage,
    /// One word at a time in big type; finish it to reveal the next.
    WordBag,
    /// Passage copy where the first wrong keystroke ends the run.
    SuddenDeath,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Passage, Mode::WordBag, Mode::SuddenDeath];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Passage => "Passage copy",
            Mode::WordBag => "Bag of words",
            Mode::SuddenDeath => "Sudden death",
        }
    }

    /// One line for the menu and the header.
    pub fn blurb(self) -> &'static str {
        match self {
            Mode::Passage => "Copy the text as written. Corrections allowed.",
            Mode::WordBag => "One word at a time, big type. Type it correctly to reveal the next.",
            Mode::SuddenDeath => "One wrong key ends the run. Only a perfect copy completes.",
        }
    }
}

/// Everything the diagnosis needs from a finished (or in-flight) run, in the
/// coordinate system the mode's events index into.
pub struct RunInput<'a> {
    pub target: &'a [char],
    pub events: &'a [Keystroke],
    pub elapsed: Duration,
    /// Wrong characters still standing at the end.
    pub mistakes_left: usize,
    pub backspaces: usize,
}

pub enum Session {
    Passage(Drill),
    WordBag(WordBag),
    SuddenDeath(SuddenDeath),
}

impl Session {
    /// Start a run of `text` in the given mode. `seed` only matters to modes
    /// that shuffle their presentation; the work itself is always the same
    /// for the same text, which is what keeps times comparable.
    pub fn start(mode: Mode, text: &str, timing: Timing, seed: u64) -> Self {
        match mode {
            Mode::Passage => Session::Passage(Drill::new(text, timing)),
            Mode::WordBag => Session::WordBag(WordBag::new(text, timing, seed)),
            Mode::SuddenDeath => Session::SuddenDeath(SuddenDeath::new(text, timing)),
        }
    }

    pub fn mode(&self) -> Mode {
        match self {
            Session::Passage(_) => Mode::Passage,
            Session::WordBag(_) => Mode::WordBag,
            Session::SuddenDeath(_) => Mode::SuddenDeath,
        }
    }

    /// The uniform KPI surface. Everything numeric the app shows or records
    /// goes through this, never through a concrete mode.
    pub fn kpis(&self) -> &dyn Kpis {
        match self {
            Session::Passage(d) => d,
            Session::WordBag(b) => b,
            Session::SuddenDeath(s) => s,
        }
    }

    pub fn push(&mut self, c: char) {
        match self {
            Session::Passage(d) => d.push(c),
            Session::WordBag(b) => b.push(c),
            Session::SuddenDeath(s) => s.push(c),
        }
    }

    pub fn backspace(&mut self) {
        match self {
            Session::Passage(d) => d.backspace(),
            Session::WordBag(b) => b.backspace(),
            Session::SuddenDeath(s) => s.backspace(),
        }
    }

    pub fn tick(&mut self) {
        match self {
            Session::Passage(d) => d.tick(),
            Session::WordBag(b) => b.tick(),
            Session::SuddenDeath(s) => s.tick(),
        }
    }

    pub fn stop(&mut self) {
        match self {
            Session::Passage(d) => d.stop(),
            Session::WordBag(b) => b.stop(),
            Session::SuddenDeath(s) => s.stop(),
        }
    }

    /// What the input field should contain after this session absorbed the
    /// keystrokes — the seam that lets one text field drive every mode.
    pub fn echo(&self) -> String {
        match self {
            Session::Passage(d) => d.typed.iter().collect(),
            Session::WordBag(b) => b.echo(),
            Session::SuddenDeath(s) => s.echo(),
        }
    }

    /// Projected completion time at the current pace, for forward runs in
    /// flight. Mode-agnostic: it only needs progress and the clock.
    pub fn projected_total(&self) -> Option<Duration> {
        let k = self.kpis();
        if k.remaining().is_some() || k.typed_chars() == 0 || k.phase() != Phase::Running {
            return None;
        }
        let done = k.progress() as f64;
        if done <= 0.0 {
            return None;
        }
        Some(Duration::from_secs_f64(k.elapsed().as_secs_f64() / done))
    }

    /// Hand the run to the diagnosis. Every mode logs [`Keystroke`]s against
    /// a flat character target, so weak spots are learned from word bags and
    /// sudden deaths exactly as from passages.
    pub fn run_input(&self) -> RunInput<'_> {
        match self {
            Session::Passage(d) => RunInput {
                target: &d.target,
                events: &d.events,
                elapsed: d.elapsed(),
                mistakes_left: d.wrong_chars(),
                backspaces: d.backspaces,
            },
            Session::WordBag(b) => RunInput {
                target: b.flat_target(),
                events: &b.events,
                elapsed: b.elapsed(),
                mistakes_left: b.wrong_chars(),
                backspaces: b.backspaces,
            },
            Session::SuddenDeath(s) => RunInput {
                target: s.target(),
                events: s.events(),
                elapsed: s.elapsed(),
                mistakes_left: s.wrong_chars(),
                backspaces: s.backspaces(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(s: &mut Session, text: &str) {
        for c in text.chars() {
            s.push(c);
        }
    }

    #[test]
    fn every_mode_starts_and_reports_through_the_same_surface() {
        for mode in Mode::ALL {
            let mut s = Session::start(mode, "one two three", Timing::Forward, 1);
            assert_eq!(s.mode(), mode);
            assert_eq!(s.kpis().phase(), Phase::Ready, "{mode:?}");
            s.push('x');
            // 'x' is wrong everywhere, which is the point: sudden death
            // finishes on it, the others keep running — but in every mode
            // the keystroke left Ready and started the clock.
            assert_ne!(s.kpis().phase(), Phase::Ready, "{mode:?}");
            assert!(s.kpis().elapsed() >= Duration::ZERO);
            assert!(s.kpis().target_chars() > 0, "{mode:?}");
        }
    }

    #[test]
    fn a_completed_passage_session_reports_completion_via_kpis() {
        let mut s = Session::start(Mode::Passage, "abc", Timing::Forward, 0);
        drive(&mut s, "abc");
        assert!(s.kpis().completed());
        assert_eq!(s.echo(), "abc");
    }

    #[test]
    fn the_echo_seam_differs_by_mode_by_design() {
        // Passage echoes everything typed; a word bag echoes only the word
        // in progress, because the field clears on each reveal.
        let mut p = Session::start(Mode::Passage, "one two", Timing::Forward, 0);
        drive(&mut p, "one ");
        assert_eq!(p.echo(), "one ");

        let mut b = Session::start(Mode::WordBag, "one two", Timing::Forward, 0);
        let first = match &b {
            Session::WordBag(bag) => bag.current_word().unwrap().to_string(),
            _ => unreachable!(),
        };
        drive(&mut b, &first);
        assert_eq!(b.echo(), "", "echo must clear when the bag advances");
    }

    #[test]
    fn run_input_targets_match_each_modes_coordinate_system() {
        for mode in Mode::ALL {
            let mut s = Session::start(mode, "cat dog", Timing::Forward, 3);
            s.push('q'); // guaranteed wrong for every ordering
            let input = s.run_input();
            assert_eq!(input.events.len(), 1, "{mode:?}");
            let ev = &input.events[0];
            assert_eq!(
                input.target[ev.index], ev.expected,
                "{mode:?}: event does not map into its own target"
            );
        }
    }

    #[test]
    fn the_projection_is_mode_agnostic_and_forward_only() {
        let mut b = Session::start(Mode::WordBag, "one two three", Timing::Forward, 0);
        assert!(b.projected_total().is_none());
        let first = match &b {
            Session::WordBag(bag) => bag.current_word().unwrap().to_string(),
            _ => unreachable!(),
        };
        drive(&mut b, &first);
        assert!(b.projected_total().is_some(), "a running bag projects");

        let mut c = Session::start(Mode::Passage, "abcdef", Timing::Countdown(60), 0);
        c.push('a');
        assert!(c.projected_total().is_none(), "countdowns never project");
    }

    #[test]
    fn sudden_death_reports_death_through_the_same_kpis() {
        let mut s = Session::start(Mode::SuddenDeath, "abc", Timing::Forward, 0);
        drive(&mut s, "ax");
        assert_eq!(s.kpis().phase(), Phase::Finished);
        assert!(!s.kpis().completed());
        assert_eq!(
            s.run_input().events.iter().filter(|e| !e.correct).count(),
            1
        );
    }
}
