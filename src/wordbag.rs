//! Bag of words — one word at a time, in big type; finish it to reveal the
//! next.
//!
//! The word *set* is fixed per exercise: the same qualifying words are drawn
//! from the exercise's text every run, so the total work is constant and a
//! completion time is comparable to your last one — the same property that
//! makes forward timing worth anything. Only the *order* is shuffled per run,
//! so the hands cannot learn the sequence instead of the words.
//!
//! A word must be typed correctly in full to advance. Wrong characters stand
//! (and block completion) until backspaced, exactly as in a passage copy; the
//! difference is that the eyes work from a single word rather than a line of
//! context, which is the point — no read-ahead, just the motor run.
//!
//! Spaces are never typed in this mode, so they are not counted in the
//! character totals. The KPI convention (5 chars per word, net vs gross)
//! still applies unchanged via [`crate::kpi::Kpis`].

use crate::clock::RunClock;
use crate::drill::{CharState, Keystroke, Phase, Timing};
use crate::kpi::Kpis;
use std::time::Duration;

/// Most words one bag holds. Enough to be work, few enough that a run stays
/// in chase-your-own-time territory rather than becoming a passage.
pub const MAX_WORDS: usize = 24;

/// Words shorter than this teach nothing worth a slot in the bag.
const MIN_WORD_LEN: usize = 3;

/// The words an exercise's text contributes to its bag: distinct, stripped of
/// surrounding punctuation (inner apostrophes and hyphens stay — "don't" and
/// "re-run" are real typing), at least [`MIN_WORD_LEN`] long, first-seen
/// order, capped at [`MAX_WORDS`]. Deterministic per text, which is what
/// keeps two runs of the same exercise the same amount of work.
pub fn words_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split_whitespace() {
        let w = raw.trim_matches(|c: char| !c.is_alphanumeric());
        if w.chars().count() < MIN_WORD_LEN {
            continue;
        }
        if out.iter().any(|s| s == w) {
            continue;
        }
        out.push(w.to_string());
        if out.len() >= MAX_WORDS {
            break;
        }
    }
    out
}

/// Fisher-Yates with a small LCG, so the shuffle needs no RNG dependency and
/// a given seed always produces the same order.
fn shuffle(words: &mut [String], seed: u64) {
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    for i in (1..words.len()).rev() {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let j = ((x >> 33) as usize) % (i + 1);
        words.swap(i, j);
    }
}

pub struct WordBag {
    /// The words, in the order this run presents them.
    words: Vec<String>,
    /// The words joined with single spaces — the coordinate system keystroke
    /// events index into, so the diagnosis can segment syllables across the
    /// whole bag exactly as it does for a passage.
    flat: Vec<char>,
    /// Offset of each word's first character in `flat`.
    starts: Vec<usize>,
    /// Index of the word currently on screen.
    word_idx: usize,
    /// What has been typed against the current word.
    current: Vec<char>,
    /// Characters locked in by completed words (all correct by construction).
    locked: usize,
    pub phase: Phase,
    pub events: Vec<Keystroke>,
    pub backspaces: usize,
    clock: RunClock,
    pub completed: bool,
}

impl WordBag {
    /// Build a bag from an exercise's text. `seed` varies the presentation
    /// order between runs without changing the work.
    pub fn new(text: &str, timing: Timing, seed: u64) -> Self {
        let mut words = words_of(text);
        shuffle(&mut words, seed);

        let mut flat: Vec<char> = Vec::new();
        let mut starts: Vec<usize> = Vec::with_capacity(words.len());
        for (i, w) in words.iter().enumerate() {
            if i > 0 {
                flat.push(' ');
            }
            starts.push(flat.len());
            flat.extend(w.chars());
        }

        Self {
            words,
            flat,
            starts,
            word_idx: 0,
            current: Vec::new(),
            locked: 0,
            phase: Phase::Ready,
            events: Vec::new(),
            backspaces: 0,
            clock: RunClock::new(timing),
            completed: false,
        }
    }

    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    pub fn word_index(&self) -> usize {
        self.word_idx
    }

    /// The word on screen. `None` once the bag is empty.
    pub fn current_word(&self) -> Option<&str> {
        self.words.get(self.word_idx).map(|s| s.as_str())
    }

    /// The word after it, for the "up next" preview.
    pub fn next_word(&self) -> Option<&str> {
        self.words.get(self.word_idx + 1).map(|s| s.as_str())
    }

    /// What the input field should hold: the typing against the current word.
    pub fn echo(&self) -> String {
        self.current.iter().collect()
    }

