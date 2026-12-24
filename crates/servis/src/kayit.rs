//! Cihaz kaydı ve kimlik dosyaları.

use platform::guvenli_yaz;
use ag::kimlik::{KayitDosyasi, Kimlik, cihaz_anahtari, hex_coz, onay_kodu};
use ag::tasima::{baglan, istemci_ayari};
use anyhow::{Context, Result};
use proto::{AZAMI_MESAJ, KayitIstegi, KayitYaniti, tel};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::Path;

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
    let yeni: KayitDosyasi = serde_json::from_slice(&v).context("bu bir sınıf kayıt dosyası değil")?;
    istemci_ayari(&yeni.ca, None).context("kayıt dosyasındaki sertifika geçersiz")?;
    Ok((v, yeni))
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

