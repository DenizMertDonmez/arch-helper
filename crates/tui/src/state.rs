use std::collections::HashSet;

use arch_helper_core::{
    CommandSpec, NewsItem, PackageSource, PrivilegeLevel, ProviderReport, ProviderStatus,
    UpdateItem, UpdateManager,
};

pub const SOURCES: [PackageSource; 5] = [
    PackageSource::Pacman,
    PackageSource::Aur,
    PackageSource::Flatpak,
    PackageSource::Snap,
    PackageSource::AppImage,
];

pub fn index(source: PackageSource) -> usize {
    match source {
        PackageSource::Pacman => 0,
        PackageSource::Aur => 1,
        PackageSource::Flatpak => 2,
        PackageSource::Snap => 3,
        PackageSource::AppImage => 4,
    }
}

pub fn label(source: PackageSource) -> &'static str {
    match source {
        PackageSource::Pacman => "Pacman",
        PackageSource::Aur => "AUR",
        PackageSource::Flatpak => "Flatpak",
        PackageSource::Snap => "Snap",
        PackageSource::AppImage => "AppImage",
    }
}

pub fn tag(source: PackageSource) -> &'static str {
    match source {
        PackageSource::Pacman => "pacman",
        PackageSource::Aur => "aur",
        PackageSource::Flatpak => "flatpak",
        PackageSource::Snap => "snap",
        PackageSource::AppImage => "appimage",
    }
}

#[derive(Debug)]
pub enum ScanStatus {
    Scanning,
    Ready(usize),
    Skipped,
    Failed(String),
}

pub enum NewsStatus {
    Disabled,
    Scanning,
    Ready(Vec<NewsItem>),
    Failed(String),
}

pub enum DiffState {
    Loading,
    Ready(String),
    Failed(String),
}

pub struct PlannedCommand {
    pub source: PackageSource,
    pub spec: CommandSpec,
}

pub struct App {
    pub statuses: [ScanStatus; 5],
    pub items: Vec<UpdateItem>,
    selected: HashSet<(PackageSource, String)>,
    pub filter: Option<PackageSource>,
    pub cursor: usize,
    pub popup: Option<Vec<PlannedCommand>>,
    pub popup_scroll: u16,
    pub errors_open: bool,
    pub message: Option<String>,
    pub news: NewsStatus,
    pub news_open: bool,
    pub news_scroll: u16,
    pub diff: Option<DiffState>,
    pub diff_title: String,
    pub diff_scroll: u16,
}

impl App {
    pub fn new(manager: &UpdateManager) -> Self {
        let mut statuses = std::array::from_fn(|_| ScanStatus::Skipped);
        for provider in manager.providers() {
            if let Some(source) = SOURCES
                .iter()
                .find(|source| tag(**source) == provider.name())
            {
                statuses[index(*source)] = ScanStatus::Scanning;
            }
        }
        Self {
            statuses,
            items: Vec::new(),
            selected: HashSet::new(),
            filter: None,
            cursor: 0,
            popup: None,
            popup_scroll: 0,
            errors_open: false,
            message: None,
            news: NewsStatus::Disabled,
            news_open: false,
            news_scroll: 0,
            diff: None,
            diff_title: String::new(),
            diff_scroll: 0,
        }
    }

