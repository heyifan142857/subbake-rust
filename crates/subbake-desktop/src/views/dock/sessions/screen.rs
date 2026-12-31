use super::*;
use crate::preferences::Preferences;
use crate::terminal::TermMetrics;
use gpui::Hsla;
use vt100::Color;

type StyleKey = (Color, Color, bool, bool, bool, bool, bool);

fn cell_style(cell: &vt100::Cell) -> StyleKey {
    (
        cell.fgcolor(),
        cell.bgcolor(),
        cell.inverse(),
        cell.bold(),
        cell.italic(),
        cell.underline(),
        cell.dim(),
    )
}

impl Workspace {
    pub(super) fn shell_screen(
        p: &mut Process,
        (width, height): (f32, f32),
        metrics: &TermMetrics,
        prefs: &Preferences,
        t: Theme,
        focused: bool,
    ) -> Div {
        let line_px = metrics.line_px;
        let cell_width = metrics.cell_width;
        let rows = ((height - 9.) / line_px).floor().max(2.) as u16;
        let cols = ((width - 24.) / cell_width).floor().max(10.) as u16;
        p.resize(rows, cols);
        let screen = p.parser.screen();
        let (cy, cx_col) = screen.cursor_position();
        let palette = prefs.terminal_palette.as_str();
        let target = prefs.terminal_minimum_contrast;
        let mut body = column()
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .mx_3()
            .mt_1()
            .font_family(metrics.family.clone())
            .font_weight(metrics.font.weight)
            .font_features(metrics.font.features.clone())
            .text_size(px(metrics.font_px))
            .line_height(px(line_px))
            .cursor(gpui::CursorStyle::IBeam);
        for y in 0..rows {
            let mut line = row().flex_none().h(px(line_px)).whitespace_nowrap();
            let mut x = 0;
            while x < cols {
                let Some(first) = screen.cell(y, x) else {
                    break;
                };
                let style = cell_style(first);
                let start = x;
                let mut text = String::new();
                while x < cols {
                    let Some(cell) = screen.cell(y, x) else { break };
                    if cell_style(cell) != style {
                        break;
                    }
                    if !cell.is_wide_continuation() {
                        if cell.contents().is_empty() {
                            text.push(' ')
                        } else {
                            text.push_str(cell.contents())
                        }
                    }
                    x += 1
                }
                let mut fg = ansi_palette(style.0, t.text, t.dark, palette);
                let mut bg = ansi_palette(style.1, t.bg, t.dark, palette);
                if style.2 {
                    std::mem::swap(&mut fg, &mut bg)
                }
                fg = contrast_color(style.0, fg, bg, target);
                if style.6 {
                    fg.a *= 0.7;
                }
                line = line.child(
                    div()
                        .flex_none()
                        .w(px(f32::from(x - start) * cell_width))
                        .h_full()
                        .text_color(fg)
                        .when(style.2 || style.1 != Color::Default, |d| d.bg(bg))
                        .when(style.3, |d| d.font_weight(FontWeight::BOLD))
                        .when(style.4, |d| d.italic())
                        .when(style.5, |d| d.underline())
                        .child(text),
                );
            }
            body = body.child(line);
        }
        if focused && !screen.hide_cursor() && screen.scrollback() == 0 && !p.exited() {
            let left = px(f32::from(cx_col) * cell_width);
            let top = px(f32::from(cy) * line_px);
            let cursor = div().absolute().left(left).top(top);
            let cursor = match prefs.terminal_cursor_shape.as_str() {
                "block" => cursor
                    .w(px(cell_width))
                    .h(px(line_px))
                    .bg(t.accent.opacity(0.45)),
                "underline" => cursor
                    .top(px(f32::from(cy) * line_px + line_px - 2.))
                    .w(px(cell_width))
                    .h(px(2.))
                    .bg(t.accent),
                "hollow" => cursor
                    .w(px(cell_width))
                    .h(px(line_px))
                    .border_1()
                    .border_color(t.accent),
                _ => cursor.w(px(2.)).h(px(line_px)).bg(t.accent),
            };
            body = body.child(cursor);
        }

        body
    }
}

