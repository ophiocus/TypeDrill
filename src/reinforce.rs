//! Builds a practice passage out of the syllables that actually failed.
//!
//! The shape is deliberate, and it is the same shape a music teacher uses on a
//! difficult bar: isolate it, alternate it against its neighbour, then put it
//! back in context.
//!
//!   1. **Ladder** — each weak syllable four times in a row. Pure repetition,
//!      no thinking, the hand finds the shape.
//!   2. **Interleave** — weak syllables alternated in pairs, so the hand has to
//!      switch into and out of the shape instead of settling into one groove.
//!   3. **In words** — real words from the passage bank that contain the
//!      syllable, because the point is to type English faster, not syllables.
//!
//! Stages 2 and 3 repeat until the passage reaches the requested length.
//!
//! The result is a *stored* exercise, not a throwaway passage: the same weak
//! spots regenerate the same text, which is what makes two completion times on
//! a reinforcement drill mean anything.

use crate::analysis::{syllables, Kind, Weak};
use std::collections::BTreeMap;

/// Times each syllable is repeated in the opening ladder.
const LADDER_REPS: usize = 4;

/// Alternating pairs per interleave block. Kept low on purpose: with five
/// seeds this is already twenty tokens of syllable soup per round, and a drill
/// that is mostly soup stops resembling typing.
const INTERLEAVE_REPS: usize = 2;

/// Words offered per syllable per block, capped by how many the bank actually
/// has — repeating one word to hit a quota reads as a bug, not an exercise.
const WORDS_PER_SEED: usize = 3;

/// Most syllables one drill will train. Beyond this it stops being practice
/// and starts being a list.
pub const MAX_SEEDS: usize = 5;

/// Vocabulary for the "in words" stage. Drawn from the assessment prose only
/// — see [`crate::catalogue::prose_words`] — so a reinforcement drill puts the
/// weak syllable back into ordinary English rather than into the constructed
/// word runs the placement drills are made of.
fn corpus() -> Vec<String> {
    crate::catalogue::prose_words()
}

/// The most common syllable in the bank that contains this character. Used
/// when the diagnosis blames a single key: drilling `p` alone teaches nothing,
/// drilling `ap` and `per` teaches the reach in the context it fails in.
fn common_syllable_with(c: char, exclude: &[String]) -> Option<String> {
    let mut freq: BTreeMap<String, usize> = BTreeMap::new();
    for w in corpus() {
        for s in syllables(&w) {
            if s.chars().count() >= 2 && s.contains(c) && !exclude.contains(&s) {
                *freq.entry(s).or_default() += 1;
            }
        }
    }
    freq.into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(s, _)| s)
}

/// Turn a ranked weakness list into the syllables a drill should train.
pub fn seeds_from(weak: &[Weak], max: usize) -> Vec<String> {
    let mut seeds: Vec<String> = Vec::new();
    for w in weak {
        if seeds.len() >= max {
            break;
        }
        match w.kind {
            Kind::Cluster => {
                if !seeds.contains(&w.item) {
                    seeds.push(w.item.clone());
                }
            }
            Kind::Key => {
                let Some(c) = w.item.chars().next() else {
                    continue;
                };
                if c.is_alphabetic() && c.is_lowercase() {
                    // Already covered if some seed syllable contains it.
                    if seeds.iter().any(|s| s.contains(c)) {
                        continue;
                    }
                    if let Some(s) = common_syllable_with(c, &seeds) {
                        seeds.push(s);
                    }
                } else {
                    // Capitals and punctuation are a reach, not a run. Drill
                    // the key itself.
                    if !seeds.contains(&w.item) {
                        seeds.push(w.item.clone());
                    }
                }
            }
        }
    }
    seeds
}

/// Build a reinforcement passage. Returns `None` when there is nothing to
/// train — which is the honest answer to a clean run, not an excuse to
/// generate filler. `min_chars` comes from [`crate::config::Length`].
pub fn build(weak: &[Weak], min_chars: usize) -> Option<String> {
    let seeds = seeds_from(weak, MAX_SEEDS);
    if seeds.is_empty() {
        return None;
    }
    let words = corpus();

    let mut parts: Vec<String> = Vec::new();

    // 1. Ladder.
    for s in &seeds {
        for _ in 0..LADDER_REPS {
            parts.push(s.clone());
        }
    }

    // Who each seed alternates against. With one seed there is no neighbour,
    // so it alternates against a word that contains it — which is the same
    // switch-in, switch-out exercise with the context stage folded in.
    let partners: Vec<String> = (0..seeds.len())
        .map(|j| {
            if seeds.len() > 1 {
                seeds[(j + 1) % seeds.len()].clone()
            } else {
                words
                    .iter()
                    .find(|w| w.contains(seeds[j].as_str()) && *w != &seeds[j])
                    .cloned()
                    .unwrap_or_else(|| seeds[j].clone())
            }
        })
        .collect();

    // 2 and 3, repeated until the passage reaches the requested length.
    let mut round = 0usize;
    while len_of(&parts) < min_chars && round < 40 {
        let before = parts.len();

        // Interleave: pair each seed with its partner.
        for (j, a) in seeds.iter().enumerate() {
            let b = &partners[j];
            if a == b {
                continue;
            }
            for _ in 0..INTERLEAVE_REPS {
                parts.push(a.clone());
                parts.push(b.clone());
            }
        }
        // In words.
        for s in &seeds {
            let matching: Vec<&String> = words.iter().filter(|w| w.contains(s.as_str())).collect();
            if matching.is_empty() {
                continue;
            }
            let take = WORDS_PER_SEED.min(matching.len());
            for k in 0..take {
                let idx = (round * take + k) % matching.len();
                parts.push(matching[idx].clone());
            }
        }
        round += 1;
        if parts.len() == before {
            // Nothing left to add; a short honest drill beats a stalled loop.
            break;
        }
    }

    Some(parts.join(" "))
}

