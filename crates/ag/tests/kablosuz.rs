//! Bozuk bir kablosuz ağın taklidi: sınırlı hız, dalgalı gecikme, kayıp ve kısa duraklamalar.
//! `cargo test -p ag --test kablosuz -- --ignored --nocapture`

use ag::kare::{Gonderim, KareGonderici, al};
use ag::kimlik::{Kimlik, SinifCa, cihaz_anahtari};
use ag::tasima::{baglan, istemci_ayari, istemci_ucu, oncelik, sunucu};
use proto::{Kare, KareTuru, tel};
use std::collections::BinaryHeap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Tekrarlanabilir ölçüm için sabit tohumlu sayı üreteci.
struct Zar(u64);
impl Zar {
    fn at(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// İki yön aynı havayı paylaşır. `kesik` doğruyken hiçbir paket geçmez.
fn ag_taklidi(hedef: SocketAddr, mbps: f64, kayip: f64, kesik: Arc<AtomicBool>, dur: Arc<AtomicBool>) -> SocketAddr {
    let on = UdpSocket::bind("127.0.0.1:0").unwrap();
    let arka = UdpSocket::bind("127.0.0.1:0").unwrap();
    let adres = on.local_addr().unwrap();
    for s in [&on, &arka] {
        s.set_nonblocking(true).unwrap();
    }
    std::thread::spawn(move || {
        let bas = Instant::now();
        let mut zar = Zar(0x9E3779B97F4A7C15);
        let mut yol: BinaryHeap<std::cmp::Reverse<(Duration, u64, bool, Vec<u8>)>> = BinaryHeap::new();
        let (mut hava, mut no, mut istemci) = (Duration::ZERO, 0u64, None);
        let mut son = [Duration::ZERO; 2];
        let mut b = vec![0; 65536];
        while !dur.load(Relaxed) {
            let simdi = bas.elapsed();
            for (s, ileri) in [(&on, true), (&arka, false)] {
                while let Ok((n, kim)) = s.recv_from(&mut b) {
                    if ileri {
                        istemci = Some(kim);
                    }
                    // Erişim noktasının kuyruğu 150 ms; doluysa paket düşer.
                    if kesik.load(Relaxed) || zar.at() < kayip || hava > simdi + Duration::from_millis(150) {
                        continue;
                    }
                    // Her 2 saniyede bir 60 ms kanal taraması/çekişme.
                    if simdi.as_millis() % 2000 < 60 {
                        hava = hava.max(Duration::from_millis((simdi.as_millis() as u64 / 2000) * 2000 + 60));
                    }
                    hava = hava.max(simdi) + Duration::from_secs_f64(n as f64 * 8.0 / mbps / 1e6);
                    let varis = hava + Duration::from_secs_f64(0.001 - 0.002 * (1.0 - zar.at()).ln());
                    // Kablosuz bağlantı katmanı sırayı korur.
                    son[ileri as usize] = son[ileri as usize].max(varis);
                    no += 1;
                    yol.push(std::cmp::Reverse((son[ileri as usize], no, ileri, b[..n].to_vec())));
                }
            }
            while yol.peek().is_some_and(|p| p.0.0 <= bas.elapsed()) {
                let (_, _, ileri, v) = yol.pop().unwrap().0;
                let _ = match (ileri, istemci) {
                    (true, _) => arka.send_to(&v, hedef),
                    (false, Some(k)) => on.send_to(&v, k),
                    _ => continue,
                };
            }
            std::thread::sleep(Duration::from_micros(300));
        }
    });
    adres
}

fn yuzdelik(v: &mut [f64]) -> String {
    v.sort_by(f64::total_cmp);
    let y = |o: f64| v.get((v.len() as f64 * o) as usize).copied().unwrap_or(f64::NAN);
    format!("ortanca {:5.1}  %95 {:6.1}  %99 {:6.1} ms", y(0.5), y(0.95), y(0.99))
}

async fn cift(taklit: impl Fn(SocketAddr) -> SocketAddr) -> (quinn::Connection, quinn::Connection, (quinn::Endpoint, quinn::Endpoint)) {
    let ca = SinifCa::uret().unwrap();
    let s = sunucu(&ca.sertifika, &ca.ogretmen_kimligi().unwrap(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let (anahtar, csr) = cihaz_anahtari().unwrap();
    let k = Kimlik { sertifika: ca.ogrenci_imzala(&csr, "c").unwrap(), anahtar };
    let uc = istemci_ucu().unwrap();
    let ayar = istemci_ayari(&ca.sertifika, Some(&k)).unwrap();
    let (i, o) = tokio::join!(baglan(&uc, ayar, taklit(s.local_addr().unwrap()), &ca.sinif), async { s.accept().await.unwrap().await.unwrap() });
    (i.unwrap(), o, (uc, s))
}

/// 15 kare/sn ekran akışı ve yanında kontrol mesajları; istenirse dosya da akar.
async fn olc(mbps: f64, kayip: f64, dosya: bool) {
    let dur = Arc::new(AtomicBool::new(false));
    let (d, kesik) = (dur.clone(), Arc::new(AtomicBool::new(false)));
    let (i, o, _uclar) = cift(|h| ag_taklidi(h, mbps, kayip, kesik.clone(), d.clone())).await;
    let bas = Instant::now();
    let o2 = o.clone();
    let alici = tokio::spawn(async move {
        let mut v = vec![];
        while let Ok(k) = al(&o2).await {
            if let Some(k) = k {
                v.push((bas.elapsed().as_micros() as u64 - u64::from_le_bytes(k.veri[..8].try_into().unwrap())) as f64 / 1000.0);
            }
        }
        v
    });
    let o2 = o.clone();
    let (mut yaz, _oku) = i.open_bi().await.unwrap();
    yaz.set_priority(oncelik::KONTROL).unwrap();
    tel::yaz(&mut yaz, &(bas.elapsed().as_micros() as u64)).await.unwrap();
    let (_y, mut oku) = o2.accept_bi().await.unwrap();
    let kontrol = tokio::spawn(async move {
        let mut v = vec![];
        while let Ok(Some(t)) = tel::oku::<u64>(&mut oku, 64).await {
            v.push((bas.elapsed().as_micros() as u64 - t) as f64 / 1000.0);
        }
        v
    });
    if dosya {
        let (i, o) = (i.clone(), o.clone());
        tokio::spawn(async move {
            let (mut y, _o) = i.open_bi().await.unwrap();
            y.set_priority(oncelik::DOSYA).unwrap();
            while y.write_all(&[7; 65536]).await.is_ok() {}
        });
        tokio::spawn(async move {
            let (_y, mut oku) = o.accept_bi().await.unwrap();
            while oku.read_chunk(65536, false).await.is_ok_and(|c| c.is_some()) {}
        });
    }
    let mut g = KareGonderici::yeni(i.clone(), ag::kare::YOLDA_DENETIM);
    let (mut atilan, mut iste, mut zar) = (0, true, Zar(7));
    for sira in 0..180u32 {
        let hedef = bas + Duration::from_millis(66 * sira as u64);
        tokio::time::sleep_until(hedef.into()).await;
        tel::yaz(&mut yaz, &(bas.elapsed().as_micros() as u64)).await.unwrap();
        let boyut = if iste { 90_000 } else { 4_000 + (zar.at() * 24_000.0) as usize };
        let mut veri = vec![9; boyut];
        veri[..8].copy_from_slice(&(bas.elapsed().as_micros() as u64).to_le_bytes());
        let k = Kare { tur: KareTuru::H264, anahtar: iste, sira, en: 16, boy: 16, veri };
        match g.gonder(k.tur, k.anahtar, Arc::new(tel::kodla(&k).unwrap())).await.unwrap() {
            Gonderim::Gitti => iste = false,
            Gonderim::Atildi(i) => (atilan, iste) = (atilan + 1, iste || i),
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    i.close(0u32.into(), b"");
    let (mut k, mut c) = (alici.await.unwrap(), kontrol.await.unwrap());
    dur.store(true, Relaxed);
    println!("{mbps:3} Mbit kayıp %{:<3} dosya {:5} | kare {} atılan {atilan:3} | komut {}", kayip * 100.0, dosya, yuzdelik(&mut k), yuzdelik(&mut c));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "ölçüm; yaklaşık 15 saniye"]
async fn gecikme() {
    tokio::join!(olc(25.0, 0.02, false), olc(25.0, 0.02, true), olc(8.0, 0.05, false), olc(8.0, 0.05, true));
}

/// Kısa kesintide bağlantı kopmamalı ve ağ dönünce komutlar çabuk ulaşmalı.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "yaklaşık 15 saniye"]
async fn kesinti() {
    async fn dene(sn: u64) {
        let (dur, kesik) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        // Öğretmenden öğrenciye komut: gönderen taraf sunucudur.
        let (i, o, _uclar) = cift(|h| ag_taklidi(h, 25.0, 0.02, kesik.clone(), dur.clone())).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        kesik.store(true, Relaxed);
        let (mut y, _o) = o.open_bi().await.unwrap();
        tel::yaz(&mut y, &1u64).await.unwrap();
        tokio::time::sleep(Duration::from_secs(sn)).await;
        kesik.store(false, Relaxed);
        let bas = Instant::now();
        let r = async {
            let (_y, mut oku) = i.accept_bi().await?;
            tel::oku::<u64>(&mut oku, 64).await
        };
        let r = tokio::time::timeout(Duration::from_secs(12), r).await;
        println!("{sn} sn kesinti: {} {} ms", if matches!(r, Ok(Ok(_))) { "komut ulaştı" } else { "KOPTU" }, bas.elapsed().as_millis());
        dur.store(true, Relaxed);
        assert!(sn > 8 || matches!(r, Ok(Ok(_))));
    }
    tokio::join!(dene(1), dene(2), dene(4), dene(6), dene(8));
}
