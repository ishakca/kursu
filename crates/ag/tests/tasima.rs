use ag::kare::{Gonderim, KareGonderici, al};
use ag::kesif;
use ag::kimlik::{Kimlik, SinifCa, cihaz_anahtari};
use ag::tasima::{baglan, istemci_ayari, istemci_ucu, sunucu};
use proto::{Kare, KareTuru, tel};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

fn kare(sira: u32, anahtar: bool, boyut: usize) -> Kare {
    Kare { tur: KareTuru::H264, anahtar, sira, en: 16, boy: 16, veri: vec![sira as u8; boyut] }
}

#[tokio::test(flavor = "multi_thread")]
async fn kareler_sirayla_gelir_birikince_atilir() {
    let ca = SinifCa::uret().unwrap();
    let s = sunucu(&ca.sertifika, &ca.ogretmen_kimligi().unwrap(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let (anahtar, csr) = cihaz_anahtari().unwrap();
    let k = Kimlik { sertifika: ca.ogrenci_imzala(&csr, "c").unwrap(), anahtar };
    let uc = istemci_ucu().unwrap();
    let ayar = istemci_ayari(&ca.sertifika, Some(&k)).unwrap();
    let (i, o) = tokio::join!(baglan(&uc, ayar, s.local_addr().unwrap(), &ca.sinif), async { s.accept().await.unwrap().await.unwrap() });
    let mut g = KareGonderici::yeni(i.unwrap(), ag::kare::YOLDA_DENETIM);

    for n in 0..5 {
        let f = kare(n, n == 0, 20_000);
        assert_eq!(g.gonder(f.tur, f.anahtar, Arc::new(tel::kodla(&f).unwrap())).await.unwrap(), Gonderim::Gitti);
        assert_eq!(al(&o).await.unwrap(), Some(f));
    }
    // Alıcı okumuyor: akış penceresi dolunca kareler birikmek yerine atılmalı.
    let buyuk = Arc::new(tel::kodla(&kare(9, false, 3_000_000)).unwrap());
    let mut sonuc = Vec::new();
    for _ in 0..12 {
        sonuc.push(g.gonder(KareTuru::H264, false, buyuk.clone()).await.unwrap());
    }
    assert_eq!(sonuc.iter().filter(|s| **s == Gonderim::Atildi(true)).count(), 1, "anahtar bir kez istenmeli: {sonuc:?}");
    assert_eq!(sonuc.last(), Some(&Gonderim::Atildi(false)));
    // Anahtar kare eskileri iptal edip geçer.
    let a = kare(50, true, 1000);
    assert_eq!(g.gonder(a.tur, true, Arc::new(tel::kodla(&a).unwrap())).await.unwrap(), Gonderim::Gitti);
    let gelen = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(k) = al(&o).await.unwrap() {
                if k.anahtar {
                    return k;
                }
            }
        }
    });
    assert_eq!(gelen.await.unwrap(), a);
}

#[tokio::test]
async fn sahte_yanitlar_kesfi_dolduramaz() {
    let s = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = s.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0; 256];
        let (_, kim) = s.recv_from(&mut b).await.unwrap();
        for p in 1..=20 {
            let y = [proto::KESIF_IMZA.as_slice(), &tel::kodla(&proto::Kesif::Buradayim { sinif: "aaaa".into(), port: p }).unwrap()].concat();
            s.send_to(&y, kim).await.unwrap();
        }
    });
    assert_eq!(kesif::ara("aaaa", &[Ipv4Addr::LOCALHOST], port, Duration::from_millis(300)).await.unwrap().len(), 1);
}

#[tokio::test]
async fn kesif_yalniz_ayni_sinifi_bulur() {
    let port = std::net::UdpSocket::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
    tokio::spawn(kesif::yanitla(port, "aaaa".into(), 4242, || false));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let ara = |s: &'static str| async move { kesif::ara(s, &[Ipv4Addr::LOCALHOST], port, Duration::from_millis(400)).await.unwrap() };
    let (ayni, farkli) = tokio::join!(ara("aaaa"), ara("bbbb"));
    assert_eq!(ayni, ["127.0.0.1:4242".parse().unwrap()]);
    assert!(farkli.is_empty());
}
