//! AppImage dosyalarındaki ELF ve masaüstü bilgilerini çalıştırmadan okur.
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::CoreError;

static TEMP_ID: AtomicUsize = AtomicUsize::new(0);

fn io_error(path: &Path, source: io::Error) -> CoreError {
    CoreError::Io {
        path: path.to_owned(),
        source,
    }
}

fn read_at(file: &mut File, offset: u64, size: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn number(bytes: &[u8], offset: usize, width: usize, little: bool) -> Option<u64> {
    let data = bytes.get(offset..offset.checked_add(width)?)?;
    let mut value = 0_u64;
    if little {
        for byte in data.iter().rev() {
            value = value.checked_mul(256)?.checked_add(u64::from(*byte))?;
        }
    } else {
        for byte in data {
            value = value.checked_mul(256)?.checked_add(u64::from(*byte))?;
        }
    }
    Some(value)
}

fn c_string(bytes: &[u8]) -> &[u8] {
    bytes.split(|byte| *byte == 0).next().unwrap_or_default()
}

/// ELF32/ELF64 bölüm tablosundan .upd_info bölümünü okur.
fn update_section(file: &mut File, length: u64) -> io::Result<Option<String>> {
    if length < 64 {
        return Ok(None);
    }
    let header = read_at(file, 0, 64)?;
    if header.get(..4) != Some(b"\x7fELF") {
        return Ok(None);
    }
    let little = match header.get(5) {
        Some(1) => true,
        Some(2) => false,
        _ => return Ok(None),
    };
    let (table_at, entry_size_at, count_at, strings_at, offset_at, size_at, width) =
        match header.get(4) {
            Some(1) => (32, 46, 48, 50, 16, 20, 4),
            Some(2) => (40, 58, 60, 62, 24, 32, 8),
            _ => return Ok(None),
        };
    let Some(table) = number(&header, table_at, width, little) else {
        return Ok(None);
    };
    let Some(entry_size) = number(&header, entry_size_at, 2, little) else {
        return Ok(None);
    };
    let Some(count) = number(&header, count_at, 2, little) else {
        return Ok(None);
    };
    let Some(strings) = number(&header, strings_at, 2, little) else {
        return Ok(None);
    };
    if entry_size < (size_at + width) as u64
        || entry_size > 256
        || count == 0
        || count > 8192
        || strings >= count
        || table
            .checked_add(entry_size * count)
            .is_none_or(|end| end > length)
    {
        return Ok(None);
    }
    let section = |file: &mut File, index: u64| {
        read_at(file, table + index * entry_size, entry_size as usize)
    };
    let strings_header = section(file, strings)?;
    let Some(strings_offset) = number(&strings_header, offset_at, width, little) else {
        return Ok(None);
    };
    let Some(strings_size) = number(&strings_header, size_at, width, little) else {
        return Ok(None);
    };
    if strings_size > 1_048_576
        || strings_offset
            .checked_add(strings_size)
            .is_none_or(|end| end > length)
    {
        return Ok(None);
    }
    let names = read_at(file, strings_offset, strings_size as usize)?;
    for index in 0..count {
        let entry = section(file, index)?;
        let Some(name_at) = number(&entry, 0, 4, little).and_then(|n| usize::try_from(n).ok())
        else {
            continue;
        };
        if names.get(name_at..).map(c_string) != Some(b".upd_info") {
            continue;
        }
        let Some(offset) = number(&entry, offset_at, width, little) else {
            return Ok(None);
        };
        let Some(size) = number(&entry, size_at, width, little) else {
            return Ok(None);
        };
        if size > 65_536 || offset.checked_add(size).is_none_or(|end| end > length) {
            return Ok(None);
        }
        let bytes = read_at(file, offset, size as usize)?;
        return Ok(String::from_utf8(c_string(&bytes).to_vec()).ok());
    }
    Ok(None)
}

pub(super) fn valid_repo(repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(owner, name)| {
        let part = |s: &str| {
            !s.is_empty()
                && s != "."
                && s != ".."
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        part(owner) && part(name)
    })
}

fn repo_from_info(info: &str) -> Option<String> {
    let fields: Vec<&str> = info.trim().split('|').collect();
    let repo = match fields.as_slice() {
        ["gh-releases-zsync", owner, name, ..] => format!("{owner}/{name}"),
        ["zsync", url, ..] => {
            let path = url.strip_prefix("https://github.com/")?;
            let mut parts = path.split('/');
            let owner = parts.next()?;
            let name = parts.next()?;
            if parts.next()? != "releases" {
                return None;
            }
            format!("{owner}/{name}")
        }
        _ => return None,
    };
    valid_repo(&repo).then_some(repo)
}

/// SquashFS başlangıcını sınırlı bir alanda arar ve süperbloğu doğrular.
/// AppImage çalıştırılmaz. Başlangıcı bulunamazsa metadata için None döner.
fn squash_offset(file: &mut File, length: u64) -> io::Result<Option<u64>> {
    let limit = length.min(64 * 1024 * 1024);
    let mut at = 0_u64;
    while at < limit {
        let size = (limit - at).min(65_536) as usize;
        let chunk = read_at(file, at, size)?;
        for (index, magic) in chunk.windows(4).enumerate() {
            if magic != b"hsqs" {
                continue;
            }
            let offset = at + index as u64;
            if offset + 96 > length {
                continue;
            }
            let superblock = read_at(file, offset, 96)?;
            let block = number(&superblock, 12, 4, true).unwrap_or_default();
            let major = number(&superblock, 28, 2, true).unwrap_or_default();
            let used = number(&superblock, 40, 8, true).unwrap_or_default();
            if major == 4
                && (4096..=1_048_576).contains(&block)
                && block.is_power_of_two()
                && used >= 96
                && used <= length - offset
            {
                return Ok(Some(offset));
            }
        }
        if size < 4 {
            break;
        }
        at += size as u64 - 3;
    }
    Ok(None)
}

pub(super) struct Embedded {
    pub repo: Option<String>,
    pub squash_offset: Option<u64>,
}

pub(super) fn inspect(
    path: &Path,
    need_repo: bool,
    need_desktop: bool,
) -> Result<Embedded, CoreError> {
    let mut file = File::open(path).map_err(|e| io_error(path, e))?;
    let length = file.metadata().map_err(|e| io_error(path, e))?.len();
    let repo = if need_repo {
        update_section(&mut file, length)
            .map_err(|e| io_error(path, e))?
            .as_deref()
            .and_then(repo_from_info)
    } else {
        None
    };
    let squash_offset = if need_desktop {
        squash_offset(&mut file, length).map_err(|e| io_error(path, e))?
    } else {
        None
    };
    Ok(Embedded {
        repo,
        squash_offset,
    })
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Desktop {
    pub name: Option<String>,
    pub version: Option<String>,
}

pub(super) fn desktop(text: &str) -> Desktop {
    let mut result = Desktop::default();
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry {
            if let Some((key, value)) = line.split_once('=') {
                let value = value.trim();
                if value.is_empty() {
                    continue;
                }
                match key.trim() {
                    "Name" if result.name.is_none() => result.name = Some(value.to_owned()),
                    "X-AppImage-Version" if result.version.is_none() => {
                        result.version = Some(value.to_owned())
                    }
                    _ => {}
                }
            }
        }
    }
    result
}

pub(super) fn cache_path() -> Result<PathBuf, CoreError> {
    let base = match std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
        Some(path) if path.is_absolute() => path,
        _ => std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or(CoreError::HomeDirNotFound)?
            .join(".cache"),
    };
    Ok(base.join("arch-helper").join("discovered_repos.json"))
}

