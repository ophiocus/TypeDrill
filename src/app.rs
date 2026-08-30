use crate::analysis::{self, Profile, RunReport, Weak};
use crate::config::{Config, Length};
use crate::drill::{CharState, Drill, Phase, Timing};
use crate::git_update::{UpdateAvailable, UpdateState};
use crate::library::{self, Attempt, Library, Origin};
use crate::reinforce;
use eframe::egui;
use std::sync::mpsc;

/// Runs shorter than this are not folded into the training profile, and are
/// not written to the exercise history either. An abort after four characters
/// says nothing about which keys are weak, and it is not a run worth keeping
/// a row for.
const MIN_EVENTS_TO_LEARN: usize = 12;

/// What the results screen has to say about the run that just finished, once
/// it has been compared against the stored history for the same exercise.
#[derive(Debug, Clone, Copy, Default)]
struct Verdict {
    /// Best completed time on this exercise *before* this run.
    previous_best: Option<f64>,
    /// This run finished the whole passage.
    completed: bool,
    /// This run is the new record.
    is_record: bool,
    /// Seconds saved against the previous best. Negative means slower.
    delta: Option<f64>,
}

pub struct TypedrillApp {
    pub config: Config,
    pub status: Option<String>,

    // Drill state.
    drill: Drill,
    library: Library,
    /// Id of the exercise on screen. Always a real entry in the library.
    current: String,
    /// Buffer the text field writes into; diffed against `drill.typed` so the
    /// drill sees keystrokes rather than whole-string replacements.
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
        let timing = config.timing;

