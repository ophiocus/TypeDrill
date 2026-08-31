//! The exercise library: every drill the app can run, and every time you have
//! run it.
//!
//! An exercise is a *durable thing*, not a passage that scrolls past once. It
//! has an id, a title, the exact text, and the full list of attempts against
//! it. That makes three things possible that a one-shot passage cannot do:
//!
//!   * **retrieve** — the reinforcement drill built from last week's failures
//!     is still there next week, byte for byte;
//!   * **re-run** — the same text, so two times are actually comparable;
//!   * **compare** — a completion time only means something against your own
//!     previous completion time on the same text.
//!
//! Fixed exercises come from [`crate::catalogue`] and are refreshed from it on
//! every load, so a new release can improve the wording of a drill without
//! throwing away the times recorded against it. Generated exercises are keyed
//! by a hash of their text, so regenerating an identical reinforcement drill
//! lands on the existing record rather than starting a fresh, empty one.

use crate::catalogue::{self, Group};
use crate::config::Config;
use crate::session::Mode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where an exercise came from. Kept separate from the catalogue's `Group`
/// because a generated drill has no catalogue entry to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// Assessment-register prose from the catalogue.
    Prose,
    /// A key-placement drill from the catalogue.
    Placement,
    /// Built from this typist's own recorded weaknesses.
    Reinforcement,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Origin::Prose => "Assessment prose",
            Origin::Placement => "Key placement",
            Origin::Reinforcement => "Reinforcement",
        }
    }

    fn from_group(g: Group) -> Self {
        match g {
            Group::Prose => Origin::Prose,
            Group::Placement => Origin::Placement,
        }
    }
}

/// One recorded run of one exercise.
///
/// `seconds` is always the wall time of the run. `completed` says whether the
/// passage was actually finished — only a completed attempt has a *completion
/// time*, and only completed attempts are eligible for a personal best. An
/// abandoned run is still stored, because "I bailed out at 40%" is history
/// worth having, but it never becomes a record.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Attempt {
    /// Unix seconds. Zero if the clock was unreadable, which is not fatal.
    pub at: u64,
    /// Which exercise mode produced this attempt. Times are only comparable
    /// within a mode — a word bag skips every space a passage copy types —
    /// so records are tracked per mode. Attempts recorded before modes
    /// existed were all passage copies, which is what the default says.
    #[serde(default)]
    pub mode: Mode,
    pub seconds: f64,
    pub completed: bool,
    pub net_wpm: f64,
    pub accuracy: f64,
    pub errors: usize,
    /// Characters actually typed, so a partial run can report how far it got.
    pub typed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exercise {
    pub id: String,
    pub title: String,
    pub focus: String,
    pub origin: Origin,
    pub text: String,
    /// Unix seconds at first creation. Fixed exercises keep the moment the
    /// library first saw them, which is close enough to "install time".
    pub created: u64,
    #[serde(default)]
    pub attempts: Vec<Attempt>,
}

impl Exercise {
    pub fn chars(&self) -> usize {
        self.text.chars().count()
    }

    pub fn runs(&self) -> usize {
        self.attempts.len()
    }

    /// Fastest completed run in the given mode. Incomplete runs never hold
    /// a record, and neither does another mode's run: the work differs.
    pub fn best_for(&self, mode: Mode) -> Option<&Attempt> {
        self.attempts
            .iter()
            .filter(|a| a.completed && a.mode == mode)
            .min_by(|a, b| a.seconds.total_cmp(&b.seconds))
    }

    pub fn last(&self) -> Option<&Attempt> {
        self.attempts.last()
    }

    pub fn completions_for(&self, mode: Mode) -> usize {
        self.attempts
            .iter()
            .filter(|a| a.completed && a.mode == mode)
            .count()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub exercises: Vec<Exercise>,
}

impl Library {
    pub fn path() -> Option<PathBuf> {
        Config::dir().map(|p| p.join("library.json"))
    }

    /// Load from disk and reconcile against the catalogue. A catalogue entry
    /// that is missing is added; one that exists keeps its attempts but takes
    /// the current title, focus and text, so shipping a better version of a
    /// drill does not orphan its history.
    pub fn load() -> Self {
        let stored: Self = Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut lib = stored;
        lib.sync_catalogue();
        lib
    }

    /// Build a library with no disk involvement. `load` already degrades to
    /// this when no config directory can be resolved; the tests want it
    /// without the ambient filesystem.
    #[cfg(test)]
    pub fn fresh() -> Self {
        let mut lib = Self::default();
        lib.sync_catalogue();
        lib
    }

