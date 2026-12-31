use std::io;
use std::sync::mpsc;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use subbake_core::{CancellationToken, TaskState};

use super::worker::WorkerRequest;
use super::{
    ConfigApplyAfter, EmptyModeChoice, InputMode, MsgStyle, SessionPicker, SubBakeTui, TuiAction,
    VerticalNavigation, empty_mode_choice, is_insert_newline_key, is_profile_name_character,
    previous_suggestion, slash_suggestions, vertical_navigation,
};
use crate::ConfigFieldKind;
use crate::tui_state::{ConfigConfirm, ConfigFocus, TuiPicker};

pub(super) fn handle_event(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
) -> io::Result<()> {
    let Some(event) = read_event()? else {
        return Ok(());
    };
    dispatch_event(app, request_tx, event)
}

fn read_event() -> io::Result<Option<Event>> {
    event::poll(super::EVENT_POLL_INTERVAL)?
        .then(event::read)
        .transpose()
}

fn dispatch_event(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    event: Event,
) -> io::Result<()> {
    if event_invalidates_layout(&event) {
        app.invalidate_layout();
        return Ok(());
    }
    match event {
        Event::Key(key) if key.kind == KeyEventKind::Press => {
            if app.interaction_state.is_processing() {
                return handle_processing_key(app, key);
            }
            if app.config_editor.is_some() {
                return handle_config_event(app, request_tx, key.code, key.modifiers);
            }
            match key.code {
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    app.running = false;
                }
                KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    app.running = false;
                }
                KeyCode::Char('q') if app.input.is_empty() => {
                    app.running = false;
                }
                KeyCode::Esc => handle_escape(app, request_tx)?,
                _ if is_insert_newline_key(key)
                    && !matches!(
                        app.interaction_state.input_mode(),
                        InputMode::CreatingProfile | InputMode::AwaitingApproval
                    ) =>
                {
                    app.input.insert_newline();
                    if !matches!(
                        app.interaction_state.input_mode(),
                        InputMode::RevisingApproval
                    ) {
                        app.interaction_state.set_input_mode(InputMode::Editing);
                    }
                    app.suggestion_index = 0;
                }
                KeyCode::Enter => handle_enter(app, request_tx)?,
                KeyCode::Char(character) => {
                    if matches!(
                        app.interaction_state.input_mode(),
                        InputMode::AwaitingApproval
                    ) {
                        return Ok(());
                    }
                    if matches!(
                        app.interaction_state.input_mode(),
                        InputMode::CreatingProfile
                    ) && !is_profile_name_character(character)
                    {
                        return Ok(());
                    }
                    if !matches!(
                        app.interaction_state.input_mode(),
                        InputMode::CreatingProfile | InputMode::RevisingApproval
                    ) {
                        app.interaction_state.set_input_mode(InputMode::Editing);
                    }
                    app.input.insert_char(character);
                    app.suggestion_index = 0;
                }
                KeyCode::Backspace => {
                    if matches!(
                        app.interaction_state.input_mode(),
                        InputMode::AwaitingApproval
                    ) {
                        return Ok(());
                    }
                    if !matches!(
                        app.interaction_state.input_mode(),
                        InputMode::CreatingProfile | InputMode::RevisingApproval
                    ) {
                        app.interaction_state.set_input_mode(InputMode::Editing);
                    }
                    app.input.backspace();
                    app.suggestion_index = 0;
                }
                KeyCode::Up => navigate_vertical(app, true)?,
                KeyCode::Down => navigate_vertical(app, false)?,
                KeyCode::Left | KeyCode::Right => navigate_horizontal(app, key.code),
                KeyCode::BackTab => toggle_plan(app, request_tx)?,
                KeyCode::Tab => complete_input(app),
                _ => {}
            }
        }
        Event::Paste(text) => handle_paste(app, text),
        _ => {}
    }
    Ok(())
}

