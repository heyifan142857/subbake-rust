use subbake_app::transcription::{TranscriptionFormat, TranscriptionSettings};

use super::{required_path, required_value};
use crate::{CliError, CliResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TranscriptionOptionSurface {
    Direct,
    Pipeline,
}

/// Typed accumulator shared by `transcribe` and the transcription half of `pipeline`.
#[derive(Debug, Default)]
pub(super) struct TranscriptionOptionGroup {
    settings: TranscriptionSettings,
}

impl TranscriptionOptionGroup {
    pub(super) fn parse(
        &mut self,
        surface: TranscriptionOptionSurface,
        option: &str,
        args: &[String],
        index: &mut usize,
    ) -> CliResult<bool> {
        let settings = &mut self.settings;
        match (surface, option) {
            (TranscriptionOptionSurface::Pipeline, "--model")
                if args
                    .get(*index + 1)
                    .is_some_and(|v| v.to_ascii_lowercase().starts_with("qwen3-asr-")) =>
            {
                settings.model = Some(required_value(args, index, option)?)
            }
            (_, "--device") => {
                settings.device = required_value(args, index, option)?;
                if !matches!(settings.device.as_str(), "auto" | "cpu" | "cuda") {
                    return Err(CliError::usage("device must be auto, cpu or cuda"));
                }
            }
            (_, "--approximate") => settings.approximate = true,
            (TranscriptionOptionSurface::Direct, "--language")
            | (TranscriptionOptionSurface::Pipeline, "--transcribe-language" | "--language") => {
                settings.language = Some(required_value(args, index, option)?)
            }
            (TranscriptionOptionSurface::Direct, "--model")
            | (
                TranscriptionOptionSurface::Pipeline,
                "--transcribe-model" | "--transcriber-model",
            ) => settings.model = Some(required_value(args, index, option)?),
            (_, "--sidecar") => settings.sidecar_path = Some(required_path(args, index, option)?),
            (TranscriptionOptionSurface::Direct, "--format")
            | (TranscriptionOptionSurface::Pipeline, "--transcribe-format") => {
                let value = required_value(args, index, option)?;
                settings.output_format = TranscriptionFormat::parse(&value).ok_or_else(|| {
                    let flag = if surface == TranscriptionOptionSurface::Direct {
                        "--format"
                    } else {
                        "--transcribe-format"
                    };
                    CliError::usage(format!("{flag} must be one of: srt, vtt, txt"))
                })?;
            }
            (TranscriptionOptionSurface::Direct, "--segmentation")
            | (TranscriptionOptionSurface::Pipeline, "--transcribe-segmentation") => {
                let value = required_value(args, index, option)?;
                settings.segmentation = Some(
                    subbake_app::transcription::Segmentation::parse(&value)
                        .ok_or_else(|| CliError::usage("segmentation must be smart or segment"))?,
                );
            }
            (_, "--filter-silence-markers") => settings.filter_silence_markers = Some(true),
            (_, "--no-filter-silence-markers") => settings.filter_silence_markers = Some(false),
            (_, "--normalize-transcript") => settings.normalize_text = Some(true),
            (_, "--no-normalize-transcript") => settings.normalize_text = Some(false),
            (_, "--speaker-labels") => settings.speaker_labels = Some(true),
            (_, "--no-speaker-labels") => settings.speaker_labels = Some(false),
            _ => return Ok(false),
        }

        Ok(true)
    }

    pub(super) fn settings_mut(&mut self) -> &mut TranscriptionSettings {
        &mut self.settings
    }

    pub(super) fn into_settings(self) -> TranscriptionSettings {
        self.settings
    }
}
