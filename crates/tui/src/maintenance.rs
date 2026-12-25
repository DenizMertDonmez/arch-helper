use arch_helper_core::{MaintenanceAction, MaintenanceItem, MaintenanceKind, MaintenanceReport};

pub fn index(kind: MaintenanceKind) -> usize {
    match kind {
        MaintenanceKind::OrphanPackages => 0,
        MaintenanceKind::PackageCache => 1,
        MaintenanceKind::FailedServices => 2,
        MaintenanceKind::ConfigDifferences => 3,
    }
}

pub fn label(kind: MaintenanceKind) -> &'static str {
    match kind {
        MaintenanceKind::OrphanPackages => "Yetim paketler",
        MaintenanceKind::PackageCache => "Paket önbelleği",
        MaintenanceKind::FailedServices => "Başarısız birimler",
        MaintenanceKind::ConfigDifferences => "Yapılandırma farkları",
    }
}

pub enum Status {
    Scanning,
    Ready(String),
    Failed(String),
}

pub struct Maintenance {
    pub statuses: [Status; 4],
    pub items: Vec<MaintenanceItem>,
    pub cursor: usize,
    pub action_index: usize,
    pub popup: Option<MaintenanceAction>,
    pub popup_scroll: u16,
    pub message: Option<String>,
    pub errors_open: bool,
}

impl Default for Maintenance {
    fn default() -> Self {
        Self {
            statuses: std::array::from_fn(|_| Status::Scanning),
            items: Vec::new(),
            cursor: 0,
            action_index: 0,
            popup: None,
            popup_scroll: 0,
            message: None,
            errors_open: false,
        }
    }
}

impl Maintenance {
    pub fn report(&mut self, report: MaintenanceReport) {
        let focused = self.current().map(|item| (item.kind, item.title.clone()));
        self.items.retain(|item| item.kind != report.kind);
        self.items.extend(report.items);
        // Grup eylemleri kendi kategorilerinin başında kalır.
        self.items.sort_by_key(|item| index(item.kind));
        self.statuses[index(report.kind)] = match report.error {
            Some(error) => Status::Failed(error),
            None => Status::Ready(report.summary),
        };
        self.cursor = focused
            .and_then(|(kind, title)| {
                self.items
                    .iter()
                    .position(|item| item.kind == kind && item.title == title)
            })
            .unwrap_or_else(|| self.cursor.min(self.items.len().saturating_sub(1)));
        self.action_index = 0;
    }

    pub fn current(&self) -> Option<&MaintenanceItem> {
        self.items.get(self.cursor)
    }

    pub fn action(&self) -> Option<&MaintenanceAction> {
        self.current()?.actions.get(self.action_index)
    }

    pub fn move_cursor(&mut self, down: bool) {
        self.cursor = if down {
            self.cursor
                .saturating_add(1)
                .min(self.items.len().saturating_sub(1))
        } else {
            self.cursor.saturating_sub(1)
        };
        self.action_index = 0;
    }

    pub fn next_action(&mut self) {
        let count = self.current().map_or(0, |item| item.actions.len());
        if count > 0 {
            self.action_index = (self.action_index + 1) % count;
        }
    }

    pub fn scan_aborted(&mut self) -> bool {
        let mut changed = false;
        for status in &mut self.statuses {
            if matches!(status, Status::Scanning) {
                *status = Status::Failed("Tarama görevi sonlandı".into());
                changed = true;
            }
        }
        changed
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Updates,
    Maintenance,
}

impl Tab {
    pub fn toggle(self) -> Self {
        match self {
            Self::Updates => Self::Maintenance,
            Self::Maintenance => Self::Updates,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arch_helper_core::{CommandSpec, PrivilegeLevel};

    #[test]
    fn reports_preserve_focus_and_cycle_actions() {
        let mut app = Maintenance::default();
        let make_item = |kind, title: &str| MaintenanceItem {
            kind,
            title: title.into(),
            description: "Açıklama".into(),
            actions: vec![
                MaintenanceAction {
                    label: "İncele".into(),
                    command: CommandSpec::new("journalctl", PrivilegeLevel::User),
                },
                MaintenanceAction {
                    label: "Yeniden başlat".into(),
                    command: CommandSpec::new("systemctl", PrivilegeLevel::Root),
                },
            ],
        };
        app.report(MaintenanceReport {
            kind: MaintenanceKind::FailedServices,
            summary: "1".into(),
            error: None,
            items: vec![make_item(
                MaintenanceKind::FailedServices,
                "example.service",
            )],
        });
        app.next_action();
        assert!(app.action().is_some_and(|a| a.label == "Yeniden başlat"));
        app.report(MaintenanceReport {
            kind: MaintenanceKind::OrphanPackages,
            summary: "1".into(),
            error: None,
            items: vec![make_item(MaintenanceKind::OrphanPackages, "example")],
        });
        assert!(app
            .current()
            .is_some_and(|item| item.title == "example.service"));
        assert_eq!(app.cursor, 1);
        assert!(app.scan_aborted());
    }
}
