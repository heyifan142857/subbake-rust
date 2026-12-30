use std::path::Path;

use serde_json::Value as JsonValue;
use subbake_core::{AgentToolOutcome, FileToolOutcome, ToolExecutionStatus};

use crate::engine::AgentEngine;
use crate::error::{AgentError, AgentResult};
use crate::event::{EventKind, FileOpEventData};
use crate::guard::{FileOpAction, FileOpResult, SemanticUndo};
use crate::profile_coordinator::ProfileCoordinator;
use crate::services::AgentServices;
use crate::tool_execution::{
    TranslationToolExecution, execute_adapter_tool_with_services,
    execute_command_tool_with_services, execute_local_tool, execute_session_tool,
    execute_translation_tool_with_commits,
};
use crate::tools::{ToolExecutor, ValidatedToolCall};

pub(crate) struct ToolRunner;

impl ToolRunner {
    pub(crate) fn run(
        engine: &mut AgentEngine,
        name: &str,
        args: &JsonValue,
    ) -> AgentResult<AgentToolOutcome> {
        let services = std::sync::Arc::clone(&engine.services);
        Self::run_with_services(engine, name, args, services.as_ref())
    }

    pub(crate) fn run_with_services(
        engine: &mut AgentEngine,
        name: &str,
        args: &JsonValue,
        services: &dyn AgentServices,
    ) -> AgentResult<AgentToolOutcome> {
        engine.check_cancelled()?;
        if let Some(path) = engine.active_config_path().map(std::path::PathBuf::from) {
            engine.guard.protect_path(&path)?;
        }
        let call =
            ValidatedToolCall::parse(name, args).map_err(|error| AgentError::ToolArguments {
                message: error.to_string(),
            })?;
        if crate::tools::find_tool_handler(name)
            .is_some_and(|handler| !engine.tool_registry.is_available(&handler.spec))
        {
            return Err(AgentError::ToolArguments {
                message: format!("tool `{name}` is unavailable on this platform"),
            });
        }
        let args = call.arguments();
        let executor = call.executor();

        if executor == ToolExecutor::InspectAlignment {
            let s = engine
                .timing_snapshot
                .as_ref()
                .ok_or_else(|| AgentError::invalid_state("No timing review"))?;
            if let Some(action) = args.get("suggest").and_then(JsonValue::as_str) {
                if action != "safe" {
                    return Err(AgentError::invalid_input("Expected safe"));
                }
                engine.timing_pending = true;
                return Ok(crate::tool_execution::observation(
                    name,
                    "Pending user approval. Nothing saved.".into(),
                ));
            }
            return Ok(crate::tool_execution::observation(name, s.clone()));
        }
        if executor == ToolExecutor::Workspace {
            use crate::engine::QueueSuggestion::*;
            let snapshot = engine
                .queue_snapshot
                .as_ref()
                .ok_or_else(|| AgentError::invalid_state("No workspace"))?;
            if let Some(action) = args.get("suggest").and_then(JsonValue::as_str) {
                engine.suggestion = Some(match action {
                    "pause" => Pause,
                    "resume" => Resume,
                    "retry" => Retry,
                    "all" => All,
                    _ => return Err(AgentError::invalid_input("Unknown queue action")),
                });
                return Ok(crate::tool_execution::observation(
                    name,
                    "Suggested only. The user must confirm in Studio.".into(),
                ));
            }
            return Ok(crate::tool_execution::observation(name, snapshot.clone()));
        }
        if executor == ToolExecutor::RunCommand {
            let outcome = execute_command_tool_with_services(
                args,
                &engine.guard,
                &engine.operation_guard,
                services,
            )?;
            let group_id = (outcome.file_operations.len() > 1)
                .then(|| format!("run-command-{}", crate::decision::new_activity_id()));
            for operation in &outcome.file_operations {
                Self::record_file_operation(engine, operation, group_id.clone())?;
            }
            return Ok(outcome.outcome);
        }

        if executor == ToolExecutor::ApplyPatch {
            let patch = args
                .get("patch")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| AgentError::ToolArguments {
                    message: "missing required argument `patch`".to_owned(),
                })?;
            let outcome = crate::patch::apply_patch(patch, &engine.guard)?;
            let group_id = (outcome.file_operations.len() > 1)
                .then(|| format!("apply-patch-{}", crate::decision::new_activity_id()));
            for operation in &outcome.file_operations {
                Self::record_file_operation(engine, operation, group_id.clone())?;
            }
            return Ok(AgentToolOutcome::File(FileToolOutcome {
                status: ToolExecutionStatus::Written,
                action: "apply_patch".to_owned(),
                paths: outcome
                    .file_operations
                    .iter()
                    .map(|operation| operation.path.clone())
                    .collect(),
                destination_paths: outcome
                    .file_operations
                    .iter()
                    .filter_map(|operation| operation.new_path.clone())
                    .collect(),
            }));
        }

