//! Kabuk kullanmadan, zaman aşımlı alt süreç çalıştırıcı.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::CoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Süreç bir sinyalle sonlandıysa `None`.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn into_failure(self, program: &str) -> CoreError {
        // Bazı araçlar hatayı stdout'a yazar.
        let message = if self.stderr.trim().is_empty() {
            self.stdout
        } else {
            self.stderr
        };
        CoreError::CommandFailed {
            program: program.to_owned(),
            code: self.code,
            stderr: message.trim().to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CommandRunner {
    timeout: Duration,
}

impl CommandRunner {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Çıkış kodunu yorumlamadan döndürür.
    pub async fn run(
        &self,
        program: &'static str,
        args: &[&str],
    ) -> Result<CommandOutput, CoreError> {
        let mut command = Command::new(program);
        command
            .args(args)
            // Ayrıştırıcılar çevrilmemiş çıktı bekler.
            .env("LC_ALL", "C.UTF-8")
            .env("LANGUAGE", "C")
            // Girdi bekleyen araç TUI'yi kilitlemesin.
            .stdin(Stdio::null())
            .kill_on_drop(true);

        let output = tokio::time::timeout(self.timeout, command.output())
            .await
            .map_err(|_| CoreError::Timeout {
                provider: program,
                secs: self.timeout.as_secs(),
            })?
            .map_err(|source| CoreError::CommandSpawn {
                program: program.to_owned(),
                source,
            })?;

        Ok(CommandOutput {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    /// Yalnızca çıkış kodu 0 ise stdout döndürür.
    pub async fn run_ok(
        &self,
        program: &'static str,
        args: &[&str],
    ) -> Result<String, CoreError> {
        let output = self.run(program, args).await?;
        if output.code == Some(0) {
            Ok(output.stdout)
        } else {
            Err(output.into_failure(program))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(ms: u64) -> CommandRunner {
        CommandRunner::new(Duration::from_millis(ms))
    }

    #[tokio::test]
    async fn captures_streams_and_exit_code() {
        let out = runner(5000)
            .run("sh", &["-c", "echo out; echo err >&2; exit 3"])
            .await
            .unwrap();
        assert_eq!(out.code, Some(3));
        assert_eq!(out.stdout, "out\n");
        assert_eq!(out.stderr, "err\n");
    }

    #[tokio::test]
    async fn non_zero_exit_is_error() {
        let result = runner(5000).run_ok("sh", &["-c", "exit 1"]).await;
        assert!(matches!(result, Err(CoreError::CommandFailed { code: Some(1), .. })));
    }

    #[tokio::test]
    async fn times_out() {
        let result = runner(50).run("sh", &["-c", "exec sleep 5"]).await;
        assert!(matches!(result, Err(CoreError::Timeout { .. })));
    }

    #[tokio::test]
    async fn missing_program_is_spawn_error() {
        let result = runner(5000).run("arch-helper-yok", &[]).await;
        assert!(matches!(result, Err(CoreError::CommandSpawn { .. })));
    }
}
