# Kürsü: Kılavuz

Öğretmenin, aynı ağdaki Windows bilgisayarlarını tek ekrandan görmesini ve yönetmesini sağlar.

- **Gerekenler:** 64 bit Windows 10 22H2 veya Windows 11, aynı yerel ağ.
- **Öğrenci hesapları standart kullanıcı olmalıdır.** Yönetici hakkı olan bir öğrenci programı kaldırabilir.

## 1. Kurulum

**Hızlı yol:** `hizli-kur.bat`, `Kursu-Ogrenci.exe`, `Kursu-Ogretmen.exe` ve `kayit.json` dosyalarını aynı USB klasörüne koyun. `hizli-kur.bat`'a çift tıklayın, yönetici iznini verin, öğrenci için **1**, öğretmen için **2**'ye basın. Soru sormadan kurar, öğrencide onay kodunu gösterir. Kurulu bilgisayarda günceller, sınıfı değiştirmez. Aşağıdaki öteki adımlar yine geçerlidir.

### Öğretmen bilgisayarı

1. `Kursu-Ogretmen.exe` dosyasını çalıştırın. Güvenlik duvarı izni kendiliğinden eklenir.
2. **Kürsü**'i açın, **Yedek** düğmesiyle parola korumalı bir yedek alın ve USB bellekte saklayın. Yedek olmadan bu bilgisayar bozulursa bütün öğrenciler yeniden eklenir. Sınıf dosyaları açılamazsa program açılışta bu yedeği ister.
3. **Kilit tuşları** düğmesiyle kilit açma kombinasyonunu ayarlayın (bkz. bölüm 2, "Kilidi açmak"). Ayarlanmadan kilitleme yapılmaz.
4. Bilgisayarı birden çok öğretmen kullanıyorsa hepsi **aynı Windows hesabıyla** açsın. Sınıf bilgisi hesaba bağlıdır; başka hesapta boş bir sınıf açılır.

### Öğrenci bilgisayarları

1. Konsolda **Bilgisayar ekle**'ye basın, pencere açık dursun.
2. Aynı ağdaki öğrenci bilgisayarında `Kursu-Ogrenci.exe` dosyasını çalıştırıp **Kur**'a basın. Öğretmeni ağda kendisi bulur.
3. İki ekranda 8 haneli bir kod çıkar. **Aynıysa** öğrencide **Evet**'e, konsolda **Onayla**'ya basın. Farklıysa ya da konsolda kod yoksa **Hayır** deyin: başka bir bilgisayar öğretmenmiş gibi yanıt vermiş olabilir.
4. Bütün bilgisayarlar eklenince pencereyi kapatın.

**Öğretmen bulunamazsa** (farklı alt ağ gibi) ya da çok sayıda bilgisayara sessiz kuracaksanız: konsolda **Bilgisayar ekle** → **Kayıt dosyasını kaydet…** ile `kayit.json` dosyasını alıp `Kursu-Ogrenci.exe` ile aynı klasöre koyun. İşiniz bitince silin. Sessiz kurulum:

```powershell
.\Kursu-Ogrenci.exe /S /KAYIT=D:\kayit.json
```

> Diski kopyalayarak çoğaltıyorsanız programı kopyalamadan **sonra** kurun. Aynı kimliği taşıyan iki bilgisayar birbirinin bağlantısını keser.

## 2. Günlük kullanım

İşlemler, hiçbir bilgisayar seçili değilse tüm sınıfa, seçiliyse yalnızca seçilenlere uygulanır.

