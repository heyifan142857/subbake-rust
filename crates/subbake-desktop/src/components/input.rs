//! Configuration and multiline chat fields. Native input and IME use UTF-16 offsets,
//! while editing, shaping and selections use byte offsets at grapheme boundaries.
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point,
    ShapedLine, TextAlign, TextRun, UTF16Selection, Window, canvas, div, fill, point, prelude::*,
    px, rgba, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct Row {
    line: ShapedLine,
    start: usize,
    origin: Point<Pixels>,
}
pub struct Input {
    pub text: String,
    focus: FocusHandle,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    layout: Vec<Row>,
    multi: bool,
    embedded: bool,
    height_override: Option<f32>,
    masked: bool,
    pub stored_secret: bool,
}

fn byte_at(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (ix, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > utf16 {
            return ix;
        }
    }
    text.len()
}

const DOT: &str = "•";

// Shaped text uses UTF-8 byte offsets, even when every glyph is a dot.
fn display_offset(text: &str, byte: usize) -> usize {
    text[..byte].graphemes(true).count() * DOT.len()
}

fn source_offset(text: &str, byte: usize) -> usize {
    text.grapheme_indices(true)
        .nth(byte / DOT.len())
        .map_or(text.len(), |(i, _)| i)
}

impl Input {
    pub fn set_masked(&mut self, masked: bool) {
        self.masked = masked;
        self.layout.clear();
    }

    pub fn masked(&self) -> bool {
        self.masked
    }

    fn visual(&self, i: usize) -> usize {
        if self.masked {
            display_offset(&self.text, i)
        } else {
            i
        }
    }