        if let Some(outcome) =
            execute_local_tool(executor, args, &engine.guard, &engine.project_root)?
        {
            if let Some(operation) = outcome.file_operation {
                Self::record_file_operation(engine, &operation, None)?;
            }
            return Ok(outcome.outcome);
        }
        let adapter_settings = if matches!(executor, ToolExecutor::TranscribeAudio) {
            Some(
                ProfileCoordinator::new(&engine.project_root, engine.session.as_ref())
                    .active_settings()?,
            )
        } else {
            None
        };
        if let Some(outcome) = execute_adapter_tool_with_services(
            executor,
            args,
            &engine.guard,
            &engine.operation_guard,
            engine.progress.clone(),
            adapter_settings.as_ref(),
            services,
        )? {
            if let Some(operation) = outcome.file_operation {
                Self::record_file_operation(engine, &operation, None)?;
            }
            return Ok(outcome.outcome);
        }
        if matches!(
            executor,
            ToolExecutor::TranslateFile
                | ToolExecutor::TranslateSeries
                | ToolExecutor::EditSubtitle
        ) {
            let settings = ProfileCoordinator::new(&engine.project_root, engine.session.as_ref())
                .active_settings()?;
            let guard = engine.guard.clone();
            let cancellation = engine.operation_guard.clone();
            let progress = engine.progress.clone();
            let batch_group = format!("translate-series-{}", crate::decision::new_activity_id());
            let outcome = execute_translation_tool_with_commits(
                executor,
                args,
                &guard,
                &cancellation,
                progress,
                settings,
                TranslationToolExecution {
                    services,
                    record_file_operation: &mut |operation| {
                        Self::record_file_operation(engine, operation, Some(batch_group.clone()))
                    },
                },
            )?
            .ok_or_else(|| AgentError::InvalidState {
                message: "translation tool executor rejected its tool".to_owned(),
            })?;
            let group_id = outcome
                .group_file_operations
                .then(|| format!("translate-series-{}", crate::decision::new_activity_id()));
            if executor != ToolExecutor::TranslateSeries {
                for operation in &outcome.file_operations {
                    Self::record_file_operation(engine, operation, group_id.clone())?;
                }
            }
            return Ok(outcome.outcome);
        }
        if matches!(
            executor,
            ToolExecutor::RecentTranslations
                | ToolExecutor::ListProfiles
                | ToolExecutor::SwitchProfile
        ) {
            let config = if matches!(executor, ToolExecutor::RecentTranslations) {
                None
            } else {
                ProfileCoordinator::new(&engine.project_root, engine.session.as_ref())
                    .load_config()?
            };
            let events = engine
                .session
                .as_ref()
                .map(|session| session.events.as_slice())
                .unwrap_or(&[]);
            let active_profile = engine
                .session
                .as_ref()
                .and_then(|session| session.profile.as_deref());
            let outcome = execute_session_tool(executor, args, events, config, active_profile)?
                .ok_or_else(|| AgentError::InvalidState {
                    message: "session tool executor rejected its tool".to_owned(),
                })?;
            if let Some(profile_switch) = outcome.profile_switch {
                engine.check_cancelled()?;
                let candidate_backend =
                    services.build_decision_backend(&profile_switch.settings)?;
                let policy = crate::AgentRuntimePolicy::new(
                    profile_switch.settings.agent.max_steps,
                    profile_switch.settings.agent.auto_approve_commands,
                )?;
                let mut candidate = engine
                    .session
                    .clone()
                    .ok_or_else(|| AgentError::invalid_state("no active session"))?;
                candidate.profile = Some(profile_switch.name.clone());
                candidate.config_path =
                    Some(profile_switch.config_path.to_string_lossy().into_owned());
                candidate
                    .events
                    .push(crate::session::AgentEvent::from_kind(&EventKind::Profile {
                        name: profile_switch.name,
                    }));
                candidate.updated_at = crate::session::iso_now();
                engine.check_cancelled()?;
                engine.session_store.save(&candidate)?;
                engine.session = Some(candidate);
                engine.profile_backend = Some(candidate_backend);
                engine.profile_backend_changed = true;
                engine.pending_native_continuation = None;
                engine.set_runtime_policy(policy);
            }
            return Ok(outcome.outcome);
        }
        Err(AgentError::InvalidState {
            message: "tool was not handled by its registered executor".to_owned(),
        })
    }

    fn record_file_operation(
        engine: &mut AgentEngine,
        result: &FileOpResult,
        group_id: Option<String>,
    ) -> AgentResult<()> {
        engine.record_if_active(EventKind::FileOperation(FileOpEventData {
            action: action_label(result.action).to_owned(),
            path: event_path(&engine.project_root, &result.path),
            new_path: result
                .new_path
                .as_ref()
                .map(|path| event_path(&engine.project_root, path)),
            backup_path: result
                .backup_path
                .as_ref()
                .map(|path| event_path(&engine.project_root, path)),
            semantic_undo: result.semantic_undo.clone().map(|semantic| match semantic {
                SemanticUndo::RestoreRenamed {
                    destination_backup_path,
                } => SemanticUndo::RestoreRenamed {
                    destination_backup_path: destination_backup_path
                        .map(|path| event_path(&engine.project_root, &path).into()),
                },
                SemanticUndo::RestoreEmbeddedSubtitle {
                    title,
                    subtitle_backup_path,
                    subtitle_format,
                } => SemanticUndo::RestoreEmbeddedSubtitle {
                    title,
                    subtitle_backup_path: event_path(&engine.project_root, &subtitle_backup_path)
                        .into(),
                    subtitle_format,
                },
                other => other,
            }),
            group_id,
            post_state: engine.guard.file_state(&result.path)?,
            new_path_post_state: result
                .new_path
                .as_deref()
                .map(|path| engine.guard.file_state(path))
                .transpose()?,
            undone: false,
        }))
    }
}

