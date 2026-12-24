//! Öğretmenin ekran yayınını çözüp perdede gösterir.

use crate::PerdeYuvasi;
use anyhow::{Context, Result};
use medya::cozucu;
use platform::gunluk;
use platform::{Goruntu, Icerik, yetkisiz};
use proto::suzgec::{Karar, Suzgec};
use proto::{AjandanMesaj, Kare, KareTuru};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub struct Yayin {
    kareler: SyncSender<Kare>,
    son: Arc<Mutex<Option<Goruntu>>>,
    acik: Arc<AtomicBool>,
}

impl Yayin {
    pub fn baslat(servise: mpsc::Sender<AjandanMesaj>, perde: PerdeYuvasi) -> Result<Self> {
        // Dolarsa kare düşer; `Suzgec` sıra boşluğunu görüp anahtar kare ister. Kablosuz takılıp
        // açılınca biriken kareler bir anda gelir, hepsi sığmalı.
        let (tx, rx) = sync_channel::<Kare>(64);
        let son = Arc::new(Mutex::new(None));
        let acik = Arc::new(AtomicBool::new(false));
        let (s, a) = (son.clone(), acik.clone());
        std::thread::Builder::new().name("yayin".into()).spawn(move || {
            let mut suzgec = Suzgec::default();
            let mut yardimci = None;
            let mut i420 = Vec::new();
            let (mut sirada, mut cizilmeyen) = (None, 0);
            while let Some(kare) = sirada.take().or_else(|| rx.recv().ok()) {
                let gorulen = match suzgec.bak(&kare) {
                    Karar::Bekle => continue,
                    Karar::AnahtarIste => None,
                    Karar::Goster => {
                        let b = coz(&mut yardimci, &kare, &mut i420).unwrap_or_else(|e| {
                            gunluk!("yayın çözülemedi: {e:#}");
                            yardimci = None;
                            None
                        });
                        if b.is_none() {
                            suzgec.bozuldu();
                        }
                        b
                    }
                };
                let Some(boyut) = gorulen else {
                    if servise.blocking_send(AjandanMesaj::YayinAnahtarIste).is_err() {
                        return;
                    }
                    continue;
                };
                // Geride kalan bilgisayar her kareyi çözer (yoksa sonrakiler bozulur) ama çizmeyi
                // atlayıp yetişir. Hiç yetişemiyorsa da görüntü donmasın.
                sirada = rx.try_recv().ok();
                if sirada.is_some() && cizilmeyen < 4 {
                    cizilmeyen += 1;
                    continue;
                }
                cizilmeyen = 0;
                let mut g = Goruntu { en: boyut.0, boy: boyut.1, bgra: Vec::new() };
                cozucu::bgra(&i420, boyut, &mut g.bgra);
                // Önce perde kilidi: `uygula` da aynı sırayla alır, eski görüntü yeniyi ezmez.
                let p = perde.lock().unwrap();
                // Yayın bu arada kapandıysa geç kalan kare kilit yazısını örtmesin.
                if !a.load(Ordering::Acquire) {
                    continue;
                }
                if let Some(p) = &*p {
                    p.goster(Icerik::Goruntu(g));
                } else {
                    *s.lock().unwrap() = Some(g);
                }
            }
        })?;
        Ok(Self { kareler: tx, son, acik })
    }

    pub fn ac(&self, acik: bool) {
        self.acik.store(acik, Ordering::Release);
    }

    pub fn kare(&self, k: Kare) {
        if let Err(TrySendError::Disconnected(_)) = self.kareler.try_send(k) {
            gunluk!("yayın iş parçacığı durdu");
        }
    }

    /// Perde açılmadan önce çözülmüş son görüntü.
    pub fn son_goruntu(&self) -> Option<Goruntu> {
        self.son.lock().unwrap().take()
    }

    pub fn unut(&self) {
        self.son.lock().unwrap().take();
    }
}

fn coz(yardimci: &mut Option<yetkisiz::Yetkisiz>, kare: &Kare, i420: &mut Vec<u8>) -> Result<Option<(u32, u32)>> {
    anyhow::ensure!(kare.tur == KareTuru::H264, "yayın H.264 olmalı");
    if yardimci.is_none() {
        *yardimci = Some(yetkisiz::baslat(&std::env::current_exe()?, &["cozucu"])?);
    }
    let y = yardimci.as_mut().unwrap();
    cozucu::coz(&mut y.girdi, &mut y.cikti, &kare.veri, i420).context("çözücü süreç")
}