    /// Per-character verdict for the current word.
    pub fn states(&self) -> Vec<CharState> {
        let Some(word) = self.words.get(self.word_idx) else {
            return Vec::new();
        };
        word.chars()
            .enumerate()
            .map(|(i, t)| match self.current.get(i) {
                None => CharState::Pending,
                Some(c) if *c == t => CharState::Correct,
                Some(_) => CharState::Wrong,
            })
            .collect()
    }

    /// The whole bag joined with spaces — the coordinate system events index
    /// into, handed to the diagnosis.
    pub fn flat_target(&self) -> &[char] {
        &self.flat
    }

    #[cfg(test)]
    pub fn mistakes_made(&self) -> usize {
        self.events.iter().filter(|e| !e.correct).count()
    }

    fn word_chars(&self, i: usize) -> Vec<char> {
        self.words[i].chars().collect()
    }

    /// Accept one typed character.
    pub fn push(&mut self, c: char) {
        if self.phase == Phase::Finished || self.word_idx >= self.words.len() {
            return;
        }
        self.phase = Phase::Running;
        let word = self.word_chars(self.word_idx);
        let pos = self.current.len();
        // A word that is full but wrong accepts nothing further: the fix is
        // backspace, the same contract as running past a passage's end.
        if pos < word.len() {
            let (at, gap) = self.clock.keystroke();
            let expected = word[pos];
            self.events.push(Keystroke {
                index: self.starts[self.word_idx] + pos,
                expected,
                typed: c,
                at,
                gap,
                correct: c == expected,
            });
            self.current.push(c);
        }

        // Advance only on a fully correct word — the reveal is the reward.
        let word_done = self.current.len() == word.len()
            && self.current.iter().zip(word.iter()).all(|(a, b)| a == b);
        if word_done {
            self.locked += word.len();
            self.word_idx += 1;
            self.current.clear();
            if self.word_idx == self.words.len() {
                let at = self.clock.elapsed();
                self.clock.freeze(at);
                self.completed = true;
                self.phase = Phase::Finished;
            }
        }
    }

    /// Backspace within the current word. Completed words are locked — they
    /// were correct when they advanced, and going back would let the display
    /// disagree with the log.
    pub fn backspace(&mut self) {
        if self.phase == Phase::Finished {
            return;
        }
        if self.current.pop().is_some() {
            self.backspaces += 1;
        }
    }

    /// Call once per frame; expires a countdown.
    pub fn tick(&mut self) {
        if self.phase == Phase::Running && self.clock.expired() {
            self.clock.freeze_now_capped();
            self.phase = Phase::Finished;
        }
    }

    /// Stop by hand: finished, never completed.
    pub fn stop(&mut self) {
        if self.phase == Phase::Finished {
            return;
        }
        self.clock.freeze_now_capped();
        self.phase = Phase::Finished;
    }
}

impl Kpis for WordBag {
    fn phase(&self) -> Phase {
        self.phase
    }

    fn completed(&self) -> bool {
        self.completed
    }

    fn elapsed(&self) -> Duration {
        self.clock.elapsed()
    }

    fn remaining(&self) -> Option<Duration> {
        self.clock.remaining()
    }

    fn typed_chars(&self) -> usize {
        self.locked + self.current.len()
    }

    fn correct_chars(&self) -> usize {
        let word = match self.words.get(self.word_idx) {
            Some(w) => w.chars().collect::<Vec<char>>(),
            None => Vec::new(),
        };
        let current_correct = self
            .current
            .iter()
            .zip(word.iter())
            .filter(|(a, b)| a == b)
            .count();
        self.locked + current_correct
    }