fn len_of(parts: &[String]) -> usize {
    if parts.is_empty() {
        0
    } else {
        parts.iter().map(|p| p.chars().count()).sum::<usize>() + parts.len() - 1
    }
}

/// A one-line description of what a generated drill is training, for the
/// library listing. Built from the seeds so two drills for different weak
/// spots do not read identically in the list.
pub fn describe(seeds: &[String]) -> String {
    if seeds.is_empty() {
        "your weak spots".to_string()
    } else {
        seeds.join(", ")
    }
}

/// Title for a generated drill. Names the seeds, because the library will
/// hold several and "which one was that" is the first question you ask.
pub fn title_for(seeds: &[String]) -> String {
    if seeds.is_empty() {
        "Reinforcement drill".to_string()
    } else {
        format!("Reinforcement: {}", seeds.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Stat;

    fn weak(item: &str, kind: Kind) -> Weak {
        Weak {
            item: item.to_string(),
            kind,
            stat: Stat::default(),
            score: 1.0,
        }
    }

    #[test]
    fn nothing_to_train_produces_no_drill() {
        assert!(build(&[], 300).is_none());
    }

    #[test]
    fn the_drill_contains_every_syllable_it_was_built_from() {
        let w = vec![weak("dow", Kind::Cluster), weak("ter", Kind::Cluster)];
        let p = build(&w, 300).unwrap();
        assert!(p.contains("dow"));
        assert!(p.contains("ter"));
    }

    #[test]
    fn the_drill_opens_with_a_ladder_of_the_worst_offender() {
        let w = vec![weak("dow", Kind::Cluster)];
        let p = build(&w, 300).unwrap();
        assert!(p.starts_with("dow dow dow dow"));
    }

    #[test]
    fn the_drill_is_long_enough_to_be_worth_timing() {
        let w = vec![weak("dow", Kind::Cluster), weak("str", Kind::Cluster)];
        for length in crate::config::Length::ALL {
            let want = length.chars();
            let p = build(&w, want).unwrap();
            assert!(
                p.chars().count() >= want,
                "{length:?} drill was {} chars, wanted {want}",
                p.chars().count()
            );
        }
    }

    #[test]
    fn a_generated_drill_is_titled_and_described_by_its_seeds() {
        let seeds = vec!["dow".to_string(), "ter".to_string()];
        assert_eq!(describe(&seeds), "dow, ter");
        assert!(title_for(&seeds).contains("dow"));
        assert_eq!(describe(&[]), "your weak spots");
    }

    #[test]
    fn the_drill_is_clean_typeable_text() {
        let w = vec![weak("win", Kind::Cluster), weak("p", Kind::Key)];
        let p = build(&w, 300).unwrap();
        assert!(!p.contains("  "), "double space in generated passage");
        assert!(!p.starts_with(' ') && !p.ends_with(' '));
        assert!(!p.contains('\n'));
    }

    #[test]
    fn the_drill_puts_the_syllable_back_into_real_words() {
        let w = vec![weak("win", Kind::Cluster)];
        let p = build(&w, 400).unwrap();
        // Something longer than the bare syllable must appear.
        assert!(
            p.split(' ').any(|t| t.contains("win") && t != "win"),
            "no real word carried the syllable: {p}"
        );
    }

    #[test]
    fn a_weak_single_key_is_trained_inside_a_syllable() {
        let seeds = seeds_from(&[weak("p", Kind::Key)], MAX_SEEDS);
        assert_eq!(seeds.len(), 1);
        assert!(seeds[0].contains('p'));
        assert!(
            seeds[0].chars().count() >= 2,
            "a lone key is not a motor run: {}",
            seeds[0]
        );
    }

    #[test]
    fn a_weak_capital_is_drilled_as_the_reach_it_is() {
        let seeds = seeds_from(&[weak("T", Kind::Key)], MAX_SEEDS);
        assert_eq!(seeds, vec!["T".to_string()]);
    }

    #[test]
    fn a_key_already_covered_by_a_weak_syllable_is_not_seeded_twice() {
        let seeds = seeds_from(
            &[weak("dow", Kind::Cluster), weak("d", Kind::Key)],
            MAX_SEEDS,
        );
        assert_eq!(seeds, vec!["dow".to_string()]);
    }

    #[test]
    fn seed_count_is_capped() {
        let w: Vec<Weak> = ["dow", "ter", "win", "str", "ght", "tion", "ing"]
            .iter()
            .map(|s| weak(s, Kind::Cluster))
            .collect();
        assert_eq!(seeds_from(&w, MAX_SEEDS).len(), MAX_SEEDS);
    }
}

