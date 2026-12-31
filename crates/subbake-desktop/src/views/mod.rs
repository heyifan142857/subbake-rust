mod agent;
mod alignment;
mod appearance;
mod chrome;
mod css_settings;
mod dock;
mod find;
mod launcher;
mod media;
mod memory;
mod models;
mod preview;
mod progress;
mod proof;
mod report;
mod series;
mod tabs;
mod tree;
use crate::components::{icon, tool};
mod settings;
mod sidebar;

use crate::components::{button, column, primary, row};
use crate::state::Session;
use crate::tasks::{self, Active, Command, Outcome, Update};
use crate::theme::Theme;
use futures_lite::future::FutureExt;
use gpui::{
    Animation, AnimationExt, App, Context, Div, Entity, ExternalPaths, FocusHandle, FontWeight,
    KeyDownEvent, PathPromptOptions, UniformListScrollHandle, Window, div, ease_out_quint,
    prelude::*, px, relative,
};
use settings::Editor;
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::Duration};

const BAR_HEIGHT: f32 = 36.;
pub struct Workspace {
    timing: subbake_runtime::alignment::Panel,
    drag_time: Option<(f32, f32, usize, f32)>,
    terminal: dock::Terminal,
    app_menu: Option<launcher::MenuState>,
    media: Option<media::Prompt>,
    series: Option<Box<subbake_app::workspace::Workspace>>,
    preview_id: u64,
    tabs: tabs::Tabs,
    tree: tree::Tree,
    files_view: bool,
    queue_view: bool,
    report: Option<subbake_app::inspection::ProjectReport>,
    memory: Option<memory::EditorState>,
    checked: std::collections::BTreeSet<String>,
    opacity_drag: Option<(f32, f32)>,
    reveal: appearance::Reveal,
    left_reveal: appearance::Reveal,
    last_options: bool,
    drag: Option<bool>,
    move_start: Option<gpui::Point<gpui::Pixels>>,
    left: f32,
    right: f32,
    local: models::Local,
    session: Session,
    focus: FocusHandle,
    theme: Theme,
    prefs: crate::preferences::Preferences,
    palette: Option<launcher::Palette>,
    active: Option<Active>,
    details_opened: Option<std::time::Instant>,
    next_id: u64,
    picking: bool,
    closing: bool,
    startup: Option<PathBuf>,
    proof: Option<proof::Editor>,
    find: Option<find::Find>,
    issues: bool,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    menu: Option<&'static str>,
    choice_bounds: Rc<RefCell<HashMap<&'static str, gpui::Bounds<gpui::Pixels>>>>,
    editor: Option<Editor>,
    options: bool,
    agent: bool,
    chat: agent::Chat,
    last_window_background: Option<gpui::WindowBackgroundAppearance>,
    applied_blur_key: Option<(crate::preferences::Material, u32, u32)>,
    css_overrides: crate::css_theme::CssOverrides,
    css_warnings: Vec<String>,
    css_file_mtime: Option<std::time::SystemTime>,
    css_checked_at: Option<std::time::Instant>,
    css_path_input: Entity<crate::components::input::Input>,
    css_editor: Entity<crate::components::input::Input>,
}

