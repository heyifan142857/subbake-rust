use super::*;
use gpui::Hsla;
use vt100::Color;

impl Workspace {
    pub(super) fn shell_screen(
        p: &mut Process,
        (width, height): (f32, f32),
        cell_width: f32,
        font: &str,
        t: Theme,
        focused: bool,
    ) -> Div {
        let rows = ((height - 9.) / 18.).floor().max(2.) as u16;
        let cols = ((width - 24.) / cell_width).floor().max(10.) as u16;
        p.resize(rows, cols);
        let screen = p.parser.screen();
        let (cy, cx_col) = screen.cursor_position();
        let mut body = column()
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .mx_3()
            .mt_1()
            .font_family(font.to_owned())
            .text_size(px(13.))
            .line_height(px(18.))
            .cursor(gpui::CursorStyle::IBeam);
        for y in 0..rows {
            let mut line = row().flex_none().h(px(18.)).whitespace_nowrap();
            let mut x = 0;
            while x < cols {
                let Some(first) = screen.cell(y, x) else {
                    break;
                };
                let style = (
                    first.fgcolor(),
                    first.bgcolor(),
                    first.inverse(),
                    first.bold(),
                );
                let start = x;
                let mut text = String::new();
                while x < cols {
                    let Some(cell) = screen.cell(y, x) else { break };
                    if (cell.fgcolor(), cell.bgcolor(), cell.inverse(), cell.bold()) != style {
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
                let mut fg = ansi(style.0, t.text, t.dark);
                let mut bg = ansi(style.1, t.bg, t.dark);
                if style.2 {
                    std::mem::swap(&mut fg, &mut bg)
                }
                line = line.child(
                    div()
                        .flex_none()
                        .w(px(f32::from(x - start) * cell_width))
                        .h_full()
                        .text_color(fg)
                        .when(style.2 || style.1 != Color::Default, |d| d.bg(bg))
                        .when(style.3, |d| d.font_weight(FontWeight::BOLD))
                        .child(text),
                );
            }
            body = body.child(line);
        }
        if focused && !screen.hide_cursor() && screen.scrollback() == 0 && !p.exited() {
            body = body.child(
                div()
                    .absolute()
                    .left(px(f32::from(cx_col) * cell_width))
                    .top(px(f32::from(cy) * 18.))
                    .w(px(2.))
                    .h(px(17.))
                    .bg(t.accent),
            )
        }

        body
    }
}
fn ansi(color: Color, default: Hsla, dark: bool) -> Hsla {
    let rgb = match color {
        Color::Default => return default,
        Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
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
}