fn contrast_color(color: Color, fg: Hsla, bg: Hsla, target: i64) -> Hsla {
    let exact = matches!(color, Color::Rgb(..)) || matches!(color, Color::Idx(i) if i >= 16);
    if target <= 0 || exact {
        fg
    } else {
        ensure_minimum_contrast(fg, bg, target as f32)
    }
}

#[cfg(test)]
fn ansi(color: Color, default: Hsla, dark: bool) -> Hsla {
    ansi_palette(color, default, dark, "bake")
}

fn ansi_palette(color: Color, default: Hsla, dark: bool, palette: &str) -> Hsla {
    let rgb = match color {
        Color::Default => return default,
        Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        Color::Idx(i @ 0..=15) if palette == "xterm" && !dark => [
            0x000000, 0xcd0000, 0x00a000, 0x9a8700, 0x0000cd, 0xcd00cd, 0x008b8b, 0x555555,
            0x666666, 0xe50000, 0x00a000, 0x8b7500, 0x0000ff, 0xc800c8, 0x008b8b, 0x222222,
        ][i as usize],
        Color::Idx(i @ 0..=15) if palette == "xterm" => [
            0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x3465ff, 0xcd00cd, 0x00cdcd, 0xe5e5e5,
            0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
        ][i as usize],
        Color::Idx(i @ 0..=15) if !dark => [
            0x30231b, 0xa6332e, 0x356626, 0x914b0b, 0x255b94, 0x784588, 0x126469, 0x736457,
            0x806d5e, 0xc3382c, 0x397735, 0xad550b, 0x346caa, 0x8d439c, 0x037479, 0x5b4e43,
        ][i as usize],
        Color::Idx(i @ 0..=15) => [
            0x302b28, 0xd95f59, 0x80af72, 0xe6a15c, 0x689bd0, 0xb88cce, 0x5fb6b8, 0xcfcbc5,
            0x827971, 0xfa887b, 0x9acb85, 0xffc46e, 0x91bbec, 0xd6aafa, 0x73d9d4, 0xfaf4ef,
        ][i as usize],
        Color::Idx(i @ 16..=231) => {
            let n = i - 16;
            let c = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            u32::from_be_bytes([0, c(n / 36), c(n / 6 % 6), c(n % 6)])
        }
        Color::Idx(i) => u32::from(8 + (i - 232) * 10) * 0x010101,
    };
    gpui::rgb(rgb).into()
}

fn apca_contrast(text: Hsla, background: Hsla) -> f32 {
    fn y(color: Hsla) -> f32 {
        let rgb = color.to_rgb();
        0.2126729 * rgb.r.powf(2.4) + 0.7151522 * rgb.g.powf(2.4) + 0.0721750 * rgb.b.powf(2.4)
    }
    let clamp_y = |v: f32| {
        if v > 0.022 {
            v
        } else {
            v + (0.022 - v).powf(1.414)
        }
    };
    let text_y = clamp_y(y(text));
    let bg_y = clamp_y(y(background));
    if (bg_y - text_y).abs() < 0.0005 {
        return 0.0;
    }
    let lc = if bg_y > text_y {
        let sapc = (bg_y.powf(0.56) - text_y.powf(0.57)) * 1.14;
        if sapc < 0.1 { 0.0 } else { sapc - 0.027 }
    } else {
        let sapc = (bg_y.powf(0.65) - text_y.powf(0.62)) * 1.14;
        if sapc > -0.1 { 0.0 } else { sapc + 0.027 }
    };
    lc * 100.0
}

