//! Öğretmenin istediği kısıtlamaları uygular ve ders bitince kaldırır.
//!
//! Konsol bilerek kapanınca hemen, bağlantı koptuysa son temastan iki saat sonra kalkar;
//! böylece ağdan çıkan öğrenci kısıtlamadan kurtulmaz ama bilgisayar da kısıtlı kalmaz.
// shortcut: diske yazılmaz; bilgisayar yeniden başlayınca kısıtlama öğretmene bağlanınca geri
// gelir. Öğrenciler yeniden başlatıp telefon internetine geçiyorsa `kilit.json` gibi saklanmalı.

use anyhow::{Result, ensure};
use platform::kisit::{AgKipi, AgKisiti, UsbKilidi, acik_tarayicilar, programlari_kapat};
use platform::oturum::{self, Surec};
use platform::{an, gunluk, tarayici};
use proto::AjanaMesaj;
use proto::kisit::{Internet, Kisit};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

const DERS: Duration = Duration::from_secs(2 * 3600);
const TUR: Duration = Duration::from_millis(500);
/// Tarayıcının sekmelerini kaydedip kendiliğinden kapanması için.
const TARAYICI_SURESI: Duration = Duration::from_secs(5);

enum Emir {
    Iste(Kisit),
    Koptu,
}

/// Bırakılınca bütün kısıtlamaları kaldırıp öyle döner.
pub struct Kisitlama {
    emir: Option<Sender<Emir>>,
    is: Option<JoinHandle<()>>,
    /// Öğretmene gösterilecek sorun.
    pub hata: watch::Receiver<Option<String>>,
}

impl Kisitlama {
    pub fn baslat(ajana: mpsc::Sender<AjanaMesaj>) -> Self {
        let (tx, rx) = channel();
        let (hata_tx, hata) = watch::channel(None);
        let is = std::thread::spawn(move || dongu(&rx, &hata_tx, &ajana));
        Self { emir: Some(tx), is: Some(is), hata }
    }

    fn yolla(&self, e: Emir) {
        if let Some(t) = &self.emir {
            let _ = t.send(e);
        }
    }

    pub fn iste(&self, k: Kisit) {
        self.yolla(Emir::Iste(k));
    }

    /// `bitti`: öğretmen konsolu bilerek kapattı.
    pub fn koptu(&self, bitti: bool) {
        self.yolla(if bitti { Emir::Iste(Kisit::default()) } else { Emir::Koptu });
    }
}

impl Drop for Kisitlama {
    fn drop(&mut self) {
        self.emir = None;
        if let Some(i) = self.is.take() {
            let _ = i.join();
        }
    }
}

