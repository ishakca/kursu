//! Öğretmene bağlanma, yeniden deneme ve mesaj yönlendirme.

use crate::kablosuz::Nobet;
use crate::kayit::{self, Sonuc};
use crate::kisit::Kisitlama;
use crate::{Ayar, dosya, guncelleme, odev};
use ag::kare::{self, Gonderim, KareGonderici, YOLDA_DENETIM};
use ag::kimlik::{KayitDosyasi, Kimlik, rastgele};
use ag::tasima::{KOD_KAPANDI, KOD_KAYITSIZ, KOD_YENILENDI, baglan, istemci_ayari, istemci_ucu, oncelik};
use anyhow::{Context, Result};
use platform::gunluk;
use platform::{bilgi, guvenli_yaz, oturum};
use proto::*;
use quinn::{Connection, ConnectionError};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::time::{interval, sleep};

const SON_ADRES: &str = "son_adres.txt";

pub async fn surdur(ayar: &Ayar, kisit: &Kisitlama, ajana: mpsc::Sender<AjanaMesaj>, mut ajandan: mpsc::Receiver<AjandanMesaj>) -> Result<()> {
    let uc = istemci_ucu()?;
    let nobet = Nobet::baslat(&ayar.klasor);
    let mut bekleme = 1.0f64;
    loop {
        match tur(ayar, &uc, &nobet, kisit, &ajana, &mut ajandan).await {
            Ok(()) => bekleme = 1.0,
            Err(e) => {
                gunluk!("bağlantı: {e:#}");
                bekleme = (bekleme * 1.6).min(15.0);
            }
        }
        // Rastgele pay: öğretmen konsolu açılınca 30 bilgisayar aynı anda yüklenmesin.
        let pay = rastgele::<1>()[0] as f64 / 255.0;
        let bitis = tokio::time::Instant::now() + Duration::from_secs_f64(bekleme * (0.5 + pay));
        // Bağlı değilken ajanın durum mesajları kanalı doldurup onu kilitlemesin.
        tokio::select! {
            _ = async { while tokio::time::timeout_at(bitis, ajandan.recv()).await.is_ok_and(|m| m.is_some()) {} } => {}
            _ = nobet.uyan.notified() => bekleme = 1.0,
        }
    }
}

/// Bir bağlantı ömrü: adres bul, gerekirse kaydol, bağlan, kopana dek çalış.
async fn tur(ayar: &Ayar, uc: &quinn::Endpoint, nobet: &Nobet, kisit: &Kisitlama, ajana: &mpsc::Sender<AjanaMesaj>, ajandan: &mut mpsc::Receiver<AjandanMesaj>) -> Result<()> {
    let k = kayit::kayit_oku(&ayar.klasor)?;
    let is = async {
        let mut hata = anyhow::anyhow!("öğretmen bulunamadı");
        for adres in adresler(&ayar.klasor, &k).await {
            match dene(ayar, &k, uc, adres).await {
                Ok(b) => return Ok(b),
                Err(e) => hata = e.context(adres),
            }
        }
        Err(hata)
    };
    // Adres ararken de ajanın mesajları boşaltılmalı.
    let b = {
        tokio::pin!(is);
        loop {
            tokio::select! {
                r = &mut is => break r?,
                m = ajandan.recv() => { m.context("servis kapanıyor")?; }
            }
        }
    };
    tokio::task::block_in_place(|| nobet.baglandi(b.remote_address().ip()));
    let bas = tokio::time::Instant::now();
    let r = oturum_yurut(ayar, &b, kisit, ajana, ajandan).await;
    let neden = b.close_reason();
    b.close(0u32.into(), b"");
    let bitti = matches!(&neden, Some(ConnectionError::ApplicationClosed(c)) if c.error_code == KOD_KAPANDI || c.error_code == KOD_KAYITSIZ);
    tokio::task::block_in_place(|| nobet.koptu(bitti));
    kisit.koptu(bitti);
    if let Some(ConnectionError::ApplicationClosed(c)) = &neden {
        if bitti {
            // Öğretmen konsolu bilerek kapattı ya da bu bilgisayarı sildi: kilidi açacak kimse kalmaz.
            guncelleme::istendi(&Istenen::default());
            ajana.send(AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(Istenen::default()))).await?;
        }
        if c.error_code == KOD_KAYITSIZ {
            kayit::kimlik_sil(&ayar.klasor);
        }
    }
    ajana.send(AjanaMesaj::Koptu).await?;
    if let Some(ConnectionError::ApplicationClosed(c)) = &neden
        && c.error_code == KOD_YENILENDI
    {
        anyhow::bail!("aynı kimlikle başka bir bilgisayar bağlandı (disk kopyalanmış olabilir)");
    }
    // Uzun süren bağlantıdan sonra hemen, kısa sürende artan aralıkla yeniden dene.
    if bas.elapsed() > Duration::from_secs(30) { Ok(()) } else { r.and(Err(anyhow::anyhow!("bağlantı hemen kapandı: {neden:?}"))) }
}