fn handle_paste(app: &mut SubBakeTui, text: String) {
    if app.config_editor.is_some() {
        return;
    }
    let mode = app.interaction_state.input_mode();
    if matches!(
        mode,
        InputMode::AwaitingApproval
            | InputMode::ChoosingProfile(_)
            | InputMode::ChoosingConfigProfile(_)
            | InputMode::ChoosingSession(_)
            | InputMode::CreatingConfigProfile
            | InputMode::ConfigEditor
    ) {
        return;
    }
    let insert = if matches!(mode, InputMode::CreatingProfile) {
        text
    } else {
        crate::file_ref::normalize_dropped_paste(&text, &app.workspace_root()).unwrap_or(text)
    };
    app.input.paste(&insert);
    app.suggestion_index = 0;
    if !app.interaction_state.is_processing()
        && !matches!(
            mode,
            InputMode::RevisingApproval | InputMode::CreatingProfile
        )
    {
        app.interaction_state.set_input_mode(InputMode::Editing);
    }
}

fn event_invalidates_layout(event: &Event) -> bool {
    matches!(event, Event::Resize(_, _))
}

fn handle_config_event(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    code: KeyCode,
    modifiers: KeyModifiers,
) -> io::Result<()> {
    if modifiers.contains(KeyModifiers::CONTROL) && matches!(code, KeyCode::Char('c' | 'd')) {
        app.running = false;
        return Ok(());
    }
    match app.interaction_state.input_mode() {
        InputMode::ChoosingConfigProfile(_) => match code {
            KeyCode::Esc => {
                app.interaction_state
                    .set_input_mode(InputMode::ConfigEditor);
                app.suggestion_index = 0;
                Ok(())
            }
            KeyCode::Up => navigate_vertical(app, true),
            KeyCode::Down => navigate_vertical(app, false),
            KeyCode::Enter => handle_enter(app, request_tx),
            _ => Ok(()),
        },
        InputMode::CreatingConfigProfile => match code {
            KeyCode::Esc => {
                app.input.clear();
                app.interaction_state
                    .set_input_mode(InputMode::ConfigEditor);
                Ok(())
            }
            KeyCode::Enter => {
                let name = app.input.take().trim().to_owned();
                if name.is_empty() {
                    return Ok(());
                }
                submit_action(app, request_tx, TuiAction::CreateConfigProfile(name))
            }
            KeyCode::Char(character) if is_profile_name_character(character) => {
                app.input.insert_char(character);
                Ok(())
            }
            KeyCode::Backspace => {
                app.input.backspace();
                Ok(())
            }
            _ => Ok(()),
        },
        InputMode::ConfigEditor => handle_config_editor_key(app, request_tx, code, modifiers),
        _ => Ok(()),
    }
}

