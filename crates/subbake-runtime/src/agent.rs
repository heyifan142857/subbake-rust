use std::path::PathBuf;
use subbake_agent::{
    AgentEngine, AgentError, AgentResult, AgentRuntimePolicy, ApprovalKind, CancellationToken,
    CommandDecision, EngineObserver, PlanDecision, SessionChoice, engine::ApprovalReview,
};
use subbake_app::configuration::ConfigFile;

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
        let mut e = match old {
            Some(e) => e,
            None => {
                let mut e = AgentEngine::new(turn.root.clone())?;
                if !matches!(turn.action, Action::New | Action::Resume(_)) {
                    e.start_session()?;
                }
                e
            }
        };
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
