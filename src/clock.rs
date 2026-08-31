//! The run clock every exercise mode shares.
//!
//! The timing rules are subtle enough to have earned their own module rather
//! than being re-implemented per mode:
//!
//!   * the clock starts on the first keystroke, not on screen load;
//!   * a countdown freezes exactly at its limit, not at whatever moment the
//!     frame happened to catch, so a 60-second run always scores over 60s;
//!   * inter-keystroke gaps are capped — one pause to scratch your nose must
//!     not land as a 4-second "latency" against whatever key came next;
//!   * once finished, elapsed time is frozen forever.
//!
//! A mode owns *what* is typed; this owns *when*.

use crate::drill::Timing;
use std::time::{Duration, Instant};

/// Ceiling applied to the gap between two keystrokes before it is recorded.
/// Anything above this is a break, not typing.
pub const LATENCY_CAP: Duration = Duration::from_millis(1200);

#[derive(Debug)]
pub struct RunClock {
    timing: Timing,
    /// Set on the first keystroke.
    started: Option<Instant>,
    /// Elapsed time of the previous keystroke, for gap measurement.
    last_at: Option<Duration>,
    /// Frozen elapsed time once the run finishes.
    frozen: Option<Duration>,
}

impl RunClock {
    pub fn new(timing: Timing) -> Self {
        Self {
            timing,
            started: None,
            last_at: None,
            frozen: None,
        }
    }

    pub fn elapsed(&self) -> Duration {
        match (self.frozen, self.started) {
            (Some(d), _) => d,
            (None, Some(t)) => t.elapsed(),
            (None, None) => Duration::ZERO,
        }
    }

    /// Seconds remaining in a countdown, clamped at zero. `None` under
    /// forward timing, where there is nothing to run out of.
    pub fn remaining(&self) -> Option<Duration> {
        self.timing
            .limit()
            .map(|l| l.saturating_sub(self.elapsed()))
    }

    #[cfg(test)]
    pub fn is_running(&self) -> bool {
        self.started.is_some() && self.frozen.is_none()
    }

    /// Register one keystroke: starts the clock on the first, and returns
    /// `(at, gap)` — time since the run started, and the capped gap since the
    /// previous keystroke (`None` for the very first, which has nothing to
    /// measure against).
    pub fn keystroke(&mut self) -> (Duration, Option<Duration>) {
        if self.started.is_none() && self.frozen.is_none() {
            self.started = Some(Instant::now());
        }
        let at = self.elapsed();
        let gap = self
            .last_at
            .map(|prev| at.saturating_sub(prev).min(LATENCY_CAP));
        self.last_at = Some(at);
        (at, gap)
    }

    /// True when a countdown has run out. Forward timing never expires.
    pub fn expired(&self) -> bool {
        match self.timing.limit() {
            Some(limit) => {
                self.frozen.is_none() && self.started.is_some() && self.elapsed() >= limit
            }
            None => false,
        }
    }

    /// Freeze the clock at the given moment. For a countdown that expired,
    /// pass the limit so the score is computed over exactly the advertised
    /// seconds; for a completed run, pass the moment the last key landed.
    pub fn freeze(&mut self, at: Duration) {
        if self.frozen.is_none() {
            self.frozen = Some(at);
        }
    }

    /// Freeze at the countdown limit (or at now, under forward timing —
    /// used when a run is stopped by hand).
    pub fn freeze_now_capped(&mut self) {
        let e = match self.timing.limit() {
            Some(limit) => self.elapsed().min(limit),
            None => self.elapsed(),
        };
        self.freeze(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_does_not_start_until_the_first_keystroke() {
        let c = RunClock::new(Timing::Forward);
        assert_eq!(c.elapsed(), Duration::ZERO);
        assert!(!c.is_running());
    }

    #[test]
    fn the_first_keystroke_starts_the_clock_and_has_no_gap() {
        let mut c = RunClock::new(Timing::Forward);
        let (at, gap) = c.keystroke();
        assert!(at < Duration::from_millis(50));
        assert!(gap.is_none());
        assert!(c.is_running());
        let (_, gap2) = c.keystroke();
        assert!(gap2.is_some());
    }

    #[test]
    fn gaps_are_capped_at_the_latency_ceiling() {
        let mut c = RunClock::new(Timing::Forward);
        c.keystroke();
        // Simulate a long pause by back-dating the previous keystroke.
        c.last_at = Some(Duration::ZERO);
        c.started = Some(Instant::now() - Duration::from_secs(10));
        let (_, gap) = c.keystroke();
        assert_eq!(gap.unwrap(), LATENCY_CAP);
    }

    #[test]
    fn freezing_pins_elapsed_forever() {
        let mut c = RunClock::new(Timing::Forward);
        c.keystroke();
        c.freeze(Duration::from_secs(5));
        assert_eq!(c.elapsed(), Duration::from_secs(5));
        // A second freeze does not move it.
        c.freeze(Duration::from_secs(9));
        assert_eq!(c.elapsed(), Duration::from_secs(5));
        assert!(!c.is_running());
    }

    #[test]
    fn a_zero_second_countdown_expires_once_started() {
        let mut c = RunClock::new(Timing::Countdown(0));
        assert!(!c.expired(), "must not expire before the first keystroke");
        c.keystroke();
        assert!(c.expired());
        c.freeze_now_capped();
        assert_eq!(c.elapsed(), Duration::ZERO);
        assert!(!c.expired(), "a frozen clock is no longer expiring");
    }

    #[test]
    fn forward_timing_never_expires_and_has_no_remaining() {
        let mut c = RunClock::new(Timing::Forward);
        c.keystroke();
        assert!(!c.expired());
        assert_eq!(c.remaining(), None);
    }

    #[test]
    fn countdown_remaining_counts_down_from_the_limit() {
        let c = RunClock::new(Timing::Countdown(60));
        assert_eq!(c.remaining().unwrap().as_secs(), 60);
    }
}
