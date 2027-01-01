use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;

mod discovery;

use super::in_path;
use crate::config::AppImageConfig;
use crate::{
    CommandRunner, CommandSpec, CoreError, PackageProvider, PackageSource, PrivilegeLevel,
    UpdateItem,
};

pub struct AppImageProvider {
    config: AppImageConfig,
    // Yalnızca son başarılı denetimde bulunan indirme adresleri kullanılır.
    downloads: Mutex<HashMap<String, DownloadInfo>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DownloadInfo {
    version: String,
    url: String,
    asset_name: String,
    repo: String,
    signature_url: Option<String>,
    sha256: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct SelectedAsset {
    version: String,
    url: String,
    name: String,
    signature_url: Option<String>,
    sha256: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
    tag_name: Option<String>,
}

#[derive(Deserialize)]
struct ListedRelease {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(flatten)]
    release: Release,
}

fn newest_appimage_release(releases: Vec<ListedRelease>) -> Option<Release> {
    // GitHub releases listesinin sırası en yeni yayından başlar.
    releases
        .into_iter()
        .find(|entry| {
            !entry.draft
                && !entry.prerelease
                && entry.release.assets.iter().any(|asset| {
                    asset
                        .name
                        .rsplit_once('.')
                        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("appimage"))
                })
        })
        .map(|entry| entry.release)
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct VersionedName {
    version: Vec<u64>,
    text: String,
    prefix: String,
    suffix: String,
}

impl VersionedName {
    /// Dosya adındaki ilk noktalı sayısal sürümü bulur. Mimari eki korunur.
    fn parse(name: &str) -> Option<Self> {
        let (stem, extension) = name.rsplit_once('.')?;
        if !extension.eq_ignore_ascii_case("appimage") {
            return None;
        }
        let bytes = stem.as_bytes();
        for start in 0..bytes.len() {
            if !bytes[start].is_ascii_digit() {
                continue;
            }
            let mut prefix_end = start;
            if start > 0 && matches!(bytes[start - 1], b'v' | b'V') {
                prefix_end -= 1;
            }
            if prefix_end > 0 && !matches!(bytes[prefix_end - 1], b'-' | b'_' | b' ' | b'.') {
                continue;
            }
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                end += 1;
            }
            // Uzantıdan önceki ayırıcı nokta sürüme dahil değildir.
            while end > start && bytes[end - 1] == b'.' {
                end -= 1;
            }
            let text = &stem[start..end];
            let Some(version) = text
                .split('.')
                .map(|part| part.parse::<u64>().ok())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            if version.len() < 2 {
                continue;
            }
            return Some(Self {
                version,
                text: text.to_owned(),
                prefix: stem[..prefix_end].to_ascii_lowercase(),
                suffix: stem[end..].to_ascii_lowercase(),
            });
        }
        None
    }

    fn same_variant(&self, other: &Self, metadata_version: bool) -> bool {
        if !metadata_version {
            return self.prefix == other.prefix && self.suffix == other.suffix;
        }
        let trim = |s: &str| s.trim_end_matches(['-', '_', ' ', '.']).to_owned();
        let suffix = other.suffix.as_str();
        let native = match std::env::consts::ARCH {
            "x86_64" => ["x86_64", "amd64"].as_slice(),
            "aarch64" => ["aarch64", "arm64"].as_slice(),
            _ => [std::env::consts::ARCH, ""].as_slice(),
        };
        trim(&self.prefix) == trim(&other.prefix)
            && (suffix.is_empty()
                || native.iter().any(|arch| {
                    !arch.is_empty() && suffix.split(['-', '_', '.']).any(|part| part == *arch)
                })
                || native
                    .iter()
                    .any(|arch| !arch.is_empty() && suffix.ends_with(arch)))
    }

    fn newer_than(&self, other: &Self) -> bool {
        let length = self.version.len().max(other.version.len());
        (0..length)
            .map(|i| self.version.get(i).copied().unwrap_or(0))
            .cmp((0..length).map(|i| other.version.get(i).copied().unwrap_or(0)))
            .is_gt()
    }
}

impl AppImageProvider {
    pub fn new(config: AppImageConfig) -> Self {
        Self {
            config,
            downloads: Mutex::new(HashMap::new()),
        }
    }

