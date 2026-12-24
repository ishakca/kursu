//! QUIC uçlarının kurulumu.

use crate::kimlik::{Kimlik, ogretmen_adi};
use anyhow::{Context, Result};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, Endpoint, IdleTimeout, ServerConfig, TransportConfig, VarInt};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, UnixTime, pem::PemObject};
use rustls::server::WebPkiClientVerifier;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// Kayıtlı cihazların kullandığı uygulama protokolü.
pub const ALPN_SINIF: &[u8] = b"sinif/1";
/// Sertifikası olmayan cihazın yalnızca sertifika isteyebildiği protokol.
pub const ALPN_KAYIT: &[u8] = b"sinif-kayit/1";
/// Kayıt dosyası da olmayan cihazın sınıf bilgisini istediği protokol.
pub const ALPN_ESLEME: &[u8] = b"sinif-esleme/1";

/// Öğretmen konsolu kapandı: kilitler beklemeden çözülür.
pub const KOD_KAPANDI: VarInt = VarInt::from_u32(1);
/// Cihaz listede yok veya listeden silindi.
pub const KOD_KAYITSIZ: VarInt = VarInt::from_u32(2);
/// Aynı cihaz yeniden bağlandı; eski bağlantı kapatıldı.
pub const KOD_YENILENDI: VarInt = VarInt::from_u32(3);
pub const KOD_PROTOKOL: VarInt = VarInt::from_u32(4);

pub mod oncelik {
    pub const KONTROL: i32 = 100;
    pub const MEDYA: i32 = 10;
    pub const DOSYA: i32 = -10;
}

// ring kuantum sonrası anahtar değişimi sunmuyor. Yerel ağdaki anlık ekran görüntüsü için bu
// kabul edilebilir; karşılığında derleme NASM/CMake istemez ve eski işlemcilerde de çalışır.
#[allow(deprecated)]
fn saglayici() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Laboratuvar bilgisayarının pili bitince saati 1970'e veya ileri bir yıla kayabiliyor.
/// Bütün sertifikalar aynı sabit aralıkta geçerli, iptal de cihaz listesiyle yapılıyor;
/// bu yüzden denetim sistem saati yerine sabit bir ana göre yapılır (1 Ocak 2030).
#[derive(Debug)]
struct SabitSaat;
impl rustls::time_provider::TimeProvider for SabitSaat {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(Duration::from_secs(1_893_456_000)))
    }
}

fn kokler(ca: &str) -> Result<Arc<RootCertStore>> {
    let mut k = RootCertStore::empty();
    k.add(CertificateDer::from_pem_slice(ca.as_bytes()).context("CA sertifikası okunamadı")?)?;
    Ok(Arc::new(k))
}

fn coz(k: &Kimlik) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    Ok((
        vec![CertificateDer::from_pem_slice(k.sertifika.as_bytes()).context("sertifika okunamadı")?],
        PrivateKeyDer::from_pem_slice(k.anahtar.as_bytes()).context("özel anahtar okunamadı")?,
    ))
}

fn ayar() -> Arc<TransportConfig> {
    let mut t = TransportConfig::default();
    t.max_idle_timeout(Some(IdleTimeout::from(VarInt::from_u32(10_000))));
    t.keep_alive_interval(Some(Duration::from_secs(3)));
    // `kare::YOLDA_YAYIN` ve iptal edilmekte olan akışlar sığmalı.
    t.max_concurrent_uni_streams(96u32.into());
    t.max_concurrent_bidi_streams(8u32.into());
    t.datagram_receive_buffer_size(None);
    Arc::new(t)
}

