//! Propose bounded edits. Only a reviewer can accept a proposal.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn run<B: crate::ports::LlmBackend>(
    pipeline: &mut SubtitlePipeline<B>,
    document: &SubtitleDocument,
) -> CoreResult<OcrCorrectionRun> {
    let mut source_segments = document.segments.clone();
    let mut usage = Usage::default();
    if pipeline.options.execution.mode == TranslationMode::Cinema
        && !pipeline.options.execution.dry_run
        && document.format != "txt"
    {
        let candidates = proposals(&source_segments, pipeline.language_rules.has("source-en"));
        if !candidates.is_empty() {
            correct_with_model(
                pipeline,
                &mut source_segments,
                &BTreeMap::new(),
                &candidates,
                &mut usage,
            )?;
        }
    }
    Ok(OcrCorrectionRun {
        source_segments,
        report: None,
        usage,
    })
}

/// Allowed source variants for reopening bilingual subtitles. A variant is
/// only a proposal until confirmed by the reviewer or matched in a saved file.
pub fn source_spelling_proposals(segments: &[SubtitleSegment]) -> BTreeMap<usize, String> {
    proposals(segments, true)
        .into_iter()
        .filter_map(|c| c.proposal.map(|text| (c.index, text)))
        .collect()
}

fn name(word: &str) -> bool {
    (5..=32).contains(&word.len())
        && word.as_bytes()[0].is_ascii_uppercase()
        && word[1..].bytes().all(|b| b.is_ascii_lowercase())
}

fn proposals(segments: &[SubtitleSegment], english: bool) -> Vec<Candidate> {
    let mut counts = BTreeMap::new();
    if english {
        for segment in segments {
            for word in segment
                .text
                .unicode_words()
                .filter(|s| name(s))
                .collect::<BTreeSet<_>>()
            {
                *counts.entry(word).or_insert(0usize) += 1;
            }
        }
    }
    // Only unambiguous one-letter substitutions with three independent witnesses.
    let mut variants = BTreeMap::new();
    for (&word, _) in counts.iter().filter(|(_, n)| **n >= 3) {
        for i in 1..word.len() {
            let mut key = word.to_owned();
            key.replace_range(i..i + 1, "*");
            variants
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(word));
        }
    }
    let mut result = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        let text = &segment.text;
        if text.contains(['<', '{', '@', '/']) || text.len() > 1024 {
            continue;
        }
        let mut proposal = text.clone();
        for (bad, good) in [
            ("因该", "应该"),
            ("己经", "已经"),
            ("一但", "一旦"),
            ("再接再励", "再接再厉"),
            ("迫不急待", "迫不及待"),
            ("莫明其妙", "莫名其妙"),
        ] {
            proposal = proposal.replace(bad, good);
        }
        if english && proposal == *text {
            for (start, word) in text.unicode_word_indices() {
                let replacement = match word {
                    "teh" => Some("the"),
                    "Teh" => Some("The"),
                    "recieve" => Some("receive"),
                    "definately" => Some("definitely"),
                    "wierd" => Some("weird"),
                    "becuase" => Some("because"),
                    _ if counts.get(word) == Some(&1) => {
                        let options = (1..word.len())
                            .filter_map(|i| {
                                let mut key = word.to_owned();
                                key.replace_range(i..i + 1, "*");
                                variants.get(&key).copied().flatten()
                            })
                            .collect::<Vec<_>>();
                        match options.as_slice() {
                            [only] => Some(*only),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(value) = replacement {
                    proposal.replace_range(start..start + word.len(), value);
                    break;
                }
            }
        }
        if proposal != *text && validate_correction(text, &proposal, &[]).is_ok() {
            result.push(Candidate {
                index,
                reasons: vec!["possible spelling error or rare name variant".into()],
                proposal: Some(proposal),
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recurring_name_requires_unique_evidence() {
        let mut segments = [
            "See Malekith.",
            "Malekith!",
            "Where is Malekith?",
            "Malekyth 123",
            "<i>Malekuth</i>",
            "One.",
            "Two.",
        ]
        .iter()
        .enumerate()
        .map(|(i, text)| SubtitleSegment {
            id: i.to_string(),
            text: text.to_string(),
            start: None,
            end: None,
            identifier: None,
            settings: None,
            semantic: Default::default(),
        })
        .collect::<Vec<_>>();

        assert_eq!(
            source_spelling_proposals(&segments),
            BTreeMap::from([(3, "Malekith 123".into())])
        );
        for s in &mut segments[4..7] {
            s.text = "Malekath".into();
        }
        assert!(source_spelling_proposals(&segments).is_empty());
    }
}
