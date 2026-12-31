use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use subbake_agent::AgentEvent;
use subbake_agent::session::EventTag;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Read,
    Search,
    List,
    Translate,
    Transcribe,
    Edit,
    FileOp,
    Command,
    Diagnose,
    Profile,
    Other,
}

impl Category {
    pub fn from_tool(name: &str) -> Self {
        match name {
            "read_file" | "read_file_preview" => Self::Read,
            "search_files" => Self::Search,
            "list_files"
            | "workspace_queue"
            | "recent_translations"
            | "candidate_subtitles"
            | "list_profiles"
            | "inspect_media" => Self::List,
            "translate_file" | "translate_series" => Self::Translate,
            "transcribe_audio" => Self::Transcribe,
            "edit_subtitle" => Self::Edit,
            "apply_patch" | "rename_path" | "delete_file" | "delete_external_path" => Self::FileOp,
            "run_command" => Self::Command,
            "diagnose_path" | "diagnose_text" | "inspect_alignment" => Self::Diagnose,
            "switch_profile" => Self::Profile,
            _ => Self::Other,
        }
    }

    pub fn closed_label(self, zh: bool) -> &'static str {
        match self {
            Self::Read => crate::locale::pick(zh, "Read files", "读取文件"),
            Self::Search => crate::locale::pick(zh, "Searched files", "搜索文件"),
            Self::List => crate::locale::pick(zh, "Inspected workspace", "查看工作区"),
            Self::Translate => crate::locale::pick(zh, "Translated subtitles", "翻译字幕"),
            Self::Transcribe => crate::locale::pick(zh, "Transcribed audio", "转录音频"),
            Self::Edit => crate::locale::pick(zh, "Edited subtitles", "编辑字幕"),
            Self::FileOp => crate::locale::pick(zh, "Changed files", "修改文件"),
            Self::Command => crate::locale::pick(zh, "Ran commands", "运行命令"),
            Self::Diagnose => crate::locale::pick(zh, "Diagnosed issues", "诊断问题"),
            Self::Profile => crate::locale::pick(zh, "Switched profile", "切换配置"),
            Self::Other => crate::locale::pick(zh, "Called tools", "调用工具"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Read | Self::FileOp => "file",
            Self::Search => "search",
            Self::List => "folder",
            Self::Translate => "cc",
            Self::Transcribe => "play",
            Self::Edit => "opts",
            Self::Command => "terminal",
            Self::Diagnose => "info",
            Self::Profile => "user",
            Self::Other => "gear",
        }
    }
}

fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub fn summarize_categories(categories: &[Category], zh: bool) -> String {
    let mut counts: Vec<(Category, usize, usize)> = Vec::new();
    for (i, cat) in categories.iter().enumerate() {
        if let Some(entry) = counts.iter_mut().find(|(c, _, _)| c == cat) {
            entry.1 += 1;
        } else {
            counts.push((*cat, 1, i));
        }
    }
    counts.sort_by_key(|(_, count, order)| (std::cmp::Reverse(*count), *order));
    let labels: Vec<&str> = counts
        .iter()
        .take(3)
        .map(|(cat, _, _)| cat.closed_label(zh))
        .collect();
    if zh {
        return match labels.as_slice() {
            [] => "分析完成".to_owned(),
            [one] => (*one).to_owned(),
            [a, b] => format!("{a}和{b}"),
            [a, b, c] => {
                if counts.len() > 3 {
                    format!("{a}、{b}、{c}等")
                } else {
                    format!("{a}、{b}和{c}")
                }
            }
            _ => unreachable!(),
        };
    }
    match labels.as_slice() {
        [] => "Analysis completed".to_owned(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} and {}", lower_first(b)),
        [a, b, c] => {
            let base = format!("{a}, {} and {}", lower_first(b), lower_first(c));
            if counts.len() > 3 {
                format!("{a}, {}, {}, etc.", lower_first(b), lower_first(c))
            } else {
                base
            }
        }
        _ => unreachable!(),
    }
}

#[derive(Debug, Clone)]
pub struct ToolRow {
    pub key: String,
    pub name: String,
    pub headline: String,
    pub detail: Option<String>,
    pub body: Option<String>,
    pub state: ToolState,
    pub duration_ms: Option<u64>,
    pub category: Category,
}

#[derive(Debug, Clone)]
pub struct GroupView {
    pub key: String,
    pub tools: Vec<ToolRow>,
    pub closed: bool,
    pub title: String,
    pub icon: &'static str,
    pub has_error: bool,
}

