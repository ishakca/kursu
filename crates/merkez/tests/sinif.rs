//! Öğretmen çekirdeği, ağ üzerinden sahte öğrencilerle. Ekrana dokunmaz.

use ag::kimlik::{Kimlik, hex, rastgele};
use ag::tasima::{KOD_KAPANDI, KOD_KAYITSIZ, KOD_YENILENDI, baglan, istemci_ayari, istemci_ucu};
use merkez::{Merkez, Olay};
use proto::*;
use quinn::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use servis::kayit::{self, Sonuc};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};

struct Gecici(PathBuf);
impl Gecici {
    fn yeni() -> Self {
        let k = std::env::temp_dir().join(format!("sinif-test-{}", hex(&rastgele::<6>())));
        std::fs::create_dir_all(&k).unwrap();
        Self(k)
    }
}
impl Drop for Gecici {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn merkez(k: &Gecici) -> Arc<Merkez> {
    // 0: boş bağlantı noktası; testler yan yana çalışabilsin.
    Merkez::ac(&k.0.join("ogretmen"), 0, 0).await.unwrap()
}

fn yerel(m: &Merkez) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], m.adres().unwrap().port()))
}

/// Kayıt dosyasını yerleştirip onaylı kimlik alır.
async fn kaydet(m: &Arc<Merkez>, klasor: &std::path::Path) -> Kimlik {
    std::fs::create_dir_all(klasor).unwrap();
    let dosya = klasor.join("indirilen.json");
    std::fs::write(&dosya, m.kayit_dosyasi().unwrap()).unwrap();
    kayit::kayit_yerlestir(klasor, &dosya).unwrap();
    let k = kayit::kayit_oku(klasor).unwrap();
    let uc = istemci_ucu().unwrap();
    assert!(matches!(kayit::iste(klasor, &k, &uc, yerel(m)).await.unwrap(), Sonuc::Bekliyor));
    let kod = kayit::kod(klasor).unwrap();
    let b = m.gorunum().bekleyenler.into_iter().find(|b| b.kod == kod).expect("aynı onay kodu iki tarafta da görünmeli");
    m.kaydi_onayla(&[b.kimlik]);
    let Sonuc::Tamam(i) = kayit::iste(klasor, &k, &uc, yerel(m)).await.unwrap() else { panic!("sertifika gelmedi") };
    i
}

struct Ogrenci {
    b: Connection,
    yaz: SendStream,
    oku: RecvStream,
    _uc: quinn::Endpoint,
}

impl Ogrenci {
    async fn baglan(m: &Merkez, ca: &str, sinif: &str, i: &Kimlik) -> Self {
        let uc = istemci_ucu().unwrap();
        let b = baglan(&uc, istemci_ayari(ca, Some(i)).unwrap(), yerel(m), sinif).await.unwrap();
        let (mut yaz, oku) = b.open_bi().await.unwrap();
        let k = Kunye { surum: SURUM, ad: "PC".into(), isletim: "Test".into(), mac: vec![[1; 6]] };
        tel::yaz(&mut yaz, &OgrenciMesaji::Merhaba(k)).await.unwrap();
        Self { b, yaz, oku, _uc: uc }
    }

    async fn oku(&mut self) -> Option<OgretmenMesaji> {
        timeout(Duration::from_secs(5), tel::oku(&mut self.oku, AZAMI_MESAJ)).await.expect("mesaj gelmedi").ok()?
    }

    async fn istenen(&mut self) -> Istenen {
        match self.oku().await {
            Some(OgretmenMesaji::Istenen(i)) => i,
            m => panic!("Istenen beklenirken {m:?}"),
        }
    }

    async fn yaz(&mut self, m: OgrenciMesaji) {
        tel::yaz(&mut self.yaz, &m).await.unwrap();
    }
}

async fn bekle(ne: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        sleep(Duration::from_millis(25)).await;
    }
    panic!("olmadı: {ne}");
}