| Düğme | Ne yapar |
|---|---|
| Kilitle / Kilidi aç | Kilitle'ye basınca ekran ve klavye sormadan hemen kapanır, ekranda "Lütfen öğretmeninizi dinleyin." yazar. Öğrencinin açık işi durur, kaybolmaz |
| Kısıtla | İnterneti, siteleri, programları ve USB bellekleri kısıtlar (bkz. aşağıda "Kısıtlamalar") |
| Ekranımı göster | Ekranınızı öğrencilerde tam ekran gösterir. Windows Büyüteç tam ekran açıksa büyütülmüş hali görünür |
| Pencerede göster | Ekranınız pencerede açılır; öğrenci bir yandan çalışabilir |
| Mesaj, Site aç, Program aç | Adından anlaşıldığı gibi. Programlar öğrencinin kendi yetkisiyle açılır |
| Dosya gönder | Dosya, öğrencinin masaüstündeki **Sınıf Dosyaları** klasörüne gelir. Öğrenciye bildirim çıkmaz, sözle haber verin. Klasör salt okunurdur; öğrenci çalışmak için dosyayı kendi klasörüne kopyalar |
| Ödev topla | Öğrencilerin masaüstündeki **Ödev Teslim** klasörünü sizin bilgisayarınıza kopyalar (bkz. aşağıda "Ödev toplama") |
| Güç | Kapatma, yeniden başlatma, oturum kapatma ve açma |

Program açıldığında ekranlar izlenmez, yalnızca bilgisayarların isimleri görünür. Üst çubuktaki **Hep izle** işaretlenince bütün ekranlar canlı küçük resim olarak gelir.

Bir bilgisayarın ismine veya resmine tıklayınca ekranı büyür. **Denetle** işaretlenirse farenizi ve klavyenizi o bilgisayarda kullanırsınız; öğrencinin faresi ve klavyesi bu sırada çalışmaz. İşareti kaldırınca, sınıfa dönünce veya bağlantı kopunca (en geç yaklaşık 10 saniyede) geri açılır.

**Öğrenci bilgisayarında arayüz yoktur:** pencere, simge veya "izleniyor" yazısı çıkmaz. Öğrenci yalnızca sizin yaptığınız bir şeyi görür: kilit yazısı, ekran yayını, gönderdiğiniz mesaj, açtığınız site veya program. Masaüstünde de yalnızca **Ödev Teslim** ve (dosya gönderdiyseniz) **Sınıf Dosyaları** klasörleri durur.

> Ekranda uyarı çıkmadığı için öğrencileri ve velileri **önceden yazılı olarak bilgilendirin**: `KVKK-AYDINLATMA.md` metnini doldurup laboratuvara asın ve velilere iletin. Haber vermeden izlemek hukuki sorun doğurabilir.

Üst çubuktaki **Boyut** kaydırıcısı kartları küçültür; 30 ekranı bir arada görmek için sola çekin. Büyütülmüş ekrandan **Esc** ile de dönülür (Denetle kapalıyken).

### Kısıtlamalar

**Kısıtla** düğmesinden seçilir. Kısıtlı bilgisayarın kartında ⊘ işareti çıkar; "Kısıtlama sorunu" yazıyorsa nedeni görmek için farenizi üzerinde tutun.

- **İnternet kapalı:** yalnızca okulun yerel ağı çalışır.
- **Yalnızca izinli siteler / Yasaklı siteler:** her satıra bir site yazın (`eba.gov.tr`). Alt adresleri de kapsar. Bu iki seçenekte **yalnızca Chrome ve Edge** internete girebilir; Firefox, oyunlar ve öteki programlar giremez. Açık Chrome ve Edge pencereleri bir kez kapanır.
- İzinli bir site girişte başka bir adrese geçiyorsa (örneğin e-Devlet girişi için `turkiye.gov.tr`) onu da ekleyin.
- **Yasak programlar:** program dosyasının adını veya adının başını yazın (`roblox`, `steam`). Açılınca yarım saniye içinde kapanır, kaydedilmemiş çalışma kaybolur. Adları **Açık pencereler** listesinde, pencere başlığının altında görürsünüz.
- **USB bellekleri engelle:** takılı ve yeni takılan bellekler ile USB diskler açılmaz. O sırada bellekte açık dosya varsa son değişiklikler kaybolabilir. Kabloyla bağlanan telefonları kapsamaz.

