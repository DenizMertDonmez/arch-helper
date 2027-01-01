# arch-helper

> Arch Linux ve türevi dağıtımlar için Pacman, AUR, Flatpak, Snap ve yerel AppImage paketlerini tek merkezden denetleyen, güvenli güncelleme ve sistem bakımı sunan modüler Rust yardımcısı.

**Sürüm:** 0.1.0 · **Rust:** 1.86+ (edition 2021) · **Lisans:** GPL-3.0

---

## Öne Çıkan Özellikler

- **Çoklu kaynak denetimi:** Resmi depolar, AUR yardımcıları, Flatpak, Snap ve yerel AppImage dosyaları paralel ve asenkron olarak taranır.
- **Yalıtılmış çekirdek:** İş mantığı arayüzden tamamen ayrı `arch-helper-core` kütüphanesinde tutulur. Kısmi sistem yükseltmeleri engellenir ve yetki gerektiren işlemler açık kullanıcı onayına sunulur.
- **Güvenli Rust kuralları:** `unsafe` kod blokları derleyici seviyesinde, `unwrap`/`expect` kullanımı Clippy seviyesinde yasaklanmıştır.
- **Modüler arayüz:** Terminal kullanıcı arayüzü (Ratatui) güncelleme ve sistem bakımı sekmeleri sunar; masaüstü GUI için ortak çekirdek altyapı hazırdır.
- **AppImage otomatik keşfi ve doğrulama:** Dosyalar çalıştırılmadan ELF/SquashFS bilgileri okunur, GitHub depoları ve kararlı sürümler denetlenir; indirilen dosya GitHub SHA-256 özeti veya `.sig`/`.asc` GPG imzasıyla doğrulanır ve eski sürüm `.bak` olarak saklanır.
- **Sistem bakımı:** Yetim paketler, paket önbelleği, başarısız systemd birimleri ve `.pacnew`/`.pacsave` dosyaları tek ekrandan incelenir.
- **Kritik haber denetimi:** Güncelleme öncesi Arch Linux RSS haber akışı (`archlinux.org/feeds/news/`) okunur; kritik görülen haberler onay ekranında uyarı olarak gösterilir.
- **AUR betik farkı:** AUR güncellemelerinde son commit'te değişen `PKGBUILD`, `.install`, betik ve yama dosyalarının farkı güncelleme öncesinde görüntülenebilir.

---

## Desteklenen Kaynaklar

| Kaynak | Denetim | Güncelleme komutu | Yetki |
| :--- | :--- | :--- | :--- |
| **Pacman** | `checkupdates --nocolor` (`pacman-contrib`; çıkış 2 = güncel, `[ignored]` satırları atlanır) | `pacman -Syu` (tam sistem yükseltmesi) | Root (`sudo`) |
| **AUR** | `<yardımcı> -Qua --color never` (`paru` / `yay`; sessiz çıkış 1 = güncel) | `<yardımcı> -S --needed <paket...>` | ToolManaged (root değil) |
| **Flatpak** | `flatpak remote-ls --updates ...` + `flatpak list ...` (kimlik `uygulama//dal`) | `flatpak update <id...>` | ToolManaged |
| **Snap** | `snap refresh --list` + `snap list` | `snap refresh <id...>` | Root (`sudo`) |
| **AppImage** | Dizin taraması + ELF `.upd_info` + GitHub Releases | Kullanıcı düzeyinde doğrulanan kurulum betiği (eski sürüm `.bak` yedeği) | User |

Ortak davranışlar:

- Sağlayıcılar `JoinSet` ile paralel çalışır; her birinin ayrı zaman aşımı vardır ve bir sağlayıcının hatası diğerlerini durdurmaz.
- `disabled` yapılandırmasıyla istenmeyen kaynaklar kapatılabilir; kullanılamayan sağlayıcılar "Atlandı" olarak raporlanır.
- Tanınmayan çıktı biçimi, geçerli güncelleme yoksa "sistem güncel" sanılmaz; ayrıştırma hatası döndürülür.
- Seçim boşsa güncelleme komutu üretilmez (`noop`).

---

## Kurulum ve Gereksinimler