fn action_label(action: FileOpAction) -> &'static str {
    match action {
        FileOpAction::Create => "created",
        FileOpAction::Append => "appended",
        FileOpAction::Modified => "modified",
        FileOpAction::Renamed => "renamed",
        FileOpAction::Deleted => "deleted",
    }
}

fn event_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

#[test]
fn workspace_suggestions_require_a_host_and_do_not_execute() {
    let dir = tempfile::tempdir().expect("workspace");
    let mut e = AgentEngine::new(dir.path().into()).expect("engine");
    let args = serde_json::json!({"suggest":"all"});
    assert!(e.run_tool("workspace_queue", &args).is_err());
    e.set_queue_snapshot(Some("paused".into()));
    e.run_tool("workspace_queue", &args).expect("proposal");
    assert_eq!(
        e.take_queue_suggestion(),
        Some(("paused".into(), crate::engine::QueueSuggestion::All))
    );
    assert!(e.take_queue_suggestion().is_none());
}

#[test]
fn timing_proposal_is_host_scoped_and_single_use() {
    let dir = tempfile::tempdir().expect("root");
    let mut e = AgentEngine::new(dir.path().into()).expect("engine");
    let args = serde_json::json!({"suggest":"safe"});
    assert!(e.run_tool("inspect_alignment", &args).is_err());
    e.set_timing(Some("draft".into()));
    assert!(
        e.run_tool("inspect_alignment", &serde_json::json!({"suggest":"write"}))
            .is_err()
    );
    e.run_tool("inspect_alignment", &args).expect("proposal");
    assert_eq!(e.take_timing().as_deref(), Some("draft"));
    assert_eq!(e.take_timing(), None);
}
