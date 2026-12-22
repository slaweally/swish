<p align="center"><img src="assets/mascot/hero.png" alt="Swish, temizlikçi tavşan" width="230"></p>

# Swish: Windows için ücretsiz, açık kaynaklı CCleaner alternatifi

[![Son sürüm](https://img.shields.io/github/v/release/slaweally/swish?color=2ec27e)](https://github.com/slaweally/swish/releases/latest)
[![İndirme](https://img.shields.io/github/downloads/slaweally/swish/total?color=2ec27e)](https://github.com/slaweally/swish/releases)
[![CI](https://github.com/slaweally/swish/actions/workflows/ci.yml/badge.svg)](https://github.com/slaweally/swish/actions/workflows/ci.yml)
[![Lisans: GPL-3.0-or-later](https://img.shields.io/badge/lisans-GPL--3.0--or--later-blue)](LICENSE)

Swish gereksiz dosyaları temizler, kayıt defterini onarır, programları geride bıraktıklarıyla birlikte kaldırır, Windows ile başlayanları yönetir, Windows 10 ve 11'i hazır uygulamalardan ve telemetriden arındırır, Windows'un silmediği dosyaları siler. Tek bir 18 MB `swish.exe` dosyasıdır. Reklam yok, yükseltme isteği yok, ek yazılım yok, izleme yok, ücretli sürüm yok.

[English](README.md) · [İndir](https://github.com/slaweally/swish/releases/latest) · [Sorun bildir](https://github.com/slaweally/swish/issues)

![Swish ana sayfası](docs/screenshot-dashboard.png)

## Neden Swish?

- Her özellik indirdiğiniz dosyanın içinde. Faydalı kısımları geride tutan bir Pro sürüm yok.
- Kod açık. Swish GPL-3.0 lisanslı ve her temizlik kuralı okuyabileceğiniz düz bir XML dosyası. Bilgisayarınızdaki dosya ve kayıt defteri anahtarlarını silen bir araç için bu önemli.
- Her işlem önce önizlemeyle başlar. Kayıt defteri anahtarları dokunulmadan önce `.reg` dosyasına yedeklenir, geride kalan klasörler Geri Dönüşüm Kutusu'na gider, açık programlar zorla kapatılmaz, atlanır. Bkz. [Güvenlik](#güvenlik).
- Tek uygulama birkaçının işini yapar: temizleyici, kayıt defteri temizleyici, artıkları da silen kaldırıcı, başlangıç yöneticisi, Windows arındırıcı ve takılı dosyalar için silici.
- Rust ile yazılmış tek, taşınabilir bir exe. Güncelleme için GitHub'a bağlanır, başka hiçbir yere değil; isterseniz bunu da kapatabilirsiniz.

## Benzerleriyle karşılaştırma

Her projenin herkese açık özellik listesine dayanır. Güncelliğini yitirmiş bir bilgi görürseniz lütfen bir issue açın.

| | **Swish** | CCleaner | BleachBit | Bulk Crap Uninstaller |
|---|---|---|---|---|
| Fiyat | Ücretsiz | Ücretsiz sürüm, ücretli Pro | Ücretsiz | Ücretsiz |
| Açık kaynak | Evet (GPL-3.0) | Hayır | Evet | Evet |
| Gereksiz dosya ve tarayıcı temizliği | Evet | Evet | Evet | Hayır |
| Kayıt defteri temizleyici | Evet, `.reg` yedekli | Evet | Hayır | Hayır |
| Artıkları da silen kaldırıcı | Evet, güven düzeyleriyle | Temel kaldırma | Hayır | Evet |
| Başlangıç yöneticisi (aç/kapat) | Evet | Evet | Hayır | Evet |
| Hazır Mağaza uygulamalarını kaldırma | Evet, güvenli listeyle | Hayır | Hayır | Elle |
| Telemetri, reklam ve Copilot anahtarları | Evet, her biri geri alınabilir | Hayır | Hayır | Hayır |
| Sağ tıkla kilitli dosyayı silme | Evet | Hayır | Yalnızca parçalama | Hayır |
| `Windows.old` ve yükseltme artıkları | Evet | Evet | Hayır | Hayır |
| Ücretsiz sürümde yükseltme istemleri | Yok | Var | Yok | Yok |

## Neler yapar?

![Swish temizleyici sayfası](docs/screenshot-cleaner.png)

![Swish ince ayarlar sayfası](docs/screenshot-finetuning.png)

| Sayfa | Ne elde edersiniz |
|---|---|
| Ana sayfa | Swish'in bu bilgisayarda ne kadar yer açtığı, kaç gereksiz dosya ve kayıt defteri girdisi sildiği, kaç program kaldırdığınız ve her sürücünün ne kadar dolu olduğu. Rakamlar yerelde sayılır, hiçbir yere gönderilmez. Tavşan size eşlik eder. |
| Temizleyici | Geçici dosyalar, Windows Update indirmeleri, hata raporları, küçük resim önbelleği, Geri Dönüşüm Kutusu ile Chrome, Edge, Firefox, Brave, Opera, Vivaldi, Thunderbird, Office, Discord, Slack, Zoom, VS Code ve yaklaşık 40 programın önbelleği, günlükleri, geçmişi, çerezleri ve çökme raporları. Çözümle'ye basınca tam olarak neyin gideceğini görürsünüz, sonra Temizleyiciyi Çalıştır. |
| Windows derin temizlik | Temizleyicide isteğe bağlı öğeler: eski Windows kurulumu (`Windows.old`), özellik güncellemelerinin artıkları (`$Windows.~BT`, `$Windows.~WS`, `Windows10Upgrade`), Windows Update geçmişi ve günlükleri, eskimiş bileşenler (resmi DISM komutuyla WinSxS temizliği), kurulum günlükleri ve Olay Görüntüleyici günlükleri. Hepsi varsayılan olarak kapalıdır ve uyarı taşır. |
| Kayıt defteri | Artık var olmayan dosyalara işaret eden kaldırma girdilerini, App Paths, başlangıç girdilerini, paylaşılan DLL sayaçlarını, COM ve tür kitaplığı girdilerini, güvenlik duvarı kurallarını, ses olaylarını ve MUI önbelleği girdilerini bulur. Her düzeltme önce `.reg` yedeğine alınır. |
| Program kaldır | İkonlu iki liste: sizin kurduğunuz programlar ile Windows ve Microsoft Store uygulamaları. Bir program ya da elli program işaretleyin. Swish her programın kendi kaldırıcısını çalıştırır (isterseniz ve kurulum türü MSI, Inno Setup ya da NSIS ise sessizce), sonra geride kalanları arar: klasörler, kayıt defteri anahtarları ve hizmetler. Her artığın bir güven düzeyi vardır ve yalnızca olası olanlar işaretlenir. |
| Başlangıç | Windows ile başlayan programlar, kısayollar, zamanlanmış görevler ve üçüncü taraf hizmetler; her birinin aç/kapat anahtarı var. Kapatmak geri alınabilir. |
| İnce ayarlar | Neredeyse kimsenin açmadığı hazır uygulamaları kaldırır (Bing haber ve hava durumu, 3B uygulamalar, Cortana, Solitaire gibi). Telemetriyi, reklam takibini, önerileri, Copilot'u, Recall'u, Edge uyarılarını ve daha fazlasını kapatır. Verinizi tutabilecek uygulamalar (notlar, oyunlar, müzik, Teams) sizin yerinize hiçbir zaman seçilmez; Mağaza, winget ve Windows Güvenliği ise hiç kaldırılamaz. Her anahtar eski değerinizi saklar ve kapatınca tam olarak onu geri koyar. [Win11Debloat](https://github.com/Raphire/Win11Debloat) verilerine dayanır. |
| Ayarlar | Açık, koyu ya da Windows'u izleyen tema, dil, güncelleme denetimi, temizlenecek kendi klasörleriniz ve Gezgin sağ tık girdisi. |

### Swish - Deleter

Windows bir dosya ya da klasörü silmediğinde ("kullanımda", "erişim engellendi", Gezgin'in işleyemediği adlar), Ayarlar'dan sağ tık girdisini açın ya da `swish context-menu add` çalıştırın. Sonra öğeye sağ tıklayıp **Swish - Deleter**'ı seçin. Swish şu adımları sırayla dener: salt okunur bayraklarını temizler, `\\?\` yoluyla siler, sahipliği alır, dosyayı açık tutan programları kapatır (hangileri olduğunu size gösterir, hizmetleri ve Gezgin'i asla kapatmaz) ve son olarak silmeyi bir sonraki yeniden başlatmaya erteler.

Sürücü köklerini, `C:\Windows`'u, Program Files'ı, kullanıcı profilinizi ve belgeleriniz, masaüstünüz, indirmeleriniz, resimleriniz, müziğiniz ve videolarınızın klasörlerini reddeder. Silinenler Geri Dönüşüm Kutusu'na gitmez.

## İndirme

Son sürümü [Releases](https://github.com/slaweally/swish/releases/latest) sayfasından alın:

| Dosya | Ne zaman |
|---|---|
| `swish-X.Y.Z-x64.msi` | Program Files'a Başlat menüsü kısayoluyla normal kurulum istiyorsanız |
| `swish.exe` | Taşınabilir kopya istiyorsanız. Herhangi bir yere koyup çalıştırın |
| `swish-X.Y.Z-windows-x64.zip` | Aynı exe ve lisans dosyaları |

Her dosyanın yanında bir `.sha256` dosyası var. Exe henüz kod imzalı değil, bu yüzden Windows SmartScreen ilk açılışta uyarabilir: **Daha fazla bilgi**'yi, sonra **Yine de çalıştır**'ı seçin. Ya da kaynaktan [kendiniz derleyin](#kendiniz-derleyin).

Swish açılırken GitHub'da yeni sürüm arar, nelerin değiştiğini gösterir ve yalnızca siz evet derseniz kurar. İndirilen dosya önce SHA-256 dosyasıyla doğrulanır.

Tam etki için üstteki çubuktan **Yönetici olarak yeniden başlat**'ı kullanın. Onsuz da Swish kendi hesabınızın sahip olduğu her şeyi temizler, sistem geneli öğeleri atlar.

## Güvenlik

Temizleyici bir şeyleri yok edebilir, bu yüzden varsayılanlar temkinlidir.

- Önerilen seçim yalnızca önbellek, geçici dosya, günlük ve çökme raporlarını kapsar. Geçmiş, çerezler, parolalar, `Windows.old`, olay günlükleri ve diğer kişisel ya da geri alınamaz öğeler siz seçmedikçe seçilmez.
- Temizleyiciyi Çalıştır'a basıp onaylamadan hiçbir şey silinmez. Komut satırı `--apply` eklemedikçe yalnızca önizler.
- Tarayıcı geçmişi temizlenirken yer imleri korunur.
- Açık olan program (örneğin tarayıcınız) zorlanmaz, atlanır.
- 24 saatten yeni geçici dosyalara dokunulmaz, çünkü çalışan bir program hâlâ kullanıyor olabilir.
- Kayıt defteri anahtarları kaldırılmadan önce `%LOCALAPPDATA%\swish\backups\<zaman>\*.reg` dosyasına yedeklenir. Geri yüklemek için `.reg` dosyasına çift tıklayın. Yedek alınamazsa anahtar yerinde kalır.
- Kaldırılan programların geride kalan klasörleri Geri Dönüşüm Kutusu'na gider; kaybetmek istemediğiniz bir ayar ya da kayıt klasörü geri gelebilir.
- Klasör bağlantıları ve junction'lar izlenmez; `Windows.old`'ı silmek için izinler değiştirilirken de.
- Üç seviyeden sığ yollar, sürücü kökleri ve Windows'un kendisi asla temizlenmez.
- Testler kendi geçici klasörlerini ve kayıt defteri anahtarlarını oluşturur. Gerçek kullanıcı verisine hiç dokunmaz.

## Komut satırı

Aynı `swish.exe` terminalden de çalışır. `--apply` eklemedikçe her şey önizlemedir.

```
swish scan                              neyin temizleneceği (önerilen seçenekler)
swish scan --all                        geçmiş, çerez ve parolaları da kapsa
swish scan --only=firefox.cache,system.windows_old --apply
swish registry --apply                  kayıt defteri sorunlarını yedekle ve düzelt
swish list chrome                       kurulu programlar
swish uninstall "Some App" --apply      kaldır, sonra artıkları sil
swish startup                           Windows ile ne başlıyor
swish delete "C:\path\stuck.file" --kill
swish context-menu add                  sağ tık girdisini ekle
```

## Diller

Pencere, [`locales/`](locales) içindeki düz JSON dosyalarıyla çevrilir. Uygulamayla birlikte İngilizce ve Türkçe gelir. Dil eklemek için `locales/en.json` dosyasını `locales/<kod>.json` olarak kopyalayın, değerleri çevirin ve pull request açın. Bkz. [locales/README.md](locales/README.md). Ayarlar'dan dil seçebilir, diskten dosya yükleyebilir ya da bu depoda yayımlanan tüm dilleri indirebilirsiniz.

## Temizlik kuralları nasıl çalışır?

Swish'in neyi temizlediği [`rules/`](rules) içindeki XML dosyalarında tanımlıdır. [BleachBit](https://github.com/bleachbit/bleachbit) biçimini kullanırlar ve çoğu BleachBit'ten değiştirilmeden alınmıştır. Bir program eklemek bir XML dosyası eklemek demektir, Rust gerekmez. `rules/system.xml` Swish'in kendi dosyasıdır ve kısa bir örnektir.

Kaldırma sonrası artık araması [Bulk Crap Uninstaller](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller)'ın puanlama fikrini izler: bir klasör ya da anahtar, ancak adı, yayıncısı ve konumu onu kaldırılan programa bağlıyorsa önerilir. Swish'te BCU kodu yoktur.

## Ağ kullanımı

Swish yalnızca `api.github.com` ve `github.com` adreslerine bağlanır; yeni sürümü ve dil dosyalarını aramak için. Bilgisayarınız hakkında hiçbir bilgi göndermez. Denetim Ayarlar'dan kapatılabilir. Temizleme, tarama ve kaldırma çevrimdışı çalışır.

## Kendiniz derleyin

MSVC araç zinciriyle [Rust](https://rustup.rs) kurun, sonra:

```
cargo test
cargo build --release      # target\release\swish.exe
```

MSI, CI'da `wix/swish.wxs` ile WiX v4 kullanılarak derlenir.

## Henüz olmayanlar

Swish genç bir proje. CCleaner kullanıcılarının özleyebileceği şeyler:

- Kod imzalı derleme.
- Zamanlanmış ve otomatik temizlik, boş alan silici, yinelenen dosya bulucu ve disk çözümleyici.
- Yazılım güncelleyici ve sürücü güncelleyici.
- Pencere içinde özel kural düzenleyici (şimdilik `rules/` içine XML ekleyip yeniden derleyin).

İhtiyacınız olanı [Issues](https://github.com/slaweally/swish/issues) sayfasında yazın.

## Katkı

En faydalı katkılar yeni ya da düzeltilmiş kural dosyaları ve çevirilerdir. Bkz. [CONTRIBUTING.md](CONTRIBUTING.md) ve [SECURITY.md](SECURITY.md).

## Lisans

GPL-3.0-or-later. Swish'in dayandığı projeler için [LICENSE](LICENSE) ve [NOTICE.md](NOTICE.md) dosyalarına bakın: BleachBit, Bulk Crap Uninstaller ve Win11Debloat.

<sub>Anahtar kelimeler: CCleaner alternatifi, ücretsiz kayıt defteri temizleyici, Windows 10 ve Windows 11 temizleyici, gereksiz dosya temizleyici, disk temizleme, program kaldırıcı, artıkları silme, başlangıç yöneticisi, Windows debloat, Windows.old silme, kilitli dosya silme, BleachBit alternatifi.</sub>