fn ensure_minimum_contrast(foreground: Hsla, background: Hsla, target: f32) -> Hsla {
    if target <= 0.0 || apca_contrast(foreground, background).abs() >= target {
        return foreground;
    }
    let darker = {
        let rgb = background.to_rgb();
        (0.2126729 * rgb.r.powf(2.4) + 0.7151522 * rgb.g.powf(2.4) + 0.0721750 * rgb.b.powf(2.4))
            > 0.5
    };
    let lightness_pass = |mut fg: Hsla| -> Hsla {
        let (mut low, mut high) = if darker { (0.0, fg.l) } else { (fg.l, 1.0) };
        let mut best = fg.l;
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            let test = Hsla { l: mid, ..fg };
            let contrast = apca_contrast(test, background).abs();
            if contrast >= target {
                best = mid;
                if darker { low = mid } else { high = mid }
            } else if darker {
                high = mid;
            } else {
                low = mid;
            }
            if (contrast - target).abs() < 1.0 {
                best = mid;
                break;
            }
        }
        fg.l = best;
        fg
    };
    for scale in [1.0, 0.8, 0.6, 0.4, 0.2, 0.0] {
        let candidate = lightness_pass(Hsla {
            s: foreground.s * scale,
            ..foreground
        });
        if apca_contrast(candidate, background).abs() >= target {
            return candidate;
        }
    }
    let black = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: foreground.a,
    };
    let white = Hsla { l: 1.0, ..black };
    if apca_contrast(white, background).abs() > apca_contrast(black, background).abs() {
        white
    } else {
        black
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ansi_palette_tracks_theme_but_preserves_explicit_colors() {
        let night = Theme::new(true);
        let day = Theme::new(false);
        for i in 0..16 {
            assert_ne!(
                ansi(Color::Idx(i), night.text, true),
                ansi(Color::Idx(i), day.text, false)
            );
        }
        for color in [Color::Rgb(12, 43, 21), Color::Idx(122), Color::Idx(244)] {
            assert_eq!(ansi(color, night.text, true), ansi(color, day.text, false));
        }
        assert_eq!(ansi(Color::Default, day.text, false), day.text);
    }

    #[test]
    fn xterm_palette_differs_and_keeps_explicit_colors() {
        let t = Theme::new(true);
        assert_ne!(
            ansi_palette(Color::Idx(1), t.text, true, "bake"),
            ansi_palette(Color::Idx(1), t.text, true, "xterm")
        );
        let explicit = Color::Rgb(12, 34, 56);
        assert_eq!(
            ansi_palette(explicit, t.text, true, "xterm"),
            ansi_palette(explicit, t.text, true, "bake")
        );
    }

    #[test]
    fn contrast_off_and_exact_colors_are_untouched() {
        let fg = Hsla {
            h: 0.05,
            s: 0.5,
            l: 0.12,
            a: 0.8,
        };
        let bg = Hsla {
            h: 0.6,
            s: 0.2,
            l: 0.06,
            a: 1.0,
        };
        assert_eq!(contrast_color(Color::Idx(8), fg, bg, 0), fg);
        assert_eq!(contrast_color(Color::Rgb(1, 2, 3), fg, bg, 75), fg);
        assert_eq!(contrast_color(Color::Idx(100), fg, bg, 75), fg);
    }

    #[test]
    fn contrast_adjusts_low_contrast_ansi_foreground() {
        let fg = Hsla {
            h: 0.05,
            s: 0.5,
            l: 0.12,
            a: 0.85,
        };
        let bg = Hsla {
            h: 0.6,
            s: 0.2,
            l: 0.06,
            a: 1.0,
        };
        let before = apca_contrast(fg, bg).abs();
        let adjusted = contrast_color(Color::Idx(8), fg, bg, 60);
        let after = apca_contrast(adjusted, bg).abs();
        assert!(before < 60.0, "fixture contrast was {before}");
        assert!(
            after >= 58.0 && after > before,
            "after={after}, before={before}"
        );
        assert!((adjusted.a - fg.a).abs() < f32::EPSILON);
    }
}