Üst çubuktaki **Tüm kısıtlamaları kaldır** düğmesi, seçime bakmadan bütün sınıfın kısıtlamalarını tek tıkla kaldırır; kilitleri açmaz. Yalnızca bazı bilgisayarlardan kaldırmak için onları seçip **Kısıtla** → **Kısıtlamaları kaldır** deyin.

Kısıtlamalar siz kaldırınca veya **öğretmen programını kapatınca** kalkar. Bağlantı koparsa 2 saat daha sürer. Bilgisayar yeniden başlarsa öğretmene bağlanınca geri gelir.

### Ödev toplama

1. Öğrenci ödevini masaüstündeki **Ödev Teslim** klasörüne kaydeder ve dosyayı kapatır. Klasör, öğretmene bağlanınca kendiliğinden açılır.
2. **Ödev topla**'ya basın, klasöre bir ad verin. Bilgisayar seçtiyseniz yalnızca onlardan, seçmediyseniz tüm sınıftan toplanır.
3. Bitince **Klasörü aç** çıkar. Dosyalar `Belgeler\Sınıf Ödevleri` altında, her bilgisayar için ayrı klasördedir. **Ayrıntı**, klasörü boş olanları ve alınamayan dosyaları gösterir.

- Dosyalar öğrencide de kalır; yeniden toplarsanız yine gelir ve eskisinin üzerine yazılmaz.
- **Aynı Windows hesabını birden çok sınıf kullanıyorsa** önceki sınıfın ödevleri de klasörde durur ve sonraki öğrenciler onları görebilir. Topladıktan sonra öğrencilere klasörü boşalttırın.
- Bir öğrenciden bir kerede en çok 500 dosya ve toplam 500 MB alınır. Kısayollar alınmaz.
- Bağlantı yarıda koparsa o bilgisayardan yeniden toplayın.
- Gelen dosyalar öğrencinin hazırladığı dosyalardır: Windows açarken uyarırsa durun, `.exe` gibi programları açmayın. Word ve Excel bu dosyaları **Korumalı Görünüm**'de açar.

### Kablosuz (Wi-Fi) sınıflar

- **İnternet gerekmez.** Program yalnızca sınıfın kendi ağını kullanır; okul interneti kesse de çalışır. Kablosuz yayını yapan cihazın (modem veya erişim noktası) açık kalması yeter. Okul onu da kapatıyorsa sınıfa kendi erişim noktanızı koyun; internet bağlı olmasa da olur.
- **Öğrenci Wi-Fi'ı kapatırsa** birkaç saniye içinde yeniden açılır ve sınıfın ağına bağlanılır. Ağdan ayrılma, ağı unutma ve başka ağa (örneğin telefona) geçme de geri alınır.
- Bu koruma **yalnızca ders sırasında** çalışır: öğretmen konsolu kapanınca, kopuk kalan bilgisayarda da son bağlantıdan 2 saat sonra durur.
- Şunları engelleyemez: dizüstündeki fiziksel kablosuz düğmesi, yönetici hesabıyla aygıtı devre dışı bırakmak, sinyalin yetmemesi.
- **En iyi sonuç için** öğretmen bilgisayarını erişim noktasına kabloyla bağlayın, 5 GHz kullanın ve erişim noktasını sınıfın içine koyun. Windows'un mobil etkin noktası en çok 8 bilgisayar aldığı için sınıfa yetmez.

### Kilidi açmak

Kilit kendiliğinden **açılmaz**. Ağ kablosu çekilse, öğretmen bilgisayarı çökse veya öğrenci bilgisayarı yeniden başlatılsa da kalır. Açmanın yolları:

- **Konsoldan:** Kilidi aç düğmesi.
- **Konsolu kapatarak:** Bağlı bütün bilgisayarların kilidi açılır. O anda ağda olmayan bilgisayar kilitli kalır.
- **Bilgisayarın başında:** Belirlediğiniz tuşlara birlikte basın. Ağ olmadan da çalışır. Bilgisayar yeniden bağlanınca aynı kilit geri gelmez; siz yeniden kilitlerseniz kilitlenir.
- **Konsol çöktüyse** yeniden açın; bilgisayarlar bağlanınca kilitleri kalkar.

