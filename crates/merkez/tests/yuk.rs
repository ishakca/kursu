//! 30 öğrencilik sınıf, gerçek QUIC ile. Öğretmen ekranı yakalandığı için açık bir masaüstü ister:
//! `cargo test -p merkez --test yuk --release -- --ignored --nocapture`

use ag::kare::KareGonderici;
use ag::tasima::{baglan, istemci_ayari, istemci_ucu};
use merkez::{Merkez, Olay};
use proto::*;
use servis::kayit::{self, Sonuc};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};

const N: usize = 30;

#[derive(Default)]
struct Sayac {
    kilitli: AtomicUsize,
    yayin: AtomicUsize,
    yayin_bayt: AtomicU64,
    /// Üretilen son karenin numarası.
    son_sira: AtomicUsize,
    kare_yolla: AtomicBool,
}

async fn bekle(ne: &str, sure: u64, mut f: impl FnMut() -> bool) -> Duration {
    let bas = Instant::now();
    while !f() {
        assert!(bas.elapsed() < Duration::from_secs(sure), "olmadı: {ne}");
        sleep(Duration::from_millis(2)).await;
    }
    println!("{ne}: {} ms", bas.elapsed().as_millis());
    bas.elapsed()
}

/// `kotu`: hiç kare akışı kabul etmeyen ve gelen dosyayı okumayan öğrenci.
async fn ogrenci(klasor: std::path::PathBuf, adres: SocketAddr, no: usize, kotu: bool, s: Arc<Sayac>) {
    let k = kayit::kayit_oku(&klasor).unwrap();
    let uc = istemci_ucu().unwrap();
    let kimlik = loop {
        match kayit::iste(&klasor, &k, &uc, adres).await.unwrap() {
            Sonuc::Tamam(i) => break i,
            Sonuc::Bekliyor => sleep(Duration::from_millis(300)).await,
            Sonuc::Reddedildi(n) => panic!("{n}"),
        }
    };
    let mut ayar = istemci_ayari(&k.ca, Some(&kimlik)).unwrap();
    if kotu {
        let mut t = quinn::TransportConfig::default();
        t.max_concurrent_uni_streams(0u32.into()).keep_alive_interval(Some(Duration::from_secs(3)));
        ayar.transport_config(Arc::new(t));
    }
    let b = baglan(&uc, ayar, adres, &k.sinif).await.unwrap();
    let (mut yaz, mut oku) = b.open_bi().await.unwrap();
    let kunye = Kunye { surum: SURUM, ad: format!("PC{no}"), isletim: "Test".into(), mac: vec![] };
    tel::yaz(&mut yaz, &OgrenciMesaji::Merhaba(kunye)).await.unwrap();

    let (b2, s2) = (b.clone(), s.clone());
    tokio::spawn(async move {
        while let Ok(k) = ag::kare::al(&b2).await {
            if let Some(k) = k {
                s2.yayin.fetch_add(1, Relaxed);
                s2.son_sira.fetch_max(k.sira as usize, Relaxed);
                s2.yayin_bayt.fetch_add(k.veri.len() as u64, Relaxed);
            }
        }
    });
    let b2 = b.clone();
    tokio::spawn(async move {
        while let Ok((mut y, mut o)) = b2.accept_bi().await {
            if kotu {
                // Akışı açık tutar ama okumaz.
                std::mem::forget((y, o));
                continue;
            }
            if let Ok(Some(Akis::Dosya(b))) = tel::oku(&mut o, AZAMI_MESAJ).await {
                let _ = servis::dosya::al(b, &mut y, &mut o, &klasor.join("gelen")).await;
            }
        }
    });
    let (b2, s2) = (b.clone(), s.clone());
    tokio::spawn(async move {
        let mut g = KareGonderici::yeni(b2, ag::kare::YOLDA_DENETIM);
        for sira in 0u32.. {
            sleep(Duration::from_millis(500)).await;
            if s2.kare_yolla.load(Relaxed) {
                let k = Kare { tur: KareTuru::Jpeg, anahtar: true, sira, en: 320, boy: 180, veri: [&[0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 180, 1, 64][..], &[7; 12_000]].concat() };
                if g.gonder(k.tur, true, Arc::new(tel::kodla(&k).unwrap())).await.is_err() {
                    return;
                }
            }
        }
    });
    let mut kilitli = false;
    while let Ok(Some(m)) = tel::oku::<OgretmenMesaji>(&mut oku, AZAMI_MESAJ).await {
        if let OgretmenMesaji::Istenen(i) = m
            && i.kilit.is_some() != kilitli
        {
            kilitli = !kilitli;
            if kilitli { s.kilitli.fetch_add(1, Relaxed) } else { s.kilitli.fetch_sub(1, Relaxed) };
            tel::yaz(&mut yaz, &OgrenciMesaji::Kilitli(kilitli)).await.unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "ekran yakalar ve yaklaşık 25 saniye sürer"]
async fn otuz_ogrenci() {
    let k = std::env::temp_dir().join(format!("sinif-yuk-{}", ag::kimlik::hex(&ag::kimlik::rastgele::<6>())));
    let m = Merkez::ac(&k.join("ogretmen"), 0, 0).await.unwrap();
    m.kayit_penceresi(true);
    let adres = SocketAddr::from(([127, 0, 0, 1], m.adres().unwrap().port()));
    let s = Arc::new(Sayac::default());
    for no in 0..N {
        let klasor = k.join(format!("o{no}"));
        std::fs::create_dir_all(&klasor).unwrap();
        let d = klasor.join("indirilen.json");
        std::fs::write(&d, m.kayit_dosyasi().unwrap()).unwrap();
        kayit::kayit_yerlestir(&klasor, &d).unwrap();
        tokio::spawn(ogrenci(klasor, adres, no, no == 0, s.clone()));
    }
    bekle("30 kayıt isteği", 20, || m.gorunum().bekleyenler.len() == N).await;
    let hepsi: Vec<_> = m.gorunum().bekleyenler.into_iter().map(|b| b.kimlik).collect();
    m.kaydi_onayla(&hepsi);
    bekle("30 bağlantı", 20, || m.gorunum().cihazlar.iter().filter(|c| c.bagli).count() == N).await;
    let hepsi: Vec<_> = m.gorunum().cihazlar.into_iter().map(|c| c.kimlik).collect();

    m.kombinasyon_ayarla(vec![0x1D, 0x38, 0x25]).unwrap();
    m.kilitle(&hepsi, Some("x")).unwrap();
    let t = bekle("30 kilit", 5, || s.kilitli.load(Relaxed) == N).await;
    assert!(t < Duration::from_millis(500));
    m.kilitle(&hepsi, None).unwrap();
    bekle("30 kilit açma", 5, || s.kilitli.load(Relaxed) == 0).await;

    s.kare_yolla.store(true, Relaxed);
    m.izle(true, None, false);
    bekle("30 küçük resim", 5, || hepsi.iter().all(|c| m.izgara(c).is_some())).await;

    // Yayın: akış kabul etmeyen öğrenci ötekileri durdurmamalı.
    m.yayin_baslat(&hepsi, YayinKipi::TamEkran).unwrap();
    bekle("yayının ilk karesi", 5, || s.yayin.load(Relaxed) >= N - 1).await;
    // Ekran durağansa kare gitmez; anahtar kare isteği her durumda yeni kare üretir.
    let (once, ilk) = (s.yayin.load(Relaxed), s.son_sira.load(Relaxed));
    for _ in 0..3 {
        m.yayin_baslat(&hepsi, YayinKipi::TamEkran).unwrap();
        sleep(Duration::from_millis(2100)).await;
    }
    let yeni = s.yayin.load(Relaxed) - once;
    // Üretilen sayı ekrandaki harekete bağlıdır; ölçü, kaçının ulaştığıdır.
    let uretilen = s.son_sira.load(Relaxed) - ilk;
    let ulasan = yeni * 100 / (uretilen * (N - 1)).max(1);
    println!("yayın: 6 sn'de {uretilen} kare üretildi, %{ulasan} ulaştı, toplam {} kB", s.yayin_bayt.load(Relaxed) / 1000);
    assert!(uretilen >= 2 && ulasan >= 90, "yayın aksıyor");

    // Dosya inerken (yayın ve ızgara da sürerken) kilit gecikmemeli.
    let dosya = k.join("proje.zip");
    std::fs::write(&dosya, vec![42; 40_000_000]).unwrap();
    let mut olaylar = m.olaylar();
    let bas = Instant::now();
    m.dosya_gonder(&hepsi, dosya).await.unwrap();
    sleep(Duration::from_millis(300)).await;
    m.kilitle(&hepsi, Some("x")).unwrap();
    let t = bekle("dosya inerken 30 kilit", 10, || s.kilitli.load(Relaxed) == N).await;
    assert!(t < Duration::from_millis(500));
    let mut biten = 0;
    timeout(Duration::from_secs(60), async {
        while biten < N - 1 {
            match olaylar.recv().await {
                Ok(Olay::Dosya { yuzde: 100, .. }) => biten += 1,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("{e}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("yalnızca {biten} dosya bitti"));
    println!("29 × 40 MB dosya: {} ms", bas.elapsed().as_millis());
    assert!(m.gorunum().cihazlar.iter().all(|c| c.bagli), "kopan var");
    m.kapat().await;
    std::fs::remove_dir_all(&k).unwrap();
}
