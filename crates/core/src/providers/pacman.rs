use std::time::Duration;

use async_trait::async_trait;

use super::{ids_for, in_path, parse_arrow_line, parse_lines};
use crate::command::{CommandOutput, CommandRunner};
use crate::{CommandSpec, CoreError, PackageProvider, PackageSource, PrivilegeLevel, UpdateItem};

pub struct PacmanProvider {
    runner: CommandRunner,
}

impl PacmanProvider {
    pub fn new(timeout: Duration) -> Self {
        Self {
            runner: CommandRunner::new(timeout),
        }
    }
}

/// `checkupdates` çıkış kodu 2: güncelleme yok.
fn interpret(output: CommandOutput) -> Result<Vec<UpdateItem>, CoreError> {
    match output.code {
        Some(0) => parse_lines("pacman", &output.stdout, |line| {
            parse_arrow_line(line, PackageSource::Pacman)
        }),
        Some(2) => Ok(Vec::new()),
        _ => Err(output.into_failure("checkupdates")),
    }
}

#[async_trait]
impl PackageProvider for PacmanProvider {
    fn name(&self) -> &'static str {
        "pacman"
    }

    /// `checkupdates`, `pacman-contrib` paketinden gelir.
    fn is_available(&self) -> bool {
        in_path("pacman") && in_path("checkupdates")
    }

    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
        interpret(self.runner.run("checkupdates", &["--nocolor"]).await?)
    }

    /// Arch kısmi yükseltmeyi desteklemez: seçim ne olursa olsun tam `-Syu`.
    fn build_update_command(&self, items: &[UpdateItem]) -> CommandSpec {
        if ids_for(items, PackageSource::Pacman).is_empty() {
            return CommandSpec::noop();
        }
        CommandSpec::new("pacman", PrivilegeLevel::Root).args(["-Syu"])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(code: i32, stdout: &str) -> CommandOutput {
        CommandOutput {
            code: Some(code),
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }

    #[test]
    fn parses_updates_and_skips_ignored() {
        let items = interpret(output(
            0,
            "linux 6.11.1.arch1-1 -> 6.11.2.arch1-1\n\
             gtk4 1:4.16.2-1 -> 1:4.16.3-1\n\
             nvidia 560.35-1 -> 565.57-1 [ignored]\n",
        ))
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].id, "gtk4");
        assert_eq!(items[1].current_version.as_deref(), Some("1:4.16.2-1"));
        assert_eq!(items[1].new_version.as_deref(), Some("1:4.16.3-1"));
    }

    #[test]
    fn exit_code_two_means_up_to_date() {
        assert!(interpret(output(2, "")).unwrap().is_empty());
    }

    #[test]
    fn exit_code_one_is_failure() {
        let result = interpret(output(1, ""));
        assert!(matches!(result, Err(CoreError::CommandFailed { .. })));
    }

    #[test]
    fn unknown_format_is_not_reported_as_up_to_date() {
        let result = interpret(output(0, "beklenmeyen bir satır\n"));
        assert!(matches!(result, Err(CoreError::Parse { .. })));
    }
}
