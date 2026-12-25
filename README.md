arch-helper

arch-helper, Arch Linux ve Arch tabanlı dağıtımlar için Pacman, AUR, Flatpak, Snap ve AppImage paketlerini tek bir noktadan denetlemek ve güvenli biçimde yönetmek amacıyla Rust ile geliştirilen modüler bir sistem ve güncelleme yardımcısıdır.

Özellikler

• Çok Kaynaklı Güncelleme Denetimi: Resmi depolar (checkupdates), AUR (paru / yay), Flatpak, Snap ve yerel AppImage dosyalarını paralel ve asenkron olarak sorgular.
• Güvenli Mimari: Tüm iş mantığı arayüz katmanlarından bağımsız arch-helper-core kütüphanesi içinde izole edilmiştir. Kısmi yükseltmeleri (pacman -S) önler ve yetki gerektiren işlemleri açık kullanıcı onayına sunar.
• Sıkı Kod Güvenliği: unsafe kod blokları ile .unwrap() / .expect() kullanımı derleyici ve Clippy seviyesinde yasaklanmıştır.
• Modüler Arayüz Desteği: Terminal kullanıcı arayüzü (ratatui) ve masaüstü grafik arayüzü (GUI) için ortak çekirdek altyapısı sunar.

Proje Yapısı

Kodu Göster
Diyagram SVG'sini indir

Gereksinimler

• Rust (1.86 veya üzeri)
• pacman-contrib (checkupdates komutu için önerilir)
• İsteğe bağlı: paru veya yay (AUR desteği için), flatpak, snapd
bash
sudo pacman -S rustup pacman-contrib
rustup default stable
Kodu dikkatli kullanın.

Kurulum ve Çalıştırma

Depoyu klonlayın ve çalıştırın:
bash
git clone https://github.com/DenizMertDonmez/arch-helper.git
cd arch-helper

# Birim testlerini çalıştırın
cargo test

# Terminal arayüzünü başlatın
cargo run -p arch-helper-tui
Kodu dikkatli kullanın.

Yapılandırma

Uygulama ayarları ~/.config/arch-helper/config.toml dosyasından okunur. Örnek yapılandırma için depodaki config.example.toml dosyasını kopyalayabilirsiniz:
bash
mkdir -p ~/.config/arch-helper
cp config.example.toml ~/.config/arch-helper/config.toml
Kodu dikkatli kullanın.

Yol Haritası

• [x] Cargo Workspace ve çekirdek trait mimarisi (arch-helper-core)
• [x] Pacman (checkupdates) sağlayıcısı
• [x] AUR (paru / yay) sağlayıcısı
• [x] Flatpak ve Snap sağlayıcıları
• [ ] AppImage yerel klasör tarama ve GitHub Releases güncelleme denetimi
• [ ] Etkileşimli Ratatui TUI ekranı (paket seçimi ve güncelleme yürütme)
• [ ] Sistem bakımı araçları (yetim paketler, önbellek temizliği, .pacnew kontrolü)
• [ ] Masaüstü GUI arayüzü

Lisans

GPL

### AppImage otomatik keşfi

Sağlayıcı, yapılandırılan AppImage dizinindeki normal dosyaları tarar.
`appimage.repos` eşlemeleri önceliklidir. Eşleme yoksa ELF
`.upd_info` bölümündeki GitHub deposu kullanılır. Depo bulunamazsa
GitHub aramasında adla eşleşen, çatallanmadığı ve arşivlenmediği bildirilen
depolar yıldız sayısına göre değerlendirilir. Bulunan eşlemeler
`$XDG_CACHE_HOME/arch-helper/discovered_repos.json` dosyasına, değişken
tanımlı değilse `~/.cache/arch-helper/discovered_repos.json` dosyasına yazılır.
Yanlış eşlemeler manuel yapılandırmayla geçersiz kılınabilir.

Sürüm önce dosya adından okunur. Dosya adı sürümsüzse SquashFS içindeki
`X-AppImage-Version` alanı için `unsquashfs` kullanılır. AppImage dosyası
çalıştırılmaz. GitHub sorguları ve indirme için `curl` gerekir.

Yıldız sayısı bir deponun resmî olduğunu kanıtlamaz. Otomatik bulunan
eşlemeleri güncelleme öncesinde kontrol edin. GitHub dışında barındırılan
zsync adreslerinden GitHub deposu çıkarılamaz. Sayısal sürüm veya uygun
GitHub Release dosyası bulunamazsa sağlayıcı hata bildirir.

### Etkileşimli terminal arayüzü

`cargo run -p arch-helper-tui` ile başlatın. Sağlayıcı sonuçları tarama
sürerken listeye eklenir. Ok tuşları veya `j/k` ile gezinip `Space` ile
seçimi değiştirin. `a` tüm paketlerin seçimini değiştirir. `Tab` kaynaklar
arasında filtreler, `r` yeniden tarar, `e` tarama hatalarını gösterir,
`q` veya `Esc` çıkar.

Pacman paketleri birlikte seçilir çünkü Arch tam sistem yükseltmesi
gerektirir. `Enter` veya `u` komut önizlemesini açar. Onay için `y` veya
`Enter`, iptal için `n` veya `Esc` kullanın. Güncellemeler sırayla
çalıştırılır ve ilk başarısız komutta durur. Terminal çıktısını ve parola
istemlerini normal terminalde görebilirsiniz. Enter'a bastıktan sonra
arayüz yeniden tarama yapar.

AppImage sağlayıcısı son beş GitHub yayını arasından AppImage dosyası
içeren en yeni kararlı yayını seçer. Uygun yayın yoksa güncelleme
listelemez.

### Sistem bakımı

TUI'de `2`, sağ/sol ok veya `Shift+Tab` ile Sistem Bakımı sekmesine geçin.
`1` ile güncellemelere dönün. Bakım taraması yetim paketleri, paket
önbelleğini, başarısız birimleri ve `/etc` altındaki `.pacnew`/`.pacsave`
dosyalarını inceler. Okunamayan alt dizinler durum özetinde sayılır.

Oklar veya `j/k` ile öğe seçin. Birden fazla eylemi olan öğelerde `a` ile
eylemi değiştirin. `Enter` veya `u` komut önizlemesini açar. `y` veya
`Enter` onaylar. `r` bakım taramasını yeniler, `e` hataları gösterir.
Eylemler normal terminalde çalışır ve ardından taramalar yenilenir.
Önbellek hesabı için `paccache`, farkları açmak için `pacdiff` gerekir.
