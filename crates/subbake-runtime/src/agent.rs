use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use subbake_agent::event::EventKind;
use subbake_agent::session::AgentEvent;
use subbake_agent::tool_presentation::{
    cancelled_activity, completed_activity, failed_activity, running_activity,
};
use subbake_agent::{
    AgentEngine, AgentError, AgentResult, AgentRuntimePolicy, ApprovalKind, CancellationToken,
    CommandDecision, EngineObserver, PlanDecision, SessionChoice, engine::ApprovalReview,
};
use subbake_app::configuration::ConfigFile;
use subbake_core::AgentToolOutcome;

struct Observer(async_channel::Sender<String>);
impl EngineObserver for Observer {
    fn on_tool_call(&mut self, _: &str, name: &str, _: &serde_json::Value) {
        let _ = self.0.try_send(format!("Using {name}…"));
    }
    fn on_commentary(&mut self, text: &str) {
        let _ = self.0.try_send(text.to_owned());
    }
}
pub enum Action {
    New,
    History,
    Resume(String),
    Send(String),
    Decide(bool),
    Undo,
}
pub struct Turn {
    pub timing: Option<String>,
    pub queue: Option<String>,
    pub root: PathBuf,
    pub config: PathBuf,
    pub file: ConfigFile,
    pub profile: Option<String>,
    pub action: Action,
    pub review: Option<ApprovalReview>,
    pub cancel: CancellationToken,
}
impl Turn {
    pub fn execute(self, e: &mut AgentEngine) -> AgentResult<Vec<SessionChoice>> {
        e.begin_operation(self.cancel.guard());
        match &self.action {
            Action::History => return e.session_choices(30),
            Action::Resume(id) => e.resume_session(Some(id))?,
            Action::New => e.start_session()?,
            _ => {}
        }
        e.set_config_path(self.config.is_file().then_some(self.config.as_path()))?;
        if !e.is_plan_mode() {
            e.set_plan_mode(true)?;
        }
        if matches!(self.action, Action::New | Action::Resume(_)) {
            return Ok(vec![]);
        }
        if matches!(self.action, Action::Undo) {
            e.undo_last()?;
            e.save()?;
            return Ok(vec![]);
        }
        let settings = self
            .file
            .resolve(self.profile.as_deref(), Default::default())
            .map_err(|_| AgentError::invalid_input("Invalid agent profile"))?
            .0;
        e.set_runtime_policy(AgentRuntimePolicy::new(settings.agent.max_steps, false)?);
        let mut backend = subbake_agent::build_decision_backend(&settings)?;
        match self.action {
            Action::Send(text) => {
                if e.pending_approval_prompt().is_some() {
                    return Err(AgentError::invalid_state("Resolve pending approval first"));
                }
                e.run_line(&text, backend.as_mut())?;
            }
            Action::Decide(approve) => {
                let Some(prompt) = e.pending_approval_prompt() else {
                    return Err(AgentError::invalid_state("No pending approval"));
                };
                if approve && e.approval_review()? != self.review {
                    return Err(AgentError::invalid_state(
                        "Files changed. Review the updated approval before continuing.",
                    ));
                }
                if prompt.kind == ApprovalKind::Plan {
                    e.handle_plan_decision(if approve {
                        PlanDecision::Approve
                    } else {
                        PlanDecision::Reject
                    })?;
                } else {
                    e.handle_command_decision(
                        if approve {
                            CommandDecision::Approve
                        } else {
                            CommandDecision::Reject
                        },
                        backend.as_mut(),
                    )?;
                }
            }
            _ => {}
        }
        e.save()?;
        Ok(vec![])
    }
}

pub type TurnResult = AgentResult<(
    AgentEngine,
    AgentResult<Vec<SessionChoice>>,
    AgentResult<Option<ApprovalReview>>,
    Vec<(String, String)>,
)>;
impl Turn {
    pub fn run(self, old: Option<AgentEngine>, tx: async_channel::Sender<String>) -> TurnResult {
        let turn = self;
        let mut e = open_engine(&turn.root, &turn.action, old)?;
        e = e.with_observer(Box::new(Observer(tx.clone())));
        e.set_timing(turn.timing.clone());
        e.set_queue_snapshot(turn.queue.clone());
        let result = turn.execute(&mut e);
        if result.is_err() {
            e.set_timing(None);
            e.set_queue_snapshot(None)
        }
        tx.close();
        let review = e.approval_review();
        let history = e
            .session_events()
            .into_iter()
            .filter(|m| {
                matches!(
                    m.kind.as_str(),
                    "user" | "assistant" | "commentary" | "ask_user"
                )
            })
            .map(|m| (m.kind, m.text))
            .collect::<Vec<_>>();
        Ok::<_, AgentError>((e, result, review, history))
    }

