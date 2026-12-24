//! Yerel ağda öğretmeni bulma. Sorguyu öğrenci yayınlar, öğretmen tekil yanıt verir;
//! böylece öğrenci bilgisayarında dışarıya açık port gerekmez.

use anyhow::Result;
use proto::{KESIF_IMZA, Kesif, tel};
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout_at};

fn paketle(m: &Kesif) -> Result<Vec<u8>> {
    let mut b = KESIF_IMZA.to_vec();
    b.extend(tel::kodla(m)?);
    Ok(b)
}

fn ac(b: &[u8]) -> Option<Kesif> {
    tel::coz(b.strip_prefix(KESIF_IMZA)?).ok()
}

/// Öğretmen tarafı: aynı sınıfı arayanlara QUIC portunu bildirir. Kendiliğinden bitmez.
pub async fn yanitla(kesif_portu: u16, sinif: String, quic_portu: u16) -> Result<()> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, kesif_portu)).await?;
    let yanit = paketle(&Kesif::Buradayim { sinif: sinif.clone(), port: quic_portu })?;
    let mut b = [0u8; 256];
    loop {
        // Windows, kapanmış bir porta giden yanıtı sonraki okumada hata olarak döndürür;
        // tek bir öğrencinin kapanması keşfi durdurmamalı.
        let Ok((n, kim)) = s.recv_from(&mut b).await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        if ac(&b[..n]) == Some(Kesif::Ara { sinif: sinif.clone() }) {
            let _ = s.send_to(&yanit, kim).await;
        }
    }
}

/// Öğrenci tarafı: verilen yayın adreslerine sorar, süre dolana dek gelen yanıtları toplar.
pub async fn ara(sinif: &str, yayin: &[Ipv4Addr], kesif_portu: u16, sure: Duration) -> Result<Vec<SocketAddr>> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_broadcast(true)?;
    s.set_nonblocking(true)?;
    s.bind(&SocketAddr::from(([0, 0, 0, 0], 0)).into())?;
    let s = UdpSocket::from_std(s.into())?;
    let soru = paketle(&Kesif::Ara { sinif: sinif.into() })?;
    for a in yayin {
        let _ = s.send_to(&soru, (*a, kesif_portu)).await;
    }
    let bitis = Instant::now() + sure;
    let mut bulunan = Vec::new();
    let mut b = [0u8; 256];
    while let Ok(okuma) = timeout_at(bitis, s.recv_from(&mut b)).await {
        let Ok((n, kim)) = okuma else { continue };
        if let Some(Kesif::Buradayim { sinif: gelen, port }) = ac(&b[..n]) {
            let adres = SocketAddr::new(kim.ip(), port);
            // IP başına bir yanıt: tek bilgisayar sahte yanıtlarla listeyi dolduramasın.
            if gelen == sinif && port != 0 && bulunan.iter().all(|a: &SocketAddr| a.ip() != kim.ip()) && bulunan.len() < 8 {
                bulunan.push(adres);
            }
        }
    }
    Ok(bulunan)
}