    fn sync_catalogue(&mut self) {
        let now = now_secs();
        let mut ordered: Vec<Exercise> = Vec::with_capacity(self.exercises.len());

        for entry in catalogue::entries() {
            match self.exercises.iter().position(|e| e.id == entry.id) {
                Some(i) => {
                    let mut ex = self.exercises.remove(i);
                    ex.title = entry.title.to_string();
                    ex.focus = entry.focus.to_string();
                    ex.text = entry.text.to_string();
                    ex.origin = Origin::from_group(entry.group);
                    ordered.push(ex);
                }
                None => ordered.push(Exercise {
                    id: entry.id.to_string(),
                    title: entry.title.to_string(),
                    focus: entry.focus.to_string(),
                    origin: Origin::from_group(entry.group),
                    text: entry.text.to_string(),
                    created: now,
                    attempts: Vec::new(),
                }),
            }
        }

        // Anything left is generated. Newest first — a reinforcement drill is
        // most interesting the week it was built.
        let mut generated: Vec<Exercise> = std::mem::take(&mut self.exercises);
        generated.sort_by(|a, b| b.created.cmp(&a.created));
        ordered.extend(generated);

        self.exercises = ordered;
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

    pub fn get(&self, id: &str) -> Option<&Exercise> {
        self.exercises.iter().find(|e| e.id == id)
    }

    pub fn first_id(&self) -> Option<String> {
        self.exercises.first().map(|e| e.id.clone())
    }

    /// The next exercise of the same origin, wrapping. Cycling from a prose
    /// passage into a symbol drill would be a surprise, not a convenience.
    pub fn next_in_group(&self, id: &str) -> Option<String> {
        let here = self.exercises.iter().position(|e| e.id == id)?;
        let origin = self.exercises[here].origin;
        let n = self.exercises.len();
        (1..=n)
            .map(|step| &self.exercises[(here + step) % n])
            .find(|e| e.origin == origin)
            .map(|e| e.id.clone())
    }

    /// Store a generated drill, or find the one that already holds this exact
    /// text. Returns the id to run. Identical text means identical exercise —
    /// that is the whole point, otherwise the times never accumulate.
    pub fn upsert_generated(&mut self, title: &str, focus: &str, text: &str) -> String {
        let id = generated_id(text);
        if let Some(ex) = self.exercises.iter_mut().find(|e| e.id == id) {
            // Refresh the human-readable part; the text is what the id is
            // built from, so it cannot have drifted.
            ex.title = title.to_string();
            ex.focus = focus.to_string();
            return id;
        }
        let ex = Exercise {
            id: id.clone(),
            title: title.to_string(),
            focus: focus.to_string(),
            origin: Origin::Reinforcement,
            text: text.to_string(),
            created: now_secs(),
            attempts: Vec::new(),
        };
        // Generated drills live after the catalogue, newest first.
        let at = self
            .exercises
            .iter()
            .position(|e| e.origin == Origin::Reinforcement)
            .unwrap_or(self.exercises.len());
        self.exercises.insert(at, ex);
        id
    }

    /// Record one attempt. Returns the personal best *in that attempt's
    /// mode* from before this attempt, so the caller can say "1.8 seconds
    /// off your record" without snapshotting anything itself.
    pub fn record(&mut self, id: &str, attempt: Attempt) -> Option<f64> {
        let ex = self.exercises.iter_mut().find(|e| e.id == id)?;
        let previous_best = ex.best_for(attempt.mode).map(|a| a.seconds);
        ex.attempts.push(attempt);
        previous_best
    }

    pub fn forget_attempts(&mut self) {
        for e in &mut self.exercises {
            e.attempts.clear();
        }
    }

    /// Drop generated drills that were never completed. Reinforcement drills
    /// accumulate quickly and an untouched one is clutter, not history.
    pub fn prune_untouched_generated(&mut self) {
        self.exercises
            .retain(|e| e.origin != Origin::Reinforcement || !e.attempts.is_empty());
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// FNV-1a over the text, hex encoded. Deliberately not a cryptographic hash —
/// it only has to make identical drills collide and different drills not.
fn generated_id(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("gen-{h:016x}")
}

/// "just now", "6 minutes ago", "3 days ago". Enough to place a run in time
/// without dragging in a date library for one line of UI.
pub fn ago(then: u64) -> String {
    if then == 0 {
        return "at some point".into();
    }
    let now = now_secs();
    let d = now.saturating_sub(then);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => {
            let h = d / 3600;
            format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
        }
        _ => {
            let days = d / 86_400;
            format!("{days} day{} ago", if days == 1 { "" } else { "s" })
        }
    }
}

/// Completion times are the headline number now, so they get a consistent
/// shape: sub-minute in seconds, past that in minutes and seconds.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--".into();
    }
    if seconds < 60.0 {
        format!("{seconds:.1}s")
    } else {
        let m = (seconds / 60.0).floor();
        let s = seconds - m * 60.0;
        format!("{m:.0}m {s:04.1}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(seconds: f64, completed: bool) -> Attempt {
        Attempt {
            at: 1_700_000_000,
            mode: Mode::Passage,
            seconds,
            completed,
            net_wpm: 50.0,
            accuracy: 98.0,
            errors: 1,
            typed: 400,
        }
    }

    #[test]
    fn a_fresh_library_holds_every_catalogue_exercise() {
        let lib = Library::fresh();
        assert_eq!(lib.exercises.len(), catalogue::entries().len());
        for e in catalogue::entries() {
            let stored = lib.get(e.id).expect("catalogue entry missing from library");
            assert_eq!(stored.text, e.text);
            assert!(stored.attempts.is_empty());
        }
    }

    #[test]
    fn reconciling_keeps_attempts_but_takes_the_new_text() {
        let mut lib = Library::fresh();
        let id = catalogue::entries()[0].id.to_string();
        lib.record(&id, attempt(42.0, true));
        // Simulate a release that reworded the drill.
        lib.get_mut_for_test(&id).text = "stale text".into();
        lib.sync_catalogue();
        let ex = lib.get(&id).unwrap();
        assert_eq!(ex.runs(), 1, "history was lost on catalogue refresh");
        assert_eq!(ex.text, catalogue::entries()[0].text);
    }

    #[test]
    fn the_same_generated_text_maps_to_the_same_exercise() {
        let mut lib = Library::fresh();
        let a = lib.upsert_generated("Weak spots", "dow, ter", "dow dow ter ter");
        let b = lib.upsert_generated("Weak spots", "dow, ter", "dow dow ter ter");
        assert_eq!(a, b);
        assert_eq!(
            lib.exercises
                .iter()
                .filter(|e| e.origin == Origin::Reinforcement)
                .count(),
            1
        );
    }

    #[test]
    fn different_generated_text_makes_a_different_exercise() {
        let mut lib = Library::fresh();
        let a = lib.upsert_generated("A", "x", "dow dow ter ter");
        let b = lib.upsert_generated("B", "y", "win win str str");
        assert_ne!(a, b);
    }

    #[test]
    fn a_generated_drill_survives_a_reload_cycle() {
        let mut lib = Library::fresh();
        let id = lib.upsert_generated("Weak spots", "dow", "dow dow dow dow");
        lib.record(&id, attempt(31.5, true));
        // Round-trip through the serialised form, then reconcile as load does.
        let json = serde_json::to_string(&lib).unwrap();
        let mut back: Library = serde_json::from_str(&json).unwrap();
        back.sync_catalogue();
        let ex = back.get(&id).expect("generated drill did not survive");
        assert_eq!(ex.text, "dow dow dow dow");
        assert_eq!(ex.best_for(Mode::Passage).unwrap().seconds, 31.5);
    }

    #[test]
    fn only_completed_attempts_can_hold_the_record() {
        let mut lib = Library::fresh();
        let id = catalogue::entries()[0].id.to_string();
        lib.record(&id, attempt(90.0, true));
        lib.record(&id, attempt(5.0, false)); // bailed out after five seconds
        let ex = lib.get(&id).unwrap();
        assert_eq!(ex.runs(), 2);
        assert_eq!(ex.completions_for(Mode::Passage), 1);
        assert_eq!(ex.best_for(Mode::Passage).unwrap().seconds, 90.0);
    }

    #[test]
    fn record_reports_the_best_from_before_this_attempt() {
        let mut lib = Library::fresh();
        let id = catalogue::entries()[0].id.to_string();
        assert_eq!(lib.record(&id, attempt(60.0, true)), None);
        assert_eq!(lib.record(&id, attempt(55.0, true)), Some(60.0));
        assert_eq!(lib.record(&id, attempt(58.0, true)), Some(55.0));
        assert_eq!(
            lib.get(&id)
                .unwrap()
                .best_for(Mode::Passage)
                .unwrap()
                .seconds,
            55.0
        );
    }

    #[test]
    fn next_in_group_stays_inside_its_own_origin_and_wraps() {
        let lib = Library::fresh();
        let first_prose = lib
            .exercises
            .iter()
            .find(|e| e.origin == Origin::Prose)
            .unwrap()
            .id
            .clone();
        let mut id = first_prose.clone();
        let count = lib
            .exercises
            .iter()
            .filter(|e| e.origin == Origin::Prose)
            .count();
        for _ in 0..count {
            id = lib.next_in_group(&id).unwrap();
            assert_eq!(lib.get(&id).unwrap().origin, Origin::Prose);
        }
        assert_eq!(id, first_prose, "cycling the group did not wrap");
    }

    #[test]
    fn pruning_drops_generated_drills_that_were_never_run() {
        let mut lib = Library::fresh();
        let kept = lib.upsert_generated("kept", "x", "aaa bbb");
        let dropped = lib.upsert_generated("dropped", "y", "ccc ddd");
        lib.record(&kept, attempt(20.0, true));
        lib.prune_untouched_generated();
        assert!(lib.get(&kept).is_some());
        assert!(lib.get(&dropped).is_none());
        // Catalogue exercises are never pruned, run or not.
        assert!(lib.get(catalogue::entries()[0].id).is_some());
    }

    #[test]
    fn times_are_formatted_readably_on_both_sides_of_a_minute() {
        assert_eq!(format_time(9.04), "9.0s");
        assert_eq!(format_time(59.99), "60.0s");
        assert_eq!(format_time(61.5), "1m 01.5s");
        assert_eq!(format_time(125.0), "2m 05.0s");
        assert_eq!(format_time(f64::NAN), "--");
    }

    impl Library {
        fn get_mut_for_test(&mut self, id: &str) -> &mut Exercise {
            self.exercises.iter_mut().find(|e| e.id == id).unwrap()
        }
    }
}