fn handle_config_editor_key(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    code: KeyCode,
    modifiers: KeyModifiers,
) -> io::Result<()> {
    let editing = app
        .config_editor
        .as_ref()
        .is_some_and(|editor| editor.editing_field.is_some());
    if editing {
        return handle_config_field_input(app, code);
    }
    let confirming = app
        .config_editor
        .as_ref()
        .is_some_and(|editor| editor.confirm.is_some());
    if confirming {
        return handle_config_confirmation(app, request_tx, code);
    }
    if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('s') {
        return submit_config_apply(app, request_tx, ConfigApplyAfter::Stay);
    }
    match code {
        KeyCode::Tab | KeyCode::BackTab => {
            if let Some(editor) = app.config_editor.as_mut() {
                editor.focus = match editor.focus {
                    ConfigFocus::Sections => ConfigFocus::Fields,
                    ConfigFocus::Fields => ConfigFocus::Sections,
                };
            }
        }
        KeyCode::Up | KeyCode::Down => {
            if let Some(editor) = app.config_editor.as_mut() {
                let up = code == KeyCode::Up;
                match editor.focus {
                    ConfigFocus::Sections => {
                        let count = crate::ConfigSection::ALL.len();
                        editor.section_index = if up {
                            previous_suggestion(editor.section_index, count)
                        } else {
                            (editor.section_index + 1) % count
                        };
                        editor.field_index = 0;
                    }
                    ConfigFocus::Fields => {
                        let count = editor.field_ids().len();
                        if count > 0 {
                            editor.field_index = if up {
                                previous_suggestion(editor.field_index, count)
                            } else {
                                (editor.field_index + 1) % count
                            };
                        }
                    }
                }
            }
        }
        KeyCode::Left => {
            if let Some(editor) = app.config_editor.as_mut() {
                if editor.focus == ConfigFocus::Fields
                    && editor.selected_field().is_some_and(|id| {
                        matches!(
                            id.kind(),
                            ConfigFieldKind::Boolean | ConfigFieldKind::Choice(_)
                        )
                    })
                {
                    editor.cycle_selected(true);
                } else {
                    editor.focus = ConfigFocus::Sections;
                }
            }
        }
        KeyCode::Right => {
            if let Some(editor) = app.config_editor.as_mut() {
                if editor.focus == ConfigFocus::Fields
                    && editor.selected_field().is_some_and(|id| {
                        matches!(
                            id.kind(),
                            ConfigFieldKind::Boolean | ConfigFieldKind::Choice(_)
                        )
                    })
                {
                    editor.cycle_selected(false);
                } else {
                    editor.focus = ConfigFocus::Fields;
                }
            }
        }
        KeyCode::Char(' ') => {
            if let Some(editor) = app.config_editor.as_mut()
                && editor.focus == ConfigFocus::Fields
            {
                editor.cycle_selected(false);
            }
        }
        KeyCode::Delete => {
            if let Some(editor) = app.config_editor.as_mut()
                && let Some(id) = editor.selected_field()
                && id != crate::ConfigFieldId::ActiveProfile
            {
                editor.set_value(id, None);
            }
        }
        KeyCode::Enter => open_selected_config_field(app)?,
        KeyCode::Esc | KeyCode::Char('q') => {
            if let Some(editor) = app.config_editor.as_mut() {
                if editor.is_dirty() {
                    editor.confirm = Some(ConfigConfirm::Close);
                    editor.field_index = 0;
                } else {
                    app.config_editor = None;
                    app.interaction_state.set_input_mode(InputMode::Editing);
                    app.close_fullscreen_overlay()?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn open_selected_config_field(app: &mut SubBakeTui) -> io::Result<()> {
    let Some(editor) = app.config_editor.as_mut() else {
        return Ok(());
    };
    if editor.focus == ConfigFocus::Sections {
        editor.focus = ConfigFocus::Fields;
        return Ok(());
    }
    let Some(id) = editor.selected_field() else {
        return Ok(());
    };
    match id.kind() {
        ConfigFieldKind::Profile => {
            app.interaction_state
                .set_input_mode(InputMode::ChoosingConfigProfile(TuiPicker {
                    options: editor.snapshot.profiles.clone(),
                }));
            app.suggestion_index = 0;
        }
        ConfigFieldKind::Boolean | ConfigFieldKind::Choice(_) => editor.cycle_selected(false),
        _ => {
            let value = if matches!(id.kind(), ConfigFieldKind::Secret) {
                String::new()
            } else {
                editor.value(id)
            };
            editor.editing_field = Some(id);
            app.input.set_text(value);
        }
    }
    Ok(())
}

fn handle_config_field_input(app: &mut SubBakeTui, code: KeyCode) -> io::Result<()> {
    match code {
        KeyCode::Esc => {
            app.input.clear();
            if let Some(editor) = app.config_editor.as_mut() {
                editor.editing_field = None;
            }
        }
        KeyCode::Enter => {
            let value = app.input.take();
            if let Some(editor) = app.config_editor.as_mut()
                && let Some(id) = editor.editing_field.take()
                && !(matches!(id.kind(), ConfigFieldKind::Secret) && value.is_empty())
            {
                editor.set_value(id, (!value.is_empty()).then_some(value));
            }
        }
        KeyCode::Char(character) => app.input.insert_char(character),
        KeyCode::Backspace => app.input.backspace(),
        KeyCode::Left => app.input.move_left(),
        KeyCode::Right => app.input.move_right(),
        _ => {}
    }
    Ok(())
}

fn handle_config_confirmation(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    code: KeyCode,
) -> io::Result<()> {
    match code {
        KeyCode::Up => {
            if let Some(editor) = app.config_editor.as_mut() {
                editor.field_index = previous_suggestion(editor.field_index.min(2), 3);
            }
        }
        KeyCode::Down => {
            if let Some(editor) = app.config_editor.as_mut() {
                editor.field_index = (editor.field_index.min(2) + 1) % 3;
            }
        }
        KeyCode::Esc => {
            if let Some(editor) = app.config_editor.as_mut() {
                editor.confirm = None;
                editor.field_index = 0;
            }
        }
        KeyCode::Enter => {
            let Some(editor) = app.config_editor.as_ref() else {
                return Ok(());
            };
            let choice = editor.field_index.min(2);
            let confirm = editor.confirm.clone();
            match (choice, confirm) {
                (0, Some(ConfigConfirm::Close)) => {
                    return submit_config_apply(app, request_tx, ConfigApplyAfter::Close);
                }
                (0, Some(ConfigConfirm::SwitchProfile(name))) => {
                    return submit_config_apply(
                        app,
                        request_tx,
                        ConfigApplyAfter::SwitchProfile(name),
                    );
                }
                (1, Some(ConfigConfirm::Close)) => {
                    app.config_editor = None;
                    app.interaction_state.set_input_mode(InputMode::Editing);
                    app.close_fullscreen_overlay()?;
                }
                (1, Some(ConfigConfirm::SwitchProfile(name))) => {
                    if let Some(editor) = app.config_editor.as_mut() {
                        editor.changes.clear();
                        editor.confirm = None;
                    }
                    return submit_action(app, request_tx, TuiAction::SelectConfigProfile(name));
                }
                _ => {
                    if let Some(editor) = app.config_editor.as_mut() {
                        editor.confirm = None;
                        editor.field_index = 0;
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn submit_config_apply(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    after: ConfigApplyAfter,
) -> io::Result<()> {
    let changes = app
        .config_editor
        .as_ref()
        .map(|editor| editor.changes.clone())
        .unwrap_or_default();
    if changes.is_empty() {
        if after == ConfigApplyAfter::Close {
            app.config_editor = None;
            app.interaction_state.set_input_mode(InputMode::Editing);
            return app.close_fullscreen_overlay();
        }
        return Ok(());
    }
    submit_action(app, request_tx, TuiAction::ApplyConfig { changes, after })
}

fn handle_escape(app: &mut SubBakeTui, request_tx: &mpsc::Sender<WorkerRequest>) -> io::Result<()> {
    if app.interaction_state.is_processing() {
        request_active_cancellation(app);
        return Ok(());
    }
    if matches!(
        app.interaction_state.input_mode(),
        InputMode::AwaitingApproval | InputMode::RevisingApproval
    ) {
        return submit_action(app, request_tx, TuiAction::RejectApproval);
    }
    let cancel_exits = matches!(
        app.interaction_state.input_mode(),
        InputMode::ChoosingSession(SessionPicker {
            cancel_exits: true,
            ..
        })
    );
    let closes_overlay = matches!(
        app.interaction_state.input_mode(),
        InputMode::ChoosingSession(_) | InputMode::ChoosingProfile(_) | InputMode::CreatingProfile
    );
    app.input.clear();
    app.interaction_state.set_input_mode(InputMode::Editing);
    app.suggestion_index = 0;
    if closes_overlay {
        app.close_fullscreen_overlay()?;
    }
    if cancel_exits {
        app.running = false;
    }
    Ok(())
}

fn handle_processing_key(app: &mut SubBakeTui, key: crossterm::event::KeyEvent) -> io::Result<()> {
    match processing_key_action(key) {
        ProcessingKeyAction::Exit => {
            request_active_cancellation(app);
            app.running = false;
        }
        ProcessingKeyAction::Escape => submit_processing_input(app, ProcessingSubmit::Steer),
        ProcessingKeyAction::Submit => submit_processing_input(app, ProcessingSubmit::Queue),
        ProcessingKeyAction::InsertNewline => app.input.insert_newline(),
        ProcessingKeyAction::Insert(character) => app.input.insert_char(character),
        ProcessingKeyAction::Backspace => app.input.backspace(),
        ProcessingKeyAction::MoveLeft => app.input.move_left(),
        ProcessingKeyAction::MoveRight => app.input.move_right(),
        ProcessingKeyAction::MoveUp | ProcessingKeyAction::MoveDown => {
            let width = app
                .active_layout
                .and_then(|layout| layout.composer)
                .map_or(1, |layout| layout.input_content_width);
            if matches!(processing_key_action(key), ProcessingKeyAction::MoveUp) {
                app.input.move_up(width);
            } else {
                app.input.move_down(width);
            }
        }
        ProcessingKeyAction::Complete => complete_input(app),
        ProcessingKeyAction::Ignore => {}
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcessingKeyAction {
    Escape,
    Exit,
    Submit,
    InsertNewline,
    Insert(char),
    Backspace,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    Complete,
    Ignore,
}

fn processing_key_action(key: crossterm::event::KeyEvent) -> ProcessingKeyAction {
    let code = key.code;
    let modifiers = key.modifiers;
    if modifiers.contains(KeyModifiers::CONTROL) && matches!(code, KeyCode::Char('c' | 'd')) {
        ProcessingKeyAction::Exit
    } else if code == KeyCode::Esc {
        ProcessingKeyAction::Escape
    } else if is_insert_newline_key(key) {
        ProcessingKeyAction::InsertNewline
    } else {
        match code {
            KeyCode::Enter => ProcessingKeyAction::Submit,
            KeyCode::Char(character) => ProcessingKeyAction::Insert(character),
            KeyCode::Backspace => ProcessingKeyAction::Backspace,
            KeyCode::Left => ProcessingKeyAction::MoveLeft,
            KeyCode::Right => ProcessingKeyAction::MoveRight,
            KeyCode::Up => ProcessingKeyAction::MoveUp,
            KeyCode::Down => ProcessingKeyAction::MoveDown,
            KeyCode::Tab => ProcessingKeyAction::Complete,
            _ => ProcessingKeyAction::Ignore,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcessingSubmit {
    Queue,
    Steer,
}

fn submit_processing_input(app: &mut SubBakeTui, disposition: ProcessingSubmit) {
    let text = app.input.take().trim().to_owned();
    if text.is_empty() {
        if disposition == ProcessingSubmit::Steer {
            request_active_cancellation(app);
        }
        return;
    }
    if matches!(text.as_str(), "/exit" | "/quit") {
        request_active_cancellation(app);
        app.running = false;
        return;
    }
    let text = if text.starts_with('/') {
        text
    } else {
        crate::file_ref::resolve_file_mentions(&text, &app.workspace_root())
    };
    if app
        .input_history
        .last()
        .is_none_or(|previous| previous != &text)
    {
        app.input_history.push(text.clone());
    }
    if let Ok(mut view) = app.msg_view.lock() {
        view.push(MsgStyle::User, text.clone());
    }
    match disposition {
        ProcessingSubmit::Queue => {
            app.pending_inputs.push_back(text);
            if let Ok(mut view) = app.msg_view.lock() {
                view.push(MsgStyle::System, "Queued for the next turn.".to_owned());
            }
        }
        ProcessingSubmit::Steer => {
            if app
                .turn_steering
                .as_ref()
                .is_some_and(|steering| steering.submit(text.clone()))
            {
                if let Ok(mut view) = app.msg_view.lock() {
                    view.push(MsgStyle::System, "Sent to the active turn.".to_owned());
                }
            } else {
                app.pending_inputs.push_front(text);
                if let Ok(mut view) = app.msg_view.lock() {
                    view.push(
                        MsgStyle::System,
                        "Active-turn input is unavailable; queued for the next turn.".to_owned(),
                    );
                }
            }
        }
    }
    app.suggestion_index = 0;
}

pub(super) fn submit_next_queued(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
) -> io::Result<()> {
    if app.interaction_state.is_processing()
        || !matches!(app.interaction_state.input_mode(), InputMode::Editing)
        || app.config_editor.is_some()
        || app.approval_prompt.is_some()
    {
        return Ok(());
    }
    let Some(text) = app.pending_inputs.pop_front() else {
        return Ok(());
    };
    if let Ok(mut progress) = app.progress.lock() {
        *progress = None;
    }
    app.interaction_state.begin_processing(None);
    send(app, request_tx, TuiAction::SubmitText(text))
}

fn request_active_cancellation(app: &mut SubBakeTui) {
    if !app.interaction_state.request_cancellation() {
        return;
    }
    if let Ok(mut progress) = app.progress.lock()
        && let Some((event, _)) = progress.as_mut()
    {
        event.state = TaskState::Cancelling;
        event.stage = "CANCELLING".to_owned();
    }
    if let Some(token) = &app.cancellation {
        token.cancel();
    }
    if let Ok(mut view) = app.msg_view.lock() {
        view.push(MsgStyle::System, "Cancellation requested…".to_owned());
    }
}

fn handle_enter(app: &mut SubBakeTui, request_tx: &mpsc::Sender<WorkerRequest>) -> io::Result<()> {
    if app.interaction_state.is_processing() {
        return Ok(());
    }
    if matches!(
        app.interaction_state.input_mode(),
        InputMode::Editing | InputMode::RevisingApproval
    ) && let Some((range, query)) =
        crate::file_ref::active_mention(app.input.text(), app.input.cursor())
    {
        let matches = app.mention_items(&query, 8);
        let raw_token = &app.input.text()[range.clone()];
        let exact_only = matches.len() == 1 && matches[0].0 == raw_token;
        if !matches.is_empty() && !exact_only {
            let token = matches[app.suggestion_index.min(matches.len() - 1)]
                .0
                .clone();
            let (updated, cursor) =
                crate::file_ref::replace_mention_token(app.input.text(), range, &token);
            app.input.set_text_and_cursor(updated, cursor);
            app.suggestion_index = 0;
            return Ok(());
        }
        return submit_current_input(app, request_tx);
    }
    let suggestions = app.suggestions();
    let selected_action = if app.input.is_empty() {
        match empty_mode_choice(app.interaction_state.input_mode(), app.suggestion_index) {
            Some(EmptyModeChoice::Submit(action)) => Some(action),
            Some(EmptyModeChoice::ReviseApproval) => {
                app.interaction_state
                    .set_input_mode(InputMode::RevisingApproval);
                app.input.clear();
                app.suggestion_index = 0;
                return Ok(());
            }
            Some(EmptyModeChoice::CreateProfile) => {
                let config_profile = matches!(
                    app.interaction_state.input_mode(),
                    InputMode::ChoosingConfigProfile(_)
                );
                app.interaction_state.set_input_mode(if config_profile {
                    InputMode::CreatingConfigProfile
                } else {
                    InputMode::CreatingProfile
                });
                app.suggestion_index = 0;
                if let Ok(mut view) = app.msg_view.lock() {
                    view.push(
                        MsgStyle::System,
                        "Enter a new profile name (letters, numbers, - and _).".to_owned(),
                    );
                }
                return Ok(());
            }
            None if !suggestions.is_empty() => {
                let index = app.suggestion_index.min(suggestions.len() - 1);
                app.input.set_text(suggestions[index].0.clone());
                app.suggestion_index = 0;
                return Ok(());
            }
            None => None,
        }
    } else if !suggestions.is_empty() && !suggestions.iter().any(|item| item.0 == app.input.text())
    {
        let index = app.suggestion_index.min(suggestions.len() - 1);
        app.input.set_text(suggestions[index].0.clone());
        app.suggestion_index = 0;
        return Ok(());
    } else {
        None
    };

    let action = selected_action.unwrap_or_else(|| take_input_action(app));
    submit_dispatched_action(app, request_tx, action)
}

fn submit_current_input(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
) -> io::Result<()> {
    let action = take_input_action(app);
    submit_dispatched_action(app, request_tx, action)
}

fn submit_dispatched_action(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    action: TuiAction,
) -> io::Result<()> {
    if let TuiAction::SelectConfigProfile(name) = &action
        && let Some(editor) = app.config_editor.as_mut()
        && editor.is_dirty()
    {
        editor.confirm = Some(ConfigConfirm::SwitchProfile(name.clone()));
        editor.field_index = 0;
        app.interaction_state
            .set_input_mode(InputMode::ConfigEditor);
        return Ok(());
    }
    if matches!(&action, TuiAction::SubmitText(text) if text.is_empty()) {
        return Ok(());
    }
    if matches!(&action, TuiAction::ReviseApproval(text) if text.is_empty()) {
        app.interaction_state
            .set_input_mode(InputMode::RevisingApproval);
        return Ok(());
    }
    if matches!(&action, TuiAction::SubmitText(text) if text == "/exit" || text == "/quit") {
        app.running = false;
        return Ok(());
    }
    if let TuiAction::SubmitText(text) = &action
        && matches!(text.as_str(), "/help" | "/h")
    {
        let response = app.handle_slash(text);
        if let Ok(mut view) = app.msg_view.lock() {
            view.push_response(response);
        }
        return Ok(());
    }
    submit_action(app, request_tx, action)
}

fn take_input_action(app: &mut SubBakeTui) -> TuiAction {
    let trimmed = app.input.take().trim().to_owned();
    let revising_approval = matches!(
        app.interaction_state.input_mode(),
        InputMode::RevisingApproval
    );
    let creating_profile = matches!(
        app.interaction_state.input_mode(),
        InputMode::CreatingProfile
    );
    let creating_config_profile = matches!(
        app.interaction_state.input_mode(),
        InputMode::CreatingConfigProfile
    );
    app.interaction_state.set_input_mode(InputMode::Editing);
    if !trimmed.is_empty()
        && app
            .input_history
            .last()
            .is_none_or(|previous| previous != &trimmed)
    {
        app.input_history.push(trimmed.clone());
    }
    if revising_approval {
        TuiAction::ReviseApproval(trimmed)
    } else if creating_config_profile {
        TuiAction::CreateConfigProfile(trimmed)
    } else if creating_profile {
        TuiAction::CreateProfile(trimmed)
    } else {
        let resolved = crate::file_ref::resolve_file_mentions(&trimmed, &app.workspace_root());
        TuiAction::SubmitText(resolved)
    }
}

fn submit_action(
    app: &mut SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    action: TuiAction,
) -> io::Result<()> {
    let opens_session_picker =
        matches!(&action, TuiAction::SubmitText(input) if input == "/sessions");
    let changes_plan_mode = matches!(&action, TuiAction::TogglePlan)
        || matches!(
            &action,
            TuiAction::SubmitText(input)
                if matches!(input.trim(), "/plan" | "/plan on" | "/plan off")
        );
    if !opens_session_picker
        && !changes_plan_mode
        && let TuiAction::SubmitText(text) = &action
        && let Ok(mut view) = app.msg_view.lock()
    {
        view.push(MsgStyle::User, text.clone());
    }
    if matches!(
        &action,
        TuiAction::SelectProfile(_) | TuiAction::CreateProfile(_) | TuiAction::SelectSession(_)
    ) {
        app.close_fullscreen_overlay()?;
    }
    if let Ok(mut progress) = app.progress.lock() {
        *progress = None;
    }
    app.interaction_state.begin_processing(None);
    send(app, request_tx, action)
}

fn navigate_vertical(app: &mut SubBakeTui, up: bool) -> io::Result<()> {
    match vertical_navigation(app.interaction_state.input_mode(), app.suggestions().len()) {
        VerticalNavigation::Selection(count) => {
            app.suggestion_index = if up {
                previous_suggestion(app.suggestion_index, count)
            } else {
                (app.suggestion_index + 1) % count
            };
        }
        VerticalNavigation::History => {
            let width = app
                .active_layout
                .and_then(|layout| layout.composer)
                .map_or(1, |layout| layout.input_content_width);
            let moved = if up {
                app.input.move_up(width)
            } else {
                app.input.move_down(width)
            };
            if !moved {
                if up {
                    app.navigate_history_up();
                } else {
                    app.navigate_history_down();
                }
            }
        }
        VerticalNavigation::Disabled => {}
    }
    Ok(())
}

fn navigate_horizontal(app: &mut SubBakeTui, code: KeyCode) {
    let option_count = match app.interaction_state.input_mode() {
        InputMode::ChoosingSession(picker) => picker.options.len(),
        InputMode::ChoosingProfile(picker) => picker.options.len(),
        InputMode::ChoosingConfigProfile(picker) => picker.options.len(),
        _ => 0,
    };
    if option_count > 0 {
        app.suggestion_index = if code == KeyCode::Left {
            previous_suggestion(app.suggestion_index, option_count)
        } else {
            (app.suggestion_index + 1) % option_count
        };
    } else if !app.interaction_state.is_processing() {
        if code == KeyCode::Left {
            app.input.move_left();
        } else {
            app.input.move_right();
        }
    }
}

fn toggle_plan(app: &mut SubBakeTui, request_tx: &mpsc::Sender<WorkerRequest>) -> io::Result<()> {
    if app.interaction_state.is_processing() {
        return Ok(());
    }
    let previous = app.plan_mode;
    app.plan_mode = !previous;
    app.interaction_state.begin_processing(Some(previous));
    send(app, request_tx, TuiAction::TogglePlan)
}

fn complete_input(app: &mut SubBakeTui) {
    if let Some((range, query)) =
        crate::file_ref::active_mention(app.input.text(), app.input.cursor())
    {
        let matches = app.mention_items(&query, 8);
        if !matches.is_empty() {
            let index = app.suggestion_index.min(matches.len() - 1);
            let token = matches[index].0.clone();
            let (updated, cursor) =
                crate::file_ref::replace_mention_token(app.input.text(), range, &token);
            app.input.set_text_and_cursor(updated, cursor);
            app.suggestion_index = 0;
            return;
        }
    }
    if app.input.text().starts_with('/') {
        let matches = slash_suggestions(app.input.text());
        if !matches.is_empty() {
            let index = app.suggestion_index.min(matches.len() - 1);
            app.input.set_text(matches[index].0.to_owned());
            app.suggestion_index = (index + 1) % matches.len();
        }
        return;
    }
    let completions = [
        "translate ",
        "transcribe ",
        "list files",
        "read file",
        "search files",
    ];
    if !app.input.is_empty()
        && let Some(completion) = completions
            .iter()
            .find(|completion| completion.starts_with(app.input.text()))
    {
        app.input.set_text(completion.to_string());
    }
}

fn send(
    app: &SubBakeTui,
    request_tx: &mpsc::Sender<WorkerRequest>,
    action: TuiAction,
) -> io::Result<()> {
    let guard = app
        .cancellation
        .as_ref()
        .map(CancellationToken::guard)
        .unwrap_or_default();
    request_tx
        .send((action, guard))
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "agent worker stopped"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processing_keys_edit_and_queue_without_losing_cancellation() {
        let key = |code, modifiers| crossterm::event::KeyEvent::new(code, modifiers);
        assert_eq!(
            processing_key_action(key(KeyCode::Char('x'), KeyModifiers::NONE)),
            ProcessingKeyAction::Insert('x')
        );
        assert_eq!(
            processing_key_action(key(KeyCode::Backspace, KeyModifiers::NONE)),
            ProcessingKeyAction::Backspace
        );
        assert_eq!(
            processing_key_action(key(KeyCode::Enter, KeyModifiers::NONE)),
            ProcessingKeyAction::Submit
        );
        assert_eq!(
            processing_key_action(key(KeyCode::Esc, KeyModifiers::NONE)),
            ProcessingKeyAction::Escape
        );
        assert_eq!(
            processing_key_action(key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            ProcessingKeyAction::Exit
        );
        assert_eq!(
            processing_key_action(key(KeyCode::Char('d'), KeyModifiers::CONTROL)),
            ProcessingKeyAction::Exit
        );
        assert_eq!(
            processing_key_action(key(KeyCode::Char('q'), KeyModifiers::NONE)),
            ProcessingKeyAction::Insert('q')
        );
    }

    #[test]
    fn resize_events_are_classified_without_using_reported_dimensions() {
        assert!(event_invalidates_layout(&Event::Resize(40, 12)));
        assert!(!event_invalidates_layout(&Event::FocusGained));
    }
}
