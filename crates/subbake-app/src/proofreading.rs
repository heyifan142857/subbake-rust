//! Cue-level revisions of an existing, aligned translation.
use crate::{
    AppError, AppResult, TaskContext, configuration::ResolvedSettings,
    translation::TranslationComparison,
};
use std::path::{Path, PathBuf};
use subbake_adapters::{
    build_backend,
    fs::{read_document, replace_reviewed_output},
};
use subbake_core::{
    BilingualOrder, QualityPolicy, QualityReport, ReviewPolicy, SubtitleDocument, SubtitleSegment,
    entities::TranslationLine,
    formats::{RenderOptions, render_document},
    inspect_quality,
    pipeline::SubtitlePipeline,
    validation::{validate_full_alignment, validate_translation_batch},
};

pub struct Revision {
    pub original: SubtitleDocument,
    pub comparison: TranslationComparison,
    pub output: PathBuf,
    pub index: usize,
    pub text: String,
}

/// A previously generated sidecar is editable only when it can be
/// reproduced exactly from the source, including timing and formatting.
pub fn load_sidecar(original: &SubtitleDocument, path: &Path) -> AppResult<TranslationComparison> {
    let saved = read_document(path)?;
    let bilingual = path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.ends_with(".bilingual"));
    let mut comparison = TranslationComparison {
        source: original.segments.clone(),
        translated: saved.segments,
        policy: QualityPolicy::default(),
        render: RenderOptions::new(bilingual, None),
    };
    if bilingual {
        let source = &comparison.source;
        let rows = &comparison.translated;
        let alternatives = subbake_core::pipeline::source_spelling_proposals(source);
        let mut choices = Vec::new();
        for order in [BilingualOrder::SourceFirst, BilingualOrder::TargetFirst] {
            let mut targets = source.clone();
            let mut matched = source.clone();
            let valid = if original.format == "txt" {
                rows.len() == 2 * source.len()
                    && targets
                        .iter_mut()
                        .zip(rows.as_chunks::<2>().0)
                        .all(|(target, chunk)| {
                            let offset = usize::from(order == BilingualOrder::TargetFirst);
                            if target.text != chunk[offset].text {
                                return false;
                            }
                            target.text.clone_from(&chunk[1 - offset].text);
                            true
                        })
            } else {
                rows.len() == source.len()
                    && targets
                        .iter_mut()
                        .zip(rows)
                        .enumerate()
                        .all(|(index, (target, row))| {
                            let split = |text: &str| match order {
                                BilingualOrder::SourceFirst => row
                                    .text
                                    .strip_prefix(text)
                                    .and_then(|s| s.strip_prefix('\n')),
                                BilingualOrder::TargetFirst => row
                                    .text
                                    .strip_suffix(text)
                                    .and_then(|s| s.strip_suffix('\n')),
                            };
                            let part = split(&target.text).or_else(|| {
                                let alternative = alternatives.get(&index)?;
                                let text = split(alternative)?;
                                matched[index].text.clone_from(alternative);
                                Some(text)
                            });
                            if let Some(text) = part {
                                target.text = text.to_owned();
                                true
                            } else {
                                false
                            }
                        })
            };
            if valid {
                choices.push((order, targets, matched));
            }
        }
        if choices.len() != 1 {
            return Err(AppError::invalid_input(
                "Cannot identify the original language in this bilingual file",
            ));
        }
        if let Some((order, targets, matched)) = choices.pop() {
            comparison.source = matched;
            comparison.render.bilingual_order = order;
            comparison.translated = targets;
        }
    }
    validate_full_alignment(&original.segments, &comparison.translated)?;
    for (s, t) in comparison.source.iter().zip(&comparison.translated) {
        if s.start != t.start
            || s.end != t.end
            || s.settings != t.settings
            || s.identifier != t.identifier
        {
            return Err(AppError::invalid_input(
                "Subtitle timing or identifiers do not match",
            ));
        }
    }
    let mut effective = original.clone();
    effective.segments.clone_from(&comparison.source);
    let rendered = render_document(&effective, &comparison.translated, &comparison.render)?;
    if std::fs::read(path)? != rendered.as_bytes() {
        return Err(AppError::invalid_input(
            "Cannot safely reproduce the saved layout",
        ));
    }
    Ok(comparison)
}

