# Değişiklik günlüğü

Sürüm numarası `Cargo.toml` içindeki `version` alanından gelir; tray menüsünün ilk satırında,
tray ipucunda ve Kısayollar penceresinde görünür. Her sürüm GitHub'da `vX.Y.Z` etiketiyle yayınlanır.

## 0.2.0

- Kısayollar penceresi: tray menüsü → "Kısayollar...". Genel kısayollar ve yakalama ekranındaki
  bütün kısayollar tıklayıp tuşa basarak değiştirilir; PrtSc de atanabilir.
- Panoya kopyalama varsayılanı artık `C` (`Enter` her zaman çalışır). Dikdörtgen `B` oldu.
- Kalınlık önizlemesi: çizim aracı seçiliyken imleçte kalınlık dairesi, kalınlık değişince px etiketi.
- Araç çubuğu: seçimin dışına sığmadığında (tam ekran) monitörün üst ortasına yerleşir; gölge ve
  çerçeveyle arka plandan ayrışır; sol uçtaki tutamaçtan sürüklenerek taşınır.
- Numara damgası aracı (`N`): tıkladıkça 1, 2, 3... koyar; geri alınca numara da geri gelir.
- Komut satırından yakalama: `--capture` ve `--monitors`.
- Claude Code için `ss` skill'i (`integrations\claude-code`).
- Exe ve tray simgesi.
- Sürüm numarası tray menüsünde ve ipucunda görünür.

## 0.1.0

- İlk sürüm: PrtSc ile bölge seçimi, çoklu monitör ve DPI desteği, kalem / çizgi / ok / dikdörtgen /
  fosforlu kalem / yazı, panoya kopyalama, PNG kaydetme, dosya yolunu kopyalama.
