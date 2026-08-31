use crate::analysis::{self, Profile, RunReport, Weak};
use crate::config::{Config, Length};
use crate::drill::{CharState, Phase, Timing};
use crate::git_update::{UpdateAvailable, UpdateState};
use crate::kpi::Kpis;
use crate::library::{self, Attempt, Library, Origin};
use crate::reinforce;
use crate::session::{Mode, Session};
use eframe::egui;
use std::sync::mpsc;

/// Runs shorter than this are not folded into the training profile, and are
/// not written to the exercise history either. An abort after four characters
/// says nothing about which keys are weak, and it is not a run worth keeping
/// a row for.
const MIN_EVENTS_TO_LEARN: usize = 12;

/// What the results screen has to say about the run that just finished, once
/// it has been compared against the stored history for the same exercise —
/// within the same mode, because a word bag and a passage are different work.
#[derive(Debug, Clone, Copy, Default)]
struct Verdict {
    /// Best completed time on this exercise, in this mode, *before* this run.
    previous_best: Option<f64>,
    /// This run finished the whole target.
    completed: bool,
    /// This run is the new record for its mode.
    is_record: bool,
    /// Seconds saved against the previous best. Negative means slower.
    delta: Option<f64>,
}

pub struct TypedrillApp {
    pub config: Config,
    pub status: Option<String>,

    // Run state.
    session: Session,
    library: Library,
    /// Id of the exercise on screen. Always a real entry in the library.
    current: String,
    /// Buffer the text field writes into; diffed against the session's echo
    /// so every mode sees keystrokes rather than whole-string replacements.
    input: String,
    focus_requested: bool,

    // Diagnosis.
    profile: Profile,
    /// Analysis of the run on screen. Computed once, when it finishes.
    report: Option<RunReport>,
    verdict: Verdict,
    show_history: bool,
    show_library: bool,

    // Self-update plumbing (inherited from rust-skeleton).
    pub update_state: UpdateState,
    pub update_error: Option<String>,
    pub update_rx: Option<mpsc::Receiver<Option<UpdateAvailable>>>,
}