Kombinasyon için dört tuş seçin ve basarken öğrencilere göstermeyin. Fazladan basılı tuş olursa çalışmaz. Beş yanlış denemeden sonra tuşlar 30 saniye, sürerse 5 dakikaya kadar dinlenmez; doğru tuşlar çalışmıyorsa kimse klavyeye dokunmadan 5 dakika bekleyin.

Kombinasyonu unuttuysanız konsoldan yenisini ayarlayın; bağlı olmayan bilgisayar eskisini bilir.

## 3. Sorun giderme

| Belirti | Bakılacak yer |
|---|---|
| Öğrenci "Kapalı" görünüyor | Aynı ağda mı? Öğretmen bilgisayarında UDP 47110 ve 47111 açık mı? Wi-Fi'da "istemci yalıtımı" kapalı olmalı |
| Farklı alt ağ (VLAN) | Kendiliğinden bulma çalışmaz. Öğretmen bilgisayarına sabit IP verin, sonra kayıt dosyasını oluşturun: adres dosyaya yazılır |
| "Aynı kimlikle başka bir bilgisayar bağlandı" | Disk kopyalanmış. Kopyada programı kaldırıp yeniden kurun |
| Bilgisayar kilitli kaldı, konsol yok, tuşlar unutuldu | Ctrl+Alt+Del → güç düğmesine Shift basılı tutup **Yeniden başlat** ile güvenli kipe girin, yönetici hesabıyla `C:\ProgramData\SinifYonetim\kilit.json` dosyasını silin |
| İzinli site açılmıyor | Site başka adresler de kullanıyor olabilir; onları da listeye ekleyin. Chrome kullanıcının kendi klasörüne kuruluysa internete giremez: "tüm kullanıcılar için" kurun |
| Uzaktan açma çalışmıyor | BIOS'ta Wake-on-LAN açık ve bilgisayar kabloyla bağlı olmalı |
| "Servis yalnızca Program Files altından kurulabilir" | Kurulum klasörünü değiştirmeyin; öğrencinin yazabildiği bir klasör güvenlik açığı olur |
| Kurulumda SmartScreen uyarısı | Paketler henüz kod imzalı değil (bkz. bölüm 5) |

Öğrenci bilgisayarında durumu ve onay kodunu görmek için (yönetici):

```powershell
& "C:\Program Files\SinifYonetim\servis.exe" durum
```

Günlükler: `C:\ProgramData\SinifYonetim\servis.log` ve `ajan.log`. Ekran görüntüsü ve pencere başlığı günlüğe yazılmaz.

**Güncelleme** kendiliğinden yapılır (0.4.0 ve sonrası):

- **Öğrenci bilgisayarları** açıldıktan birkaç dakika sonra ve 4 saatte bir GitHub'daki son sürüme bakar, yenisini sormadan kurar. Bilgisayar listede birkaç saniye "Kapalı" görünür. Kilit, kısıtlama, denetim, büyütülmüş ekran veya yayın sürerken bekler. İnternet kısıtlıyken indiremez, sonra yeniden dener.
- **Öğretmen programı** açılışta bakar; yeni sürüm varsa üst çubukta **Güncelle** düğmesi çıkar. Basınca Windows yönetici izni ister, program kapanıp yeniden açılır. Dersten önce ya da sonra yapın: o sırada kilitler ve kısıtlamalar kalkar.
- İnternete yalnızca vekil sunucuyla (proxy) çıkılan okullarda kendiliğinden güncelleme çalışmaz.

Elle güncellemek için yeni paketi eskisinin üzerine kurun; kayıt korunur. Bilgisayarı başka sınıfa geçirmek için kayıt dosyasını kurulumda elle seçin veya `/KAYIT=` ile verin; yandaki dosya güncellemede kendiliğinden alınmaz.
**Kaldırma:** Windows Ayarları → Uygulamalar. Öğretmen konsolu kaldırılınca sınıf bilgileri silinmez.

