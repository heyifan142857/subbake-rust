use super::*;
use ratatui::widgets::{Row, Table};
use subbake_app::{proofreading::Revision, translation::TranslationRequest};
use subbake_runtime::state::{Change, Document, EditKind};
#[derive(Default)]
pub(super) struct Reader {
    tabs: Vec<Tab>,
    at: usize,
    pub pending: Option<Box<TranslationRequest>>,
}
pub(super) struct Tab {
    pub doc: Document,
    pub row: usize,
}
impl Reader {
    pub fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.at]
    }
    pub fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.at)
    }
    pub fn add(&mut self, doc: Document) {
        self.tabs
            .retain(|t| t.doc.input.document.path != doc.input.document.path);
        self.at = self.tabs.len();
        self.tabs.push(Tab { doc, row: 0 });
    }
    fn draw_empty(f: &mut Frame, a: Rect) {
        f.render_widget(
            Paragraph::new("\n\n  o   Open a subtitle or folder    ·    ?   Shortcuts").centered(),
            a,
        )
    }
    pub fn draw(&self, f: &mut Frame, a: Rect) {
        let Some(t) = self.current() else {
            return Self::draw_empty(f, a);
        };
        let d = &t.doc;
        let seg = &d.input.document.segments;
        let [tabs, main, detail] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(if d.pair().is_some() && a.height >= 14 {
                6
            } else {
                4
            }),
        ])
        .areas(a);
        let name = d
            .input
            .document
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        f.render_widget(
            Paragraph::new(format!(
                " [{}/{}] {name}   {} cues   {} flagged",
                self.at + 1,
                self.tabs.len(),
                seg.len(),
                d.flagged.len()
            ))
            .bold(),
            tabs,
        );

        let translated = |i: usize| {
            d.pair()?
                .translated
                .get(i)
                .filter(|v| v.id == seg[i].id)
                .map(|v| v.text.as_str())
        };
        let stacked = main.width < 70 && d.pair().is_some();
        let start = if stacked {
            t.row
                .saturating_sub(main.height.saturating_sub(1) as usize / 4)
        } else {
            t.row
                .saturating_sub(main.height.saturating_sub(1) as usize / 2)
        };
        let rows = seg
            .iter()
            .enumerate()
            .skip(start)
            .take(main.height as usize)
            .map(|(i, s)| {
                let mark = if d.flagged.contains(&s.id) { "!" } else { " " };
                let time = s.start.as_deref().unwrap_or(&s.id);
                let original = s.text.replace('\n', " ");
                let translation = translated(i).unwrap_or("").replace('\n', " ");
                let row = if stacked {
                    let short = time.split([',', '.']).next().unwrap_or(time);
                    Row::new([
                        format!("{mark}{short}"),
                        format!("{original}\n{translation}"),
                        String::new(),
                    ])
                    .height(2)
                } else {
                    Row::new([format!("{mark}{time}"), original, translation])
                };
                if i == t.row { row.reversed() } else { row }
            });
        let ratio = if d.pair().is_some() && !stacked {
            50
        } else {
            100
        };
        f.render_widget(
            Table::new(
                rows,
                [
                    Constraint::Length(if stacked { 9 } else { 14 }),
                    Constraint::Percentage(ratio),
                    Constraint::Percentage(100 - ratio),
                ],
            )
            .header(
                Row::new([
                    " TIME",
                    if stacked {
                        "ORIGINAL / TRANSLATION"
                    } else {
                        "ORIGINAL"
                    },
                    "TRANSLATION",
                ])
                .yellow(),
            ),
            main,
        );
        if let Some(s) = seg.get(t.row) {
            let issue = d
                .input
                .quality
                .issues
                .iter()
                .chain(d.output_quality().into_iter().flat_map(|q| q.issues.iter()))
                .filter(|i| i.segment_id == s.id)
                .map(|i| i.message.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            f.render_widget(
                Paragraph::new(vec![
                    Line::raw(s.text.replace('\n', " ")),
                    Line::raw(translated(t.row).unwrap_or("").replace('\n', " ")).cyan(),
                ])
                .wrap(Wrap { trim: false })
                .block(Block::bordered().title(format!(" #{}  {issue}", s.id))),
                detail,
            )
        }
    }
}
impl Studio {
    pub(super) fn reader_submit(&mut self, p: &str, v: String) {
        if self.reader.current().is_none() {
            return;
        }
        match p {
            "Type OVERWRITE" if v == "OVERWRITE" => {
                if let Some(mut r) = self.reader.pending.take() {
                    r.overwrite = true;
                    self.start(Command::Translate(r))
                }
            }
            "Destination" => self.reader.tab().doc.destination = Some(v.into()),
            "Find" => self.find(Some(v.to_lowercase())),
            "Edit" => self.edit(EditKind::Change, v),
            _ => self.status = "Cancelled".into(),
        }
    }
    fn find(&mut self, needle: Option<String>) {
        let t = self.reader.tab();
        let seg = &t.doc.input.document.segments;
        for n in 1..=seg.len() {
            let i = (t.row + n) % seg.len();
            let s = &seg[i];
            if match &needle {
                Some(v) => {
                    s.text.to_lowercase().contains(v)
                        || t.doc
                            .pair()
                            .and_then(|p| p.translated.get(i))
                            .is_some_and(|s| s.text.to_lowercase().contains(v))
                }
                None => t.doc.flagged.contains(&s.id),
            } {
                t.row = i;
                return;
            }
        }
        self.status = "No matches".into();
    }
    pub(super) fn reader_key(&mut self, k: K) {
        let len = self.reader.tabs.len();
        if len == 0 {
            return;
        }
        let busy = self.busy();
        let t = self.reader.tab();
        let end = t.doc.input.document.segments.len().saturating_sub(1);
        match k {
            K::Down | K::Char('j') => t.row = (t.row + 1).min(end),
            K::Up | K::Char('k') => t.row = t.row.saturating_sub(1),
            K::PageDown => t.row = (t.row + 12).min(end),
            K::PageUp => t.row = t.row.saturating_sub(12),
            K::Home => t.row = 0,
            K::End => t.row = end,
            K::Char('n') => self.find(None),
            K::Char('/') => self.ask("Find"),
            _ if busy => {}
            K::Char('[') => self.reader.at = (self.reader.at + len - 1) % len,
            K::Char(']') => self.reader.at = (self.reader.at + 1) % len,
            K::Char('w') => {
                self.reader.tabs.remove(self.reader.at);
                self.reader.at = self.reader.at.saturating_sub(1)
            }
            K::Char('d') => self.ask("Destination"),
            K::F(5) if self.queue.series.is_some() => {
                self.queue.visible = true;
                self.status = "Select an episode and press F5 to queue it".into()
            }
            K::F(5) => {
                let Some(c) = &self.config else {
                    self.status = "Check configuration".into();
                    return;
                };
                match c.settings().and_then(|s| t.doc.request(s)) {
                    Ok(r) => self.start(Command::Translate(Box::new(r))),
                    Err(e) => self.status = tasks::message(&e),
                }
            }
            K::F(2) => {
                if let Some(v) = t.doc.pair().and_then(|p| p.translated.get(t.row)) {
                    let text = v.text.clone();
                    self.ask("Edit");
                    self.input.set_text(text)
                } else {
                    self.status = "Translate first".into()
                }
            }
            K::Char('u') => self.edit(EditKind::Undo, String::new()),
            K::Char('r') => self.edit(EditKind::Redo, String::new()),
            _ => {}
        }
    }
    fn edit(&mut self, k: EditKind, after: String) {
        let t = self.reader.tab();
        let d = &t.doc;
        let (Some(pair), Some(out)) = (d.pair(), d.output_path()) else {
            return;
        };
        let Some(v) = pair.translated.get(t.row) else {
            return;
        };
        let Some(c) = (match k {
            EditKind::Change => Some(Change {
                index: t.row,
                before: v.text.clone(),
                after,
            }),
            EditKind::Undo => d.history.undo.last().cloned(),
            EditKind::Redo => d.history.redo.last().cloned(),
        }) else {
            return;
        };
        let edit = Revision {
            original: d.input.document.clone(),
            comparison: pair.clone(),
            output: out.to_owned(),
            index: c.index,
            text: if k == EditKind::Undo {
                c.before.clone()
            } else {
                c.after.clone()
            },
        };
        self.start(Command::Revise(Box::new(edit), k, c))
    }
}
