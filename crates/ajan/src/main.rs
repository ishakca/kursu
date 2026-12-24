//! Oturum ajanı: öğrencinin oturumunda çalışır, ağa çıkmaz, yalnızca servisle konuşur.
//! Servis kanalı kapanınca kilidi çözüp çıkar.
#![windows_subsystem = "windows"]

mod izleme;
mod yayin;

use anyhow::{Context, Result};
use izleme::Izleyici;
use platform::gunluk;
use platform::perde::{Perde, mesaj_goster};
use platform::{Icerik, PerdeKipi, girdi::Enjektor, oturum, pencere};
use proto::kilit::{KilitDurumu, Kombinasyon};
use proto::*;
use std::sync::{Arc, Mutex, mpsc as eszamanli};
use std::time::Duration;
use tokio::sync::mpsc;
use yayin::Yayin;

fn main() -> Result<()> {
    let arg = std::env::args().nth(1).context("ajan yalnızca servis tarafından başlatılır")?;
    if arg == "cozucu" {
        return medya::cozucu::calistir(std::io::stdin().lock(), std::io::stdout().lock());
    }
    if let Some(g) = std::env::args_os().nth(2) {
        platform::gunluk_ac(g.as_ref())?;
    }
    platform::surec_hazirla();
    platform::masaustu::varsayilana_don()?;
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?.block_on(calistir(&arg))
}

type PerdeYuvasi = Arc<Mutex<Option<Perde>>>;

struct Ajan {
    servise: mpsc::Sender<AjandanMesaj>,
    kilit: KilitDurumu,
    /// Öğretmene en son bildirilen kilit durumu.
    kilitli: bool,
    kombinasyon: Kombinasyon,
    /// Kilit masaüstünde basılı tuşlar (bkz. `TusGozcu`).
    tuslar: mpsc::UnboundedSender<Vec<u8>>,
    yayin_kipi: Option<YayinKipi>,
    perde: PerdeYuvasi,
    perde_kipi: Option<PerdeKipi>,
    /// Perdeye en son yansıtılan (kilit metni, yayın kipi).
    gosterilen: (Option<String>, Option<YayinKipi>),
    izleyici: Izleyici,
    yayin: Yayin,
    girdi: eszamanli::Sender<GirdiIsi>,
    denetim: bool,
    izleme: Izleme,
    baslik_gonder: bool,
}

async fn calistir(kanal: &str) -> Result<()> {
    let (mut oku, mut yaz) = tokio::io::split(platform::ipc::baglan(kanal).await?);
    // Kapasite küçük: servis yetişemezse yakalama iş parçacığı bekler, kareler birikmez.
    let (servise, mut cikan) = mpsc::channel(4);
    tokio::spawn(async move {
        while let Some(m) = cikan.recv().await {
            if tel::yaz(&mut yaz, &m).await.is_err() {
                break;
            }
        }
    });
    // `tel::oku` yarıda kesilemez; `select!` içinde değil ayrı görevde okunur.
    let (tx, mut gelen) = mpsc::channel(4);
    tokio::spawn(async move {
        while let Ok(Some(m)) = tel::oku::<AjanaMesaj>(&mut oku, AZAMI_KARE).await {
            if tx.send(m).await.is_err() {
                break;
            }
        }
    });

    let (tuslar, mut basilan) = mpsc::unbounded_channel();
    let perde = PerdeYuvasi::default();
    let mut a = Ajan {
        izleyici: Izleyici::baslat(servise.clone())?,
        yayin: Yayin::baslat(servise.clone(), perde.clone())?,
        girdi: girdi_baslat()?,
        servise,
        kilit: KilitDurumu::default(),
        kilitli: false,
        kombinasyon: Kombinasyon::default(),
        tuslar,
        denetim: false,
        yayin_kipi: None,
        perde,
        perde_kipi: None,
        gosterilen: (None, None),
        izleme: Izleme::Bosta,
        baslik_gonder: false,
    };
    let oturum = oturum::benim();
    let mut olcer = platform::bilgi::Olcer::default();
    let mut nobet = tokio::time::interval(Duration::from_millis(250));
    let mut ozet = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            m = gelen.recv() => match m {
                Some(m) => a.isle(m).await?,
                None => break,
            },
            Some(basili) = basilan.recv() => a.tus(&basili).await?,
            _ = nobet.tick() => {
                if a.perde_kipi != Some(PerdeKipi::TamEkran) {
                    let _ = platform::masaustu::varsayilana_don();
                }
            }
            _ = ozet.tick() => {
                let (cpu, ram) = olcer.oku();
                let d = Durum {
                    kullanici: oturum::kullanici(oturum),
                    pencere: a.baslik_gonder.then(pencere::aktif_baslik).flatten(),
                    cpu,
                    ram,
                    ekran_sorunu: a.izleyici.sorun(),
                };
                a.ogrenci(OgrenciMesaji::Durum(d)).await?;
            }
        }
        a.uygula().await?;
    }
    // Servis kapandı: perdeyi kapat (masaüstüne döner), öğrencinin girişini aç.
    a.perde.lock().unwrap().take();
    let _ = a.girdi.send(GirdiIsi::Denetim(false));
    std::thread::sleep(Duration::from_millis(100));
    Ok(())
}

