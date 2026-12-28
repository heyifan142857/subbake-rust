//! Local, exact-stem sidecar discovery for the automatic media pipeline.
use super::*;
use subbake_core::languages::normalize_language_name;

fn base(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

fn language_suffix(stem: &str, movie: &str) -> Option<String> {
    let suffix = stem.strip_prefix(movie)?;
    if suffix.is_empty() {
        return Some(String::new());
    }
    let suffix = suffix.strip_prefix('.')?;
    let tag = suffix
        .strip_suffix(".sdh")
        .or_else(|| suffix.strip_suffix(".cc"))
        .unwrap_or(suffix);
    if tag.contains('.')
        || matches!(
            tag,
            "sdh" | "cc" | "hi" | "dub" | "sub" | "alt" | "raw" | "bad"
        )
    {
        return None;
    }
    let lang = normalize_language_name(tag, false);
    // The general language parser also accepts arbitrary three-letter codes.
    // Do not interpret release suffixes and dual-language tags as languages.
    if base(&lang).len() != 2
        || lang.split('-').skip(1).any(|part| {
            !matches!(part.len(), 2 | 4) || !part.chars().all(|c| c.is_ascii_alphabetic())
        })
        || matches!(
            tag,
            "en-zh" | "zh-en" | "en-cn" | "cn-en" | "ja-zh" | "zh-ja"
        )
    {
        return None;
    }
    Some(lang)
}

fn usable(doc: &SubtitleDocument, source: &str, target: &str, tag: &str) -> bool {
    let mut han = 0;
    let mut latin = 0;
    let mut kana = 0;
    let mut bilingual = 0;
    let mut count = 0;
    for cue in doc
        .segments
        .iter()
        .filter(|s| !s.text.trim().is_empty())
        .take(80)
    {
        if cue.start.is_none() || cue.end.is_none() {
            return false;
        }
        count += 1;
        let mut zh = false;
        let mut en = false;
        for line in cue.text.lines() {
            let chinese = line.chars().filter(|c| ('一'..='鿿').contains(c)).count();
            let english = line.chars().filter(char::is_ascii_alphabetic).count();
            han += chinese;
            latin += english;
            kana += line.chars().filter(|c| ('ぁ'..='ヿ').contains(c)).count();
            zh |= chinese > 0;
            en |= chinese == 0 && english >= 3;
        }
        bilingual += usize::from(zh && en);
    }
    if count == 0 || bilingual * 2 >= count {
        return false;
    }
    let expected = if tag.is_empty() {
        base(source)
    } else {
        base(tag)
    };
    if kana == 0 && han > 0 && han * 2 >= latin {
        return expected == "zh" || (expected == "Auto" && base(target) != "zh");
    }
    if kana > 0 {
        return expected == "ja" || (expected == "Auto" && base(target) != "ja");
    }
    if latin > 0
        && han == 0
        && (matches!(expected, "zh" | "ja" | "ko") || (expected == "Auto" && base(target) == "en"))
    {
        return false;
    }
    true
}

pub(super) fn find(
    request: &PipelineRequest,
    cancel: &CancellationGuard,
) -> AdapterResult<Option<PathBuf>> {
    let path = &request.input_path;
    let settings = &request.settings.translation;
    if request.transcription_settings.sidecar_path.is_some()
        || settings.subtitle_stream_index.is_some()
        || !path.is_file()
        || request
            .output_path
            .as_deref()
            .is_some_and(|p| !is_supported_subtitle_path(p))
        || !path.extension().and_then(|s| s.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "mp4"
                    | "mov"
                    | "m4v"
                    | "mkv"
                    | "webm"
                    | "avi"
                    | "ts"
                    | "flv"
                    | "mpg"
                    | "mpeg"
                    | "m2ts"
                    | "wmv"
            )
        })
    {
        return Ok(None);
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    let movie = stem.to_lowercase();
    let source = normalize_language_name(&settings.source_language, true);
    let target = normalize_language_name(&settings.target_language, false);
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(None);
    };
    let mut matches = Vec::new();
    for entry in entries.flatten() {
        cancel.check()?;
        let p = entry.path();
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(tag) = language_suffix(&stem.to_lowercase(), &movie) else {
            continue;
        };
        if !is_supported_subtitle_path(&p)
            || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
            || !entry.file_type().is_ok_and(|t| t.is_file())
            || !entry.metadata().is_ok_and(|m| m.len() <= 16 * 1024 * 1024)
        {
            continue;
        }
        if !tag.is_empty() && (tag == target || (source != "Auto" && base(&source) != base(&tag))) {
            continue;
        }
        let rank = if tag == source || (source != "Auto" && base(&tag) == base(&source)) {
            0
        } else if tag.is_empty() {
            1
        } else {
            2
        };
        matches.push((rank, tag, p));
    }
    matches.sort();
    let mut best = None;
    for (rank, tag, p) in matches {
        cancel.check()?;
        if best.as_ref().is_some_and(|(r, _)| *r < rank) {
            break;
        }
        let Ok(doc) = read_document(&p) else { continue };
        if !usable(&doc, &source, &target, &tag) {
            continue;
        }
        if best.is_some() {
            return Ok(None);
        }
        best = Some((rank, p));
    }
    if let Some((_, p)) = best {
        if let Some(out) = &request.output_path
            && out.exists()
            && fs::canonicalize(out).ok() == fs::canonicalize(&p).ok()
        {
            return Err(AdapterError::invalid_input(
                "output would overwrite the discovered subtitle",
            ));
        }
        return Ok(Some(p));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefers_requested_language_and_respects_manual_track() {
        let dir = tempfile::tempdir().expect("directory");
        let movie = dir.path().join("Film.2020.mp4");
        fs::write(&movie, b"dummy").expect("movie");
        let mut req = PipelineRequest {
            input_path: movie,
            output_path: None,
            settings: ResolvedSettings::default(),
            transcription_settings: Default::default(),
        };
        req.settings.translation.source_language = "English".into();
        req.settings.translation.target_language = "Chinese".into();
        let write = |suffix: &str, text: &str| {
            let p = dir.path().join(format!("Film.2020{suffix}.srt"));
            fs::write(&p, format!("1\n00:00:01,000 --> 00:00:04,000\n{text}\n")).expect("fixture");
            p
        };
        let check = |q: &PipelineRequest| find(q, &CancellationGuard::never()).expect("search");
        write(".translated", "Wrong");
        write(".en-zh", "Wrong");
        write(".en.forced", "Wrong");
        write(".bilingual", "Wrong");
        write(".zh", "你好");
        write("", "你好\nHello");
        assert_eq!(check(&req), None);
        let en = write(".en", "Hello");
        assert_eq!(check(&req), Some(en.clone()));
        let PipelineOutcome::Subtitle(out) = run_pipeline(req.clone()).expect("pipeline") else {
            panic!("expected sidecar")
        };
        assert!(out.output_path.expect("path").is_file());
        let second = write(".eng", "Another version");
        assert_eq!(check(&req), None);
        fs::write(second, "not a subtitle").expect("corrupt fixture");
        req.transcription_settings.sidecar_path = Some(en.clone());
        assert_eq!(check(&req), None);
        req.transcription_settings.sidecar_path = None;
        req.output_path = Some(en);
        assert!(find(&req, &CancellationGuard::never()).is_err());
        req.output_path = None;
        req.settings.translation.subtitle_stream_index = Some(1);
        assert_eq!(check(&req), None);
    }
}
