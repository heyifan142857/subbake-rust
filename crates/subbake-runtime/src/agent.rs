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
        let result = turn.execute(&mut e);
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
