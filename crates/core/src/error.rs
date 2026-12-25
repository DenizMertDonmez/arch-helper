use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("{path} okunamadı: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{path} ayrıştırılamadı: {source}")]
    ConfigParse {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },

    #[error("geçersiz yapılandırma: {0}")]
    InvalidConfig(String),

    #[error("HOME ortam değişkeni bulunamadı")]
    HomeDirNotFound,

    #[error("{program} başlatılamadı: {source}")]
    CommandSpawn {
        program: String,
        #[source]
        source: std::io::Error,
    },

    #[error("{program} başarısız oldu (çıkış kodu: {code:?}): {stderr}")]
    CommandFailed {
        program: String,
        code: Option<i32>,
        stderr: String,
    },

    #[error("{provider} çıktısı ayrıştırılamadı: {message}")]
    Parse {
        provider: &'static str,
        message: String,
    },

    #[error("{provider} {secs} saniyede yanıt vermedi")]
    Timeout { provider: &'static str, secs: u64 },

    #[error("{provider} görevi çöktü: {message}")]
    TaskFailed {
        provider: &'static str,
        message: String,
    },

    #[error("{0} sağlayıcısı henüz yazılmadı")]
    NotImplemented(&'static str),
}
