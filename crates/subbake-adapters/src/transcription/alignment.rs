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
