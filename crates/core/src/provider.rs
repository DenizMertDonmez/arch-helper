use async_trait::async_trait;

use crate::{CommandSpec, CoreError, UpdateItem};

/// `dyn PackageProvider` kullanılabilsin diye `async_trait` ile tanımlanır.
#[async_trait]
pub trait PackageProvider: Send + Sync {
    fn name(&self) -> &'static str;

    fn is_available(&self) -> bool;

    /// Alt süreç açan uygulamalar `kill_on_drop(true)` kullanmalıdır;
    /// aksi halde zaman aşımında süreç arkada çalışmaya devam eder.
    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError>;

    fn build_update_command(&self, items: &[UpdateItem]) -> CommandSpec;

    /// Sağlayıcının paket için bildirebildiği kaynak bilgisi.
    fn item_origin(&self, _item: &UpdateItem) -> Option<String> {
        None
    }

    /// Güncelleme öncesi gösterilebilecek değişiklik farkı (varsa).
    async fn preview_diff(&self, _item: &UpdateItem) -> Result<Option<String>, CoreError> {
        Ok(None)
    }
}
