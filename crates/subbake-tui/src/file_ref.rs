use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
struct TokenSpan {
    start: usize,
    end: usize,
    raw: String,
    value: String,
}

fn tokenize(text: &str) -> Vec<TokenSpan> {
    let mut spans = Vec::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let ch = text[i..].chars().next().unwrap_or(' ');
        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        let mut value = String::new();
        let mut quote: Option<char> = None;
        while i < bytes.len() {
            let c = text[i..].chars().next().unwrap_or(' ');
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                    i += c.len_utf8();
                    continue;
                }
                if q == '"' && c == '\\' && i + 1 < bytes.len() {
                    let next = text[i + 1..].chars().next().unwrap_or('\\');
                    if next == '"' || next == '\\' {
                        value.push(next);
                        i += 1 + next.len_utf8();
                        continue;
                    }
                }
                value.push(c);
                i += c.len_utf8();
                continue;
            }
            if c.is_whitespace() {
                break;
            }
            match c {
                '\'' => {
                    quote = Some('\'');
                    i += 1;
                }
                '"' => {
                    quote = Some('"');
                    i += 1;
                }
                '\\' if i + 1 < bytes.len() => {
                    let next = text[i + 1..].chars().next().unwrap_or('\\');
                    value.push(next);
                    i += 1 + next.len_utf8();
                }
                _ => {
                    value.push(c);
                    i += c.len_utf8();
                }
            }
        }
        spans.push(TokenSpan {
            start,
            end: i,
            raw: text[start..i].to_owned(),
            value,
        });
    }
    spans
}

fn unescape_quoted_inner(raw_after_at: &str) -> String {
    if let Some(inner) = raw_after_at
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
    {
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else if let Some(inner) = raw_after_at
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        inner.to_owned()
    } else {
        raw_after_at.to_owned()
    }
}

pub(crate) fn active_mention(text: &str, cursor: usize) -> Option<(Range<usize>, String)> {
    if cursor == 0 || cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    for span in tokenize(text) {
        if cursor > span.start && cursor <= span.end && span.raw.starts_with('@') {
            let before = &text[span.start + 1..cursor];
            let unquoted = before.trim_start_matches('"').trim_start_matches('\'');
            let unquoted = unquoted
                .strip_suffix('"')
                .or_else(|| unquoted.strip_suffix('\''))
                .unwrap_or(unquoted);
            let mut query = String::new();
            let mut chars = unquoted.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(next) = chars.next() {
                        query.push(next);
                    }
                } else {
                    query.push(c);
                }
            }
            return Some((span.start..span.end, query));
        }
    }
    None
}

pub(crate) fn format_mention_token(path_str: &str) -> String {
    if path_str.chars().any(char::is_whitespace) || path_str.contains('"') {
        format!("@\"{}\"", path_str)
    } else {
        format!("@{path_str}")
    }
}

pub(crate) fn replace_mention_token(
    text: &str,
    range: Range<usize>,
    token: &str,
) -> (String, usize) {
    let needs_space = text[range.end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_whitespace());
    let insert = if needs_space {
        format!("{token} ")
    } else {
        token.to_owned()
    };
    let new_cursor = range.start + insert.len();
    let mut out = String::with_capacity(text.len() + insert.len());
    out.push_str(&text[..range.start]);
    out.push_str(&insert);
    out.push_str(&text[range.end..]);
    (out, new_cursor)
}

