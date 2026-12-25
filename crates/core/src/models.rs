use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageSource {
    Pacman,
    Aur,
    Flatpak,
    Snap,
    AppImage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateItem {
    /// Kullanıcıya gösterilen ad.
    pub name: String,
    /// Güncelleme komutuna verilen kimlik (paket adı, Flatpak ID, dosya yolu).
    pub id: String,
    pub source: PackageSource,
    /// Bazı araçlar (Flatpak, Snap) sürümleri her zaman bildirmez.
    pub current_version: Option<String>,
    pub new_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivilegeLevel {
    /// Yetki gerekmez.
    User,
    /// Normal kullanıcıyla çalıştırılır; araç gerekirse kendisi yetki ister.
    ToolManaged,
    /// Arayüz, kullanıcı onayıyla `sudo`/`pkexec` üzerinden çalıştırmalıdır.
    Root,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub privilege: PrivilegeLevel,
    /// Terminal girdisi bekleyebilir (TUI ekranı askıya almalı).
    pub interactive: bool,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, privilege: PrivilegeLevel) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            privilege,
            interactive: true,
        }
    }

    /// Çalıştırılacak harici komut olmadığını belirtir.
    pub fn noop() -> Self {
        Self {
            interactive: false,
            ..Self::new(String::new(), PrivilegeLevel::User)
        }
    }

    pub fn is_noop(&self) -> bool {
        self.program.is_empty()
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }
}

/// Yalnızca gösterim içindir; kabuğa verilmemelidir.
impl fmt::Display for CommandSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.program)?;
        self.args.iter().try_for_each(|arg| write!(f, " {arg}"))
    }
}
