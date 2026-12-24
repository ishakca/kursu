# Kürsü

Bilgisayar laboratuvarları için açık kaynak sınıf yönetim programı. Öğretmen, aynı ağdaki Windows bilgisayarlarını tek ekrandan görür ve yönetir. İnternet, hesap ya da sunucu gerekmez.

> **Deneme sürümü.** Otomatik testlerden ve 30 sanal öğrencili yük testinden geçti, gerçek bir okul ağında henüz ölçülmedi. Önce bir iki bilgisayarda deneyin.

## İndir

| | |
|---|---|
| Öğretmen bilgisayarı | [**Kursu-Ogretmen.exe**](https://github.com/ishakca/kursu/releases/latest/download/Kursu-Ogretmen.exe) |
| Öğrenci bilgisayarları | [**Kursu-Ogrenci.exe**](https://github.com/ishakca/kursu/releases/latest/download/Kursu-Ogrenci.exe) |

64 bit Windows 10 22H2 veya Windows 11 gerekir. Programlar henüz imzalı olmadığı için Windows uyarı gösterebilir: **Ek bilgi → Yine de çalıştır**.

## Kurulum

1. Öğretmen bilgisayarına `Kursu-Ogretmen.exe` dosyasını kurun ve **Kürsü**'yü açın.
2. **Kilit tuşları** ile kilit açma kombinasyonunu ayarlayın.
3. **Bilgisayar ekle**'ye basın, pencere açık dursun.
4. Aynı ağdaki öğrenci bilgisayarında `Kursu-Ogrenci.exe` dosyasını indirip çalıştırın. Öğretmeni ağda kendisi bulur.
5. İki ekranda çıkan 8 haneli kod aynıysa öğrencide **Evet**'e, öğretmende **Onayla**'ya basın.

Çok sayıda bilgisayara sessiz kurulum için [KILAVUZ.md](KILAVUZ.md) dosyasına bakın. Oradaki `kayit.json` dosyası sınıfınıza özeldir, **internette paylaşmayın**.

## Özellikler

- Bütün ekranları canlı küçük resimlerle görme, tek ekranı büyütme, fare ve klavyeyle uzaktan kullanma
- Ekranları tek tıkla kilitleme; kilit, kablo çekilse de bilgisayar yeniden başlasa da kalır
- Öğretmen ekranını tam ekranda veya pencerede gösterme
- İnternet, site, program ve USB bellek kısıtlama
- Dosya dağıtma ve ödev toplama
- Mesaj, site ve program açma, açık pencereleri kapatma
- Bilgisayarları açma, kapatma, yeniden başlatma
- Kendiliğinden güncelleme (yalnızca bunun için internet gerekir)
- Karşılıklı doğrulanan, şifreli bağlantı (QUIC, TLS 1.3); onaylanmayan bilgisayar bağlanamaz

Ayrıntılar ve bilinen sınırlar: [KILAVUZ.md](KILAVUZ.md)

## Kullanmadan önce

- Öğrenci hesapları **standart kullanıcı** olmalıdır; yönetici hakkı olan biri programı kaldırabilir.
- Öğrencinin ekranında izlendiğine dair bir uyarı **çıkmaz**. Öğrencileri ve velileri önceden yazılı olarak bilgilendirin; [KVKK-AYDINLATMA.md](KVKK-AYDINLATMA.md) içinde doldurulacak bir taslak var.
- Yalnızca yönetme yetkiniz olan bilgisayarlara kurun.

## Kaynaktan derleme

Gerekenler [KILAVUZ.md](KILAVUZ.md) dosyasının 6. bölümündedir. Sonra:

```powershell
.\kurulum\paketle.ps1
```

## Lisans

[MIT](LICENSE). Kullanılan kitaplıkların lisansları her sürümün yanındaki `ucuncu-taraf-lisanslar.txt` dosyasındadır.