fn kapanis(b: &Connection) -> Option<VarInt> {
    match b.close_reason()? {
        ConnectionError::ApplicationClosed(c) => Some(c.error_code),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn kayit_kurallari() {
    let k = Gecici::yeni();
    let m = merkez(&k).await;
    let o = k.0.join("o1");
    std::fs::create_dir_all(&o).unwrap();
    let dosya = o.join("d.json");
    std::fs::write(&dosya, m.kayit_dosyasi().unwrap()).unwrap();
    kayit::kayit_yerlestir(&o, &dosya).unwrap();
    // Kurulum, çalışan servisi durdurmadan önce bozuk dosyayı ayırt eder.
    let bozuk = k.0.join("bozuk.json");
    std::fs::write(&bozuk, "{}").unwrap();
    assert!(kayit::kayit_denetle(&dosya).is_ok() && kayit::kayit_denetle(&bozuk).is_err());
    let uc = istemci_ucu().unwrap();
    let mut kd = kayit::kayit_oku(&o).unwrap();

    // Pencere kapalıyken kimse kaydolamaz.
    assert!(matches!(kayit::iste(&o, &kd, &uc, yerel(&m)).await.unwrap(), Sonuc::Reddedildi(_)));
    m.kayit_penceresi(true);
    // Yanlış anahtar.
    let dogru = std::mem::replace(&mut kd.anahtar, "00".repeat(16));
    assert!(matches!(kayit::iste(&o, &kd, &uc, yerel(&m)).await.unwrap(), Sonuc::Reddedildi(_)));
    kd.anahtar = dogru;
    // Onaylanmadan sertifika verilmez; kaç kez istenirse istensin tek kayıt görünür.
    for _ in 0..3 {
        assert!(matches!(kayit::iste(&o, &kd, &uc, yerel(&m)).await.unwrap(), Sonuc::Bekliyor));
    }
    assert_eq!(m.gorunum().bekleyenler.len(), 1);
    assert!(m.gorunum().cihazlar.is_empty());
    m.kayit_penceresi(false);
    assert!(m.gorunum().bekleyenler.is_empty());

    // Onaylanan öğrenci, pencere hemen kapatılsa da sertifikasını alır; onaysız olan alamaz.
    m.kayit_penceresi(true);
    let o3 = k.0.join("o3");
    std::fs::create_dir_all(&o3).unwrap();
    for x in [&o, &o3] {
        assert!(matches!(kayit::iste(x, &kd, &uc, yerel(&m)).await.unwrap(), Sonuc::Bekliyor));
    }
    let kod = kayit::kod(&o3).unwrap();
    m.kaydi_onayla(&[m.gorunum().bekleyenler.into_iter().find(|b| b.kod == kod).unwrap().kimlik]);
    m.kayit_penceresi(false);
    assert!(matches!(kayit::iste(&o3, &kd, &uc, yerel(&m)).await.unwrap(), Sonuc::Tamam(_)));
    assert!(matches!(kayit::iste(&o, &kd, &uc, yerel(&m)).await.unwrap(), Sonuc::Reddedildi(_)));
    m.cihaz_sil(&m.gorunum().cihazlar[0].kimlik).unwrap();

    // Silinen cihaz, sertifikası geçerli olsa da bağlanamaz.
    m.kayit_penceresi(true);
    let i = kaydet(&m, &o).await;
    let c = m.gorunum().cihazlar[0].kimlik.clone();
    let mut og = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    og.istenen().await;
    let (m2, c2) = (m.clone(), c.clone());
    let soru = tokio::spawn(async move { m2.komut(&c2, Komut::PencereListele).await });
    og.oku().await;
    m.cihaz_sil(&c).unwrap();
    assert!(timeout(Duration::from_secs(3), soru).await.expect("silinen cihazın yanıtı beklendi").unwrap().is_err());
    og.b.closed().await;
    assert_eq!(kapanis(&og.b), Some(KOD_KAYITSIZ));
    let uc2 = istemci_ucu().unwrap();
    let b = baglan(&uc2, istemci_ayari(&kd.ca, Some(&i)).unwrap(), yerel(&m), &kd.sinif).await.unwrap();
    b.closed().await;
    assert_eq!(kapanis(&b), Some(KOD_KAYITSIZ));
}

#[tokio::test(flavor = "multi_thread")]
async fn istenen_durum_ve_komutlar() {
    let k = Gecici::yeni();
    let m = merkez(&k).await;
    m.kayit_penceresi(true);
    let i = kaydet(&m, &k.0.join("o1")).await;
    let i2 = kaydet(&m, &k.0.join("o2")).await;
    let kd = kayit::kayit_oku(&k.0.join("o1")).unwrap();
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    assert_eq!(o.istenen().await, Istenen::default());
    let c = m.gorunum().cihazlar.into_iter().find(|c| c.bagli).unwrap().kimlik;

    // Çıkış yolu ayarlanmadan kilitlenmez.
    assert!(m.kilitle(&[c.clone()], Some("x")).is_err());
    assert!(m.kombinasyon_ayarla(vec![0x1D, 0x38]).is_err());
    m.kombinasyon_ayarla(vec![0x1D, 0x38, 0x25]).unwrap();
    assert_eq!(o.istenen().await.tuslar, [0x1D, 0x38, 0x25]);
    m.kilitle(&[c.clone()], Some("Beni dinleyin")).unwrap();
    let ilk_no = o.istenen().await.kilit.filter(|k| k.metin == "Beni dinleyin").unwrap().no;
    o.yaz(OgrenciMesaji::Kilitli(true)).await;
    bekle("kilit görünümü", || m.gorunum().cihazlar.iter().any(|x| x.kimlik == c && x.kilitli)).await;
    // Kopup dönen öğrenci güncel isteği bütünüyle alır.
    o.b.close(0u32.into(), b"");
    m.izle(true, None, false);
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    let d = o.istenen().await;
    assert_eq!((d.kilit.is_some(), d.izleme), (true, Izleme::Izgara));
    m.izle(true, Some((c.clone(), Izleme::Odak)), true);
    let d = o.istenen().await;
    assert_eq!((d.izleme, d.baslik_gonder, d.denetim), (Izleme::Odak, true, false));
    m.denetle(true);
    assert!(o.istenen().await.denetim);

    // Kısıtlama sadeleştirilip gider, sorun öğretmene döner; geçersiz liste hiçbir şeyi değiştirmez.
    use proto::kisit::{Internet, Kisit};
    let kisit = |s: &str| Kisit { internet: Internet::Yalniz(vec![s.into()]), uygulamalar: vec!["Steam.exe".into()], usb: true };
    assert!(m.kisitla(&[c.clone()], kisit("eba")).is_err());
    m.kisitla(&[c.clone()], kisit("https://www.eba.gov.tr/x")).unwrap();
    let beklenen = Kisit { internet: Internet::Yalniz(vec!["eba.gov.tr".into()]), uygulamalar: vec!["steam".into()], usb: true };
    assert_eq!(o.istenen().await.kisit, beklenen);
    let gorunen = || m.gorunum().cihazlar.into_iter().find(|x| x.kimlik == c).map(|x| (x.kisit, x.kisit_hatasi)).unwrap();
    o.yaz(OgrenciMesaji::KisitHatasi(Some("olmadı".into()))).await;
    bekle("kısıtlama sorunu", || gorunen() == (Some(beklenen.clone()), Some("olmadı".into()))).await;
    o.yaz(OgrenciMesaji::KisitHatasi(None)).await;
    bekle("sorun geçti", || gorunen().1.is_none()).await;
    m.kisitla(&[c.clone()], Kisit::default()).unwrap();
    assert_eq!(o.istenen().await.kisit, Kisit::default());
    assert!(gorunen().0.is_none());

    // Yeniden kilitlenince eski numara için gelen açma bildirimi yok sayılır, yenisi kilidi kaldırır.
    m.kilitle(&[c.clone()], Some("y")).unwrap();
    let no = o.istenen().await.kilit.unwrap().no;
    assert_ne!(no, ilk_no);
    o.yaz(OgrenciMesaji::KilitAcildi(ilk_no)).await;
    o.yaz(OgrenciMesaji::KilitAcildi(no)).await;
    assert!(o.istenen().await.kilit.is_none());
    assert!(m.gorunum().cihazlar.iter().all(|c| !c.kilit_istendi));

    // İkinci öğrenci odak dışında kalır ve birincinin sorusunu yanıtlayamaz.
    let mut o2 = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i2).await;
    let d = o2.istenen().await;
    assert_eq!((d.izleme, d.denetim), (Izleme::Izgara, false));
    let (m2, c2) = (m.clone(), c.clone());
    let soru = tokio::spawn(async move { m2.komut(&c2, Komut::PencereListele).await });
    let Some(OgretmenMesaji::Komut { id, .. }) = o.oku().await else { panic!() };
    o2.yaz(OgrenciMesaji::Sonuc { id, sonuc: Err("sahte".into()) }).await;
    sleep(Duration::from_millis(200)).await;
    o.yaz(OgrenciMesaji::Sonuc { id, sonuc: Ok(Yanit::Pencereler(vec![])) }).await;
    assert_eq!(soru.await.unwrap().unwrap(), Yanit::Pencereler(vec![]));

    // Girdi yalnızca odaktaki öğrenciye gider.
    let tus = Girdi::Tus { kod: 30, basili: true };
    let c_2 = m.gorunum().cihazlar.into_iter().find(|x| x.kimlik != c).unwrap().kimlik;
    m.girdi(&c_2, tus);
    m.girdi(&c, tus);
    assert_eq!(o.oku().await, Some(OgretmenMesaji::Girdi(tus)));
    m.kilitle(&[c_2], Some("x")).unwrap();
    assert!(o2.istenen().await.kilit.is_some(), "arada girdi gelmemeliydi");

    // Yanıt beklerken kopan bağlantı hemen bildirilir.
    let (m2, c2) = (m.clone(), c.clone());
    let soru = tokio::spawn(async move { m2.komut(&c2, Komut::PencereListele).await });
    o.oku().await;
    o.b.close(0u32.into(), b"");
    assert!(timeout(Duration::from_secs(3), soru).await.unwrap().unwrap().is_err());

    // Aynı kimlikle ikinci bağlantı eskisini kapatır.
    let ilk = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    bekle("bağlandı", || m.gorunum().cihazlar.iter().all(|c| c.bagli)).await;
    let _ikinci = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    ilk.b.closed().await;
    assert_eq!(kapanis(&ilk.b), Some(KOD_YENILENDI));
    // Konsol kapanınca öğrenci bunu kopmadan ayırt eder.
    m.kapat().await;
    o2.b.closed().await;
    assert_eq!(kapanis(&o2.b), Some(KOD_KAPANDI));
}

#[tokio::test(flavor = "multi_thread")]
async fn kareler_ve_kotu_ogrenci() {
    let k = Gecici::yeni();
    let m = merkez(&k).await;
    m.kayit_penceresi(true);
    let i = kaydet(&m, &k.0.join("o1")).await;
    let kd = kayit::kayit_oku(&k.0.join("o1")).unwrap();
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    o.istenen().await;
    let c = m.gorunum().cihazlar[0].kimlik.clone();
    // 320×180 bildiren JPEG başlığı ve dolgu.
    let veri = |sira: u32| [&[0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 180, 1, 64][..], &[sira as u8; 5000]].concat();
    let kare = |tur, anahtar, sira| Kare { tur, anahtar, sira, en: 320, boy: 180, veri: veri(sira) };
    let mut g = ag::kare::KareGonderici::yeni(o.b.clone(), ag::kare::YOLDA_DENETIM);
    let mut yolla = async |k: Kare| drop(g.gonder(k.tur, k.anahtar, Arc::new(tel::kodla(&k).unwrap())).await.unwrap());

    // İzleme kapalıyken gelen görüntü saklanmaz.
    yolla(kare(KareTuru::Jpeg, true, 1)).await;
    sleep(Duration::from_millis(200)).await;
    assert!(m.izgara(&c).is_none());
    m.izle(true, None, false);
    yolla(kare(KareTuru::Jpeg, true, 2)).await;
    bekle("küçük resim", || m.izgara(&c).is_some_and(|v| v.ends_with(&[2]))).await;
    // Bildirdiğinden büyük açılan resim arayüze ulaşmaz.
    let mut sahte = kare(KareTuru::Jpeg, true, 3);
    sahte.veri[7..11].copy_from_slice(&[0xFF; 4]);
    yolla(sahte).await;
    sleep(Duration::from_millis(200)).await;
    assert!(m.izgara(&c).unwrap().ends_with(&[2]));

    m.izle(false, Some((c.clone(), Izleme::Odak)), false);
    assert!(m.izgara(&c).is_none());
    let mut olaylar = m.olaylar();
    o.istenen().await;
    assert_eq!(o.istenen().await.izleme, Izleme::Odak);
    // Anahtarsız başlangıç gösterilmez, anahtar kare istenir.
    yolla(kare(KareTuru::H264, false, 7)).await;
    assert_eq!(o.oku().await, Some(OgretmenMesaji::AnahtarKare));
    yolla(kare(KareTuru::H264, true, 8)).await;
    let sira = timeout(Duration::from_secs(3), async {
        loop {
            if let Olay::Odak { kare, .. } = olaylar.recv().await.unwrap() {
                return kare.sira;
            }
        }
    });
    assert_eq!(sira.await.unwrap(), 8);

    // Protokole uymayan veri yalnızca o bağlantıyı düşürür.
    o.yaz.write_all(&[0xFF; 64]).await.unwrap();
    timeout(Duration::from_secs(5), o.b.closed()).await.unwrap();
    bekle("koptu", || !m.gorunum().cihazlar[0].bagli).await;
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    o.istenen().await;
}

async fn dosya_al(y: &mut SendStream, r: &mut RecvStream, klasor: &std::path::Path) -> anyhow::Result<PathBuf> {
    let Some(Akis::Dosya(b)) = tel::oku(r, AZAMI_MESAJ).await? else { panic!("dosya başlığı bekleniyordu") };
    servis::dosya::al(b, y, r, klasor).await
}

#[tokio::test(flavor = "multi_thread")]
async fn odev_toplama() {
    let k = Gecici::yeni();
    let m = merkez(&k).await;
    m.kayit_penceresi(true);
    let i = kaydet(&m, &k.0.join("o1")).await;
    kaydet(&m, &k.0.join("o2")).await;
    let kd = kayit::kayit_oku(&k.0.join("o1")).unwrap();
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    o.istenen().await;
    o.yaz(OgrenciMesaji::Durum(Durum { kullanici: Some(r"..\ali:1".into()), ..Default::default() })).await;
    let cihaz = |bagli: bool| m.gorunum().cihazlar.into_iter().find(|c| c.bagli == bagli);
    bekle("kullanıcı", || cihaz(true).is_some_and(|c| c.kullanici.is_some())).await;
    let hepsi = [cihaz(true).unwrap().kimlik, cihaz(false).unwrap().kimlik];
    m.cihaz_adlandir(&hepsi[0], "PC/1").unwrap();
    let (teslim, ust) = (k.0.join("teslim"), k.0.join("Sınıf Ödevleri"));
    let topla = async |dosyalar: Vec<OdevParca>| {
        let (b, teslim) = (o.b.clone(), teslim.clone());
        let ogrenci = tokio::spawn(async move {
            let (mut y, mut r) = b.accept_bi().await.unwrap();
            assert_eq!(tel::oku(&mut r, AZAMI_MESAJ).await.unwrap(), Some(Akis::OdevTopla));
            if dosyalar.is_empty() {
                let _ = servis::odev::gonder(&mut y, Some(&teslim)).await;
            }
            // Kötü öğrenci: öğretmen akışı yarıda kapatabilir.
            for d in dosyalar {
                if tel::yaz(&mut y, &d).await.is_err() {
                    break;
                }
            }
            let _ = y.finish();
            let _ = y.stopped().await;
        });
        let r = timeout(Duration::from_secs(20), m.odev_topla(&hepsi, &ust, "Ödev 24/12")).await.unwrap().unwrap();
        ogrenci.await.unwrap();
        r
    };

    // Boş klasör: hata yok, öğretmende boş klasör kalmaz. Bağlı olmayan bilgisayar bildirilir.
    let (yol, s) = topla(vec![]).await;
    assert!(yol.is_none() && s[0].hata.is_none() && s[0].dosya == 0 && s[1].hata.is_some());
    assert!(teslim.is_dir());
    assert_eq!(std::fs::read_dir(&ust).unwrap().count(), 0);

    let buyuk: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
    std::fs::create_dir_all(teslim.join("proje/resim")).unwrap();
    std::fs::write(teslim.join("ödev.docx"), &buyuk).unwrap();
    std::fs::write(teslim.join("proje/resim/boş.txt"), b"").unwrap();
    std::fs::write(teslim.join("~$ödev.docx"), b"x").unwrap();
    // Öğretmende 260 karakteri aşan yol.
    let uzun = format!("{0}/{0}/{0}.txt", "u".repeat(90));
    std::fs::create_dir_all(teslim.join(&uzun).parent().unwrap()).unwrap();
    std::fs::write(teslim.join(&uzun), b"uzun").unwrap();
    std::fs::write(teslim.join("oyun.lnk"), b"x").unwrap();
    // Başka programın kilitlediği dosya ötekileri durdurmaz.
    std::fs::write(teslim.join("kilitli.txt"), b"x").unwrap();
    let _kilitli = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 0).open(teslim.join("kilitli.txt")).unwrap();
    // Klasöre konan bağlantı izlenmez.
    std::fs::create_dir_all(k.0.join("özel")).unwrap();
    std::fs::write(k.0.join("özel/sir.txt"), b"x").unwrap();
    assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(teslim.join("bağ")).arg(k.0.join("özel")).output().unwrap().status.success());
    for n in 1..=2 {
        let (yol, s) = topla(vec![]).await;
        // İkinci toplama birincinin üzerine yazmaz.
        let yol = yol.unwrap();
        assert_eq!(yol, ust.join(if n == 1 { "Ödev 24_12" } else { "Ödev 24_12 (2)" }));
        assert_eq!((s[0].dosya, &s[0].hata), (3, &None));
        let mut a = s[0].atlanan.iter().map(|a| a.split(':').next().unwrap()).collect::<Vec<_>>();
        a.sort();
        assert_eq!(a, ["bağ", "kilitli.txt", "oyun.lnk"]);
        let pc = yol.join("PC_1 (.._ali_1)");
        assert!(std::fs::read(pc.join("ödev.docx")).unwrap() == buyuk);
        assert_eq!(std::fs::read(pc.join("proje/resim/boş.txt")).unwrap(), b"");
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", pc.join("ödev.docx").display())).unwrap().contains("ZoneId=3"));
        assert_eq!(std::fs::read(pc.join(&uzun)).unwrap(), b"uzun");
        assert_eq!(std::fs::read_dir(&pc).unwrap().count(), 3);
    }
    assert!(teslim.join("ödev.docx").exists(), "dosyalar öğrencide kalmalı");

    // Protokolü bozan öğrenci klasörün dışına yazamaz, yarım dosya bırakamaz.
    let d = |y: &[&str]| OdevParca::Dosya(y.iter().map(|y| y.to_string()).collect());
    let v = || OdevParca::Veri(vec![1; 10]);
    let once = std::fs::read_dir(&k.0).unwrap().count();
    for kotu in [
        vec![d(&["..", "..", "kötü.txt"]), v(), OdevParca::Bitti],
        vec![d(&[r"C:\kötü.txt"]), v()],
        vec![d(&[]), v()],
        vec![d(&["a.lnk"]), v()],
        vec![v()],
        vec![OdevParca::Bitti],
        vec![d(&["yarım.txt"]), v(), OdevParca::Son(Ok(()))],
        vec![d(&["a.txt"]), OdevParca::Veri(vec![])],
        vec![d(&["a.{0}", "b.txt"]), v()],
        vec![d(&["yarım.txt"]), v()],
        vec![d(&["yarım.txt"]), d(&["b.txt"])],
    ] {
        let (yol, s) = topla(kotu.clone()).await;
        assert!(s[0].hata.is_some() && s[0].dosya == 0 && yol.is_none(), "{kotu:?}");
    }
    let (yol, s) = topla(vec![d(&["a.txt"]), v(), OdevParca::Bitti, d(&["A.txt"]), v(), OdevParca::Bitti]).await;
    assert!(s[0].hata.is_some() && s[0].dosya == 1);
    let pc = yol.unwrap().join("PC_1 (.._ali_1)");
    assert_eq!(std::fs::read(pc.join("a.txt")).unwrap(), [1; 10]);
    assert_eq!(std::fs::read_dir(pc).unwrap().count(), 1, "yarım dosya kaldı");
    // Bitmeyecek kadar çok klasör: tarama durur, gelen dosyalar kalır.
    for n in 0..5000 {
        std::fs::create_dir(teslim.join("proje").join(n.to_string())).unwrap();
    }
    let (_, s) = topla(vec![]).await;
    assert!(s[0].hata.as_ref().unwrap().contains("çok fazla dosya"), "{:?}", s[0]);
    assert_eq!(std::fs::read_dir(&k.0).unwrap().count(), once);
}

