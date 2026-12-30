//! Timing-only transformations. Keep original cue order, including ASS layers.
pub mod reference;
pub mod sync;
pub use crate::transcription::TimeSpan;
use crate::{CoreError, CoreResult, SubtitleDocument, formats::parse_document_text};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimingChange {
    pub segment_id: String,
    pub original: TimeSpan,
    pub aligned: TimeSpan,
    pub confidence: Option<f32>,
    pub warnings: Vec<String>,
}
impl TimingChange {
    pub fn safe(&self) -> bool {
        self.warnings.is_empty()
    }
    pub fn propose(&mut self, start: i64, end: i64, score: Option<f32>) {
        self.confidence = score;
        if start < 0 || end <= start {
            self.warnings.push("Invalid interval".into());
            return;
        }
        self.aligned = TimeSpan {
            start_ms: start as u64,
            end_ms: end as u64,
        };
        if score.is_some_and(|s| s < 0.65) {
            self.warnings.push("Weak timing evidence".into())
        }
    }
}
fn invalid() -> CoreError {
    CoreError::MalformedSubtitle(
        "Expected valid timed cues and unambiguous timestamp fields".into(),
    )
}
pub fn millis(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', ".");
    let (main, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut p = main.rsplit(':');
    let sec = p.next()?.parse::<u64>().ok()?;
    let min = p.next()?.parse::<u64>().ok()?;
    let hr = p.next().unwrap_or("0").parse::<u64>().ok()?;
    if p.next().is_some()
        || min >= 60
        || sec >= 60
        || hr > 999999
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let ms = format!("{frac:0<3}")[..3].parse::<u64>().ok()?;
    Some(((hr * 60 + min) * 60 + sec) * 1000 + ms)
}
pub fn clock(ms: u64, format: &str) -> String {
    let (h, m, s) = (ms / 3600000, ms / 60000 % 60, ms / 1000 % 60);
    if matches!(format, "ass" | "ssa") {
        return format!("{h}:{m:02}:{s:02}.{:02}", ms / 10 % 100);
    }
    let sep = if format == "srt" { ',' } else { '.' };
    format!("{h:02}:{m:02}:{s:02}{sep}{:03}", ms % 1000)
}
pub fn timeline(doc: &SubtitleDocument) -> CoreResult<Vec<TimingChange>> {
    if doc.segments.is_empty() {
        return Err(invalid());
    }
    doc.segments
        .iter()
        .map(|s| {
            let original = TimeSpan {
                start_ms: s.start.as_deref().and_then(millis).ok_or_else(invalid)?,
                end_ms: s.end.as_deref().and_then(millis).ok_or_else(invalid)?,
            };
            if original.start_ms >= original.end_ms {
                return Err(invalid());
            }
            Ok(TimingChange {
                segment_id: s.id.clone(),
                original,
                aligned: original,
                confidence: None,
                warnings: vec![],
            })
        })
        .collect()
}
pub fn shift(rows: &mut [TimingChange], offset: i64, scale: f64) {
    for row in rows {
        let at = |ms: u64| ((ms as f64 * scale).round() as i64).saturating_add(offset);
        row.propose(at(row.original.start_ms), at(row.original.end_ms), None)
    }
}
pub fn constrain(rows: &mut [TimingChange], format: &str) {
    for r in rows.iter_mut() {
        if matches!(format, "ass" | "ssa") {
            let round = |t: u64| t.saturating_add(5) / 10 * 10;
            r.aligned.start_ms = round(r.aligned.start_ms);
            r.aligned.end_ms = round(r.aligned.end_ms);
            if r.aligned.start_ms >= r.aligned.end_ms {
                r.warnings.push("Below format precision".into());
                r.aligned = r.original
            }
        }
    }
    for i in 1..rows.len() {
        let (l, r) = rows.split_at_mut(i);
        let a = &mut l[i - 1];
        let b = &mut r[0];
        if a.original.end_ms <= b.original.start_ms && a.aligned.end_ms > b.aligned.start_ms {
            a.warnings.push("New overlap".into());
            b.warnings.push("New overlap".into())
        }
    }
}
static ARROW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t\x{feff}]*([0-9:.,]+)[ \t]*-->[ \t]*([0-9:.,]+)")
        .expect("timestamp pattern")
});
static DIALOGUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^[ \t]*Dialogue[ \t]*:([^\r\n]*)").expect("dialogue pattern")
});
static PARAGRAPH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<(?:[\w.-]+:)?p\s[^>]*>").expect("paragraph"));
static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\s(begin|end|dur)\s*=\s*["']([^"']+)["']"#).expect("time attribute")
});
/// Patch only time fields. Reparse before allowing any write.
pub fn render(doc: &SubtitleDocument, raw: &str, times: &[TimeSpan]) -> CoreResult<String> {
    let original = timeline(doc)?;
    if times.len() != original.len() {
        return Err(invalid());
    }
    let mut edits = vec![];
    let mut push = |i: usize, start: usize, end: usize, ms: u64| {
        if original[i].original != times[i] {
            edits.push((start, end, clock(ms, &doc.format)))
        }
    };
    match doc.format.as_str() {
        "srt" | "vtt" => {
            for (i, c) in ARROW.captures_iter(raw).enumerate() {
                let t = times.get(i).ok_or_else(invalid)?;
                for (k, ms) in [(1, t.start_ms), (2, t.end_ms)] {
                    let m = c.get(k).ok_or_else(invalid)?;
                    push(i, m.start(), m.end(), ms)
                }
            }
        }
        "ass" | "ssa" => {
            for (i, c) in DIALOGUE.captures_iter(raw).enumerate() {
                let t = times.get(i).ok_or_else(invalid)?;
                let m = c.get(1).ok_or_else(invalid)?;
                let mut pos = m.start();
                let mut fields = 0;
                for part in m.as_str().split(',') {
                    let value = part.trim();
                    let start = pos + part.len() - part.trim_start().len();
                    pos += part.len() + 1;
                    let Some(ts) = millis(value) else { continue };
                    let src = original[i].original;
                    let ms = if ts == src.start_ms {
                        t.start_ms
                    } else if ts == src.end_ms {
                        t.end_ms
                    } else {
                        continue;
                    };
                    push(i, start, start + value.len(), ms);
                    fields += 1;
                    if fields == 2 {
                        break;
                    }
                }
                if fields != 2 {
                    return Err(invalid());
                }
            }
        }
        "ttml" | "dfxp" => {
            for (i, p) in PARAGRAPH.find_iter(raw).enumerate() {
                let t = times.get(i).ok_or_else(invalid)?;
                for c in ATTR.captures_iter(p.as_str()) {
                    let v = c.get(2).ok_or_else(invalid)?;
                    let ms = match c[1].to_ascii_lowercase().as_str() {
                        "begin" => t.start_ms,
                        "end" => t.end_ms,
                        _ => t.end_ms.saturating_sub(t.start_ms),
                    };
                    push(i, p.start() + v.start(), p.start() + v.end(), ms)
                }
            }
        }
        _ => return Err(invalid()),
    }
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0;
    for (a, b, text) in edits {
        out.push_str(&raw[cursor..a]);
        out.push_str(&text);
        cursor = b
    }
    out.push_str(&raw[cursor..]);
    let parsed = parse_document_text(&doc.path, &out, None)?;
    if parsed.segments.len() != times.len()
        || parsed
            .segments
            .iter()
            .zip(&doc.segments)
            .zip(times)
            .any(|((a, b), t)| {
                a.id != b.id
                    || a.text != b.text
                    || a.start.as_deref().and_then(millis) != Some(t.start_ms)
                    || a.end.as_deref().and_then(millis) != Some(t.end_ms)
                    || t.start_ms >= t.end_ms
            })
    {
        return Err(invalid());
    }
    Ok(out)
}
#[test]
fn preserve_layout() {
    for (ext, raw) in [
        ("srt", "9\r\n00:00:01,000 --> 00:00:02,000\r\nHello!\r\n"),
        (
            "vtt",
            "WEBVTT\n\nX\n00:00:01.000 --> 00:00:02.000 align:start\nHi\n",
        ),
        (
            "ass",
            "[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,{\\b1}Hi, you\n",
        ),
        (
            "ttml",
            "<tt><body><p begin='00:00:01.000' end='00:00:02.000'><span>Hi</span></p></body></tt>",
        ),
    ] {
        let d = parse_document_text(&std::path::PathBuf::from(format!("a.{ext}")), raw, None)
            .expect("parse");
        let mut rows = timeline(&d).expect("timeline");
        shift(&mut rows, 3000, 1.);
        assert_eq!(
            render(&d, raw, &[rows[0].aligned]).expect("render"),
            raw.replace(":01", ":04").replace(":02", ":05")
        );
    }
}