    pub fn run_live(
        self,
        old: Option<AgentEngine>,
        tx: async_channel::Sender<LiveUpdate>,
    ) -> AgentResult<LiveTurnResult> {
        let turn = self;
        let mut e = open_engine(&turn.root, &turn.action, old)?;
        e = e.with_observer(Box::new(LiveObserver {
            tx: tx.clone(),
            started: HashMap::new(),
        }));
        e.set_timing(turn.timing.clone());
        e.set_queue_snapshot(turn.queue.clone());
        let result = turn.execute(&mut e);
        if result.is_err() {
            e.set_timing(None);
            e.set_queue_snapshot(None);
        }
        tx.close();
        let review = e.approval_review();
        let events = e.session_events();
        Ok(LiveTurnResult {
            engine: e,
            result,
            review,
            events,
        })
    }
}

fn open_engine(root: &Path, action: &Action, old: Option<AgentEngine>) -> AgentResult<AgentEngine> {
    match old {
        Some(e) => Ok(e),
        None => {
            let mut e = AgentEngine::new(root.to_path_buf())?;
            if !matches!(action, Action::New | Action::Resume(_)) {
                e.start_session()?;
            }
            Ok(e)
        }
    }
}

#[derive(Debug, Clone)]
pub enum LiveUpdate {
    Event(AgentEvent),
    Status(String),
}

pub struct LiveTurnResult {
    pub engine: AgentEngine,
    pub result: AgentResult<Vec<SessionChoice>>,
    pub review: AgentResult<Option<ApprovalReview>>,
    pub events: Vec<AgentEvent>,
}

struct LiveObserver {
    tx: async_channel::Sender<LiveUpdate>,
    started: HashMap<String, (Instant, serde_json::Value)>,
}

impl LiveObserver {
    fn event(&self, kind: EventKind) {
        let _ = self
            .tx
            .try_send(LiveUpdate::Event(AgentEvent::from_kind(&kind)));
    }

    fn status(&self, text: String) {
        let _ = self.tx.try_send(LiveUpdate::Status(text));
    }

    fn elapsed(&mut self, call_id: &str) -> (std::time::Duration, serde_json::Value) {
        self.started
            .remove(call_id)
            .map(|(t, args)| (t.elapsed(), args))
            .unwrap_or_default()
    }
}

impl EngineObserver for LiveObserver {
    fn on_thinking(&mut self, text: &str) {
        self.status(text.to_owned());
    }

    fn on_commentary(&mut self, text: &str) {
        self.event(EventKind::Commentary {
            text: text.to_owned(),
        });
    }

    fn on_tool_call(&mut self, call_id: &str, name: &str, arguments: &serde_json::Value) {
        self.started
            .insert(call_id.to_owned(), (Instant::now(), arguments.clone()));
        let activity = running_activity(name, arguments);
        self.event(EventKind::ToolStarted {
            call_id: call_id.to_owned(),
            tool_name: name.to_owned(),
            headline: activity.headline,
            detail: activity.detail,
        });
    }

    fn on_tool_success(
        &mut self,
        call_id: &str,
        name: &str,
        arguments: &serde_json::Value,
        outcome: &AgentToolOutcome,
    ) {
        let (elapsed, _) = self.elapsed(call_id);
        let activity = completed_activity(name, arguments, outcome, elapsed);
        self.event(EventKind::ToolCompleted {
            call_id: call_id.to_owned(),
            tool_name: name.to_owned(),
            headline: activity.headline,
            detail: activity.detail,
            duration_ms: elapsed.as_millis().min(u64::MAX as u128) as u64,
        });
    }

    fn on_tool_failure(
        &mut self,
        call_id: &str,
        name: &str,
        arguments: &serde_json::Value,
        error: &str,
    ) {
        let (elapsed, _) = self.elapsed(call_id);
        let activity = failed_activity(name, arguments, error);
        self.event(EventKind::ToolFailed {
            call_id: call_id.to_owned(),
            tool_name: name.to_owned(),
            headline: activity.headline,
            detail: activity.detail,
            category: "tool_error".to_owned(),
            error: error.to_owned(),
            duration_ms: elapsed.as_millis().min(u64::MAX as u128) as u64,
        });
    }

    fn on_tool_cancelled(&mut self, call_id: &str, name: &str) {
        let (elapsed, arguments) = self.elapsed(call_id);
        let activity = cancelled_activity(name, &arguments, elapsed);
        self.event(EventKind::ToolCancelled {
            call_id: call_id.to_owned(),
            tool_name: name.to_owned(),
            headline: activity.headline,
            detail: activity.detail,
            duration_ms: elapsed.as_millis().min(u64::MAX as u128) as u64,
        });
    }

    fn on_error(&mut self, error: &str) {
        self.status(error.to_owned());
    }