fn dongu(emirler: &Receiver<Emir>, hata: &watch::Sender<Option<String>>, ajana: &mpsc::Sender<AjanaMesaj>) {
    let (mut u, mut istenen, mut koptu) = (Uygulayici::default(), Kisit::default(), None);
    loop {
        let ilk = match emirler.recv_timeout(TUR) {
            Ok(e) => Some(e),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // Biriken istekler ara adımları uygulamadan sonuncuya iner.
        for e in ilk.into_iter().chain(emirler.try_iter()) {
            match e {
                Emir::Iste(k) => (istenen, koptu) = (k, None),
                Emir::Koptu => koptu = Some(an()),
            }
        }
        if koptu.is_some_and(|k| an() - k > DERS) {
            istenen = Kisit::default();
        }
        let sorun = u.tur(&istenen, ajana).err().map(|e| format!("{e:#}"));
        hata.send_if_modified(|h| {
            let degisti = *h != sorun;
            if degisti {
                if let Some(s) = &sorun {
                    gunluk!("kısıtlama: {s}");
                }
                *h = sorun;
            }
            degisti
        });
    }
    if let Err(e) = u.tur(&Kisit::default(), ajana) {
        gunluk!("kısıtlama kaldırılamadı: {e:#}");
    }
}

#[derive(Default)]
struct Uygulayici {
    ag: Option<(AgKipi, AgKisiti)>,
    /// Tarayıcılara yazılmış kural.
    site: Internet,
    /// Eski kurala göre sayfa açmış tarayıcılar ve sonlandırılacakları an.
    eski_tarayicilar: Vec<Surec>,
    son: Duration,
    usb: Option<UsbKilidi>,
}

impl Uygulayici {
    /// Uygulanamayan parça sonraki turda yeniden denenir; biri ötekileri durdurmaz.
    fn tur(&mut self, k: &Kisit, ajana: &mpsc::Sender<AjanaMesaj>) -> Result<()> {
        // Geliştirirken geliştiricinin kendi bilgisayarını kısıtlamasın.
        ensure!(oturum::sistem_mi() || *k == Kisit::default(), "kısıtlama yalnızca kurulu öğrenci programında çalışır");
        let sonuclar = [
            self.siteler(&k.internet, ajana),
            self.internet(&k.internet),
            if k.uygulamalar.is_empty() { Ok(()) } else { programlari_kapat(&k.uygulamalar) },
            if k.usb {
                self.usb.get_or_insert_default().tur()
            } else {
                self.usb = None;
                Ok(())
            },
        ];
        if !self.eski_tarayicilar.is_empty() && an() > self.son {
            self.eski_tarayicilar.drain(..).for_each(|s| s.bitir(Duration::ZERO));
        }
        sonuclar.into_iter().collect()
    }

    fn internet(&mut self, i: &Internet) -> Result<()> {
        let kip = match i {
            Internet::Acik => {
                self.ag = None;
                return Ok(());
            }
            // Site kuralı yazılamadıysa tarayıcı serbest kalmasın.
            Internet::Yalniz(_) | Internet::Haric(_) if self.site == *i => AgKipi::Tarayici,
            _ => AgKipi::Kapali,
        };
        if self.ag.as_ref().is_none_or(|(k, _)| *k != kip) {
            // Yenisi kurulduktan sonra eskisi kalkar; arada açık an kalmaz.
            self.ag = Some((kip, AgKisiti::kur(kip)?));
        }
        Ok(())
    }

    fn siteler(&mut self, i: &Internet, ajana: &mpsc::Sender<AjanaMesaj>) -> Result<()> {
        if self.site == *i {
            return Ok(());
        }
        tarayici::uygula(i)?;
        if i.tarayici_kapanmali(&self.site) {
            self.eski_tarayicilar = acik_tarayicilar()?;
            self.son = an() + TARAYICI_SURESI;
            if !self.eski_tarayicilar.is_empty() {
                let _ = ajana.try_send(AjanaMesaj::TarayiciKapat);
            }
        } else if *i == Internet::Acik {
            // Öğretmen hemen vazgeçti; henüz kapanmamış tarayıcılar kalsın.
            self.eski_tarayicilar.clear();
        }
        self.site = i.clone();
        Ok(())
    }
}

#[test]
fn yetkisiz_calisirken_hicbir_seyi_kisitlamaz() {
    if oturum::sistem_mi() {
        return;
    }
    let (tx, mut rx) = mpsc::channel(1);
    let k = Kisitlama::baslat(tx);
    let bekle = |hatali: bool| {
        let bas = std::time::Instant::now();
        while k.hata.borrow().is_some() != hatali {
            assert!(bas.elapsed() < Duration::from_secs(5), "hatalı={hatali} durumuna geçmedi");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    k.iste(Kisit { internet: Internet::Kapali, uygulamalar: vec!["boyle-bir-program-yok".into()], usb: true });
    bekle(true);
    k.koptu(false);
    std::thread::sleep(TUR * 2);
    assert!(k.hata.borrow().is_some(), "ağ kopunca kısıtlama sürmeli");
    k.koptu(true);
    bekle(false);
    drop(k);
    assert!(rx.try_recv().is_err());
}
