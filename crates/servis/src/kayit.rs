//! Cihaz kaydı ve kimlik dosyaları.

use platform::guvenli_yaz;
use ag::kimlik::{KayitDosyasi, Kimlik, cihaz_anahtari, esleme_kodu, esleme_taahhudu, hex_coz, onay_kodu, rastgele};
use ag::tasima::{baglan, esleme_ayari, istemci_ayari, istemci_ucu};
use anyhow::{Context, Result, bail, ensure};
use proto::{AZAMI_MESAJ, EslemeAc, EslemeBasla, EslemeTeklifi, KESIF_PORT, KayitIstegi, KayitYaniti, tel};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

const KAYIT: &str = "kayit.json";
const KIMLIK: &str = "kimlik.json";
const BEKLEYEN: &str = "bekleyen.json";

#[derive(Serialize, Deserialize)]
struct Bekleyen {
    anahtar: String,
    csr: String,
}

pub fn kayit_oku(klasor: &Path) -> Result<KayitDosyasi> {
    let v = std::fs::read(klasor.join(KAYIT)).context("kayıt dosyası yok")?;
    serde_json::from_slice(&v).context("kayıt dosyası bozuk")
}

/// Kurulumda seçilen dosyayı denetleyip yerine koyar. Sınıf değiştiyse eski kimlik silinir.
/// Kurulum, çalışan servise dokunmadan önce de çağırır.
pub fn kayit_denetle(kaynak: &Path) -> Result<(Vec<u8>, KayitDosyasi)> {
    let v = std::fs::read(kaynak).with_context(|| format!("okunamadı: {}", kaynak.display()))?;
    let yeni = dosya_coz(&v)?;
    Ok((v, yeni))
}

fn dosya_coz(v: &[u8]) -> Result<KayitDosyasi> {
    let k: KayitDosyasi = serde_json::from_slice(v).context("bu bir sınıf kayıt dosyası değil")?;
    istemci_ayari(&k.ca, None).context("kayıt dosyasındaki sertifika geçersiz")?;
    Ok(k)
}

pub fn kayit_yerlestir(klasor: &Path, kaynak: &Path) -> Result<()> {
    let (v, yeni) = kayit_denetle(kaynak)?;
    std::fs::create_dir_all(klasor)?;
    if kayit_oku(klasor).is_ok_and(|e| e.ca != yeni.ca) {
        kimlik_sil(klasor);
        // Eski sınıfın kilidini yeni öğretmen açamazdı.
        let _ = std::fs::remove_file(klasor.join(crate::ajan::KILIT));
    }
    guvenli_yaz(&klasor.join(KAYIT), &v)
}

pub fn kimlik_oku(klasor: &Path) -> Option<Kimlik> {
    serde_json::from_slice(&std::fs::read(klasor.join(KIMLIK)).ok()?).ok()
}

/// Öğretmen cihazı listeden sildiğinde. Anahtar korunur, böylece onay kodu değişmez.
pub fn kimlik_sil(klasor: &Path) {
    let _ = std::fs::remove_file(klasor.join(KIMLIK));
}

fn bekleyen(klasor: &Path) -> Result<Bekleyen> {
    let yol = klasor.join(BEKLEYEN);
    if let Some(b) = std::fs::read(&yol).ok().and_then(|v| serde_json::from_slice(&v).ok()) {
        return Ok(b);
    }
    let (anahtar, csr) = cihaz_anahtari()?;
    let b = Bekleyen { anahtar, csr };
    guvenli_yaz(&yol, &serde_json::to_vec(&b)?)?;
    Ok(b)
}

/// Öğretmenin ekranındakiyle karşılaştırılacak 8 haneli kod.
pub fn kod(klasor: &Path) -> Result<String> {
    onay_kodu(&bekleyen(klasor)?.csr)
}