async fn adresler(klasor: &Path, k: &KayitDosyasi) -> Vec<SocketAddr> {
    let mut a: Vec<SocketAddr> = Vec::new();
    if let Some(s) = std::fs::read_to_string(klasor.join(SON_ADRES)).ok().and_then(|s| s.trim().parse().ok()) {
        a.push(s);
    }
    let bulunan = ag::kesif::ara(&k.sinif, &bilgi::yayin_adresleri(), KESIF_PORT, Duration::from_millis(700)).await;
    a.extend(bulunan.unwrap_or_default());
    for s in &k.adresler {
        // Sabit adres bir ad da olabilir (ör. "ogretmen-pc").
        if let Ok(c) = tokio::net::lookup_host((s.as_str(), k.port)).await {
            a.extend(c.filter(|a| a.is_ipv4()));
        }
    }
    let mut gorulen = std::collections::HashSet::new();
    a.retain(|x| gorulen.insert(*x));
    a
}

async fn dene(ayar: &Ayar, k: &KayitDosyasi, uc: &quinn::Endpoint, adres: SocketAddr) -> Result<Connection> {
    let kimlik = match kayit::kimlik_oku(&ayar.klasor) {
        Some(i) => i,
        None => kaydol(ayar, k, uc, adres).await?,
    };
    let b = baglan(uc, istemci_ayari(&k.ca, Some(&kimlik))?, adres, &k.sinif).await?;
    let _ = guvenli_yaz(&ayar.klasor.join(SON_ADRES), adres.to_string().as_bytes());
    Ok(b)
}

async fn kaydol(ayar: &Ayar, k: &KayitDosyasi, uc: &quinn::Endpoint, adres: SocketAddr) -> Result<Kimlik> {
    loop {
        match kayit::iste(&ayar.klasor, k, uc, adres).await? {
            Sonuc::Tamam(i) => return Ok(i),
            Sonuc::Bekliyor => sleep(Duration::from_secs(3)).await,
            Sonuc::Reddedildi(n) => anyhow::bail!("kayıt reddedildi: {n}"),
        }
    }
}

