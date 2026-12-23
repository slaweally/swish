<p align="center"><img src="assets/mascot/hero.png" alt="Swish, temizlikçi tavşan" width="200"></p>

# Swish: Windows için ücretsiz, açık kaynaklı CCleaner alternatifi

[![Son sürüm](https://img.shields.io/github/v/release/slaweally/swish?color=2ec27e)](https://github.com/slaweally/swish/releases/latest)
[![İndirmeler](https://img.shields.io/github/downloads/slaweally/swish/total?color=2ec27e)](https://github.com/slaweally/swish/releases)
[![CI](https://github.com/slaweally/swish/actions/workflows/ci.yml/badge.svg)](https://github.com/slaweally/swish/actions/workflows/ci.yml)
[![Lisans: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

**Swish. Hafif. Hızlı. Tertemiz.** :)

Swish tek bir küçük programda Windows temizleyici, kayıt defteri temizleyici ve program kaldırıcıdır. Gereksiz dosyaları ve tarayıcı izlerini siler, bozuk kayıt defteri girdilerini düzeltir, programları arkalarında bıraktıkları klasör ve anahtarlarla birlikte kaldırır, Windows ile başlayanları yönetir, Windows 10 ve 11'deki hazır uygulamaları ve telemetriyi temizler, silinmeyen dosyaları sağ tık menüsünden siler. Her şey ücretsiz: Pro sürüm, reklam, ek yazılım ve takip yok.

Siz listeyi görmeden hiçbir şey silinmez ve liste her satırın nerede temizlik yapacağını söyler. Kayıt defteri anahtarları önce `.reg` yedeğine alınır, artık klasörler Geri Dönüşüm Kutusu'na gider, açık programlar atlanır; isterseniz normal bir kapatma isteğiyle kapattırabilirsiniz, zorla kapatma ancak ikinci kez onaylarsanız yapılır. Her temizlik, sildiklerinin günlüğünü yazar. Kural dosyalarına ek olarak Swish, diğer Chromium ve Electron programlarının ve Microsoft Store uygulamalarının önbelleklerini de bulur; yalnızca sabit bir önbellek klasörü listesine bakar, çerezlere, oturumlara, kayıtlara ve belgelere hiç dokunmaz. Disk haritası, bir sürücüyü neyin doldurduğunu gösterir. Temizlik kuralları okuyabileceğiniz düz XML dosyalarıdır. Swish Rust ile yazıldı, tek bir taşınabilir `swish.exe` olarak gelir (yaklaşık 19 MB) ve yalnızca güncelleme için GitHub'a bağlanır, bunu kapatabilirsiniz.

[English](README.md) · [Sorun bildir](https://github.com/slaweally/swish/issues) · [Dil ekle](CONTRIBUTING.md)

## İndirme

Son sürümü [Sürümler sayfasından](https://github.com/slaweally/swish/releases/latest) indirin:

- **`swish.exe`**: indirip çalıştırın. Kurulum penceresi **Kur** (Başlat menüsü kaydı, Ayarlar > Uygulamalar'dan kaldırma) ya da **Taşınabilir çalıştır** (hiçbir şey kurulmaz) seçeneklerini sunar.

Exe henüz imzalı değil, bu yüzden Windows SmartScreen ilk açılışta uyarı verebilir. İndirmeyi doğrulamak isterseniz her dosyanın yanında bir `.sha256` dosyası vardır.

![Swish ana sayfa](docs/screenshot-dashboard.png)

![Swish temizleyici](docs/screenshot-cleaner.png)

![Swish ince ayarlar](docs/screenshot-finetuning.png)

## Katkıda bulunanlar

Temizlik kuralları [BleachBit](https://github.com/bleachbit/bleachbit) kaynaklıdır, kaldırma sonrası artık tespiti [Bulk Crap Uninstaller](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller) fikirlerini izler, ince ayarlar sayfası [Win11Debloat](https://github.com/Raphire/Win11Debloat) verilerini kullanır. Ayrıntılar [NOTICE.md](NOTICE.md) içinde. Lisans: GPL-3.0-or-later.

Geliştirici: [@Slaweally](https://comez.dev). Sponsor: [Megabre](https://megabre.com).
