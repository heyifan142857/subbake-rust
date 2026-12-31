use super::*;
use crate::state::Document;
use subbake_app::{queue::JobState, workspace::EpisodeSource};

struct View {
    find: Option<find::Find>,
    document: Option<Document>,
    scroll: UniformListScrollHandle,
    selected: Option<usize>,
    issues: bool,
    chat: Option<agent::Chat>,
}
struct Tab {
    path: PathBuf,
    episode: Option<String>,
    source: Option<EpisodeSource>,
    // The active tab lends its view to Workspace.
    parked: Option<View>,
}
#[derive(Default)]
pub(super) struct Tabs {
    entries: Vec<Tab>,
    active: Option<usize>,
    strip: gpui::ScrollHandle,
}
impl Tabs {
    pub(super) fn reopen(&self, path: &std::path::Path) -> Option<usize> {
        self.entries.iter().position(|tab| tab.path == path)
    }
    pub(super) fn source_path(&self) -> Option<&std::path::Path> {
        self.entries
            .get(self.active?)?
            .source
            .as_ref()
            .map(EpisodeSource::path)
    }
    pub(super) fn active_path(&self) -> Option<&std::path::Path> {
        self.entries.get(self.active?).map(|t| t.path.as_path())
    }
    pub(super) fn background(&mut self, path: &std::path::Path) -> Option<&mut Document> {
        self.entries
            .iter_mut()
            .find(|t| t.path == path)?
            .parked
            .as_mut()?
            .document
            .as_mut()
    }
}
impl Workspace {
    fn park(&mut self, cx: &mut Context<Self>) {
        let top = self.top_row();
        if let Some(i) = self.tabs.active.take() {
            let tab = &mut self.tabs.entries[i];
            if let (Some(s), Some(id)) = (&mut self.series, &tab.episode) {
                s.snapshot.scroll.insert(id.clone(), top);
            }
            tab.parked = Some(View {
                find: self.find.take(),
                chat: self
                    .series
                    .is_none()
                    .then(|| std::mem::replace(&mut self.chat, agent::Chat::new(cx))),
                document: self.session.document.take(),
                scroll: std::mem::replace(&mut self.scroll, UniformListScrollHandle::new()),
                selected: self.selected.take(),
                issues: std::mem::take(&mut self.issues),
            });
        }
    }
    fn activate(&mut self, i: usize, cx: &mut Context<Self>) -> bool {
        if self.tabs.active == Some(i) {
            self.tabs.strip.scroll_to_item(i);
            cx.notify();
            return true;
        }
        let Some(tab) = self.tabs.entries.get(i) else {
            return false;
        };
        if let (Some(s), Some(id)) = (&mut self.series, &tab.episode) {
            let Some(ep) = s.snapshot.episodes.iter_mut().find(|ep| ep.id == *id) else {
                return false;
            };
            if ep.source != tab.source {
                if s.snapshot.queue.pending.contains(id)
                    || matches!(ep.state, JobState::Completed | JobState::Running)
                {
                    self.session.message=Some("This episode is using a different source. Create a revision or remove it from the queue first.".into());
                    cx.notify();
                    return false;
                }
                ep.source = tab.source.clone();
                ep.original = if matches!(ep.source, Some(EpisodeSource::Subtitle(_))) {
                    None
                } else {
                    tab.path.strip_prefix(&s.root).ok().map(PathBuf::from)
                };
            }
            s.snapshot.current = Some(id.clone());
        }
        self.park(cx);
        self.preview_id += 1;
        self.tabs.active = Some(i);
        self.tabs.strip.scroll_to_item(i);
        if let Some(view) = self.tabs.entries[i].parked.take() {
            self.session.document = view.document;
            self.scroll = view.scroll;
            self.issues = view.issues;
            if let Some(chat) = view.chat {
                self.chat = chat;
            }
            self.selected = view.selected;
            self.find = view.find;
            self.refresh_find(false, cx);
        }
        self.menu = None;
        self.options = false;
        self.memory = None;
        self.report = None;
        self.session.reset_status();
        self.persist();
        cx.notify();
        true
    }
    /// Returns true if this tab already has a loaded document.
    pub(super) fn open_tab(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        let episode = self.series.as_ref().and_then(|s| {
            s.snapshot
                .episodes
                .iter()
                .find(|ep| Some(&ep.id) == s.snapshot.current.as_ref())
        });
        let source = episode.and_then(|ep| ep.source.clone());
        let id = episode.map(|ep| ep.id.clone());
        let i = if let Some(i) = self.tabs.reopen(&path) {
            self.tabs.entries[i].source = source;
            i
        } else {
            self.tabs.entries.push(Tab {
                path,
                source,
                episode: id,
                parked: None,
            });
            self.tabs.entries.len() - 1
        };
        self.activate(i, cx);
        self.session.document.is_some()
    }
    fn tabs_available(&self) -> bool {
        self.editor.is_none()
            && self.media.is_none()
            && !self.picking
            && self.session.pending.is_none()
            && (self.series.is_some() || self.idle())
    }
    fn switch_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        if !self.tabs_available() {
            return;
        }
        if self.activate(i, cx) && self.session.document.is_none() && self.series.is_some() {
            self.preview_episode(cx)
        }
    }
    pub(super) fn tab_key(&mut self, close: bool, reverse: bool, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.active else { return };
        let n = self.tabs.entries.len();
        if close {
            self.close_tab(i, cx)
        } else {
            self.switch_tab((i + if reverse { n - 1 } else { 1 }) % n, cx)
        }
    }
    fn close_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        if !self.tabs_available() || i >= self.tabs.entries.len() {
            return;
        }
        let active = self.tabs.active == Some(i);
        if active {
            self.park(cx);
            self.preview_id += 1;
            self.options = false;
            self.session.reset_status();
        }
        self.tabs.entries.remove(i);
        if let Some(index) = self.tabs.active.as_mut()
            && *index > i
        {
            *index -= 1
        }
        if active && !self.tabs.entries.is_empty() {
            let next = i.min(self.tabs.entries.len() - 1);
            for offset in 0..self.tabs.entries.len() {
                self.switch_tab((next + offset) % self.tabs.entries.len(), cx);
                if self.tabs.active.is_some() {
                    break;
                }
            }
        }
        if self.tabs.entries.is_empty()
            && let Some(s) = &mut self.series
        {
            s.snapshot.current = None;
            self.persist();
        }
        cx.notify()
    }
    pub(super) fn editor_area(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut area = column().relative().flex_1().min_w_0().h_full().bg(t.bg);
        if !self.tabs.entries.is_empty() {
            let n = self.tabs.entries.len();
            let mut strip = row()
                .id("document-tabs")
                .overflow_x_scroll()
                .track_scroll(&self.tabs.strip)
                .h(px(34.))
                .flex_none()
                .bg(t.surface)
                .border_b_1()
                .border_color(t.line);
            for (i, tab) in self.tabs.entries.iter().enumerate() {
                let path = &tab.path;
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                let duplicate =
                    self.tabs.entries.iter().any(|other| {
                        other.path != *path && other.path.file_name() == path.file_name()
                    });
                let label = if duplicate {
                    format!(
                        "{}/{}",
                        path.parent()
                            .and_then(|p| p.file_name())
                            .unwrap_or_default()
                            .to_string_lossy(),
                        filename
                    )
                } else {
                    filename.into_owned()
                };
                let is_active = Some(i) == self.tabs.active;
                strip = strip.child(
                    row()
                        .id(("tab", i))
                        .relative()
                        .h_full()
                        .w(px(if duplicate { 212. } else { 170. }))
                        .flex_none()
                        .gap_1()
                        .px_2()
                        .cursor_pointer()
                        .border_r_1()
                        .border_color(t.line.opacity(0.55))
                        .text_xs()
                        .text_color(if is_active { t.text } else { t.muted })
                        .when(is_active, |r| {
                            r.bg(t.bg).font_weight(FontWeight::MEDIUM).child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .w_full()
                                    .h(px(1.))
                                    .bg(t.bg),
                            )
                        })
                        .hover(move |r| r.bg(if is_active { t.bg } else { t.raised }))
                        .when(n < 6, |r| {
                            r.child(
                                icon("cc", if is_active { t.accent } else { t.muted })
                                    .size(px(14.)),
                            )
                        })
                        .child(div().min_w_0().flex_1().truncate().child(label))
                        .child(
                            row()
                                .id(("close-tab", i))
                                .size(px(20.))
                                .flex_none()
                                .justify_center()
                                .rounded(px(t.radius * 0.7))
                                .hover(|r| r.bg(t.line))
                                .child(icon("x", t.muted).size(px(13.)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.close_tab(i, cx)
                                })),
                        )
                        .on_mouse_down(
                            gpui::MouseButton::Middle,
                            cx.listener(move |v, _, _, cx| v.close_tab(i, cx)),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.switch_tab(i, cx))),
                );
            }
            strip = strip.child(div().flex_1().min_w(px(8.))).child(
                tool(t, "tab-open-file")
                    .size(px(28.))
                    .px_0()
                    .justify_center()
                    .when(!self.idle(), |d| d.opacity(0.45))
                    .child(icon("plus", t.muted).size(px(15.)))
                    .tooltip(move |_, cx| {
                        cx.new(|_| dock::Hint(t, "Open file (Ctrl+O)".into()))
                            .into()
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if v.idle() {
                            v.pick(false, cx);
                        }
                    })),
            );
            area = area.child(strip)
        }
        area.child(self.preview_panel(width, cx))
    }
}

#[test]
fn tabs_match_paths_instead_of_basenames() {
    let mut tabs = Tabs::default();
    for season in ["Season 01", "Season 02"] {
        tabs.entries.push(Tab {
            path: PathBuf::from(season).join("E01.srt"),
            episode: None,
            source: None,
            parked: None,
        });
    }
    assert_eq!(
        tabs.reopen(std::path::Path::new("Season 02/E01.srt")),
        Some(1)
    );
    assert_eq!(tabs.reopen(std::path::Path::new("E01.srt")), None);
}