    pub fn new(text: String, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            focus: cx.focus_handle(),
            cursor: text.len(),
            anchor: text.len(),
            text,
            marked: None,
            layout: vec![],
            multi: false,
            embedded: false,
            height_override: None,
            masked: false,
            stored_secret: false,
        })
    }

    pub fn add_mention(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let prefix = if self.cursor > 0 && !self.text[..self.cursor].ends_with(char::is_whitespace)
        {
            " "
        } else {
            ""
        };
        self.insert(None, &format!("{prefix}@{name} "));
        self.focus.focus(window, cx);
        window.notify_text_input_changed(&self.focus);
        cx.notify()
    }
    pub fn set_text(&mut self, text: String) {
        self.cursor = text.len();
        self.anchor = self.cursor;
        self.text = text;
        self.layout.clear();
        self.marked = None;
    }
    pub fn multiline(text: String, height: f32, cx: &mut App) -> Entity<Self> {
        let field = Self::new(text, cx);
        field.update(cx, |f, _| {
            f.multi = true;
            f.embedded = false;
            f.height_override = Some(height.max(60.));
        });
        field
    }
    pub fn composer(cx: &mut App) -> Entity<Self> {
        let field = Self::new(String::new(), cx);
        field.update(cx, |f, _| {
            f.multi = true;
            f.embedded = true;
        });
        field
    }
    pub fn focus_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.cursor = self.text.len();
        self.focus.focus(w, cx);
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    pub fn focus(&self, w: &mut Window, cx: &mut App) {
        self.focus.focus(w, cx);
    }
    pub fn composing(&self) -> bool {
        self.marked.is_some()
    }
    pub fn focused(&self, w: &Window) -> bool {
        self.focus.is_focused(w)
    }
    fn hit(&self, p: Point<Pixels>) -> Option<usize> {
        let r = self
            .layout
            .iter()
            .rev()
            .find(|r| p.y >= r.origin.y)
            .or(self.layout.first())?;
        let index = r.start + r.line.closest_index_for_x(p.x - r.origin.x);
        Some(if self.masked {
            source_offset(&self.text, index)
        } else {
            index
        })
    }
    fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        byte_at(&self.text, range.start)..byte_at(&self.text, range.end.max(range.start))
    }

    fn utf16(&self, range: Range<usize>) -> Range<usize> {
        self.text[..range.start].encode_utf16().count()
            ..self.text[..range.end].encode_utf16().count()
    }

    fn insert(&mut self, range: Option<Range<usize>>, value: &str) -> Range<usize> {
        let range = range
            .map(|r| self.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection());
        self.layout.clear();
        let value = if self.multi {
            value.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            value.replace(['\r', '\n'], "")
        };
        self.cursor = range.start + value.len();
        self.anchor = self.cursor;
        let inserted = range.start..self.cursor;
        self.text.replace_range(range, &value);
        inserted
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.control || key.modifiers.platform;
        let selected = self.selection();
        let previous = || {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let next = || {
            self.cursor
                + self.text[self.cursor..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        };
        match (command, key.key.as_str()) {
            (false, "enter") if self.multi && self.marked.is_none() => {
                self.insert(None, "\n");
            }
            (false, "up" | "down") if self.multi => {
                let start = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
                let offset = self.text[start..self.cursor].graphemes(true).count();
                let target = if key.key == "up" {
                    self.text[..start.saturating_sub(1)]
                        .rfind('\n')
                        .map_or(0, |i| i + 1)
                } else {
                    self.text[self.cursor..]
                        .find('\n')
                        .map_or(start, |i| self.cursor + i + 1)
                };
                self.cursor = target
                    + self.text[target..]
                        .split('\n')
                        .next()
                        .unwrap_or_default()
                        .graphemes(true)
                        .take(offset)
                        .map(str::len)
                        .sum::<usize>();
                if !key.modifiers.shift {
                    self.anchor = self.cursor;
                }
            }
            (true, "a") => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            (true, "c" | "x") => {
                if !self.masked && !selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.text[selected].to_owned(),
                    ));
                    if key.key == "x" {
                        self.insert(None, "");
                    }
                }
            }
            (true, "v") => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            (false, "backspace" | "delete") => {
                if selected.is_empty() {
                    self.anchor = if key.key == "backspace" {
                        previous()
                    } else {
                        next()
                    };
                }
                self.insert(None, "");
            }
            (false, "home" | "end" | "left" | "right") => {
                self.cursor = match key.key.as_str() {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" if !selected.is_empty() && !key.modifiers.shift => selected.start,
                    "right" if !selected.is_empty() && !key.modifiers.shift => selected.end,
                    "left" => previous(),
                    _ => next(),
                };
                if !key.modifiers.shift {
                    self.anchor = self.cursor;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.bytes(r);
        *actual = Some(self.utf16(range.clone()));
        Some(if self.masked {
            DOT.repeat(self.text[range].encode_utf16().count())
        } else {
            self.text[range].to_owned()
        })
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16(self.selection()),
            reversed: self.cursor < self.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.utf16(r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert(r, text);
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        select: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.insert(r, text);
        if let Some(sel) = select {
            let inserted = &self.text[range.clone()];
            self.anchor = range.start + byte_at(inserted, sel.start);
            self.cursor = range.start + byte_at(inserted, sel.end);
        }
        self.marked = (!range.is_empty()).then_some(range);
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.bytes(r);
        let row = self.layout.iter().rev().find(|r| r.start <= range.start)?;
        let x = |i: usize| {
            row.origin.x
                + row
                    .line
                    .x_for_index((self.visual(i) - row.start).min(row.line.text.len()))
        };
        Some(Bounds::from_corners(
            point(x(range.start), row.origin.y),
            point(x(range.end), row.origin.y + bounds.size.height.min(px(24.))),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.hit(p).map(|ix| self.utf16(0..ix).end)
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = cx.entity();
        let focused = self.focus.is_focused(window);
        div()
            .w_full()
            .h(px(self.height_override.unwrap_or(if self.multi {
                106.
            } else {
                36.
            })))
            .px_2()
            .py_1()
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(if self.embedded {
                gpui::transparent_black()
            } else if focused {
                rgba(0xd9873aff).into()
            } else {
                rgba(0xad907660).into()
            })
            .when(self.embedded, |d| d.px_0().py_0())
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|field, event: &MouseDownEvent, window, cx| {
                    field.focus.focus(window, cx);
                    if let Some(ix) = field.hit(event.position) {
                        field.cursor = ix;
                        if !event.modifiers.shift {
                            field.anchor = field.cursor;
                        }
                        if event.click_count > 1 {
                            field.anchor = 0;
                            field.cursor = field.text.len();
                        }
                    }
                    window.notify_text_selection_changed(&field.focus);
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let field = input.read(cx);
                        let focus = field.focus.clone();
                        let style = window.text_style();
                        let selected = field.visual(field.selection().start)
                            ..field.visual(field.selection().end);
                        let active = field.text[..field.cursor].matches('\n').count();
                        let first = active.saturating_sub(3);
                        let mut layout = vec![];
                        let mut offset = 0;
                        let cursor = field.visual(field.cursor);
                        let text = if field.masked
                            && field.stored_secret
                            && field.text.is_empty()
                            && !focused
                        {
                            DOT.repeat(12)
                        } else if field.masked {
                            DOT.repeat(field.text.graphemes(true).count())
                        } else {
                            field.text.clone()
                        };
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, input.clone()),
                            cx,
                        );
                        for (i, part) in text.split('\n').take(first + 4).enumerate() {
                            let start = offset;
                            offset += part.len() + 1;
                            if i < first {
                                continue;
                            }
                            let run = TextRun {
                                len: part.len(),
                                font: style.font(),
                                color: style.color,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line = window.text_system().shape_line(
                                part.to_owned().into(),
                                px(14.),
                                &[run],
                                None,
                            );
                            let x = |ix: usize| {
                                line.x_for_index(ix.saturating_sub(start).min(part.len()))
                            };
                            let shift = if focused && i == active {
                                (x(cursor) - bounds.size.width + px(3.)).max(px(0.))
                            } else {
                                px(0.)
                            };
                            let origin = point(
                                bounds.left() - shift,
                                bounds.top() + px(24. * (i - first) as f32),
                            );
                            if focused && selected.start < offset && selected.end >= start {
                                let width = (x(selected.end) - x(selected.start)).max(px(1.5));
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(origin.x + x(selected.start), origin.y),
                                        size(width, px(24.)),
                                    ),
                                    if selected.is_empty() {
                                        style.color
                                    } else {
                                        rgba(0xe6954466).into()
                                    },
                                ));
                            }
                            let _ = line.paint(origin, px(24.), TextAlign::Left, None, window, cx);
                            layout.push(Row {
                                line,
                                start,
                                origin,
                            });
                        }
                        input.update(cx, |field, _| field.layout = layout);
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masked_cursor_round_trips_at_grapheme_boundaries() {
        let text = "x密🔑e\u{301}";
        for (i, byte) in [0, 1, 4, 8, text.len()].into_iter().enumerate() {
            assert_eq!(display_offset(text, byte), i * DOT.len());
            assert_eq!(source_offset(text, i * DOT.len()), byte);
        }
    }
}