| Araç | Durum | Kullanım |
| :--- | :--- | :--- |
| **Rust 1.86+** | Zorunlu | Derleme ve çalıştırma |
| **pacman-contrib** | Zorunlu | Pacman denetimi için `checkupdates`; bakım için `paccache` ve `pacdiff` |
| **curl** | AppImage ve haberler için zorunlu | GitHub API sorguları, indirme ve RSS akışı |
| **squashfs-tools** | AppImage metadata için gerekli | Sürümsüz adlarda `unsquashfs -cat` ile `.desktop` okuma |
| **coreutils** | Zorunlu | AppImage SHA-256 doğrulaması için `sha256sum` |
| **gpg** (`gnupg`) | İmzalı AppImage için gerekli | `.sig`/`.asc` GPG imza doğrulaması |
| **git** | AUR betik farkı için gerekli | AUR deposunun kısmi klonu ve `diff-tree` |
| **paru** veya **yay** | İsteğe bağlı | AUR desteği |
| **flatpak** | İsteğe bağlı | Flatpak desteği |
| **snapd** (`snap`) | İsteğe bağlı | Snap desteği |

### Hızlı Başlangıç

```bash
git clone https://github.com/DenizMertDonmez/arch-helper.git
cd arch-helper

mkdir -p ~/.config/arch-helper
cp config.example.toml ~/.config/arch-helper/config.toml

# Birim testleri
cargo test --workspace

# Terminal arayüzünü başlat
cargo run -p arch-helper-tui
```

---

## Yapılandırma

Ayarlar `$XDG_CONFIG_HOME/arch-helper/config.toml` dosyasından, değişken tanımlı değilse `~/.config/arch-helper/config.toml` yolundan okunur. Dosya yoksa varsayılanlar kullanılır; bozuk TOML veya bilinmeyen alan hata verir.

```toml
# ~/.config/arch-helper/config.toml
check_timeout_secs = 60
disabled = []            # örn. ["snap"]
# aur_helper = "paru"    # "paru" | "yay"; boşsa önce paru, sonra yay denenir

[appimage]
directory = "~/Applications"
verify = true            # GitHub SHA-256 özeti veya .sig/.asc imzası zorunlu
backup = true            # eski sürümü <dosya>.bak olarak sakla

[appimage.repos]
# "AppImage adı" = "sahip/repo"
"Obsidian" = "obsidianmd/obsidian-releases"

[news]
enabled = true
url = "https://archlinux.org/feeds/news/"
```

| Ayar | Varsayılan | Açıklama |
| :--- | :--- | :--- |
| `check_timeout_secs` | `60` | Sağlayıcı ve bakım taramalarının zaman aşımı; `0` geçersizdir |
| `disabled` | `[]` | Taranmayacak kaynaklar (`pacman`, `aur`, `flatpak`, `snap`, `appimage`) |
| `aur_helper` | boş | Tercih edilen AUR yardımcısı (`paru` veya `yay`) |
| `appimage.directory` | `~/Applications` | Taranacak AppImage dizini; `~` genişletilir |
| `appimage.repos` | `{}` | AppImage adı ile GitHub `sahip/repo` eşlemesi; biçim doğrulanır |
| `appimage.verify` | `true` | İndirme için GitHub SHA-256 özeti veya `.sig`/`.asc` imza doğrulaması; ikisi de yoksa hata verilir |
| `appimage.backup` | `true` | Güncellemede eski dosyayı `<dosya>.bak` olarak sakla |
| `news.enabled` | `true` | Güncelleme öncesi Arch Linux haber RSS denetimi |
| `news.url` | `https://archlinux.org/feeds/news/` | RSS akışı adresi; yalnız `https://` kabul edilir |

---

## Kullanım

### Güncelleme Ekranı

`cargo run -p arch-helper-tui` etkileşimli bir terminalde başlatılır. Sağlayıcı sonuçları tarama sürerken listeye eklenir.

| Tuş | İşlev |
| :--- | :--- |
| `↑` / `↓` veya `j` / `k` | Listede gezin |
| `Space` | Paket seçimini değiştir |
| `a` | Tüm paketlerin seçimini değiştir |
| `Tab` | Kaynak filtresini döndür |
| `r` | Yeniden tara |
| `e` | Tarama hatalarını göster |
| `h` | Arch Linux haberlerini göster |
| `d` | Seçili AUR paketinin değişen betik dosyaları farkını göster |
| `Enter` veya `u` | Güncelleme komutlarını önizle |
| `y` / `Enter` | Önizlemeyi onayla ve çalıştır |
| `n` / `Esc` | Önizlemeyi iptal et |
| `q` / `Esc` | Çıkış (özellikle `Ctrl+C` da çıkar) |

