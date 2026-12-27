# SnapMark

Windows için küçük, tamamen yerel çalışan ekran görüntüsü ve işaretleme aracı. Tek exe, kurulum yok,
ağ bağlantısı yok.

## İndirme

Hazır exe için [Releases](../../releases/latest) sayfasından `SnapMark.exe` dosyasını indirin.
Kurulum gerekmez; dosyayı istediğiniz klasöre koyup çalıştırın.

## Kullanım

`SnapMark.exe` çalıştırılınca sistem tepsisine yerleşir.

| Kısayol | İş |
|---|---|
| `PrtSc` | Ekranı dondurur, bölge seçimi açar |
| `Ctrl+PrtSc` | Yakalama alanının tamamını seçili açar |
| `Enter` / `Ctrl+C` | Panoya kopyala (ayar açıksa klasöre de kaydeder) |
| `Ctrl+S` | PNG olarak kaydet |
| `Ctrl+Shift+C` | Kaydet ve dosya yolunu panoya kopyala |
| `Ctrl+Z` / `Ctrl+Y` | Geri al / yinele |
| `P` `L` `A` `R` `M` `T` | Kalem, çizgi, ok, dikdörtgen, fosforlu kalem, yazı |
| Fare tekerleği | Kalınlık / yazı boyutu |
| Ok tuşları | Seçimi 1 piksel kaydır (`Shift` ile 10) |
| `Ctrl+A` | Tüm alanı seç |
| `Esc` | İptal |

Yazı aracında `Enter` yazıyı bitirir, `Shift+Enter` satır atlar.

Tepsi simgesine sağ tıklayınca: yakalama alanı (tüm monitörler / imlecin olduğu monitör / belirli
monitör), PrtSc'nin doğrudan tam ekranı çekmesi, otomatik kayıt, Windows ile başlatma.

## Ayarlar

`%APPDATA%\SnapMark\settings.json`. Kısayollar bu dosyadan değişir (`hotkey_region`, `hotkey_full`;
örnek: `"Ctrl+Shift+S"`, `"F8"`), sonra tepsi menüsünden "Ayarları yeniden yükle". `save_dir` boşsa
görüntüler `Resimler\SnapMark` klasörüne yazılır.

## Derleme

Rust GNU araç zinciri yeterli, Visual Studio gerekmez:

```powershell
rustup default stable-x86_64-pc-windows-gnu
.\build.ps1
```

`build.ps1` release derler, `assets\icon.ico` simgesini exe'ye gömer ve `dist\SnapMark.exe` üretir.
Simgeyi değiştirmek için `assets\icon.ico` dosyasını değiştirip betiği yeniden çalıştırmak yeterli.
Yalnızca `cargo build --release` ile derlenen exe simgesiz olur ve tray'de yedek simgeyi çizer.

`windows-sys` bilerek 0.59'da tutuluyor: sonraki sürümler GNU hedefinde `dlltool` ve `as` ister,
rustup'ın kendi getirdiği araçlarda `as` yok.

Geliştirme testleri (pencere açmadan):

```powershell
snapmark.exe --capture-test out.png
snapmark.exe --render-test frame.png out.png
```

## Notlar

- PrtSc içeren kısayollar düşük seviye klavye kancasıyla yakalanır; böylece Windows 11'in kendi
  Ekran Alıntısı Aracı araya girmez.
- Uygulama monitör başına DPI uyumludur; farklı ölçekli monitörlerde yakalama 1:1 pikseldir.
- Exe imzasız olduğu için başka bir bilgisayarda ilk açılışta SmartScreen uyarısı çıkar
  ("Ek bilgi" → "Yine de çalıştır").
