# Changelog

All notable changes to TypeDrill.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); this project tracks [Semantic Versioning](https://semver.org/) loosely (the v0.x series treats minor bumps as feature releases, patch bumps as fixes / polish).

## [Unreleased]

(Nothing yet.)

## [0.3.0] — 2026-08-30

The release that makes "exercise" mean more than "passage": modes are a first-class concept, KPIs are a shared contract every mode implements, and the passage copy becomes one mode among three.

### Added — exercise modes (`session.rs`, `kpi.rs`, `clock.rs`)

- **Mode menu**: Passage copy / Bag of words / Sudden death. Any library exercise runs in any mode — the mode is a run style applied to the stored text, so the library, its history and the reinforcement generator are untouched.
- **KPIs are a trait** (`kpi.rs`). Each mode implements the primitives — what was typed, what was correct, how long it took — and net WPM, gross WPM, accuracy and progress are *provided methods* computed once from those primitives under the 5-chars-per-word convention. A mode cannot have its own opinion about what a WPM is; the stats row, results screen and recorded attempts read `&dyn Kpis` and never a concrete mode.
- **The run clock is shared** (`clock.rs`): starts on the first keystroke, freezes exactly at a countdown's limit, caps inter-keystroke gaps, stays frozen once finished. Extracted from `Drill` so new modes cannot fork the subtle timing behaviour; `Drill` itself now runs on it, under its original tests.
- **Diagnosis is mode-agnostic**: `analyse()` now takes a `RunInput` — flat target, keystroke events, totals — so the weak-spot profile learns from word bags and sudden deaths exactly as from passages, and reinforcement drills train what *any* mode exposed.
- Attempts record their mode, and **records are per mode** — a word bag types no spaces, so its times are not comparable to a passage's. Legacy attempts load as passage copies. The results screen names the mode in the verdict ("New bag of words best…") and the history table gains a mode column.

### Added — Bag of words (`wordbag.rs`)

One word at a time, in 46pt type; type it correctly in full to reveal the next. No read-ahead — the eyes get the motor run and nothing else.

- The word *set* is fixed per exercise (distinct words drawn deterministically from its text, surrounding punctuation stripped, inner apostrophes and hyphens kept, ≥3 chars, capped at 24) so the total work is constant and completion times stay comparable. Only the *order* shuffles per run — dependency-free Fisher-Yates over an LCG — so the hands cannot learn the sequence instead of the words.
- Wrong characters stand until backspaced, exactly as in a passage; a full-but-wrong word accepts nothing further. Spaces are never typed, so they are not counted.
- Events index into the bag's flat joined target, so syllable attribution and the confusion table work across the whole bag — covered by a test that maps every event back into the flat target.

### Added — Sudden death (`strict.rs`)

The passage copy with no forgiveness: the first wrong keystroke ends the run where it happened, and only a perfect run completes. The results screen names the character the run died on. Deliberately a thin wrapper over `Drill` — target handling, events, clock and KPI arithmetic are all the inner drill's; the death is one `if`. It is the template for how cheap a mode should be when the shared pieces are pulled out properly.

### Internal

- 60 → 91 tests. The one-field input model drives every mode through a session "echo" contract: the field is diffed against what the mode says it should contain, which is how the same widget echoes a passage and clears on every word-bag reveal.

## [0.2.2] — 2026-08-30

### Fixed — focus lost on the first keystroke of a forward-timed run

The input field dropped keyboard focus the moment a forward-timed run started, and typing went nowhere until the field was clicked again.

Cause: the pace-projection line ("on this pace the passage finishes around…") only exists once something has been typed, and it renders above the input field. The field had no explicit ID, so egui derived one from widget order — the label popping in shifted that order, the field became a "different" widget, and focus (tracked by ID) evaporated. Countdown runs have no projection line, which is why only forward timing was affected.

- The field now carries an explicit `id_source`, so its identity no longer depends on what appears above it.
- The projection line renders from the start of a forward run, showing the character count and "the clock starts on your first keystroke" until there is a pace to project — so the layout no longer jumps under the typist's eyes at the worst possible moment.

## [0.2.1] — 2026-08-29

Findability and identity. No application code changed.

### Added — Start menu shortcut

The installer created a Desktop shortcut and a PATH entry, but nothing in the Start Menu Programs folder. The app therefore never appeared under Start › All apps and could not be pinned from there.

- `wix/main.wxs` gained a `StartMenuShortcut` component targeting `ProgramMenuFolder`, alongside the existing Desktop one. Verified against the built MSI's `Shortcut` table rather than assumed.
- Worth being precise about what this does and does not fix: the Desktop shortcut alone was already enough for Windows Search to find the app, because Search indexes the Desktop. What was actually missing was the app-list entry.

### Added — logo and application icon

- `assets/logo.png` — a 1024×1024 mark: a mechanical keycap with a mint keytop and a chevron cut into it, reading as both a keystroke and a forward sweep.
- `assets/icon.ico` rebuilt from it with seven sizes — 16, 24, 32, 48, 64, 128, 256. Windows selects the nearest available size rather than rescaling one bitmap, so shipping only a large frame is what makes an icon look soft in the taskbar and file lists.
- The outer corners are cut to transparency so the icon does not read as a black tile against a dark taskbar.

### Fixed

- The MSI's Description and both shortcut descriptions still read "Private one-minute typing speed drill", which stopped being true in 0.2.0 when the drill became forward-timed. It is the text Windows shows on shortcut hover and in file properties.

## [0.2.0] — 2026-08-28

The release that turns TypeDrill from a scoreboard into a trainer: drills are timed *forward*, and every exercise is a durable, re-runnable thing with its own history.

### Changed — runs are timed forward, not against a clock

**The clock now counts up, and a run ends when the passage is finished.** The completion time is the score.

- New `Timing` enum in `drill.rs`: `Forward` (the default) and `Countdown(secs)`. `Drill::remaining()` returns `Option<Duration>` — `None` in forward timing, because there is nothing to run out of — and `tick()` is a no-op without a limit.
- `Drill::completed` records whether the whole passage was actually typed. A countdown that expires mid-passage and a run stopped by hand both leave it false, and **only a completed run has a completion time**. Unfinished runs are still stored (bailing out at 40% is history worth having) but can never hold a record.
- The reasoning, which is why this was worth changing: a countdown stops you at an arbitrary point, so two "60-second runs" are two different amounts of work and the only thing left to compare is a rate. A forward-timed run on a fixed, stored text is the *same work every time*, so `41.2s` against last week's `47.9s` measures something real.
- The countdown is kept under **Timing → Countdown** (30 / 60 / 120s) because a real employment assessment *is* a countdown and a practice run that does not resemble the test is worth less on the day. It is a mode you choose, not the mode you live in.
- New `Drill::projected_total()` — while a forward run is in flight, the header shows how many characters are left and roughly when the passage will finish at the current pace. Honest about being a projection.
- Net WPM, gross WPM and accuracy are unchanged and still reported, because they are what an assessment would have said about the same run.

### Added — the exercise library (`library.rs`)

Every drill the app can run, and every time you have run it, in `%APPDATA%\TypeDrill\library.json`.

- An `Exercise` is durable: id, title, focus line, exact text, and the full list of `Attempt`s against it (time, completed, net WPM, accuracy, errors, characters typed, timestamp). That makes the three things a scrolling passage cannot do — **retrieve**, **re-run**, and **compare**.
- **Drill → Exercise library…** lists everything grouped by origin, with run count, best completion time and how long ago it was last attempted. One click runs any of them.
- Generated reinforcement drills are keyed by an FNV-1a hash of their text, so regenerating an identical drill lands on the **existing** record instead of starting a fresh empty one. The drill built from last week's failures is still there next week, byte for byte, and its times accumulate.
- Catalogue exercises are reconciled against the code on every load: a missing one is added, an existing one keeps its attempts but takes the current title, focus and text. A release can improve the wording of a drill **without orphaning the times recorded against it** — covered by a test.
- The results screen gained a personal-best comparison (*"New best — 6.7s faster than your previous 47.9s"*) and a table of the last six runs of the same exercise, so the trend sits on the same screen as the diagnosis.
- Housekeeping: **Clear all recorded times** wipes the history but keeps the exercises; **Remove unrun reinforcement drills** prunes generated drills that were never actually attempted.
- `config.json` gained `timing`, `length`, `last_exercise` — all `#[serde(default)]`, so a config written by v0.1 still loads and simply gains forward timing. Covered by a test.

### Added — fifteen key-placement drills (`catalogue.rs`)

The text bank was split out of `drill.rs` into a catalogue with two groups, because they are two different exercises.

- **Assessment prose** — the five original passages plus three new ones: *The night survey* (loaded with `ght` / `thr` / `str`), *The clause* (numbers, dates and capitals in the flow of a paragraph), *The quarry road* (rare letters and awkward runs inside ordinary sentences). A reach you can only make in a word list is not a reach you have fixed.
- **Key placement** — fifteen constructed drills, each aimed at one geography problem: home row anchors, top row, bottom row, same-finger collisions (`ed de`, `un nu`, `ol lo`, `ik ki`), pinky load, index stretches (`t y g h b n`), shift discipline, punctuation, the number row, shifted symbols, awkward clusters (`ght tch scr spl thr nth mpt xtr ngth`), double letters, alternating hands, left hand alone, right hand alone, and mixed case with separators.
- The one-hand drills are **enforced by a test**: every word is checked against its half of the keyboard, so a leak like `swept` (that `p` is a right-hand key) fails the build rather than quietly weakening the exercise. It caught two real leaks — `swept` and `monkey` — during authoring.
- Further catalogue tests assert no newlines, no double spaces, no non-ASCII, a 300-character floor, unique ids, and that each drill actually carries the characters it claims to train (the number drill has >80 digits, the symbol drill has `$ % & # @ + _`, the shift drill has >60 capitals).
- **Reinforcement vocabulary now comes from the prose group only.** Placement-drill words are chosen for geography, not frequency, and seeding a reinforcement drill from `alfalfa` and `crabgrass` would train the wrong thing. Also covered by a test.

### Changed — reinforcement drill sizing

Generated drills are sized in characters rather than seconds, which is what forward timing needs. **Timing → Generated drill length**: Short (~240), Standard (~460), Long (~900). Each generated drill now carries a title and a focus line naming its seeds, so the library listing distinguishes them.

### Internal

- `median()` takes `&mut [f64]`, `Timing` and `Length` use `#[derive(Default)]` with `#[default]`, and the remaining clippy suggestions are applied. `cargo clippy --all-targets` is clean.
- The test suite went from 34 to 60 tests.

## [0.1.0] — 2026-04-18

Initial release.

- One-minute typing drill with net WPM, gross WPM and accuracy on the standard 5-characters-per-word convention. Clock starts on the first keystroke, not on screen load; backspace allowed, corrections score as correct.
- Per-keystroke diagnosis: **failure** (wrong keys, including ones backspaced away) and **drag** (how far off your own median pace a key ran), attributed both to the individual key and to the syllable it sits in.
- Ranking is `error_rate + 0.35 × drag`, damped by `attempts / (attempts + 3)`; inter-keystroke gaps capped at 1200 ms.
- Second-by-second pace plot with error ticks, and the most repeated substitution named outright.
- Reinforcement drills generated from the failing syllables in three stages: ladder, interleave, in-words.
- Training profile persisted across runs with 85% decay, so a fixed weakness fades out of the training set.
- Five prose passages, dark mode, WiX MSI installer, GitHub-release self-update.