        Self {
            config,
            status: None,
            drill: Drill::new(&text, timing),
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

    /// Load an exercise out of the library and start it from the top.
    fn open(&mut self, id: &str) {
        let Some(ex) = self.library.get(id) else {
            self.status = Some(format!("Exercise {id} is not in the library."));
            return;
        };
        let text = ex.text.clone();
        self.current = id.to_string();
        self.drill = Drill::new(&text, self.config.timing);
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
    /// write the attempt into the exercise's own history.
    fn diagnose_if_finished(&mut self) {
        if self.drill.phase != Phase::Finished || self.report.is_some() {
            return;
        }
        let report = analysis::analyse(&self.drill);
        let worth_keeping = self.drill.completed || self.drill.events.len() >= MIN_EVENTS_TO_LEARN;

        if self.drill.events.len() >= MIN_EVENTS_TO_LEARN {
            self.profile.absorb(&report);
            self.profile.save();
        }

        if worth_keeping {
            let seconds = self.drill.elapsed().as_secs_f64();
            let attempt = Attempt {
                at: library::now_secs(),
                seconds,
                completed: self.drill.completed,
                net_wpm: self.drill.net_wpm(),
                accuracy: self.drill.accuracy(),
                errors: self.drill.wrong_chars(),
                typed: self.drill.typed.len(),
            };
            let previous_best = self.library.record(&self.current, attempt);
            self.library.save();
            self.verdict = Verdict {
                previous_best,
                completed: self.drill.completed,
                is_record: self.drill.completed && previous_best.is_none_or(|b| seconds < b),
                delta: previous_best
                    .filter(|_| self.drill.completed)
                    .map(|b| b - seconds),
            };
        }

        self.report = Some(report);
    }

    /// Translate the raw text-field contents into drill keystrokes.
    fn sync_input(&mut self) {
        let typed_now: Vec<char> = self.input.chars().collect();
        let have = self.drill.typed.len();

        if typed_now.len() < have {
            for _ in 0..(have - typed_now.len()) {
                self.drill.backspace();
            }
        } else if typed_now.len() > have {
            for c in typed_now[have..].iter() {
                self.drill.push(*c);
            }
        }

        // The drill caps at passage length; keep the field in step so a
        // finished run cannot accumulate invisible characters.
        if self.drill.typed.len() != self.input.chars().count() {
            self.input = self.drill.typed.iter().collect();
        }
    }

    fn passage_view(&self, ui: &mut egui::Ui) {
        let states = self.drill.states();
        let cursor = self.drill.typed.len();
        let pending = ui.visuals().weak_text_color();
        let link = ui.visuals().hyperlink_color;
        let correct = if self.config.dark_mode {
            egui::Color32::from_rgb(126, 217, 163)
        } else {
            egui::Color32::from_rgb(21, 115, 71)
        };
        let wrong_bg = if self.config.dark_mode {
            egui::Color32::from_rgb(112, 34, 34)
        } else {
            egui::Color32::from_rgb(250, 205, 205)
        };
        let wrong_fg = if self.config.dark_mode {
            egui::Color32::from_rgb(255, 190, 190)
        } else {
            egui::Color32::from_rgb(140, 20, 20)
        };

        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        let font = egui::FontId::monospace(19.0);

        for (i, ch) in self.drill.target.iter().enumerate() {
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
            if i == cursor && self.drill.phase != Phase::Finished {
                fmt.underline = egui::Stroke::new(2.0, link);
            }
            job.append(&ch.to_string(), 0.0, fmt);
        }

        ui.label(job);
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

        let elapsed = self.drill.elapsed().as_secs_f64();

        ui.horizontal(|ui| {
            // The headline number depends on how the run is being timed. In
            // forward timing the clock counts up and the total is the score;
            // in countdown timing what matters is what is left.
            match self.drill.remaining() {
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
                format!("{}/{}", self.drill.typed.len(), self.drill.target.len()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            metric(
                ui,
                "NET WPM",
                format!("{:.0}", self.drill.net_wpm()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            metric(
                ui,
                "ACCURACY",
                format!("{:.0}%", self.drill.accuracy()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            metric(
                ui,
                "ERRORS",
                format!("{}", self.drill.wrong_chars()),
                &big,
                &small,
                weak,
            );
            ui.add_space(28.0);
            let best = self
                .current_exercise()
                .and_then(|e| e.best())
                .map(|a| library::format_time(a.seconds))
                .unwrap_or_else(|| "--".into());
            metric(ui, "YOUR BEST", best, &big, &small, weak);
        });

        if self.drill.phase != Phase::Finished {
            ui.add_space(8.0);
            let bar = egui::ProgressBar::new(self.drill.progress()).desired_height(6.0);
            ui.add(bar);
            // This line always renders in forward mode, with pre-start text
            // before the projection exists. Popping into existence on the
            // first keystroke would shift the layout under the typist's eyes
            // at the worst possible moment (and shifted every auto ID below
            // it, which is what used to knock focus out of the input field).
            if self.config.timing.is_forward() {
                let line = match self.drill.projected_total() {
                    Some(p) => format!(
                        "{} characters to go — on this pace the passage finishes around {}.",
                        self.drill.remaining_chars(),
                        library::format_time(p.as_secs_f64())
                    ),
                    None => format!(
                        "{} characters. The clock starts on your first keystroke.",
                        self.drill.remaining_chars()
                    ),
                };
                ui.label(
                    egui::RichText::new(line)
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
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
    /// text — the only comparison that means anything.
    fn scoreline(&self, ui: &mut egui::Ui) {
        let seconds = self.drill.elapsed().as_secs_f64();
        let weak = ui.visuals().weak_text_color();

        if self.verdict.completed {
            ui.label(
                egui::RichText::new(library::format_time(seconds))
                    .font(egui::FontId::proportional(48.0))
                    .strong(),
            );
            let line = match (self.verdict.is_record, self.verdict.delta) {
                (true, None) => {
                    "First completion of this exercise. That is the time to beat.".to_string()
                }
                (true, Some(d)) => format!(
                    "New best — {} faster than your previous {}.",
                    library::format_time(d.abs()),
                    library::format_time(self.verdict.previous_best.unwrap_or_default())
                ),
                (false, Some(d)) => format!(
                    "{} slower than your best of {}.",
                    library::format_time(d.abs()),
                    library::format_time(self.verdict.previous_best.unwrap_or_default())
                ),
                (false, None) => "Completed.".to_string(),
            };
            ui.label(egui::RichText::new(line).color(weak));
        } else {
            // No completion time, so the rate is the only honest headline.
            ui.label(
                egui::RichText::new(format!("{:.0} net WPM", self.drill.net_wpm()))
                    .font(egui::FontId::proportional(44.0))
                    .strong(),
            );
            ui.label(
                egui::RichText::new(format!(
                    "Run ended at {} of {} characters, after {}. No completion time recorded.",
                    self.drill.typed.len(),
                    self.drill.target.len(),
                    library::format_time(seconds)
                ))
                .color(weak),
            );
        }

        ui.label(format!(
            "{:.1}% accuracy  ·  {} correct, {} incorrect  ·  {:.0} net WPM, {:.0} gross",
            self.drill.accuracy(),
            self.drill.correct_chars(),
            self.drill.wrong_chars(),
            self.drill.net_wpm(),
            self.drill.gross_wpm(),
        ));
    }

    fn results(&self, ui: &mut egui::Ui, r: &RunReport) {
        ui.add_space(6.0);
        self.scoreline(ui);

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
        let verdict = if self.drill.net_wpm() >= 50.0 && self.drill.accuracy() >= 95.0 {
            "Comfortably above the bar most assessments set."
        } else if self.drill.net_wpm() >= 40.0 && self.drill.accuracy() >= 90.0 {
            "Around the usual pass mark. Worth another run to build margin."
        } else {
            "Below the usual pass mark. Accuracy first — errors cost more than pace."
        };
        ui.label(egui::RichText::new(verdict).color(ui.visuals().weak_text_color()));

        // Every previous run of this same text, so improvement is visible
        // without leaving the screen.
        if let Some(ex) = self.current_exercise() {
            let mut history: Vec<&Attempt> = ex.attempts.iter().rev().take(6).collect();
            history.reverse();
            if history.len() > 1 {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Recent runs of this exercise").strong());
                egui::Grid::new("attempt_history")
                    .num_columns(4)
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

        ui.label(
            egui::RichText::new(
                "Every exercise is stored with its text and its times. Run one again and the \
                 comparison is exact, because it is the same text.",
            )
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
                            egui::RichText::new(match ex.best() {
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
        ui.heading(&ex.title);
        ui.label(egui::RichText::new(&ex.focus).color(weak));

        let mut line = format!(
            "{}  ·  {} characters  ·  {}",
            ex.origin.label(),
            ex.chars(),
            self.config.timing.label()
        );
        match ex.best() {
            Some(a) => line.push_str(&format!(
                "  ·  best {} over {} completion{}",
                library::format_time(a.seconds),
                ex.completions(),
                if ex.completions() == 1 { "" } else { "s" }
            )),
            None => line.push_str("  ·  not completed yet"),
        }
        ui.label(egui::RichText::new(line).small().color(weak));
    }
}

impl eframe::App for TypedrillApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The clock has to repaint without input events — counting up as much
        // as counting down.
        if self.drill.phase == Phase::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.drill.tick();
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
                ui.menu_button("Timing", |ui| {
                    let mut chosen: Option<Timing> = None;
                    if ui
                        .radio(
                            self.config.timing.is_forward(),
                            "Forward — finish the passage",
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
                    .id_source("passage")
                    .max_height(220.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.passage_view(ui);
                    });

                ui.add_space(14.0);

                if self.drill.phase == Phase::Finished {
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
                    if self.drill.phase == Phase::Running {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Stop this run").clicked() {
                                self.drill.stop();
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