    fn repo_for(&self, filename: &str) -> Option<&str> {
        self.config
            .repos
            .iter()
            .filter(|(name, _)| {
                if name.is_empty() {
                    return false;
                }
                let lower = filename.to_ascii_lowercase();
                let name = name.to_ascii_lowercase();
                lower
                    .strip_prefix(&name)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_', ' ', '.']))
            })
            .max_by_key(|(name, _)| name.len())
            .map(|(_, repo)| repo.as_str())
    }

    async fn desktop_metadata(
        path: &Path,
        offset: Option<u64>,
    ) -> Result<discovery::Desktop, CoreError> {
        let Some(offset) = offset else {
            return Ok(discovery::Desktop::default());
        };
        if !in_path("unsquashfs") {
            return Ok(discovery::Desktop::default());
        }
        let path = path.to_str().ok_or_else(|| CoreError::Parse {
            provider: "appimage",
            message: "dosya yolu UTF-8 değil".into(),
        })?;
        let offset = offset.to_string();
        let output = CommandRunner::new(Duration::from_secs(60))
            .run_ok("unsquashfs", &["-cat", "-o", &offset, path, "*.desktop"])
            .await?;
        Ok(discovery::desktop(&output))
    }

    async fn discover_repo(name: &str) -> Result<String, CoreError> {
        let query = format!("{name} in:name fork:false archived:false");
        let output = CommandRunner::new(Duration::from_secs(60))
            .run_ok(
                "curl",
                &[
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--get",
                    "--header",
                    "Accept: application/vnd.github+json",
                    "--user-agent",
                    "arch-helper",
                    "--max-time",
                    "60",
                    "--data-urlencode",
                    &format!("q={query}"),
                    "--data-urlencode",
                    "sort=stars",
                    "--data-urlencode",
                    "order=desc",
                    "--data-urlencode",
                    "per_page=100",
                    "https://api.github.com/search/repositories",
                ],
            )
            .await?;
        let results: SearchResults =
            serde_json::from_str(&output).map_err(|e| CoreError::Parse {
                provider: "appimage",
                message: format!("GitHub araması: {e}"),
            })?;
        choose_repo(name, &results.items).ok_or_else(|| CoreError::Parse {
            provider: "appimage",
            message: format!(
                "{name}: uygun GitHub deposu bulunamadı; manuel eşleme kullanılabilir"
            ),
        })
    }

    async fn release(repo: &str) -> Result<Option<Release>, CoreError> {
        if !discovery::valid_repo(repo) {
            return Err(CoreError::InvalidConfig(format!(
                "geçersiz GitHub deposu: {repo}"
            )));
        }
        let url = format!("https://api.github.com/repos/{repo}/releases?per_page=5");
        let body = CommandRunner::new(Duration::from_secs(60))
            .run_ok(
                "curl",
                &[
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--header",
                    "Accept: application/vnd.github+json",
                    "--user-agent",
                    "arch-helper",
                    "--max-time",
                    "60",
                    &url,
                ],
            )
            .await?;
        let releases: Vec<ListedRelease> =
            serde_json::from_str(&body).map_err(|error| CoreError::Parse {
                provider: "appimage",
                message: format!("{repo}: {error}"),
            })?;
        Ok(newest_appimage_release(releases))
    }
}

#[derive(Deserialize)]
struct SearchResults {
    items: Vec<SearchRepo>,
}

#[derive(Deserialize)]
struct SearchRepo {
    name: String,
    full_name: String,
    stargazers_count: u64,
    fork: bool,
    archived: bool,
}

