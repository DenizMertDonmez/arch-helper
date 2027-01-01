use std::collections::BTreeMap;
use std::env;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::news::DEFAULT_NEWS_URL;
use crate::{CoreError, PackageSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AurHelper {
    Paru,
    Yay,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub check_timeout_secs: u64,
    pub disabled: Vec<PackageSource>,
    pub aur_helper: Option<AurHelper>,
    pub appimage: AppImageConfig,
    pub news: NewsConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppImageConfig {
    pub directory: PathBuf,
    /// AppImage adı -> GitHub "sahip/repo"
    pub repos: BTreeMap<String, String>,
    /// İndirme öncesi GitHub SHA-256 özeti veya `.sig`/`.asc` imza doğrulaması.
    pub verify: bool,
    /// Güncellemede eski dosyayı `<dosya>.bak` olarak sakla.
    pub backup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewsConfig {
    pub enabled: bool,
    pub url: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            check_timeout_secs: 60,
            disabled: Vec::new(),
            aur_helper: None,
            appimage: AppImageConfig::default(),
            news: NewsConfig::default(),
        }
    }
}

impl Default for AppImageConfig {
    fn default() -> Self {
        Self {
            directory: PathBuf::from("~/Applications"),
            repos: BTreeMap::new(),
            verify: true,
            backup: true,
        }
    }
}

impl Default for NewsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            url: DEFAULT_NEWS_URL.to_owned(),
        }
    }
}

impl Config {
    /// `$XDG_CONFIG_HOME` veya `~/.config` altındaki dosyanın yolu.
    pub fn default_path() -> Result<PathBuf, CoreError> {
        let base = match env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
            Some(path) if path.is_absolute() => path,
            _ => home_dir()?.join(".config"),
        };
        Ok(base.join("arch-helper").join("config.toml"))
    }

    pub fn load() -> Result<Self, CoreError> {
        Self::load_from(&Self::default_path()?)
    }

    /// Dosya yoksa varsayılanlar kullanılır; bozuksa hata döner.
    pub fn load_from(path: &Path) -> Result<Self, CoreError> {
        let mut config = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|source| CoreError::ConfigParse {
                path: path.to_path_buf(),
                source: Box::new(source),
            })?,
            Err(error) if error.kind() == ErrorKind::NotFound => Self::default(),
            Err(source) => {
                return Err(CoreError::Io {
                    path: path.to_path_buf(),
                    source,
                })
            }
        };
        config.validate()?;
        if let Ok(rest) = config.appimage.directory.strip_prefix("~") {
            config.appimage.directory = home_dir()?.join(rest);
        }
        Ok(config)
    }

    fn validate(&self) -> Result<(), CoreError> {
        if self.check_timeout_secs == 0 {
            return Err(CoreError::InvalidConfig(
                "check_timeout_secs 0 olamaz".into(),
            ));
        }
        for (app, repo) in &self.appimage.repos {
            let valid = repo.split_once('/').is_some_and(|(owner, name)| {
                !owner.is_empty() && !name.is_empty() && !name.contains('/')
            });
            if !valid {
                return Err(CoreError::InvalidConfig(format!(
                    "{app}: repo \"sahip/repo\" biçiminde olmalı, bulunan: {repo}"
                )));
            }
        }
        let news_url_valid = self.news.url.starts_with("https://")
            && self.news.url.len() > "https://".len()
            && !self
                .news
                .url
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace());
        if !news_url_valid {
            return Err(CoreError::InvalidConfig(format!(
                "news.url https:// ile başlayan geçerli bir adres olmalı, bulunan: {}",
                self.news.url
            )));
        }
        Ok(())
    }
}

fn home_dir() -> Result<PathBuf, CoreError> {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or(CoreError::HomeDirNotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_is_valid() {
        let config: Config = toml::from_str(include_str!("../../../config.example.toml")).unwrap();
        assert!(config.appimage.verify);
        assert!(config.appimage.backup);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn news_defaults_and_url_validation() {
        let mut config = Config::default();
        assert!(config.news.enabled);
        assert_eq!(config.news.url, DEFAULT_NEWS_URL);
        assert!(config.validate().is_ok());
        config.news.url = "http://example.org/feed".into();
        assert!(matches!(
            config.validate(),
            Err(CoreError::InvalidConfig(_))
        ));
        config.news.url = "https://example.org/feed with space".into();
        assert!(config.validate().is_err());
        config.news.url = "https://".into();
        assert!(config.validate().is_err());
    }
}