- Pacman paketleri birlikte seçilir çünkü Arch tam sistem yükseltmesi gerektirir; seçimi değiştirmek tüm Pacman paketlerini etkiler.
- Komutlar kaynak sırasıyla çalıştırılır ve ilk başarısız komutta durur.
- Çalıştırma sırasında arayüz askıya alınır; terminal çıktısı ve parola istemleri normal terminalde görünür. Enter'a bastıktan sonra arayüz yeniden taranır.
- AppImage sağlayıcısı son beş GitHub yayını arasından `.AppImage` içeren en yeni kararlı yayını seçer; uygun yayın yoksa güncelleme listelemez. Güncellemede indirilen dosya GitHub SHA-256 özeti ve varsa `.sig`/`.asc` GPG imzasıyla doğrulanır; eski dosya `<dosya>.bak` olarak yedeklenir.
- Haber denetimi tamamlanmadan güncelleme önizlemesi açılmaz. `news.enabled = false` ise denetim "Kapalı" olarak atlanır.
- AUR güncellemelerinde `d` tuşu seçili paketin son commit'teki betik farkını gösterir. Fark penceresi açıkken `↑`/`↓` kaydırır, `Esc`/`q`/`Enter`/`d` kapatır.

### Sistem Bakımı Ekranı

`2`, sağ/sol ok veya `Shift+Tab` ile Sistem Bakımı sekmesine, `1` ile güncellemelere geçilir.

| Tuş | İşlev |
| :--- | :--- |
| `↑` / `↓` veya `j` / `k` | Listede gezin |
| `a` | Çok eylemli öğede eylemi değiştir |
| `Enter` veya `u` | Eylem komutunu önizle |
| `y` / `Enter` | Eylemi onayla ve çalıştır |
| `n` / `Esc` | Eylemi iptal et |
| `r` | Bakım taramasını yenile |
| `e` | Bakım hatalarını göster |
| `q` / `Esc` | Çıkış |

Eylemler normal terminalde çalışır, ilk hatada durur ve ardından taramalar yenilenir.

| Kategori | Denetim | Eylem | Yetki |
| :--- | :--- | :--- | :--- |
| **Yetim paketler** | `pacman -Qtdq` | Tekil veya tüm yetimler için `pacman -Rns` | Root |
| **Paket önbelleği** | `/var/cache/pacman/pkg` boyutu; `paccache -dk2 -vv -z` kuru çalışması (2 sürüm korunur) | Aday varsa `paccache -rk2` | Root |
| **Başarısız birimler** | `systemctl --failed --plain --no-legend --no-pager` | `journalctl -xeu <birim>`; yalnız `.service` için `systemctl restart <birim>` | User / Root |
| **Yapılandırma farkları** | `/etc` altında sembolik bağları takip etmeden `.pacnew`/`.pacsave` taraması | `pacdiff` varsa `env DIFFPROG=diff pacdiff --find` | Root |

Ek notlar:

- Paket adları, systemd birim adları ve GitHub depoları komutlara girmeden önce doğrulanır; `-` ile başlayan değerler seçenek olarak yorumlanmamaları için elenir.
- Önbellek hesabında `.sig` dosyalarının boyutu hesaba katılır, paket sayısına eklenmez. Okunamayan `/etc` alt dizinleri özet sayacında raporlanır.
- `paccache` bulunamazsa önbellek boyutu yine raporlanır; `pacdiff` yoksa yapılandırma dosyaları yalnızca listelenir.

### AppImage Otomatik Keşfi

Sağlayıcı, yapılandırılan AppImage dizinindeki normal dosyaları tarar. Depo çözümleme sırası:

1. `appimage.repos` manuel eşlemeleri (en uzun önek eşleşmesi)
2. ELF `.upd_info` bölümündeki GitHub deposu (`gh-releases-zsync` veya GitHub `zsync` adresi)
3. Keşif önbelleği: `$XDG_CACHE_HOME/arch-helper/discovered_repos.json` veya `~/.cache/arch-helper/discovered_repos.json`
4. GitHub aramasında adla eşleşen, çatallanmadığı ve arşivlenmediği bildirilen depoların yıldız sayısına göre değerlendirilmesi

