//! Gerçek servis ve ajanla, bu bilgisayarın ekranında. Pencere açtığı için elle çalıştırılır:
//! `cargo build -p ajan && cargo test -p merkez --test gercek -- --ignored --nocapture`

use merkez::{Merkez, Olay};
use platform::gunluk;
use proto::*;
use servis::{Ayar, kayit};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

async fn bekle(ne: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(12) {
        if f() {
            gunluk!("tamam: {ne} ({:?})", t.elapsed());
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("olmadı: {ne}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "masaüstünde pencere açar"]
async fn uctan_uca() {
    // Ekranı kilitlemek yerine pencere açılsın.
    unsafe { std::env::set_var("SINIF_PERDE_PENCERE", "1") };
    let kok = std::env::temp_dir().join("sinif-gercek");
    let _ = std::fs::remove_dir_all(&kok);
    let m = Merkez::ac(&kok.join("ogretmen"), 0, 0).await.unwrap();
    m.kayit_penceresi(true);
    let o = kok.join("ogrenci");
    std::fs::create_dir_all(&o).unwrap();
    std::fs::write(kok.join("k.json"), m.kayit_dosyasi().unwrap()).unwrap();
    kayit::kayit_yerlestir(&o, &kok.join("k.json")).unwrap();
    let ajan = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/debug/ajan{}", std::env::consts::EXE_SUFFIX)).canonicalize().unwrap();
    let ajan = PathBuf::from(ajan.to_string_lossy().trim_start_matches(r"\\?\"));
    let (kapat, rx) = watch::channel(false);
    let ayar = Ayar { gelenler: o.join("gelen"), teslim: Some(o.join("teslim")), klasor: o.clone(), ajan };
    let hizmet = tokio::spawn(servis::calistir(ayar, rx));

    bekle("kayıt isteği", || !m.gorunum().bekleyenler.is_empty()).await;
    m.kaydi_onayla(&[m.gorunum().bekleyenler[0].kimlik.clone()]);
    bekle("bağlantı ve durum özeti", || m.gorunum().cihazlar.first().is_some_and(|c| c.bagli && c.ram > 0)).await;
    let c = m.gorunum().cihazlar[0].kimlik.clone();
    let hepsi = [c.clone()];

    m.izle(true, None, true);
    bekle("küçük resim", || m.izgara(&c).is_some()).await;
    std::fs::write(kok.join("izgara.jpg"), &*m.izgara(&c).unwrap()).unwrap();
    bekle("pencere başlığı", || m.gorunum().cihazlar[0].pencere.is_some()).await;

    m.kombinasyon_ayarla(vec![0x1D, 0x38, 0x25]).unwrap();
    m.kilitle(&hepsi, Some("Lütfen öğretmeninizi dinleyin.")).unwrap();
    bekle("kilit", || m.gorunum().cihazlar[0].kilitli).await;
    sleep(Duration::from_millis(2500)).await;
    std::fs::write(kok.join("kilit.jpg"), &*m.izgara(&c).unwrap()).unwrap();

    // Ajan öldürülürse kilit geri gelmeli. Yalnızca bizim başlattığımız süreç: servisin çocuğu.
    let mut olaylar = m.olaylar();
    let oldur = format!("Get-CimInstance Win32_Process -Filter \"ParentProcessId={} and Name='ajan.exe'\" | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force; $_.ProcessId }}", std::process::id());
    let c1 = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &oldur]).output().unwrap();
    gunluk!("öldürülen ajan: {}", String::from_utf8_lossy(&c1.stdout).trim());
    let t = Instant::now();
    timeout(Duration::from_secs(12), async {
        loop {
            if let Olay::Izgara { .. } = olaylar.recv().await.unwrap() {
                break;
            }
        }
    })
    .await
    .expect("ajan geri gelmedi");
    gunluk!("tamam: ajan yeniden başladı ({:?})", t.elapsed());
    assert!(m.gorunum().cihazlar[0].kilitli);
    m.kilitle(&hepsi, None).unwrap();
    bekle("kilit açma", || !m.gorunum().cihazlar[0].kilitli).await;

    m.izle(false, Some((c.clone(), Izleme::Odak)), false);
    let t = Instant::now();
    let (mut n, mut bayt, mut ilk) = (0, 0, None);
    let _ = timeout(Duration::from_secs(4), async {
        loop {
            if let Ok(Olay::Odak { kare, .. }) = olaylar.recv().await {
                ilk.get_or_insert_with(|| (t.elapsed(), kare.en, kare.boy, kare.veri.len(), kare.anahtar));
                n += 1;
                bayt += kare.veri.len();
            }
        }
    })
    .await;
    gunluk!("odak: ilk kare {ilk:?}, 4 sn'de {n} kare, {} kB", bayt / 1000);
    assert!(ilk.is_some_and(|i| i.4));

    let Yanit::Pencereler(p) = m.komut(&c, Komut::PencereListele).await.unwrap() else { panic!() };
    gunluk!("{} açık pencere", p.len());
    assert!(m.komut(&c, Komut::PencereKapat { kimlik: 1, zorla: true }).await.is_err());
    assert!(m.komut(&c, Komut::WebAc("file:///C:/Windows/System32/calc.exe".into())).await.is_err());

    m.izle(true, None, false);
    // Arayüz bunu tokio dışındaki bir iş parçacığından çağırır.
    let (m2, h2) = (m.clone(), hepsi.clone());
    std::thread::spawn(move || m2.yayin_baslat(&h2, YayinKipi::Pencere)).join().unwrap().unwrap();
    sleep(Duration::from_secs(5)).await;
    std::fs::write(kok.join("yayin.jpg"), &*m.izgara(&c).unwrap()).unwrap();
    m.yayin_durdur();

    m.kapat().await;
    kapat.send(true).unwrap();
    timeout(Duration::from_secs(8), hizmet).await.expect("servis kapanmadı").unwrap().unwrap();
    eprintln!("--- ajan.log\n{}", std::fs::read_to_string(o.join("ajan.log")).unwrap_or_default());
}