pub(crate) fn workspace_entries(root: &Path, max_entries: usize) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 8 || visited >= max_entries {
            continue;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            visited += 1;
            if visited >= max_entries {
                break;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with('.') || name_str == "target" || name_str == "node_modules" {
                continue;
            }
            let path = entry.path();
            let is_dir = path.is_dir();
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel_str = rel.display().to_string();
            out.push((rel_str, is_dir));
            if is_dir {
                stack.push((path, depth + 1));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn match_rank(rel_lower: &str, query_lower: &str) -> Option<u8> {
    if query_lower.is_empty() {
        return Some(5);
    }
    let file_name = rel_lower.rsplit('/').next().unwrap_or(rel_lower);
    if file_name.starts_with(query_lower) {
        return Some(0);
    }
    if rel_lower.starts_with(query_lower) {
        return Some(1);
    }
    if file_name.contains(query_lower) {
        return Some(2);
    }
    if rel_lower.contains(query_lower) {
        return Some(3);
    }
    let mut chars = rel_lower.chars();
    let is_subseq = query_lower.chars().all(|q| chars.by_ref().any(|c| c == q));
    if is_subseq { Some(4) } else { None }
}

pub(crate) fn mention_matches(
    entries: &[(String, bool)],
    query: &str,
    limit: usize,
) -> Vec<(String, &'static str)> {
    let query_lower = query.to_lowercase();
    let mut scored: Vec<(u8, usize, &str, bool)> = entries
        .iter()
        .filter_map(|(rel, is_dir)| {
            let lower = rel.to_lowercase();
            match_rank(&lower, &query_lower).map(|rank| (rank, lower.len(), rel.as_str(), *is_dir))
        })
        .collect();
    scored.sort_by_key(|(rank, len, rel, _)| (*rank, *len, (*rel).to_owned()));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, rel, is_dir)| {
            let shown = if is_dir {
                format!("{rel}/")
            } else {
                rel.to_owned()
            };
            let desc = if is_dir { "directory" } else { "file" };
            (format_mention_token(&shown), desc)
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn resolve_token_path(raw_inner: &str, base: &Path) -> Option<PathBuf> {
    if raw_inner.is_empty() {
        return None;
    }
    let stripped = raw_inner.strip_prefix("file://").unwrap_or(raw_inner);
    let decoded = if stripped.contains('%') {
        percent_decode(stripped)
    } else {
        stripped.to_owned()
    };
    let path = PathBuf::from(&decoded);
    if path.is_absolute() {
        return path.exists().then_some(path);
    }
    let in_base = base.join(&path);
    if in_base.exists() {
        return Some(in_base);
    }
    if path.exists() {
        return Some(path);
    }
    None
}

pub(crate) fn normalize_dropped_paste(text: &str, base: &Path) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let spans = tokenize(trimmed);
    if spans.is_empty() {
        return None;
    }
    let mut paths = Vec::new();
    for span in &spans {
        let inner = span.value.trim_start_matches("file://");
        let has_file_uri = span.value.starts_with("file://");
        let decoded = if has_file_uri {
            percent_decode(inner)
        } else {
            span.value.clone()
        };
        let path = PathBuf::from(&decoded);
        let resolved = if path.is_absolute() {
            path.exists().then_some(path)
        } else {
            let candidate = base.join(&path);
            if candidate.exists() {
                Some(candidate)
            } else if path.exists() {
                Some(path)
            } else {
                None
            }
        };
        paths.push(resolved?);
    }
    let mut tokens = Vec::new();
    for path in &paths {
        let display = path
            .strip_prefix(base)
            .unwrap_or(path.as_path())
            .display()
            .to_string();
        let is_dir = path.is_dir();
        let shown = if is_dir {
            format!("{display}/")
        } else {
            display
        };
        tokens.push(format_mention_token(&shown));
    }
    Some(format!("{} ", tokens.join(" ")))
}

pub(crate) fn resolve_file_mentions(text: &str, base: &Path) -> String {
    let spans = tokenize(text);
    if spans.iter().all(|s| !s.raw.starts_with('@')) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for span in &spans {
        if span.start > cursor {
            out.push_str(&text[cursor..span.start]);
        }
        cursor = span.end;
        if let Some(inner_raw) = span.raw.strip_prefix('@') {
            let inner = unescape_quoted_inner(inner_raw);
            if let Some(resolved) = resolve_token_path(&inner, base) {
                let display = resolved
                    .strip_prefix(base)
                    .map(|p| p.display())
                    .unwrap_or_else(|_| resolved.display())
                    .to_string();
                if display.chars().any(char::is_whitespace) {
                    out.push('"');
                    out.push_str(&display);
                    out.push('"');
                } else {
                    out.push_str(&display);
                }
                continue;
            }
        }
        out.push_str(&span.raw);
    }
    if cursor < text.len() {
        out.push_str(&text[cursor..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_mention_finds_token_at_cursor_including_quoted_spaces() {
        let text = "review @E01 please";
        let at = text.find("@E01").expect("pos") + 3;
        let (range, query) = active_mention(text, at).expect("mention");
        assert_eq!(&text[range.clone()], "@E01");
        assert_eq!(range.start, 7);
        assert_eq!(query, "E0");

        assert!(active_mention("hello world", 5).is_none());
        assert!(active_mention("a @", 1).is_none());

        let qtext = "@\"Season 01/E";
        let (_, q) = active_mention(qtext, qtext.len()).expect("quoted mention");
        assert_eq!(q, "Season 01/E");
    }

    #[test]
    fn replace_mention_preserves_surrounding_text_and_cursor() {
        let (out, cursor) = replace_mention_token("see @Se end", 4..7, "@\"Season 01/\"");
        assert_eq!(out, "see @\"Season 01/\" end");
        assert_eq!(&out[..cursor], "see @\"Season 01/\"");
    }

    #[test]
    fn dropped_paste_handles_quotes_escapes_and_file_uris() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path().join("Season 01");
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("E 01.srt");
        std::fs::write(&file, "x").expect("file");

        let quoted = format!("'{}' ", file.display());
        let parsed = normalize_dropped_paste(&quoted, tmp.path()).expect("quoted drop");
        assert_eq!(parsed, "@\"Season 01/E 01.srt\" ");

        let escaped = format!("{} ", file.display().to_string().replace(' ', "\\ "));
        assert_eq!(
            normalize_dropped_paste(&escaped, tmp.path()).expect("escaped"),
            parsed
        );

        let uri = format!("file://{}/Season%2001/E%2001.srt", tmp.path().display());
        assert_eq!(
            normalize_dropped_paste(&uri, tmp.path()).expect("uri"),
            parsed
        );

        assert!(normalize_dropped_paste("just some words", tmp.path()).is_none());
        assert!(normalize_dropped_paste("/definitely/not/here.srt", tmp.path()).is_none());
    }

    #[test]
    fn resolve_mentions_turns_real_files_into_clean_paths_and_leaves_words() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path().join("Season 01");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("E01.srt"), "x").expect("file");

        let out =
            resolve_file_mentions("Read @\"Season 01/E01.srt\" and @Issues please", tmp.path());
        assert_eq!(out, "Read \"Season 01/E01.srt\" and @Issues please");

        std::fs::write(tmp.path().join("plain.srt"), "x").expect("file2");
        assert_eq!(
            resolve_file_mentions("check @plain.srt", tmp.path()),
            "check plain.srt"
        );
    }

    #[test]
    fn mention_matching_ranks_filename_prefix_first() {
        let entries = vec![
            ("docs/season-guide.md".to_owned(), false),
            ("E01.srt".to_owned(), false),
            ("E01-translated.srt".to_owned(), false),
        ];
        let matches = mention_matches(&entries, "e01", 8);
        assert_eq!(matches[0].0, "@E01.srt");
        assert_eq!(matches.len(), 2);
    }
}
