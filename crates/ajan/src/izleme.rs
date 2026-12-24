//! Ekranı yakalayıp öğretmene gönderilecek kareleri üreten iş parçacığı.
//! `Bosta` kipinde yakalama tamamen kapalıdır.

use anyhow::Result;
use medya::{Kodlayici, Olcekleyici, jpeg, sigdir};
use platform::ekran::Yakalayici;
use proto::{AjandanMesaj, Izleme, Kare, KareTuru};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const IZGARA: (u32, u32) = (320, 180);
const AZAMI_BPS: u32 = 6_000_000;
const ASGARI_BPS: u32 = 1_000_000;
/// Ağ bu süre boyunca yetiştiyse hız yeniden artırılır.
const HIZ_SURESI: Duration = Duration::from_secs(10);
/// Tıkanan ağa art arda büyük anahtar kare yollamak tıkanıklığı uzatır.
const YAVASLAMA_ARALIGI: Duration = Duration::from_secs(1);
/// Değişiklikten sonra görüntü netleşsin diye fazladan kodlanan kare sayısı.
const TAZELEME: u8 = 4;

#[derive(Default)]
struct Istek {
    kip: Izleme,
    anahtar: bool,
    yavasla: bool,
    denetim: bool,
    sorun: Option<String>,
}

type Ortak = Arc<(Mutex<Istek>, Condvar)>;

pub struct Izleyici(Ortak);

impl Izleyici {
    pub fn baslat(servise: mpsc::Sender<AjandanMesaj>) -> Result<Self> {
        let o = Ortak::default();
        let ortak = o.clone();
        std::thread::Builder::new().name("yakalama".into()).spawn(move || dongu(&ortak, &servise))?;
        Ok(Self(o))
    }

    pub fn kip(&self, k: Izleme) {
        let mut i = self.0.0.lock().unwrap();
        i.kip = k;
        i.yavasla = false;
        i.anahtar = true;
        self.0.1.notify_one();
    }

    pub fn anahtar_iste(&self) {
        self.0.0.lock().unwrap().anahtar = true;
        self.0.1.notify_one();
    }

    /// Ağ karelere yetişemiyor.
    pub fn yavasla(&self) {
        self.0.0.lock().unwrap().yavasla = true;
    }

    /// Öğretmen fareyi kullanıyor: keskinlik yerine çabukluk önemli.
    pub fn denetim(&self, acik: bool) {
        self.0.0.lock().unwrap().denetim = acik;
        self.anahtar_iste();
    }

    pub fn sorun(&self) -> Option<String> {
        self.0.0.lock().unwrap().sorun.clone()
    }
}

fn aralik(k: Izleme, denetim: bool) -> Duration {
    Duration::from_millis(match k {
        Izleme::Bosta => 3_600_000,
        Izleme::Izgara => 1000,
        Izleme::Odak if denetim => 33,
        Izleme::Odak => 66,
        Izleme::OdakJpeg => 100,
    })
}

