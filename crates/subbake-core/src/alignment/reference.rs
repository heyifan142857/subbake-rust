//! Monotone bilingual timing transfer with a bounded traceback band.
use super::*;
use crate::CancellationGuard;
const STEPS: [(usize, usize); 5] = [(1, 1), (1, 2), (2, 1), (1, 0), (0, 1)];
struct Cue {
    time: TimeSpan,
    text: String,
    digits: String,
    question: bool,
}
fn cues(doc: &SubtitleDocument) -> CoreResult<Vec<Cue>> {
    let rows = timeline(doc)?;
    Ok(rows
        .into_iter()
        .zip(&doc.segments)
        .map(|(r, s)| Cue {
            text: s.text.trim().to_lowercase(),
            time: r.original,
            digits: s.text.chars().filter(char::is_ascii_digit).collect(),
            question: s.text.contains(['?', '？']),
        })
        .collect())
}
fn cost(a: &[Cue], b: &[Cue], delta: i64) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 1.15;
    }
    let loss =
        |x: u64, y: u64| ((x as i64 + delta - y as i64).unsigned_abs() as f32 / 1500.).min(1.5);
    let time = loss(a[0].time.start_ms, b[0].time.start_ms)
        + loss(a[a.len() - 1].time.end_ms, b[b.len() - 1].time.end_ms);
    if a.len() != b.len() {
        return time + 0.58;
    }
    if !a[0].text.is_empty() && a[0].text == b[0].text {
        return time * 0.4;
    }
    time + if a[0].digits != b[0].digits { 0.85 } else { 0. }
        + if a[0].question != b[0].question {
            0.24
        } else {
            0.
        }
}
pub fn transfer(
    doc: &SubtitleDocument,
    reference: &SubtitleDocument,
    rows: &mut [TimingChange],
    guard: &CancellationGuard,
) -> CoreResult<()> {
    let a = cues(doc)?;
    let b = cues(reference)?;
    let (n, m) = (a.len(), b.len());
    if rows.len() != n || n.max(m) > 200_000 {
        return Err(invalid());
    }
    let mut offsets: Vec<_> = (0..n)
        .map(|i| b[i * m / n].time.start_ms as i64 - a[i].time.start_ms as i64)
        .collect();
    let delta = if n == m {
        *offsets.select_nth_unstable(n / 2).1
    } else {
        0
    };
    let band = |i: usize| (i * m / n).saturating_sub(64);
    let mut trace = vec![[u8::MAX; 129]; n + 1];
    let mut scores = [[f32::INFINITY; 129]; 3];
    for i in 0..=n {
        guard.check()?;
        scores[i % 3].fill(f32::INFINITY);
        for j in band(i)..=m.min(band(i) + 128) {
            if i == 0 && j == 0 {
                scores[0][0] = 0.;
                continue;
            }
            let k = j - band(i);
            for (idx, (x, y)) in STEPS.iter().copied().enumerate() {
                if i < x || j < y {
                    continue;
                }
                let Some(col) = (j - y).checked_sub(band(i - x)).filter(|c| *c < 129) else {
                    continue;
                };
                let value = scores[(i - x) % 3][col] + cost(&a[i - x..i], &b[j - y..j], delta);
                if value < scores[i % 3][k] {
                    scores[i % 3][k] = value;
                    trace[i][k] = idx as u8
                }
            }
        }
    }
    let (mut i, mut j) = (n, m);
    while i + j > 0 {
        let &(x, y) = STEPS
            .get(trace[i][j - band(i)] as usize)
            .ok_or_else(invalid)?;
        if y == 0 {
            rows[i - 1].warnings.push("No reference match".into())
        } else if x > 0 {
            let start = b[j - y].time.start_ms as i64;
            let end = b[j - 1].time.end_ms as i64;
            let score = 1. - cost(&a[i - x..i], &b[j - y..j], delta).min(1.);
            for (k, row) in rows[i - x..i].iter_mut().enumerate() {
                let boundary = |z: usize| start + (end - start) * z as i64 / x as i64;
                row.propose(boundary(k), boundary(k + 1), Some(score));
                if x != y {
                    row.warnings.push("Split or merged reference".into())
                }
                if delta.abs() > 5000 {
                    row.warnings.push("Large reference offset".into())
                }
            }
        }
        i -= x;
        j -= y;
    }
    Ok(())
}