Sürüm önce dosya adından okunur. Dosya adı sürümsüzse SquashFS içindeki `X-AppImage-Version` alanı için `unsquashfs` kullanılır. AppImage dosyası çalıştırılmaz; GitHub sorguları ve indirme için `curl` gerekir.

Yıldız sayısı bir deponun resmî olduğunu kanıtlamaz. Otomatik bulunan eşlemeleri güncelleme öncesinde kontrol edin. GitHub dışında barındırılan zsync adreslerinden GitHub deposu çıkarılamaz. Sayısal sürüm veya uygun GitHub Release dosyası bulunamazsa sağlayıcı hata bildirir.

### AppImage Doğrulama ve Yedekleme

`appimage.verify = true` (varsayılan) iken her AppImage güncellemesi için yayında doğrulama bilgisi aranır:

- GitHub Releases API'sinin asset `digest` alanındaki `sha256:<64 onaltılık>` özeti,
- AppImage dosyasıyla aynı adı taşıyan `.sig` veya `.asc` ayrık imza dosyası (`https://github.com/` adresli).

İkisinden biri yoksa güncelleme reddedilir; `appimage.verify = false` yapılarak bu zorunluluk kapatılabilir (önerilmez). Biçimi bozuk özet veya desteklenmeyen özet algoritması da hatadır. Kurulum betiği önce indirilen dosyanın SHA-256 özetini `sha256sum` ile, ardından varsa `.sig`/`.asc` dosyasını `gpg --batch --quiet --verify` ile doğrular. GPG doğrulaması için geliştiricinin açık anahtarının kullanıcının GPG anahtar halkasında bulunması gerekir; `gpg` yoksa veya doğrulama başarısızsa güncelleme durur ve mevcut dosya değişmez.

`appimage.backup = true` (varsayılan) iken doğrulama başarılı olduktan sonra eski dosya değiştirilmeden önce `<dosya>.bak` yoluna taşınır. Aynı adlı güncellemede yeni dosya atomik olarak hedefe taşınır ve taşıma başarısız olursa yedek geri yüklenir; dosya adı değişen güncellemede eski dosya yine `.bak` olarak korunur ve yeni adla kurulur. Yedek yolu sembolik bağ veya dizin ise işlem reddedilir; önceki `.bak` dosyası yeni yedekle değiştirilir. `appimage.backup = false` iken eski dosya yedeklenmez. Geçici indirme ve imza dosyaları hata durumunda temizlenir.

### Arch Linux Haber Denetimi

`archlinux.org/feeds/news/` RSS akışı `curl` ile indirilir; en yeni 10 haber başlık, bağlantı, yayın tarihi ve özetle ayrıştırılır. Akış `check_timeout_secs` süresi içinde okunamazsa veya tanınmayan biçimdeyse hata raporlanır; bu hata güncellemeyi engellemez, onay penceresinde ve `e` ile açılan hata listesinde görünür.

Başlık veya özette aşağıdaki ifadelerden biri geçen haberler kritik olarak işaretlenir:

`manual intervention`, `manual action`, `manual step`, `requires manual`, `require manual`, `must be updated`, `must be replaced`, `to be replaced`, `breaking`, `critical`, `data loss`, `unbootable`, `boot failure`, `fails to boot`, `remote code execution`, `security advisory`, `cve-`, `downgrade`, `incompatible`, `reinstall`, `migrat`, `keyring`, `urgent`.

Bu liste sezgiseldir; hiçbir haberi kaçırmayacağı garanti edilmez. Güncelleme onay penceresinde kritik haberler başlık ve bağlantılarıyla uyarı olarak listelenir, `h` ile tüm son haberler kaydırılabilir pencerede okunabilir. Akış metnindeki HTML etiketleri kaldırılır, XML/HTML varlıkları çözülür, denetim karakterleri temizlenir ve metin uzunlukları sınırlanır.

### AUR Betik Farkı

AUR güncelleme önerisinde `d` tuşu, `https://aur.archlinux.org/<paket>.git` deposunu geçici bir dizine `git clone --depth 2 --single-branch --no-checkout` ile klonlar ve son commit'in betik dosyası değişikliklerini `git diff-tree --root -r -p` ile gösterir. `PKGBUILD` ile `.install`, `.sh`, `.bash`, `.zsh`, `.py`, `.pl`, `.rb`, `.patch` ve `.diff` uzantılı dosyalar gösterilir; `.SRCINFO` ve diğer dosyalar atlanır. Değişen betik dosyası yoksa pencere bunu bildirir.

