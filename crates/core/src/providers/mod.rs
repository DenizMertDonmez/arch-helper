//! Sağlayıcılar. AppImage denetimi sonraki adımda yazılacak.

mod appimage;
mod aur;
mod flatpak;
mod pacman;
mod snap;

pub use appimage::AppImageProvider;
pub use aur::AurProvider;
pub use flatpak::FlatpakProvider;
pub use pacman::PacmanProvider;
pub use snap::SnapProvider;

use std::env;
use std::os::unix::fs::PermissionsExt;

use crate::{CoreError, PackageSource, UpdateItem};

/// Program `PATH` içinde çalıştırılabilir bir dosya olarak var mı?
pub(crate) fn in_path(program: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|dir| {
            dir.join(program)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Kaynağa ait kimlikler; seçenek gibi yorumlanacak ("-" ile başlayan) olanlar elenir.
fn ids_for(items: &[UpdateItem], source: PackageSource) -> Vec<String> {
    items
        .iter()
        .filter(|item| item.source == source && !item.id.starts_with('-'))
        .map(|item| item.id.clone())
        .collect()
}

/// Tek bir çıktı satırının yorumu.
enum Line {
    Item(UpdateItem),
    /// Bilinen, güncelleme içermeyen satır.
    Skip,
    Unknown,
}

/// Tanınmayan satırlar, başka güncelleme varsa yok sayılır. Hiç güncelleme
/// yoksa hata döner: biçim değiştiğinde "sistem güncel" denmesin.
fn parse_lines(
    provider: &'static str,
    output: &str,
    parse: impl Fn(&str) -> Line,
) -> Result<Vec<UpdateItem>, CoreError> {
    let mut items = Vec::new();
    let mut unknown = None;
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        match parse(line) {
            Line::Item(item) => items.push(item),
            Line::Skip => {}
            Line::Unknown => {
                unknown.get_or_insert(line);
            }
        }
    }
    match unknown {
        Some(line) if items.is_empty() => Err(CoreError::Parse {
            provider,
            message: format!("tanınmayan satır: {line}"),
        }),
        _ => Ok(items),
    }
}

/// `checkupdates`, `paru -Qua` ve `yay -Qua`: `ad eski -> yeni [ignored]`
fn parse_arrow_line(line: &str, source: PackageSource) -> Line {
    let fields: Vec<&str> = line.split_whitespace().collect();
    match fields.as_slice() {
        // IgnorePkg/IgnoreGroup ile tutulan paketler güncellenmeyecek.
        [_, _, "->", _, "[ignored]"] => Line::Skip,
        [name, old, "->", new] => Line::Item(UpdateItem {
            name: (*name).to_owned(),
            id: (*name).to_owned(),
            source,
            current_version: Some((*old).to_owned()),
            new_version: Some((*new).to_owned()),
        }),
        _ => Line::Unknown,
    }
}
