//! Heuristic diagnosis: which parts of the passage actually cost you, and why.
//!
//! Two things get measured against every character of the target:
//!
//!   * **failure** — was the key wrong, counting mistakes that were backspaced
//!     away as well as the ones left standing;
//!   * **drag** — how long the key took relative to the run's own median gap,
//!     so a letter you always get right but always stall on still surfaces.
//!
//! Both are attributed twice: to the individual key, and to the *syllable* it
//! sits in, because the hand does not learn letters, it learns motor runs.
//! `str`, `tion` and `ght` are the units that get faster with practice, so
//! they are the units the reinforcement drills are built from.

use crate::config::Config;
use crate::session::RunInput;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Weight on relative slowness when ranking. Errors carry a weight of 1.0, so
/// a key that is 2x the median pace but never wrong scores like a ~35% error
/// rate: bad enough to train, not bad enough to outrank an actual failure.
const DRAG_WEIGHT: f64 = 0.35;

/// Ceiling on the drag term. Beyond 3x the median the number stops meaning
/// "slow key" and starts meaning "stopped to read", which is not a weakness.
const DRAG_CAP: f64 = 2.0;

/// Below this, a median gap is not a human typing rhythm (40 ms/char is over
/// 240 WPM) and the drag ratio stops carrying information. Seen in practice on
/// synthetic input, where every gap is microseconds and jitter alone would
/// flag half the alphabet as slow.
const MIN_BASELINE_MS: f64 = 40.0;

/// Shrinkage constant. An item seen twice with one error is not a 50% error
/// rate, it is a coin toss; this pulls thin evidence towards zero until the
/// sample earns its ranking.
const CONFIDENCE_K: f64 = 3.0;

/// How much of the existing profile survives each new run. Weaknesses you have
/// actually fixed should fade out of the training set rather than haunt it.
const DECAY: f64 = 0.85;

/// Items thinner than this after decay are dropped from the profile.
const PRUNE_BELOW: f64 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Key,
    Cluster,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Key => "key",
            Kind::Cluster => "syllable",
        }
    }
}

/// Accumulated evidence about one key or one syllable. Counts are floats so
/// the profile can be decayed between runs without integer rounding drift.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Stat {
    pub attempts: f64,
    pub errors: f64,
    /// Sum of capped inter-keystroke gaps, milliseconds.
    pub latency_ms: f64,
    /// Number of gaps summed (the first keystroke of a run contributes none).
    pub latency_n: f64,
}

impl Stat {
    fn record(&mut self, correct: bool, gap_ms: Option<f64>) {
        self.attempts += 1.0;
        if !correct {
            self.errors += 1.0;
        }
        if let Some(g) = gap_ms {
            self.latency_ms += g;
            self.latency_n += 1.0;
        }
    }

    fn merge(&mut self, other: &Stat) {
        self.attempts += other.attempts;
        self.errors += other.errors;
        self.latency_ms += other.latency_ms;
        self.latency_n += other.latency_n;
    }

    fn scale(&mut self, f: f64) {
        self.attempts *= f;
        self.errors *= f;
        self.latency_ms *= f;
        self.latency_n *= f;
    }

    pub fn error_rate(&self) -> f64 {
        if self.attempts <= 0.0 {
            0.0
        } else {
            self.errors / self.attempts
        }
    }

    pub fn mean_latency_ms(&self) -> f64 {
        if self.latency_n <= 0.0 {
            0.0
        } else {
            self.latency_ms / self.latency_n
        }
    }

    /// How much slower than the run's median this item is, as a multiple.
    /// 0.0 means at or above median pace.
    pub fn drag(&self, baseline_ms: f64) -> f64 {
        if baseline_ms < MIN_BASELINE_MS || self.latency_n <= 0.0 {
            return 0.0;
        }
        ((self.mean_latency_ms() / baseline_ms) - 1.0).clamp(0.0, DRAG_CAP)
    }