Fark en fazla 400 satır ve 40.000 karakter ile sınırlanır; denetim karakterleri ve sekmeler boşluğa çevrilir. Geçici dizin işlem bitince veya hata halinde silinir. `git` eksikse, paket adı geçersizse veya ağ hatası oluşursa fark penceresi hatayı gösterir; güncelleme listesi ve diğer işlemler etkilenmez.

---

## Mimari

### Genel Akış

```text
┌──────────────────────────────┐
│        arch-helper-tui       │
│   Güncellemeler  |  Bakım    │
└──────────────┬───────────────┘
               │
┌──────────────▼───────────────┐
│        arch-helper-core      │
│  UpdateManager / Maintenance │
│  NewsChecker / CommandRunner │
│  Config                      │
└──────┬───────────────┬───────┘
       │               │
PackageProvider x5   Bakım taramaları x4   Arch haber RSS
```

### Workspace Yapısı

```text
arch-helper/
├── Cargo.toml                  # Workspace ve ortak lint kuralları
├── config.example.toml         # Örnek yapılandırma
├── clippy.toml                 # Testlerde unwrap/expect istisnası
├── README.md
├── LICENSE
└── crates/
    ├── core/                   # arch-helper-core
    │   └── src/
    │       ├── lib.rs
    │       ├── command.rs
    │       ├── config.rs
    │       ├── error.rs
    │       ├── maintenance.rs
    │       ├── manager.rs
    │       ├── models.rs
    │       ├── news.rs
    │       ├── provider.rs
    │       └── providers/
    │           ├── mod.rs
    │           ├── pacman.rs
    │           ├── aur.rs
    │           ├── flatpak.rs
    │           ├── snap.rs
    │           ├── appimage.rs
    │           └── appimage/discovery.rs
    ├── tui/                    # arch-helper-tui
    │   └── src/
    │       ├── main.rs
    │       ├── state.rs
    │       ├── terminal.rs
    │       ├── view.rs
    │       ├── maintenance.rs
    │       └── maintenance_view.rs
    └── gui/                    # arch-helper-gui (şu an yer tutucu)
        └── src/main.rs
```

| Crate / Bileşen | Görev |
| :--- | :--- |
| `arch-helper-core` | Sağlayıcılar, komut çalıştırma, yapılandırma, güncelleme/bakım yöneticileri, Arch haber denetimi, hata modeli |
| `arch-helper-tui` | Ratatui/crossterm tabanlı güncelleme, sistem bakımı ve haber arayüzü |
| `arch-helper-gui` | Masaüstü GUI için ayrılmış crate; henüz yalnızca yer tutucu mesaj basar |

### Çekirdek Modüller

| Modül | Sorumluluk |
| :--- | :--- |
| `provider.rs` | `PackageProvider` trait'i: `name`, `is_available`, `check_updates`, `build_update_command`, isteğe bağlı `item_origin` ve `preview_diff` |
| `models.rs` | `PackageSource`, `UpdateItem`, `PrivilegeLevel` (`User`, `ToolManaged`, `Root`) ve `CommandSpec` |
| `manager.rs` | `UpdateManager`: sağlayıcıları `JoinSet` ile paralel çalıştırır, sonuçları akış olarak bildirir, zaman aşımı ve hata yalıtımı sağlar |
| `command.rs` | `CommandRunner`: kabuk kullanmadan doğrudan süreç başlatır; sabit locale, kapalı stdin, zaman aşımı ve `kill_on_drop(true)` uygular |
| `config.rs` | Yapılandırma yükleme, varsayılanlar, `~` genişletme ve doğrulama |
| `error.rs` | `thiserror` tabanlı `CoreError` hata türleri |
| `maintenance.rs` | `MaintenanceManager`: dört bakım kategorisini paralel tarar, sonuçları akış olarak bildirir |
| `news.rs` | `NewsChecker`: Arch Linux RSS akışını `curl` ile indirir, ayrıştırır ve kritik haberleri sezgisel olarak işaretler |
| `providers/` | Pacman, AUR (son commit betik farkı), Flatpak, Snap ve AppImage sağlayıcıları; AppImage için ELF/SquashFS keşfi (`discovery.rs`) |
| `tui/` | Durum yönetimi, güncelleme/bakım/haber görünümleri, terminal oturumu ve komut yürütme |

