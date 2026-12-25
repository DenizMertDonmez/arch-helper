use std::time::Duration;

use async_trait::async_trait;

use super::{ids_for, in_path, parse_arrow_line, parse_lines, Line};
use crate::command::{CommandOutput, CommandRunner};
use crate::{
    AurHelper, CommandSpec, CoreError, PackageProvider, PackageSource, PrivilegeLevel, UpdateItem,
};

pub struct AurProvider {
    helper: Option<&'static str>,
    runner: CommandRunner,
}

impl AurProvider {
    pub fn new(preferred: Option<AurHelper>, timeout: Duration) -> Self {
        let candidates: &[&'static str] = match preferred {
            Some(AurHelper::Paru) => &["paru"],
            Some(AurHelper::Yay) => &["yay"],
            None => &["paru", "yay"],
        };
        Self {
            helper: candidates.iter().copied().find(|name| in_path(name)),
            runner: CommandRunner::new(timeout),
        }
    }
}

/// pacman geleneği: güncelleme yoksa `-Qu` sessizce 1 ile çıkar.
fn interpret(helper: &str, output: CommandOutput) -> Result<Vec<UpdateItem>, CoreError> {
    let only_warnings = output
        .stderr
        .lines()
        .all(|line| line.trim().is_empty() || line.starts_with("warning:"));
    match output.code {
        Some(1) if output.stdout.trim().is_empty() && only_warnings => Ok(Vec::new()),
        Some(0) => parse_lines("aur", &output.stdout, |line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("::") || trimmed.starts_with("->") {
                Line::Skip
            } else {
                parse_arrow_line(line, PackageSource::Aur)
            }
        }),
        _ => Err(output.into_failure(helper)),
    }
}

#[async_trait]
impl PackageProvider for AurProvider {
    fn name(&self) -> &'static str {
        "aur"
    }

    fn is_available(&self) -> bool {
        self.helper.is_some()
    }

    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
        let Some(helper) = self.helper else {
            return Ok(Vec::new());
        };
        let output = self.runner.run(helper, &["-Qua", "--color", "never"]).await?;
        interpret(helper, output)
    }

    /// AUR yardımcıları root olarak çalıştırılmamalıdır.
    fn build_update_command(&self, items: &[UpdateItem]) -> CommandSpec {
        let ids = ids_for(items, PackageSource::Aur);
        match self.helper {
            Some(helper) if !ids.is_empty() => {
                CommandSpec::new(helper, PrivilegeLevel::ToolManaged)
                    .args(["-S", "--needed"])
                    .args(ids)
            }
            _ => CommandSpec::noop(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
        CommandOutput {
            code: Some(code),
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn parses_helper_output() {
        let stdout = ":: Looking for AUR updates...\n\
            visual-studio-code-bin   1.94.2-1 -> 1.95.0-1\n\
            neovim-git r100.abc-1 -> latest-commit\n\
            spotify 1:1.2.47-1 -> 1:1.2.48-1 [ignored]\n";
        let items = interpret("paru", output(0, stdout, "")).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "visual-studio-code-bin");
        assert_eq!(items[1].new_version.as_deref(), Some("latest-commit"));
    }

    #[test]
    fn silent_exit_one_means_up_to_date() {
        assert!(interpret("yay", output(1, "", "")).unwrap().is_empty());
        let warned = output(1, "", "warning: foo: local is newer\n");
        assert!(interpret("yay", warned).unwrap().is_empty());
    }

    #[test]
    fn exit_one_with_error_is_failure() {
        let result = interpret("paru", output(1, "", "error: could not reach AUR\n"));
        assert!(matches!(result, Err(CoreError::CommandFailed { .. })));
    }
}