    /// The ranking heuristic. Failure first, slowness second, both damped
    /// until there is enough evidence to trust them.
    pub fn weakness(&self, baseline_ms: f64) -> f64 {
        if self.attempts <= 0.0 {
            return 0.0;
        }
        let confidence = self.attempts / (self.attempts + CONFIDENCE_K);
        (self.error_rate() + self.drag(baseline_ms) * DRAG_WEIGHT) * confidence
    }
}

/// One ranked trouble spot.
#[derive(Debug, Clone)]
pub struct Weak {
    pub item: String,
    pub kind: Kind,
    pub stat: Stat,
    pub score: f64,
}

/// Everything learned from a single run.
#[derive(Debug, Clone, Default)]
pub struct RunReport {
    pub keys: BTreeMap<String, Stat>,
    pub clusters: BTreeMap<String, Stat>,
    /// Median inter-keystroke gap for this run, in milliseconds. Median, not
    /// mean, so a couple of thinking pauses do not move the yardstick.
    pub baseline_ms: f64,
    /// Wrong keys pressed, corrections included.
    pub mistakes_made: usize,
    /// Wrong characters still standing at the end.
    pub mistakes_left: usize,
    pub backspaces: usize,
    /// Correct characters per second of the run, expressed as WPM.
    pub pace: Vec<f64>,
    /// Seconds into the run at which each mistake happened.
    pub error_seconds: Vec<f64>,
    /// `(meant, hit, times)`, worst first. A repeated substitution is the most
    /// actionable thing in the whole report: it names a specific finger going
    /// to a specific wrong place, which is fixable in a way that "you made
    /// four errors" is not.
    pub confusions: Vec<(char, char, usize)>,
}

impl RunReport {
    pub fn weaknesses(&self, n: usize) -> Vec<Weak> {
        rank(&self.keys, &self.clusters, self.baseline_ms, 2.0, n)
    }

    pub fn has_evidence(&self) -> bool {
        !self.keys.is_empty()
    }
}

/// Trouble spots accumulated across runs, persisted next to the config.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    pub runs: u32,
    pub keys: BTreeMap<String, Stat>,
    pub clusters: BTreeMap<String, Stat>,
    pub baseline_ms: f64,
}