fn normalized(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Yıldızlar resmîlik kanıtı değildir. Yalnızca adla eşleşen, çatallanmadığı
/// bildirilen depolar arasında seçim yapılır. Eşitlikte ad sırası belirleyicidir.
fn choose_repo(name: &str, repos: &[SearchRepo]) -> Option<String> {
    let name = normalized(name);
    if name.is_empty() {
        return None;
    }
    repos
        .iter()
        .filter(|repo| {
            let candidate = normalized(&repo.name);
            !repo.fork
                && !repo.archived
                && discovery::valid_repo(&repo.full_name)
                && (candidate == name
                    || candidate == format!("{name}releases")
                    || candidate == format!("{name}appimage"))
        })
        .max_by(|a, b| {
            a.stargazers_count
                .cmp(&b.stargazers_count)
                .then_with(|| b.full_name.cmp(&a.full_name))
        })
        .map(|repo| repo.full_name.clone())
}

fn app_name(filename: &str, version: Option<&VersionedName>, desktop: Option<&str>) -> String {
    if let Some(name) = desktop.filter(|name| !name.trim().is_empty()) {
        return name.trim().to_owned();
    }
    match version {
        Some(version) => version
            .prefix
            .trim_end_matches(['-', '_', ' ', '.'])
            .to_owned(),
        None => filename
            .rsplit_once('.')
            .map_or(filename, |(stem, _)| stem)
            .to_owned(),
    }
}

fn metadata_version(filename: &str, version: &str) -> Option<VersionedName> {
    let stem = filename.rsplit_once('.')?.0;
    let version = version.trim().trim_start_matches(['v', 'V']);
    if !version
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    VersionedName::parse(&format!("{stem}-{version}.AppImage"))
}

fn io_error(path: &Path, source: std::io::Error) -> CoreError {
    CoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn signature_asset<'a>(release: &'a Release, asset_name: &str) -> Option<&'a Asset> {
    let sig_name = format!("{asset_name}.sig");
    let asc_name = format!("{asset_name}.asc");
    release.assets.iter().find(|candidate| {
        (candidate.name.eq_ignore_ascii_case(&sig_name)
            || candidate.name.eq_ignore_ascii_case(&asc_name))
            && candidate
                .browser_download_url
                .starts_with("https://github.com/")
    })
}

fn sha256_digest(asset: &Asset) -> Result<Option<String>, CoreError> {
    let Some(digest) = asset.digest.as_deref() else {
        return Ok(None);
    };
    let Some(hex) = digest.strip_prefix("sha256:") else {
        return Err(CoreError::Parse {
            provider: "appimage",
            message: format!("{}: desteklenmeyen özet biçimi: {digest}", asset.name),
        });
    };
    let hex = hex.to_ascii_lowercase();
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CoreError::Parse {
            provider: "appimage",
            message: format!("{}: geçersiz SHA-256 özeti", asset.name),
        });
    }
    Ok(Some(hex))
}

fn selected_asset(
    release: &Release,
    version: &VersionedName,
    asset: &Asset,
    verify: bool,
) -> Result<SelectedAsset, CoreError> {
    let (signature_url, sha256) = if verify {
        let signature_url = signature_asset(release, &asset.name)
            .map(|signature| signature.browser_download_url.clone());
        let sha256 = sha256_digest(asset)?;
        if signature_url.is_none() && sha256.is_none() {
            return Err(CoreError::Parse {
                provider: "appimage",
                message: format!(
                    "{}: doğrulanabilir imza (.sig/.asc) veya SHA-256 özeti bulunamadı; \
                     appimage.verify = false yapılandırılabilir",
                    asset.name
                ),
            });
        }
        (signature_url, sha256)
    } else {
        (None, None)
    };
    Ok(SelectedAsset {
        version: version.text.clone(),
        url: asset.browser_download_url.clone(),
        name: asset.name.clone(),
        signature_url,
        sha256,
    })
}

fn valid_asset(asset: &Asset) -> bool {
    asset
        .browser_download_url
        .starts_with("https://github.com/")
        && Path::new(&asset.name)
            .file_name()
            .and_then(|name| name.to_str())
            == Some(asset.name.as_str())
}

fn select_asset(
    local: &VersionedName,
    release: &Release,
    metadata_filename: Option<&str>,
    verify: bool,
) -> Result<Option<SelectedAsset>, CoreError> {
    let mut matches = release.assets.iter().filter_map(|asset| {
        let version = VersionedName::parse(&asset.name)?;
        local
            .same_variant(&version, metadata_filename.is_some())
            .then_some((version, asset))
    });
    let Some((version, asset)) = matches.next() else {
        // Bazı yayınlar sürümsüz dosya adı ve sayısal Git etiketi kullanır.
        if let Some(filename) = metadata_filename {
            let mut same_name = release
                .assets
                .iter()
                .filter(|asset| asset.name.eq_ignore_ascii_case(filename));
            if let (Some(asset), Some(tag)) = (same_name.next(), release.tag_name.as_deref()) {
                if same_name.next().is_none() && valid_asset(asset) {
                    if let Some(version) = metadata_version("App.AppImage", tag) {
                        if !version.newer_than(local) {
                            return Ok(None);
                        }
                        return selected_asset(release, &version, asset, verify).map(Some);
                    }
                }
            }
        }
        return Err(CoreError::Parse {
            provider: "appimage",
            message: format!("{} sürümüne uygun AppImage dosyası bulunamadı", local.text),
        });
    };
    if matches.next().is_some() || !valid_asset(asset) {
        return Err(CoreError::Parse {
            provider: "appimage",
            message: "AppImage indirme dosyası belirsiz veya adresi boş".into(),
        });
    }
    if !version.newer_than(local) {
        return Ok(None);
    }
    selected_asset(release, &version, asset, verify).map(Some)
}