fn dongu(o: &Ortak, servise: &mpsc::Sender<AjandanMesaj>) {
    let mut y: Option<Yakalayici> = None;
    let mut k: Option<Kodlayici> = None;
    let mut olcek = Olcekleyici::default();
    let mut sira = 0u32;
    let mut kirli = 0u8;
    let mut son = Instant::now();
    let (mut bps, mut hiz_degisti) = (AZAMI_BPS, Instant::now());
    let mut anahtar_borcu = false;
    loop {
        // Kip değişirse beklemeden uyan; yoksa kare aralığını doldur.
        let (kip, mut anahtar) = {
            let mut i = o.0.lock().unwrap();
            loop {
                let kalan = aralik(i.kip, i.denetim).saturating_sub(son.elapsed());
                if i.anahtar || (kalan.is_zero() && i.kip != Izleme::Bosta) {
                    break;
                }
                if i.kip == Izleme::Bosta {
                    // Yakalayıcı açık kalırsa ekran kartını meşgul eder.
                    (y, k) = (None, None);
                    i.sorun = None;
                    // Süreyle beklenirse bir saat sonra süre hep dolmuş sayılır ve döngü boşa döner.
                    i = o.1.wait(i).unwrap();
                    continue;
                }
                i = o.1.wait_timeout(i, kalan).unwrap().0;
            }
            let yavasla = i.yavasla && hiz_degisti.elapsed() > YAVASLAMA_ARALIGI;
            if yavasla {
                (i.yavasla, i.anahtar) = (false, true);
            }
            let yeni = if yavasla {
                (bps / 2).max(ASGARI_BPS)
            } else if hiz_degisti.elapsed() > HIZ_SURESI {
                (bps * 3 / 2).min(AZAMI_BPS)
            } else {
                bps
            };
            if yavasla || yeni != bps {
                hiz_degisti = Instant::now();
            }
            bps = yeni;
            (i.kip, std::mem::take(&mut i.anahtar) | std::mem::take(&mut anahtar_borcu))
        };
        if kip == Izleme::Bosta {
            continue;
        }
        let onceki = std::mem::replace(&mut son, Instant::now());
        if kip != Izleme::Odak {
            k = None;
        }
        let sonuc = (|| -> Result<Option<Kare>> {
            if y.is_none() {
                y = Some(Yakalayici::ac()?);
                kirli = TAZELEME;
            }
            let yk = y.as_mut().unwrap();
            // Değişiklik beklenirken sıradaki tura kadar uyumak yerine ekran dinlenir; böylece
            // değişen görüntü aralık dolmuşsa hemen yollanır. GDI dinleyemez, yalnızca yoklar.
            let dinle = kip == Izleme::Odak && kirli == 0 && !anahtar && yk.yontem() == "DXGI";
            let d = yk.bekle(Duration::from_millis(if dinle { 30 } else { 5 }))?;
            if dinle && !d.goruntu && !d.imlec {
                son = onceki;
            }
            // Izgarada yalnızca fare oynadıysa kare göndermeye değmez.
            if anahtar || d.goruntu || (d.imlec && kip != Izleme::Izgara) {
                kirli = TAZELEME;
            }
            if kirli == 0 {
                return Ok(None);
            }
            let boyut = yk.boyut();
            sira = sira.wrapping_add(1);
            if kip == Izleme::Odak {
                if k.as_ref().is_none_or(|k| k.kaynak() != boyut) {
                    k = Some(Kodlayici::yeni(boyut, bps)?);
                    anahtar = true;
                }
                let kod = k.as_mut().unwrap();
                if kod.bps() != bps {
                    kod.hiz_degistir(bps)?;
                }
                // Kodlayıcı kareyi atladıysa `kirli` azalmaz, sonraki turda yeniden denenir.
                let Some(c) = kod.kodla(yk.goruntu(true), anahtar)? else {
                    sira = sira.wrapping_sub(1);
                    // Beklemeden yeniden denenirse ağa yer açılmadan işlemci yorulur.
                    anahtar_borcu |= anahtar;
                    return Ok(None);
                };
                kirli -= 1;
                return Ok(Some(Kare { tur: KareTuru::H264, anahtar: c.anahtar, sira, en: c.boyut.0 as u16, boy: c.boyut.1 as u16, veri: c.veri }));
            }
            kirli = 0;
            let (hedef, kalite) = if kip == Izleme::Izgara { (sigdir(boyut, IZGARA), 60) } else { (sigdir(boyut, (1280, 720)), 70) };
            let veri = jpeg(olcek.olcekle(yk.goruntu(true), boyut, hedef)?, hedef, kalite)?;
            Ok(Some(Kare { tur: KareTuru::Jpeg, anahtar: true, sira, en: hedef.0 as u16, boy: hedef.1 as u16, veri }))
        })();
        match sonuc {
            Ok(kare) => {
                o.0.lock().unwrap().sorun = None;
                if let Some(kare) = kare
                    && servise.blocking_send(AjandanMesaj::Kare(kare)).is_err()
                {
                    return;
                }
            }
            Err(e) => {
                // Masaüstü/çözünürlük değişiminde olağan. İlk yeniden açma hemen yapılır.
                let ilk = y.take().is_some();
                k = None;
                if !ilk {
                    o.0.lock().unwrap().sorun = Some(format!("{e:#}"));
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
}

/// Yalnızca ekranı okur, pencere açmaz. Ekranda sürekli hareket (video, oyun) varken anlamlıdır.
#[test]
#[ignore = "açık ve hareketli bir ekran ister; yaklaşık 10 saniye"]
fn odak_hizi() {
    let (tx, mut rx) = mpsc::channel(4);
    let i = Izleyici::baslat(tx).unwrap();
    let mut say = |ne: &str| {
        let (bas, mut n, mut bayt, mut anahtar) = (Instant::now(), 0u32, 0, 0);
        while bas.elapsed() < Duration::from_secs(3) {
            match rx.try_recv() {
                Ok(AjandanMesaj::Kare(k)) => (n, bayt, anahtar) = (n + 1, bayt + k.veri.len(), anahtar + k.anahtar as u32),
                Ok(m) => panic!("{m:?}"),
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        println!("{ne}: {:.1} kare/sn, {:.1} Mbit/sn, {anahtar} anahtar", n as f32 / 3.0, bayt as f32 * 8.0 / 3e6);
        n
    };
    i.kip(Izleme::Odak);
    assert!(say("izleme") > 0);
    i.denetim(true);
    say("denetim");
    i.yavasla();
    assert!(say("ağ yetişmeyince") > 0);
}