impl Profile {
    pub fn path() -> Option<PathBuf> {
        Config::dir().map(|p| p.join("profile.json"))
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
        let Some(dir) = Config::dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        if let Some(p) = Self::path() {
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    /// Fold a finished run into the long-term picture.
    pub fn absorb(&mut self, r: &RunReport) {
        decay_into(&mut self.keys, &r.keys);
        decay_into(&mut self.clusters, &r.clusters);
        self.baseline_ms = if self.runs == 0 || self.baseline_ms <= 0.0 {
            r.baseline_ms
        } else {
            // Track the typist's pace as it changes, without letting one fast
            // or slow run redefine what "normal" means.
            self.baseline_ms * 0.7 + r.baseline_ms * 0.3
        };
        self.runs += 1;
    }

    pub fn weaknesses(&self, n: usize) -> Vec<Weak> {
        rank(&self.keys, &self.clusters, self.baseline_ms, 4.0, n)
    }

    /// Enough history for a reinforcement drill to be built from something
    /// other than noise.
    pub fn is_trained(&self) -> bool {
        self.runs > 0 && !self.weaknesses(1).is_empty()
    }
}

fn decay_into(dst: &mut BTreeMap<String, Stat>, src: &BTreeMap<String, Stat>) {
    for s in dst.values_mut() {
        s.scale(DECAY);
    }
    for (k, v) in src {
        dst.entry(k.clone()).or_default().merge(v);
    }
    dst.retain(|_, s| s.attempts >= PRUNE_BELOW);
}

fn rank(
    keys: &BTreeMap<String, Stat>,
    clusters: &BTreeMap<String, Stat>,
    baseline_ms: f64,
    min_attempts: f64,
    n: usize,
) -> Vec<Weak> {
    let mut out: Vec<Weak> = Vec::new();
    let mut push = |item: &String, stat: &Stat, kind: Kind| {
        if stat.attempts < min_attempts {
            return;
        }
        let score = stat.weakness(baseline_ms);
        // Below this an item is just ordinary typing, not a weakness.
        if score < 0.03 {
            return;
        }
        out.push(Weak {
            item: item.clone(),
            kind,
            stat: *stat,
            score,
        });
    };
    for (k, s) in clusters {
        push(k, s, Kind::Cluster);
    }
    for (k, s) in keys {
        push(k, s, Kind::Key);
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(n);
    out
}

/// Read a finished (or in-flight) run — from any exercise mode — and produce
/// its diagnosis. The mode hands over a [`RunInput`]: a flat character target,
/// the keystroke events indexed into it, and the totals the events alone
/// cannot carry. Segmentation, attribution and ranking neither know nor care
/// whether the run was a passage, a word bag or a sudden death.
pub fn analyse(run: RunInput) -> RunReport {
    let seg = segment(run.target);
    let mut keys: BTreeMap<String, Stat> = BTreeMap::new();
    let mut clusters: BTreeMap<String, Stat> = BTreeMap::new();
    let mut gaps: Vec<f64> = Vec::new();
    let mut error_seconds: Vec<f64> = Vec::new();
    let mut confusions: BTreeMap<(char, char), usize> = BTreeMap::new();

    let secs = run.elapsed.as_secs_f64().ceil().max(1.0) as usize;
    let mut correct_per_second = vec![0.0f64; secs];

    for ev in run.events {
        let gap_ms = ev.gap.map(|g| g.as_secs_f64() * 1000.0);
        if let Some(g) = gap_ms {
            gaps.push(g);
        }

        keys.entry(ev.expected.to_string())
            .or_default()
            .record(ev.correct, gap_ms);

        if let Some(Some(cid)) = seg.cluster_of.get(ev.index) {
            let name = &seg.clusters[*cid];
            // Single letters are already covered by the key table; a cluster
            // is only worth drilling once it is a motor run.
            if name.chars().count() >= 2 {
                clusters
                    .entry(name.clone())
                    .or_default()
                    .record(ev.correct, gap_ms);
            }
        }

        if ev.correct {
            let bucket = ev.at.as_secs_f64().floor() as usize;
            if bucket < correct_per_second.len() {
                correct_per_second[bucket] += 1.0;
            }
        } else {
            error_seconds.push(ev.at.as_secs_f64());
            *confusions.entry((ev.expected, ev.typed)).or_default() += 1;
        }
    }

    let mut confusions: Vec<(char, char, usize)> = confusions
        .into_iter()
        .map(|((e, t), n)| (e, t, n))
        .collect();
    confusions.sort_by(|a, b| b.2.cmp(&a.2));

    RunReport {
        keys,
        clusters,
        baseline_ms: median(&mut gaps),
        mistakes_made: run.events.iter().filter(|e| !e.correct).count(),
        mistakes_left: run.mistakes_left,
        backspaces: run.backspaces,
        pace: correct_per_second
            .into_iter()
            .map(|c| c / 5.0 * 60.0)
            .collect(),
        error_seconds,
        confusions,
    }
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    if v.len().is_multiple_of(2) {
        (v[mid - 1] + v[mid]) / 2.0
    } else {
        v[mid]
    }
}

/// A passage cut into syllables, with a lookup from character position back to
/// the syllable that character belongs to.
pub struct Segmentation {
    /// One entry per character of the target. `None` for spaces and
    /// punctuation, which belong to no syllable.
    pub cluster_of: Vec<Option<usize>>,
    pub clusters: Vec<String>,
}

/// Cut a passage into syllables and index it by character position.
pub fn segment(target: &[char]) -> Segmentation {
    let mut cluster_of: Vec<Option<usize>> = vec![None; target.len()];
    let mut clusters: Vec<String> = Vec::new();

    let mut i = 0;
    while i < target.len() {
        if !target[i].is_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < target.len() && target[i].is_alphabetic() {
            i += 1;
        }
        let word: String = target[start..i].iter().collect::<String>().to_lowercase();
        // Case folding is 1:1 for the Latin alphabet these passages use;
        // anything else would break the index mapping, so it is left alone.
        if word.chars().count() != i - start {
            continue;
        }
        let mut pos = start;
        for syl in syllables(&word) {
            let len = syl.chars().count();
            let id = clusters.len();
            clusters.push(syl);
            for slot in cluster_of.iter_mut().skip(pos).take(len) {
                *slot = Some(id);
            }
            pos += len;
        }
    }

    Segmentation {
        cluster_of,
        clusters,
    }
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// Split a lowercase word into syllable-ish motor runs.
///
/// This is deliberately not a dictionary hyphenator. It applies the two rules
/// that matter for typing — one consonant between vowels opens the next run
/// (`ta-ken`), two or more split between them (`win-dow`) — and accepts that
/// `table` comes out as `tab|le`. The hands are learning the key sequence, not
/// the lexicography, and both halves of that split are still real motor runs.
pub fn syllables(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() <= 3 {
        return vec![word.to_string()];
    }

    // Maximal runs of vowels.
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if is_vowel(chars[i]) {
            let s = i;
            while i < chars.len() && is_vowel(chars[i]) {
                i += 1;
            }
            groups.push((s, i));
        } else {
            i += 1;
        }
    }
    if groups.len() < 2 {
        return vec![word.to_string()];
    }

    let mut cuts: Vec<usize> = Vec::new();
    for w in groups.windows(2) {
        let end_a = w[0].1;
        let start_b = w[1].0;
        let consonants = start_b.saturating_sub(end_a);
        let cut = match consonants {
            0 | 1 => end_a, // v-cv
            _ => end_a + 1, // vc-cv
        };
        if cut > 0 && cut < chars.len() && cuts.last() != Some(&cut) {
            cuts.push(cut);
        }
    }

    let mut out: Vec<String> = Vec::new();
    let mut prev = 0;
    for c in cuts.iter().copied().chain(std::iter::once(chars.len())) {
        if c > prev {
            out.push(chars[prev..c].iter().collect());
            prev = c;
        }
    }
    if out.is_empty() {
        vec![word.to_string()]
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drill::{Drill, Timing};
    use crate::kpi::Kpis;

    fn run(target: &str, typed: &str) -> Drill {
        let mut d = Drill::new(target, Timing::Forward);
        for c in typed.chars() {
            d.push(c);
        }
        d
    }

    fn input(d: &Drill) -> RunInput<'_> {
        RunInput {
            target: &d.target,
            events: &d.events,
            elapsed: d.elapsed(),
            mistakes_left: d.wrong_chars(),
            backspaces: d.backspaces,
        }
    }

    #[test]
    fn syllables_split_between_double_consonants() {
        assert_eq!(syllables("window"), vec!["win", "dow"]);
        assert_eq!(syllables("winter"), vec!["win", "ter"]);
    }

    #[test]
    fn syllables_open_before_a_single_consonant() {
        assert_eq!(syllables("token"), vec!["to", "ken"]);
    }

    #[test]
    fn short_words_are_left_whole() {
        assert_eq!(syllables("the"), vec!["the"]);
        assert_eq!(syllables("cat"), vec!["cat"]);
    }

    #[test]
    fn syllables_always_reassemble_into_the_word() {
        for w in ["harbor", "library", "meadow", "afternoon", "generations"] {
            assert_eq!(syllables(w).concat(), w, "{w} did not round-trip");
        }
    }

    #[test]
    fn segmentation_covers_letters_and_skips_punctuation() {
        let target: Vec<char> = "the window.".chars().collect();
        let seg = segment(&target);
        assert!(seg.cluster_of[0].is_some()); // 't'
        assert!(seg.cluster_of[3].is_none()); // space
        assert!(seg.cluster_of[10].is_none()); // '.'
                                               // "win" and "dow" are distinct clusters.
        assert_ne!(seg.cluster_of[4], seg.cluster_of[7]);
    }

    #[test]
    fn errors_are_attributed_to_the_key_that_failed() {
        let d = run("winter", "wonter");
        let r = analyse(input(&d));
        assert_eq!(r.keys["i"].errors, 1.0);
        assert_eq!(r.keys["w"].errors, 0.0);
    }

    #[test]
    fn errors_are_attributed_to_the_syllable_that_failed() {
        let d = run("window", "windaw");
        let r = analyse(input(&d));
        assert_eq!(r.clusters["dow"].errors, 1.0);
        assert_eq!(r.clusters["win"].errors, 0.0);
    }

    #[test]
    fn a_corrected_mistake_still_counts_against_the_diagnosis() {
        let mut d = Drill::new("winter", Timing::Forward);
        for c in "wo".chars() {
            d.push(c);
        }
        d.backspace();
        for c in "inter".chars() {
            d.push(c);
        }
        // Score forgives it...
        assert_eq!(d.wrong_chars(), 0);
        // ...diagnosis does not.
        assert_eq!(d.mistakes_made(), 1);
        let r = analyse(input(&d));
        assert_eq!(r.keys["i"].errors, 1.0);
        assert_eq!(r.mistakes_left, 0);
        assert_eq!(r.backspaces, 1);
    }

    #[test]
    fn a_repeated_substitution_is_named() {
        let d = run("winter winter", "wonter wonter");
        let r = analyse(input(&d));
        assert_eq!(r.confusions[0], ('i', 'o', 2));
    }

    #[test]
    fn weakness_ranks_failure_above_slowness() {
        let mut failing = Stat::default();
        for _ in 0..10 {
            failing.record(false, Some(200.0));
        }
        let mut slow = Stat::default();
        for _ in 0..10 {
            slow.record(true, Some(600.0));
        }
        assert!(failing.weakness(200.0) > slow.weakness(200.0));
        // But a slow-yet-accurate key is still flagged.
        assert!(slow.weakness(200.0) > 0.0);
    }

    #[test]
    fn thin_evidence_is_damped() {
        let mut thin = Stat::default();
        thin.record(false, Some(200.0));
        let mut thick = Stat::default();
        for _ in 0..20 {
            thick.record(false, Some(200.0));
        }
        // Same 100% error rate, very different confidence.
        assert!(thick.weakness(200.0) > thin.weakness(200.0) * 2.0);
    }

    #[test]
    fn a_clean_fast_run_reports_no_weaknesses() {
        let d = run(
            "the quick brown fox jumps over it",
            "the quick brown fox jumps over it",
        );
        let r = analyse(input(&d));
        assert!(r.weaknesses(5).is_empty());
    }

    #[test]
    fn profile_decays_old_evidence_and_prunes_what_is_fixed() {
        let mut p = Profile::default();
        let bad = analyse(input(&run("window", "windaw")));
        p.absorb(&bad);
        let first = p.clusters["dow"].errors;
        assert!(first > 0.0);

        let clean = analyse(input(&run("window", "window")));
        for _ in 0..12 {
            p.absorb(&clean);
        }
        // Twelve clean runs later, the old failure has faded out of the way.
        assert!(p.clusters["dow"].errors < first * 0.2);
        assert_eq!(p.runs, 13);
    }

    #[test]
    fn pace_trace_has_one_bucket_per_second_of_the_run() {
        let d = run("hello", "hello");
        let r = analyse(input(&d));
        assert!(!r.pace.is_empty());
        assert!(r.pace.iter().all(|v| v.is_finite()));
    }
}
