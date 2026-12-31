use crate::theme::Theme;
use gpui::{Div, FontWeight, HighlightStyle, StyledText, div, prelude::*, px};

#[derive(Debug, Clone, PartialEq)]
pub enum MdBlock {
    Paragraph(String),
    Heading(u8, String),
    Bullet(String),
    Numbered(String, String),
    Quote(String),
    Code { lang: String, code: String },
}

pub fn parse_blocks(text: &str) -> Vec<MdBlock> {
    let mut out = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let mut code: Option<(String, Vec<&str>)> = None;
    let flush_para = |para: &mut Vec<&str>, out: &mut Vec<MdBlock>| {
        if !para.is_empty() {
            out.push(MdBlock::Paragraph(para.join("\n")));
            para.clear();
        }
    };
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if let Some((lang, lines)) = code.take() {
                out.push(MdBlock::Code {
                    lang,
                    code: lines.join("\n"),
                });
            } else {
                flush_para(&mut para, &mut out);
                code = Some((rest.trim().to_owned(), Vec::new()));
            }
            continue;
        }
        if let Some((_, lines)) = &mut code {
            lines.push(line);
            continue;
        }
        if trimmed.trim().is_empty() {
            flush_para(&mut para, &mut out);
            continue;
        }
        if trimmed.starts_with("---") && trimmed.chars().all(|c| c == '-' || c == ' ') {
            flush_para(&mut para, &mut out);
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=4).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            flush_para(&mut para, &mut out);
            out.push(MdBlock::Heading(
                hashes as u8,
                trimmed[hashes..].trim().to_owned(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush_para(&mut para, &mut out);
            out.push(MdBlock::Bullet(rest.to_owned()));
            continue;
        }
        let digits: usize = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0
            && digits < 4
            && trimmed[digits..].starts_with(". ")
            && let Some(prefix) = trimmed.get(..digits + 1)
        {
            flush_para(&mut para, &mut out);
            out.push(MdBlock::Numbered(
                prefix.to_owned(),
                trimmed[digits + 2..].to_owned(),
            ));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            flush_para(&mut para, &mut out);
            out.push(MdBlock::Quote(rest.to_owned()));
            continue;
        }
        para.push(line);
    }
    flush_para(&mut para, &mut out);
    if let Some((lang, lines)) = code.take() {
        out.push(MdBlock::Code {
            lang,
            code: lines.join("\n"),
        });
    }
    out
}

fn inline(text: &str, t: Theme) -> StyledText {
    let mut clean = String::new();
    let mut runs: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let code_ix = rest.find('`');
        let bold_ix = rest.find("**");
        match (code_ix, bold_ix) {
            (Some(c), b) if b.map(|b| c < b).unwrap_or(true) => {
                if c > 0 {
                    clean.push_str(&rest[..c]);
                }
                let after = &rest[c + 1..];
                if let Some(end) = after.find('`') {
                    let start = clean.len();
                    clean.push_str(&after[..end]);
                    runs.push((
                        start..clean.len(),
                        HighlightStyle {
                            background_color: Some(t.inset),
                            color: Some(t.accent),
                            ..Default::default()
                        },
                    ));
                    rest = &after[end + 1..];
                } else {
                    let start = clean.len();
                    clean.push_str(after);
                    runs.push((
                        start..clean.len(),
                        HighlightStyle {
                            background_color: Some(t.inset),
                            color: Some(t.accent),
                            ..Default::default()
                        },
                    ));
                    rest = "";
                }
            }
            (_, Some(b)) => {
                if b > 0 {
                    clean.push_str(&rest[..b]);
                }
                let after = &rest[b + 2..];
                if let Some(end) = after.find("**") {
                    let start = clean.len();
                    clean.push_str(&after[..end]);
                    runs.push((
                        start..clean.len(),
                        HighlightStyle {
                            font_weight: Some(FontWeight::SEMIBOLD),
                            ..Default::default()
                        },
                    ));
                    rest = &after[end + 2..];
                } else {
                    clean.push_str("**");
                    clean.push_str(after);
                    rest = "";
                }
            }
            _ => {
                clean.push_str(rest);
                rest = "";
            }
        }
    }
    StyledText::new(clean).with_highlights(runs)
}

pub fn render(t: Theme, text: &str, mono_font: &str) -> Div {
    let blocks = parse_blocks(text);
    let mut col = div().w_full().min_w_0().flex().flex_col().gap(px(8.));
    for block in blocks {
        match block {
            MdBlock::Paragraph(p) => {
                col = col.child(div().w_full().min_w_0().child(inline(&p, t)));
            }
            MdBlock::Heading(level, text) => {
                col = col.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(match level {
                            1 => 17.,
                            2 => 16.,
                            _ => 14.5,
                        }))
                        .line_height(px(22.))
                        .child(inline(&text, t)),
                );
            }
            MdBlock::Bullet(text) => {
                col = col.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(div().flex_none().text_color(t.muted).child("•"))
                        .child(div().flex_1().min_w_0().child(inline(&text, t))),
                );
            }
            MdBlock::Numbered(prefix, text) => {
                col = col.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .flex_none()
                                .text_color(t.muted)
                                .font_family(mono_font.to_owned())
                                .child(prefix),
                        )
                        .child(div().flex_1().min_w_0().child(inline(&text, t))),
                );
            }
            MdBlock::Quote(text) => {
                col = col.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .pl_3()
                        .border_l_2()
                        .border_color(t.line)
                        .text_color(t.muted)
                        .child(inline(&text, t)),
                );
            }
            MdBlock::Code { lang, code } => {
                let mut box_ = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded(px(t.radius))
                    .bg(t.inset)
                    .border_1()
                    .border_color(t.line);
                if !lang.is_empty() {
                    box_ = box_.child(div().text_xs().text_color(t.muted).child(lang));
                }
                box_ = box_.child(
                    div()
                        .w_full()
                        .font_family(mono_font.to_owned())
                        .text_xs()
                        .line_height(px(19.))
                        .text_color(t.text)
                        .child(code),
                );
                col = col.child(box_);
            }
        }
    }
    col
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fences_lists_and_headings() {
        let blocks = parse_blocks(
            "# Title\n\nSome **bold** and `code`.\n- one\n- two\n1. first\n```rust\nlet x = 1;\n```\nTrailing",
        );
        assert_eq!(blocks[0], MdBlock::Heading(1, "Title".into()));
        assert_eq!(
            blocks[1],
            MdBlock::Paragraph("Some **bold** and `code`.".into())
        );
        assert_eq!(blocks[2], MdBlock::Bullet("one".into()));
        assert_eq!(blocks[4], MdBlock::Numbered("1.".into(), "first".into()));
        assert_eq!(
            blocks[5],
            MdBlock::Code {
                lang: "rust".into(),
                code: "let x = 1;".into()
            }
        );
        assert_eq!(blocks[6], MdBlock::Paragraph("Trailing".into()));
    }

    #[test]
    fn unclosed_fence_still_renders_as_code() {
        let blocks = parse_blocks("```\npartial line");
        assert_eq!(
            blocks,
            vec![MdBlock::Code {
                lang: String::new(),
                code: "partial line".into()
            }]
        );
    }
}
