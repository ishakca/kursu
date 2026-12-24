//! Öğretmen bilgisayarındaki kalıcı veriler: sınıf anahtarı ve cihaz listesi.

use crate::yeni_anahtar;
use ag::kimlik::{SinifCa, hex, hex_coz, rastgele};
use anyhow::{Context, Result, bail, ensure};
use platform::guvenli_yaz;
use ring::{aead, pbkdf2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

const CA: &str = "sinif.anahtar";
const LISTE: &str = "cihazlar.json";
const TUR: u32 = 600_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cihaz {
    pub parmak_izi: String,
    pub ad: String,
    pub isletim: String,
    pub mac: Vec<[u8; 6]>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Liste {
    sinif_adi: String,
    kayit_anahtari: String,
    /// Kilidi öğrencinin başında açan tuşlar. Yalnızca öğretmenin Windows hesabında durur.
    #[serde(default)]
    kilit_tuslari: Vec<u8>,
    cihazlar: BTreeMap<String, Cihaz>,
}

#[derive(Clone, Default)]
pub struct Depo {
    klasor: PathBuf,
    liste: Liste,
}

#[derive(Serialize, Deserialize)]
struct Yedek {
    tuz: String,
    nonce: String,
    veri: String,
}

impl Depo {
    pub fn ac(klasor: &Path) -> Result<(Self, SinifCa)> {
        std::fs::create_dir_all(klasor)?;
        let (ca_yolu, liste_yolu) = (klasor.join(CA), klasor.join(LISTE));
        if ca_yolu.exists() {
            // Açılamazsa asla yenisi üretilmez: bütün öğrencilerin kaydı boşa düşerdi.
            let ca = serde_json::from_slice(&platform::sifrele::ac(&std::fs::read(&ca_yolu)?)?).context("sınıf anahtarı bozuk")?;
            let liste = serde_json::from_slice(&std::fs::read(&liste_yolu).context("cihaz listesi okunamadı")?).context("cihaz listesi bozuk")?;
            return Ok((Self { klasor: klasor.into(), liste }, ca));
        }
        let ca = SinifCa::uret()?;
        let liste = Liste { sinif_adi: "Sınıfım".into(), kayit_anahtari: yeni_anahtar(), ..Default::default() };
        let d = Self { klasor: klasor.into(), liste };
        // Önce liste: yarıda kesilirse CA yoktur ve baştan başlanır.
        d.kaydet()?;
        ca_yaz(&ca_yolu, &ca)?;
        Ok((d, ca))
    }

    fn kaydet(&self) -> Result<()> {
        guvenli_yaz(&self.klasor.join(LISTE), &serde_json::to_vec_pretty(&self.liste)?)
    }

    pub fn sinif_adi(&self) -> &str {
        &self.liste.sinif_adi
    }

    pub fn sinif_adlandir(&mut self, ad: String) -> Result<()> {
        self.liste.sinif_adi = ad;
        self.kaydet()
    }

    pub fn kilit_tuslari(&self) -> &[u8] {
        &self.liste.kilit_tuslari
    }

    pub fn kilit_tuslari_yaz(&mut self, t: Vec<u8>) -> Result<()> {
        self.liste.kilit_tuslari = t;
        self.kaydet()
    }

    pub fn kayit_anahtari(&self) -> &str {
        &self.liste.kayit_anahtari
    }

    pub fn cihazlar(&self) -> impl Iterator<Item = (&String, &Cihaz)> {
        self.liste.cihazlar.iter()
    }

    pub fn cihaz(&self, kimlik: &str) -> Option<&Cihaz> {
        self.liste.cihazlar.get(kimlik)
    }

    pub fn parmak_izinden(&self, p: &str) -> Option<&String> {
        self.liste.cihazlar.iter().find(|(_, c)| c.parmak_izi == p).map(|(k, _)| k)
    }

    pub fn cihaz_yaz(&mut self, kimlik: &str, c: Cihaz) -> Result<()> {
        if self.cihaz(kimlik) == Some(&c) {
            return Ok(());
        }
        self.liste.cihazlar.insert(kimlik.into(), c);
        self.kaydet()
    }

    pub fn cihaz_sil(&mut self, kimlik: &str) -> Result<()> {
        self.liste.cihazlar.remove(kimlik).context("cihaz yok")?;
        self.kaydet()
    }

    pub fn yedekle(&self, ca: &SinifCa, parola: &str) -> Result<Vec<u8>> {
        ensure!(parola.chars().count() >= 10, "yedek parolası en az 10 karakter olmalı");
        let (tuz, nonce) = (rastgele::<16>(), rastgele::<12>());
        let mut v = serde_json::to_vec(&(ca, &self.liste))?;
        anahtar(parola, &tuz)
            .seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut v)
            .map_err(|_| anyhow::anyhow!("şifrelenemedi"))?;
        Ok(serde_json::to_vec(&Yedek { tuz: hex(&tuz), nonce: hex(&nonce), veri: hex(&v) })?)
    }
}

fn anahtar(parola: &str, tuz: &[u8]) -> aead::LessSafeKey {
    let mut k = [0; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(TUR).unwrap(), tuz, parola.as_bytes(), &mut k);
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &k).expect("32 bayt"))
}

