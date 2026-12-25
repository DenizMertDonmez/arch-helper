mod state;
mod terminal;
mod view;

use std::error::Error;
use std::io::{self, IsTerminal};
use std::sync::Arc;
use std::time::Duration;

use arch_helper_core::{Config, ProviderReport, UpdateManager};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::widgets::ListState;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use state::App;
use terminal::{execute_commands, Session};

struct Scan {
    reports: mpsc::UnboundedReceiver<ProviderReport>,
    task: JoinHandle<()>,
    finished: bool,
}

impl Scan {
    fn start(manager: Arc<UpdateManager>) -> Self {
        let (sender, reports) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            manager
                .check_all_with(|report| {
                    let _ = sender.send(report);
                })
                .await;
        });
        Self {
            reports,
            task,
            finished: false,
        }
    }

    fn update(&mut self, app: &mut App) -> bool {
        let mut changed = false;
        while let Ok(report) = self.reports.try_recv() {
            app.report(report);
            changed = true;
        }
        if !self.finished && self.task.is_finished() {
            while let Ok(report) = self.reports.try_recv() {
                app.report(report);
                changed = true;
            }
            self.finished = true;
            if app.scanning() {
                app.scan_aborted();
                changed = true;
            }
        }
        changed
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn restart(config: &Config) -> (Arc<UpdateManager>, App, Scan) {
    let manager = Arc::new(UpdateManager::new(config));
    let app = App::new(&manager);
    let scan = Scan::start(Arc::clone(&manager));
    (manager, app, scan)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("TUI için etkileşimli bir terminal gerekiyor.").into());
    }
    let config = Config::load()?;
    let (mut manager, mut app, mut scan) = restart(&config);
    let mut session = Session::enter()?;
    let mut list = ListState::default();
    let tick = Duration::from_millis(50);
    let mut dirty = true;

    loop {
        dirty |= scan.update(&mut app);
        while event::poll(Duration::ZERO)? {
            dirty = true;
            let Event::Key(key) = event::read()? else {
                continue;
            };
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                return Ok(());
            }
            app.message = None;
            if app.errors_open {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Char('e' | 'q') | KeyCode::Enter
                ) {
                    app.errors_open = false;
                }
                continue;
            }
            if app.popup.is_some() {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('n' | 'q') => {
                        app.popup = None;
                        app.popup_scroll = 0;
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        app.popup_scroll = app.popup_scroll.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        app.popup_scroll = app.popup_scroll.saturating_add(1)
                    }
                    KeyCode::Enter | KeyCode::Char('y') => {
                        if let Some(plan) = app.popup.take() {
                            session.leave()?;
                            let result = execute_commands(plan.iter().map(|command| &command.spec));
                            if let Err(error) = result {
                                eprintln!("Güncelleme durduruldu: {error}");
                            }
                            println!("Devam etmek için Enter'a basın");
                            let mut line = String::new();
                            let read_result = io::stdin().read_line(&mut line);
                            session.resume()?;
                            read_result?;
                            drop(scan);
                            (manager, app, scan) = restart(&config);
                            list = ListState::default();
                            break;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Up | KeyCode::Char('k') => app.move_cursor(false),
                KeyCode::Down | KeyCode::Char('j') => app.move_cursor(true),
                KeyCode::Char(' ') => app.toggle(),
                KeyCode::Char('a') => app.toggle_all(),
                KeyCode::Tab => app.next_filter(),
                KeyCode::Char('e') => app.errors_open = true,
                KeyCode::Char('r') => {
                    drop(scan);
                    (manager, app, scan) = restart(&config);
                    list = ListState::default();
                }
                KeyCode::Enter | KeyCode::Char('u') => match app.plan(&manager) {
                    Ok(plan) => {
                        app.popup = Some(plan);
                        app.popup_scroll = 0;
                    }
                    Err(message) => app.message = Some(message),
                },
                _ => {}
            }
        }
        if dirty {
            session
                .terminal
                .draw(|frame| view::draw(frame, &app, &manager, &mut list))?;
            dirty = false;
        }
        tokio::time::sleep(tick).await;
    }
}
