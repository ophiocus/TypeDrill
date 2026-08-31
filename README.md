<p align="center">
  <img src="assets/banner.jpg" alt="TypeDrill" width="100%"/>
</p>

# TypeDrill

A private typing trainer that scores you the way an employment assessment
does, then tells you *which* keys cost you the score and builds an exercise out
of them. Every exercise is stored, re-runnable, and timed against your own
previous time on the same text. Runs offline. Nothing leaves the machine.

Bootstrapped from `rust-skeleton`.

## Timing: forward, not against a clock

**The clock counts up and the run ends when you finish the passage.** The
completion time is the score.

That is the whole point of storing the exercises. A countdown stops you
mid-passage at an arbitrary place, so two "60-second runs" are two different
amounts of work and the only thing left to compare is a rate. A forward-timed
run on a fixed, stored text is the same work every time, so `41.2s` against
last week's `47.9s` is a real measurement of a real improvement.

An unfinished run is still recorded — bailing out at 40% is history worth
having — but it never holds a record. Only a completed run has a completion
time.

**Timing → Countdown** puts the old behaviour back: 30, 60 or 120 seconds,
assessment style. It is kept because a real assessment *is* a countdown and a
practice run that does not resemble the test is worth less on the day. It is a
mode you choose, not the mode you live in.

## Exercise modes

Any exercise in the library can be run in any of three modes — the mode is a
run style applied to the stored text, and records are kept **per mode**,
because a word bag types no spaces and its times are not comparable to a
passage's.

- **Passage copy** — copy the text as written, corrections allowed. The
  original exercise.
- **Bag of words** — one word at a time in big type; type it correctly in
  full to reveal the next. The word *set* is fixed per exercise so the work
  is constant and times stay comparable; only the order shuffles per run, so
  the hands cannot learn the sequence instead of the words. No read-ahead —
  the eyes get the motor run and nothing else.
- **Sudden death** — the first wrong keystroke ends the run where it
  happened. Only a perfect copy completes. Accuracy discipline, distilled.

Under the hood the KPIs are a trait: each mode implements the primitives
(what was typed, what was correct, how long it took) and net WPM, gross WPM
and accuracy are computed once, from those primitives, under the standard
convention. A mode cannot have its own opinion about what a WPM is. The
diagnosis is equally mode-agnostic — every mode logs the same keystroke
events, so the weak-spot profile learns from word bags and sudden deaths
exactly as it does from passages.

## Scoring

The standard convention, so the rate numbers stay comparable to a real
assessment:

| | |
| --- | --- |
| word | 5 characters, spaces included |
| gross WPM | `(characters typed / 5) / minutes` |
| net WPM | `(correct characters / 5) / minutes` |
| accuracy | `correct / typed` |

The clock starts on the first keystroke, not when the screen loads. Backspace
is allowed and a correction scores as correct — the same as the real thing.

## The exercise library

**Drill → Exercise library…** lists everything, grouped, with the number of
runs, the best completion time, and when it was last attempted. Click *Run* on
any row.

Everything lives in `%APPDATA%\TypeDrill\library.json`: the exact text, and
every attempt against it — time, whether it completed, net WPM, accuracy,
errors. Three groups:

- **Assessment prose** — eight ordinary passages in the register the real
  assessments use. The only group the reinforcement generator draws vocabulary
  from, because the point is to type English faster.
- **Key placement** — fifteen constructed drills, below.
- **Reinforcement** — generated from your own failures, and *kept*. The drill
  built from last week's weak spots is still there next week, byte for byte,
  so its times accumulate.

Generated drills are keyed by a hash of their text, so regenerating an
identical drill lands on the existing record instead of starting a fresh empty
one. Catalogue exercises are refreshed from the code on every launch — a
release can improve the wording of a drill without orphaning the times
recorded against it.

## Key placement drills

Fifteen drills, each aimed at one geography problem rather than at prose. A
tutor's word run is the honest shape for training a placement, the same way
the reinforcement drills are ladders rather than paragraphs.

