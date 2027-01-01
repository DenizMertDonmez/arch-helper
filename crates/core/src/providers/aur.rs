use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;

use super::{ids_for, in_path, parse_arrow_line, parse_lines, Line};
use crate::command::{CommandOutput, CommandRunner};
use crate::{
    AurHelper, CommandSpec, CoreError, PackageProvider, PackageSource, PrivilegeLevel, UpdateItem,
};

const MAX_DIFF_LINES: usize = 400;
const MAX_DIFF_CHARS: usize = 40_000;
const TRUNCATED_NOTE: &str = "… (fark kısaltıldı)";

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

    /// AUR git deposunun son commit'indeki betik dosyası değişikliklerini getirir.
    pub async fn script_diff(&self, package: &str) -> Result<String, CoreError> {
        if !valid_package_name(package) {
            return Err(CoreError::InvalidConfig(format!(
                "geçersiz AUR paket adı: {package}"
            )));
        }
        let dir = TempDir::create()?;
        let dir_path = dir.path().to_str().ok_or_else(|| CoreError::Parse {
            provider: "aur",
            message: "geçici dizin yolu UTF-8 değil".into(),
        })?;
        let url = format!("https://aur.archlinux.org/{package}.git");
        self.runner
            .run_ok(
                "git",
                &[
                    "-c",
                    "core.pager=cat",
                    "clone",
                    "--quiet",
                    "--depth",
                    "2",
                    "--single-branch",
                    "--no-tags",
                    "--no-checkout",
                    "--",
                    &url,
                    dir_path,
                ],
            )
            .await?;
        let output = self
            .runner
            .run_ok(
                "git",
                &[
                    "-C",
                    dir_path,
                    "-c",
                    "core.pager=cat",
                    "diff-tree",
                    "--root",
                    "-r",
                    "-p",
                    "--no-commit-id",
                    "--no-color",
                    "--no-ext-diff",
                    "--no-textconv",
                    "HEAD",
                ],
            )
            .await?;
        Ok(format_script_diff(&output))
    }
}

fn valid_package_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"@._+-".contains(&byte))
}

fn diff_path(header: &str) -> Option<String> {
    let rest = header.strip_prefix("diff --git ")?;
    let (_, path) = rest.rsplit_once(" b/")?;
    let path = path.trim_matches('"').trim();
    if path.is_empty() {
        None
    } else {
        Some(path.to_owned())
    }
}

fn is_script_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name == "PKGBUILD" {
        return true;
    }
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    [
        "install", "sh", "bash", "zsh", "py", "pl", "rb", "patch", "diff",
    ]
    .iter()
    .any(|candidate| extension.eq_ignore_ascii_case(candidate))
}

fn sanitize_line(line: &str) -> String {
    line.chars()
        .map(|ch| {
            if ch == '\t' || ch.is_control() {
                ' '
            } else {
                ch
            }
        })
        .collect()
}

fn limit_diff(text: &str) -> String {
    let mut output = String::new();
    let mut truncated = false;
    for (index, line) in text.lines().enumerate() {
        if index >= MAX_DIFF_LINES || output.len() + line.len() > MAX_DIFF_CHARS {
            truncated = true;
            break;
        }
        if index > 0 {
            output.push('\n');
        }
        output.push_str(line);
    }
    if truncated {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(TRUNCATED_NOTE);
    }
    output
}

fn format_script_diff(raw: &str) -> String {
    let mut sections: Vec<(Option<String>, Vec<&str>)> = Vec::new();
    for line in raw.lines() {
        if line.starts_with("diff --git ") {
            sections.push((diff_path(line), vec![line]));
        } else if let Some((_, lines)) = sections.last_mut() {
            lines.push(line);
        }
    }
    let selected: Vec<String> = sections
        .into_iter()
        .filter(|(path, _)| path.as_deref().is_some_and(is_script_file))
        .map(|(_, lines)| {
            lines
                .into_iter()
                .map(sanitize_line)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    if selected.is_empty() {
        return "Değişen betik dosyası yok.".into();
    }
    limit_diff(&selected.join("\n"))
}

struct TempDir(PathBuf);

impl TempDir {
    fn create() -> Result<Self, CoreError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        for _ in 0..32 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default();
            let counter = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!(
                "arch-helper-aur-{}-{nanos}-{counter}",
                std::process::id()
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    match std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)) {
                        Ok(()) => return Ok(Self(path)),
                        Err(source) => {
                            let _ = std::fs::remove_dir_all(&path);
                            return Err(CoreError::Io { path, source });
                        }
                    }
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(source) => return Err(CoreError::Io { path, source }),
            }
        }
        Err(CoreError::Io {
            path: base,
            source: std::io::Error::other("geçici dizin oluşturulamadı"),
        })
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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
        let output = self
            .runner
            .run(helper, &["-Qua", "--color", "never"])
            .await?;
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

    async fn preview_diff(&self, item: &UpdateItem) -> Result<Option<String>, CoreError> {
        if item.source != PackageSource::Aur {
            return Ok(None);
        }
        self.script_diff(&item.id).await.map(Some)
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

    #[test]
    fn validates_aur_package_names() {
        for valid in ["visual-studio-code-bin", "foo_bar", "pkg@1.2+git", "a"] {
            assert!(valid_package_name(valid), "{valid} geçerli olmalı");
        }
        for invalid in ["", "-pkg", "../pkg", "a/b", "pkg name", ".hidden", "a\nb"] {
            assert!(!valid_package_name(invalid), "{invalid} geçersiz olmalı");
        }
    }

    #[test]
    fn filters_and_sanitizes_script_diff() {
        let raw = r#"diff --git a/.SRCINFO b/.SRCINFO
--- a/.SRCINFO
+++ b/.SRCINFO
@@ -1 +1 @@
-pkgver=1
+pkgver=2
diff --git a/PKGBUILD b/PKGBUILD
--- a/PKGBUILD
+++ b/PKGBUILD
@@ -1 +1 @@
-pkgver=1
+pkgver=2
diff --git a/app.install b/app.install
--- a/app.install
+++ b/app.install
@@ -1 +1 @@
-post_install() { echo old; }
+post_install() { echo ESC_SEQ[31mnew; }
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -1 +1 @@
-old
+new
"#
        .replace("ESC_SEQ", "\u{1b}");
        let diff = format_script_diff(&raw);
        assert!(diff.contains("diff --git a/PKGBUILD b/PKGBUILD"));
        assert!(diff.contains("diff --git a/app.install b/app.install"));
        assert!(!diff.contains(".SRCINFO"));
        assert!(!diff.contains("README.md"));
        assert!(!diff.contains('\u{1b}'));
        assert_eq!(format_script_diff(""), "Değişen betik dosyası yok.");
        let mut big = String::from("diff --git a/PKGBUILD b/PKGBUILD\n");
        for line in 0..500 {
            big.push_str(&format!("+line {line}\n"));
        }
        assert!(format_script_diff(&big).contains("fark kısaltıldı"));
    }

    #[tokio::test]
    async fn rejects_invalid_package_before_running_git() {
        let provider = AurProvider::new(None, Duration::from_secs(5));
        for name in ["", "-pkg", "../pkg", "a/b", "pkg name"] {
            assert!(matches!(
                provider.script_diff(name).await,
                Err(CoreError::InvalidConfig(_))
            ));
        }
    }
}
