use super::*;
use subbake_app::alignment::{Request, clock};
impl Studio {
    pub(super) fn align(&mut self, action: &str, arg: &str) {
        let Some(t) = self.reader.current() else {
            self.status = "Open a timed subtitle first".into();
            return;
        };
        let path = t.doc.input.document.path.clone();
        if arg.is_empty() {
            self.status = "Specify milliseconds or a media path".into();
            return;
        }
        let req = match action {
            "Shift ms" => {
                let Ok(ms) = arg.parse() else {
                    self.status = "Expected signed milliseconds".into();
                    return;
                };
                Request::shift(path, ms)
            }
            "Reference" => Request {
                subtitle: path,
                media: Some(arg.into()),
                mode: subbake_app::alignment::Mode::Reference,
            },
            "Qwen media" => Request {
                subtitle: path,
                media: Some(arg.into()),
                mode: self.timing.forced(),
            },
            _ => Request::sync(path, arg.into()),
        };
        self.start(Command::Align(req))
    }
    pub(super) fn timing_key(&mut self, k: K) {
        let p = &mut self.timing;
        match k {
            K::Esc => {
                p.visible = false;
                p.stop()
            }
            K::Char('r') => self.ask("Reference"),
            K::Char('m') => self.ask("Auto media"),
            K::Char('f') => self.ask("Qwen media"),
            K::Char('s') => self.ask("Shift ms"),
            K::Char('l') => p.next_language(),
            K::Up | K::Down if p.review.is_some() && self.reader.current().is_some() => {
                p.step(if k == K::Up { -1 } else { 1 });
                self.reader.tab().row = p.index
            }
            K::Char('p') => {
                if let Err(e) = p.play() {
                    self.status = e.to_string()
                }
            }
            _ => {
                if let Some(r) = &mut p.review {
                    match k {
                        K::Char(' ') => r.toggle(p.index),
                        K::Char('a') => r.select(false),
                        K::Char('u') => r.undo(),
                        K::Left => r.adjust(p.index, -50, -50),
                        K::Right => r.adjust(p.index, 50, 50),
                        K::Enter => {
                            let cmd = Command::Publish(r.clone());
                            self.start(cmd)
                        }
                        _ => (),
                    }
                }
            }
        }
    }
    pub(super) fn timeline(&self, f: &mut Frame, a: Rect) {
        let p = &self.timing;
        let mut lines = vec![
            Line::styled(
                format!(
                    " r Reference · m Auto sync · s Shift · f Qwen · l Language [{}] · Esc Close",
                    p.language()
                ),
                self.accent(),
            ),
            Line::raw(" ↑↓ Cue · ←→ 50ms · Space Toggle · a Safe · p Play · u Undo · Enter Export"),
        ];
        if let Some(r) = &p.review {
            lines.push(Line::raw(format!(
                " {} accepted / {}   ·   {}",
                r.decisions.iter().flatten().count(),
                r.decisions.len(),
                r.preview.output.display()
            )));
            let count = a.height.saturating_sub(5) as usize;
            for (i, c) in r
                .preview
                .changes
                .iter()
                .enumerate()
                .skip(p.index.saturating_sub(count / 2))
                .take(count)
            {
                let target = r.decisions[i].unwrap_or(c.aligned);
                let time = |ms| clock(ms, "vtt");
                let row = format!(
                    " {} {:>4} {}–{} → {}–{}  {}",
                    if r.decisions[i].is_some() {
                        "✓"
                    } else {
                        "·"
                    },
                    c.segment_id,
                    time(c.original.start_ms),
                    time(c.original.end_ms),
                    time(target.start_ms),
                    time(target.end_ms),
                    c.warnings.join(", ")
                );
                lines.push(Line::styled(
                    row,
                    if i == p.index {
                        self.accent().reversed()
                    } else {
                        Style::default()
                    },
                ))
            }
        } else {
            lines.push(Line::raw(
                " Open a timed subtitle and choose a mode. Qwen needs matching spoken text.",
            ))
        }
        f.render_widget(
            Paragraph::new(lines).block(Block::bordered().title(" Alignment · F7 ")),
            a,
        )
    }
}
#[test]
fn review_keys_do_not_write_until_export() {
    let mut s = Studio::default();
    s.key(KeyEvent::new(K::F(7), M::NONE));
    assert!(s.timing.visible);
    s.timing_key(K::Char('l'));
    assert_eq!(s.timing.language(), "zh");
    s.timing_key(K::Char('s'));
    assert_eq!(s.prompt, Some("Shift ms"));
    assert!(s.job.is_none())
}
