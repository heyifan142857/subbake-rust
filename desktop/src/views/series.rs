use super::*;
use subbake_app::{
    queue::JobState,
    workspace::{EpisodeSource, JobRequest, Workspace as Series, WorkspaceSettings},
};
#[derive(Clone)]
struct QueueDrag(String);
impl Render for QueueDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(Theme::new(true).accent)
            .text_color(Theme::new(true).bg)
            .child(self.0.clone())
    }
}
impl Workspace {
    pub(super) fn top_row(&self) -> usize {
        let s = self.scroll.0.borrow();
        s.last_item_size.map_or(0, |item| {
            (-s.base_handle.offset().y / item.item.height) as usize
        })
    }
    pub(super) fn persist(&mut self) {
        if let Some(s) = &mut self.series {
            s.snapshot.left = self.left as u16;
            s.snapshot.right = self.right as u16;
            s.snapshot.agent = self.agent;
            if let Err(e) = s.save() {
                s.snapshot.queue.enabled = false;
                self.session.error = Some(tasks::message(&e));
            }
        }
    }
    pub(super) fn store_options(&mut self) {
        if let (Some(s), Some(c)) = (&mut self.series, &self.session.config) {
            let o = &c.overrides;
            s.settings = WorkspaceSettings {
                version: Some(1),
                speech: self.local.speech.clone(),
                profile: c.profile.clone(),
                source: o.translation.source_language.clone(),
                target: o.translation.target_language.clone(),
                mode: o.translation.mode,
                bilingual: o.output.bilingual,
            };
            self.persist();
        }
    }
    pub(super) fn attach(&mut self, s: Box<Series>, cx: &mut Context<Self>) {
        self.local.speech = s.settings.speech.clone();
        self.checked.clear();
        self.queue_view = false;
        self.left = if s.snapshot.left == 0 {
            248.
        } else {
            f32::from(s.snapshot.left).clamp(224., 400.)
        };
        self.right = if s.snapshot.right == 0 {
            400.
        } else {
            f32::from(s.snapshot.right).clamp(360., 580.)
        };
        self.agent = s.snapshot.agent;
        if let Some(c) = &mut self.session.config {
            let o = &s.settings;
            c.select_profile(o.profile.clone().or_else(|| c.file.default_profile.clone()));
            c.overrides.translation.source_language = o.source.clone();
            c.overrides.translation.target_language = o.target.clone();
            c.overrides.translation.mode = o.mode;
            c.overrides.output.bilingual = o.bilingual;
        }
        self.series = Some(s);
        self.preview_id += 1;
        self.session.document = None;
        self.scroll = UniformListScrollHandle::new();
        self.selected = None;
        self.issues = false;
        cx.notify();
    }
    pub(super) fn show_files(&mut self, cx: &mut Context<Self>) {
        self.preview_id += 1;
        self.report = None;
        self.memory = None;
        self.session.document = None;
        self.selected = None;
        self.issues = false;
        self.options = false;
        cx.notify();
    }
    pub(super) fn select_file(&mut self, id: &str, src: &EpisodeSource, cx: &mut Context<Self>) {
        let Some(s) = &mut self.series else { return };
        let Some(ep) = s
            .snapshot
            .episodes
            .iter_mut()
            .find(|ep| ep.id == id && ep.choices.contains(src))
        else {
            return;
        };
        let locked = s.snapshot.queue.pending.contains(&ep.id)
            || matches!(ep.state, JobState::Completed | JobState::Running);
        if locked
            && !ep
                .source
                .as_ref()
                .is_some_and(|choice| choice.path() == src.path())
        {
            self.session.message = Some(
                "Create a revision or remove this episode from the queue before switching sources."
                    .into(),
            );
            cx.notify();
            return;
        }
        s.snapshot.current = Some(id.into());
        if !locked {
            if let EpisodeSource::Media(path) = src {
                self.ask_episode_media(path, cx);
                return;
            }
            ep.source = Some(src.clone());
            ep.original = None;
        }
        self.preview_episode(cx)
    }
    pub(super) fn toggle_browser(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.series {
            s.snapshot.collapsed = !s.snapshot.collapsed;
            self.persist();
            cx.notify()
        }
    }
    pub(super) fn preview_episode(&mut self, cx: &mut Context<Self>) {
        self.preview_id += 1;
        self.memory = None;
        self.report = None;
        let id = self.preview_id;
        self.session.document = None;
        self.issues = false;
        self.selected = None;
        self.scroll = UniformListScrollHandle::new();
        self.persist();
        cx.notify();
        let Some(s) = &self.series else { return };
        let Some(ep) = s
            .snapshot
            .episodes
            .iter()
            .find(|e| Some(&e.id) == s.snapshot.current.as_ref())
        else {
            return;
        };
        if let Some(ix) = s.snapshot.scroll.get(&ep.id) {
            self.scroll.scroll_to_item(*ix, gpui::ScrollStrategy::Top);
        }
        let path = match &ep.source {
            Some(EpisodeSource::Subtitle(p)) => p,
            _ => match &ep.original {
                Some(p) => p,
                None => return,
            },
        };
        let path = s.root.join(path);
        let saved = ep.output.as_ref().map(|p| s.root.join(p));
        let task = cx.background_executor().spawn(async move {
            let mut out = Command::Open(path).execute(&Default::default())?;
            if let (Outcome::Opened(doc), Some(p)) = (&mut out, saved) {
                doc.saved = Some(subbake_app::inspection::inspect_subtitle(&p)?);
            }
            Ok::<_, subbake_app::AppError>(out)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.preview_id == id {
                    match result {
                        Ok(Outcome::Opened(d)) => {
                            v.selected =
                                v.selected.filter(|i| *i < d.input.document.segments.len());
                            if let Some(ix) = v.selected {
                                v.scroll.scroll_to_item(ix, gpui::ScrollStrategy::Center);
                            }
                            v.session.document = Some(*d)
                        }
                        Err(e) => v.session.error = Some(tasks::message(&e)),
                        _ => (),
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub(super) fn enqueue(&mut self, scope: &str, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.report = None;
        let Some(s) = &mut self.series else { return };
        let a = &mut s.snapshot;
        let season = a
            .episodes
            .iter()
            .find(|e| Some(&e.id) == a.current.as_ref())
            .map(|e| e.season);
        for ep in &mut a.episodes {
            let include = match scope {
                "Current" => Some(&ep.id) == a.current.as_ref(),
                "Season" => Some(ep.season) == season,
                "Selected" => self.checked.contains(&ep.id),
                "Retry" => matches!(ep.state, JobState::Failed(_)),
                _ => true,
            };
            if include
                && ep.source.is_some()
                && !matches!(ep.state, JobState::Running | JobState::Completed)
            {
                ep.state = JobState::Pending;
                a.queue.add(ep.id.clone());
            }
        }
        a.queue.enabled = true;
        self.persist();
        self.pump(cx);
        cx.notify();
    }
    pub(super) fn pump(&mut self, cx: &mut Context<Self>) {
        if !self.idle() || self.closing {
            return;
        }
        let Some(s) = &mut self.series else { return };
        if !s.snapshot.queue.enabled {
            return;
        }
        let Some(Ok(settings)) = self.session.config.as_ref().map(|c| c.settings()) else {
            s.snapshot.queue.enabled = false;
            self.session.error = Some("Check your profile before starting the queue".into());
            return;
        };
        let Some(id) = s.snapshot.queue.start_next() else {
            return;
        };
        let Some(ep) = s.snapshot.episodes.iter_mut().find(|e| e.id == id) else {
            return;
        };
        ep.state = JobState::Running;
        let job = JobRequest {
            speech: self.local.speech.clone(),
            root: s.root.clone(),
            episode: ep.clone(),
            settings,
        };
        self.persist();
        if self
            .series
            .as_ref()
            .is_some_and(|s| s.snapshot.queue.enabled)
        {
            self.run(Command::Episode(Box::new(job)), cx);
        }
        if self.active.is_none()
            && let Some(s) = &mut self.series
        {
            s.snapshot.queue.recover();
        }
    }
    pub(super) fn record(
        &mut self,
        job: subbake_app::workspace::JobResult,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = &mut self.series else { return };
        let a = &mut s.snapshot;
        let Some(ep) = a
            .episodes
            .iter_mut()
            .find(|e| Some(&e.id) == a.queue.running.as_ref())
        else {
            return;
        };
        let path = job.original;
        let result = job.translation;
        ep.approximate = job.approximate;
        let Some(out) = &result.outcome.output_path else {
            self.session.error = Some("No output written".into());
            return;
        };
        ep.output = out.strip_prefix(&s.root).ok().map(PathBuf::from);
        ep.original = path.strip_prefix(&s.root).ok().map(PathBuf::from);
        ep.state = JobState::Completed;
        if a.current == a.queue.running {
            if ep.revision == 0
                && let Some(d) = &mut self.session.document
            {
                d.result = Some(result)
            } else {
                self.preview_episode(cx)
            }
        }
    }
    pub(super) fn end_job(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.series else { return };
        let a = &mut s.snapshot;
        if let Some(id) = a.queue.running.take()
            && let Some(e) = a.episodes.iter_mut().find(|e| e.id == id)
            && e.state == JobState::Running
        {
            if self.closing {
                e.state = JobState::Pending;
                a.queue.pending.push_front(id);
            } else {
                e.state = self
                    .session
                    .error
                    .clone()
                    .map_or(JobState::Cancelled, JobState::Failed);
            }
        }
        self.persist();
        self.pump(cx);
    }
    pub(super) fn totals(&self, s: &Series) -> String {
        let a = &s.snapshot;
        format!(
            "{}  ·  {}/{} done  ·  {} queued",
            a.queue.running.as_deref().unwrap_or("Series"),
            a.episodes
                .iter()
                .filter(|e| e.state == JobState::Completed)
                .count(),
            a.episodes.len(),
            a.queue.pending.len()
        )
    }
    pub(super) fn browser(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let Some(s) = &self.series else { return div() };
        let a = &s.snapshot;
        let mut list = column()
            .id("episodes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_1();
        let mut season = None;
        let mut entries = a.episodes.iter().collect::<Vec<_>>();
        if self.queue_view {
            entries.sort_by_key(|e| {
                if e.state == JobState::Running {
                    0
                } else {
                    a.queue
                        .pending
                        .iter()
                        .position(|x| x == &e.id)
                        .map_or(usize::MAX, |i| i + 1)
                }
            });
        }
        for (i, ep) in entries.into_iter().enumerate() {
            if !self.queue_view && season != Some(ep.season) {
                season = Some(ep.season);
                list = list.child(
                    div()
                        .py_2()
                        .text_color(t.muted)
                        .child(format!("Season {:02}", ep.season)),
                );
            }
            let id = ep.id.clone();
            let key = id.clone();
            let current = a.current.as_ref() == Some(&id);
            let queued = a.queue.pending.contains(&id);
            let state = match &ep.state {
                _ if ep.source.is_none()
                    && matches!(ep.choices.as_slice(), [EpisodeSource::Media(_)]) =>
                {
                    "Media"
                }
                _ if ep.source.is_none() => "Needs attention",
                JobState::Pending if queued => "Queued",
                JobState::Pending => "Ready",
                JobState::Running => "Running",
                JobState::Completed if ep.approximate => "Done · Approximate timing",
                JobState::Completed => "Done",
                JobState::Failed(_) => "Failed",
                JobState::Cancelled => "Cancelled",
            };
            list = list.child(
                row()
                    .flex_none()
                    .gap_1()
                    .child(
                        button(
                            t,
                            ("check", i),
                            if self.checked.contains(&id) {
                                "✓"
                            } else {
                                "○"
                            },
                            true,
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !v.checked.remove(&key) {
                                v.checked.insert(key.clone());
                            }
                            cx.notify()
                        })),
                    )
                    .child(
                        column()
                            .id(("ep", i))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .rounded(px(t.radius))
                            .hover(|e| e.bg(t.tint))
                            .when(current, |e| e.bg(t.tint).text_color(t.accent))
                            .child(div().truncate().child(id.clone()))
                            .child(div().text_xs().text_color(t.muted).child(state))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                let top = v.top_row();
                                if let Some(w) = &mut v.series {
                                    if let Some(old) = w.snapshot.current.clone() {
                                        w.snapshot.scroll.insert(old, top);
                                    }
                                    w.snapshot.current = Some(id.clone());
                                    v.select_episode(cx)
                                }
                            })),
                    ),
            );
            if self.queue_view {
                if let Some(out) = &ep.output {
                    list = list.child(
                        div()
                            .text_xs()
                            .text_color(t.muted)
                            .child(out.display().to_string()),
                    )
                }
                if let Some(src) = &ep.source {
                    list = list.child(div().text_xs().text_color(t.muted).child(src.label()))
                }
                if ep.state == JobState::Running
                    && let Some(p) = self.active.as_ref().and_then(|a| a.progress.as_ref())
                {
                    list = list.child(
                        div()
                            .text_xs()
                            .text_color(t.accent)
                            .child(format!("{} · {}", p.stage, p.current)),
                    );
                }
                if let JobState::Failed(reason) = &ep.state {
                    list = list.child(div().text_color(t.danger).child(reason.clone()));
                }
                if queued {
                    let id = ep.id.clone();
                    let target = id.clone();
                    list = list.child(
                        div()
                            .id(("drag", i))
                            .p_1()
                            .text_color(t.accent)
                            .cursor_pointer()
                            .child("⠿  Drag to reorder")
                            .on_drag(QueueDrag(id.clone()), |d, _, _, cx| cx.new(|_| d.clone()))
                            .on_drop(cx.listener(move |v, d: &QueueDrag, _, cx| {
                                if let Some(s) = &mut v.series {
                                    s.snapshot.queue.move_to(&d.0, &target);
                                    v.persist();
                                    cx.notify()
                                }
                            })),
                    );
                    list = list.child(button(t, ("first", i), "Move to front", true).on_click(
                        cx.listener(move |v, _, _, cx| {
                            if let Some(s) = &mut v.series {
                                s.snapshot.queue.prioritize(&id);
                                v.persist();
                                cx.notify()
                            }
                        }),
                    ));
                }
            }
            if current {
                if ep.state == JobState::Completed && self.idle() && !a.queue.enabled {
                    let label = if matches!(ep.source, Some(EpisodeSource::Audio(..))) {
                        "Re-transcribe + translate"
                    } else {
                        "Create new revision"
                    };
                    list = list.child(
                        button(t, "revision", label, true)
                            .on_click(cx.listener(|v, _, _, cx| v.prepare_revision(cx))),
                    );
                }
                for (j, src) in ep.choices.iter().enumerate() {
                    let active = ep.source.as_ref().is_some_and(|s| s.path() == src.path());
                    let src = src.clone();
                    let ep_id = ep.id.clone();
                    list = list.child(
                        div()
                            .id(("src", j))
                            .flex_none()
                            .cursor_pointer()
                            .text_xs()
                            .pl_2()
                            .py_1()
                            .text_color(if active { t.accent } else { t.muted })
                            .child(format!(
                                "{} {}",
                                if active { "●" } else { "○" },
                                src.label()
                            ))
                            .when(
                                !queued
                                    && ep.state != JobState::Running
                                    && ep.state != JobState::Completed,
                                |d| {
                                    d.on_click(cx.listener(move |v, _, _, cx| {
                                        v.select_file(&ep_id, &src, cx);
                                    }))
                                },
                            ),
                    );
                }
            }
        }
        let mut panel = column()
            .bg(t.surface)
            .relative()
            .w(px(self.left))
            .child(self.splitter(false, cx))
            .flex_none()
            .h_full()
            .p_3()
            .gap_2()
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted)
                    .child(if self.queue_view {
                        "TRANSLATION QUEUE"
                    } else {
                        "EPISODES"
                    }),
            )
            .child(div().text_xs().text_color(t.muted).child(self.totals(s)))
            .child(
                button(
                    t,
                    "queue",
                    if self.queue_view {
                        "Episodes"
                    } else {
                        "Translation queue"
                    },
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.queue_view = !v.queue_view;
                    cx.notify()
                })),
            )
            .child(
                row()
                    .gap_1()
                    .child(
                        button(t, "terms", "Glossary", self.idle())
                            .on_click(cx.listener(|v, _, _, cx| v.season_data(false, false, cx))),
                    )
                    .child(
                        button(t, "memory", "Memory", self.idle())
                            .on_click(cx.listener(|v, _, _, cx| v.season_data(true, false, cx))),
                    ),
            )
            .child(
                button(t, "check-season", "Season QA", self.idle())
                    .on_click(cx.listener(|v, _, _, cx| v.inspect_season(cx))),
            )
            .child(list);
        let queued = a.queue.running.is_some() || !a.queue.pending.is_empty();
        let failed = a
            .episodes
            .iter()
            .any(|e| matches!(e.state, JobState::Failed(_)));
        panel = panel
            .child(div().h(px(1.)).bg(t.line))
            .child(div().text_xs().text_color(t.muted).child("TRANSLATE"));
        for pair in [
            ["Current", "Selected"],
            ["Season", "All"],
            ["Retry", if a.queue.enabled { "Pause" } else { "Resume" }],
        ] {
            if pair[0] == "Retry" && !failed && !queued {
                continue;
            }
            let mut r = row().gap_1();
            for action in pair {
                if (action == "Retry" && !failed)
                    || (matches!(action, "Pause" | "Resume") && !queued)
                {
                    continue;
                }
                r = r.child(
                    button(t, action, action, true)
                        .flex_1()
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if matches!(action, "Pause" | "Resume") {
                                if let Some(s) = &mut v.series {
                                    s.snapshot.queue.enabled = action == "Resume";
                                    v.pump(cx);
                                    cx.notify()
                                }
                            } else {
                                v.enqueue(action, cx)
                            }
                        })),
                );
            }
            panel = panel.child(r);
        }
        if !queued {
            return panel;
        }
        panel.child(
            button(t, "stop-all", "Cancel queue", true)
                .text_color(t.danger)
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(s) = &mut v.series {
                        let a = &mut s.snapshot;
                        a.queue.enabled = false;
                        for e in &mut a.episodes {
                            if a.queue.pending.contains(&e.id) {
                                e.state = JobState::Cancelled;
                            }
                        }
                        a.queue.pending.clear();
                        if a.queue.running.is_some()
                            && let Some(job) = &mut v.active
                        {
                            job.cancel()
                        }
                        v.persist();
                        cx.notify()
                    }
                })),
        )
    }
}
impl Workspace {
    fn prepare_revision(&mut self, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        if let Some(s) = &mut self.series
            && let Some(e) = s.snapshot.episodes.iter_mut().find(|e| {
                Some(&e.id) == s.snapshot.current.as_ref() && e.state == JobState::Completed
            })
        {
            e.revision = e.revision.saturating_add(1);
            e.state = JobState::Pending;
            self.persist();
            self.session.message=Some("Revision ready. Choose source and timing, then Current to run. Previous files are preserved.".into());
            cx.notify()
        }
    }
    pub(super) fn jump_path(
        &mut self,
        path: &std::path::Path,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = &mut self.series {
            let rel = path.strip_prefix(&s.root).unwrap_or(path);
            if let Some(e) = s.snapshot.episodes.iter().find(|e| {
                e.original.as_deref() == Some(rel)
                    || e.output.as_deref() == Some(rel)
                    || e.source.as_ref().is_some_and(|src| src.path() == rel)
            }) {
                let id = e.id.clone();
                s.snapshot.current = Some(id);
                self.preview_episode(cx);
                self.selected = Some(index);
                return;
            }
        }
        if let Some(doc) = &self.session.document
            && doc.input.document.path.ends_with(path)
            && index < doc.input.document.segments.len()
        {
            self.issues = false;
            self.selected = Some(index);
            self.scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Center);
            cx.notify()
        }
    }
}