---

## Güvenlik Modeli

- **Kısmi yükseltme yasağı:** Pacman için seçimden bağımsız olarak her zaman tam `pacman -Syu` komutu üretilir; TUI'de tüm Pacman paketleri birlikte seçilir.
- **Açık kullanıcı onayı:** Taramalar salt okunurdur. Güncelleme ve bakım eylemleri önce komut önizlemesi gösterilir, yalnız `y`/`Enter` onayından sonra çalıştırılır.
- **Haber akışı güvenliği:** `news.url` yalnız `https://` kabul eder. RSS akışı kabuksuz `curl` ile (`--fail --location --max-time`, URL'den önce `--`) indirilir; başlık ve özetteki HTML etiketleri kaldırılır, denetim karakterleri temizlenir, öğe ve metin uzunlukları sınırlanır. Kritik haberler güncelleme onayından önce gösterilir.
- **AUR fark güvenliği:** Paket adı 128 karaktere kadar `[A-Za-z0-9@._+-]` ile doğrulanır ve alfanümerik olmayan karakterle başlayamaz. Depo sabit `https://aur.archlinux.org/<paket>.git` adresinden kabuksuz `git` ile kullanıcıya özel `0700` geçici dizine `--depth 2 --no-checkout` klonlanır; `--no-ext-diff --no-textconv --no-color` kullanıcı git ayarlarının harici komut çalıştırmasını engeller. Fark 400 satır/40.000 karakterle sınırlanır, denetim karakterleri temizlenir ve geçici dizin her durumda silinir.
- **Yetki seviyeleri:** `User` doğrudan çalışır; `ToolManaged` (AUR yardımcıları, Flatpak) yetkiyi kendi yönetir; `Root` eylemler TUI tarafından `sudo` ile çalıştırılır. AUR yardımcıları root olarak başlatılmaz.
- **Kabuk güvenliği:** Komutlar `sh -c` olmadan program ve argüman dizisiyle çalıştırılır. Tek shell kullanımı AppImage için sabit kurulum betiğidir; dış argümanlar konumsal verilir.
- **Girdi doğrulama:** Paket adları, systemd birimleri, GitHub depoları (`sahip/repo`), indirme ve imza adresleri (`https://github.com/`) ve SHA-256 özetleri (64 onaltılık karakter) doğrulanır. `-` ile başlayan kimlikler elenir.
- **Dosya güvenliği:** AppImage taranırken çalıştırılmaz; ELF/SquashFS okumaları sınır ve checked aritmetik kontrolleriyle yapılır. Kurulumda geçici dosyalar hedef dizinde `mktemp` ile oluşturulur, symlink/çakışma ve güvensiz yedek yolu reddedilir; indirilen dosya SHA-256 özeti ve/veya GPG imzasıyla doğrulanır, eski dosya `.bak` olarak yedeklenir ve hata halinde korunur.
- **Rust güvenliği:** Çalışma alanında `unsafe_code = "forbid"`, Clippy'de `unwrap_used = "deny"` ve `expect_used = "deny"` tanımlıdır. `clippy.toml` yalnız testlerde `unwrap`/`expect` istisnası verir.

---

## Test Altyapısı

Birim testleri modüllerin içinde `#[cfg(test)] mod tests` bloklarında yer alır. Testler gerçek paket yöneticisi veya ağ erişimi gerektirmez; geçici dizinler, sahte sağlayıcılar, sanal Tokio zamanı (`start_paused = true`) ve sahte `curl`/`gpg` betikleri kullanır.

### Çalıştırma

```bash
cargo test --workspace
cargo check --workspace
cargo clippy --workspace
```

`cargo test --workspace` toplam **59 birim testi** çalıştırır: **54** `arch-helper-core`, **5** `arch-helper-tui`, **0** `arch-helper-gui`.

### Test Kapsamı

| Paket / modül | Test | Kapsam |
| :--- | :---: | :--- |
| `core::command` | 4 | Çıktı/çıkış kodu yakalama, sıfır dışı hata, zaman aşımı, eksik program hatası |
| `core::config` | 2 | Örnek yapılandırmanın ayrıştırılması ve doğrulanması, haber URL kuralları ve varsayılanları |
| `core::manager` | 1 | Paralel çalışma ve zaman aşımı yalıtımı |
| `core::maintenance` | 5 | Yetim paket eylemleri, başarısız birim ayrıştırma, `paccache` adayları, sembolik bağsız tarama, boyut biçimlendirme |
| `core::news` | 6 | RSS/CDATA ve varlık çözümleme, HTML temizleme, kritik haber sezgiseli, bozuk akış hatası, denetim karakteri/uzunluk sınırları, öğe sayısı sınırı |
| `core::providers` (ortak) | 6 | Ok satırı ayrıştırma, `[ignored]` atlama, bilinmeyen satır toleransı/hata, bozuk satır reddi, `ids_for` kaynak ve seçenek filtresi |
| `core::providers::pacman` | 4 | Güncelleme ve `[ignored]` ayrıştırma, çıkış 2 = güncel, çıkış 1 = hata, bilinmeyen biçim hatası |
| `core::providers::aur` | 6 | Yardımcı çıktısı ayrıştırma, sessiz çıkış 1 = güncel, stderr hatalı çıkış, paket adı doğrulama, betik farkı filtreleme/temizleme/kısaltma, geçersiz ad reddi |
| `core::providers::flatpak` | 3 | Uzak/kurulu sürüm birleştirme ve tekilleştirme, boş çıktı, bozuk çıktı hatası |
| `core::providers::snap` | 2 | Güncelleme tablosu ayrıştırma, güncel mesajı/boş çıktı |
| `core::providers::appimage` | 10 | Kararlı yayın seçimi, depo seçimi/önceliği, sürüm/varyant karşılaştırma, asset ve imza/özet doğrulama seçimi, indirme komutu, kurulum betiği, yedekleme |
| `core::providers::appimage::discovery` | 5 | ELF64 `.upd_info` okuma, önbellek turu, güncelleme bilgisi ayrıştırma, `.desktop` anahtarları, geçersiz ELF/SquashFS başlıkları |
| `tui::state` + `tui::maintenance` | 5 | Akışlı sonuçlarda odak/seçim, filtre döngüsü, plan bekleme/`sudo` önizlemesi, bakım odağı/eylem döngüsü, haber taraması bekleme/kritik haber listesi |
| `gui` | 0 | Henüz yer tutucu |

---

## Yol Haritası

### Tamamlanan Aşamalar

- [x] Cargo workspace ve `arch-helper-core` trait mimarisi
- [x] Pacman (`checkupdates`), AUR (`paru`/`yay`), Flatpak ve Snap sağlayıcıları
- [x] AppImage otomatik depo keşfi, sürüm tespiti ve GitHub Releases güncelleme denetimi
- [x] Etkileşimli Ratatui TUI: güncelleme listesi, seçim, filtre, komut önizleme/onay ve sıralı çalıştırma
- [x] Sistem bakımı: yetim paketler, paket önbelleği, başarısız birimler, `.pacnew`/`.pacsave` farkları
- [x] Güncelleme öncesi kritik Arch Linux haberleri RSS kontrolü
- [x] AppImage indirmeleri için imza doğrulama ve eski sürüm yedekleme
- [x] AUR güncellemelerinde değişen betik dosyaları için fark görüntüleme
- [x] Paylaşılan ayrıştırıcılar, AppImage keşfi, komut çalıştırıcı ve TUI durumu için birim testleri

### Faz 2: İleri Düzey Sistem Bakımı

- [ ] Yerel önbellekten eski paket sürümüne geri dönme aracı
- [ ] Depo aynaları için hız ve güncellik testi
- [ ] Çekirdek güncellemesi sonrası yeniden başlatma ve DKMS modül denetimi
- [ ] Kurulu paketler için eksik isteğe bağlı bağımlılık taraması

### Faz 3: Otomasyon ve Masaüstü Desteği

- [ ] Arka plan bildirimleri ve JSON çıktısı sunan arayüzsüz CLI modu
- [ ] Güncelleme öncesi otomatik sistem anlık görüntüsü (snapshot) kancası
- [ ] Wayland uyumlu hafif masaüstü grafik arayüzü

---

## Lisans

Bu proje GPL-3.0 lisansı ile lisanslanmıştır. Ayrıntılar için [LICENSE](LICENSE) dosyasına bakın.
