//! Keep formatting out of local inference. Reject incomplete or injected layout.
use regex::Regex;
use std::{ops::Range, sync::LazyLock};
static MARKUP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\[Nnh]|\{\\[^}\r\n]*\}|</?[a-zA-Z][^>\r\n]*>|\r\n?|\n").expect("inline markup")
});
pub struct Layout<'a> {
    source: &'a str,
    slots: Vec<Range<usize>>,
}
impl<'a> Layout<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut start = 0;
        let mut slots = vec![];
        for (end, next) in MARKUP
            .find_iter(source)
            .map(|m| (m.start(), m.end()))
            .chain([(source.len(), source.len())])
        {
            let raw = &source[start..end];
            let plain = raw.trim();
            if !plain.is_empty() {
                let left = start + raw.len() - raw.trim_start().len();
                slots.push(left..left + plain.len());
            }
            start = next;
        }
        Self { source, slots }
    }
    pub fn parts(&self) -> Vec<&str> {
        self.slots.iter().map(|r| &self.source[r.clone()]).collect()
    }
    pub fn restore(&self, parts: &[String]) -> Option<String> {
        if parts.len() != self.slots.len() {
            return None;
        }
        let mut out = String::new();
        let mut start = 0;
        for (slot, text) in self.slots.iter().zip(parts) {
            if text.trim().is_empty() || MARKUP.is_match(text) {
                return None;
            }
            out.push_str(&self.source[start..slot.start]);
            out.push_str(text.trim());
            start = slot.end;
        }
        out.push_str(&self.source[start..]);
        if MARKUP
            .find_iter(&out)
            .map(|m| m.as_str())
            .eq(MARKUP.find_iter(self.source).map(|m| m.as_str()))
        {
            Some(out)
        } else {
            None
        }
    }
}
#[test]
fn layout_rejects_new_tags_and_dropped_lines() {
    let l = Layout::new(" {\\i1}<i>Wait!</i>\\N Alice\r\n再见");
    assert_eq!(l.parts(), ["Wait!", "Alice", "再见"]);
    assert!(l.restore(&["Stop".into()]).is_none());
    assert!(l.restore(&["<b>".into(), "X".into(), "Y".into()]).is_none());
    assert_eq!(
        l.restore(&["等！".into(), "艾丽丝".into(), "Bye".into()])
            .as_deref(),
        Some(" {\\i1}<i>等！</i>\\N 艾丽丝\r\nBye")
    );
}
