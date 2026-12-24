//! Öğrenci programını kendiliğinden günceller. Kurulum servisi birkaç saniye durdurur; bu yüzden
//! öğretmenin süren bir işi varken beklenir.
// shortcut: dosya dağıtma ve ödev toplama beklenmez, o ana denk gelirse öğretmen hata görüp yineler.
// Sık olursa süren akışlar da sayılmalı.

use anyhow::{Context, Result};
use platform::{guncelleme, gunluk, guvenli_yaz};
use proto::{Istenen, Izleme, kisit::Kisit};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::time::sleep;

const ARALIK: Duration = Duration::from_secs(4 * 3600);
const HATA_ARALIGI: Duration = Duration::from_secs(1800);
const GUN: Duration = Duration::from_secs(24 * 3600);

/// Öğretmenin süren işi var mı? Kilit burada değildir: bağlantı yokken de sürer, diskten okunur.
static MESGUL: AtomicBool = AtomicBool::new(false);

pub fn istendi(i: &Istenen) {
    MESGUL.store(mesgul_mu(i), Ordering::Relaxed);
}

fn mesgul_mu(i: &Istenen) -> bool {
    i.denetim || i.yayin.is_some() || matches!(i.izleme, Izleme::Odak | Izleme::OdakJpeg) || i.kisit != Kisit::default()
}

pub async fn surdur(klasor: std::path::PathBuf) {
    // Rastgele pay: bütün sınıf aynı anda indirip aynı anda kopmasın.
    sleep(Duration::from_secs(60 + ag::kimlik::rastgele::<1>()[0] as u64)).await;
    loop {
        let ara = match tur(&klasor).await {
            Ok(()) => ARALIK,
            Err(e) => {
                gunluk!("güncelleme: {e:#}");
                HATA_ARALIGI
            }
        };
        sleep(ara).await;
    }
}

async fn tur(klasor: &Path) -> Result<()> {
    let Some(surum) = guncelleme::yeni_surum().await? else { return Ok(()) };
    let denenen = klasor.join("guncelleme.txt");
    if denendi(&denenen, &surum) {
        return Ok(());
    }
    let exe = klasor.join("Kursu-Ogrenci.exe");
    guncelleme::indir(&surum, &exe).await?;
    while MESGUL.load(Ordering::Relaxed) || crate::ajan::kilitli(klasor) {
        sleep(Duration::from_secs(30)).await;
    }
    guvenli_yaz(&denenen, surum.as_bytes())?;
    gunluk!("sürüm {surum} kuruluyor");
    // Kurulum bu servisi durdurur, kendisi sürer. Geçici dosyaları da öğrencilere kapalı klasörde açılır.
    Command::new(&exe).arg("/S").env("TEMP", klasor).env("TMP", klasor).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("kurulum başlatılamadı")?;
    Ok(())
}

/// Kurulamayan sürüm günde bir denenir; yoksa servis durmadan yeniden kurulurdu.
fn denendi(yol: &Path, surum: &str) -> bool {
    let yeni = || std::fs::metadata(yol).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |g| g < GUN));
    std::fs::read_to_string(yol).is_ok_and(|s| s == surum) && yeni()
}

#[test]
fn ne_zaman_guncellenir() {
    assert!(!mesgul_mu(&Istenen { izleme: Izleme::Izgara, tuslar: vec![1], baslik_gonder: true, ..Default::default() }));
    assert!(mesgul_mu(&Istenen { izleme: Izleme::Odak, ..Default::default() }));
    assert!(mesgul_mu(&Istenen { yayin: Some(proto::YayinKipi::Pencere), ..Default::default() }));
    assert!(mesgul_mu(&Istenen { kisit: Kisit { usb: true, ..Default::default() }, ..Default::default() }));

    let yol = std::env::temp_dir().join(format!("sinif-denenen-{}", std::process::id()));
    assert!(!denendi(&yol, "1.0.0"));
    std::fs::write(&yol, "1.0.0").unwrap();
    assert!(denendi(&yol, "1.0.0") && !denendi(&yol, "1.0.1"));
    std::fs::File::options().write(true).open(&yol).unwrap().set_modified(std::time::SystemTime::now() - GUN * 2).unwrap();
    assert!(!denendi(&yol, "1.0.0"), "ertesi gün yeniden denenmeli");
    std::fs::remove_file(&yol).unwrap();
}