impl Workspace {
    pub fn create(
        input: Option<PathBuf>,
        prefs: crate::preferences::Preferences,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let initial_dark = prefs.is_dark(window);
        let css_path_input = crate::components::input::Input::new(prefs.css_path.clone(), cx);
        let css_editor =
            crate::components::input::Input::multiline(prefs.custom_css.clone(), 230., cx);
        let view = cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let mut view = Self {
                timing: Default::default(),
                drag_time: None,
                terminal: dock::Terminal::new(cx),
                app_menu: None,
                media: None,
                series: None,
                preview_id: 0,
                tabs: Default::default(),
                tree: Default::default(),
                files_view: true,
                queue_view: false,
                report: None,
                memory: None,
                checked: Default::default(),
                opacity_drag: None,
                reveal: Default::default(),
                left_reveal: Default::default(),
                last_options: false,
                drag: None,
                move_start: None,
                left: 248.,
                right: 400.,
                local: Default::default(),
                session: Session::default(),
                focus,
                theme: Theme::from_preferences_with(&prefs, initial_dark),
                prefs,
                palette: None,
                active: None,
                details_opened: None,
                next_id: 0,
                picking: false,
                closing: false,
                startup: input,
                proof: None,
                find: None,
                issues: false,
                selected: None,
                scroll: UniformListScrollHandle::new(),
                menu: None,
                choice_bounds: Default::default(),
                editor: None,
                options: false,
                agent: false,
                chat: agent::Chat::new(cx),
                last_window_background: None,
                applied_blur_key: None,
                css_overrides: Default::default(),
                css_warnings: Vec::new(),
                css_file_mtime: None,
                css_checked_at: None,
                css_path_input,
                css_editor,
            };
            view.reload_css();
            view.run(Command::Load, cx);
            view
        });
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| view.should_close(cx))
                .unwrap_or(true)
        });
        view
    }

    fn should_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.proof.is_some() && (self.active.is_some() || self.proof_dirty(cx)) {
            self.session.error = Some("Finish or discard your edit before closing.".into());
            cx.notify();
            return false;
        }
        let top = self.top_row();
        if let Some(s) = &mut self.series
            && let Some(id) = s.snapshot.current.clone()
        {
            s.snapshot.scroll.insert(id, top);
        }
        self.persist();
        if self.active.is_none() && self.chat.cancel.is_none() {
            return true;
        }
        self.closing = true;
        if let Some(cancel) = &self.chat.cancel {
            cancel.cancel()
        }
        if let Some(job) = &mut self.active {
            job.cancel()
        }
        cx.notify();
        false
    }
    fn idle(&self) -> bool {
        self.media.is_none() && !self.picking && self.active.is_none() && self.chat.cancel.is_none()
    }

    pub(super) fn zh(&self) -> bool {
        self.prefs.language == "zh"
    }

    pub(super) fn tr(&self, en: &'static str, zh_cn: &'static str) -> &'static str {
        crate::locale::pick(self.zh(), en, zh_cn)
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        if let Command::Open(path) = &command
            && self.series.is_none()
            && self.tabs.reopen(path).is_some()
        {
            self.open_tab(path.clone(), cx);
            return;
        }
        if let Command::Open(path) = &command
            && let Some(s) = &self.series
            && let Ok(rel) = path.strip_prefix(&s.root)
            && let Some((id, src)) = s.snapshot.episodes.iter().find_map(|ep| {
                ep.choices
                    .iter()
                    .find(|src| src.path() == rel)
                    .map(|src| (ep.id.clone(), src.clone()))
            })
        {
            self.select_file(&id, &src, cx);
            return;
        }
        self.menu = None;
        self.options = false;
        self.session.reset_status();
        self.next_id += 1;
        let id = self.next_id;
        let episode = matches!(command, Command::Episode(_));
        let loading = matches!(command, Command::Load);
        cx.notify();
        if let Command::Open(path) = &command
            && path.is_file()
            && !subbake_app::inspection::is_supported_subtitle_path(path)
        {
            self.ask_media(
                tasks::MediaInput {
                    path: path.clone(),
                    episode: None,
                },
                cx,
            );
            return;
        }
        let (active, updates) = match Active::start(id, command) {
            Ok(pair) => pair,
            Err(error) => {
                self.session.error = Some(error.to_string());
                return;
            }
        };
        if !episode {
            self.close_details(cx);
        }
        self.active = Some(active);
        cx.spawn(async move |this, cx| {
            loop {
                let update = updates.recv().await.ok();
                let finished = !matches!(update, Some(Update::Progress(_)));
                let result = this.update(cx, |view, cx| {
                    let Some(active) = view.active.as_mut().filter(|a| a.id == id) else {
                        return;
                    };
                    cx.notify();
                    if let Some(Update::Progress(p)) = update {
                        if episode && let Some(s) = &mut view.series {
                            let stats = active.details();
                            if let Some(left) = stats.remaining {
                                s.snapshot.queue.timing.project(stats.elapsed, left);
                            }
                        }
                        active.progress = Some(p);
                        return;
                    }
                    if let Some(Update::Finished(Ok(Outcome::Episode(job)))) = &update
                        && job.translation.outcome.output_path.is_some()
                        && let Some(s) = &mut view.series
                    {
                        s.snapshot.queue.timing.complete(active.details().elapsed);
                    }
                    let suggesting = active.suggesting;
                    view.active = None;

                    match update {
                        Some(Update::Finished(Ok(outcome))) => view.finish(outcome, loading, cx),
                        Some(Update::Finished(Err(e))) if e.is_cancelled() => {
                            view.session.message = Some("Task cancelled".into())
                        }
                        Some(Update::Finished(Err(e))) if loading => {
                            view.session.config_error = Some(tasks::message(&e))
                        }
                        Some(Update::Finished(Err(e))) => {
                            view.session.error = Some(tasks::message(&e))
                        }
                        _ => {
                            view.session.error =
                                Some("Worker stopped unexpectedly. Try again.".into())
                        }
                    }
                    if suggesting && view.proof_dirty(cx) {
                        view.schedule_save(cx);
                    }
                    if episode {
                        view.end_job(cx);
                    }
                    if !episode || (view.active.is_none() && !view.queue_waiting()) {
                        view.close_details(cx);
                    }
                    if view.closing && view.chat.cancel.is_none() {
                        cx.quit();
                        return;
                    }
                    if let Some(path) = view.startup.take() {
                        view.run(Command::Open(path), cx);
                    }
                });
                if finished || result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn finish(&mut self, outcome: Outcome, loading: bool, cx: &mut Context<Self>) {
        if let Some(path) = match &outcome {
            Outcome::Series(s) => Some(&s.root),
            Outcome::Opened(d) => Some(&d.input.document.path),
            _ => None,
        } {
            self.prefs.remember(path);
            if self.prefs.save_recent().is_err() {
                self.session.error = Some("Cannot save recent items".into());
            }
        }
        let session = &mut self.session;
        match outcome {
            Outcome::Aligned(r) => {
                self.timing.open(r, self.selected.unwrap_or(0));
                self.terminal.visible = false
            }
            Outcome::Published(path) => session.message = Some(format!("Saved {}", path.display())),
            Outcome::Revised(kind, change, quality) => {
                self.finish_change(kind, change, quality, cx)
            }
            Outcome::Suggested(text) => {
                if let Some(p) = &mut self.proof {
                    p.suggestion = Some(text);
                }
            }
            Outcome::Models(models) => {
                self.local.items = models;
                session.message = Some("Model status updated".into());
            }
            Outcome::Tracks(input, tracks) => {
                self.media = Some(media::Prompt {
                    input,
                    tracks: Some(tracks),
                })
            }
            Outcome::Imported(doc, coarse, input, track) => {
                self.imported(doc, coarse, input, track, cx)
            }
            Outcome::Series(series) => {
                self.chat = agent::Chat::new(cx);
                self.memory = None;
                self.report = None;
                self.attach(series, cx)
            }
            Outcome::Episode(result) => self.record(*result, cx),
            Outcome::Opened(doc) => {
                self.memory = None;
                self.report = None;
                if self.series.take().is_some() {
                    self.chat = agent::Chat::new(cx);
                    session.document = None;
                    self.find = None;
                    self.selected = None;
                    self.issues = false;
                    self.scroll = UniformListScrollHandle::new();
                    self.tabs = Default::default();
                    self.tree = Default::default();
                    if let Some(c) = &mut session.config {
                        c.select_profile(c.file.default_profile.clone())
                    }
                }
                if !self.open_tab(doc.input.document.path.clone(), cx) {
                    self.session.document = Some(*doc);
                }
            }
            Outcome::Config(config) => {
                session.config = Some(*config);
                session.config_error = None;
                if !loading {
                    session.message = Some("Settings saved".into());
                    if let Some(editor) = &mut self.editor {
                        editor.saved(session, cx);
                    }
                }
            }
            Outcome::Revealed(key) => {
                if let Some(e) = &mut self.editor {
                    e.reveal(key, cx);
                }
            }
            Outcome::Connected(text, models) => {
                if let Some(e) = &mut self.editor
                    && let Some(models) = models
                {
                    e.set_models(models);
                }
                session.message = Some(text);
            }
            Outcome::Confirm(request) => session.pending = Some(request),
            Outcome::Translated(result) => {
                let outcome = &result.outcome;
                session.message = Some(match &outcome.output_path {
                    Some(path) => format!("Saved to {}", path.display()),
                    None => format!(
                        "Dry run complete · {} batches planned · No file written",
                        outcome.result.planned_batches.len()
                    ),
                });
                if let Some(document) = &mut session.document {
                    document.translated(*result);
                    self.issues = false;
                    self.refresh_find(true, cx);
                }
            }
        }
    }

    fn pick(&mut self, save: bool, cx: &mut Context<Self>) {
        self.dialog(save, false, cx)
    }
    fn dialog(&mut self, save: bool, folder: bool, cx: &mut Context<Self>) {
        if !self.idle() || self.editor.is_some() {
            return;
        }
        let dialog = if save {
            let Some(doc) = &self.session.document else {
                return;
            };
            let Some(Ok(settings)) = self.session.config.as_ref().map(|c| c.settings()) else {
                return;
            };
            let Ok(path) = doc
                .suggested(&settings)
                .and_then(|p| Ok(std::path::absolute(p)?))
            else {
                return;
            };
            let picker = cx.prompt_for_new_path(
                path.parent().unwrap_or(&path),
                path.file_name().and_then(|f| f.to_str()),
            );
            async move {
                picker
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
            }
            .boxed_local()
        } else {
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: !folder,
                directories: folder,
                multiple: false,
                prompt: Some(if folder { "Open folder" } else { "Open file" }.into()),
            });
            async move {
                picker
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
                    .map(|paths| paths.and_then(|mut paths| paths.pop()))
            }
            .boxed_local()
        };
        self.menu = None;
        self.picking = true;
        self.session.reset_status();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = dialog.await;
            let _ = this.update(cx, |view, cx| {
                view.picking = false;
                match result {
                    Ok(Some(path)) if save => {
                        if let Some(doc) = &mut view.session.document {
                            doc.destination = Some(path);
                        }
                    }
                    Ok(Some(path)) => view.run(Command::Open(path), cx),
                    Ok(None) => {}
                    Err(error) => view.session.error = Some(format!("File picker failed. {error}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn status(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let mut bar = row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .px_2()
            .gap_2()
            .text_color(t.muted)
            .text_xs();
        if let Some(active) = &self.active {
            bar = bar.child(self.task_progress(active, width, cx));
            if active.translation
                && s.document.is_some()
                && self.report.is_none()
                && self.memory.is_none()
                && self.editor.is_none()
            {
                return bar;
            }
            return bar.justify_between().child(
                button(t, "cancel", self.tr("Cancel", "取消"), !active.cancelling)
                    .h(px(26.))
                    .text_xs()
                    .on_click(cx.listener(|view, _, _, cx| {
                        if let Some(active) = &mut view.active {
                            active.cancel();
                            cx.notify();
                        }
                    })),
            );
        }
        if self.queue_waiting() && s.pending.is_none() {
            bar = bar.child(self.paused_queue_trigger(cx));
        }
        if let Some(pending) = &s.pending {
            let path = pending
                .output_path
                .as_deref()
                .unwrap_or(&pending.input_path);
            return bar
                .text_color(t.warning)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .max_h(px(26.))
                        .id("overwrite-path")
                        .overflow_y_scroll()
                        .child(if self.zh() {
                            format!("替换已存在的文件 {}？", path.display())
                        } else {
                            format!("Replace existing file {}?", path.display())
                        }),
                )
                .child(
                    button(t, "decline", self.tr("Cancel", "取消"), true)
                        .h(px(26.))
                        .text_xs()
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.session.pending = None;
                            cx.notify();
                        })),
                )
                .child(
                    button(t, "confirm", self.tr("Replace", "替换"), true)
                        .h(px(26.))
                        .text_xs()
                        .text_color(t.danger)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Some(mut request) = view.session.pending.take() {
                                request.overwrite = true;
                                view.run(Command::Translate(request), cx);
                            }
                        })),
                );
        }
        let (color, message) = if let Some(error) = s.error.as_ref().or(s.config_error.as_ref()) {
            (t.danger, error.clone())
        } else if let Some(text) = &s.message {
            (t.accent, text.clone())
        } else if let Some(doc) = &s.document {
            {
                let path = &doc.input.document.path;
                let display = self
                    .series
                    .as_ref()
                    .and_then(|s| path.strip_prefix(&s.root).ok())
                    .unwrap_or(path);
                (t.muted, display.display().to_string())
            }
        } else {
            (t.muted, self.tr("Ready", "就绪").into())
        };
        let has_notice = s.error.is_some() || s.config_error.is_some() || s.message.is_some();
        bar = bar
            .when(has_notice, |bar| {
                bar.child(div().size(px(7.)).rounded_full().bg(color))
            })
            .child(
                div()
                    .id("status")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(color)
                    .child(message),
            );
        if let Some(path) = s
            .document
            .as_ref()
            .and_then(|d| d.result.as_ref())
            .and_then(|r| r.outcome.output_path.clone())
        {
            bar = bar.child(
                button(
                    t,
                    "reveal",
                    self.tr("Show in folder", "在文件夹中显示"),
                    true,
                )
                .h(px(26.))
                .text_xs()
                .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
        bar
    }
    fn splitter(&self, right: bool, cx: &Context<Self>) -> Div {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(6.))
            .when(right, |d| d.left_0())
            .when(!right, |d| d.right_0())
            .cursor(gpui::CursorStyle::ResizeColumn)
            .hover(|d| d.bg(self.theme.tint))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, _, _, _| v.drag = Some(right)),
            )
    }
    fn toggle_agent(&mut self, cx: &mut Context<Self>) {
        self.app_menu = None;
        if self.editor.is_none() {
            self.agent = !self.agent;
            self.options = false;
            self.menu = None;
            cx.notify();
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.prefs.is_dark(window);
        let now = std::time::Instant::now();
        let check_due = self
            .css_checked_at
            .is_none_or(|last| now.saturating_duration_since(last).as_secs_f32() >= 1.0);
        if check_due {
            self.css_checked_at = Some(now);
            let mtime = crate::css_theme::file_mtime(&self.prefs.css_path);
            if mtime.is_some() && mtime != self.css_file_mtime {
                self.reload_css();
            }
        }
        self.theme = Theme::from_preferences_with(&self.prefs, dark);
        self.css_overrides.apply(&mut self.theme);
        let rem_pct = self
            .css_overrides
            .font_scale
            .unwrap_or(self.prefs.font_scale);
        let target_rem = px(16. * f32::from(rem_pct) / 100.);
        if (f32::from(window.rem_size()) - f32::from(target_rem)).abs() > 0.01 {
            window.set_rem_size(target_rem);
        }
        let wanted_bg = self.prefs.background();
        if self.last_window_background != Some(wanted_bg) {
            window.set_background_appearance(wanted_bg);
            self.last_window_background = Some(wanted_bg);
            self.applied_blur_key = None;
        }
        let display_scale = window.scale_factor();
        let blur_key = (
            self.prefs.material,
            (f32::from(window.viewport_size().width) * display_scale)
                .round()
                .max(1.) as u32,
            (f32::from(window.viewport_size().height) * display_scale)
                .round()
                .max(1.) as u32,
        );
        if self.applied_blur_key != Some(blur_key) {
            crate::backdrop::apply_x11_blur(window, &self.prefs);
            self.applied_blur_key = Some(blur_key);
        }
        let t = self.theme;
        let root_font_family = self
            .css_overrides
            .font_family
            .clone()
            .or_else(|| self.prefs.ui_font_family().map(str::to_owned));
        let editing = self.editor.is_some();
        if self.media.is_some() && !self.focus.is_focused(window) {
            self.focus.focus(window, cx);
        }
        let client = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        );
        let floating = client && !window.is_maximized() && !window.is_fullscreen();
        let edge = if floating {
            px(self.prefs.corners.radius())
        } else {
            px(0.)
        };
        if client {
            window.set_client_corner_radii(gpui::Corners::all(edge));
        }

        let animate = self.prefs.motion && !editing;
        let open = (self.agent || self.options) && !editing;
        let switching = open && self.reveal.visible() && self.last_options != self.options;
        if open {
            self.last_options = self.options;
        }
        let reduce_motion = cx.reduce_motion();
        let pace = self.prefs.pace_factor();
        let reveal = self
            .reveal
            .update(open, animate && !switching, reduce_motion, pace, window);
        let files = self.series.as_ref().is_some_and(|s| !s.snapshot.collapsed);
        let left_slide = self.left_reveal.update(
            files && !editing,
            animate && self.series.is_some(),
            reduce_motion,
            pace,
            window,
        );
        let titlebar = row()
            .w_full()
            .h(px(BAR_HEIGHT))
            .rounded_tl(edge)
            .rounded_tr(edge)
            .bg(t.surface)
            .border_b_1()
            .border_color(t.line)
            .flex_none()
            .px_2()
            .gap_1()
            .child(self.menu_strip(cx))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_2()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|v, e: &gpui::MouseDownEvent, w, cx| {
                            if v.app_menu.take().is_some() {
                                cx.notify();
                                return;
                            }
                            v.move_start = None;
                            if e.click_count == 2 {
                                chrome::toggle_zoom(w)
                            } else {
                                v.move_start = Some(e.position)
                            }
                        }),
                    )
                    .on_mouse_down(gpui::MouseButton::Right, |e, w, _| {
                        w.show_window_menu(e.position)
                    }),
            )
            .when(!editing, |bar| {
                let open_tip = self.tr("Open file (Ctrl+O)", "打开文件 (Ctrl+O)");
                let settings_tip = self.tr("Settings (Ctrl+,)", "设置 (Ctrl+,)");
                bar.child(
                    tool(t, "title-open-file")
                        .size(px(28.))
                        .px_0()
                        .justify_center()
                        .when(!self.idle(), |d| d.opacity(0.45))
                        .child(icon("folder", t.muted).size(px(16.)))
                        .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, open_tip.into())).into())
                        .on_click(cx.listener(|v, _, _, cx| {
                            if v.idle() {
                                v.pick(false, cx);
                            }
                        })),
                )
                .child(
                    tool(t, "title-settings")
                        .size(px(28.))
                        .px_0()
                        .justify_center()
                        .child(icon("gear", t.muted).size(px(16.)))
                        .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, settings_tip.into())).into())
                        .on_click(cx.listener(|v, _, w, cx| v.settings(w, cx))),
                )
            })
            .when(editing, |el| {
                el.child(
                    tool(t, "back")
                        .h(px(28.))
                        .text_xs()
                        .child(icon("collapse", t.muted))
                        .child(self.tr("Back to workspace", "返回工作区"))
                        .on_click(cx.listener(|v, _, w, cx| v.settings(w, cx))),
                )
            })
            .when(client, |d| {
                d.child(div().w(px(1.)).h(px(18.)).bg(t.line))
                    .child(self.controls(window, cx))
            });
        if self.timing.review.as_ref().is_some_and(|r| {
            Some(&r.preview.source)
                != self
                    .session
                    .document
                    .as_ref()
                    .map(|d| &d.input.document.path)
        }) {
            self.timing = Default::default();
            self.drag_time = None;
        }
        if let Some(i) = self.selected {
            self.timing.index = i;
            self.timing.step(0);
        }
        let shown = self.terminal.visible && !editing;
        let slide = self.terminal.slide.update(
            shown,
            self.prefs.motion && !editing,
            reduce_motion,
            pace,
            window,
        );
        let height = self
            .terminal
            .height
            .min((f32::from(window.viewport_size().height) - 2. * BAR_HEIGHT).max(0.));
        let width = f32::from(window.viewport_size().width);
        let left = self.left.min(width) * left_slide;
        let right = self.right.min(width) * reveal;
        // Use the fully opened panel for the breakpoint to avoid changing
        // layout halfway through an animated reveal. Resizing remains unrestricted.
        let drawer = width - left - self.right.min(width) < 560.;
        let center = (width - left - if drawer { 0. } else { right }).max(0.);
        let term = if slide > 0. {
            let width = center;
            Some(
                div()
                    .w_full()
                    .h(px(height * slide))
                    .flex_none()
                    .overflow_hidden()
                    .child(self.terminal_panel(width, height, window, cx)),
            )
        } else {
            None
        };
        let workspace = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .text_color(t.text)
            .text_sm()
            .child(if let Some(editor) = &self.editor {
                self.settings_panel(editor, cx)
            } else {
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .when(left > 0., |el| {
                        el.child(
                            div()
                                .w(px(left))
                                .h_full()
                                .relative()
                                .flex_none()
                                .overflow_hidden()
                                .child(
                                    self.browser(cx)
                                        .absolute()
                                        .top_0()
                                        .right_0()
                                        .w(px(self.left.min(width))),
                                ),
                        )
                    })
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .h_full()
                            .child(column().flex_1().min_h_0().child(
                                if let Some(r) = &self.report {
                                    self.report_panel(r, cx).bg(t.bg)
                                } else if let Some(e) = &self.memory {
                                    self.memory_panel(e, cx).bg(t.bg)
                                } else {
                                    self.editor_area(center, cx)
                                },
                            ))
                            .when(self.timing.visible && !editing, |el| {
                                el.child(self.timeline(center, cx))
                            })
                            .children(term),
                    )
            });
        column()
            .size_full()
            .relative()
            .text_color(t.text)
            .text_sm()
            .when_some(root_font_family, |d, fam| d.font_family(fam))
            .track_focus(&self.focus)
            .on_mouse_move(cx.listener(|v, e: &gpui::MouseMoveEvent, window, cx| {
                if let Some((x, _, _, delta)) = &mut v.drag_time {
                    *delta = f32::from(e.position.x) - *x;
                    cx.notify();
                    return;
                }
                if v.terminal.resize_split(e) {
                    cx.notify();
                    return;
                }
                if v.terminal.resizing {
                    if e.pressed_button == Some(gpui::MouseButton::Left) {
                        let h = f32::from(window.viewport_size().height);
                        v.terminal.height = (h - f32::from(e.position.y) - BAR_HEIGHT)
                            .clamp(0., (h - BAR_HEIGHT * 2.).max(0.));
                        cx.notify();
                        return;
                    }
                    v.terminal.resizing = false;
                }
                if v.opacity_drag.is_some() {
                    if e.pressed_button == Some(gpui::MouseButton::Left) {
                        v.slide(e.position.x.into(), window, cx)
                    } else {
                        v.end_slide(window, cx)
                    }
                    return;
                }
                if e.pressed_button != Some(gpui::MouseButton::Left) {
                    v.move_start = None;
                } else if let Some(start) = v.move_start
                    && (e.position - start).magnitude() > 3.0
                {
                    v.move_start = None;
                    window.start_window_move();
                    return;
                }
                if let Some(right) = v.drag {
                    if e.pressed_button != Some(gpui::MouseButton::Left) {
                        v.drag = None;
                        return;
                    }
                    if right {
                        v.right = f32::from(window.viewport_size().width - e.position.x)
                            .clamp(0., f32::from(window.viewport_size().width));
                    } else {
                        v.left = f32::from(e.position.x)
                            .clamp(0., f32::from(window.viewport_size().width))
                    }
                    cx.notify()
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|v, e: &gpui::MouseUpEvent, w, cx| {
                    if let Some((x, ratio, edge, _)) = v.drag_time.take()
                        && let Some(r) = &mut v.timing.review
                    {
                        cx.notify();
                        let ms = ((f32::from(e.position.x) - x) * ratio).round() as i64;
                        if ms != 0 {
                            r.adjust(
                                v.timing.index,
                                if edge == 2 { 0 } else { ms },
                                if edge == 1 { 0 } else { ms },
                            );
                            cx.notify()
                        }
                    }
                    v.terminal.stop_split_drag();
                    if v.terminal.resizing && v.terminal.height == 0. {
                        v.terminal.height = 245.;
                        v.toggle_terminal(w, cx)
                    }
                    v.terminal.resizing = false;
                    v.end_slide(w, cx);
                    v.move_start = None;
                    if let Some(right) = v.drag.take() {
                        if right && v.right == 0. {
                            v.agent = false;
                            v.options = false;
                            v.right = 400.;
                            v.reveal = Default::default();
                        }
                        if !right && v.left == 0. {
                            if let Some(s) = &mut v.series {
                                s.snapshot.collapsed = true;
                            }
                            v.left = 248.;
                            v.left_reveal = Default::default();
                        }
                        cx.notify();
                        v.persist();
                    }
                }),
            )
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && view.close_details(cx) {
                    cx.stop_propagation();
                    return;
                }
                if view.proof.is_some() {
                    view.proof_key(key, window, cx);
                    return;
                }
                if key.key == "f7" && view.editor.is_none() && view.palette.is_none() {
                    view.toggle_timing(window, cx);
                    return;
                }
                if key.key == "f2"
                    && view.palette.is_none()
                    && view.editor.is_none()
                    && !view.terminal.focus.is_focused(window)
                {
                    view.edit_cue(window, cx);
                    cx.stop_propagation();
                    return;
                }
                if view.media.is_some() {
                    if key.key == "escape" {
                        view.media = None;
                        cx.notify()
                    }
                    cx.stop_propagation();
                    return;
                }
                if view.editor.is_none() && view.palette.is_none() {
                    if key.modifiers.control
                        && matches!(key.key.as_str(), "`" | "grave" | "backtick")
                    {
                        view.toggle_terminal(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if view.terminal.visible
                        && view.terminal.focus.is_focused(window)
                        && !(key.modifiers.control && key.key == ",")
                    {
                        view.terminal_key(key, window, cx);
                        cx.stop_propagation();
                        return;
                    }
                }
                if key.modifiers.control && view.app_menu.take().is_some() {
                    cx.notify()
                }
                if view.app_menu.is_some() && !key.modifiers.control {
                    view.menu_key(&key.key, window, cx);
                    cx.stop_propagation();
                } else if key.key == "f10" && view.palette.is_none() {
                    view.open_menu(false, window, cx);
                } else if view.palette.is_some() {
                    view.palette_key(&key.key, window, cx);
                    if matches!(key.key.as_str(), "up" | "down" | "escape" | "enter") {
                        cx.stop_propagation();
                    }
                } else if view.find_key(event, window, cx) {
                    cx.stop_propagation();
                } else if key.modifiers.control
                    && matches!(key.key.as_str(), "w" | "tab")
                    && view.editor.is_none()
                {
                    view.tab_key(key.key == "w", key.modifiers.shift, cx);
                    cx.stop_propagation();
                } else if key.modifiers.control && key.key == "p" {
                    view.launch(!key.modifiers.shift && view.editor.is_none(), window, cx);
                } else if key.modifiers.control && key.key == "," {
                    view.settings(window, cx)
                } else if key.key == "j" && (key.modifiers.control || key.modifiers.platform) {
                    view.toggle_agent(cx);
                } else if key.key == "o" && (key.modifiers.control || key.modifiers.platform) {
                    view.dialog(false, key.modifiers.shift, cx);
                } else if key.key == "b" && key.modifiers.control {
                    view.toggle_browser(cx);
                } else if key.key == "enter" && (key.modifiers.control || key.modifiers.platform) {
                    if !view.send_focused(window, cx)
                        && view.report.is_none()
                        && view.memory.is_none()
                        && view.editor.is_none()
                    {
                        view.translate(cx);
                    }
                } else if key.key == "escape" {
                    if view.menu.is_some() {
                        view.menu = None;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if drawer && view.agent && view.menu.is_none() {
                        view.toggle_agent(cx);
                        return;
                    }
                    if view.menu.is_none()
                        && !view.options
                        && view.selected.is_none()
                        && let Some(active) = &mut view.active
                    {
                        active.cancel();
                    }
                    view.menu = None;
                    view.options = false;
                    view.session.pending = None;
                    view.selected = None;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|view, drop: &ExternalPaths, _, cx| {
                if !view.idle()
                    || view.editor.is_some()
                    || view.palette.is_some()
                    || view.proof.is_some()
                {
                    return;
                }
                if let [path] = drop.paths() {
                    view.run(Command::Open(path.clone()), cx);
                } else {
                    view.session.error = Some(
                        view.tr("Drop one subtitle file at a time", "每次请拖入一个字幕文件")
                            .into(),
                    );
                    cx.notify();
                }
            }))
            .child(titlebar)
            .child(
                div()
                    .flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(workspace)
                    .when(drawer && reveal > 0., |el| {
                        el.child(
                            div()
                                .id("drawer-backdrop")
                                .absolute()
                                .inset_0()
                                .occlude()
                                .bg(gpui::rgba(0x00000066))
                                .opacity(reveal)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if v.agent {
                                        v.toggle_agent(cx)
                                    } else if v.options {
                                        v.toggle_options(cx)
                                    }
                                })),
                        )
                    })
                    .when(reveal > 0., |el| {
                        let pane = (if self.last_options {
                            self.sidebar(cx)
                        } else {
                            self.agent_panel(window, cx)
                        })
                        .w(px(self.right.min(width)))
                        .h_full()
                        .overflow_hidden()
                        .relative()
                        .child(self.splitter(true, cx));
                        let pane = if self.prefs.motion {
                            pane.with_animation(
                                if self.last_options {
                                    "dock-pane-options"
                                } else {
                                    "dock-pane-agent"
                                },
                                Animation::new(
                                    Duration::from_millis((120.0 * pace).round() as u64),
                                )
                                .with_easing(ease_out_quint()),
                                |d, delta| d.opacity(delta),
                            )
                            .into_any_element()
                        } else {
                            pane.into_any_element()
                        };
                        el.child(
                            div()
                                .w(px(right))
                                .flex_none()
                                .h_full()
                                .overflow_hidden()
                                .when(drawer, |p| p.absolute().right_0().top_0().occlude())
                                .child(pane),
                        )
                    }),
            )
            .child(self.footer(width, cx).rounded_bl(edge).rounded_br(edge))
            .when_some(self.details_panel(width, window, cx), |d, panel| {
                d.child(panel)
            })
            .when_some(self.app_menu, |d, state| {
                d.child(self.menu_popup(state, window, cx))
            })
            .when(floating, chrome::borders)
            .when_some(self.media.as_ref(), |d, p| {
                d.child(self.media_dialog(p, cx))
            })
            .when_some(self.proof.as_ref(), |d, p| {
                d.child(self.proof_dialog(p, cx))
            })
            .when(self.palette.is_some(), |el| {
                el.child(self.palette_panel(cx))
            })
    }
}
