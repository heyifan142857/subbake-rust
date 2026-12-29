use crate::{studio::progress, tui::terminal::TerminalSessionGuard};
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use ratatui::{
    prelude::*,
    widgets::{LineGauge, Paragraph},
};
use std::{
    io::{self, IsTerminal},
    time::Duration,
};
use subbake_app::{AppError, AppResult, TaskContext};
use subbake_runtime::tasks::{Active, Update};
pub fn run<T: Send>(
    mut cx: TaskContext,
    task: impl FnOnce(&TaskContext) -> AppResult<T> + Send,
) -> AppResult<T> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(AppError::invalid_input(
            "--tui needs an interactive terminal",
        ));
    }
    let mut guard = TerminalSessionGuard::enter()?;
    guard.enter_alternate_screen()?;
    let mut t = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let (mut a, rx) = Active::monitor(&mut cx);
    let result = std::thread::scope(|scope| {
        let worker = scope.spawn(move || task(&cx));
        let mut draw = || -> io::Result<()> {
            while !worker.is_finished() {
                if let Ok(Update::Progress(p)) = rx.try_recv() {
                    a.progress = Some(p)
                }
                t.draw(|f| {
                    let [head, bar, detail] = Layout::vertical([
                        Constraint::Length(2),
                        Constraint::Length(1),
                        Constraint::Length(2),
                    ])
                    .areas(f.area());
                    f.render_widget(
                        Paragraph::new("SubBake   ·   Translation     q / Ctrl+C Cancel").bold(),
                        head,
                    );
                    let ratio = a
                        .progress
                        .as_ref()
                        .and_then(|p| {
                            p.total
                                .filter(|n| *n > 0)
                                .map(|n| p.current.min(n) as f64 / n as f64)
                        })
                        .unwrap_or_default();
                    f.render_widget(
                        LineGauge::default()
                            .ratio(ratio)
                            .filled_style(Style::new().yellow()),
                        bar,
                    );
                    f.render_widget(Paragraph::new(progress(&a)), detail);
                })?;
                if event::poll(Duration::from_millis(90))?
                    && let Event::Key(k) = event::read()?
                    && (k.code == KeyCode::Char('q')
                        || k.code == KeyCode::Char('c')
                            && k.modifiers.contains(KeyModifiers::CONTROL))
                {
                    a.cancel()
                }
            }
            Ok(())
        };
        let ui = draw();
        if ui.is_err() {
            a.cancel()
        }
        let outcome = worker
            .join()
            .map_err(|_| AppError::invalid_input("Translation worker failed"))?;
        ui?;
        outcome
    });
    t.show_cursor()?;
    guard.restore()?;
    result
}
