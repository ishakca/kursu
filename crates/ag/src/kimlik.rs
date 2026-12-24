//! Sınıf kök anahtarı (CA) ve sertifikalar.
//!
//! Rol ayrımı sertifikanın içindedir: öğretmen sertifikası yalnızca sunucu, öğrenci
//! sertifikası yalnızca istemci kimliği olarak kullanılabilir. Bu yüzden bir öğrenci,
//! aynı CA'nın imzasını taşısa da öğretmen gibi davranamaz.

use anyhow::{Context, Result, ensure};
use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
    KeyPair, KeyUsagePurpose, PKCS_ED25519, date_time_ymd,
};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

pub fn rastgele<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    SystemRandom::new().fill(&mut b).expect("işletim sisteminin rastgele kaynağı çalışmıyor");
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Sertifikanın cihaz listesinde kullanılan parmak izi (DER'in SHA-256'sı).
pub fn parmak_izi(der: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, der).as_ref())
}

pub fn ogretmen_adi(sinif: &str) -> String {
    format!("ogretmen.{sinif}.sinif")
}

pub fn pem_der(pem: &str) -> Result<Vec<u8>> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    Ok(CertificateDer::from_pem_slice(pem.as_bytes()).context("sertifika okunamadı")?.to_vec())
}

pub fn hex_coz(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Öğretmenin üretip öğrenci kurulumuna koyduğu dosya (`kayit.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KayitDosyasi {
    pub sinif: String,
    pub sinif_adi: String,
    pub ca: String,
    /// 128 bit, onaltılık. Süresi öğretmen tarafında denetlenir.
    pub anahtar: String,
    /// Keşif çalışmayan ağlar için öğretmenin adresleri.
    pub adresler: Vec<String>,
    pub port: u16,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Kimlik {
    pub sertifika: String,
    pub anahtar: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SinifCa {
    pub sinif: String,
    pub sertifika: String,
    anahtar: String,
}

fn sablon(ad: &str, san: Vec<String>) -> Result<CertificateParams> {
    let mut p = CertificateParams::new(san)?;
    p.distinguished_name.push(DnType::CommonName, ad);
    // Aralık bilerek geniş; nedeni `tasima::SabitSaat`.
    p.not_before = date_time_ymd(2000, 1, 1);
    p.not_after = date_time_ymd(2060, 1, 1);
    p.serial_number = Some(rcgen::SerialNumber::from_slice(&{
        let mut s = rastgele::<16>();
        s[0] &= 0x7f;
        s
    }));
    Ok(p)
}

impl SinifCa {
    pub fn uret() -> Result<Self> {
        let sinif = hex(&rastgele::<8>());
        let anahtar = KeyPair::generate_for(&PKCS_ED25519)?;
        let mut p = sablon(&format!("Sinif {sinif}"), vec![])?;
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let sertifika = p.self_signed(&anahtar)?.pem();
        Ok(Self { sinif, sertifika, anahtar: anahtar.serialize_pem() })
    }

    fn imzaci(&self) -> Result<Issuer<'static, KeyPair>> {
        Ok(Issuer::from_ca_cert_pem(&self.sertifika, KeyPair::from_pem(&self.anahtar)?)?)
    }

    pub fn ogretmen_kimligi(&self) -> Result<Kimlik> {
        let ad = ogretmen_adi(&self.sinif);
        let anahtar = KeyPair::generate_for(&PKCS_ED25519)?;
        let mut p = sablon(&ad, vec![ad.clone()])?;
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        let sertifika = p.signed_by(&anahtar, &self.imzaci()?)?.pem();
        Ok(Kimlik { sertifika, anahtar: anahtar.serialize_pem() })
    }

    /// İstekteki ad ve kullanım alanları bilerek yok sayılır; istemciden yalnızca açık anahtar
    /// alınır. Aksi halde öğrenci isteğine "öğretmen" adı yazıp imzalatabilirdi.
    pub fn ogrenci_imzala(&self, csr: &str, cihaz: &str) -> Result<String> {
        ensure!(csr.len() < 16 * 1024, "imzalama isteği çok büyük");
        let istek = CertificateSigningRequestParams::from_pem(csr).context("imzalama isteği geçersiz")?;
        let mut p = sablon(&format!("ogrenci {cihaz}"), vec![format!("{cihaz}.ogrenci.{}.sinif", self.sinif)])?;
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        Ok(p.signed_by(&istek.public_key, &self.imzaci()?)?.pem())
    }
}

/// Kayıt sırasında iki ekranda karşılaştırılan 8 haneli kod. Açık anahtardan türediği için
/// başka bir cihaz aynı bilgisayar adını kullansa da farklı kod gösterir. Özet bilerek yavaştır
/// (yaklaşık 20 ms): aynı kodu veren ikinci bir anahtar aramak haftalar sürer.
pub fn onay_kodu(csr: &str) -> Result<String> {
    let istek = CertificateSigningRequestParams::from_pem(csr).context("imzalama isteği geçersiz")?;
    let mut o = [0; 8];
    let tur = std::num::NonZeroU32::new(100_000).unwrap();
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, tur, b"sinif-onay-kodu", rcgen::PublicKeyData::der_bytes(&istek.public_key), &mut o);
    Ok(sekiz_hane(o))
}

fn sekiz_hane(o: [u8; 8]) -> String {
    let n = u64::from_be_bytes(o) % 100_000_000;
    format!("{:04} {:04}", n / 10_000, n % 10_000)
}

fn ozet(parcalar: &[&[u8]]) -> [u8; 32] {
    let mut c = ring::digest::Context::new(&ring::digest::SHA256);
    parcalar.iter().for_each(|p| c.update(p));
    c.finish().as_ref().try_into().unwrap()
}

/// Dosyasız kayıtta öğrencinin baştan verdiği söz; bkz. `proto::EslemeBasla`.
pub fn esleme_taahhudu(rastgele: &[u8; 32], csr: &str) -> [u8; 32] {
    ozet(&[b"sinif-esleme-taahhut", rastgele, csr.as_bytes()])
}

/// Dosyasız kayıtta iki ekranda karşılaştırılan kod. Sınıf dosyasını da kapsar: araya giren biri
/// öğrenciye kendi sınıfını verirse iki ekrandaki kodlar farklı çıkar.
pub fn esleme_kodu(dosya: &[u8], csr: &str, ogrenci: &[u8; 32], ogretmen: &[u8; 32]) -> String {
    let o = ozet(&[b"sinif-esleme-kodu", ogrenci, ogretmen, &ozet(&[dosya]), csr.as_bytes()]);
    sekiz_hane(o[..8].try_into().unwrap())
}

/// Öğrenci cihazında üretilen anahtar ve buna ait imzalama isteği: `(anahtar, csr)`.
pub fn cihaz_anahtari() -> Result<(String, String)> {
    let anahtar = KeyPair::generate_for(&PKCS_ED25519)?;
    let csr = CertificateParams::new(vec![])?.serialize_request(&anahtar)?.pem()?;
    Ok((anahtar.serialize_pem(), csr))
}
