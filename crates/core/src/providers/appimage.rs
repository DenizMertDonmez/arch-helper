use async_trait::async_trait;

use crate::config::AppImageConfig;
use crate::{CommandSpec, CoreError, PackageProvider, UpdateItem};

pub struct AppImageProvider {
    config: AppImageConfig,
}

impl AppImageProvider {
    pub fn new(config: AppImageConfig) -> Self {
        Self { config }
    }
}

#[async_trait]
impl PackageProvider for AppImageProvider {
    fn name(&self) -> &'static str {
        "appimage"
    }

    fn is_available(&self) -> bool {
        self.config.directory.is_dir()
    }

    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
        Err(CoreError::NotImplemented(self.name()))
    }

    /// AppImage için harici araç yok; indirme mantığı `core` içinde yazılacak.
    fn build_update_command(&self, _items: &[UpdateItem]) -> CommandSpec {
        CommandSpec::noop()
    }
}