#[tokio::test(flavor = "multi_thread")]
async fn dosya_gonderimi_ve_devami() {
    let k = Gecici::yeni();
    let m = merkez(&k).await;
    m.kayit_penceresi(true);
    let i = kaydet(&m, &k.0.join("o1")).await;
    let kd = kayit::kayit_oku(&k.0.join("o1")).unwrap();
    let c = m.gorunum().cihazlar[0].kimlik.clone();
    let veri: Vec<u8> = (0..20_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
    let kaynak = k.0.join("ödev.zip");
    std::fs::write(&kaynak, &veri).unwrap();
    let hedef = k.0.join("gelen");
    let mut olaylar = m.olaylar();
    let mut sonuc = async || {
        timeout(Duration::from_secs(30), async {
            loop {
                match olaylar.recv().await.unwrap() {
                    Olay::Dosya { hata: Some(h), .. } => return Err(h),
                    Olay::Dosya { yuzde: 100, .. } => return Ok(()),
                    _ => {}
                }
            }
        })
        .await
        .unwrap()
    };

    // Bağlı olmayan cihaza gönderim hata olarak bildirilir.
    m.dosya_gonder(&[c.clone()], kaynak.clone()).await.unwrap();
    assert!(sonuc().await.is_err());

    // Aktarımın ortasında kopar; yarım parça kalmalı.
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    o.istenen().await;
    let (b, h) = (o.b.clone(), hedef.clone());
    let alan = tokio::spawn(async move {
        let (mut y, mut r) = b.accept_bi().await.unwrap();
        dosya_al(&mut y, &mut r, &h).await
    });
    m.dosya_gonder(&[c.clone()], kaynak.clone()).await.unwrap();
    let parca = async || {
        loop {
            if let Some(p) = std::fs::read_dir(&hedef).ok().and_then(|mut d| d.next()) {
                let n = p.unwrap().metadata().unwrap().len();
                if n > 1_000_000 {
                    return n;
                }
            }
            sleep(Duration::from_millis(1)).await;
        }
    };
    timeout(Duration::from_secs(10), parca()).await.unwrap();
    o.b.close(0u32.into(), b"");
    assert!(alan.await.unwrap().is_err());
    assert!(sonuc().await.is_err());

    // Yeniden bağlanınca kaldığı yerden sürer; ikinci gönderim kopya üretmez.
    let mut o = Ogrenci::baglan(&m, &kd.ca, &kd.sinif, &i).await;
    o.istenen().await;
    for _ in 0..2 {
        m.dosya_gonder(&[c.clone()], kaynak.clone()).await.unwrap();
        let (mut y, mut r) = o.b.accept_bi().await.unwrap();
        let yol = dosya_al(&mut y, &mut r, &hedef).await.unwrap();
        sonuc().await.unwrap();
        assert_eq!(yol, hedef.join("ödev.zip"));
        assert!(std::fs::read(&yol).unwrap() == veri);
        assert_eq!(std::fs::read_dir(&hedef).unwrap().count(), 1);
    }
    // Aynı adlı farklı dosya, öncekinin üzerine yazmaz.
    std::fs::write(&kaynak, b"yeni").unwrap();
    m.dosya_gonder(&[c.clone()], kaynak.clone()).await.unwrap();
    let (mut y, mut r) = o.b.accept_bi().await.unwrap();
    assert_eq!(dosya_al(&mut y, &mut r, &hedef).await.unwrap(), hedef.join("ödev (2).zip"));
    sonuc().await.unwrap();
    // Aynı dosyanın süren bir aktarımı varken ikincisi reddedilir, parçaya dokunulmaz.
    std::fs::write(&kaynak, b"ayni anda").unwrap();
    let parca = hedef.join(format!(".{}.parca", hex(&servis::dosya::ozet(&kaynak).await.unwrap())));
    let suren = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().create(true).append(true), 0).open(&parca).unwrap();
    m.dosya_gonder(&[c.clone()], kaynak.clone()).await.unwrap();
    let (mut y, mut r) = o.b.accept_bi().await.unwrap();
    assert!(dosya_al(&mut y, &mut r, &hedef).await.is_err());
    assert!(sonuc().await.is_err());
    drop(suren);
    // Boş dosya da gidebilmeli.
    std::fs::write(k.0.join("bos.txt"), b"").unwrap();
    m.dosya_gonder(&[c], k.0.join("bos.txt")).await.unwrap();
    let (mut y, mut r) = o.b.accept_bi().await.unwrap();
    dosya_al(&mut y, &mut r, &hedef).await.unwrap();
}

