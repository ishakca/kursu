//! Uzaktan denetimde tepki süresi: ekranın dörtte biri değişince görüntünün 20 Mbit'lik ağdan
//! öğretmene ulaşması ne kadar sürer? Tarama aralığı, kodlama, atlanan kareler ve aktarım dahildir.
use medya::Kodlayici;
use std::time::{Duration, Instant};

fn ekran(n: u32) -> Vec<u8> {
    (0..1920 * 1080u32)
        .flat_map(|i| {
            let (x, y) = (i % 1920, i / 1920);
            let n = if (480..1440).contains(&x) && (270..810).contains(&y) { n } else { 0 };
            let h = (x / 9 + n * 31).wrapping_mul(2654435761) ^ (y / 20 + n).wrapping_mul(7919);
            let dolu = y % 20 < 14 && x % 9 < 7 && h.wrapping_mul(x % 9 / 2 * 31 + y % 20 / 2 * 17 + 1) >> 29 < 3;
            if dolu { [30, 30, 30, 255] } else { [250, 250, 250, 255] }
        })
        .collect()
}

fn main() {
    let ekranlar: Vec<_> = (0..4).map(ekran).collect();
    for (ad, aralik, dinle) in [("eski (66 ms, bekleyerek)", 66, false), ("yeni (33 ms, dinleyerek)", 33, true)] {
        let mut k = Kodlayici::yeni((1920, 1080), 6_000_000).unwrap();
        let mut sure = vec![];
        for n in 0..14usize {
            let bas = Instant::now();
            // Eski döngüde değişiklik sıradaki turu bekler: ortalama yarım aralık.
            if !dinle {
                std::thread::sleep(Duration::from_millis(aralik / 2));
            }
            let mut atlanan = 0;
            let mut kod;
            let bayt = loop {
                let tur = Instant::now();
                let c = k.kodla(&ekranlar[n % 4], false).unwrap();
                kod = tur.elapsed().as_millis();
                if let Some(c) = c {
                    break c.veri.len();
                }
                atlanan += 1;
                std::thread::sleep(Duration::from_millis(aralik).saturating_sub(tur.elapsed()));
            };
            let ms = bas.elapsed().as_secs_f64() * 1000.0 + bayt as f64 * 8.0 / 20e6 * 1000.0;
            if n > 1 {
                sure.push(ms);
                println!("  {ms:.0} ms: atlanan {atlanan}, son kodlama {kod} ms, {} kB (aktarım {:.0} ms)", bayt / 1000, bayt as f64 * 8.0 / 20e3);
            }
            // Görüntü netleşsin, sonra bir saniyeye tamamla.
            for _ in 0..4 {
                let _ = k.kodla(&ekranlar[n % 4], false).unwrap();
                std::thread::sleep(Duration::from_millis(aralik));
            }
            std::thread::sleep(Duration::from_secs(1).saturating_sub(bas.elapsed()));
        }
        sure.sort_by(f64::total_cmp);
        println!("{ad}: ortanca {:.0} ms, en kötü {:.0} ms", sure[sure.len() / 2], sure[sure.len() - 1]);
    }
}