    pub fn report(&mut self, report: ProviderReport) {
        let Some(source) = SOURCES
            .iter()
            .copied()
            .find(|source| tag(*source) == report.provider)
        else {
            return;
        };
        let focused = self.current().map(|item| (item.source, item.id.clone()));
        self.items.retain(|item| item.source != source);
        self.selected.retain(|(s, _)| *s != source);
        self.statuses[index(source)] = match report.status {
            ProviderStatus::Checked(items) => {
                let count = items.len();
                for item in items {
                    self.selected.insert((item.source, item.id.clone()));
                    self.items.push(item);
                }
                ScanStatus::Ready(count)
            }
            ProviderStatus::Unavailable => ScanStatus::Skipped,
            ProviderStatus::Failed(error) => ScanStatus::Failed(error.to_string()),
        };
        self.items.sort_by(|a, b| {
            index(a.source)
                .cmp(&index(b.source))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        let visible = self.visible();
        self.cursor = focused
            .and_then(|(source, id)| {
                visible
                    .iter()
                    .position(|item| item.source == source && item.id == id)
            })
            .unwrap_or_else(|| self.cursor.min(visible.len().saturating_sub(1)));
    }

    pub fn visible(&self) -> Vec<&UpdateItem> {
        self.items
            .iter()
            .filter(|item| self.filter.is_none_or(|source| item.source == source))
            .collect()
    }

    pub fn current(&self) -> Option<&UpdateItem> {
        self.visible().get(self.cursor).copied()
    }

    pub fn is_selected(&self, item: &UpdateItem) -> bool {
        self.selected.contains(&(item.source, item.id.clone()))
    }

    pub fn move_cursor(&mut self, down: bool) {
        let len = self.visible().len();
        if down {
            self.cursor = self.cursor.saturating_add(1).min(len.saturating_sub(1));
        } else {
            self.cursor = self.cursor.saturating_sub(1);
        }
    }

    pub fn toggle(&mut self) {
        let Some(item) = self.current() else { return };
        let key = (item.source, item.id.clone());
        let select = !self.selected.contains(&key);
        if key.0 == PackageSource::Pacman {
            for item in self
                .items
                .iter()
                .filter(|item| item.source == PackageSource::Pacman)
            {
                let key = (item.source, item.id.clone());
                if select {
                    self.selected.insert(key);
                } else {
                    self.selected.remove(&key);
                }
            }
        } else if select {
            self.selected.insert(key);
        } else {
            self.selected.remove(&key);
        }
    }

    pub fn toggle_all(&mut self) {
        if self.selected.len() == self.items.len() {
            self.selected.clear();
        } else {
            self.selected = self
                .items
                .iter()
                .map(|item| (item.source, item.id.clone()))
                .collect();
        }
    }

    pub fn next_filter(&mut self) {
        self.filter = match self.filter {
            None => Some(SOURCES[0]),
            Some(source) => SOURCES.get(index(source) + 1).copied(),
        };
        self.cursor = 0;
    }

    pub fn scanning(&self) -> bool {
        self.statuses
            .iter()
            .any(|status| matches!(status, ScanStatus::Scanning))
    }

    pub fn scan_aborted(&mut self) {
        for status in &mut self.statuses {
            if matches!(status, ScanStatus::Scanning) {
                *status = ScanStatus::Failed("Tarama görevi sonlandı".into());
            }
        }
    }

    pub fn news_scanning(&self) -> bool {
        matches!(self.news, NewsStatus::Scanning)
    }

    pub fn critical_news(&self) -> Vec<&NewsItem> {
        match &self.news {
            NewsStatus::Ready(items) => items.iter().filter(|item| item.critical).collect(),
            NewsStatus::Disabled | NewsStatus::Scanning | NewsStatus::Failed(_) => Vec::new(),
        }
    }

    pub fn plan(&self, manager: &UpdateManager) -> Result<Vec<PlannedCommand>, String> {
        if self.scanning() {
            return Err("Güncelleme için taramanın tamamlanmasını bekleyin.".into());
        }
        if self.news_scanning() {
            return Err(
                "Arch Linux haberleri denetleniyor; güncelleme için taramanın tamamlanmasını bekleyin."
                    .into(),
            );
        }
        let mut plan = Vec::new();
        for source in SOURCES {
            let items: Vec<_> = self
                .items
                .iter()
                .filter(|item| item.source == source && self.is_selected(item))
                .cloned()
                .collect();
            if items.is_empty() {
                continue;
            }
            let provider = manager
                .providers()
                .iter()
                .find(|p| p.name() == tag(source))
                .ok_or_else(|| format!("{} sağlayıcısı bulunamadı.", label(source)))?;
            let spec = provider.build_update_command(&items);
            if spec.is_noop() {
                return Err(format!(
                    "{} için güncelleme komutu oluşturulamadı. Yeniden tarayın.",
                    label(source)
                ));
            }
            plan.push(PlannedCommand { source, spec });
        }
        if plan.is_empty() {
            Err("Önce en az bir paket seçin.".into())
        } else {
            Ok(plan)
        }
    }
}

fn quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@+".contains(&b))
    {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Yalnızca gösterim içindir. Çalıştırma doğrudan program ve argümanlarla yapılır.
pub fn command_text(spec: &CommandSpec, compact: bool) -> String {
    let mut parts = Vec::new();
    if spec.privilege == PrivilegeLevel::Root {
        parts.push("sudo".to_owned());
    }
    parts.push(quote(&spec.program));
    for (i, arg) in spec.args.iter().enumerate() {
        if compact && spec.program == "sh" && spec.args.first().is_some_and(|a| a == "-c") && i == 1
        {
            parts.push("[AppImage kurulum betiği]".into());
        } else {
            parts.push(quote(arg));
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use arch_helper_core::Config;

    fn item(source: PackageSource, name: &str) -> UpdateItem {
        UpdateItem {
            name: name.into(),
            id: name.into(),
            source,
            current_version: Some("1.0".into()),
            new_version: Some("2.0".into()),
        }
    }

    fn report(source: PackageSource, items: Vec<UpdateItem>) -> ProviderReport {
        ProviderReport {
            provider: tag(source),
            status: ProviderStatus::Checked(items),
        }
    }

    #[test]
    fn streaming_keeps_focus_and_pacman_selection_together() {
        let manager = UpdateManager::new(&Config::default());
        let mut app = App::new(&manager);
        app.report(report(
            PackageSource::Flatpak,
            vec![item(PackageSource::Flatpak, "Firefox")],
        ));
        app.report(report(
            PackageSource::Pacman,
            vec![
                item(PackageSource::Pacman, "linux"),
                item(PackageSource::Pacman, "mesa"),
            ],
        ));
        assert_eq!(app.current().map(|i| i.name.as_str()), Some("Firefox"));
        app.filter = Some(PackageSource::Pacman);
        app.cursor = 0;
        app.toggle();
        assert!(app
            .items
            .iter()
            .filter(|i| i.source == PackageSource::Pacman)
            .all(|i| !app.is_selected(i)));
        app.toggle();
        app.scan_aborted();
        let plan = app.plan(&manager);
        assert!(
            matches!(plan, Ok(ref commands) if commands.iter().any(|c| c.spec.program == "pacman" && c.spec.args == ["-Syu"]))
        );
    }

    #[test]
    fn filter_cycles_and_all_selection_is_global() {
        let manager = UpdateManager::new(&Config::default());
        let mut app = App::new(&manager);
        app.report(report(
            PackageSource::Snap,
            vec![item(PackageSource::Snap, "core")],
        ));
        app.next_filter();
        assert_eq!(app.filter, Some(PackageSource::Pacman));
        assert!(app.visible().is_empty());
        app.toggle_all();
        assert!(app.items.iter().all(|i| !app.is_selected(i)));
        app.toggle_all();
        assert!(app.items.iter().all(|i| app.is_selected(i)));
        for _ in 0..5 {
            app.next_filter();
        }
        assert_eq!(app.filter, None);
    }

    #[test]
    fn plan_waits_for_scan_and_root_preview_includes_sudo() {
        let manager = UpdateManager::new(&Config::default());
        let mut app = App::new(&manager);
        app.report(report(
            PackageSource::Pacman,
            vec![item(PackageSource::Pacman, "linux")],
        ));
        assert!(app.plan(&manager).is_err());
        app.scan_aborted();
        let plan = app.plan(&manager);
        assert!(
            matches!(plan, Ok(ref commands) if commands.first().is_some_and(|c| command_text(&c.spec, true) == "sudo pacman -Syu"))
        );
    }

    #[test]
    fn news_scan_blocks_plan_and_critical_items_are_exposed() {
        let manager = UpdateManager::new(&Config::default());
        let mut app = App::new(&manager);
        app.report(report(
            PackageSource::Pacman,
            vec![item(PackageSource::Pacman, "linux")],
        ));
        app.scan_aborted();
        app.news = NewsStatus::Scanning;
        assert!(app.plan(&manager).is_err());
        app.news = NewsStatus::Ready(vec![
            NewsItem {
                title: "Manual intervention required".into(),
                link: "https://archlinux.org/news/example/".into(),
                published: None,
                summary: String::new(),
                critical: true,
            },
            NewsItem {
                title: "Delays in onboarding".into(),
                link: "https://archlinux.org/news/other/".into(),
                published: None,
                summary: String::new(),
                critical: false,
            },
        ]);
        assert_eq!(app.critical_news().len(), 1);
        assert!(app.plan(&manager).is_ok());
    }
}
