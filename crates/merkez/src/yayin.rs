//! Öğretmen ekranının öğrencilere yayını: bir kez kodlanır, herkese ayrı ayrı gönderilir.

use crate::{Merkez, Olay};
use ag::kare::Gonderim;
use anyhow::Result;
use medya::{Kodlayici, Olcekleyici};
use platform::ekran::Yakalayici;
use proto::*;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const ARALIK: Duration = Duration::from_millis(33);
/// Tek öğrencinin sorunu, sürekli anahtar kareyle herkesin görüntüsünü bozmasın.
const ANAHTAR_ARALIGI: Duration = Duration::from_secs(2);
/// Hep sorunlu bir öğrenci varsa aralık her seferinde ikiye katlanarak buraya kadar uzar.
const AZAMI_ANAHTAR_ARALIGI: Duration = Duration::from_secs(16);
const AZAMI_BPS: u32 = 8_000_000;
const ASGARI_BPS: u32 = 1_000_000;
/// Yayın bu toplamı alıcılara bölerek başlar. Kablosuzda hava tek olduğu için 30 × 4 Mbit ağı
/// baştan tıkardı; ağ yetişiyorsa hız `yeni_hiz` ile kendiliğinden yükselir.
const BASLANGIC_TOPLAMI: u32 = 45_000_000;
/// Yolda bu kadar kare birikmişse ağ yetişemiyor demektir; kare atılmadan önce hız düşürülür.
const GECIKME: usize = 12;
/// Ağı tıkayan hız bu süre boyunca yeniden denenmez.
const TAVAN_SURESI: Duration = Duration::from_secs(60);

pub(crate) struct Yayin {
    pub alicilar: HashSet<String>,
    pub kip: YayinKipi,
    anahtar: Arc<AtomicBool>,
    dur: Arc<AtomicBool>,
}

impl Yayin {
    pub fn anahtar_iste(&self) {
        self.anahtar.store(true, Ordering::Relaxed);
    }
}

impl Drop for Yayin {
    fn drop(&mut self) {
        self.dur.store(true, Ordering::Relaxed);
    }
}

impl Merkez {
    /// Yayın sürerken çağrılırsa yalnızca alıcılar ve kip değişir.
    pub fn yayin_baslat(self: &Arc<Self>, cihazlar: &[String], kip: YayinKipi) -> Result<()> {
        let alicilar: HashSet<String> = cihazlar.iter().cloned().collect();
        let mut ic = self.ic();
        if let Some(y) = &mut ic.yayin {
            (y.alicilar, y.kip) = (alicilar, kip);
            y.anahtar_iste();
        } else {
            let y = Yayin { alicilar, kip, anahtar: Arc::new(AtomicBool::new(true)), dur: Arc::default() };
            let (anahtar, dur, m) = (y.anahtar.clone(), y.dur.clone(), self.clone());
            let bps = (BASLANGIC_TOPLAMI / cihazlar.len().max(1) as u32).clamp(ASGARI_BPS, AZAMI_BPS);
            let (tx, rx) = mpsc::channel(2);
            self.rt.spawn(dagit(m.clone(), rx, y.anahtar.clone(), y.dur.clone()));
            std::thread::Builder::new().name("yayin".into()).spawn(move || {
                if let Err(e) = kodla(&anahtar, &dur, &tx, bps) {
                    m.bildir(Olay::Bildirim(format!("Ekran yayını durdu: {e:#}")));
                    m.yayin_durdur();
                }
            })?;
            ic.yayin = Some(y);
        }
        self.yansit(&mut ic);
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(())
    }

    pub fn yayin_durdur(&self) {
        let mut ic = self.ic();
        if ic.yayin.take().is_some() {
            self.yansit(&mut ic);
            drop(ic);
            self.bildir(Olay::Degisti);
        }
    }
}

struct Paket {
    anahtar: bool,
    veri: Arc<Vec<u8>>,
    /// Dağıtıcı ağın yetişemediğini görürse yeni bit hızını buradan ister.
    bps: tokio::sync::watch::Sender<u32>,
}

