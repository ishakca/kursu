//! Kimlik doğrulama saldırıları: hepsi el sıkışmada veya rol denetiminde reddedilmeli.

use ag::kimlik::{Kimlik, SinifCa, cihaz_anahtari, ogretmen_adi};
use ag::tasima::{Rol, baglan, istemci_ayari, istemci_ucu, rol, sunucu};
use quinn::{Connection, Endpoint};
use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair, PKCS_ED25519};
use std::net::{Ipv4Addr, SocketAddr};

const YEREL: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

fn ogrenci(ca: &SinifCa) -> Kimlik {
    let (anahtar, csr) = cihaz_anahtari().unwrap();
    Kimlik { sertifika: ca.ogrenci_imzala(&csr, "c1").unwrap(), anahtar }
}

/// Sunucuya bağlanır; sunucunun gördüğü rolü döndürür. İstemci sertifikası reddi
/// TLS 1.3'te istemciye sonradan ulaştığı için karar sunucu tarafında ölçülür.
async fn dene(sunucu: &Endpoint, ca: &str, kimlik: Option<&Kimlik>, sinif: &str) -> Option<Rol> {
    let uc = istemci_ucu().unwrap();
    let ayar = istemci_ayari(ca, kimlik).ok()?;
    let adres = sunucu.local_addr().unwrap();
    let kabul = async {
        let b: Connection = sunucu.accept().await?.await.ok()?;
        Some((rol(&b)?, b))
    };
    let (istemci, sunucu_b) = tokio::join!(baglan(&uc, ayar, adres, sinif), kabul);
    let _istemci = istemci.ok()?;
    sunucu_b.map(|(r, _)| r)
}

#[tokio::test]
async fn dogru_ogrenci_ve_kayit_kabul_edilir() {
    let ca = SinifCa::uret().unwrap();
    let s = sunucu(&ca.sertifika, &ca.ogretmen_kimligi().unwrap(), YEREL).unwrap();
    assert!(matches!(dene(&s, &ca.sertifika, Some(&ogrenci(&ca)), &ca.sinif).await, Some(Rol::Ogrenci(p)) if p.len() == 64));
    assert_eq!(dene(&s, &ca.sertifika, None, &ca.sinif).await, Some(Rol::Kayit));
}

#[tokio::test]
async fn baska_sinifin_ogretmeni_ve_ogrencisi_reddedilir() {
    let (ca, sahte) = (SinifCa::uret().unwrap(), SinifCa::uret().unwrap());
    let s = sunucu(&sahte.sertifika, &sahte.ogretmen_kimligi().unwrap(), YEREL).unwrap();
    assert_eq!(dene(&s, &ca.sertifika, None, &ca.sinif).await, None, "sahte öğretmen");
    let s = sunucu(&ca.sertifika, &ca.ogretmen_kimligi().unwrap(), YEREL).unwrap();
    assert_eq!(dene(&s, &ca.sertifika, Some(&ogrenci(&sahte)), &ca.sinif).await, None, "yabancı öğrenci");
}

/// En önemli test: gerçek bir öğrenci sertifikasıyla öğretmen konsolu açılamaz.
#[tokio::test]
async fn ogrenci_sertifikasi_ogretmen_olamaz() {
    let ca = SinifCa::uret().unwrap();
    let s = sunucu(&ca.sertifika, &ogrenci(&ca), YEREL).unwrap();
    assert_eq!(dene(&s, &ca.sertifika, None, &ca.sinif).await, None);
}

/// Öğrenci, imzalama isteğine öğretmenin adını ve sunucu yetkisini yazsa da imzalı
/// sertifikada bunlar bulunmamalı.
#[tokio::test]
async fn istekteki_ad_ve_yetki_yok_sayilir() {
    let ca = SinifCa::uret().unwrap();
    let anahtar = KeyPair::generate_for(&PKCS_ED25519).unwrap();
    let mut p = CertificateParams::new(vec![ogretmen_adi(&ca.sinif)]).unwrap();
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let csr = p.serialize_request(&anahtar).unwrap().pem().unwrap();
    let k = Kimlik { sertifika: ca.ogrenci_imzala(&csr, "c1").unwrap(), anahtar: anahtar.serialize_pem() };
    let s = sunucu(&ca.sertifika, &k, YEREL).unwrap();
    assert_eq!(dene(&s, &ca.sertifika, None, &ca.sinif).await, None);
}

#[tokio::test]
async fn suresi_gecmis_ogretmen_reddedilir() {
    let ca = SinifCa::uret().unwrap();
    #[derive(serde::Deserialize)]
    struct Ic {
        anahtar: String,
    }
    let ic: Ic = serde_json::from_str(&serde_json::to_string(&ca).unwrap()).unwrap();
    let imzaci = rcgen::Issuer::from_ca_cert_pem(&ca.sertifika, KeyPair::from_pem(&ic.anahtar).unwrap()).unwrap();
    let anahtar = KeyPair::generate_for(&PKCS_ED25519).unwrap();
    let mut p = CertificateParams::new(vec![ogretmen_adi(&ca.sinif)]).unwrap();
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    p.not_before = rcgen::date_time_ymd(2000, 1, 1);
    p.not_after = rcgen::date_time_ymd(2020, 1, 1);
    let k = Kimlik { sertifika: p.signed_by(&anahtar, &imzaci).unwrap().pem(), anahtar: anahtar.serialize_pem() };
    let s = sunucu(&ca.sertifika, &k, YEREL).unwrap();
    assert_eq!(dene(&s, &ca.sertifika, None, &ca.sinif).await, None);
}

#[tokio::test]
async fn bozuk_imzalama_istegi_reddedilir() {
    let ca = SinifCa::uret().unwrap();
    assert!(ca.ogrenci_imzala("çöp", "c1").is_err());
    let (_, csr) = cihaz_anahtari().unwrap();
    // Açık anahtarı değiştirilmiş istek: imza tutmaz.
    let bozuk: String = csr.lines().map(|s| if s.starts_with("MII") || s.starts_with("MI") { s.replacen('A', "B", 3) } else { s.into() }).collect::<Vec<_>>().join("\n");
    assert!(ca.ogrenci_imzala(&bozuk, "c1").is_err());
}
