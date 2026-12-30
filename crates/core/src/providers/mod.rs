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

#[cfg(test)]
mod tests {
    use super::*;

    fn update_item(source: PackageSource, id: &str) -> UpdateItem {
        UpdateItem {
            name: id.to_owned(),
            id: id.to_owned(),
            source,
            current_version: None,
            new_version: None,
        }
    }

    fn parse_arrow(source: PackageSource, output: &str) -> Result<Vec<UpdateItem>, CoreError> {
        parse_lines("test", output, |line| parse_arrow_line(line, source))
    }

    #[test]
    fn parses_arrow_line_into_update_item_with_source() -> Result<(), CoreError> {
        let items = parse_arrow(
            PackageSource::Aur,
            "visual-studio-code-bin 1.94.2-1 -> 1.95.0-1\n",
        )?;
        assert_eq!(
            items,
            vec![UpdateItem {
                name: "visual-studio-code-bin".to_owned(),
                id: "visual-studio-code-bin".to_owned(),
                source: PackageSource::Aur,
                current_version: Some("1.94.2-1".to_owned()),
                new_version: Some("1.95.0-1".to_owned()),
            }]
        );
        Ok(())
    }

    #[test]
    fn ignored_arrow_line_is_skipped() -> Result<(), CoreError> {
        let items = parse_arrow(
            PackageSource::Pacman,
            "\n  nvidia 560.35-1 -> 565.57-1 [ignored]\n\n",
        )?;
        assert!(items.is_empty());
        Ok(())
    }

    #[test]
    fn unknown_line_is_ignored_when_a_valid_item_exists() -> Result<(), CoreError> {
        let items = parse_arrow(
            PackageSource::Pacman,
            "linux 6.11.1-1 -> 6.11.2-1\nbeklenmeyen biçim\n",
        )?;
        assert_eq!(items.len(), 1);
        assert_eq!(items.first().map(|item| item.id.as_str()), Some("linux"));
        Ok(())
    }

    #[test]
    fn unknown_lines_without_items_are_rejected() {
        let result = parse_arrow(PackageSource::Aur, "beklenmeyen satır\nbaşka bir satır\n");
        assert!(matches!(
            result,
            Err(CoreError::Parse { provider, message })
                if provider == "test" && message.as_str() == "tanınmayan satır: beklenmeyen satır"
        ));
    }

    #[test]
    fn malformed_arrow_lines_are_unknown() {
        for line in [
            "linux 6.11.1-1 6.11.2-1",
            "linux 6.11.1-1 => 6.11.2-1",
            "linux 6.11.1-1 -> 6.11.2-1 extra",
            "linux 6.11.1-1 -> 6.11.2-1 [ignored] extra",
        ] {
            assert!(
                matches!(parse_arrow_line(line, PackageSource::Pacman), Line::Unknown),
                "biçimsiz satır reddedilmeliydi: {line}"
            );
        }
    }

    #[test]
    fn ids_for_filters_source_and_option_like_ids() {
        let items = vec![
            update_item(PackageSource::Pacman, "linux"),
            update_item(PackageSource::Pacman, "--option"),
            update_item(PackageSource::Aur, "paru-pkg"),
            update_item(PackageSource::Flatpak, "org.example.App//stable"),
        ];
        assert_eq!(
            ids_for(&items, PackageSource::Pacman),
            vec!["linux".to_owned()]
        );
        assert_eq!(
            ids_for(&items, PackageSource::Flatpak),
            vec!["org.example.App//stable".to_owned()]
        );
    }
}