impl TypedrillApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = Config::load();
        cc.egui_ctx.set_visuals(if config.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        cc.egui_ctx.set_zoom_factor(config.zoom);

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::git_update::check_latest_release());
        });

        let library = Library::load();
        // Reopen on whatever was last being trained; fall back to the head of
        // the library, which is always a catalogue entry.
        let current = config
            .last_exercise
            .clone()
            .filter(|id| library.get(id).is_some())
            .or_else(|| library.first_id())
            .unwrap_or_default();
        let text = library
            .get(&current)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        let session = Session::start(config.mode, &text, config.timing, library::now_secs());

        Self {
            config,
            status: None,
            session,
            library,
            current,
            input: String::new(),
            focus_requested: false,
            profile: Profile::load(),
            report: None,
            verdict: Verdict::default(),
            show_history: false,
            show_library: false,
            update_state: UpdateState::Checking,
            update_error: None,
            update_rx: Some(rx),
        }
    }

    fn current_exercise(&self) -> Option<&crate::library::Exercise> {
        self.library.get(&self.current)
    }

    /// Load an exercise out of the library and start it from the top in the
    /// currently configured mode. The seed varies presentation order for
    /// modes that shuffle; the work itself never changes.
    fn open(&mut self, id: &str) {
        let Some(ex) = self.library.get(id) else {
            self.status = Some(format!("Exercise {id} is not in the library."));
            return;
        };
        let text = ex.text.clone();
        self.current = id.to_string();
        self.session = Session::start(
            self.config.mode,
            &text,
            self.config.timing,
            library::now_secs(),
        );
        self.input.clear();
        self.focus_requested = false;
        self.report = None;
        self.verdict = Verdict::default();
        if self.config.last_exercise.as_deref() != Some(id) {
            self.config.last_exercise = Some(id.to_string());
            self.config.save();
        }
    }

    fn restart(&mut self) {
        let id = self.current.clone();
        self.open(&id);
    }

    fn next_exercise(&mut self) {
        if let Some(id) = self.library.next_in_group(&self.current) {
            self.open(&id);
        }
    }

    /// Build a drill from the current trouble spots, store it in the library,
    /// and start it. Returns false when there is nothing to train, which is a
    /// real answer, not a failure.
    fn start_reinforcement(&mut self) -> bool {
        let weak = self.weaknesses_for_training();
        let seeds = reinforce::seeds_from(&weak, reinforce::MAX_SEEDS);
        let Some(passage) = reinforce::build(&weak, self.config.length.chars()) else {
            self.status = Some("Nothing to reinforce yet — run a drill first.".into());
            return false;
        };
        let title = reinforce::title_for(&seeds);
        let focus = format!(
            "Built from what you keep missing: {} — isolated, alternated, then back in words.",
            reinforce::describe(&seeds)
        );
        let id = self.library.upsert_generated(&title, &focus, &passage);
        self.library.save();
        self.open(&id);
        self.status = None;
        true
    }

    /// History first, because a weakness that shows up across runs is a real
    /// one; the run on screen is the fallback for a first session.
    fn weaknesses_for_training(&self) -> Vec<Weak> {
        let from_profile = self.profile.weaknesses(reinforce::MAX_SEEDS);
        if !from_profile.is_empty() {
            return from_profile;
        }
        self.report
            .as_ref()
            .map(|r| r.weaknesses(reinforce::MAX_SEEDS))
            .unwrap_or_default()
    }

    fn can_reinforce(&self) -> bool {
        self.profile.is_trained()
            || self
                .report
                .as_ref()
                .is_some_and(|r| r.has_evidence() && !r.weaknesses(1).is_empty())
    }

    /// Analyse the finished run exactly once: fold it into the profile, and
    /// write the attempt into the exercise's own history. Mode-agnostic —
    /// weak spots are learned from word bags and sudden deaths exactly as
    /// from passages, because every mode logs the same keystroke events.
    fn diagnose_if_finished(&mut self) {
        if self.session.kpis().phase() != Phase::Finished || self.report.is_some() {
            return;
        }
        let report = analysis::analyse(self.session.run_input());
        let k = self.session.kpis();
        let events = self.session.run_input().events.len();
        let worth_keeping = k.completed() || events >= MIN_EVENTS_TO_LEARN;

        if events >= MIN_EVENTS_TO_LEARN {
            self.profile.absorb(&report);
            self.profile.save();
        }

        if worth_keeping {
            let seconds = k.elapsed().as_secs_f64();
            let completed = k.completed();
            let attempt = Attempt {
                at: library::now_secs(),
                mode: self.session.mode(),
                seconds,
                completed,
                net_wpm: k.net_wpm(),
                accuracy: k.accuracy(),
                errors: k.wrong_chars(),
                typed: k.typed_chars(),
            };
            let previous_best = self.library.record(&self.current, attempt);
            self.library.save();
            self.verdict = Verdict {
                previous_best,
                completed,
                is_record: completed && previous_best.is_none_or(|b| seconds < b),
                delta: previous_best.filter(|_| completed).map(|b| b - seconds),
            };
        }

        self.report = Some(report);
    }

    /// Translate the raw text-field contents into session keystrokes. The
    /// session's echo is the contract: after the diff is fed in, the field is
    /// reset to whatever the session says it should hold — which is how one
    /// text field drives a passage (echoes everything) and a word bag
    /// (clears on every reveal) without either knowing about the other.
    fn sync_input(&mut self) {
        let typed_now: Vec<char> = self.input.chars().collect();
        let echo: Vec<char> = self.session.echo().chars().collect();

        if typed_now.len() < echo.len() {
            for _ in 0..(echo.len() - typed_now.len()) {
                self.session.backspace();
            }
        } else if typed_now.len() > echo.len() {
            for c in typed_now[echo.len()..].iter() {
                self.session.push(*c);
            }
        }

        let echo_after = self.session.echo();
        if echo_after != self.input {
            self.input = echo_after;
        }
    }

    /// The classic passage rendering: the full target, coloured by verdict,
    /// with the cursor underlined. Used by every mode whose target is read as
    /// a line of text.
    fn passage_view(
        &self,
        ui: &mut egui::Ui,
        target: &[char],
        states: &[CharState],
        cursor: usize,
        finished: bool,
    ) {
        let pending = ui.visuals().weak_text_color();
        let link = ui.visuals().hyperlink_color;
        let (correct, wrong_bg, wrong_fg) = self.verdict_colors();

        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        let font = egui::FontId::monospace(19.0);

        for (i, ch) in target.iter().enumerate() {
            let mut fmt = egui::TextFormat {
                font_id: font.clone(),
                color: pending,
                ..Default::default()
            };
            match states[i] {
                CharState::Correct => fmt.color = correct,
                CharState::Wrong => {
                    fmt.color = wrong_fg;
                    fmt.background = wrong_bg;
                }
                CharState::Pending => {}
            }
            // Mark the current position so the eye can find it.
            if i == cursor && !finished {
                fmt.underline = egui::Stroke::new(2.0, link);
            }
            job.append(&ch.to_string(), 0.0, fmt);
        }

        ui.label(job);
    }

    /// The word-bag rendering: one word, big, coloured per character, with
    /// the position and the next word previewed underneath. No read-ahead by
    /// design — the eyes get the motor run and nothing else.
    fn wordbag_view(&self, ui: &mut egui::Ui, bag: &crate::wordbag::WordBag) {
        let weak = ui.visuals().weak_text_color();
        let link = ui.visuals().hyperlink_color;
        let (correct, wrong_bg, wrong_fg) = self.verdict_colors();

        ui.vertical_centered(|ui| {
            ui.add_space(10.0);
            match bag.current_word() {
                Some(word) => {
                    let states = bag.states();
                    let cursor = bag.echo().chars().count();
                    let mut job = egui::text::LayoutJob::default();
                    let font = egui::FontId::monospace(46.0);
                    for (i, ch) in word.chars().enumerate() {
                        let mut fmt = egui::TextFormat {
                            font_id: font.clone(),
                            color: ui.visuals().strong_text_color(),
                            ..Default::default()
                        };
                        match states[i] {
                            CharState::Correct => fmt.color = correct,
                            CharState::Wrong => {
                                fmt.color = wrong_fg;
                                fmt.background = wrong_bg;
                            }
                            CharState::Pending => {}
                        }
                        if i == cursor {
                            fmt.underline = egui::Stroke::new(3.0, link);
                        }
                        job.append(&ch.to_string(), 0.0, fmt);
                    }
                    ui.label(job);

                    ui.add_space(6.0);
                    let mut line = format!("word {} of {}", bag.word_index() + 1, bag.word_count());
                    if let Some(next) = bag.next_word() {
                        line.push_str(&format!("   ·   up next: {next}"));
                    } else {
                        line.push_str("   ·   last one");
                    }
                    ui.label(egui::RichText::new(line).small().color(weak));
                }
                None => {
                    ui.label(
                        egui::RichText::new("Bag empty.")
                            .font(egui::FontId::proportional(24.0))
                            .color(weak),
                    );
                }
            }
            ui.add_space(10.0);
        });
    }

    fn verdict_colors(&self) -> (egui::Color32, egui::Color32, egui::Color32) {
        if self.config.dark_mode {
            (
                egui::Color32::from_rgb(126, 217, 163),
                egui::Color32::from_rgb(112, 34, 34),
                egui::Color32::from_rgb(255, 190, 190),
            )
        } else {
            (
                egui::Color32::from_rgb(21, 115, 71),
                egui::Color32::from_rgb(250, 205, 205),
                egui::Color32::from_rgb(140, 20, 20),
            )
        }
    }

    /// The target area, dispatched by mode. This match and the one in
    /// `Session` are the only places that know which modes exist.
    fn target_view(&self, ui: &mut egui::Ui) {
        match &self.session {
            Session::Passage(d) => {
                self.passage_view(
                    ui,
                    &d.target,
                    &d.states(),
                    d.typed.len(),
                    d.phase == Phase::Finished,
                );
            }
            Session::SuddenDeath(s) => {
                self.passage_view(
                    ui,
                    s.target(),
                    &s.states(),
                    s.typed_len(),
                    s.phase() == Phase::Finished,
                );
            }
            Session::WordBag(b) => {
                self.wordbag_view(ui, b);
            }
        }
    }

    fn stats_row(&self, ui: &mut egui::Ui) {
        let big = egui::FontId::proportional(30.0);
        let small = egui::FontId::proportional(12.0);
        let weak = ui.visuals().weak_text_color();

        fn metric(
            ui: &mut egui::Ui,
            label: &str,
            value: String,
            big: &egui::FontId,
            small: &egui::FontId,
            weak: egui::Color32,
        ) {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(value).font(big.clone()));
                ui.label(egui::RichText::new(label).font(small.clone()).color(weak));
            });
        }

        let k = self.session.kpis();
        let elapsed = k.elapsed().as_secs_f64();

        ui.horizontal(|ui| {
            // The headline number depends on how the run is being timed. In
            // forward timing the clock counts up and the total is the score;
            // in countdown timing what matters is what is left.
            match k.remaining() {
                None => metric(ui, "ELAPSED", format!("{elapsed:.1}s"), &big, &small, weak),
                Some(left) => metric(
                    ui,
                    "SECONDS LEFT",
                    format!("{}", left.as_secs()),
                    &big,
                    &small,
                    weak,
                ),
            }
            ui.add_space(28.0);
            metric(
                ui,
                "TYPED",
                format!("{}/{}", k.typed_chars(), k.target_chars()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            metric(
                ui,
                "NET WPM",
                format!("{:.0}", k.net_wpm()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            metric(
                ui,
                "ACCURACY",
                format!("{:.0}%", k.accuracy()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            metric(
                ui,
                "ERRORS",
                format!("{}", k.wrong_chars()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            let best = self
                .current_exercise()
                .and_then(|e| e.best_for(self.session.mode()))
                .map(|a| library::format_time(a.seconds))
                .unwrap_or_else(|| "--".into());
            metric(ui, "YOUR BEST", best, &big, &small, weak);
        });

        if k.phase() != Phase::Finished {
            ui.add_space(8.0);
            let bar = egui::ProgressBar::new(k.progress()).desired_height(6.0);
            ui.add(bar);
            // This line always renders in forward mode, with pre-start text
            // before the projection exists. Popping into existence on the
            // first keystroke would shift the layout under the typist's eyes
            // at the worst possible moment (and shifted every auto ID below
            // it, which is what used to knock focus out of the input field).
            if self.config.timing.is_forward() {
                let line = match self.session.projected_total() {
                    Some(p) => format!(
                        "{} characters to go — on this pace the run finishes around {}.",
                        k.remaining_chars(),
                        library::format_time(p.as_secs_f64())
                    ),
                    None => format!(
                        "{} characters. The clock starts on your first keystroke.",
                        k.remaining_chars()
                    ),
                };
                ui.label(egui::RichText::new(line).small().color(weak));
            }
        }
    }

    /// Second-by-second pace, with a tick wherever a mistake happened. Shows
    /// the shape of a run that a single average hides: the fast opening, the
    /// stall in the middle, the cluster of errors when the hands got ahead.
    fn pace_plot(&self, ui: &mut egui::Ui, r: &RunReport) {
        if r.pace.is_empty() {
            return;
        }
        let height = 82.0;
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);

        let base = rect.bottom() - 14.0;
        let top = rect.top() + 8.0;
        let span = base - top;
        let n = r.pace.len();
        let peak = r.pace.iter().cloned().fold(20.0f64, f64::max);
        let bar_w = rect.width() / n as f32;

        let bar_col = if self.config.dark_mode {
            egui::Color32::from_rgb(96, 150, 200)
        } else {
            egui::Color32::from_rgb(70, 120, 175)
        };
        let err_col = egui::Color32::from_rgb(206, 70, 70);

        // Average line, so each second reads as above or below the run's pace.
        let mean = r.pace.iter().sum::<f64>() / n as f64;
        let y = base - span * (mean / peak) as f32;
        p.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
        );

        for (i, v) in r.pace.iter().enumerate() {
            let h = span * (v / peak) as f32;
            let x = rect.left() + i as f32 * bar_w;
            p.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(x + 1.0, base - h),
                    egui::pos2(x + bar_w - 1.0, base),
                ),
                1.0,
                bar_col,
            );
        }

        for s in &r.error_seconds {
            let x = rect.left() + (*s as f32 / n as f32) * rect.width();
            p.line_segment(
                [egui::pos2(x, base + 2.0), egui::pos2(x, base + 10.0)],
                egui::Stroke::new(1.6, err_col),
            );
        }

        ui.label(
            egui::RichText::new(format!(
                "Pace second by second (average {mean:.0} WPM). Red ticks are mistakes."
            ))
            .small()
            .color(ui.visuals().weak_text_color()),
        );
    }

    fn weak_table(&self, ui: &mut egui::Ui, weak: &[Weak], baseline_ms: f64) {
        egui::Grid::new("weak_spots")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                for w in weak {
                    ui.label(
                        egui::RichText::new(&w.item)
                            .font(egui::FontId::monospace(16.0))
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(w.kind.label())
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.label(if w.stat.errors >= 0.5 {
                        format!(
                            "{:.0}% missed ({:.0} of {:.0})",
                            w.stat.error_rate() * 100.0,
                            w.stat.errors,
                            w.stat.attempts
                        )
                    } else {
                        "typed correctly".to_string()
                    });
                    let drag = w.stat.drag(baseline_ms);
                    ui.label(if drag > 0.0 {
                        format!(
                            "{:.0} ms · {:.1}x your pace",
                            w.stat.mean_latency_ms(),
                            drag + 1.0
                        )
                    } else {
                        format!("{:.0} ms", w.stat.mean_latency_ms())
                    });
                    ui.end_row();
                }
            });
    }

    /// The headline of the results screen. In forward timing that is the
    /// completion time measured against your own previous best on this exact
    /// text in this exact mode — the only comparison that means anything.
    fn scoreline(&self, ui: &mut egui::Ui) {
        let k = self.session.kpis();
        let seconds = k.elapsed().as_secs_f64();
        let weak = ui.visuals().weak_text_color();

        if self.verdict.completed {
            ui.label(
                egui::RichText::new(library::format_time(seconds))
                    .font(egui::FontId::proportional(48.0))
                    .strong(),
            );
            let mode = self.session.mode().label().to_lowercase();
            let line = match (self.verdict.is_record, self.verdict.delta) {
                (true, None) => {
                    format!("First {mode} completion of this exercise. That is the time to beat.")
                }
                (true, Some(d)) => format!(
                    "New {mode} best — {} faster than your previous {}.",
                    library::format_time(d.abs()),
                    library::format_time(self.verdict.previous_best.unwrap_or_default())
                ),
                (false, Some(d)) => format!(
                    "{} slower than your {mode} best of {}.",
                    library::format_time(d.abs()),
                    library::format_time(self.verdict.previous_best.unwrap_or_default())
                ),
                (false, None) => "Completed.".to_string(),
            };
            ui.label(egui::RichText::new(line).color(weak));
        } else {
            // No completion time, so the rate is the only honest headline.
            ui.label(
                egui::RichText::new(format!("{:.0} net WPM", k.net_wpm()))
                    .font(egui::FontId::proportional(44.0))
                    .strong(),
            );
            let ended = if let Session::SuddenDeath(s) = &self.session {
                if let Some(at) = s.died_at {
                    format!(
                        "A wrong key ended the run at character {} of {}, after {}.",
                        at + 1,
                        k.target_chars(),
                        library::format_time(seconds)
                    )
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            let line = if ended.is_empty() {
                format!(
                    "Run ended at {} of {} characters, after {}. No completion time recorded.",
                    k.typed_chars(),
                    k.target_chars(),
                    library::format_time(seconds)
                )
            } else {
                ended
            };
            ui.label(egui::RichText::new(line).color(weak));
        }

        ui.label(format!(
            "{:.1}% accuracy  ·  {} correct, {} incorrect  ·  {:.0} net WPM, {:.0} gross",
            k.accuracy(),
            k.correct_chars(),
            k.wrong_chars(),
            k.net_wpm(),
            k.gross_wpm(),
        ));
    }

    fn results(&self, ui: &mut egui::Ui, r: &RunReport) {
        ui.add_space(6.0);
        self.scoreline(ui);
        let k = self.session.kpis();

        // The score forgives a fixed mistake. The clock does not, and neither
        // does the training profile — so the difference is worth naming.
        if r.mistakes_made > r.mistakes_left {
            ui.label(
                egui::RichText::new(format!(
                    "{} wrong keys pressed in total, {} backspaces to clean them up — time spent, not score lost.",
                    r.mistakes_made, r.backspaces
                ))
                .color(ui.visuals().weak_text_color()),
            );
        }
        if let Some((meant, hit, times)) = r.confusions.first().filter(|c| c.2 > 1) {
            ui.label(
                egui::RichText::new(format!(
                    "Most repeated slip: you meant \"{meant}\" and hit \"{hit}\", {times} times."
                ))
                .color(ui.visuals().weak_text_color()),
            );
        }
        ui.add_space(4.0);
        let verdict = if k.net_wpm() >= 50.0 && k.accuracy() >= 95.0 {
            "Comfortably above the bar most assessments set."
        } else if k.net_wpm() >= 40.0 && k.accuracy() >= 90.0 {
            "Around the usual pass mark. Worth another run to build margin."
        } else {
            "Below the usual pass mark. Accuracy first — errors cost more than pace."
        };
        ui.label(egui::RichText::new(verdict).color(ui.visuals().weak_text_color()));

        // Every previous run of this same text, so improvement is visible
        // without leaving the screen. Mode is a column, not a filter: seeing
        // your passage times next to your word-bag times is information.
        if let Some(ex) = self.current_exercise() {
            let mut history: Vec<&Attempt> = ex.attempts.iter().rev().take(6).collect();
            history.reverse();
            if history.len() > 1 {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Recent runs of this exercise").strong());
                egui::Grid::new("attempt_history")
                    .num_columns(5)
                    .striped(true)
                    .spacing([16.0, 3.0])
                    .show(ui, |ui| {
                        for a in history {
                            ui.label(if a.completed {
                                egui::RichText::new(library::format_time(a.seconds))
                                    .font(egui::FontId::monospace(14.0))
                            } else {
                                egui::RichText::new("unfinished")
                                    .font(egui::FontId::monospace(14.0))
                                    .color(ui.visuals().weak_text_color())
                            });
                            ui.label(
                                egui::RichText::new(a.mode.label().to_lowercase())
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                            ui.label(format!("{:.0} wpm", a.net_wpm));
                            ui.label(format!("{:.0}%", a.accuracy));
                            ui.label(
                                egui::RichText::new(library::ago(a.at))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                            ui.end_row();
                        }
                    });
            }
        }

        ui.add_space(12.0);
        self.pace_plot(ui, r);

        ui.add_space(12.0);
        let run_weak = r.weaknesses(6);
        if run_weak.is_empty() {
            ui.label(
                egui::RichText::new(
                    "Nothing stood out in this run — no key was both wrong and slow enough to train.",
                )
                .color(ui.visuals().weak_text_color()),
            );
        } else {
            ui.label(egui::RichText::new("What tripped you up").strong());
            ui.label(
                egui::RichText::new(
                    "Ranked by failure first, then by how far off your own pace the key ran.",
                )
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(4.0);
            self.weak_table(ui, &run_weak, r.baseline_ms);
        }
    }

    fn history_panel(&self, ui: &mut egui::Ui) {
        let weak = self.profile.weaknesses(8);
        ui.label(
            egui::RichText::new(format!(
                "{} run{} on record. Older evidence fades, so a weakness you have fixed drops off.",
                self.profile.runs,
                if self.profile.runs == 1 { "" } else { "s" }
            ))
            .small()
            .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(4.0);
        if weak.is_empty() {
            ui.label("No standing weak spots yet.");
        } else {
            self.weak_table(ui, &weak, self.profile.baseline_ms);
        }
    }

    /// The library listing. Returns the id of an exercise the user asked to
    /// run, so the caller can act on it outside this borrow.
    fn library_ui(&self, ui: &mut egui::Ui) -> Option<String> {
        let mut requested: Option<String> = None;
        let weak = ui.visuals().weak_text_color();
        let mode = self.config.mode;

        ui.label(
            egui::RichText::new(format!(
                "Every exercise is stored with its text and its times. Run one again and the \
                 comparison is exact, because it is the same text. Times shown are for the \
                 current mode ({}).",
                mode.label().to_lowercase()
            ))
            .small()
            .color(weak),
        );
        ui.add_space(6.0);

        for origin in [Origin::Prose, Origin::Placement, Origin::Reinforcement] {
            let group: Vec<&crate::library::Exercise> = self
                .library
                .exercises
                .iter()
                .filter(|e| e.origin == origin)
                .collect();
            if group.is_empty() {
                continue;
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(origin.label()).strong());
            ui.add_space(2.0);

            egui::Grid::new(format!("library_{}", origin.label()))
                .num_columns(5)
                .striped(true)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    for ex in group {
                        let here = ex.id == self.current;
                        let title = if here {
                            egui::RichText::new(&ex.title).strong().underline()
                        } else {
                            egui::RichText::new(&ex.title).strong()
                        };
                        ui.label(title);
                        ui.label(egui::RichText::new(&ex.focus).small().color(weak));
                        ui.label(
                            egui::RichText::new(match ex.best_for(mode) {
                                Some(a) => format!("best {}", library::format_time(a.seconds)),
                                None => "no time yet".to_string(),
                            })
                            .font(egui::FontId::monospace(13.0)),
                        );
                        ui.label(
                            egui::RichText::new(match ex.last() {
                                Some(a) => format!(
                                    "{} run{} · last {}",
                                    ex.runs(),
                                    if ex.runs() == 1 { "" } else { "s" },
                                    library::ago(a.at)
                                ),
                                None => format!("{} characters", ex.chars()),
                            })
                            .small()
                            .color(weak),
                        );
                        if ui.button(if here { "Restart" } else { "Run" }).clicked() {
                            requested = Some(ex.id.clone());
                        }
                        ui.end_row();
                    }
                });
        }

        requested
    }

    fn header(&self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        let Some(ex) = self.current_exercise() else {
            ui.heading("TypeDrill");
            return;
        };
        let mode = self.session.mode();
        ui.heading(format!("{} — {}", ex.title, mode.label()));
        ui.label(egui::RichText::new(&ex.focus).color(weak));

        let mut line = format!(
            "{}  ·  {}  ·  {}",
            ex.origin.label(),
            mode.blurb(),
            self.config.timing.label()
        );
        match ex.best_for(mode) {
            Some(a) => line.push_str(&format!(
                "  ·  best {} over {} completion{}",
                library::format_time(a.seconds),
                ex.completions_for(mode),
                if ex.completions_for(mode) == 1 {
                    ""
                } else {
                    "s"
                }
            )),
            None => line.push_str("  ·  not completed yet in this mode"),
        }
        ui.label(egui::RichText::new(line).small().color(weak));
    }
}

impl eframe::App for TypedrillApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The clock has to repaint without input events — counting up as much
        // as counting down.
        if self.session.kpis().phase() == Phase::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.session.tick();
        self.diagnose_if_finished();

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Quit").clicked() {
                        std::process::exit(0);
                    }
                });
                ui.menu_button("Drill", |ui| {
                    if ui.button("Restart this exercise").clicked() {
                        self.restart();
                        ui.close_menu();
                    }
                    if ui.button("Next exercise in this group").clicked() {
                        self.next_exercise();
                        ui.close_menu();
                    }
                    if ui.button("Exercise library…").clicked() {
                        self.show_library = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.can_reinforce(),
                            egui::Button::new("Drill my weak spots"),
                        )
                        .clicked()
                    {
                        self.start_reinforcement();
                        ui.close_menu();
                    }
                    if ui.button("Forget my training history").clicked() {
                        self.profile = Profile::default();
                        self.profile.save();
                        self.status = Some("Training history cleared.".into());
                        ui.close_menu();
                    }
                    if ui.button("Clear all recorded times").clicked() {
                        self.library.forget_attempts();
                        self.library.save();
                        self.verdict = Verdict::default();
                        self.status = Some("Recorded times cleared.".into());
                        ui.close_menu();
                    }
                    if ui.button("Remove unrun reinforcement drills").clicked() {
                        self.library.prune_untouched_generated();
                        if self.library.get(&self.current).is_none() {
                            if let Some(id) = self.library.first_id() {
                                self.open(&id);
                            }
                        }
                        self.library.save();
                        self.status = Some("Unrun generated drills removed.".into());
                        ui.close_menu();
                    }
                });
                ui.menu_button("Mode", |ui| {
                    let mut chosen: Option<Mode> = None;
                    for m in Mode::ALL {
                        if ui.radio(self.config.mode == m, m.label()).clicked() {
                            chosen = Some(m);
                        }
                        ui.label(
                            egui::RichText::new(m.blurb())
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.add_space(4.0);
                    }
                    if let Some(m) = chosen {
                        self.config.mode = m;
                        self.config.save();
                        self.restart();
                        ui.close_menu();
                    }
                });
                ui.menu_button("Timing", |ui| {
                    let mut chosen: Option<Timing> = None;
                    if ui
                        .radio(
                            self.config.timing.is_forward(),
                            "Forward — finish the exercise",
                        )
                        .clicked()
                    {
                        chosen = Some(Timing::Forward);
                    }
                    ui.label(
                        egui::RichText::new(
                            "The clock counts up and the time is the score. Comparable run to run.",
                        )
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                    ui.separator();
                    ui.label("Countdown, assessment style");
                    for secs in [30u64, 60, 120] {
                        if ui
                            .radio(
                                self.config.timing == Timing::Countdown(secs),
                                format!("{secs} seconds"),
                            )
                            .clicked()
                        {
                            chosen = Some(Timing::Countdown(secs));
                        }
                    }
                    if let Some(t) = chosen {
                        self.config.timing = t;
                        if let Timing::Countdown(s) = t {
                            self.config.seconds = s;
                        }
                        self.config.save();
                        self.restart();
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.label("Generated drill length");
                    for l in Length::ALL {
                        if ui.radio(self.config.length == l, l.label()).clicked() {
                            self.config.length = l;
                            self.config.save();
                            ui.close_menu();
                        }
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui
                        .checkbox(&mut self.config.dark_mode, "Dark mode")
                        .changed()
                    {
                        ctx.set_visuals(if self.config.dark_mode {
                            egui::Visuals::dark()
                        } else {
                            egui::Visuals::light()
                        });
                        self.config.save();
                    }
                    ui.checkbox(&mut self.show_library, "Exercise library");
                    ui.checkbox(&mut self.show_history, "Show training history");
                });
            });
        });

        egui::TopBottomPanel::bottom("bottom_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                crate::git_update::render(
                    ui,
                    &mut self.update_state,
                    &mut self.update_error,
                    &mut self.update_rx,
                );
                ui.separator();
                ui.label(
                    egui::RichText::new("Private practice. Nothing leaves this machine.")
                        .color(ui.visuals().weak_text_color()),
                );
                if let Some(s) = self.status.as_ref() {
                    ui.separator();
                    ui.label(s);
                }
            });
        });

        // Collected here and acted on after the panels, so the library window
        // can hold an immutable borrow while it draws.
        let mut run_request: Option<String> = None;

        if self.show_library {
            let mut open = true;
            egui::Window::new("Exercise library")
                .open(&mut open)
                .default_width(760.0)
                .default_height(520.0)
                .vscroll(true)
                .show(ctx, |ui| {
                    run_request = self.library_ui(ui);
                });
            self.show_library = open;
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(8.0);
                self.header(ui);
                ui.add_space(12.0);

                self.stats_row(ui);
                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                egui::ScrollArea::vertical()
                    .id_source("target")
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.target_view(ui);
                    });

                ui.add_space(14.0);

                if self.session.kpis().phase() == Phase::Finished {
                    if let Some(r) = self.report.clone() {
                        self.results(ui, &r);
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Run it again").clicked() {
                            self.restart();
                        }
                        if ui.button("Next exercise").clicked() {
                            self.next_exercise();
                        }
                        if ui.button("Exercise library…").clicked() {
                            self.show_library = true;
                        }
                        if ui
                            .add_enabled(
                                self.can_reinforce(),
                                egui::Button::new("Drill these weak spots"),
                            )
                            .clicked()
                        {
                            self.start_reinforcement();
                        }
                    });
                } else {
                    // The explicit id_source is load-bearing. Without it the
                    // field's identity derives from widget order, and any
                    // widget appearing above it mid-run (the pace projection
                    // shows up one frame after the first keystroke) shifts
                    // that order — egui then sees a "new" field and drops
                    // keyboard focus exactly as the typist starts typing.
                    let field = ui.add(
                        egui::TextEdit::multiline(&mut self.input)
                            .id_source("drill_input")
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .font(egui::FontId::monospace(16.0))
                            .hint_text("Type here."),
                    );
                    if !self.focus_requested {
                        field.request_focus();
                        self.focus_requested = true;
                    }
                    if field.changed() {
                        self.sync_input();
                    }
                    if self.session.kpis().phase() == Phase::Running {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Stop this run").clicked() {
                                self.session.stop();
                            }
                            ui.label(
                                egui::RichText::new(
                                    "A stopped run is recorded, but never as a completion time.",
                                )
                                .small()
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                    }
                }

                if self.show_history {
                    ui.add_space(16.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Training history").strong());
                    self.history_panel(ui);
                }
            });
        });

        if let Some(id) = run_request {
            self.open(&id);
        }
    }
}
