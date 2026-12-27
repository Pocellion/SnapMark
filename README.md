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
| `C` / `Enter` | Panoya kopyala (ayar açıksa klasöre de kaydeder) |
| `Ctrl+S` | PNG olarak kaydet |
| `Ctrl+Shift+C` | Kaydet ve dosya yolunu panoya kopyala |
| `Ctrl+Z` / `Ctrl+Y` | Geri al / yinele |
| `P` `L` `A` `B` `M` `T` | Kalem, çizgi, ok, dikdörtgen (box), fosforlu kalem, yazı |
| `N` | Numara damgası: her tıklama sıradaki sayıyı (1, 2, 3...) koyar |
| Fare tekerleği | Kalınlık / yazı boyutu; imleçte daire ve px değeri görünür |
| Ok tuşları | Seçimi 1 piksel kaydır (`Shift` ile 10) |
| `Ctrl+A` | Tüm alanı seç |
| `Esc` | İptal |

Yazı aracında `Enter` yazıyı bitirir, `Shift+Enter` satır atlar.

Yukarıdakiler varsayılanlardır. `Esc`, `Enter`, ok tuşları ve fare tekerleği dışındaki bütün
kısayollar tray menüsündeki **Kısayollar...** penceresinden değiştirilir: kutuya tıklayıp yeni tuşa
basmak yeterli.

Araç çubuğu seçimin altına ya da üstüne yerleşir; sığmazsa (tam ekran) monitörün üst ortasında durur.
Sol ucundaki tutamaçtan sürükleyerek istediğin yere taşıyabilirsin.

Tepsi simgesine sağ tıklayınca: yakalama alanı (tüm monitörler / imlecin olduğu monitör / belirli
monitör), PrtSc'nin doğrudan tam ekranı çekmesi, otomatik kayıt, Windows ile başlatma.

## Komut satırı

Pencere açmadan yakalama; betikler ve Claude Code gibi araçlar için:

```powershell
SnapMark.exe --monitors
SnapMark.exe --capture --monitor 2
SnapMark.exe --capture C:\gecici\ekran.png --cursor
```

`--monitor N` tek monitör (1 = en soldaki), `--cursor` imlecin olduğu monitör; ikisi de yoksa bütün
monitörler. Dosya adı verilmezse kayıt klasörüne zaman damgalı adla yazar. Çıktının ilk satırı dosya
yolu, ikinci satırı boyuttur; hata durumunda dönüş kodu 0'dan farklıdır.

## Claude Code entegrasyonu

`integrations\claude-code` altındaki `ss` skill'i, Claude Code'un görüntü yapıştırmadan SnapMark
görüntülerini okumasını ve gerektiğinde ekranı kendisinin yakalamasını sağlar. Kurulum:

```powershell
.\integrations\claude-code\install.ps1 -Exe "C:\yol\SnapMark.exe"
```

Sonra Claude Code'da "son ekran görüntüme bak", "son 3 ekran görüntüsü" ya da "ekranıma bak" demek
yeterli. Numara damgalarıyla birlikte kullanışlıdır: görüntüye 1, 2, 3 koyup "1'deki butonu büyüt"
diyebilirsin. `save_dir` ayarını değiştirdiysen kurulumda `-SaveDir` ile aynı klasörü ver.

## Ayarlar

`%APPDATA%\SnapMark\settings.json`. Kısayollar Kısayollar penceresinden, diğer seçenekler tray
menüsünden değişir; dosyayı elle düzenlersen tray menüsünden "Ayarları yeniden yükle" de.
`save_dir` boşsa görüntüler `Resimler\SnapMark` klasörüne yazılır.

Sürüm geçmişi: [CHANGELOG.md](CHANGELOG.md).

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
snapmark.exe --render-test frame.png out.png
snapmark.exe --settings-test settings.png
```

## Notlar

- PrtSc içeren kısayollar düşük seviye klavye kancasıyla yakalanır; böylece Windows 11'in kendi
  Ekran Alıntısı Aracı araya girmez.
- Uygulama monitör başına DPI uyumludur; farklı ölçekli monitörlerde yakalama 1:1 pikseldir.
- Exe imzasız olduğu için başka bir bilgisayarda ilk açılışta SmartScreen uyarısı çıkar
  ("Ek bilgi" → "Yine de çalıştır").