/// Dosyasız kayıt: ağda "Bilgisayar ekle" penceresi açık öğretmeni bulur, kayıt dosyasını ve
/// karşılaştırılacak kodu döndürür. Kişi kodların aynı olduğunu söylemeden dosya kullanılmamalı.
pub async fn esle(klasor: &Path) -> Result<(Vec<u8>, String)> {
    let mut bulunan = Vec::new();
    for _ in 0..4 {
        bulunan = ag::kesif::ogretmenler(&platform::bilgi::yayin_adresleri(), KESIF_PORT, Duration::from_millis(700)).await?;
        if !bulunan.is_empty() {
            break;
        }
    }
    let Some((sinif, _)) = bulunan.first() else {
        bail!("Öğretmen bulunamadı. Öğretmen bilgisayarında Kürsü'de Bilgisayar ekle penceresi açık olmalı ve iki bilgisayar aynı ağa bağlı olmalı.")
    };
    ensure!(bulunan.iter().all(|(s, _)| s == sinif), "Ağda birden çok öğretmen bilgisayar ekliyor. Öteki öğretmen penceresini kapatsın ya da kayıt dosyası kullanın.");
    let b = bekleyen(klasor)?;
    let uc = istemci_ucu()?;
    let mut hata = None;
    // Öğretmen hem kabloyla hem kablosuz bağlıysa iki adresten yanıt verir.
    for (_, adres) in &bulunan {
        match tokio::time::timeout(Duration::from_secs(6), tanis(&b, &uc, *adres, sinif)).await {
            Ok(Ok(s)) => return Ok(s),
            Ok(Err(e)) => hata = Some(e),
            Err(_) => hata = Some(anyhow::anyhow!("öğretmen yanıt vermedi")),
        }
    }
    Err(hata.unwrap())
}

async fn tanis(b: &Bekleyen, uc: &quinn::Endpoint, adres: SocketAddr, sinif: &str) -> Result<(Vec<u8>, String)> {
    let bag = baglan(uc, esleme_ayari()?, adres, sinif).await?;
    let (mut yaz, mut oku) = bag.open_bi().await?;
    let bizim = rastgele::<32>();
    tel::yaz(&mut yaz, &EslemeBasla { surum: proto::SURUM, taahhut: esleme_taahhudu(&bizim, &b.csr) }).await?;
    let (dosya, onun) = match tel::oku(&mut oku, 32 * 1024).await?.context("öğretmen yanıt vermeden kapattı")? {
        EslemeTeklifi::Sinif { dosya, rastgele } => (dosya, rastgele),
        EslemeTeklifi::Reddedildi(n) => bail!("Öğretmen reddetti: {n}"),
    };
    dosya_coz(&dosya)?;
    tel::yaz(&mut yaz, &EslemeAc { ad: platform::bilgi::kunye().ad, csr: b.csr.clone(), rastgele: bizim }).await?;
    let yanit = tel::oku::<KayitYaniti>(&mut oku, AZAMI_MESAJ).await?.context("öğretmen yanıt vermeden kapattı")?;
    bag.close(0u32.into(), b"");
    // Kapanış bildirimi süreç bitmeden gitsin; yoksa öğretmen bağlantıyı bir süre açık tutar.
    let _ = tokio::time::timeout(Duration::from_secs(1), uc.wait_idle()).await;
    if let KayitYaniti::Reddedildi(n) = yanit {
        bail!("Öğretmen reddetti: {n}");
    }
    let kod = esleme_kodu(&dosya, &b.csr, &bizim, &onun);
    Ok((dosya, kod))
}

pub enum Sonuc {
    Tamam(Kimlik),
    Bekliyor,
    Reddedildi(String),
}

pub async fn iste(klasor: &Path, k: &KayitDosyasi, uc: &quinn::Endpoint, adres: SocketAddr) -> Result<Sonuc> {
    let b = bekleyen(klasor)?;
    let bag = baglan(uc, istemci_ayari(&k.ca, None)?, adres, &k.sinif).await?;
    let anahtar = hex_coz(&k.anahtar).and_then(|a| a.try_into().ok()).context("kayıt anahtarı bozuk")?;
    let (mut yaz, mut oku) = bag.open_bi().await?;
    let istek = KayitIstegi { surum: proto::SURUM, anahtar, ad: platform::bilgi::kunye().ad, csr: b.csr };
    tel::yaz(&mut yaz, &istek).await?;
    let yanit = tel::oku::<KayitYaniti>(&mut oku, AZAMI_MESAJ).await?.context("öğretmen yanıt vermeden kapattı")?;
    bag.close(0u32.into(), b"");
    Ok(match yanit {
        KayitYaniti::Onaylandi { sertifika } => {
            let kimlik = Kimlik { sertifika, anahtar: b.anahtar };
            istemci_ayari(&k.ca, Some(&kimlik)).context("gelen sertifika geçersiz")?;
            guvenli_yaz(&klasor.join(KIMLIK), &serde_json::to_vec(&kimlik)?)?;
            Sonuc::Tamam(kimlik)
        }
        KayitYaniti::Bekliyor => Sonuc::Bekliyor,
        KayitYaniti::Reddedildi(n) => Sonuc::Reddedildi(n),
    })
}

