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
    let mut i = 0;
    let origin = audio.activity.origin;
    while i < rows.len() {
        c.check()?;
        let start = (rows[i].aligned.start_ms as i64 - origin - 2500).max(0);
        let mut j = i + 1;
        while j < rows.len()
            && j - i < 32
            && rows[j].aligned.end_ms as i64 - origin - start < 45000
            && rows[j].aligned.start_ms >= rows[j - 1].aligned.end_ms
        {
            j += 1
        }
        let end =
            (rows[j - 1].aligned.end_ms as i64 - origin + 2500).min(audio.peaks.len() as i64 * 20);
        if !(100..=60000).contains(&(end - start)) {
            for row in &mut rows[i..j] {
                row.warnings.push("Outside alignment window".into())
            }
            i = j;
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
            if (a - r.aligned.start_ms as i64).abs() > 1800 {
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
        i = j;
        p.emit(ProgressEvent::running(
            TaskKind::Transcription,
            "ALIGN",
            i as u64,
            Some(rows.len() as u64),
            ProgressUnit::Lines,
        ));
    }
    Ok(words)
}