pub fn save(mut edit: Revision, cx: &TaskContext) -> AppResult<QualityReport> {
    cx.cancellation.check()?;
    let pair = &mut edit.comparison;
    let text = edit.text.as_str();
    if text.is_empty()
        || text.ends_with('\n')
        || text.lines().any(|line| line.trim().is_empty())
        || text.contains(['\r', '\0'])
        || (pair
            .render
            .output_format
            .as_deref()
            .unwrap_or(&edit.original.format)
            == "txt"
            && text.contains('\n'))
    {
        return Err(AppError::invalid_input(
            "Enter text without blank lines. TXT allows one line per subtitle.",
        ));
    }
    validate_full_alignment(&edit.original.segments, &pair.source)?;
    validate_full_alignment(&pair.source, &pair.translated)?;
    let source = pair
        .source
        .get(edit.index)
        .ok_or_else(|| AppError::invalid_input("Unknown subtitle"))?;
    validate_translation_batch(
        std::slice::from_ref(source),
        &[TranslationLine {
            id: source.id.clone(),
            translation: text.to_owned(),
        }],
    )?;
    if edit.original.path.canonicalize()? == edit.output.canonicalize()?
        || read_document(&edit.original.path)? != edit.original
    {
        return Err(AppError::invalid_input(
            "Source changed or output aliases the original. Reopen the file.",
        ));
    }
    edit.original.segments = std::mem::take(&mut pair.source);
    let before = render_document(&edit.original, &pair.translated, &pair.render)?;
    pair.translated[edit.index].text = text.to_owned();
    let after = render_document(&edit.original, &pair.translated, &pair.render)?;
    edit.original.segments = std::mem::take(&mut pair.translated);
    let quality = inspect_quality(&edit.original, pair.policy);
    cx.cancellation.check()?;
    replace_reviewed_output(&edit.output, &before, &after)?;
    Ok(quality)
}

/// Run only the requested source cue, without mutating the full document's
/// translation memory or checkpoint. The caller decides whether to apply it.
pub fn suggest(
    source: SubtitleSegment,
    mut settings: ResolvedSettings,
    cx: &TaskContext,
) -> AppResult<String> {
    cx.cancellation.check()?;
    let opts = &mut settings.translation;
    if opts.dry_run {
        return Err(AppError::invalid_input(
            "Disable dry run to retranslate a subtitle",
        ));
    }
    opts.review_policy = ReviewPolicy::Off;
    opts.terminology_preflight = false;
    opts.online_terminology = false;
    opts.model_repair = false;
    opts.retries = 0;
    opts.max_requests = Some(1);
    opts.resume = false;
    opts.use_cache = false;
    let doc = SubtitleDocument {
        path: "cue.srt".into(),
        format: "srt".into(),
        segments: vec![source],
        header: None,
        passthrough_blocks: vec![],
        metadata: Default::default(),
    };
    let options = settings.to_pipeline_options(doc.path.clone(), None);
    let backend = build_backend(&settings.backend_config())?;
    let mut pipeline =
        SubtitlePipeline::new(backend, options).with_cancellation(cx.cancellation.clone());
    let run = pipeline.run_document(&doc)?;
    validate_full_alignment(&doc.segments, &run.translated_segments)?;
    Ok(run.translated_segments[0].text.clone())
}

pub struct Suggestion {
    pub source: SubtitleSegment,
    pub settings: ResolvedSettings,
}

