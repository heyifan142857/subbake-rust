//! Terminal frontends. Terminal ownership stays outside the agent engine.
mod file_ref;
mod input_editor;
pub mod tui;
mod tui_state;
#[cfg(test)]
use subbake_agent::ConfigFieldView;
use subbake_agent::{
    ConfigChange, ConfigEditorSnapshot, ConfigFieldId, ConfigFieldKind, ConfigSection, engine,
    error, event, session, tool_presentation,
};
pub use tui::{
    ConfigApplyAfter, Msg, MsgStyle, MsgView, StartupInfo, SubBakeTui, ToolActivity,
    ToolActivityStatus, ToolGroup, TranscriptItem, TuiAction, TuiInteraction, TuiObserver,
};
pub mod monitor;
pub mod studio;