## 4. Bilinen sınırlar

- Yalnızca birincil ekran görünür.
- `Ctrl+Alt+Del` tuşlarını Windows hiçbir programa bırakmaz. Kilitliyken bu ekrandaki Görev Yöneticisi, kilitleme ve oturum kapatma seçenekleri gizlenir ve ekrandan dönünce kilit geri gelir. Güç düğmesi çalışmaya devam eder; bilgisayar açılınca kilit yeniden kurulur.
- Bilgisayarı güvenli kipte veya USB'den başlatan biri ya da yönetici hakkı olan biri kilidi aşabilir. BIOS parolası koyun.
- Kilitli bilgisayar yeniden başlatılınca, oturum açıldıktan sonra kilit gelene dek kısa bir boşluk olabilir.
- Program yazabilen bir öğrenci, kilitliyken ekranı kendi masaüstüne geri çevirmeyi deneyebilir. O zaman masaüstünü görebilir ama faresi ve klavyesi kapanır. Deneme bittikten yaklaşık 8 saniye sonrasına dek kilit tuşları da çalışmaz; konsoldan açabilirsiniz.
- Kısıtlamaları aşabilecekler: program dosyasının adını değiştirmek, yerel ağdaki bir vekil sunucu, bilgisayarı yeniden başlatıp öğretmene bağlanmadan telefon internetine geçmek. Okul internete yerel bir vekil sunucuyla çıkıyorsa "İnternet kapalı" işe yaramaz.
- Denetim sırasında `Ctrl+Alt+Del` ve yönetici izni (UAC) ekranlarında öğrencinin girişi açıktır; oradan dönünce yeniden kapanır.
- Sınıf anahtarı çalınırsa tek çare yeni bir sınıf kurup bilgisayarları yeniden eklemektir.
- Ekran yayını gerçek bir okul ağında **henüz ölçülmedi**. Düşük kaliteyle başlar, ağ yetişiyorsa birkaç saniyede yükselir; ağ zorlanırsa kendiliğinden düşer.

## 5. Yayımlamadan önce

- **Kod imzası:** İmzasız paket SmartScreen ve antivirüs uyarısı verir. Bir OV kod imzalama sertifikası alın.
- **Güvenlik incelemesi:** Program her bilgisayarda `SYSTEM` yetkisiyle çalışır. Satıştan önce bağımsız bir uzmana inceletin.
- **Güncellemelerin güvenliği:** Öğrenci bilgisayarları depodaki son sürümü `SYSTEM` yetkisiyle kurar ve paketler imzalı değildir. Depoyu yöneten GitHub hesabı ele geçirilirse bütün bilgisayarlar ele geçirilir; hesapta iki adımlı doğrulama açık olsun.
- **H.264 patenti:** Görüntü kodlayıcı (OpenH264) kaynaktan derlenir; Cisco'nun lisans güvencesi yalnızca kendi dağıttığı dosyayı kapsar. Ticari dağıtımdan önce hukuki görüş alın.
- **KVKK:** `KVKK-AYDINLATMA.md` taslağını okulunuza göre doldurun ve bir uzmana onaylatın.

## 6. Kaynaktan derleme

Gerekenler: Rust (msvc), Visual Studio Derleme Araçları, `araclar\nsis-3.13` klasöründe [NSIS 3.13](https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.13) ve `araclar\nasm-3.02` klasöründe [NASM 3.02](https://www.nasm.us/pub/nasm/releasebuilds/3.02/win64/).

NASM olmadan da derlenir ama görüntü sıkıştırma birkaç kat yavaşlar. NASM'ı sonradan eklediyseniz önce `cargo clean` çalıştırın.

Paketleri üretir (`dagitim` klasörü):

```powershell
powershell -ExecutionPolicy Bypass -File kurulum\paketle.ps1
```

Testler:

```powershell
cargo test
```

30 öğrencilik yük testi:

```powershell
cargo test -p merkez --test yuk -- --ignored --nocapture
```
