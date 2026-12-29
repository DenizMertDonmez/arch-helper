
arch-helper

Arch Linux ve türevi dağıtımlar için geliştirilen bu modüler sistem yardımcısı, farklı paket kaynaklarını tek bir merkezden güvenli biçimde yönetmeyi sağlar.

Öne Çıkan Özellikler

• Çoklu Kaynak Denetimi: Resmi depolar, AUR yardımcıları, Flatpak, Snap ve yerel AppImage dosyaları eşzamanlı olarak taranır.
• Yalıtılmış Çekirdek: İş mantığı arayüzden tamamen ayrı olarak çekirdek kütüphane içinde tutulur; kısmi sistem yükseltmeleri engellenir.
• Bellek ve Tip Güvenliği: Proje genelinde güvensiz kod blokları ile paniğe yol açabilecek zorunlu değer açma çağrıları derleyici seviyesinde yasaklanmıştır.
• Esnek Arayüz: Terminal arayüzünün yanı sıra gelecekteki masaüstü arayüzleri için ortak altyapı sunar.

Sistem Gereksinimleri

• Zorunlu Araçlar: Rust 1.86 veya üzeri, pacman-contrib, curl ve squashfs-tools.
• İsteğe Bağlı Araçlar: AUR desteği için paru veya yay, ek paket formatları için flatpak ve snapd.

Kurulum ve Yapılandırma

1. Depoyu yerel makinenize klonlayın ve proje dizinine geçin.
2. Örnek yapılandırma dosyasını ~/.config/arch-helper/config.toml konumuna kopyalayarak ayarlarınızı özelleştirin.
3. Testleri çalıştırmak için cargo test, terminal ekranını başlatmak için cargo run -p arch-helper-tui komutunu kullanın.

Kullanım Özeti

• Güncelleme Ekranı: Yön tuşları veya j/k ile gezinin, Space ile paket seçin, Tab ile kaynak filtreleyin ve Enter ile onay ekranını açın.
• Bakım Ekranı: 2 tuşuyla bakım sekmesine geçerek yetim paketleri, önbellek boyutunu, hatalı servisleri ve yapılandırma farklarını yönetin.
• AppImage Keşfi: Dizin içindeki dosyalar önce kullanıcı eşlemelerine, ardından gömülü ELF bilgilerine ve son olarak GitHub yayınlarına göre taranır.

Genişletilmiş Yol Haritası


Tamamlanan Aşamalar

• Çekirdek mimari ve çalışma alanı kurulumu
• Resmi depo, AUR, Flatpak ve Snap sağlayıcıları
• AppImage sürüm ve depo keşif mekanizması
• Etkileşimli terminal arayüzü ve sistem bakım araçları

Faz 1: Güvenlik ve Doğrulama

• Güncelleme öncesi kritik Arch Linux haberleri RSS kontrolü
• AppImage indirmeleri için imza doğrulama ve eski sürüm yedekleme
• AUR güncellemelerinde değişen betik dosyaları için fark görüntüleme

Faz 2: İleri Düzey Sistem Bakımı

• Yerel önbellekten eski paket sürümüne geri dönme aracı
• Depo aynaları için hız ve güncellik testi
• Çekirdek güncellemesi sonrası yeniden başlatma ve DKMS modül denetimi
• Kurulu paketler için eksik isteğe bağlı bağımlılık taraması

Faz 3: Otomasyon ve Masaüstü Desteği

• Arka plan bildirimleri ve JSON çıktısı sunan arayüzsüz CLI modu
• Güncelleme öncesi otomatik sistem anlık görüntüsü (snapshot) kancası
• Wayland uyumlu hafif masaüstü grafik arayüzü

Lisans

Bu proje GPL-3.0 lisansı ile lisanslanmıştır.
