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

MIT
