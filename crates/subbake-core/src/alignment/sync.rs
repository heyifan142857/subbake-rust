//! Energy VAD sampled at 50 Hz and signed correlation over subtitle intervals.
use super::*;
use crate::CancellationGuard;
pub const FRAME: i64 = 20;
#[derive(Clone, Debug)]
pub struct Activity {
    prefix: Vec<i64>,
    pub origin: i64,
}
impl Activity {
    pub fn new(peaks: &[u16], origin: i64) -> Self {
        let mut noise = peaks.to_vec();
        let n = noise.len() / 10;
        let floor = if noise.is_empty() {
            0
        } else {
            *noise.select_nth_unstable(n).1
        };
        // Silence padding can drive the lower decile to zero. Keep room noise
        // below the gate even when part of the track is digital silence.
        let high = noise.len() * 9 / 10;
        let speech = if noise.is_empty() {
            0
        } else {
            *noise.select_nth_unstable(high).1
        };
        let threshold = floor.saturating_mul(3).max(speech / 7).clamp(130, 4000);
        let mut prefix = vec![0];
        let mut count = 0;
        for i in 0..peaks.len() {
            if peaks[i.saturating_sub(2)..(i + 2).min(peaks.len())]
                .iter()
                .any(|p| *p > threshold)
            {
                count += 1
            }
            prefix.push(count)
        }
        Self { prefix, origin }
    }
    fn count(&self, start: i64, end: i64) -> i64 {
        let at = |t: i64| {
            self.prefix[((t - self.origin).div_euclid(FRAME)).clamp(0, self.prefix.len() as i64 - 1)
                as usize]
        };
        at(end) - at(start)
    }
    pub fn coverage(&self, start: i64, end: i64) -> f32 {
        (self.count(start, end) * FRAME) as f32 / (end - start).max(1) as f32
    }
    fn score(&self, rows: &[TimingChange], offset: i64, scale: f64) -> f32 {
        let mut score = 0.;
        for r in rows {
            let a = (r.original.start_ms as f64 * scale) as i64 + offset;
            let b = (r.original.end_ms as f64 * scale) as i64 + offset;
            let side = ((b - a) / 2).clamp(100, 400);
            score += self.coverage(a, b).min(1.)
                - 0.38 * (self.coverage(a - side, a) + self.coverage(b, b + side));
        }
        score / rows.len() as f32
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct SyncFit {
    pub offset_ms: i64,
    pub scale: f64,
    pub score: f32,
}
pub fn synchronize(
    rows: &mut [TimingChange],
    activity: &Activity,
    guard: &CancellationGuard,
) -> CoreResult<SyncFit> {
    if rows.is_empty() {
        return Err(invalid());
    }
    let sample: Vec<_> = rows
        .iter()
        .step_by(rows.len().div_ceil(384))
        .cloned()
        .collect();
    let mut best = SyncFit {
        offset_ms: 0,
        scale: 1.,
        score: activity.score(&sample, 0, 1.),
    };
    let rates = [1., 24000. / 1001., 24., 25., 30000. / 1001.];
    let scales = std::iter::once(1.).chain(
        rates[1..]
            .iter()
            .flat_map(|a| rates[1..].iter().map(move |b| a / b))
            .filter(|s| *s != 1. && rows.len() >= 8),
    );
    for scale in scales {
        for off in (-60000i64..=60000).step_by(100) {
            guard.check()?;
            let score = activity.score(&sample, off, scale);
            if score > best.score + if scale == best.scale { 0.0001 } else { 0.025 } {
                best = SyncFit {
                    offset_ms: off,
                    scale,
                    score,
                }
            }
        }
    }
    let search = |part: &[TimingChange], center: i64, radius: i64| {
        let mut out = (center, activity.score(part, center, best.scale));
        for off in (center - radius..=center + radius).step_by(FRAME as usize) {
            let s = activity.score(part, off, best.scale);
            if s > out.1 + 0.001 {
                out = (off, s)
            }
        }
        out
    };
    let (off, score) = search(&sample, best.offset_ms, 120);
    let mut fit = best;
    fit.offset_ms = off;
    fit.score = score;
    for part in rows.chunks_mut(24) {
        guard.check()?;
        let (local, quality) = if part.len() >= 5 {
            search(part, off, 10000)
        } else {
            (off, score)
        };
        let changed = quality > activity.score(part, off, best.scale) + 0.1;
        let adjustment = if changed { local } else { off };
        shift(part, adjustment, best.scale);
        for r in part {
            let coverage = activity.coverage(r.aligned.start_ms as i64, r.aligned.end_ms as i64);
            let evidence = (quality * 0.65 + coverage * 0.35).clamp(0., 1.);
            r.confidence = Some(evidence);
            if evidence < 0.65 || quality < 0.65 || sample.len() < 3 {
                r.warnings.push("Review speech match".into())
            }
            if changed && (local - off).abs() > 1000 {
                r.warnings.push("Possible edit boundary".into())
            }
        }
    }
    Ok(fit)
}
#[test]
fn detects_offset() {
    let mut peaks = vec![0; 900];
    let mut rows = vec![];
    for (a, b) in [(100, 150), (220, 295), (420, 489), (610, 644)] {
        peaks[a + 20..b + 20].fill(2000);
        let original = TimeSpan {
            start_ms: a as u64 * 20,
            end_ms: b as u64 * 20,
        };
        rows.push(TimingChange {
            segment_id: a.to_string(),
            original,
            aligned: original,
            confidence: None,
            warnings: vec![],
        });
    }
    let f = synchronize(
        &mut rows,
        &Activity::new(&peaks, 0),
        &CancellationGuard::never(),
    )
    .expect("fit");
    assert!((f.offset_ms - 400).abs() <= 50, "{f:?}");
}

#[test]
fn silence_padding_does_not_turn_room_noise_into_speech() {
    let mut peaks = vec![0; 500];
    peaks[100..350].fill(190);
    peaks[160..270].fill(4000);
    let a = Activity::new(&peaks, 0);
    assert_eq!(a.coverage(2200, 2800), 0.);
    assert_eq!(a.coverage(3500, 4800), 1.);
}
