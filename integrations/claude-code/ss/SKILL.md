---
name: ss
description: SnapMark ekran görüntülerini okur ya da o an ekranı yakalar. Kullanıcı "ss", "/ss", "son ekran görüntüsü", "son ekran görüntüme bak", "son 3 ekran görüntüsü", "az önce çektiğim görüntü", "ekranıma bak", "ekranımda ne var", "ikinci monitöre bak", "take a screenshot", "look at my screen", "latest screenshot" dediğinde ya da görüntü yapıştırmadan ekrandaki bir şeye atıf yaptığında ("şuradaki buton", "1 numaralı yer") kullan.
---

# ss: SnapMark ekran görüntüleri

SnapMark, kullanıcının ekran görüntüsü alıp üzerine işaret koyduğu araçtır. Bu skill iki iş yapar:
kullanıcının **zaten çektiği** görüntüleri okumak ve gerektiğinde ekranı **o an yakalamak**.

Yollar (kurulumda bu makineye göre ayarlanır):

- Exe: `{{SNAPMARK_EXE}}`
- Kayıt klasörü: `{{SNAPMARK_DIR}}`

## Hangisini yapacağım

| Kullanıcı ne dedi | Yapılacak |
|---|---|
| "son ekran görüntüsü", "az önce çektiğim", "ss", işaretli bir görüntüye atıf | Kayıtlı son görüntüyü oku |
| "son 3 görüntü", "son çektiklerim" | Kayıtlı son N görüntüyü oku |
| "ekranıma bak", "ekranımda ne var", "şu an ne görüyorsun" | Ekranı şimdi yakala |

Emin değilsen önce kayıtlı son görüntüye bak: kullanıcı çoğunlukla işaretlediği bir görüntüyü
kastediyor. Görüntü birkaç dakikadan eskiyse bunu söyle ve istersen ekranı şimdi yakalayabileceğini
ekle.

## Kayıtlı son görüntüleri okumak

En yeni N dosyayı listele (N verilmediyse 1):

```powershell
Get-ChildItem "{{SNAPMARK_DIR}}" -Filter *.png | Sort-Object LastWriteTime -Descending | Select-Object -First 1 | ForEach-Object { "$($_.FullName)  $($_.LastWriteTime.ToString('HH:mm:ss'))" }
```

Sonra her dosyayı Read aracıyla aç. Klasör boşsa ya da yoksa kullanıcıya SnapMark'la bir görüntü
alıp kopyalamasını ya da kaydetmesini söyle (kopyalarken klasöre de kaydetme ayarı varsayılan olarak
açıktır).

## Ekranı şimdi yakalamak

Önce monitörleri öğren (numara 1 = en soldaki):

```powershell
& "{{SNAPMARK_EXE}}" --monitors
```

Sonra yakala. Dosya adı verilmezse kayıt klasörüne zaman damgalı adla yazar ve yolu çıktıya basar:

```powershell
& "{{SNAPMARK_EXE}}" --capture --monitor 2
```

Seçenekler: `--monitor N` tek monitör, `--cursor` imlecin olduğu monitör, hiçbiri verilmezse bütün
monitörler tek görüntüde. İlk argüman bir dosya yolu olabilir: `--capture C:\gecici\ekran.png`.
Çıktının ilk satırı dosya yolu, ikinci satırı boyuttur; dönüş kodu 0 değilse hata mesajı stderr'dedir.
Yolu Read aracıyla aç.

Kullanıcı hangi monitörü kastettiğini söylemediyse ve birden çok monitör varsa hepsini tek seferde
yakalamak yerine ana monitörü (listede "ana" yazan) yakala; yetmezse diğerine bak. Bütün monitörlerin
tek görüntüsü çok geniş olur ve yazılar okunmaz hâle gelir.

## Görüntüyü yorumlarken

- Daire içindeki sayılar (1, 2, 3...) kullanıcının koyduğu **numara damgalarıdır**. Mesajında "1'deki",
  "2 numara" dediğinde o damganın gösterdiği yeri kastediyor. Yanıtında da aynı numaralarla atıf yap.
- Oklar, dikdörtgenler, fosforlu kalem ve görüntünün üstüne yazılmış renkli metin de kullanıcının
  işaretidir, ekrandaki uygulamaya ait değildir.
- Görüntüde kullanıcının kişisel içeriği (mesajlar, e-posta, başka pencereler) olabilir. Yalnızca
  sorulan şeyle ilgili kısmı kullan; geri kalanını özetleme ya da başka yere aktarma.
