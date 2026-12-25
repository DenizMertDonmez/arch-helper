use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;

use super::{ids_for, in_path, parse_lines, Line};
use crate::command::CommandRunner;
use crate::{CommandSpec, CoreError, PackageProvider, PackageSource, PrivilegeLevel, UpdateItem};

pub struct SnapProvider {
    runner: CommandRunner,
}

impl SnapProvider {
    pub fn new(timeout: Duration) -> Self {
        Self {
            runner: CommandRunner::new(timeout),
        }
    }
}

/// `snap list` ve `snap refresh --list`: ilk üç sütun Name, Version, Rev.
fn parse_row(line: &str) -> Line {
    if line.trim() == "All snaps up to date." {
        return Line::Skip;
    }
    let mut fields = line.split_whitespace();
    match (fields.next(), fields.next(), fields.next()) {
        (Some("Name"), Some("Version"), _) => Line::Skip,
        // Yerel kurulan snap'lerde revizyon "x1" biçimindedir.
        (Some(name), Some(version), Some(rev))
            if rev.trim_start_matches('x').parse::<u32>().is_ok() =>
        {
            Line::Item(UpdateItem {
                name: name.to_owned(),
                id: name.to_owned(),
                source: PackageSource::Snap,
                current_version: None,
                new_version: Some(version.to_owned()),
            })
        }
        _ => Line::Unknown,
    }
}

fn parse_updates(refresh: &str, installed: &str) -> Result<Vec<UpdateItem>, CoreError> {
    let current: HashMap<String, Option<String>> = parse_lines("snap", installed, parse_row)?
        .into_iter()
        .map(|item| (item.id, item.new_version))
        .collect();
    let mut items = parse_lines("snap", refresh, parse_row)?;
    for item in &mut items {
        item.current_version = current.get(&item.id).cloned().flatten();
    }
    Ok(items)
}

#[async_trait]
impl PackageProvider for SnapProvider {
    fn name(&self) -> &'static str {
        "snap"
    }

    fn is_available(&self) -> bool {
        in_path("snap")
    }

    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
        let (refresh, installed) = tokio::try_join!(
            self.runner.run_ok("snap", &["refresh", "--list"]),
            self.runner.run_ok("snap", &["list"]),
        )?;
        parse_updates(&refresh, &installed)
    }

    /// Boş listede komut üretilmez; aksi halde her şey güncellenirdi.
    fn build_update_command(&self, items: &[UpdateItem]) -> CommandSpec {
        let ids = ids_for(items, PackageSource::Snap);
        if ids.is_empty() {
            return CommandSpec::noop();
        }
        CommandSpec::new("snap", PrivilegeLevel::Root)
            .args(["refresh"])
            .args(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLED: &str = "\
Name     Version  Rev   Tracking       Publisher   Notes
core22   20240904 1663  latest/stable  canonical** base
firefox  131.0-1  5134  latest/stable  mozilla**   -
";

    #[test]
    fn parses_refresh_table() {
        let refresh = "\
Name     Version  Rev   Size   Publisher  Notes
firefox  132.0-1  5187  287MB  mozilla**  -
";
        let items = parse_updates(refresh, INSTALLED).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "firefox");
        assert_eq!(items[0].current_version.as_deref(), Some("131.0-1"));
        assert_eq!(items[0].new_version.as_deref(), Some("132.0-1"));
    }

    #[test]
    fn up_to_date_message_or_empty_output() {
        assert!(parse_updates("", INSTALLED).unwrap().is_empty());
        let message = "All snaps up to date.\n";
        assert!(parse_updates(message, INSTALLED).unwrap().is_empty());
    }
}
