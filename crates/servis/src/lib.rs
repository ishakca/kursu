//! Öğrenci servisi: ağ bağlantısını kurar, ajanı ayakta tutar, dosya ve güç işlerini yapar.

pub mod ajan;
pub mod baglanti;
pub mod dosya;
pub mod guncelleme;
pub mod kablosuz;
pub mod kayit;
pub mod kisit;
pub mod odev;

use platform::gunluk;
use anyhow::Result;
use std::path::PathBuf;
use tokio::sync::{mpsc, watch};

#[derive(Clone)]
pub struct Ayar {
    /// Kimlik ve kayıt dosyaları. Kurulu sistemde yalnızca SYSTEM ve yöneticiler okuyabilir.
    pub klasor: PathBuf,
    /// Öğretmenden gelen dosyalar; öğrenciler okuyabilir.
    pub gelenler: PathBuf,
    /// Ödevlerin alınacağı klasör. Yoksa öğrencinin masaüstünde açılır.
    pub teslim: Option<PathBuf>,
    pub ajan: PathBuf,
}

impl Ayar {
    /// Kurulu sistemdeki yerler.
    pub fn kurulu() -> Result<Self> {
        let (klasor, gelenler) = platform::kurulum::klasorler();
        let ajan = std::env::current_exe()?.with_file_name(format!("ajan{}", std::env::consts::EXE_SUFFIX));
        Ok(Self { klasor, gelenler, teslim: None, ajan })
    }
}

/// `kapat` doğru olana dek çalışır.
pub async fn calistir(ayar: Ayar, mut kapat: watch::Receiver<bool>) -> Result<()> {
    std::fs::create_dir_all(&ayar.klasor)?;
    // Önceki çalışma kilitliyken ya da kısıtlıyken kesildiyse.
    if let Err(e) = platform::tarayici::geri_al() {
        gunluk!("site listeleri geri alınamadı: {e:#}");
    }
    if let Err(e) = platform::politika::geri_al() {
        gunluk!("politikalar geri alınamadı: {e:#}");
    }
    let (ajana_tx, ajana) = mpsc::channel(64);
    let (ajandan, ajandan_rx) = mpsc::channel(16);
    let ajan = tokio::spawn(ajan::yonet(ayar.ajan.clone(), ayar.klasor.clone(), ajana, ajandan, kapat.clone()));
    let kisit = kisit::Kisitlama::baslat(ajana_tx.clone());
    // Geliştirirken geliştiricinin bilgisayarına kurulmasın.
    if platform::oturum::sistem_mi() {
        tokio::spawn(guncelleme::surdur(ayar.klasor.clone()));
    }
    let sonuc = tokio::select! {
        r = baglanti::surdur(&ayar, &kisit, ajana_tx, ajandan_rx) => r,
        _ = kapat.wait_for(|k| *k) => Ok(()),
    };
    // İnternet ve USB geri açılmadan servis durmuş sayılmasın.
    tokio::task::spawn_blocking(move || drop(kisit)).await?;
    sonuc?;
    // Ajanın kilidi çözüp kapanmasını ve politikaların geri alınmasını bekle.
    let _ = ajan.await;
    Ok(())
}
