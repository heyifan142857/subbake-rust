//! Single-line configuration field. Native input and IME use UTF-16 offsets,
//! while editing, shaping and selections use byte offsets at grapheme boundaries.
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point,
    ShapedLine, TextAlign, TextRun, UTF16Selection, Window, canvas, div, fill, point, prelude::*,
    px, rgba, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub struct Input {
    pub text: String,
    focus: FocusHandle,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    layout: Option<(ShapedLine, Pixels)>,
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

impl Input {
    pub fn new(text: String, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            focus: cx.focus_handle(),
            cursor: text.len(),
            anchor: text.len(),
            text,
            marked: None,
            layout: None,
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
        let value = value.replace(['\r', '\n'], "");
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
            (true, "a") => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            (true, "c" | "x") => {
                if !selected.is_empty() {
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
        Some(self.text[range].to_owned())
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
        let (line, x) = self.layout.as_ref()?;
        let range = self.bytes(r);
        Some(Bounds::from_corners(
            point(*x + line.x_for_index(range.start), bounds.top()),
            point(*x + line.x_for_index(range.end), bounds.bottom()),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (line, x) = self.layout.as_ref()?;
        (line.text.as_str() == self.text)
            .then(|| self.utf16(0..line.closest_index_for_x(p.x - *x)).end)
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = cx.entity();
        let focused = self.focus.is_focused(window);
        div()
            .w_full()
            .h(px(36.))
            .px_2()
            .py_1()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(if focused {
                rgba(0x39ab93ff)
            } else {
                rgba(0x8092a860)
            })
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|field, event: &MouseDownEvent, window, cx| {
                    field.focus.focus(window, cx);
                    if let Some((line, left)) = &field.layout
                        && line.text.as_str() == field.text
                    {
                        field.cursor = line.closest_index_for_x(event.position.x - *left);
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
                        let run = TextRun {
                            len: field.text.len(),
                            font: style.font(),
                            color: style.color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            field.text.clone().into(),
                            px(14.),
                            &[run],
                            None,
                        );
                        let caret = line.x_for_index(field.cursor);
                        let shift = if focused {
                            (caret - bounds.size.width + px(3.)).max(px(0.))
                        } else {
                            px(0.)
                        };
                        let left = bounds.left() - shift;
                        let selected = field.selection();
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, input.clone()),
                            cx,
                        );
                        if focused {
                            let start = line.x_for_index(selected.start);
                            let width = (line.x_for_index(selected.end) - start).max(px(1.5));
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(left + start, bounds.top()),
                                    size(width, bounds.size.height),
                                ),
                                if selected.is_empty() {
                                    style.color
                                } else {
                                    rgba(0x44bba766).into()
                                },
                            ));
                        }
                        let _ = line.paint(
                            point(left, bounds.top()),
                            bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        input.update(cx, |field, _| field.layout = Some((line, left)));
                    },
                )
                .size_full(),
            )
    }
}