impl GroupView {
    fn new() -> Self {
        Self {
            key: String::new(),
            tools: Vec::new(),
            closed: false,
            title: String::new(),
            icon: "gear",
            has_error: false,
        }
    }

    fn push(&mut self, tool: ToolRow) {
        if self.key.is_empty() {
            self.key = tool.key.clone();
        }
        self.tools.push(tool);
    }

    fn finish(&mut self, closed: bool, zh: bool) {
        self.closed = closed;
        let mut cats = Vec::new();
        let mut live_title: Option<String> = None;
        self.has_error = false;
        for tool in &self.tools {
            cats.push(tool.category);
            if tool.state == ToolState::Running {
                live_title = Some(tool.headline.clone());
            }
            if tool.state == ToolState::Failed {
                self.has_error = true;
            }
        }
        let live_icon = self
            .tools
            .iter()
            .rfind(|t| t.state == ToolState::Running)
            .map(|t| t.category.icon());
        self.title = match live_title {
            Some(title) if !closed => title,
            _ => summarize_categories(&cats, zh),
        };
        self.icon = if closed {
            self.tools
                .first()
                .map(|t| t.category.icon())
                .unwrap_or("gear")
        } else {
            live_icon.unwrap_or("gear")
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyKind {
    Assistant,
    Commentary,
    AskUser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeTone {
    Muted,
    Warning,
    Danger,
}

#[derive(Debug, Clone)]
pub enum Block {
    Group(GroupView),
    Reply { kind: ReplyKind, text: String },
    Plan { message: String, calls: Vec<String> },
    Notice { text: String, tone: NoticeTone },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextChipKind {
    File,
    Directory,
    Episode,
    Cue,
    Issue,
    Glossary,
}

#[derive(Debug, Clone)]
pub struct ContextChip {
    pub kind: ContextChipKind,
    pub label: String,
    pub path: Option<PathBuf>,
    pub detail: String,
}

fn context_line(line: &str) -> Option<ContextChip> {
    for (prefix, kind) in [
        ("Attached file: ", ContextChipKind::File),
        ("Attached directory: ", ContextChipKind::Directory),
    ] {
        if let Some(raw) = line.strip_prefix(prefix) {
            let path = PathBuf::from(raw.trim());
            let label = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            return Some(ContextChip {
                kind,
                label,
                path: Some(path),
                detail: line.to_owned(),
            });
        }
    }
    if let Some(rest) = line.strip_prefix("Selected cue #") {
        let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !id.is_empty() {
            return Some(ContextChip {
                kind: ContextChipKind::Cue,
                label: format!("Cue #{id}"),
                path: None,
                detail: line.to_owned(),
            });
        }
        return None;
    }
    if let Some(rest) = line.strip_prefix("Issue #") {
        let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !id.is_empty() && rest[id.len()..].starts_with(':') {
            return Some(ContextChip {
                kind: ContextChipKind::Issue,
                label: format!("Issue #{id}"),
                path: None,
                detail: line.to_owned(),
            });
        }
        return None;
    }
    if let Some(rest) = line.strip_prefix("Episode ") {
        if let Some((id, _)) = rest.split_once(": ")
            && !id.is_empty()
        {
            return Some(ContextChip {
                kind: ContextChipKind::Episode,
                label: id.to_owned(),
                path: None,
                detail: line.to_owned(),
            });
        }
        return None;
    }
    if line.starts_with("Season glossary override: ") {
        return Some(ContextChip {
            kind: ContextChipKind::Glossary,
            label: "Glossary".to_owned(),
            path: None,
            detail: line.to_owned(),
        });
    }
    None
}

pub fn split_user_context(text: &str) -> (String, Vec<ContextChip>) {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(first) = lines.iter().position(|line| context_line(line).is_some()) else {
        return (text.to_owned(), Vec::new());
    };
    let mut chips: Vec<ContextChip> = Vec::new();
    for line in &lines[first..] {
        if let Some(chip) = context_line(line) {
            chips.push(chip);
        } else if let Some(last) = chips.last_mut() {
            last.detail.push('\n');
            last.detail.push_str(line);
        }
    }
    (lines[..first].join("\n"), chips)
}

pub fn attachment_prompt_lines(paths: &[PathBuf], root: &Path) -> String {
    let mut out = String::new();
    for path in paths {
        let display = path.strip_prefix(root).unwrap_or(path);
        if path.is_dir() {
            out.push_str(&format!("\nAttached directory: {}", display.display()));
        } else {
            out.push_str(&format!("\nAttached file: {}", display.display()));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct UserView {
    pub prompt: String,
    pub chips: Vec<ContextChip>,
}

#[derive(Debug, Clone)]
pub struct TurnView {
    pub user: Option<UserView>,
    pub blocks: Vec<Block>,
    pub tool_count: usize,
    pub running: bool,
    pub failed: bool,
    pub stopped: bool,
}

impl TurnView {
    pub fn has_process(&self) -> bool {
        self.blocks.iter().any(|b| matches!(b, Block::Group(_)))
    }

    pub fn default_process_open(&self) -> bool {
        self.running || self.failed || self.stopped
    }

    pub fn default_group_open(&self, group: &GroupView) -> bool {
        self.running && !group.closed
    }
}

fn str_field<'a>(data: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    data.get(key).and_then(|v| v.as_str())
}

struct DoneInfo {
    state: ToolState,
    headline: String,
    detail: Option<String>,
    duration_ms: Option<u64>,
    body: Option<String>,
}

fn done_info(ev: &AgentEvent) -> (Option<String>, DoneInfo) {
    let name = str_field(&ev.data, "tool_name").unwrap_or(&ev.text);
    let detail = str_field(&ev.data, "detail").map(str::to_owned);
    let duration_ms = ev.data.get("duration_ms").and_then(|v| v.as_u64());
    let call_id = str_field(&ev.data, "call_id").map(str::to_owned);
    let (state, body) = match ev.tag() {
        EventTag::ToolCompleted => (ToolState::Done, detail.clone()),
        EventTag::ToolFailed => {
            let prefix = format!("{name}: ");
            let err = ev.text.strip_prefix(&prefix).unwrap_or(&ev.text).to_owned();
            (ToolState::Failed, Some(err))
        }
        _ => (ToolState::Cancelled, detail.clone()),
    };
    (
        call_id,
        DoneInfo {
            state,
            headline: str_field(&ev.data, "headline").unwrap_or(name).to_owned(),
            detail,
            duration_ms,
            body,
        },
    )
}

struct TurnAccumulator {
    user: Option<UserView>,
    blocks: Vec<Block>,
    failed: bool,
    stopped: bool,
}

impl TurnAccumulator {
    fn new(user: Option<String>) -> Self {
        Self {
            user: user.map(|t| {
                let (prompt, chips) = split_user_context(&t);
                UserView { prompt, chips }
            }),
            blocks: Vec::new(),
            failed: false,
            stopped: false,
        }
    }

    fn finish(self, running: bool, zh: bool) -> TurnView {
        let mut blocks: Vec<Block> = Vec::new();
        for block in self.blocks {
            if let Block::Group(group) = block {
                if group.tools.is_empty() {
                    continue;
                }
                blocks.push(Block::Group(group));
            } else {
                blocks.push(block);
            }
        }
        // Close all groups except the trailing open group of a running turn.
        let last_group = match blocks.last() {
            Some(Block::Group(_)) if running => blocks.len() - 1,
            _ => usize::MAX,
        };
        for (i, block) in blocks.iter_mut().enumerate() {
            if let Block::Group(group) = block {
                group.finish(i != last_group, zh);
            }
        }
        let tool_count = blocks
            .iter()
            .map(|b| match b {
                Block::Group(g) => g.tools.len(),
                _ => 0,
            })
            .sum();
        TurnView {
            user: self.user,
            blocks,
            tool_count,
            running,
            failed: self.failed,
            stopped: self.stopped,
        }
    }
}

fn push_tool(blocks: &mut Vec<Block>, tool: ToolRow) {
    if let Some(Block::Group(group)) = blocks.last_mut() {
        group.push(tool);
        return;
    }
    let mut group = GroupView::new();
    group.push(tool);
    blocks.push(Block::Group(group));
}

fn push_separator(blocks: &mut Vec<Block>, block: Block) {
    blocks.push(block);
}

pub fn build_turns(events: &[AgentEvent], running: bool, zh: bool) -> Vec<TurnView> {
    let mut segments: Vec<(Option<String>, Vec<&AgentEvent>)> = Vec::new();
    let mut current: Option<(Option<String>, Vec<&AgentEvent>)> = None;
    for ev in events {
        if ev.tag() == EventTag::User {
            if let Some(seg) = current.take() {
                segments.push(seg);
            }
            current = Some((Some(ev.text.clone()), Vec::new()));
        } else {
            current.get_or_insert_with(|| (None, Vec::new())).1.push(ev);
        }
    }
    if let Some(seg) = current.take() {
        segments.push(seg);
    }

    let total = segments.len();
    let mut out = Vec::new();
    for (idx, (user, seg_events)) in segments.into_iter().enumerate() {
        let is_running = running && idx + 1 == total;
        let mut acc = TurnAccumulator::new(user);
        let mut done: HashMap<String, DoneInfo> = HashMap::new();
        let mut started_ids: HashSet<String> = HashSet::new();
        for ev in &seg_events {
            match ev.tag() {
                EventTag::ToolCompleted | EventTag::ToolFailed | EventTag::ToolCancelled => {
                    let (id, info) = done_info(ev);
                    if let Some(id) = id {
                        done.insert(id, info);
                    }
                }
                EventTag::ToolStarted => {
                    if let Some(id) = str_field(&ev.data, "call_id") {
                        started_ids.insert(id.to_owned());
                    }
                }
                _ => {}
            }
        }
        for ev in &seg_events {
            match ev.tag() {
                EventTag::Assistant | EventTag::Commentary | EventTag::AskUser => {
                    if ev.text.trim().is_empty() {
                        continue;
                    }
                    let kind = match ev.tag() {
                        EventTag::Assistant => ReplyKind::Assistant,
                        EventTag::Commentary => ReplyKind::Commentary,
                        _ => ReplyKind::AskUser,
                    };
                    push_separator(
                        &mut acc.blocks,
                        Block::Reply {
                            kind,
                            text: ev.text.clone(),
                        },
                    );
                }
                EventTag::ToolStarted => {
                    let call_id = str_field(&ev.data, "call_id").map(str::to_owned);
                    let name = str_field(&ev.data, "tool_name")
                        .unwrap_or(&ev.text)
                        .to_owned();
                    if let Some(info) = call_id.as_ref().and_then(|id| done.get(id)) {
                        let key = call_id
                            .clone()
                            .unwrap_or_else(|| format!("ev-{}", acc.blocks.len()));
                        push_tool(
                            &mut acc.blocks,
                            ToolRow {
                                key,
                                name: name.clone(),
                                category: Category::from_tool(&name),
                                headline: info.headline.clone(),
                                detail: info.detail.clone(),
                                body: info.body.clone(),
                                state: info.state,
                                duration_ms: info.duration_ms,
                            },
                        );
                    } else {
                        let key = call_id.unwrap_or_else(|| format!("start-{}", acc.blocks.len()));
                        let detail = str_field(&ev.data, "detail").map(str::to_owned);
                        let headline = str_field(&ev.data, "headline").unwrap_or(&name).to_owned();
                        push_tool(
                            &mut acc.blocks,
                            ToolRow {
                                key,
                                category: Category::from_tool(&name),
                                name,
                                headline,
                                detail,
                                body: None,
                                state: ToolState::Running,
                                duration_ms: None,
                            },
                        );
                    }
                }
                EventTag::ToolCompleted | EventTag::ToolFailed | EventTag::ToolCancelled => {
                    let (call_id, info) = done_info(ev);
                    if let Some(id) = &call_id
                        && started_ids.contains(id)
                    {
                        continue;
                    }
                    let name = str_field(&ev.data, "tool_name")
                        .unwrap_or(&ev.text)
                        .to_owned();
                    let key = call_id.unwrap_or_else(|| format!("done-{}", acc.blocks.len()));
                    push_tool(
                        &mut acc.blocks,
                        ToolRow {
                            key,
                            category: Category::from_tool(&name),
                            name,
                            headline: info.headline,
                            detail: info.detail,
                            body: info.body,
                            state: info.state,
                            duration_ms: info.duration_ms,
                        },
                    );
                }
                EventTag::Plan => {
                    let message = str_field(&ev.data, "message")
                        .unwrap_or(&ev.text)
                        .to_owned();
                    let calls = ev
                        .data
                        .get("tool_calls")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|c| {
                                    c.get("name")
                                        .or_else(|| c.get("tool_name"))
                                        .and_then(|n| n.as_str())
                                })
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if !message.trim().is_empty() || !calls.is_empty() {
                        push_separator(&mut acc.blocks, Block::Plan { message, calls });
                    }
                }
                EventTag::Error => {
                    acc.failed = true;
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: ev.text.clone(),
                            tone: NoticeTone::Danger,
                        },
                    );
                }
                EventTag::Cancelled => {
                    acc.stopped = true;
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: crate::locale::pick(zh, "Stopped", "已停止").to_owned(),
                            tone: NoticeTone::Warning,
                        },
                    );
                }
                EventTag::CommandApprovalRequested => {
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: if zh {
                                format!("请求批准 · {}", ev.text)
                            } else {
                                format!("Approval requested · {}", ev.text)
                            },
                            tone: NoticeTone::Warning,
                        },
                    );
                }
                EventTag::Approve | EventTag::CommandApproved => {
                    let text = if ev.tag() == EventTag::Approve {
                        crate::locale::pick(zh, "Plan approved", "方案已批准")
                    } else {
                        crate::locale::pick(zh, "Command approved", "命令已批准")
                    };
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: text.to_owned(),
                            tone: NoticeTone::Muted,
                        },
                    );
                }
                EventTag::Reject | EventTag::CommandRejected => {
                    let text = if ev.tag() == EventTag::Reject {
                        crate::locale::pick(zh, "Plan rejected", "方案已拒绝")
                    } else {
                        crate::locale::pick(zh, "Command rejected", "命令已拒绝")
                    };
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: text.to_owned(),
                            tone: NoticeTone::Muted,
                        },
                    );
                }
                EventTag::Undo => {
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: crate::locale::pick(zh, "Undid last changes", "已撤销上次修改")
                                .to_owned(),
                            tone: NoticeTone::Muted,
                        },
                    );
                }
                EventTag::Profile => {
                    push_separator(
                        &mut acc.blocks,
                        Block::Notice {
                            text: format!(
                                "{}: {}",
                                crate::locale::pick(zh, "Profile", "配置"),
                                ev.text
                            ),
                            tone: NoticeTone::Muted,
                        },
                    );
                }
                // Protocol / bookkeeping events neither join nor split groups (DSH rule).
                EventTag::User
                | EventTag::FinalToolCall
                | EventTag::FileOperation
                | EventTag::Unknown => {}
            }
        }
        out.push(acc.finish(is_running, zh));
    }
    out.into_iter()
        .filter(|t| t.user.is_some() || !t.blocks.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use subbake_agent::event::EventKind;

    fn tool_start(id: &str, name: &str, headline: &str) -> AgentEvent {
        AgentEvent::from_kind(&EventKind::ToolStarted {
            call_id: id.to_owned(),
            tool_name: name.to_owned(),
            headline: headline.to_owned(),
            detail: None,
        })
    }

    fn tool_done(id: &str, name: &str, headline: &str) -> AgentEvent {
        AgentEvent::from_kind(&EventKind::ToolCompleted {
            call_id: id.to_owned(),
            tool_name: name.to_owned(),
            headline: headline.to_owned(),
            detail: Some("12 lines · 10ms".to_owned()),
            duration_ms: 10,
        })
    }

    fn user(text: &str) -> AgentEvent {
        AgentEvent::from_kind(&EventKind::User {
            text: text.to_owned(),
        })
    }

    #[test]
    fn user_context_splits_prompt_and_chips() {
        let tmp = tempfile::tempdir().expect("tmp");
        let root = tmp.path();
        let sub = root.join("Season 1");
        std::fs::create_dir_all(&sub).expect("dir");
        let file = sub.join("E01.srt");
        std::fs::write(&file, "1\n").expect("file");
        let paths = vec![file.clone(), sub.clone()];
        let mut text = "Fix timing here".to_owned();
        text.push_str("\nEpisode S01E01: /series/S01E01.srt (translation: /series/out.srt)");
        text.push_str("\nIssue #12: overlap");
        text.push_str("\nSelected cue #4 (content only): hello\nworld");
        text.push_str(&attachment_prompt_lines(&paths, root));
        let (prompt, chips) = split_user_context(&text);
        assert_eq!(prompt, "Fix timing here");
        assert_eq!(chips.len(), 5);
        assert_eq!(chips[0].label, "S01E01");
        assert_eq!(chips[1].label, "Issue #12");
        assert_eq!(chips[2].label, "Cue #4");
        assert!(chips[2].detail.contains("world"));
        assert_eq!(chips[3].label, "E01.srt");
        assert_eq!(chips[3].path, Some(PathBuf::from("Season 1/E01.srt")));
        assert_eq!(chips[4].kind, ContextChipKind::Directory);
        assert_eq!(chips[4].path, Some(PathBuf::from("Season 1")));
    }

    #[test]
    fn category_summary_ranks_counts_and_limits_labels() {
        assert_eq!(
            summarize_categories(&[Category::Read, Category::Command, Category::Read], false),
            "Read files and ran commands"
        );
        assert_eq!(summarize_categories(&[], false), "Analysis completed");
        assert_eq!(
            summarize_categories(&[Category::Edit], false),
            "Edited subtitles"
        );
        assert_eq!(
            summarize_categories(
                &[
                    Category::Read,
                    Category::Command,
                    Category::Edit,
                    Category::Search,
                ],
                false,
            ),
            "Read files, ran commands, edited subtitles, etc."
        );
    }

    #[test]
    fn chinese_group_summaries_localize() {
        assert_eq!(
            summarize_categories(&[Category::Read, Category::Command, Category::Read], true),
            "读取文件和运行命令"
        );
        assert_eq!(
            summarize_categories(&[Category::Read, Category::Command, Category::Edit], true),
            "读取文件、运行命令和编辑字幕"
        );
        assert_eq!(summarize_categories(&[], true), "分析完成");
    }

    #[test]
    fn tools_pair_by_call_id_and_replies_split_groups() {
        let events = vec![
            user("Review episode"),
            tool_start("c1", "read_file", "Reading E01.srt"),
            tool_done("c1", "read_file", "Read E01.srt"),
            tool_start("c2", "run_command", "Running command"),
            AgentEvent::from_kind(&EventKind::Commentary {
                text: "Found timing drift, checking more.".into(),
            }),
            tool_start("c3", "read_file", "Reading E02.srt"),
            tool_done("c3", "read_file", "Read E02.srt"),
            AgentEvent::from_kind(&EventKind::Assistant {
                text: "Done.".into(),
            }),
        ];
        let turns = build_turns(&events, true, false);
        assert_eq!(turns.len(), 1);
        let t = &turns[0];
        assert!(t.running);
        assert_eq!(t.tool_count, 3);
        assert!(matches!(&t.blocks[0], Block::Group(g) if g.closed && g.tools.len() == 2));
        assert!(matches!(
            &t.blocks[1],
            Block::Reply {
                kind: ReplyKind::Commentary,
                ..
            }
        ));
        assert!(
            matches!(&t.blocks[2], Block::Group(g) if g.closed && g.tools[0].state == ToolState::Done)
        );
        assert!(matches!(
            &t.blocks[3],
            Block::Reply {
                kind: ReplyKind::Assistant,
                ..
            }
        ));
        // c2 never completed: still rendered once in Running state.
        if let Block::Group(g) = &t.blocks[0] {
            assert_eq!(g.tools[1].state, ToolState::Running);
            assert_eq!(g.tools[0].detail.as_deref(), Some("12 lines · 10ms"));
        }

        // A trailing group in a running turn (not yet ended by a reply) stays open live.
        let live_events = vec![user("Go"), tool_start("c9", "read_file", "Reading E09.srt")];
        let live = build_turns(&live_events, true, false);
        if let Block::Group(g) = &live[0].blocks[0] {
            assert!(!g.closed);
            assert_eq!(g.title, "Reading E09.srt");
            assert!(live[0].default_group_open(g));
        } else {
            panic!("expected live group");
        }
    }

    #[test]
    fn completed_turn_collapses_unless_failed_or_stopped() {
        let base = vec![
            user("Hi"),
            tool_start("c1", "read_file", "Reading"),
            tool_done("c1", "read_file", "Read"),
            AgentEvent::from_kind(&EventKind::Assistant {
                text: "Reply".into(),
            }),
        ];
        let t = &build_turns(&base, false, false)[0];
        assert!(!t.default_process_open());

        let mut failed = base.clone();
        failed.push(AgentEvent::from_kind(&EventKind::Error {
            text: "boom".into(),
        }));
        let tf = &build_turns(&failed, false, false)[0];
        assert!(tf.failed && tf.default_process_open());
        assert!(tf.blocks.iter().any(|b| matches!(
            b,
            Block::Notice {
                tone: NoticeTone::Danger,
                ..
            }
        )));

        let mut stopped = base;
        stopped.push(AgentEvent::from_kind(&EventKind::Cancelled));
        assert!(build_turns(&stopped, false, false)[0].default_process_open());
    }
}
