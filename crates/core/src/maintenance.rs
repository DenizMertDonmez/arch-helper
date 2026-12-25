//! Salt okunur bakım taramaları ve kullanıcı onayından sonra çalıştırılabilecek öneriler.
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::task::JoinSet;

use crate::providers::in_path;
use crate::{CommandRunner, CommandSpec, CoreError, PrivilegeLevel};

const CACHE_DIR: &str = "/var/cache/pacman/pkg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaintenanceKind {
    OrphanPackages,
    PackageCache,
    FailedServices,
    ConfigDifferences,
}

impl MaintenanceKind {
    pub const ALL: [Self; 4] = [
        Self::OrphanPackages,
        Self::PackageCache,
        Self::FailedServices,
        Self::ConfigDifferences,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenanceAction {
    pub label: String,
    pub command: CommandSpec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenanceItem {
    pub kind: MaintenanceKind,
    pub title: String,
    pub description: String,
    pub actions: Vec<MaintenanceAction>,
}

#[derive(Debug)]
pub struct MaintenanceReport {
    pub kind: MaintenanceKind,
    pub summary: String,
    pub items: Vec<MaintenanceItem>,
    pub error: Option<String>,
}

impl MaintenanceReport {
    fn failed(kind: MaintenanceKind, error: impl ToString) -> Self {
        Self {
            kind,
            summary: "Hata".into(),
            items: Vec::new(),
            error: Some(error.to_string()),
        }
    }
}

#[derive(Clone, Copy)]
pub struct MaintenanceManager {
    timeout: Duration,
}

impl MaintenanceManager {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Her kategori tamamlandıkça bildirilir. Bir kategorinin hatası diğerlerini durdurmaz.
    pub async fn check_all_with(&self, mut on_report: impl FnMut(MaintenanceReport)) {
        let mut tasks = JoinSet::new();
        let mut kinds = HashMap::new();
        for kind in MaintenanceKind::ALL {
            let manager = *self;
            let handle = tasks.spawn(async move {
                match tokio::time::timeout(manager.timeout, manager.check(kind)).await {
                    Ok(Ok(report)) => report,
                    Ok(Err(error)) => MaintenanceReport::failed(kind, error),
                    Err(_) => {
                        MaintenanceReport::failed(kind, "Bakım taraması zaman aşımına uğradı")
                    }
                }
            });
            kinds.insert(handle.id(), kind);
        }
        while let Some(result) = tasks.join_next_with_id().await {
            let report = match result {
                Ok((_, report)) => report,
                Err(error) => match kinds.get(&error.id()) {
                    Some(kind) => MaintenanceReport::failed(*kind, error),
                    None => continue,
                },
            };
            on_report(report);
        }
    }

    pub async fn check_all(&self) -> Vec<MaintenanceReport> {
        let mut reports = Vec::new();
        self.check_all_with(|report| reports.push(report)).await;
        reports.sort_by_key(|report| {
            MaintenanceKind::ALL
                .iter()
                .position(|kind| *kind == report.kind)
        });
        reports
    }

    async fn check(&self, kind: MaintenanceKind) -> Result<MaintenanceReport, CoreError> {
        let runner = CommandRunner::new(self.timeout);
        match kind {
            MaintenanceKind::OrphanPackages => {
                let output = runner.run("pacman", &["-Qtdq"]).await?;
                if output.code != Some(0)
                    && !(output.code == Some(1)
                        && output.stdout.trim().is_empty()
                        && output.stderr.trim().is_empty())
                {
                    return Err(output.into_failure("pacman"));
                }
                let names: Vec<String> = output
                    .stdout
                    .lines()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .collect();
                let items = orphan_items(&names);
                Ok(MaintenanceReport {
                    kind,
                    summary: format!("{} yetim paket", names.len()),
                    items,
                    error: None,
                })
            }
            MaintenanceKind::PackageCache => {
                let total = directory_size(Path::new(CACHE_DIR)).await?;
                let (count, bytes, available) = if in_path("paccache") {
                    // İki sürüm tutulur. -vv tam yolları, -z NUL ayırıcılarını verir.
                    let output = runner
                        .run_ok("paccache", &["-dk2", "-vv", "-z", "-c", CACHE_DIR])
                        .await?;
                    let (count, bytes) = candidate_sizes(&output, Path::new(CACHE_DIR)).await?;
                    (count, bytes, true)
                } else {
                    (0, 0, false)
                };
                let summary = if available && count == 0 {
                    format!("{} · 0 temizlenecek paket (önbellek temiz)", human_bytes(total))
                } else if available {
                    format!(
                        "{} · {} aday · {} geri kazanılabilir",
                        human_bytes(total),
                        count,
                        human_bytes(bytes)
                    )
                } else {
                    format!("{} · paccache bulunamadı", human_bytes(total))
                };
                let actions = if available && count > 0 {
                    vec![action(
                        "Önbelleği temizle",
                        "paccache",
                        PrivilegeLevel::Root,
                        ["-rk2", "-c", CACHE_DIR],
                    )]
                } else {
                    Vec::new()
                };
                let item = MaintenanceItem {
                    kind,
                    title: "Paket önbelleği".into(),
                    description: summary.clone(),
                    actions,
                };
                Ok(MaintenanceReport {
                    kind,
                    summary,
                    items: vec![item],
                    error: None,
                })
            }
            MaintenanceKind::FailedServices => {
                let output = runner
                    .run_ok(
                        "systemctl",
                        &["--failed", "--plain", "--no-legend", "--no-pager"],
                    )
                    .await?;
                let items = failed_units(&output)?;
                Ok(MaintenanceReport {
                    kind,
                    summary: format!("{} başarısız birim", items.len()),
                    items,
                    error: None,
                })
            }
            MaintenanceKind::ConfigDifferences => {
                let (paths, skipped) = config_files(Path::new("/etc")).await?;
                let items = config_items(&paths, in_path("pacdiff"));
                let summary = format!("{} dosya · {} okunamayan dizin", paths.len(), skipped);
                Ok(MaintenanceReport {
                    kind,
                    summary,
                    items,
                    error: None,
                })
            }
        }
    }
}

fn action<I, S>(label: &str, program: &str, privilege: PrivilegeLevel, args: I) -> MaintenanceAction
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    MaintenanceAction {
        label: label.into(),
        command: CommandSpec::new(program, privilege).args(args),
    }
}

fn orphan_items(names: &[String]) -> Vec<MaintenanceItem> {
    if names.is_empty() {
        return Vec::new();
    }
    // Pacman paket adları seçenek olarak yorumlanmamalı.
    let valid: Vec<_> = names
        .iter()
        .filter(|name| {
            !name.starts_with('-')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@._+-".contains(&b))
        })
        .cloned()
        .collect();
    let mut items = Vec::new();
    if valid.len() == names.len() {
        items.push(MaintenanceItem {
            kind: MaintenanceKind::OrphanPackages,
            title: "Tüm yetim paketleri kaldır".into(),
            description: valid.join(", "),
            actions: vec![action(
                "Tümünü kaldır",
                "pacman",
                PrivilegeLevel::Root,
                ["-Rns".to_owned()].into_iter().chain(valid.iter().cloned()),
            )],
        });
    }
    for name in valid {
        items.push(MaintenanceItem {
            kind: MaintenanceKind::OrphanPackages,
            title: name.clone(),
            description: "Başka bir paket tarafından gerektirilmeyen bağımlılık.".into(),
            actions: vec![action(
                "Paketi kaldır",
                "pacman",
                PrivilegeLevel::Root,
                ["-Rns".to_owned(), name],
            )],
        });
    }
    items
}

fn failed_units(output: &str) -> Result<Vec<MaintenanceItem>, CoreError> {
    let mut items = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.split_whitespace();
        let mut unit = fields.next().unwrap_or_default();
        if unit == "●" {
            unit = fields.next().unwrap_or_default();
        }
        let load = fields.next();
        let active = fields.next();
        let sub = fields.next();
        if !unit.contains('.')
            || load.is_none()
            || active.is_none()
            || sub.is_none()
            || unit.starts_with('-')
        {
            return Err(CoreError::Parse {
                provider: "systemctl",
                message: format!("Tanınmayan satır: {line}"),
            });
        }
        let mut actions = vec![action(
            "Günlüğü incele",
            "journalctl",
            PrivilegeLevel::User,
            ["-xeu", unit],
        )];
        if unit.ends_with(".service") {
            actions.push(action(
                "Servisi yeniden başlat",
                "systemctl",
                PrivilegeLevel::Root,
                ["restart", unit],
            ));
        }
        items.push(MaintenanceItem {
            kind: MaintenanceKind::FailedServices,
            title: unit.into(),
            description: format!(
                "{} / {} / {} · {}",
                load.unwrap_or("?"),
                active.unwrap_or("?"),
                sub.unwrap_or("?"),
                fields.collect::<Vec<_>>().join(" ")
            ),
            actions,
        });
    }
    Ok(items)
}

async fn directory_size(path: &Path) -> Result<u64, CoreError> {
    let mut entries = tokio::fs::read_dir(path)
        .await
        .map_err(|source| CoreError::Io {
            path: path.into(),
            source,
        })?;
    let mut total = 0_u64;
    while let Some(entry) = entries.next_entry().await.map_err(|source| CoreError::Io {
        path: path.into(),
        source,
    })? {
        let kind = entry.file_type().await.map_err(|source| CoreError::Io {
            path: entry.path(),
            source,
        })?;
        if kind.is_file() {
            let meta = entry.metadata().await.map_err(|source| CoreError::Io {
                path: entry.path(),
                source,
            })?;
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

async fn candidate_sizes(output: &str, root: &Path) -> Result<(usize, u64), CoreError> {
    let mut count = 0;
    let mut bytes = 0_u64;
    for name in output.split('\0').map(str::trim).filter(|s| !s.is_empty()) {
        if matches!(
            name,
            "==> no candidate packages found for pruning" | "no candidate packages found for pruning"
        ) {
            continue;
        }
        let path = Path::new(name);
        if path.parent() != Some(root) || !name.contains(".pkg.tar") {
            return Err(CoreError::Parse {
                provider: "paccache",
                message: format!("Beklenmeyen aday: {name}"),
            });
        }
        // paccache -vv çıktısına paket imzalarını da ekler.
        // İmzalar alan hesabına dahil edilir, paket sayısına eklenmez.
        if name.ends_with(".sig") {
            continue;
        }
        let meta = tokio::fs::symlink_metadata(path)
            .await
            .map_err(|source| CoreError::Io {
                path: path.into(),
                source,
            })?;
        if !meta.is_file() {
            continue;
        }
        count += 1;
        bytes = bytes.saturating_add(meta.len());
        let signature = PathBuf::from(format!("{name}.sig"));
        match tokio::fs::symlink_metadata(&signature).await {
            Ok(meta) if meta.is_file() => bytes = bytes.saturating_add(meta.len()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(source) => {
                return Err(CoreError::Io {
                    path: signature,
                    source,
                })
            }
        }
    }
    Ok((count, bytes))
}

fn human_bytes(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    if unit == "B" {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {unit}")
    }
}

/// Sembolik bağlara girmez. Okunamayan alt dizinler sayılarak tarama sürdürülür.
async fn config_files(root: &Path) -> Result<(Vec<PathBuf>, usize), CoreError> {
    let mut pending = vec![root.to_owned()];
    let mut found = Vec::new();
    let mut skipped = 0;
    while let Some(dir) = pending.pop() {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(entries) => entries,
            Err(source) if dir == root => return Err(CoreError::Io { path: dir, source }),
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        while let Some(entry) = entries.next_entry().await.map_err(|source| CoreError::Io {
            path: dir.clone(),
            source,
        })? {
            let path = entry.path();
            let kind = match entry.file_type().await {
                Ok(kind) => kind,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext == "pacnew" || ext == "pacsave")
            {
                found.push(path);
            }
        }
        tokio::task::yield_now().await;
    }
    found.sort();
    Ok((found, skipped))
}

fn config_items(paths: &[PathBuf], has_pacdiff: bool) -> Vec<MaintenanceItem> {
    paths.iter().map(|path| {
        let actions = if has_pacdiff {
            vec![action("Yapılandırma farklarını incele", "env", PrivilegeLevel::Root,
                ["DIFFPROG=diff", "pacdiff", "--find"])]
        } else { Vec::new() };
        MaintenanceItem {
            kind: MaintenanceKind::ConfigDifferences, title: path.display().to_string(),
            description: "Paket yöneticisinin bıraktığı yapılandırma dosyası. pacdiff tüm farkları sırayla açar.".into(),
            actions,
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir() -> std::io::Result<PathBuf> {
        let path = std::env::temp_dir().join(format!(
            "arch-helper-maintenance-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path)?;
        Ok(path)
    }

    #[test]
    fn orphan_actions_include_group_and_individual_packages() {
        let names = vec!["linux-headers".to_owned(), "example".to_owned()];
        let items = orphan_items(&names);
        assert_eq!(items.len(), 3);
        assert!(
            matches!(items.first().and_then(|item| item.actions.first()),
            Some(action) if action.command.privilege == PrivilegeLevel::Root
                && action.command.args == ["-Rns", "linux-headers", "example"])
        );
        assert!(orphan_items(&[]).is_empty());
    }

    #[test]
    fn parses_failed_units_and_offers_restart_only_for_services() -> Result<(), CoreError> {
        let items = failed_units("example.service loaded failed failed Example service\nexample.mount loaded failed failed Mount\n")?;
        assert_eq!(items.len(), 2);
        assert!(items.first().is_some_and(|item| item.actions.len() == 2));
        assert!(items.get(1).is_some_and(|item| item.actions.len() == 1));
        assert!(failed_units("unexpected output").is_err());
        Ok(())
    }

    #[tokio::test]
    async fn paccache_no_candidates_is_clean() -> Result<(), CoreError> {
        let root = Path::new(CACHE_DIR);
        for output in [
            "==> no candidate packages found for pruning\n",
            "no candidate packages found for pruning\n",
            "",
        ] {
            assert_eq!(candidate_sizes(output, root).await?, (0, 0));
        }
        assert!(candidate_sizes("unexpected output", root).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn scans_files_without_following_links_and_counts_candidates(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = temp_dir()?;
        let result = async {
            std::fs::create_dir(dir.join("nested"))?;
            std::fs::write(dir.join("nested/config.pacnew"), b"abc")?;
            std::fs::write(dir.join("other.pacsave"), b"old")?;
            std::os::unix::fs::symlink(&dir, dir.join("loop"))?;
            let (files, skipped) = config_files(&dir).await?;
            assert_eq!(files.len(), 2);
            assert_eq!(skipped, 0);
            let package = dir.join("example-1-1-any.pkg.tar.zst");
            std::fs::write(&package, b"12345")?;
            std::fs::write(format!("{}.sig", package.display()), b"12")?;
            let (count, bytes) = candidate_sizes(
                &format!("{}\0{}.sig\0\n", package.display(), package.display()),
                &dir,
            )
            .await?;
            assert_eq!((count, bytes), (1, 7));
            assert_eq!(directory_size(&dir).await?, 10);
            Ok::<(), Box<dyn std::error::Error>>(())
        }
        .await;
        let _ = std::fs::remove_dir_all(dir);
        result
    }

    #[test]
    fn formats_sizes_and_config_actions() {
        assert_eq!(human_bytes(1024), "1.0 KiB");
        let paths = vec![PathBuf::from("/etc/example.conf.pacnew")];
        assert!(config_items(&paths, false)
            .first()
            .is_some_and(|item| item.actions.is_empty()));
        assert!(config_items(&paths, true)
            .first()
            .is_some_and(|item| item.actions.len() == 1));
    }
}
