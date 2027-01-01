mod maintenance;
mod maintenance_view;
mod state;
mod terminal;
mod view;

use std::error::Error;
use std::io::{self, IsTerminal};
use std::sync::Arc;
use std::time::Duration;

use arch_helper_core::{
    CommandSpec, Config, MaintenanceManager, MaintenanceReport, NewsChecker, PackageProvider,
    PackageSource, ProviderReport, UpdateItem, UpdateManager,
};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::widgets::ListState;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use maintenance::{Maintenance, Tab};
use state::{tag, App, DiffState, NewsStatus};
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

struct MaintenanceScan {
    reports: mpsc::UnboundedReceiver<MaintenanceReport>,
    task: JoinHandle<()>,
    finished: bool,
}

impl MaintenanceScan {
    fn start(config: &Config) -> Self {
        let manager = MaintenanceManager::new(Duration::from_secs(config.check_timeout_secs));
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

    fn update(&mut self, app: &mut Maintenance) -> bool {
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
            changed |= app.scan_aborted();
        }
        changed
    }
}

impl Drop for MaintenanceScan {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct NewsScan {
    status: mpsc::UnboundedReceiver<NewsStatus>,
    task: JoinHandle<()>,
    finished: bool,
}

impl NewsScan {
    fn start(config: &Config) -> Self {
        let config = config.clone();
        let (sender, status) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let checker =
                NewsChecker::new(&config.news, Duration::from_secs(config.check_timeout_secs));
            let result = if checker.is_available() {
                match checker.check().await {
                    Ok(items) => NewsStatus::Ready(items),
                    Err(error) => NewsStatus::Failed(error.to_string()),
                }
            } else {
                NewsStatus::Failed("curl bulunamadı; Arch Linux haberleri denetlenemedi.".into())
            };
            let _ = sender.send(result);
        });
        Self {
            status,
            task,
            finished: false,
        }
    }

    fn update(&mut self, app: &mut App) -> bool {
        let mut changed = false;
        while let Ok(status) = self.status.try_recv() {
            app.news = status;
            changed = true;
        }
        if !self.finished && self.task.is_finished() {
            while let Ok(status) = self.status.try_recv() {
                app.news = status;
                changed = true;
            }
            self.finished = true;
            if app.news_scanning() {
                app.news = NewsStatus::Failed("Haber tarama görevi sonlandı".into());
                changed = true;
            }
        }
        changed
    }
}

impl Drop for NewsScan {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn start_news(config: &Config, app: &mut App) -> Option<NewsScan> {
    app.news_open = false;
    app.news_scroll = 0;
    if config.news.enabled {
        app.news = NewsStatus::Scanning;
        Some(NewsScan::start(config))
    } else {
        app.news = NewsStatus::Disabled;
        None
    }
}

struct DiffTask {
    result: mpsc::UnboundedReceiver<Result<Option<String>, String>>,
    task: JoinHandle<()>,
    finished: bool,
}

impl DiffTask {
    fn start(provider: Arc<dyn PackageProvider>, item: UpdateItem) -> Self {
        let (sender, result) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let diff = provider
                .preview_diff(&item)
                .await
                .map_err(|error| error.to_string());
            let _ = sender.send(diff);
        });
        Self {
            result,
            task,
            finished: false,
        }
    }

    fn update(&mut self, app: &mut App) -> bool {
        let mut changed = false;
        while let Ok(result) = self.result.try_recv() {
            apply_diff_result(app, result);
            changed = true;
        }
        if !self.finished && self.task.is_finished() {
            while let Ok(result) = self.result.try_recv() {
                apply_diff_result(app, result);
                changed = true;
            }
            self.finished = true;
            if matches!(app.diff, Some(DiffState::Loading)) {
                app.diff = Some(DiffState::Failed("Fark görevi sonlandı".into()));
                changed = true;
            }
        }
        changed
    }
}