impl Ajan {
    async fn ogrenci(&self, m: OgrenciMesaji) -> Result<()> {
        self.servise.send(AjandanMesaj::Ogrenci(m)).await.context("servis kanalı kapandı")
    }

    fn izleme_degis(&mut self, i: Izleme) {
        self.izleme = i;
        self.izleyici.kip(i);
    }

    fn denetim_degis(&mut self, acik: bool) {
        if self.denetim != acik {
            self.denetim = acik;
            let _ = self.girdi.send(GirdiIsi::Denetim(acik));
            self.izleyici.denetim(acik);
        }
    }

    async fn tus(&mut self, basili: &[u8]) -> Result<()> {
        if let Some(no) = self.kilit.kilit.as_ref().map(|k| k.no)
            && self.kombinasyon.dene(&self.kilit.tuslar, basili, platform::an())
        {
            gunluk!("kilit tuş kombinasyonuyla açıldı");
            self.kilit.ac(no);
            self.ogrenci(OgrenciMesaji::KilitAcildi(no)).await?;
        }
        Ok(())
    }

    async fn isle(&mut self, m: AjanaMesaj) -> Result<()> {
        match m {
            AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(i)) => {
                self.kilit.iste(i.kilit, i.tuslar);
                self.denetim_degis(i.denetim);
                self.yayin_kipi = i.yayin;
                self.yayin.ac(i.yayin.is_some());
                self.baslik_gonder = i.baslik_gonder;
                if i.izleme != self.izleme {
                    self.izleme_degis(i.izleme);
                }
                // Yeniden bağlanan öğretmen kilidin durumunu bilmez; `uygula` yalnızca değişikliği bildirir.
                self.ogrenci(OgrenciMesaji::Kilitli(self.kilitli)).await?;
            }
            AjanaMesaj::Ogretmen(OgretmenMesaji::AnahtarKare) => self.izleyici.anahtar_iste(),
            AjanaMesaj::Ogretmen(OgretmenMesaji::Girdi(g)) => {
                if self.denetim {
                    let _ = self.girdi.send(GirdiIsi::Uygula(g));
                }
            }
            AjanaMesaj::Ogretmen(OgretmenMesaji::Komut { id, komut }) => {
                let sonuc = match komut {
                    Komut::Mesaj(m) => {
                        mesaj_goster(m);
                        Ok(Yanit::Tamam)
                    }
                    Komut::PencereListele => tokio::task::block_in_place(pencere::listele).map(Yanit::Pencereler),
                    Komut::PencereKapat { kimlik, zorla } => tokio::task::block_in_place(|| pencere::kapat(kimlik, zorla)).map(|_| Yanit::Tamam),
                    Komut::WebAc(_) | Komut::UygulamaAc { .. } | Komut::Guc(_) => Err(anyhow::anyhow!("bu komut servise aittir")),
                };
                self.ogrenci(OgrenciMesaji::Sonuc { id, sonuc: sonuc.map_err(|e| format!("{e:#}")) }).await?;
            }
            AjanaMesaj::Yavasla => self.izleyici.yavasla(),
            AjanaMesaj::TarayiciKapat => {
                if let Err(e) = tokio::task::block_in_place(pencere::tarayicilari_kapat) {
                    gunluk!("tarayıcılar kapatılamadı: {e:#}");
                }
            }
            AjanaMesaj::Koptu => {
                self.yayin_kipi = None;
                self.yayin.ac(false);
                self.denetim_degis(false);
                self.izleme_degis(Izleme::Bosta);
            }
            AjanaMesaj::Yayin(k) => {
                if self.yayin_kipi.is_some() {
                    self.yayin.kare(k);
                }
            }
        }
        Ok(())
    }

    /// Perdeyi istenen duruma getirir.
    async fn uygula(&mut self) -> Result<()> {
        let kilit_metni = self.kilit.kilit.as_ref().map(|k| k.metin.clone());
        let mut kilitli = kilit_metni.is_some();
        // Kilitliyken yayın da tam ekran perdede gösterilir; pencere kipi kilidi açmamalı.
        let istenen = match (&kilit_metni, self.yayin_kipi) {
            (Some(_), _) | (None, Some(YayinKipi::TamEkran)) => Some(PerdeKipi::TamEkran),
            (None, Some(YayinKipi::Pencere)) => Some(PerdeKipi::Pencere),
            (None, None) => None,
        };
        let hedef = (kilit_metni.clone(), self.yayin_kipi);
        if hedef != self.gosterilen {
            let tam_ekrandi = self.perde_kipi == Some(PerdeKipi::TamEkran);
            let icerik = match (&kilit_metni, self.yayin_kipi) {
                (_, Some(_)) => self.yayin.son_goruntu().map_or_else(
                    || Icerik::Metin { baslik: "Öğretmen ekranını paylaşıyor".into(), metin: "Görüntü bekleniyor…".into() },
                    Icerik::Goruntu,
                ),
                (Some(m), None) => Icerik::Metin { baslik: "Ekran kilitlendi".into(), metin: m.clone() },
                (None, None) => Icerik::Metin { baslik: String::new(), metin: String::new() },
            };
            self.gosterilen = hedef;
            if let Err(e) = tokio::task::block_in_place(|| self.perde_ayarla(istenen, icerik)) {
                // Olağan neden: o sırada giriş ekranı veya UAC açık. 250 ms sonra yeniden denenir.
                gunluk!("perde açılamadı: {e:#}");
                self.gosterilen = (None, None);
                kilitli = false;
            }
            let tam_ekran = self.perde_kipi == Some(PerdeKipi::TamEkran);
            if tam_ekran != tam_ekrandi {
                self.servise.send(AjandanMesaj::TamEkran(tam_ekran)).await?;
            }
        }
        if self.yayin_kipi.is_none() {
            self.yayin.unut();
        }
        if kilitli != self.kilitli {
            self.kilitli = kilitli;
            gunluk!("kilit: {}", if kilitli { "kapandı" } else { "açıldı" });
            self.ogrenci(OgrenciMesaji::Kilitli(kilitli)).await?;
        }
        Ok(())
    }

    fn perde_ayarla(&mut self, istenen: Option<PerdeKipi>, icerik: Icerik) -> Result<()> {
        let mut p = self.perde.lock().unwrap();
        if istenen == self.perde_kipi {
            if let Some(p) = &*p {
                p.goster(icerik);
            }
            return Ok(());
        }
        p.take();
        self.perde_kipi = None;
        if let Some(k) = istenen {
            // Geliştirmede kullanıcının ekranını kilitlememek için; kurulu sistemde yok sayılır.
            let kip = if !oturum::sistem_mi() && std::env::var_os("SINIF_PERDE_PENCERE").is_some() { PerdeKipi::Pencere } else { k };
            let tuslar = self.tuslar.clone();
            *p = Some(Perde::ac(kip, icerik, Arc::new(move |t| drop(tuslar.send(t))))?);
            self.perde_kipi = istenen;
        }
        Ok(())
    }
}