    fn target_chars(&self) -> usize {
        // Word characters only: spaces are never typed in this mode.
        self.words.iter().map(|w| w.chars().count()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(b: &mut WordBag, s: &str) {
        for c in s.chars() {
            b.push(c);
        }
    }

    #[test]
    fn words_are_distinct_stripped_and_capped() {
        let w = words_of("The oak, the oak! A tree; don't stop, re-run it. Go");
        assert!(w.contains(&"The".to_string()));
        assert!(w.contains(&"oak".to_string()));
        assert!(!w.contains(&"oak,".to_string()), "punctuation not stripped");
        assert!(w.contains(&"don't".to_string()), "inner apostrophe lost");
        assert!(w.contains(&"re-run".to_string()), "inner hyphen lost");
        assert!(!w.contains(&"A".to_string()), "too-short word admitted");
        assert!(!w.contains(&"Go".to_string()), "too-short word admitted");
        assert_eq!(
            w.iter().filter(|s| s.as_str() == "oak").count(),
            1,
            "duplicate word admitted"
        );
        let long = words_of(
            &(1..100)
                .map(|i| format!("word{i}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        assert_eq!(long.len(), MAX_WORDS);
    }

    #[test]
    fn same_seed_same_order_different_seed_same_set() {
        let text = "alpha bravo charlie delta echo foxtrot golf hotel india juliet";
        let a = WordBag::new(text, Timing::Forward, 7);
        let b = WordBag::new(text, Timing::Forward, 7);
        let c = WordBag::new(text, Timing::Forward, 8);
        assert_eq!(a.words, b.words, "same seed must reproduce the order");
        let mut sa = a.words.clone();
        let mut sc = c.words.clone();
        sa.sort();
        sc.sort();
        assert_eq!(sa, sc, "different seeds must still hold the same words");
        assert_eq!(
            a.target_chars(),
            c.target_chars(),
            "work must be identical across runs or times stop being comparable"
        );
    }

    #[test]
    fn a_correct_word_advances_and_reveals_the_next() {
        let mut b = WordBag::new("one two", Timing::Forward, 0);
        let first = b.current_word().unwrap().to_string();
        let second = b.next_word().unwrap().to_string();
        typed(&mut b, &first);
        assert_eq!(b.word_index(), 1);
        assert_eq!(b.current_word().unwrap(), second);
        assert!(b.echo().is_empty(), "the input echo must clear on advance");
    }

    #[test]
    fn a_wrong_word_does_not_advance_until_fixed() {
        let mut b = WordBag::new("cat", Timing::Forward, 0);
        typed(&mut b, "cax");
        assert_eq!(b.word_index(), 0, "advanced over a standing error");
        assert_eq!(b.wrong_chars(), 1);
        // Full-but-wrong accepts nothing more.
        b.push('y');
        assert_eq!(b.echo(), "cax");
        b.backspace();
        b.push('t');
        assert_eq!(b.word_index(), 1);
        assert!(b.completed);
        assert_eq!(b.backspaces, 1);
    }

    #[test]
    fn finishing_the_bag_completes_and_freezes_the_clock() {
        let mut b = WordBag::new("one two", Timing::Forward, 0);
        let order: Vec<String> = b.words.clone();
        for w in &order {
            typed(&mut b, w);
        }
        assert_eq!(b.phase, Phase::Finished);
        assert!(b.completed);
        let frozen = b.elapsed();
        assert_eq!(b.elapsed(), frozen);
        assert!((b.progress() - 1.0).abs() < 1e-6);
        assert!((b.accuracy() - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn kpis_count_word_characters_only() {
        let mut b = WordBag::new("one two", Timing::Forward, 0);
        assert_eq!(b.target_chars(), 6, "the joiner space must not count");
        let first = b.current_word().unwrap().to_string();
        typed(&mut b, &first);
        assert_eq!(b.typed_chars(), 3);
        assert_eq!(b.correct_chars(), 3);
    }

    #[test]
    fn events_index_into_the_flat_target() {
        let mut b = WordBag::new("one two", Timing::Forward, 0);
        let order: Vec<String> = b.words.clone();
        for w in &order {
            typed(&mut b, w);
        }
        let flat = b.flat_target().to_vec();
        for ev in &b.events {
            assert_eq!(
                flat[ev.index], ev.expected,
                "event index does not map to its expected char in the flat target"
            );
        }
        // Nothing ever indexes a joiner space.
        assert!(b.events.iter().all(|e| e.expected != ' '));
    }

    #[test]
    fn a_countdown_expires_the_bag_incomplete() {
        let mut b = WordBag::new("one two three", Timing::Countdown(0), 0);
        b.push('x');
        b.tick();
        assert_eq!(b.phase, Phase::Finished);
        assert!(!b.completed);
    }

    #[test]
    fn a_stopped_bag_is_finished_but_not_completed() {
        let mut b = WordBag::new("one two", Timing::Forward, 0);
        b.push('o');
        b.stop();
        assert_eq!(b.phase, Phase::Finished);
        assert!(!b.completed);
        b.push('n');
        assert_eq!(b.typed_chars(), 1, "a stopped bag must not accept input");
    }

    #[test]
    fn corrections_leave_their_mark_in_the_event_log() {
        let mut b = WordBag::new("cat", Timing::Forward, 0);
        typed(&mut b, "cx");
        b.backspace();
        typed(&mut b, "at");
        assert!(b.completed);
        assert_eq!(b.wrong_chars(), 0, "the score forgives the correction");
        assert_eq!(b.mistakes_made(), 1, "the diagnosis does not");
    }
}
