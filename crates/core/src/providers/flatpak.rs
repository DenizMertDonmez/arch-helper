use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use async_trait::async_trait;

use super::{ids_for, in_path, parse_lines, Line};
use crate::command::CommandRunner;
use crate::{CommandSpec, CoreError, PackageProvider, PackageSource, PrivilegeLevel, UpdateItem};

pub struct FlatpakProvider {
    runner: CommandRunner,
}

impl FlatpakProvider {
    pub fn new(timeout: Duration) -> Self {
        Self {
            runner: CommandRunner::new(timeout),
        }
    }
}

/// Sütunlar: application, branch, version, name (sekmeyle ayrılır).
/// Kimlik `uygulama//dal` olur; aynı runtime'ın birden çok dalı kurulu olabilir.
fn parse_row(line: &str) -> Line {
    let fields: Vec<&str> = line.split('\t').map(str::trim).collect();
    let (app, branch) = match fields.as_slice() {
        [app, branch, ..] if app.contains('.') && !app.contains(' ') && !branch.is_empty() => {
            (*app, *branch)
        }
        _ => return Line::Unknown,
    };
    let field = |index: usize| fields.get(index).copied().filter(|v| !v.is_empty());
    Line::Item(UpdateItem {
        name: field(3).unwrap_or(app).to_owned(),
        id: format!("{app}//{branch}"),
        source: PackageSource::Flatpak,
        current_version: None,
        new_version: field(2).map(str::to_owned),
    })
}

fn parse_updates(remote: &str, installed: &str) -> Result<Vec<UpdateItem>, CoreError> {
    let current: HashMap<String, Option<String>> = parse_lines("flatpak", installed, parse_row)?
        .into_iter()
        .map(|item| (item.id, item.new_version))
        .collect();
    let mut seen = BTreeSet::new();
    let mut items = parse_lines("flatpak", remote, parse_row)?;
    // Sistem ve kullanıcı kurulumları aynı satırı iki kez verebilir.
    items.retain(|item| seen.insert(item.id.clone()));
    for item in &mut items {
        item.current_version = current.get(&item.id).cloned().flatten();
    }
    Ok(items)
}

#[async_trait]
impl PackageProvider for FlatpakProvider {
    fn name(&self) -> &'static str {
        "flatpak"
    }

    fn is_available(&self) -> bool {
        in_path("flatpak")
    }

    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
        const COLUMNS: &str = "--columns=application,branch,version,name";
        let (remote, installed) = tokio::try_join!(
            self.runner
                .run_ok("flatpak", &["remote-ls", "--updates", COLUMNS]),
            self.runner.run_ok("flatpak", &["list", COLUMNS]),
        )?;
        parse_updates(&remote, &installed)
    }

    /// Boş listede komut üretilmez; aksi halde her şey güncellenirdi.
    fn build_update_command(&self, items: &[UpdateItem]) -> CommandSpec {
        let ids = ids_for(items, PackageSource::Flatpak);
        if ids.is_empty() {
            return CommandSpec::noop();
        }
        CommandSpec::new("flatpak", PrivilegeLevel::ToolManaged)
            .args(["update"])
            .args(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLED: &str = "org.mozilla.firefox\tstable\t131.0\tFirefox\n\
        org.freedesktop.Platform\t23.08\t\tFreedesktop Platform\n";

    #[test]
    fn joins_remote_updates_with_installed_versions() {
        let remote = "org.mozilla.firefox\tstable\t132.0\tFirefox\n\
            org.freedesktop.Platform\t23.08\t\tFreedesktop Platform\n\
            org.mozilla.firefox\tstable\t132.0\tFirefox\n";
        let items = parse_updates(remote, INSTALLED).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "org.mozilla.firefox//stable");
        assert_eq!(items[0].current_version.as_deref(), Some("131.0"));
        assert_eq!(items[0].new_version.as_deref(), Some("132.0"));
        assert_eq!(items[1].name, "Freedesktop Platform");
        assert_eq!(items[1].new_version, None);
    }

    #[test]
    fn empty_output_means_up_to_date() {
        assert!(parse_updates("", INSTALLED).unwrap().is_empty());
    }

    #[test]
    fn garbage_is_an_error() {
        let result = parse_updates("something went wrong\n", "");
        assert!(matches!(result, Err(CoreError::Parse { .. })));
    }
}