enum GirdiIsi {
    Uygula(Girdi),
    /// Açıkken öğrencinin faresi ve klavyesi kapalıdır.
    Denetim(bool),
}

fn girdi_baslat() -> Result<eszamanli::Sender<GirdiIsi>> {
    let (tx, rx) = eszamanli::channel();
    std::thread::Builder::new().name("girdi".into()).spawn(move || {
        let (mut e, mut denetim, mut son, mut sorunlu) = (Enjektor::default(), false, Duration::ZERO, false);
        loop {
            let r = match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(GirdiIsi::Uygula(g)) => e.uygula(g),
                Ok(GirdiIsi::Denetim(d)) => {
                    denetim = d;
                    if !d {
                        e.engeli_kaldir();
                    }
                    Ok(())
                }
                Err(eszamanli::RecvTimeoutError::Timeout) => Ok(()),
                // İş parçacığı bitince Windows girişi açar.
                Err(eszamanli::RecvTimeoutError::Disconnected) => return,
            };
            if let Err(h) = r {
                gunluk!("girdi uygulanamadı: {h:#}");
            }
            // Her fare hareketinde değil.
            if denetim && platform::an() - son >= Duration::from_millis(250) {
                son = platform::an();
                let r = e.engelle();
                if let Err(h) = &r
                    && !sorunlu
                {
                    gunluk!("öğrencinin girişi kapatılamadı: {h:#}");
                }
                sorunlu = r.is_err();
            }
        }
    })?;
    Ok(tx)
}