pub fn sunucu(ca: &str, kimlik: &Kimlik, adres: SocketAddr) -> Result<Endpoint> {
    let dogrulayici = WebPkiClientVerifier::builder_with_provider(kokler(ca)?, saglayici())
        // Sertifikasız istemci yalnızca kayıt protokolünü kullanabilir; bkz. `rol`.
        .allow_unauthenticated()
        .build()?;
    let (zincir, anahtar) = coz(kimlik)?;
    let mut tls = rustls::ServerConfig::builder_with_details(saglayici(), Arc::new(SabitSaat))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(dogrulayici)
        .with_single_cert(zincir, anahtar)?;
    tls.alpn_protocols = vec![ALPN_SINIF.to_vec(), ALPN_KAYIT.to_vec(), ALPN_ESLEME.to_vec()];
    // 0-RTT verisi tekrar oynatılabilir; "kilitle" gibi komutlar için kapalı kalmalı.
    tls.max_early_data_size = 0;
    let mut ayarlar = ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
    ayarlar.transport_config(ayar());
    ayarlar.max_incoming(256);
    Ok(Endpoint::server(ayarlar, adres)?)
}

/// `kimlik` yoksa bağlantı yalnızca cihaz kaydı içindir.
pub fn istemci_ayari(ca: &str, kimlik: Option<&Kimlik>) -> Result<ClientConfig> {
    let kurucu = rustls::ClientConfig::builder_with_details(saglayici(), Arc::new(SabitSaat))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(kokler(ca)?);
    let mut tls = match kimlik {
        Some(k) => {
            let (zincir, anahtar) = coz(k)?;
            kurucu.with_client_auth_cert(zincir, anahtar)?
        }
        None => kurucu.with_no_client_auth(),
    };
    tls.alpn_protocols = vec![if kimlik.is_some() { ALPN_SINIF } else { ALPN_KAYIT }.to_vec()];
    let mut c = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    c.transport_config(ayar());
    Ok(c)
}

/// Dosyasız kayıtta öğrenci henüz hiçbir sertifikaya güvenemez; öğretmeni iki ekrandaki kodu
/// karşılaştıran kişi doğrular (`kimlik::esleme_kodu`). Başka hiçbir bağlantıda kullanılmamalı.
#[derive(Debug)]
struct KodlaDogrulanacak(Arc<rustls::crypto::CryptoProvider>);
impl rustls::client::danger::ServerCertVerifier for KodlaDogrulanacak {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 kullanılmaz".into()))
    }
    fn verify_tls13_signature(
        &self,
        mesaj: &[u8],
        sertifika: &CertificateDer<'_>,
        imza: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(mesaj, sertifika, imza, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

pub fn esleme_ayari() -> Result<ClientConfig> {
    let mut tls = rustls::ClientConfig::builder_with_details(saglayici(), Arc::new(SabitSaat))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(KodlaDogrulanacak(saglayici())))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN_ESLEME.to_vec()];
    let mut c = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    c.transport_config(ayar());
    Ok(c)
}

pub fn istemci_ucu() -> Result<Endpoint> {
    Ok(Endpoint::client(SocketAddr::from(([0, 0, 0, 0], 0)))?)
}

/// Karşı tarafın tam olarak bu sınıfın öğretmeni olduğunu doğrulayarak bağlanır.
pub async fn baglan(uc: &Endpoint, ayar: ClientConfig, adres: SocketAddr, sinif: &str) -> Result<Connection> {
    let b = uc.connect_with(ayar, adres, &ogretmen_adi(sinif))?;
    Ok(tokio::time::timeout(Duration::from_secs(5), b).await.context("öğretmen yanıt vermedi")??)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rol {
    /// Doğrulanmış sertifikanın parmak izi. Çağıran, cihaz listesinde aramalıdır.
    Ogrenci(String),
    Kayit,
    Esleme,
}

/// Sunucuya bağlanan tarafın kim olduğu. Protokol ile sertifika uyuşmuyorsa `None`.
pub fn rol(b: &Connection) -> Option<Rol> {
    let el = b.handshake_data()?.downcast::<quinn::crypto::rustls::HandshakeData>().ok()?;
    let sertifika = b.peer_identity().and_then(|k| k.downcast::<Vec<CertificateDer<'static>>>().ok());
    match (el.protocol.as_deref()?, sertifika) {
        (ALPN_SINIF, Some(z)) => Some(Rol::Ogrenci(crate::kimlik::parmak_izi(z.first()?))),
        (ALPN_KAYIT, None) => Some(Rol::Kayit),
        (ALPN_ESLEME, None) => Some(Rol::Esleme),
        _ => None,
    }
}