pub(super) fn read_cache(path: &Path) -> Result<BTreeMap<String, String>, CoreError> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| CoreError::Parse {
            provider: "appimage",
            message: format!("{}: {e}", path.display()),
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(io_error(path, e)),
    }
}

pub(super) fn write_cache(path: &Path, cache: &BTreeMap<String, String>) -> Result<(), CoreError> {
    let parent = path
        .parent()
        .ok_or_else(|| CoreError::InvalidConfig("önbellek dizini yok".into()))?;
    fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
    let bytes = serde_json::to_vec_pretty(cache).map_err(|e| CoreError::Parse {
        provider: "appimage",
        message: e.to_string(),
    })?;
    let temp = parent.join(format!(
        ".discovered-repos-{}-{}.tmp",
        std::process::id(),
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| io_error(&temp, e))?;
    let result = (|| -> io::Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| io_error(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_elf64_update_section() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!(
            "arch-helper-elf-fixture-{}-{}",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let mut bytes = vec![0_u8; 512];
        bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
        bytes[40..48].copy_from_slice(&64_u64.to_le_bytes());
        bytes[58..60].copy_from_slice(&64_u16.to_le_bytes());
        bytes[60..62].copy_from_slice(&3_u16.to_le_bytes());
        bytes[62..64].copy_from_slice(&1_u16.to_le_bytes());
        let names = b"\0.shstrtab\0.upd_info\0";
        let info = b"gh-releases-zsync|owner|repo|latest|*.zsync\0";
        bytes[152..160].copy_from_slice(&256_u64.to_le_bytes());
        bytes[160..168].copy_from_slice(&(names.len() as u64).to_le_bytes());
        bytes[192..196].copy_from_slice(&11_u32.to_le_bytes());
        bytes[216..224].copy_from_slice(&300_u64.to_le_bytes());
        bytes[224..232].copy_from_slice(&(info.len() as u64).to_le_bytes());
        bytes[256..256 + names.len()].copy_from_slice(names);
        bytes[300..300 + info.len()].copy_from_slice(info);
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let result = (|| -> io::Result<Option<String>> {
            file.write_all(&bytes)?;
            update_section(&mut file, bytes.len() as u64)
        })();
        let _ = fs::remove_file(path);
        let section = result?;
        assert_eq!(
            section.as_deref().and_then(repo_from_info).as_deref(),
            Some("owner/repo")
        );
        Ok(())
    }

    #[test]
    fn cache_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "arch-helper-cache-test-{}-{}",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir)?;
        let path = dir.join("nested").join("discovered_repos.json");
        let entries = BTreeMap::from([("obsidian".into(), "obsidianmd/obsidian-releases".into())]);
        let result = (|| -> Result<(), CoreError> {
            assert!(read_cache(&path)?.is_empty());
            write_cache(&path, &entries)?;
            assert_eq!(read_cache(&path)?, entries);
            Ok(())
        })();
        let _ = fs::remove_dir_all(dir);
        result?;
        Ok(())
    }

    #[test]
    fn parses_update_information() {
        assert_eq!(
            repo_from_info("gh-releases-zsync|owner|repo|latest|*.zsync\0").as_deref(),
            Some("owner/repo")
        );
        assert_eq!(
            repo_from_info("zsync|https://github.com/owner/repo/releases/download/v1/app.zsync")
                .as_deref(),
            Some("owner/repo")
        );
        assert!(repo_from_info("zsync|https://example.org/app.zsync").is_none());
        assert!(repo_from_info("gh-releases-zsync|../owner|repo|latest|*").is_none());
    }

    #[test]
    fn reads_only_desktop_entry_keys() {
        let data = "[Desktop Entry]\nName=Example\nX-AppImage-Version=2.3.4\n[Other]\nName=Wrong\n";
        assert_eq!(
            desktop(data),
            Desktop {
                name: Some("Example".into()),
                version: Some("2.3.4".into())
            }
        );
        assert_eq!(
            desktop("[Other]\nX-AppImage-Version=1.0"),
            Desktop::default()
        );
    }

    #[test]
    fn rejects_invalid_elf_and_squash_headers() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!(
            "arch-helper-elf-test-{}-{}",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let result = (|| -> io::Result<()> {
            file.write_all(&[0; 128])?;
            assert!(update_section(&mut file, 128)?.is_none());
            assert!(squash_offset(&mut file, 128)?.is_none());
            Ok(())
        })();
        let _ = fs::remove_file(path);
        result?;
        Ok(())
    }
}