fn kodla(anahtar: &AtomicBool, dur: &AtomicBool, tx: &mpsc::Sender<Paket>, bps: u32) -> Result<()> {
    let bps = tokio::sync::watch::Sender::new(bps);
    let mut olcek = Olcekleyici::default();
    let mut y: Option<Yakalayici> = None;
    let mut k: Option<Kodlayici> = None;
    let (mut sira, mut kirli, mut art_arda_hata) = (0u32, 0u8, 0);
    let (mut son_anahtar, mut anahtar_araligi) = (None::<Instant>, ANAHTAR_ARALIGI);
    while !dur.load(Ordering::Relaxed) {
        let bas = Instant::now();
        let kare = (|| -> Result<Option<Kare>> {
            if y.is_none() {
                y = Some(Yakalayici::ac()?);
                kirli = 4;
            }
            let yk = y.as_mut().unwrap();
            let d = yk.bekle(Duration::from_millis(5))?;
            if d.goruntu || d.imlec {
                kirli = 4;
            }
            let anahtar_ver = anahtar.load(Ordering::Relaxed) && son_anahtar.is_none_or(|s| s.elapsed() >= anahtar_araligi);
            if kirli == 0 && !anahtar_ver {
                return Ok(None);
            }
            let hiz = *bps.borrow();
            match &mut k {
                Some(k) if k.kaynak() == yk.boyut() => {
                    if k.bps() != hiz {
                        k.hiz_degistir(hiz)?;
                    }
                }
                _ => k = Some(Kodlayici::yeni(yk.boyut(), hiz)?),
            }
            // Öğrenciler, öğretmenin Büyüteç ile gördüğünü görsün.
            let (boyut, bolge) = (yk.boyut(), yk.buyutec());
            let mut resim = yk.goruntu(true);
            if let Some(b) = bolge {
                resim = olcek.buyut(resim, boyut, b)?;
            }
            let Some(c) = k.as_mut().unwrap().kodla(resim, anahtar_ver)? else { return Ok(None) };
            kirli = kirli.saturating_sub(1);
            if c.anahtar {
                anahtar.store(false, Ordering::Relaxed);
                anahtar_araligi = sonraki_aralik(anahtar_araligi, son_anahtar.map(|s| s.elapsed()));
                son_anahtar = Some(Instant::now());
            }
            sira = sira.wrapping_add(1);
            Ok(Some(Kare { tur: KareTuru::H264, anahtar: c.anahtar, sira, en: c.boyut.0 as u16, boy: c.boyut.1 as u16, veri: c.veri }))
        })();
        match kare {
            Ok(Some(kare)) => {
                art_arda_hata = 0;
                let p = Paket { anahtar: kare.anahtar, veri: Arc::new(tel::kodla(&kare)?), bps: bps.clone() };
                if tx.blocking_send(p).is_err() {
                    return Ok(());
                }
            }
            Ok(None) => art_arda_hata = 0,
            Err(e) => {
                // Çözünürlük değişimi, UAC ve kilit ekranı geçicidir.
                y = None;
                art_arda_hata += 1;
                if art_arda_hata > 120 {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        std::thread::sleep(ARALIK.saturating_sub(bas.elapsed()));
    }
    Ok(())
}

async fn dagit(m: Arc<Merkez>, mut rx: mpsc::Receiver<Paket>, anahtar: Arc<AtomicBool>, dur: Arc<AtomicBool>) {
    let (mut gonderilen, mut geciken) = (0u32, 0u32);
    let (mut olcum, mut tavan) = (Instant::now(), (AZAMI_BPS, Instant::now()));
    while let Some(p) = rx.recv().await {
        if dur.load(Ordering::Relaxed) {
            return;
        }
        let alicilar: Vec<_> = {
            let ic = m.ic();
            let Some(y) = &ic.yayin else { return };
            y.alicilar.iter().filter_map(|c| ic.bagli.get(c)).map(|b| b.gonderici.clone()).collect()
        };
        for g in alicilar {
            // Kopan bağlantı buradan temizlenmez; kendi görevi halleder.
            let mut g = g.lock().await;
            match g.gonder(KareTuru::H264, p.anahtar, p.veri.clone()).await {
                Ok(Gonderim::Gitti) if g.yolda() <= GECIKME => gonderilen += 1,
                Ok(Gonderim::Gitti) => geciken += 1,
                Ok(Gonderim::Atildi(iste)) => {
                    geciken += 1;
                    if iste {
                        anahtar.store(true, Ordering::Relaxed);
                    }
                }
                Err(_) => {}
            }
        }
        if olcum.elapsed() > Duration::from_secs(3) {
            let simdiki = *p.bps.borrow();
            if tavan.1.elapsed() > TAVAN_SURESI {
                tavan.0 = AZAMI_BPS;
            }
            let yeni = yeni_hiz(simdiki, tavan.0, gonderilen, geciken);
            if yeni < simdiki {
                tavan = ((simdiki / 4 * 3).max(ASGARI_BPS), Instant::now());
            }
            if yeni != simdiki {
                p.bps.send_replace(yeni);
            }
            (gonderilen, geciken, olcum) = (0, 0, Instant::now());
        }
    }
}

/// Karelerin %10'undan fazlası gecikiyorsa hızı düşürür, %5'ten azsa yavaşça artırır.
/// Aradaki pay, bağlantısı kötü tek öğrencinin (1/30) bütün sınıfı düşük kalitede tutmasını önler.
fn yeni_hiz(simdiki: u32, tavan: u32, gonderilen: u32, geciken: u32) -> u32 {
    if geciken * 10 > gonderilen + geciken {
        (simdiki / 2).max(ASGARI_BPS)
    } else if gonderilen > 0 && geciken * 20 <= gonderilen + geciken {
        (simdiki / 2 * 3).min(tavan).max(simdiki)
    } else {
        simdiki
    }
}

/// `gecen`: önceki anahtar kareden beri. Sık isteniyorsa aralık uzar, sakinleşince başa döner.
fn sonraki_aralik(aralik: Duration, gecen: Option<Duration>) -> Duration {
    if gecen.is_some_and(|g| g < aralik * 2) { (aralik * 2).min(AZAMI_ANAHTAR_ARALIGI) } else { ANAHTAR_ARALIGI }
}

#[test]
fn hiz_uyarlama() {
    let h = |simdiki, gonderilen, geciken| yeni_hiz(simdiki, AZAMI_BPS, gonderilen, geciken);
    assert_eq!(h(4_000_000, 50, 50), 2_000_000);
    assert_eq!(h(1_000_000, 0, 50), 1_000_000);
    assert_eq!(h(2_000_000, 100, 0), 3_000_000);
    assert_eq!(h(2_000_000, 93, 7), 2_000_000);
    assert_eq!(h(2_000_000, 97, 3), 3_000_000);
    assert_eq!(h(2_000_000, 0, 0), 2_000_000);
    assert_eq!(h(AZAMI_BPS, 100, 0), AZAMI_BPS);
    // Az önce ağı tıkayan hıza dönülmez; tavanın üstünde kalınmışsa da hız kendiliğinden düşmez.
    assert_eq!(yeni_hiz(2_000_000, 2_500_000, 100, 0), 2_500_000);
    assert_eq!(yeni_hiz(3_000_000, 2_500_000, 100, 0), 3_000_000);
}

#[test]
fn surekli_istenen_anahtar_kare_seyrelir() {
    let sn = Duration::from_secs;
    assert_eq!(sonraki_aralik(sn(2), None), sn(2));
    assert_eq!(sonraki_aralik(sn(2), Some(sn(2))), sn(4));
    assert_eq!(sonraki_aralik(sn(16), Some(sn(17))), sn(16));
    assert_eq!(sonraki_aralik(sn(16), Some(sn(60))), sn(2));
}