// Argümanlar kabuk koduna eklenmez. Geçici dosya hedefle aynı dizinde oluşturulur.
const INSTALL: &str = r#"
set -eu
tmp=
sig=
trap '[ -z "$tmp" ] || rm -f -- "$tmp"; [ -z "$sig" ] || rm -f -- "$sig"' EXIT
trap 'exit 1' HUP INT TERM
while [ "$#" -gt 0 ]; do
    target=$1
    url=$2
    name=$3
    sig_url=$4
    sha256=$5
    backup=$6
    shift 6
    dest=${target%/*}/$name
    [ -f "$target" ] && [ ! -L "$target" ] || exit 1
    if [ "$dest" != "$target" ]; then
        [ ! -e "$dest" ] && [ ! -L "$dest" ] || exit 1
    fi
    tmp=$(mktemp -- "${target}.XXXXXX")
    curl --fail --silent --show-error --location --output "$tmp" -- "$url"
    [ -s "$tmp" ] || exit 1
    if [ -n "$sha256" ]; then
        actual=$(sha256sum -- "$tmp") || exit 1
        [ "${actual%% *}" = "$sha256" ] || {
            echo "AppImage SHA-256 özeti eşleşmiyor" >&2
            exit 1
        }
    fi
    if [ -n "$sig_url" ]; then
        command -v gpg >/dev/null 2>&1 || {
            echo "gpg bulunamadı; AppImage imzası doğrulanamadı" >&2
            exit 1
        }
        sig=$(mktemp -- "${target}.sig.XXXXXX")
        curl --fail --silent --show-error --location --output "$sig" -- "$sig_url"
        [ -s "$sig" ] || exit 1
        gpg --batch --quiet --verify "$sig" "$tmp" || {
            echo "AppImage imzası doğrulanamadı" >&2
            exit 1
        }
        rm -f -- "$sig"
        sig=
    fi
    chmod --reference="$target" -- "$tmp"
    backup_path=
    if [ "$backup" = 1 ]; then
        backup_path="${target}.bak"
        if [ -L "$backup_path" ] || [ -d "$backup_path" ]; then
            echo "Yedek yolu güvenli değil: $backup_path" >&2
            exit 1
        fi
    fi
    if [ "$dest" = "$target" ]; then
        if [ "$backup" = 1 ]; then
            mv -fT -- "$target" "$backup_path"
            if ! mv -fT -- "$tmp" "$target"; then
                mv -fT -- "$backup_path" "$target" || true
                exit 1
            fi
        else
            mv -fT -- "$tmp" "$target"
        fi
        tmp=
    else
        if [ "$backup" = 1 ]; then
            mv -fT -- "$target" "$backup_path"
            if ! ln -- "$tmp" "$dest"; then
                mv -fT -- "$backup_path" "$target" || true
                exit 1
            fi
        else
            ln -- "$tmp" "$dest"
        fi
        rm -f -- "$tmp"
        tmp=
        if [ "$backup" != 1 ]; then
            rm -- "$target"
        fi
    fi
done
"#;

#[async_trait]
impl PackageProvider for AppImageProvider {
    fn name(&self) -> &'static str {
        "appimage"
    }

    fn is_available(&self) -> bool {
        self.config.directory.is_dir() && in_path("curl")
    }

    async fn check_updates(&self) -> Result<Vec<UpdateItem>, CoreError> {
        self.downloads
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        let directory = tokio::fs::canonicalize(&self.config.directory)
            .await
            .map_err(|error| io_error(&self.config.directory, error))?;
        let mut entries = tokio::fs::read_dir(&directory)
            .await
            .map_err(|error| io_error(&directory, error))?;
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|error| io_error(&directory, error))?
        {
            let path = entry.path();
            let kind = entry
                .file_type()
                .await
                .map_err(|error| io_error(&path, error))?;
            if !kind.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !name
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("appimage"))
            {
                continue;
            }
            files.push((path, name));
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));

        let mut releases = HashMap::new();
        let mut downloads = HashMap::new();
        let mut items = Vec::new();
        let mut cache: Option<(PathBuf, BTreeMap<String, String>)> = None;
        let mut cache_changed = false;
        for (path, name) in files {
            let configured = self.repo_for(&name).map(str::to_owned);
            let filename_version = VersionedName::parse(&name);
            let needs_metadata = filename_version.is_none();
            let inspect_path = path.clone();
            let need_repo = configured.is_none();
            let embedded = tokio::task::spawn_blocking(move || {
                discovery::inspect(&inspect_path, need_repo, needs_metadata)
            })
            .await
            .map_err(|e| CoreError::TaskFailed {
                provider: "appimage",
                message: e.to_string(),
            })??;
            let desktop = if needs_metadata {
                Self::desktop_metadata(&path, embedded.squash_offset).await?
            } else {
                discovery::Desktop::default()
            };
            let local = match filename_version {
                Some(version) => version,
                None => desktop.version.as_deref().and_then(|v| metadata_version(&name, v))
                    .ok_or_else(|| CoreError::Parse {
                        provider: "appimage",
                        message: format!("{name}: sürüm dosya adında veya X-AppImage-Version alanında bulunamadı (unsquashfs gerekebilir)"),
                    })?,
            };
            let repo = match configured.or(embedded.repo) {
                Some(repo) => repo,
                None => {
                    let app = app_name(&name, Some(&local), desktop.name.as_deref());
                    let key = normalized(&app);
                    if cache.is_none() {
                        let cache_path = discovery::cache_path()?;
                        let entries = discovery::read_cache(&cache_path)?;
                        cache = Some((cache_path, entries));
                    }
                    let entries = &mut cache
                        .as_mut()
                        .ok_or_else(|| CoreError::Parse {
                            provider: "appimage",
                            message: "keşif önbelleği açılamadı".into(),
                        })?
                        .1;
                    match entries.get(&key).filter(|repo| discovery::valid_repo(repo)) {
                        Some(repo) => repo.clone(),
                        None => {
                            let repo = Self::discover_repo(&app).await?;
                            entries.insert(key, repo.clone());
                            cache_changed = true;
                            repo
                        }
                    }
                }
            };
            let id = path
                .to_str()
                .ok_or_else(|| CoreError::Parse {
                    provider: "appimage",
                    message: "dosya yolu UTF-8 değil".into(),
                })?
                .to_owned();
            if !releases.contains_key(&repo) {
                let release = Self::release(&repo).await?;
                releases.insert(repo.clone(), release);
            }
            let release = releases.get(&repo).ok_or_else(|| CoreError::Parse {
                provider: "appimage",
                message: format!("{repo}: sürüm yanıtı bulunamadı"),
            })?;
            let Some(release) = release.as_ref() else {
                continue;
            };
            if let Some(selected) = select_asset(
                &local,
                release,
                needs_metadata.then_some(name.as_str()),
                self.config.verify,
            )? {
                let new_version = selected.version.clone();
                downloads.insert(
                    id.clone(),
                    DownloadInfo {
                        version: selected.version,
                        url: selected.url,
                        asset_name: selected.name,
                        repo: repo.clone(),
                        signature_url: selected.signature_url,
                        sha256: selected.sha256,
                    },
                );
                items.push(UpdateItem {
                    name,
                    id,
                    source: PackageSource::AppImage,
                    current_version: Some(local.text),
                    new_version: Some(new_version),
                });
            }
        }
        if cache_changed {
            if let Some((path, entries)) = cache {
                discovery::write_cache(&path, &entries)?;
            }
        }
        *self
            .downloads
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = downloads;
        Ok(items)
    }

    fn item_origin(&self, item: &UpdateItem) -> Option<String> {
        self.downloads
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&item.id)
            .map(|download| download.repo.clone())
    }

    fn build_update_command(&self, items: &[UpdateItem]) -> CommandSpec {
        let downloads = self
            .downloads
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut args = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let backup = if self.config.backup { "1" } else { "0" };
        for item in items
            .iter()
            .filter(|item| item.source == PackageSource::AppImage)
        {
            let Some(download) = downloads.get(&item.id) else {
                return CommandSpec::noop();
            };
            if item.new_version.as_ref() != Some(&download.version) {
                return CommandSpec::noop();
            }
            if seen.insert(item.id.clone()) {
                args.push(item.id.clone());
                args.push(download.url.clone());
                args.push(download.asset_name.clone());
                args.push(download.signature_url.clone().unwrap_or_default());
                args.push(download.sha256.clone().unwrap_or_default());
                args.push(backup.to_owned());
            }
        }
        if args.is_empty() {
            return CommandSpec::noop();
        }
        CommandSpec::new("sh", PrivilegeLevel::User)
            .args(["-c", INSTALL, "arch-helper-appimage"])
            .args(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "arch-helper-appimage-test-{}-{}",
                std::process::id(),
                NEXT_DIR.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn release(name: &str) -> Release {
        Release {
            tag_name: None,
            assets: vec![Asset {
                name: name.to_owned(),
                browser_download_url:
                    "https://github.com/example/app/releases/download/v2/App.AppImage".into(),
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        }
    }

    #[test]
    fn picks_latest_stable_release_with_appimage() -> Result<(), serde_json::Error> {
        let releases: Vec<ListedRelease> = serde_json::from_str(
            r#"[
            {"tag_name":"v4.0","assets":[]},
            {"tag_name":"v3.0","prerelease":true,"assets":[{"name":"App-3.0.AppImage","browser_download_url":"https://github.com/a/b"}]},
            {"tag_name":"v2.0","assets":[{"name":"App-2.0.AppImage","browser_download_url":"https://github.com/a/b"}]},
            {"tag_name":"v1.0","assets":[{"name":"App-1.0.AppImage","browser_download_url":"https://github.com/a/b"}]}
        ]"#,
        )?;
        let selected = newest_appimage_release(releases).and_then(|release| release.tag_name);
        assert_eq!(selected.as_deref(), Some("v2.0"));
        let empty: Vec<ListedRelease> = serde_json::from_str(r#"[{"assets":[]}]"#)?;
        assert!(newest_appimage_release(empty).is_none());
        Ok(())
    }

    #[test]
    fn chooses_popular_matching_unforked_repository() {
        let candidate = |name: &str, full_name: &str, stars, fork| SearchRepo {
            name: name.into(),
            full_name: full_name.into(),
            stargazers_count: stars,
            fork,
            archived: false,
        };
        let repos = vec![
            candidate("obsidian", "other/obsidian", 10, false),
            candidate(
                "obsidian-releases",
                "obsidianmd/obsidian-releases",
                100,
                false,
            ),
            candidate("obsidian", "fork/obsidian", 1000, true),
            candidate("unrelated", "other/unrelated", 5000, false),
        ];
        assert_eq!(
            choose_repo("Obsidian", &repos).as_deref(),
            Some("obsidianmd/obsidian-releases")
        );
        assert!(choose_repo("different", &repos).is_none());
    }

    #[test]
    fn uses_desktop_version_and_handles_unversioned_release_asset() -> Result<(), CoreError> {
        let local = metadata_version("App.AppImage", "1.2.0").ok_or_else(|| CoreError::Parse {
            provider: "test",
            message: "sürüm".into(),
        })?;
        let mut remote = release("App.AppImage");
        remote.tag_name = Some("v1.3.0".into());
        let selected = select_asset(&local, &remote, Some("App.AppImage"), true)?;
        assert!(matches!(
            selected,
            Some(ref selected) if selected.version == "1.3.0" && selected.sha256.is_some()
        ));
        assert!(metadata_version("App.AppImage", "unknown").is_none());
        Ok(())
    }

    #[test]
    fn configured_repository_has_priority() {
        let mut config = AppImageConfig::default();
        config.repos.insert("App".into(), "owner/app".into());
        config.repos.insert("App Pro".into(), "owner/pro".into());
        let provider = AppImageProvider::new(config);
        assert_eq!(provider.repo_for("App Pro-1.2.AppImage"), Some("owner/pro"));
        assert_eq!(provider.repo_for("App-1.2.AppImage"), Some("owner/app"));
        assert_eq!(provider.repo_for("Application.AppImage"), None);
    }

    #[test]
    fn compares_numeric_versions_and_preserves_variant() -> Result<(), CoreError> {
        let local =
            VersionedName::parse("App-v1.9.0-x86_64.AppImage").ok_or_else(|| CoreError::Parse {
                provider: "test",
                message: "sürüm".into(),
            })?;
        let release = release("App-v1.10.0-x86_64.AppImage");
        let selected = select_asset(&local, &release, None, true)?;
        assert!(matches!(
            selected,
            Some(ref selected) if selected.version == "1.10.0"
        ));
        let other_arch = super::tests::release("App-v1.10.0-aarch64.AppImage");
        assert!(select_asset(&local, &other_arch, None, true).is_err());
        let older = super::tests::release("App-v1.8.0-x86_64.AppImage");
        assert!(select_asset(&local, &older, None, true)?.is_none());
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_or_unversioned_assets() -> Result<(), CoreError> {
        let local = VersionedName::parse("App-1.0.AppImage").ok_or_else(|| CoreError::Parse {
            provider: "test",
            message: "sürüm".into(),
        })?;
        let mut remote = release("App-2.0.AppImage");
        remote.assets.push(Asset {
            name: "App-3.0.AppImage".into(),
            browser_download_url: "https://github.com/example/app".into(),
            digest: None,
        });
        assert!(select_asset(&local, &remote, None, true).is_err());
        assert!(VersionedName::parse("App.AppImage").is_none());
        assert!(VersionedName::parse("App-1..2.AppImage").is_none());
        Ok(())
    }

    #[test]
    fn requires_signature_or_digest_and_detects_signature_asset() -> Result<(), CoreError> {
        let local = VersionedName::parse("App-1.0.AppImage").ok_or_else(|| CoreError::Parse {
            provider: "test",
            message: "sürüm".into(),
        })?;
        let mut remote = release("App-2.0.AppImage");
        let digest = "a".repeat(64);
        let selected = select_asset(&local, &remote, None, true)?;
        assert!(matches!(
            selected,
            Some(ref selected) if selected.sha256.as_deref() == Some(digest.as_str())
        ));
        remote.assets[0].digest = None;
        remote.assets.push(Asset {
            name: "App-2.0.AppImage.sig".into(),
            browser_download_url:
                "https://github.com/example/app/releases/download/v2/App-2.0.AppImage.sig".into(),
            digest: None,
        });
        let selected = select_asset(&local, &remote, None, true)?;
        assert!(matches!(
            selected,
            Some(ref selected) if selected.signature_url.is_some() && selected.sha256.is_none()
        ));
        remote.assets.pop();
        assert!(select_asset(&local, &remote, None, true).is_err());
        let unverified = select_asset(&local, &remote, None, false)?;
        assert!(matches!(
            unverified,
            Some(ref selected)
                if selected.signature_url.is_none() && selected.sha256.is_none()
        ));
        remote.assets[0].digest = Some("md5:abc".into());
        assert!(select_asset(&local, &remote, None, true).is_err());
        assert!(select_asset(&local, &remote, None, false)?.is_some());
        Ok(())
    }

    #[test]
    fn command_requires_a_matching_checked_item() {
        let mut provider = AppImageProvider::new(AppImageConfig::default());
        let item = UpdateItem {
            name: "App".into(),
            id: "/tmp/App-1.0.AppImage".into(),
            source: PackageSource::AppImage,
            current_version: Some("1.0".into()),
            new_version: Some("2.0".into()),
        };
        assert!(provider
            .build_update_command(std::slice::from_ref(&item))
            .is_noop());
        let digest = "a".repeat(64);
        provider
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                item.id.clone(),
                DownloadInfo {
                    version: "2.0".into(),
                    url: "https://github.com/example/app".into(),
                    asset_name: "App-2.0.AppImage".into(),
                    repo: "example/app".into(),
                    signature_url: Some("https://github.com/example/app.sig".into()),
                    sha256: Some(digest.clone()),
                },
            );
        let command = provider.build_update_command(std::slice::from_ref(&item));
        assert_eq!(command.program, "sh");
        assert_eq!(command.privilege, PrivilegeLevel::User);
        assert_eq!(command.args.len(), 9);
        assert_eq!(
            command.args.get(6).map(String::as_str),
            Some("https://github.com/example/app.sig")
        );
        assert_eq!(
            command.args.get(7).map(String::as_str),
            Some(digest.as_str())
        );
        assert_eq!(command.args.get(8).map(String::as_str), Some("1"));
        provider.config.backup = false;
        let command = provider.build_update_command(std::slice::from_ref(&item));
        assert_eq!(command.args.get(8).map(String::as_str), Some("0"));
        let mut stale = item;
        stale.new_version = Some("3.0".into());
        assert!(provider.build_update_command(&[stale]).is_noop());
    }

    fn write_executable(path: &Path, body: &str) -> std::io::Result<()> {
        std::fs::write(path, body)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
    }

    fn run_install(dir: &Path, args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
        std::process::Command::new("sh")
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .args(["-c", INSTALL, "test"])
            .args(args)
            .status()
    }

    const FAKE_CURL: &str = r#"#!/bin/sh
out=
url=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --output) out=$2; shift 2; continue ;;
        --) shift; continue ;;
    esac
    url=$1
    shift
done
[ -n "$out" ] || exit 1
case "$url" in
    *.sig) printf sig > "$out" ;;
    *) printf new > "$out" ;;
esac
"#;

    #[test]
    fn install_preserves_old_file_on_failure_and_renames_on_success() -> std::io::Result<()> {
        let dir = TestDir::new()?;
        let old = dir.0.join("App 1.0.AppImage");
        let new = dir.0.join("App 2.0.AppImage");
        let backup = dir.0.join("App 1.0.AppImage.bak");
        let curl = dir.0.join("curl");
        let old_arg = old.to_str().unwrap_or_default();
        let name = "App 2.0.AppImage";
        let url = "https://github.com/example/app";
        let new_sha = "11507a0e2f5e69d5dfa40a62a1bd7b6ee57e6bcd85c67c9b8431b36fff21c437";
        let bad_sha = "0".repeat(64);
        std::fs::write(&old, b"old")?;
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755))?;
        write_executable(&curl, "#!/bin/sh\nexit 1\n")?;
        assert!(!run_install(&dir.0, &[old_arg, url, name, "", "", "1"])?.success());
        assert_eq!(std::fs::read(&old)?, b"old");
        assert!(!new.exists());
        assert!(!backup.exists());

        write_executable(&curl, FAKE_CURL)?;
        assert!(!run_install(&dir.0, &[old_arg, url, name, "", bad_sha.as_str(), "1"])?.success());
        assert_eq!(std::fs::read(&old)?, b"old");
        assert!(!new.exists());
        assert!(!backup.exists());

        assert!(run_install(&dir.0, &[old_arg, url, name, "", new_sha, "1"])?.success());
        assert!(!old.exists());
        assert_eq!(std::fs::read(&backup)?, b"old");
        assert_eq!(
            std::fs::metadata(&backup)?.permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(std::fs::read(&new)?, b"new");
        assert_eq!(std::fs::metadata(&new)?.permissions().mode() & 0o777, 0o755);
        Ok(())
    }

    #[test]
    fn install_verifies_signature_and_backs_up_same_name() -> std::io::Result<()> {
        let dir = TestDir::new()?;
        let target = dir.0.join("App.AppImage");
        let backup = dir.0.join("App.AppImage.bak");
        let curl = dir.0.join("curl");
        let gpg = dir.0.join("gpg");
        let target_arg = target.to_str().unwrap_or_default();
        let url = "https://github.com/example/app";
        let sig_url = "https://github.com/example/app.sig";
        let name = "App.AppImage";
        std::fs::write(&target, b"old")?;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
        write_executable(&curl, FAKE_CURL)?;
        write_executable(&gpg, "#!/bin/sh\nexit 1\n")?;

        assert!(!run_install(&dir.0, &[target_arg, url, name, sig_url, "", "1"])?.success());
        assert_eq!(std::fs::read(&target)?, b"old");
        assert!(!backup.exists());
        let entries = std::fs::read_dir(&dir.0)?.count();
        assert_eq!(entries, 3);

        write_executable(&gpg, "#!/bin/sh\nexit 0\n")?;
        assert!(run_install(&dir.0, &[target_arg, url, name, sig_url, "", "1"])?.success());
        assert_eq!(std::fs::read(&target)?, b"new");
        assert_eq!(std::fs::read(&backup)?, b"old");
        assert_eq!(
            std::fs::metadata(&target)?.permissions().mode() & 0o777,
            0o755
        );

        let outside = dir.0.join("outside");
        std::fs::write(&outside, b"safe")?;
        std::fs::remove_file(&backup)?;
        std::os::unix::fs::symlink(&outside, &backup)?;
        assert!(!run_install(&dir.0, &[target_arg, url, name, "", "", "1"])?.success());
        assert_eq!(std::fs::read(&target)?, b"new");
        assert_eq!(std::fs::read(&outside)?, b"safe");
        assert!(std::fs::symlink_metadata(&backup)?.file_type().is_symlink());

        std::fs::remove_file(&backup)?;
        assert!(run_install(&dir.0, &[target_arg, url, name, "", "", "0"])?.success());
        assert!(!backup.exists());
        assert_eq!(std::fs::read(&target)?, b"new");
        Ok(())
    }
}
