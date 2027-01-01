pub mod command;
pub mod config;
pub mod error;
pub mod maintenance;
pub mod manager;
pub mod models;
pub mod news;
pub mod provider;
pub mod providers;

pub use command::{CommandOutput, CommandRunner};
pub use config::{AurHelper, Config, NewsConfig};
pub use error::CoreError;
pub use manager::{ProviderReport, ProviderStatus, UpdateManager};
pub use models::{CommandSpec, PackageSource, PrivilegeLevel, UpdateItem};
pub use news::{NewsChecker, NewsItem, DEFAULT_NEWS_URL};
pub use provider::PackageProvider;

pub use maintenance::{
    MaintenanceAction, MaintenanceItem, MaintenanceKind, MaintenanceManager, MaintenanceReport,
};