pub fn quality(doc: &SubtitleDocument, comparison: &TranslationComparison) -> QualityReport {
    inspect_quality(doc, comparison.policy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    const ORIGINAL: &str =
        "1\n00:00:01,000 --> 00:00:03,000\nHello\n\n2\n00:00:05,000 --> 00:00:06,000\n<i>Bye</i>\n";
    fn fixture(dir: &Path, bilingual: bool) -> AppResult<Revision> {
        let src = dir.join("demo.srt");
        fs::write(&src, ORIGINAL)?;
        let original = read_document(&src)?;
        let output = dir.join(if bilingual {
            "demo.bilingual.srt"
        } else {
            "demo.translated.srt"
        });
        let mut translations = original.segments.clone();
        translations[0].text = "你好".into();
        translations[1].text = "<i>再见</i>".into();
        fs::write(
            &output,
            render_document(
                &original,
                &translations,
                &RenderOptions::new(bilingual, None),
            )?,
        )?;
        let comparison = load_sidecar(&original, &output)?;
        Ok(Revision {
            original,
            comparison,
            output,
            index: 0,
            text: "早安".into(),
        })
    }

    #[test]
    fn reopen_corrected_bilingual_source_only_for_known_proposals() -> AppResult<()> {
        let temp = tempfile::tempdir()?;
        let mut edit = fixture(temp.path(), true)?;
        fs::write(&edit.original.path, ORIGINAL.replace("Hello", "teh moon"))?;
        edit.original = read_document(&edit.original.path)?;
        let before = fs::read_to_string(&edit.output)?;
        fs::write(&edit.output, before.replace("Hello", "another line"))?;
        assert!(load_sidecar(&edit.original, &edit.output).is_err());
        fs::write(&edit.output, before.replace("Hello", "the moon"))?;
        edit.comparison = load_sidecar(&edit.original, &edit.output)?;
        assert_eq!(edit.comparison.source[0].text, "the moon");
        save(edit, &Default::default())?;
        Ok(())
    }

    #[test]
    fn revision_preserves_other_cues_and_both_output_modes() -> AppResult<()> {
        let temp = tempfile::tempdir()?;
        for bilingual in [true, false] {
            let edit = fixture(temp.path(), bilingual)?;
            let path = edit.output.clone();
            let original = edit.original.clone();
            let before = fs::read_to_string(&path)?;
            save(edit, &Default::default())?;
            assert_eq!(fs::read_to_string(&path)?, before.replace("你好", "早安"));
            assert_eq!(fs::read_to_string(&original.path)?, ORIGINAL);
            assert_eq!(load_sidecar(&original, &path)?.translated[0].text, "早安");
        }
        Ok(())
    }
    #[test]
    fn scaled_bilingual_ass_retains_style_and_source() -> AppResult<()> {
        let temp = tempfile::tempdir()?;
        let src = temp.path().join("demo.ass");
        let output = temp.path().join("demo.bilingual.ass");
        let input = "[Script Info]\nPlayResY: 1040\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,sans-serif,71\n\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,{\\i1}Hello{\\i0}\n";
        fs::write(&src, input)?;
        let original = read_document(&src)?;
        let mut translated = original.segments.clone();
        translated[0].text = r"{\i1}你好{\i0}".into();
        let mut render = RenderOptions::new(true, None);
        render.bilingual_font_scale = 0.75;
        let before = render_document(&original, &translated, &render)?;
        fs::write(&output, &before)?;
        let comparison = TranslationComparison {
            source: original.segments.clone(),
            translated,
            render,
            policy: Default::default(),
        };
        save(
            Revision {
                original,
                comparison,
                output: output.clone(),
                index: 0,
                text: r"{\i1}早安{\i0}".into(),
            },
            &Default::default(),
        )?;
        assert_eq!(fs::read_to_string(output)?, before.replace("你好", "早安"));
        assert_eq!(fs::read_to_string(src)?, input);
        Ok(())
    }

    #[test]
    fn conflicts_invalid_tags_and_cancellation_never_replace_output() -> AppResult<()> {
        let temp = tempfile::tempdir()?;
        for mode in 0..5 {
            let mut edit = fixture(temp.path(), false)?;
            let path = edit.output.clone();
            let token = crate::CancellationToken::default();
            let cx = TaskContext {
                cancellation: token.guard(),
                ..Default::default()
            };
            match mode {
                0 => fs::write(&path, "external revision")?,
                1 => fs::write(&edit.original.path, "updated source")?,
                2 => edit.index = 1,
                3 => token.cancel(),
                _ => edit.text = "a\n\nb".into(),
            }
            let before = fs::read(&path)?;
            assert!(save(edit, &cx).is_err());
            assert_eq!(fs::read(path)?, before);
        }
        Ok(())
    }
    #[test]
    fn suggestion_has_no_disk_side_effects() -> AppResult<()> {
        let temp = tempfile::tempdir()?;
        let edit = fixture(temp.path(), true)?;
        let before = fs::read(&edit.output)?;
        let candidate = suggest(
            edit.original.segments[1].clone(),
            ResolvedSettings::default(),
            &TaskContext::default(),
        )?;
        assert!(candidate.contains("Bye") && !candidate.contains("Hello"));
        assert_eq!(fs::read(edit.output)?, before);
        Ok(())
    }
}
