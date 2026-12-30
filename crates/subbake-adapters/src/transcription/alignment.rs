use super::*;
use subbake_core::alignment::sync::Activity;
pub struct Audio {
    audio: PreparedAudio,
    pub peaks: Vec<u16>,
    pub activity: Activity,
    _root: tempfile::TempDir,
}
impl Audio {
    pub fn open(media: &Path, c: &CancellationGuard, p: &SharedProgress) -> AdapterResult<Self> {
        let root = tempfile::tempdir()?;
        let settings = TranscriptionSettings {
            runtime_dir: Some(root.path().into()),
            ..Default::default()
        };
        let audio = normalize_audio(
            &media.canonicalize()?,
            &settings,
            c,
            p,
            Path::new("ffmpeg"),
            Path::new("ffprobe"),
        )?;
        let Some((file, ms, 32000, true)) = wav_info(audio.path()) else {
            return Err(AdapterError::invalid_input("Expected mono PCM audio"));
        };
        let mut data = std::io::BufReader::new(file);
        let mut peaks = Vec::new();
        for i in 0..ms.div_ceil(20) {
            if i % 500 == 0 {
                c.check()?
            }
            let mut block = [0; 640];
            let length = ((ms - i * 20) * 32).min(640) as usize;
            data.read_exact(&mut block[..length])?;
            peaks.push(
                block
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|x| i16::from_le_bytes(*x).unsigned_abs())
                    .max()
                    .unwrap_or(0),
            );
        }
        let activity = Activity::new(&peaks, audio.timeline_offset_ms());
        Ok(Self {
            audio,
            peaks,
            activity,
            _root: root,
        })
    }
    pub fn path(&self) -> &Path {
        self.audio.path()
    }
}

use subbake_core::{alignment::TimingChange, transcription::RecognitionToken};
pub fn force(
    audio: &Audio,
    segments: &[SubtitleSegment],
    rows: &mut [TimingChange],
    language: &str,
    device: &str,
    c: &CancellationGuard,
    p: &SharedProgress,
) -> AdapterResult<Vec<Vec<RecognitionToken>>> {
    if !matches!(
        language,
        "zh" | "yue" | "en" | "de" | "es" | "fr" | "it" | "pt" | "ru" | "ko" | "ja"
    ) || !matches!(device, "auto" | "cpu" | "cuda")
        || segments.len() != rows.len()
    {
        return Err(AdapterError::invalid_input(
            "Specify a supported spoken language code and device",
        ));
    }
    let model = crate::models::directory().join("Qwen3-ForcedAligner-0.6B");
    if !model.join("config.json").is_file() {
        return Err(AdapterError::invalid_input(
            "Run sbake models install qwen3-forced-aligner-0.6b",
        ));
    }
    let mut worker = qwen::Worker::start(&crate::models::python(), "align".into())?;
    let mut words = vec![Vec::new(); rows.len()];
    let origin = audio.activity.origin;
    let windows = alignment_windows(rows, &audio.activity, audio.peaks.len() as i64 * 20);
    for (i, j, left, right) in windows {
        c.check()?;
        let start = (rows[i].original.start_ms as i64 - origin - 2500)
            .max(0)
            .max(left);
        let end = (rows[j - 1].original.end_ms as i64 - origin + 2500)
            .min(right)
            .min(audio.peaks.len() as i64 * 20);
        if !(100..=60000).contains(&(end - start)) {
            for row in &mut rows[i..j] {
                row.warnings.push("Outside alignment window".into())
            }
            continue;
        }
        let texts: Vec<_> = segments[i..j].iter().map(|s| &s.text).collect();
        let response=worker.call(serde_json::json!({"version":1,"op":"align","audio":audio.path(),"core_ms":[start,end],"language":language,"texts":texts,"model":model,"device":device}),c)?;
        for k in i..j {
            let r = &mut rows[k];
            let Some(item) = response
                .segments
                .get(k - i)
                .filter(|v| response.segments.len() == j - i && !v.tokens.is_empty())
            else {
                r.warnings.push("Unmatched text".into());
                continue;
            };
            let base = start + origin;
            let a = base + item.timing.start_ms as i64;
            let b = base + item.timing.end_ms as i64;
            if a < 0 || b - a < 80 || b > end + origin {
                r.warnings.push("Unreliable word boundaries".into());
                continue;
            }
            let coverage = audio.activity.coverage(a, b).min(1.);
            if (a - r.original.start_ms as i64).abs() > 1800
                || (b - r.original.end_ms as i64).abs() > 1800
            {
                r.warnings.push("Large speech adjustment".into())
            }
            r.propose(a, b, Some(coverage));
            words[k] = item.tokens.clone();
            for t in &mut words[k] {
                if let Some(span) = &mut t.timing {
                    span.start_ms = span.start_ms.saturating_add_signed(base);
                    span.end_ms = span.end_ms.saturating_add_signed(base)
                }
            }
        }
        p.emit(ProgressEvent::running(
            TaskKind::Transcription,
            "ALIGN",
            j as u64,
            Some(rows.len() as u64),
            ProgressUnit::Lines,
        ));
    }
    Ok(words)
}

fn alignment_windows(
    rows: &[TimingChange],
    activity: &Activity,
    duration: i64,
) -> Vec<(usize, usize, i64, i64)> {
    if rows.is_empty() {
        return vec![];
    }
    let mut i = 0;
    let origin = activity.origin;
    // A repeated line in a neighbouring group must not compete for the same speech.
    // Choose cuts from the original timeline before mutating any proposals.
    let mut windows = Vec::new();
    let mut left = 0;
    for j in 1..rows.len() {
        let last = rows[j - 1].original.end_ms as i64;
        let next = rows[j].original.start_ms as i64;
        let center = (last + next) / 2;
        let cut = if next - last >= 900 {
            (0..=25)
                .flat_map(|k| [center + k * 20, center - k * 20])
                .find(|t| *t > last && *t < next && activity.coverage(*t - 160, *t + 160) < 0.08)
        } else {
            None
        };
        if cut.is_some()
            || j - i >= 32
            || next < last
            || rows[j]
                .original
                .end_ms
                .saturating_sub(rows[i].original.start_ms)
                > 42000
        {
            let right = cut.unwrap_or(center) - origin;
            windows.push((i, j, left, right));
            left = right;
            i = j;
        }
    }
    windows.push((i, rows.len(), left, duration));
    windows
}

#[test]
fn pause_between_repeated_lines_is_not_consumed_twice() {
    let mut peaks = vec![0; 320];
    peaks[25..105].fill(4000);
    peaks[175..255].fill(4000);
    let rows = [200, 3200].map(|start_ms| {
        let original = subbake_core::alignment::TimeSpan {
            start_ms,
            end_ms: start_ms + 1700,
        };
        TimingChange {
            segment_id: start_ms.to_string(),
            original,
            aligned: original,
            confidence: None,
            warnings: vec![],
        }
    });
    let w = alignment_windows(&rows, &Activity::new(&peaks, 0), 6400);
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].3, w[1].2);
    assert!((2100..=3200).contains(&w[0].3));
}
