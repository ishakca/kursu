//! Kare gönderimi: her kare kendi tek yönlü QUIC akışında gider. Ağ yetişemezse
//! kareler birikmez; atılır ve kodlayıcıdan yeni bir anahtar kare istenir.

use crate::tasima::oncelik;
use anyhow::Result;
use proto::{AZAMI_KARE, Kare, KareTuru, tel};
use quinn::{Connection, VarInt};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::watch;

/// Onaylanmamış en fazla kare. Denetimde gecikme önemli: 30 kare/sn'de yaklaşık 200 ms birikir.
pub const YOLDA_DENETIM: usize = 6;
/// Yayında kesintisizlik önemli: kablosuzun 1 saniyelik takılması kare attırmasın.
pub const YOLDA_YAYIN: usize = 45;

#[derive(Debug, PartialEq, Eq)]
pub enum Gonderim {
    Gitti,
    /// Atıldı. `true` ise kodlayıcıdan anahtar kare istenmeli.
    Atildi(bool),
}

pub struct KareGonderici {
    b: Connection,
    azami: usize,
    yolda: Arc<AtomicUsize>,
    /// Değeri artınca önceki kuşağın yoldaki akışları iptal edilir.
    kusak: watch::Sender<u32>,
    anahtar_bekle: bool,
}

impl KareGonderici {
    pub fn yeni(b: Connection, azami: usize) -> Self {
        Self { b, azami, yolda: Arc::default(), kusak: watch::Sender::new(0), anahtar_bekle: false }
    }

    /// Karşı tarafa henüz ulaşmamış kare sayısı.
    pub fn yolda(&self) -> usize {
        self.yolda.load(Ordering::Relaxed)
    }

    /// `paket`, `tel::kodla(&kare)` çıktısıdır; yayında 30 alıcı için bir kez kodlanır.
    pub async fn gonder(&mut self, tur: KareTuru, anahtar: bool, paket: Arc<Vec<u8>>) -> Result<Gonderim> {
        if tur == KareTuru::H264 && self.anahtar_bekle && !anahtar {
            return Ok(Gonderim::Atildi(false));
        }
        if self.yolda() >= self.azami {
            if !anahtar {
                self.anahtar_bekle = true;
                return Ok(Gonderim::Atildi(true));
            }
            // Yeni anahtar kare eskileri gereksiz kılar.
            self.kusak.send_modify(|k| *k = k.wrapping_add(1));
        }
        // Beklenmez: akış hakkı vermeyen tek bir alıcı, yayını bütün sınıf için durdururdu.
        let mut akis = tokio::select! {
            biased;
            a = self.b.open_uni() => a?,
            _ = std::future::ready(()) => {
                self.anahtar_bekle = true;
                return Ok(Gonderim::Atildi(true));
            }
        };
        if anahtar {
            self.anahtar_bekle = false;
        }
        akis.set_priority(oncelik::MEDYA)?;
        let mut iptal = self.kusak.subscribe();
        let yolda = self.yolda.clone();
        yolda.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(async move {
            let bitti = tokio::select! {
                r = async {
                    akis.write_all(&paket).await.ok()?;
                    akis.finish().ok()?;
                    akis.stopped().await.ok()
                } => r.is_some(),
                _ = iptal.changed() => false,
            };
            if !bitti {
                let _ = akis.reset(VarInt::from_u32(0));
            }
            yolda.fetch_sub(1, Ordering::Relaxed);
        });
        Ok(Gonderim::Gitti)
    }
}

/// Sıradaki kareyi okur. İptal edilmiş kareler `Ok(None)` döner.
pub async fn al(b: &Connection) -> Result<Option<Kare>> {
    let mut akis = b.accept_uni().await?;
    Ok(match akis.read_to_end(AZAMI_KARE).await {
        Ok(v) => Some(tel::coz(&v)?),
        Err(quinn::ReadToEndError::Read(quinn::ReadError::Reset(_))) => None,
        Err(e) => return Err(e.into()),
    })
}