fn ca_yaz(yol: &Path, ca: &SinifCa) -> Result<()> {
    guvenli_yaz(yol, &platform::sifrele::koru(&serde_json::to_vec(ca)?)?)
}

/// Dosyalara dokunmadan parolayı ve yedeği denetler.
pub fn yedek_denetle(yedek: &[u8], parola: &str) -> Result<()> {
    yedek_coz(yedek, parola).map(drop)
}

/// Yedeği klasöre açar. Program kapalıyken veya `Merkez` açılmadan önce çağrılmalıdır.
/// Varsa eski sınıf silinmez, `onceki-…` klasörüne taşınır.
pub fn geri_yukle(klasor: &Path, yedek: &[u8], parola: &str) -> Result<()> {
    let (ca, liste) = yedek_coz(yedek, parola)?;
    std::fs::create_dir_all(klasor)?;
    if klasor.join(CA).exists() {
        let onceki = klasor.join(format!("onceki-{}", hex(&rastgele::<4>())));
        std::fs::create_dir(&onceki)?;
        // Liste kaybolmuş olabilir; geri yükleme en çok o zaman gerekir.
        for d in [CA, LISTE].into_iter().filter(|d| klasor.join(d).exists()) {
            std::fs::rename(klasor.join(d), onceki.join(d))?;
        }
    }
    Depo { klasor: klasor.into(), liste }.kaydet()?;
    ca_yaz(&klasor.join(CA), &ca)
}

fn yedek_coz(yedek: &[u8], parola: &str) -> Result<(SinifCa, Liste)> {
    let y: Yedek = serde_json::from_slice(yedek).context("bu bir sınıf yedeği değil")?;
    let coz = |s: &str| hex_coz(s).context("yedek bozuk");
    let nonce: [u8; 12] = coz(&y.nonce)?.try_into().ok().context("yedek bozuk")?;
    let mut v = coz(&y.veri)?;
    let Ok(acik) = anahtar(parola, &coz(&y.tuz)?).open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut v) else {
        bail!("parola yanlış veya yedek bozuk");
    };
    serde_json::from_slice(acik).context("yedek bozuk")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yedek_ve_geri_yukleme() {
        let k = std::env::temp_dir().join(format!("sinif-depo-{}", hex(&rastgele::<6>())));
        let (mut d, ca) = Depo::ac(&k).unwrap();
        d.cihaz_yaz("a", Cihaz { parmak_izi: "p".into(), ad: "PC-1".into(), ..Default::default() }).unwrap();
        assert!(d.yedekle(&ca, "kısa").is_err());
        let y = d.yedekle(&ca, "uzun bir parola").unwrap();
        // Yeniden açınca aynı sınıf gelir.
        assert_eq!(Depo::ac(&k).unwrap().1.sinif, ca.sinif);

        let k2 = k.join("yeni");
        let baska = Depo::ac(&k2).unwrap().1;
        assert!(geri_yukle(&k2, &y, "yanlış parola!").is_err());
        assert_eq!(Depo::ac(&k2).unwrap().1.sinif, baska.sinif, "yanlış parola mevcut sınıfı bozmamalı");
        geri_yukle(&k2, &y, "uzun bir parola").unwrap();
        let (d2, ca2) = Depo::ac(&k2).unwrap();
        assert_eq!((ca2.sinif, d2.cihaz("a").unwrap().ad.as_str()), (ca.sinif, "PC-1"));

        // Bozuk anahtar dosyası yeni sınıfla değiştirilmemeli.
        std::fs::write(k.join(CA), b"bozuk").unwrap();
        assert!(Depo::ac(&k).is_err());
        assert_eq!(std::fs::read(k.join(CA)).unwrap(), b"bozuk");
        // Anahtar bozuk, liste kayıpken de yedek yüklenebilmeli.
        std::fs::remove_file(k.join(LISTE)).unwrap();
        geri_yukle(&k, &y, "uzun bir parola").unwrap();
        assert_eq!(Depo::ac(&k).unwrap().1.sinif, Depo::ac(&k2).unwrap().1.sinif);
        std::fs::remove_dir_all(&k).unwrap();
    }
}