    fn on_response(&mut self, text: &str) {
        self.event(EventKind::Assistant {
            text: text.to_owned(),
        });
    }

    fn on_step_limit(&mut self) {
        self.status("Step limit reached".to_owned());
    }
}

pub fn attach_context(
    text: &mut String,
    root: &std::path::Path,
    series: Option<&subbake_app::workspace::Workspace>,
    doc: Option<&crate::state::Document>,
    attach: bool,
    selected: Option<usize>,
) {
    let mentions = text
        .split_whitespace()
        .filter_map(|w| w.strip_prefix('@'))
        .map(|w| w.trim_end_matches([',', '.', ':']).to_owned())
        .collect::<Vec<_>>();
    if let Some(series) = series {
        for ep in &series.snapshot.episodes {
            if mentions.contains(&ep.id)
                && let Some(src) = &ep.source
            {
                let path = ep.original.as_deref().unwrap_or_else(|| src.path());
                text.push_str(&format!("\nEpisode {}: {}", ep.id, path.display()));
                if let Some(output) = &ep.output {
                    text.push_str(&format!(" (translation: {})", output.display()));
                }
            }
            if mentions.iter().any(|m| m == "Glossary")
                && Some(&ep.id) == series.snapshot.current.as_ref()
            {
                text.push_str(&format!("\nSeason glossary override: .subbake/glossary/season-{}.json. Runtime directory: .subbake/season-{}",ep.season,ep.season));
            }
        }
    }
    if mentions.iter().any(|m| m == "Issues")
        && let Some(doc) = doc
    {
        for issue in doc.input.quality.issues.iter().take(30) {
            text.push_str(&format!("\nIssue #{}: {}", issue.segment_id, issue.message));
        }
    }
    if attach && let Some(doc) = doc {
        let path = &doc.input.document.path;
        text.push_str(&format!(
            "\nAttached file: {}",
            path.strip_prefix(root).unwrap_or(path).display()
        ));
        if let Some(i) = selected
            && let Some(cue) = doc.input.document.segments.get(i)
        {
            text.push_str(&format!(
                "\nSelected cue #{} (content only): {}",
                cue.id, cue.text
            ));
        }
    }
}

use subbake_app::workspace::Workspace;
pub fn snapshot(s: &Workspace) -> String {
    let a = &s.snapshot;
    let mut out = format!(
        "Enabled {} · pending {:?} · running {:?}\n",
        a.queue.enabled, a.queue.pending, a.queue.running
    );
    for e in &a.episodes {
        let state = match &e.state {
            subbake_app::queue::JobState::Failed(_) => "Failed".into(),
            other => format!("{other:?}"),
        };
        out.push_str(&format!(
            "{} {state} source={} revision={}\n",
            e.id,
            e.source.is_some(),
            e.revision
        ));
    }
    out
}
pub fn confirm(e: &mut AgentEngine, s: &mut Workspace) -> Result<(), &'static str> {
    use crate::scheduler::{Scope, enqueue};
    use subbake_agent::engine::QueueSuggestion::*;
    let (previous, action) = e.take_queue_suggestion().ok_or("No pending suggestion")?;
    if previous != snapshot(s) {
        return Err("Queue changed. Request a fresh suggestion.");
    }
    match action {
        Pause => s.snapshot.queue.enabled = false,
        Resume => s.snapshot.queue.enabled = true,
        Retry => enqueue(s, Scope::Retry),
        All => enqueue(s, Scope::All),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_observer_emits_structured_tool_and_reply_events() {
        let (tx, rx) = async_channel::unbounded();
        let mut obs = LiveObserver {
            tx,
            started: HashMap::new(),
        };
        obs.on_thinking("Planning the next batch");
        obs.on_tool_call("c1", "read_file", &serde_json::json!({"path": "a.srt"}));
        obs.on_tool_failure(
            "c1",
            "read_file",
            &serde_json::json!({"path": "a.srt"}),
            "missing",
        );
        obs.on_commentary("Checking file");
        obs.on_response("Done");

        let mut kinds = Vec::new();
        let mut statuses = Vec::new();
        while let Ok(update) = rx.try_recv() {
            match update {
                LiveUpdate::Event(ev) => {
                    if ev.kind.starts_with("tool_") {
                        assert!(ev.data.get("call_id").is_some());
                    }
                    if ev.kind == "tool_completed" || ev.kind == "tool_failed" {
                        assert!(ev.data.get("duration_ms").is_some());
                    }
                    kinds.push(ev.kind);
                }
                LiveUpdate::Status(s) => statuses.push(s),
            }
        }
        assert_eq!(statuses, vec!["Planning the next batch".to_owned()]);
        assert_eq!(
            kinds,
            vec![
                "tool_started".to_owned(),
                "tool_failed".to_owned(),
                "commentary".to_owned(),
                "assistant".to_owned(),
            ]
        );
    }
}
