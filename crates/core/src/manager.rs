use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;

use crate::providers::{
    AppImageProvider, AurProvider, FlatpakProvider, PacmanProvider, SnapProvider,
};
use crate::{Config, CoreError, PackageProvider, PackageSource, UpdateItem};

#[derive(Debug)]
pub enum ProviderStatus {
    /// Denetim başarılı; liste boşsa sistem güncel.
    Checked(Vec<UpdateItem>),
    Unavailable,
    Failed(CoreError),
}

#[derive(Debug)]
pub struct ProviderReport {
    pub provider: &'static str,
    pub status: ProviderStatus,
}

pub struct UpdateManager {
    providers: Vec<Arc<dyn PackageProvider>>,
    timeout: Duration,
}

impl UpdateManager {
    pub fn new(config: &Config) -> Self {
        use PackageSource as S;

        let limit = Duration::from_secs(config.check_timeout_secs);

        let all: [(S, Arc<dyn PackageProvider>); 5] = [
            (S::Pacman, Arc::new(PacmanProvider::new(limit))),
            (S::Aur, Arc::new(AurProvider::new(config.aur_helper, limit))),
            (S::Flatpak, Arc::new(FlatpakProvider::new(limit))),
            (S::Snap, Arc::new(SnapProvider::new(limit))),
            (
                S::AppImage,
                Arc::new(AppImageProvider::new(config.appimage.clone())),
            ),
        ];
        let providers = all
            .into_iter()
            .filter(|(source, _)| !config.disabled.contains(source))
            .map(|(_, provider)| provider)
            .collect();

        // Komut zaman aşımı önce dolsun; bu yalnızca güvenlik ağıdır.
        Self::with_providers(providers, limit.saturating_add(Duration::from_secs(5)))
    }

    pub fn with_providers(providers: Vec<Arc<dyn PackageProvider>>, timeout: Duration) -> Self {
        Self { providers, timeout }
    }

    pub fn providers(&self) -> &[Arc<dyn PackageProvider>] {
        &self.providers
    }

    /// Tüm sonuçları sağlayıcı sırasıyla döndürür.
    pub async fn check_all(&self) -> Vec<ProviderReport> {
        let mut reports = Vec::with_capacity(self.providers.len());
        self.check_all_with(|report| reports.push(report)).await;
        reports.sort_by_key(|report| {
            self.providers
                .iter()
                .position(|p| p.name() == report.provider)
        });
        reports
    }

    /// Paralel denetler ve her sonucu gelir gelmez bildirir (TUI için).
    /// Bu future iptal edilirse kalan görevler de iptal edilir.
    pub async fn check_all_with(&self, mut on_report: impl FnMut(ProviderReport)) {
        let mut tasks = JoinSet::new();
        let mut names = HashMap::new();

        for provider in &self.providers {
            let name = provider.name();
            let handle = tasks.spawn(check_one(Arc::clone(provider), self.timeout));
            names.insert(handle.id(), name);
        }

        while let Some(joined) = tasks.join_next_with_id().await {
            let report = match joined {
                Ok((_, report)) => report,
                Err(error) => {
                    let provider = names.get(&error.id()).copied().unwrap_or("bilinmeyen");
                    ProviderReport {
                        provider,
                        status: ProviderStatus::Failed(CoreError::TaskFailed {
                            provider,
                            message: error.to_string(),
                        }),
                    }
                }
            };
            on_report(report);
        }
    }
}

async fn check_one(provider: Arc<dyn PackageProvider>, limit: Duration) -> ProviderReport {
    let name = provider.name();
    let status = if provider.is_available() {
        match tokio::time::timeout(limit, provider.check_updates()).await {
            Ok(Ok(items)) => ProviderStatus::Checked(items),
            Ok(Err(error)) => ProviderStatus::Failed(error),
            Err(_) => ProviderStatus::Failed(CoreError::Timeout {
                provider: name,
                secs: limit.as_secs(),
            }),
        }
    } else {
        ProviderStatus::Unavailable
    };
    ProviderReport {
        provider: name,
        status,
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use tokio::time::Instant;

    use super::*;
    use crate::CommandSpec;

    struct Fake(&'static str, u64);

    #[async_trait]
    impl PackageProvider for Fake {
        fn name(&self) -> &'static str {
            self.0
        }
        fn is_available(&self) -> bool {
            true
        }
        async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
            tokio::time::sleep(Duration::from_secs(self.1)).await;
            Ok(Vec::new())
        }
        fn build_update_command(&self, _: &[UpdateItem]) -> CommandSpec {
            CommandSpec::noop()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn runs_in_parallel_and_isolates_timeouts() {
        let manager = UpdateManager::with_providers(
            vec![
                Arc::new(Fake("a", 4)),
                Arc::new(Fake("b", 4)),
                Arc::new(Fake("slow", 60)),
            ],
            Duration::from_secs(5),
        );
        let start = Instant::now();
        let reports = manager.check_all().await;

        assert!(start.elapsed() < Duration::from_secs(6));
        assert!(matches!(reports[0].status, ProviderStatus::Checked(_)));
        assert!(matches!(reports[1].status, ProviderStatus::Checked(_)));
        assert!(matches!(reports[2].status, ProviderStatus::Failed(_)));
    }
}