async fn oturum_yurut(ayar: &Ayar, b: &Connection, kisit: &Kisitlama, ajana: &mpsc::Sender<AjanaMesaj>, ajandan: &mut mpsc::Receiver<AjandanMesaj>) -> Result<()> {
    let (mut yaz, mut oku) = b.open_bi().await?;
    yaz.set_priority(oncelik::KONTROL)?;
    tel::yaz(&mut yaz, &OgrenciMesaji::Merhaba(bilgi::kunye())).await?;

    // Görevler, bu işlev hangi yoldan çıkarsa çıksın `JoinSet` ile birlikte sonlanır.
    let mut gorevler = tokio::task::JoinSet::new();
    let (tx, mut gelen) = mpsc::channel::<OgretmenMesaji>(64);
    gorevler.spawn(async move {
        while let Ok(Some(m)) = tel::oku(&mut oku, AZAMI_MESAJ).await {
            if tx.send(m).await.is_err() {
                break;
            }
        }
    });
    {
        // Yayın kareleri: ajan yetişemezse kare atılır, `Suzgec` anahtar kare ister.
        let (b, ajana) = (b.clone(), ajana.clone());
        gorevler.spawn(async move {
            while let Ok(k) = kare::al(&b).await {
                if let Some(k) = k {
                    let _ = ajana.try_send(AjanaMesaj::Yayin(k));
                }
            }
        });
    }
    let (yanit_tx, mut yanit) = mpsc::channel::<OgrenciMesaji>(16);
    {
        let (b, klasor, teslim) = (b.clone(), ayar.gelenler.clone(), ayar.teslim.clone());
        gorevler.spawn(async move {
            let sinir = Arc::new(Semaphore::new(2));
            while let Ok((mut y, mut o)) = b.accept_bi().await {
                let sinir = sinir.clone();
                let (klasor, teslim) = (klasor.clone(), teslim.clone());
                tokio::spawn(async move {
                    match tel::oku(&mut o, AZAMI_MESAJ).await {
                        Ok(Some(Akis::Dosya(b))) => {
                            let Ok(_izin) = sinir.acquire().await else { return };
                            match dosya::al(b, &mut y, &mut o, &klasor).await {
                                Ok(yol) => gunluk!("dosya alındı: {}", yol.display()),
                                Err(e) => gunluk!("dosya alınamadı: {e:#}"),
                            }
                        }
                        Ok(Some(Akis::OdevTopla)) => match odev::gonder(&mut y, teslim.as_deref()).await {
                            Ok(n) => gunluk!("ödev toplandı: {n} dosya"),
                            Err(e) => gunluk!("ödev toplanamadı: {e:#}"),
                        },
                        Ok(None) => {}
                        Err(e) => gunluk!("veri akışı: {e}"),
                    }
                });
            }
        });
    }

    let mut gonderici = KareGonderici::yeni(b.clone(), YOLDA_DENETIM);
    let mut kucuk: Option<Kare> = None;
    let mut nobet = interval(Duration::from_millis(100));
    let mut olcer = bilgi::Olcer::default();
    let mut son_ozet = tokio::time::Instant::now();
    let mut ogrenci = None;
    let mut kisit_hatasi = kisit.hata.clone();
    // Sorun önceki bağlantıdan kalmış olabilir.
    kisit_hatasi.mark_changed();
    loop {
        tokio::select! {
            m = gelen.recv() => {
                let m = m.context("öğretmen bağlantıyı kapattı")?;
                match m {
                    OgretmenMesaji::Komut { id, komut: komut @ (Komut::WebAc(_) | Komut::UygulamaAc { .. } | Komut::Guc(_)) } => {
                        let tx = yanit_tx.clone();
                        tokio::task::spawn_blocking(move || {
                            let sonuc = servis_komutu(komut).map(|_| Yanit::Tamam).map_err(|e| format!("{e:#}"));
                            let _ = tx.blocking_send(OgrenciMesaji::Sonuc { id, sonuc });
                        });
                    }
                    OgretmenMesaji::Istenen(mut i) => {
                        guncelleme::istendi(&i);
                        match std::mem::take(&mut i.kisit).dogrula() {
                            Ok(k) => kisit.iste(k),
                            Err(e) => gunluk!("kısıtlama geçersiz: {e}"),
                        }
                        ajana.send(AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(i))).await?;
                    }
                    m => ajana.send(AjanaMesaj::Ogretmen(m)).await?,
                }
            }
            m = ajandan.recv() => match m.context("servis kapanıyor")? {
                AjandanMesaj::Ogrenci(m) => {
                    if let OgrenciMesaji::Durum(d) = &m {
                        son_ozet = tokio::time::Instant::now();
                        if d.kullanici != ogrenci {
                            ogrenci = d.kullanici.clone();
                            if ogrenci.is_some() {
                                odev::hazirla(ayar.teslim.clone());
                            }
                        }
                    }
                    tel::yaz(&mut yaz, &m).await?;
                }
                AjandanMesaj::Kare(k) if k.tur == KareTuru::Jpeg => kucuk = Some(k),
                AjandanMesaj::Kare(k) => {
                    let paket = Arc::new(tel::kodla(&k)?);
                    if gonderici.gonder(k.tur, k.anahtar, paket).await? == Gonderim::Atildi(true) {
                        ajana.send(AjanaMesaj::Yavasla).await?;
                    }
                }
                AjandanMesaj::YayinAnahtarIste => tel::yaz(&mut yaz, &OgrenciMesaji::YayinAnahtarIste).await?,
                AjandanMesaj::TamEkran(_) => {}
            },
            Ok(()) = kisit_hatasi.changed() => {
                let h = kisit_hatasi.borrow_and_update().clone();
                tel::yaz(&mut yaz, &OgrenciMesaji::KisitHatasi(h)).await?;
            }
            Some(m) = yanit.recv() => tel::yaz(&mut yaz, &m).await?,
            _ = nobet.tick() => {
                // Ajan çalışmıyorsa (oturum yok) özeti servis gönderir.
                if son_ozet.elapsed() > Duration::from_secs(6) {
                    son_ozet = tokio::time::Instant::now();
                    let (cpu, ram) = olcer.oku();
                    let d = Durum { cpu, ram, ekran_sorunu: Some("Açık oturum yok".into()), ..Default::default() };
                    tel::yaz(&mut yaz, &OgrenciMesaji::Durum(d)).await?;
                }
            }
        }
        // JPEG'de son kare kazanır: önceki gitmeden yenisi yollanmaz, ama son görüntü kaybolmaz.
        if gonderici.yolda() == 0 && let Some(k) = kucuk.take() {
            gonderici.gonder(k.tur, true, Arc::new(tel::kodla(&k)?)).await?;
        }
    }
}

fn servis_komutu(k: Komut) -> Result<()> {
    let o = oturum::aktif().context("açık oturum yok");
    match k {
        Komut::WebAc(a) => oturum::web_ac(o?, &a),
        Komut::UygulamaAc { yol, argumanlar } => oturum::uygulama_ac(o?, &yol, &argumanlar),
        Komut::Guc(g) => oturum::guc(o.unwrap_or(0), g),
        Komut::Mesaj(_) | Komut::PencereListele | Komut::PencereKapat { .. } => unreachable!("ajana gider"),
    }
}