impl Drop for DiffTask {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn apply_diff_result(app: &mut App, result: Result<Option<String>, String>) {
    app.diff = Some(match result {
        Ok(Some(text)) => DiffState::Ready(text),
        Ok(None) => DiffState::Ready("Bu kaynak için betik farkı yok.".into()),
        Err(error) => DiffState::Failed(error),
    });
}

fn run_interactive<'a>(
    session: &mut Session,
    commands: impl IntoIterator<Item = &'a CommandSpec>,
) -> io::Result<()> {
    session.leave()?;
    if let Err(error) = execute_commands(commands) {
        eprintln!("İşlem durduruldu: {error}");
    }
    println!("Devam etmek için Enter'a basın");
    let mut line = String::new();
    let read_result = io::stdin().read_line(&mut line);
    session.resume()?;
    read_result?;
    Ok(())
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
    let mut news_scan = start_news(&config, &mut app);
    let mut session = Session::enter()?;
    let mut list = ListState::default();
    let mut maintenance = Maintenance::default();
    let mut maintenance_scan: Option<MaintenanceScan> = None;
    let mut diff_task: Option<DiffTask> = None;
    let mut tab = Tab::Updates;
    let tick = Duration::from_millis(50);
    let mut dirty = true;

    loop {
        dirty |= scan.update(&mut app);
        if let Some(scan) = maintenance_scan.as_mut() {
            dirty |= scan.update(&mut maintenance);
        }
        if let Some(scan) = news_scan.as_mut() {
            dirty |= scan.update(&mut app);
        }
        if let Some(task) = diff_task.as_mut() {
            dirty |= task.update(&mut app);
        }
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
            if tab == Tab::Maintenance {
                maintenance.message = None;
                if maintenance.errors_open {
                    if matches!(
                        key.code,
                        KeyCode::Esc | KeyCode::Char('e' | 'q') | KeyCode::Enter
                    ) {
                        maintenance.errors_open = false;
                    }
                    continue;
                }
                if maintenance.popup.is_some() {
                    match key.code {
                        KeyCode::Up | KeyCode::Char('k') => {
                            maintenance.popup_scroll = maintenance.popup_scroll.saturating_sub(1)
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            maintenance.popup_scroll = maintenance.popup_scroll.saturating_add(1)
                        }
                        KeyCode::Esc | KeyCode::Char('n' | 'q') => maintenance.popup = None,
                        KeyCode::Enter | KeyCode::Char('y') => {
                            if let Some(action) = maintenance.popup.take() {
                                run_interactive(&mut session, [&action.command])?;
                                drop(scan);
                                (manager, app, scan) = restart(&config);
                                news_scan = start_news(&config, &mut app);
                                diff_task = None;
                                maintenance_scan = Some(MaintenanceScan::start(&config));
                                maintenance = Maintenance::default();
                                list = ListState::default();
                                break;
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
            }
            let next_tab = match key.code {
                KeyCode::Char('1') => Some(Tab::Updates),
                KeyCode::Char('2') => Some(Tab::Maintenance),
                KeyCode::Left | KeyCode::Right | KeyCode::BackTab => Some(tab.toggle()),
                KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => Some(tab.toggle()),
                _ => None,
            };
            // Onay ve hata pencereleri kapalıyken sekme değiştirilebilir.
            if let Some(next) = next_tab.filter(|_| {
                app.popup.is_none() && !app.errors_open && !app.news_open && app.diff.is_none()
            }) {
                if next != tab {
                    tab = next;
                    list = ListState::default();
                    if tab == Tab::Maintenance && maintenance_scan.is_none() {
                        maintenance = Maintenance::default();
                        maintenance_scan = Some(MaintenanceScan::start(&config));
                    }
                }
                continue;
            }
            if tab == Tab::Maintenance {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Up | KeyCode::Char('k') => maintenance.move_cursor(false),
                    KeyCode::Down | KeyCode::Char('j') => maintenance.move_cursor(true),
                    KeyCode::Char('a') => maintenance.next_action(),
                    KeyCode::Char('e') => maintenance.errors_open = true,
                    KeyCode::Char('r') => {
                        maintenance = Maintenance::default();
                        maintenance_scan = Some(MaintenanceScan::start(&config));
                        list = ListState::default();
                    }
                    KeyCode::Enter | KeyCode::Char('u') => {
                        if let Some(action) = maintenance.action() {
                            maintenance.popup = Some(action.clone());
                            maintenance.popup_scroll = 0;
                        } else {
                            maintenance.message =
                                Some("Bu öğe için kullanılabilir eylem yok.".into());
                        }
                    }
                    _ => {}
                }
                continue;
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
            if app.news_open {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('h' | 'q') | KeyCode::Enter => {
                        app.news_open = false
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        app.news_scroll = app.news_scroll.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        app.news_scroll = app.news_scroll.saturating_add(1)
                    }
                    _ => {}
                }
                continue;
            }
            if app.diff.is_some() {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('d' | 'q') | KeyCode::Enter => {
                        app.diff = None;
                        app.diff_scroll = 0;
                        diff_task = None;
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        app.diff_scroll = app.diff_scroll.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        app.diff_scroll = app.diff_scroll.saturating_add(1)
                    }
                    _ => {}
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
                            run_interactive(
                                &mut session,
                                plan.iter().map(|command| &command.spec),
                            )?;
                            drop(scan);
                            (manager, app, scan) = restart(&config);
                            news_scan = start_news(&config, &mut app);
                            diff_task = None;
                            if maintenance_scan.is_some() {
                                maintenance = Maintenance::default();
                                maintenance_scan = None;
                            }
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
                KeyCode::Char('h') => {
                    app.news_open = true;
                    app.news_scroll = 0;
                }
                KeyCode::Char('d') => match app.current().cloned() {
                    None => app.message = Some("Fark için önce bir AUR paketi seçin.".into()),
                    Some(item) if item.source != PackageSource::Aur => {
                        app.message =
                            Some("Betik farkı yalnızca AUR paketleri için gösterilir.".into());
                    }
                    Some(item) => {
                        if let Some(provider) = manager
                            .providers()
                            .iter()
                            .find(|provider| provider.name() == tag(item.source))
                            .cloned()
                        {
                            app.diff = Some(DiffState::Loading);
                            app.diff_title = item.name.clone();
                            app.diff_scroll = 0;
                            diff_task = Some(DiffTask::start(provider, item));
                        } else {
                            app.message = Some("AUR sağlayıcısı bulunamadı.".into());
                        }
                    }
                },
                KeyCode::Char('r') => {
                    drop(scan);
                    (manager, app, scan) = restart(&config);
                    news_scan = start_news(&config, &mut app);
                    diff_task = None;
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
                .draw(|frame| view::draw(frame, tab, &app, &manager, &maintenance, &mut list))?;
            dirty = false;
        }
        tokio::time::sleep(tick).await;
    }
}
