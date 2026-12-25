//! Geçici duman testi: Ratatui arayüzü sonraki adımlarda eklenecek.

use arch_helper_core::{Config, CoreError, ProviderStatus, UpdateManager};

#[tokio::main]
async fn main() -> Result<(), CoreError> {
    let config = Config::load()?;
    let manager = UpdateManager::new(&config);

    manager
        .check_all_with(|report| match report.status {
            ProviderStatus::Checked(items) => {
                println!("{}: {} güncelleme", report.provider, items.len());
                for item in items {
                    let old = item.current_version.as_deref().unwrap_or("?");
                    let new = item.new_version.as_deref().unwrap_or("?");
                    println!("  {} {old} -> {new}", item.name);
                }
            }
            ProviderStatus::Unavailable => println!("{}: atlandı", report.provider),
            ProviderStatus::Failed(error) => println!("{}: {error}", report.provider),
        })
        .await;

    Ok(())
}