/// Gerçek servisle, ajansız: kilit ne zaman diskte kalır, ne zaman kalkar?
#[tokio::test(flavor = "multi_thread")]
async fn kilit_servis_ve_konsol_kapanisinda() {
    let k = Gecici::yeni();
    let m = merkez(&k).await;
    m.kayit_penceresi(true);
    let o = k.0.join("o1");
    kaydet(&m, &o).await;
    m.kombinasyon_ayarla(vec![0x1D, 0x38, 0x25]).unwrap();
    let hepsi = [m.gorunum().cihazlar[0].kimlik.clone()];
    std::fs::write(o.join("son_adres.txt"), yerel(&m).to_string()).unwrap();
    let ayar = servis::Ayar { gelenler: o.join("gelen"), teslim: Some(o.join("teslim")), klasor: o.clone(), ajan: o.join("yok.exe") };
    let baslat = || {
        let (tx, rx) = tokio::sync::watch::channel(false);
        (tx, tokio::spawn(servis::calistir(ayar.clone(), rx)))
    };
    let diskte = || std::fs::read_to_string(o.join("kilit.json")).is_ok_and(|s| s.contains("dersimiz"));

    let (dur, is) = baslat();
    bekle("bağlandı", || m.gorunum().cihazlar[0].bagli).await;
    m.kilitle(&hepsi, Some("dersimiz")).unwrap();
    bekle("kilit diskte", diskte).await;
    // Servis durup yeniden başlarken kilit kalır.
    dur.send(true).unwrap();
    is.await.unwrap().unwrap();
    bekle("koptu", || !m.gorunum().cihazlar[0].bagli).await;
    assert!(diskte());
    let (_dur, _is) = baslat();
    bekle("yeniden bağlandı", || m.gorunum().cihazlar[0].bagli).await;
    assert!(diskte());
    // Listeden silinen bilgisayar kilitli kalmaz.
    m.cihaz_sil(&hepsi[0]).unwrap();
    bekle("silinince açıldı", || !diskte()).await;

    // Konsol bilerek kapatılınca açılır.
    bekle("yeniden kayıt", || !m.gorunum().bekleyenler.is_empty()).await;
    m.kaydi_onayla(&[m.gorunum().bekleyenler[0].kimlik.clone()]);
    bekle("üçüncü bağlantı", || m.gorunum().cihazlar.first().is_some_and(|c| c.bagli)).await;
    m.kilitle(&hepsi, Some("dersimiz")).unwrap();
    bekle("kilit diskte", diskte).await;
    m.kapat().await;
    bekle("konsol kapanınca açıldı", || !diskte()).await;
}
