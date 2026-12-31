use super::agent::FileDrag;
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use subbake_app::workspace::{EpisodeSource, Workspace as Series};

fn tab_label_text(label: &str, zh: bool) -> &'static str {
    match label {
        "Files" => crate::locale::pick(zh, "Files", "文件"),
        "Episodes" => crate::locale::pick(zh, "Episodes", "剧集"),
        "Queue" => crate::locale::pick(zh, "Queue", "队列"),
        _ => crate::locale::pick(zh, "Files", "文件"),
    }
}

#[derive(Default)]
struct Folder {
    dirs: BTreeMap<PathBuf, Folder>,
    files: Vec<(String, EpisodeSource)>,
}
struct Entry {
    depth: usize,
    path: PathBuf,
    file: Option<(String, EpisodeSource)>,
}
#[derive(Default)]
pub(super) struct Tree {
    root: Folder,
    rows: Vec<Entry>,
    closed: BTreeSet<PathBuf>,
}
impl Folder {
    fn flatten(&self, closed: &BTreeSet<PathBuf>, depth: usize, rows: &mut Vec<Entry>) {
        for (path, dir) in &self.dirs {
            rows.push(Entry {
                path: path.clone(),
                depth,
                file: None,
            });
            if !closed.contains(path) {
                dir.flatten(closed, depth + 1, rows)
            }
        }
        for (id, source) in &self.files {
            rows.push(Entry {
                path: source.path().into(),
                depth,
                file: Some((id.clone(), source.clone())),
            });
        }
    }
}
impl Tree {
    pub(super) fn new(series: &Series) -> Self {
        let mut tree = Self::default();
        for ep in &series.snapshot.episodes {
            for source in &ep.choices {
                let mut folder = &mut tree.root;
                let mut path = PathBuf::new();
                if let Some(parent) = source.path().parent() {
                    for part in parent {
                        path.push(part);
                        tree.closed.insert(path.clone());
                        folder = folder.dirs.entry(path.clone()).or_default();
                    }
                }
                folder.files.push((ep.id.clone(), source.clone()))
            }
        }
        tree.refresh();
        tree
    }
    fn refresh(&mut self) {
        self.rows.clear();
        self.root.flatten(&self.closed, 0, &mut self.rows)
    }
    fn toggle(&mut self, path: &PathBuf) {
        if !self.closed.remove(path) {
            self.closed.insert(path.clone());
        }
        self.refresh()
    }
}
impl Workspace {
    pub(super) fn browser(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let Some(s) = &self.series else { return div() };
        let mut panel = column()
            .relative()
            .w(px(self.left))
            .flex_none()
            .h_full()
            .bg(t.surface)
            .border_r_1()
            .border_color(t.line)
            .child(
                row()
                    .h(px(34.))
                    .flex_none()
                    .gap_1()
                    .px_2()
                    .border_b_1()
                    .border_color(t.line)
                    .children(["Files", "Episodes", "Queue"].into_iter().enumerate().map(
                        |(i, label)| {
                            let selected = if self.files_view {
                                0
                            } else if self.queue_view {
                                2
                            } else {
                                1
                            };
                            tool(t, label)
                                .text_xs()
                                .h(px(25.))
                                .text_color(t.muted)
                                .when(i == selected, |r| r.bg(t.tint).text_color(t.accent))
                                .child(tab_label_text(label, self.zh()))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.files_view = i == 0;
                                    v.queue_view = i == 2;
                                    cx.notify()
                                }))
                        },
                    )),
            );
        if self.files_view {
            let name = s
                .root
                .file_name()
                .unwrap_or(s.root.as_os_str())
                .to_string_lossy()
                .into_owned();
            panel = panel
                .child(
                    row()
                        .h(px(36.))
                        .px_3()
                        .gap_2()
                        .child(icon("folder", t.accent).size(px(15.)))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name),
                        ),
                )
                .when(self.tree.rows.is_empty(), |d| {
                    d.child(
                        div()
                            .px_3()
                            .text_xs()
                            .text_color(t.muted)
                            .child(self.tr("No supported files", "没有支持的文件")),
                    )
                })
                .child(
                    gpui::uniform_list(
                        "project-tree",
                        self.tree.rows.len(),
                        cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                            let t = v.theme;
                            range
                                .filter_map(|i| {
                                    let entry = v.tree.rows.get(i)?;
                                    let path = entry.path.clone();
                                    let name = path.file_name()?.to_string_lossy().into_owned();
                                    let file = entry.file.clone();
                                    let selected = file.as_ref().is_some_and(|(_, source)| {
                                        v.tabs.source_path() == Some(source.path())
                                    });
                                    let symbol = match &file {
                                        None if v.tree.closed.contains(&path) => "expand",
                                        None => "down",
                                        Some((_, EpisodeSource::Subtitle(_))) => "cc",
                                        _ => "file",
                                    };
                                    let drag_path = if path.is_absolute() {
                                        path.clone()
                                    } else {
                                        v.series
                                            .as_ref()
                                            .map(|s| s.root.join(&path))
                                            .unwrap_or_else(|| path.clone())
                                    };
                                    Some(
                                        row()
                                            .id(("tree-row", i))
                                            .w_full()
                                            .h(px(t.row_h))
                                            .pl(px(14. + entry.depth as f32 * 15.))
                                            .pr_2()
                                            .gap_2()
                                            .cursor_pointer()
                                            .when(selected, |r| r.bg(t.tint).text_color(t.accent))
                                            .hover(|r| r.bg(t.raised))
                                            .on_drag(
                                                FileDrag {
                                                    path: drag_path,
                                                    theme: t,
                                                },
                                                |d, _, _, cx| cx.new(|_| d.clone()),
                                            )
                                            .child(
                                                icon(
                                                    symbol,
                                                    if selected { t.accent } else { t.muted },
                                                )
                                                .size(px(15.)),
                                            )
                                            .child(div().min_w_0().flex_1().truncate().child(name))
                                            .on_click(cx.listener(move |v, _, _, cx| {
                                                if let Some((id, src)) = &file {
                                                    v.select_file(id, src, cx)
                                                } else {
                                                    v.tree.toggle(&path);
                                                    cx.notify()
                                                }
                                            })),
                                    )
                                })
                                .collect()
                        }),
                    )
                    .flex_1(),
                )
        } else {
            panel = panel.child(self.episodes(cx))
        }
        panel.child(self.splitter(false, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_opens_with_all_subdirectories_closed() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let nested = tmp.path().join("Season 01/Subtitles");
        std::fs::create_dir_all(&nested)?;
        std::fs::write(nested.join("E01.srt"), "")?;
        let series = Series::open(tmp.path(), &Default::default())?;
        let mut tree = Tree::new(&series);
        assert_eq!(tree.rows.len(), 1);
        tree.toggle(&"Season 01".into());
        assert_eq!(tree.rows.len(), 2);
        assert!(tree.rows.iter().all(|row| row.file.is_none()));
        Ok(())
    }
    #[test]
    fn folding_a_folder_keeps_its_sibling_and_nested_state() {
        let mut tree = Tree::default();
        for season in ["Season 01", "Season 02"] {
            let root = PathBuf::from(season);
            let nested = root.join("Subtitles");
            tree.root
                .dirs
                .entry(root)
                .or_default()
                .dirs
                .entry(nested.clone())
                .or_default()
                .files
                .push((
                    "E01".into(),
                    EpisodeSource::Subtitle(nested.join("E01.srt")),
                ));
        }
        tree.refresh();
        assert_eq!(tree.rows.len(), 6);
        assert_eq!(tree.rows[2].depth, 2);
        tree.toggle(&"Season 01/Subtitles".into());
        tree.toggle(&"Season 01".into());
        assert_eq!(tree.rows.len(), 4);
        assert_eq!(
            tree.rows[3].path,
            PathBuf::from("Season 02/Subtitles/E01.srt")
        );
        tree.toggle(&"Season 01".into());
        assert_eq!(tree.rows.len(), 5);
    }
}