| Drill | What it attacks |
| --- | --- |
| Home row anchors | `asdf jkl;` — the keys every other reach returns to |
| Top row reaches | `qwertyuiop`, including runs that never leave that row |
| Bottom row reaches | `zxcvbnm` — the row fingers curl down to and rush |
| Same-finger collisions | `ed de`, `un nu`, `ol lo`, `ik ki`, `ce ec` |
| Pinky load | `q a z p` and the punctuation column |
| Index stretches | `t y g h b n` — the sideways reaches |
| Shift discipline | capitals with the opposite pinky, acronyms, proper nouns |
| Punctuation run | `, . ; : ' " ? ! - ( )` |
| Number row | `0`–`9` in invoices, phone numbers, dates, times |
| Shifted symbols | `! @ # $ % & * ( ) _ +` |
| Awkward clusters | `ght tch scr spl thr nth mpt xtr ngth` |
| Double letters | the key you press twice and register once |
| Alternating hands | words that hand off left-right nearly every letter |
| Left hand alone | `qwert asdfg zxcvb` only — finds fingers that coast |
| Right hand alone | `yuiop hjkl; nm` only |
| Mixed case and separators | `camelCase`, `snake_case`, hyphens, slashes |

The two one-hand drills are enforced by a test: every word is checked against
its half of the keyboard, so a leak like `swept` (that `p` is a right-hand key)
fails the build rather than quietly weakening the exercise.

The prose bank also carries two passages written to load the hard reaches
inside ordinary sentences — one dense in `ght`/`thr`/`str`, one carrying
numbers, dates and capitals in the flow of a paragraph — because a reach you
can only make in a word list is not a reach you have fixed.

## Diagnosis

Every keystroke is recorded with the character it was aimed at and the gap
since the previous one. Two signals come out of that:

- **failure** — wrong keys, *including the ones you backspaced away*. Those
  cost you time without costing you score, so the scoreboard forgives them and
  the diagnosis does not.
- **drag** — how far off your own median pace a key ran. A letter you always
  get right but always stall on is a real weakness and no error count finds it.

Both are attributed twice: to the individual key, and to the **syllable** it
sits in. Hands do not learn letters, they learn motor runs — `str`, `tion`,
`ght` are the units that get faster with practice.

Ranking is `error_rate + 0.35 × drag`, damped by `attempts / (attempts + 3)` so
one fluke on a rare letter cannot outrank a real pattern. Inter-keystroke gaps
are capped at 1200 ms: past that you paused, you did not type slowly.

The results screen also shows the run second by second — the fast opening, the
mid-run stall, the cluster of errors when the hands got ahead of the eyes —
with a tick wherever a mistake landed, plus your most repeated substitution
("you meant `i` and hit `o`, three times"), which is the most fixable thing in
the whole report. Under it sits your last six runs of the same exercise, so the
trend is on the same screen as the diagnosis.

## Reinforcement drills

**Drill → Drill my weak spots** generates a passage from the syllables that
keep failing, in three stages — the same shape a music teacher uses on a
difficult bar:

1. **Ladder** — each weak syllable four times in a row. Pure repetition.
2. **Interleave** — weak syllables alternated, so the hand has to switch into
   and out of the shape instead of settling into one groove.
3. **In words** — real words from the prose bank containing the syllable,
   because the point is to type English faster, not syllables.

Stages 2 and 3 repeat until the passage reaches the requested length
(**Timing → Generated drill length**: ~240, ~460 or ~900 characters).

When the diagnosis blames a single key it is drilled inside a syllable that
contains it, not alone. Capitals and punctuation are the exception — those are
a reach, not a run, so they get drilled as themselves.

A clean run generates nothing, and says so. There is no filler.

## Training history

Weak spots accumulate in `%APPDATA%\TypeDrill\profile.json` across runs, so a
weakness that shows up repeatedly outranks one bad moment. Each new run decays
the old evidence to 85%, which means **a weakness you have actually fixed fades
out of the training set** instead of haunting it forever. Runs shorter than 12
keystrokes are not folded in — an abort says nothing about your typing.

View → *Show training history* to see the standing list.
Drill → *Forget my training history* to wipe it.
Drill → *Clear all recorded times* wipes the completion times but keeps the
exercises. Drill → *Remove unrun reinforcement drills* tidies generated drills
you never actually attempted.

## Files

| Path | Holds |
| --- | --- |
| `%APPDATA%\TypeDrill\config.json` | theme, timing mode, generated length, last exercise |
| `%APPDATA%\TypeDrill\library.json` | every exercise and every attempt against it |
| `%APPDATA%\TypeDrill\profile.json` | the decayed weak-spot profile |

## Build

```
cargo run           # debug, with a console for panics
cargo test          # 91 tests: scoring, timing, modes, diagnosis, library, catalogue
cargo clippy --all-targets
cargo build --release
scripts/build_msi.ps1
```
