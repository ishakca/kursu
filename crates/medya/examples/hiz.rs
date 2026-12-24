//! H.264 ayarlarını yan yana ölçer. İçerik: gürültülü "yazı"nın kaydırılması, tek satır yazma
//! (olağan hal) ve film/oyun gibi her noktası değişen görüntü.
use openh264::{OpenH264API, Timestamp, encoder::*, formats::*};
use std::time::Instant;

fn kare(en: u32, boy: u32, kaydir: u32, yazilan: u32) -> Vec<u8> {
    (0..en * boy)
        .flat_map(|i| {
            let (x, y) = (i % en, i / en + kaydir);
            let (s, h) = (y / 20, x / 9);
            let desen = (s.wrapping_mul(7919) ^ h.wrapping_mul(2654435761)).wrapping_mul(x % 9 / 2 * 31 + y % 20 / 2 * 17 + 1);
            let dolu = y % 20 < 14 && x % 9 < 7 && desen >> 29 < 3 && (s != 20 || h < yazilan);
            if dolu { [30, 30, 30, 255] } else { [250, 250, 250, 255] }
        })
        .collect()
}

/// Farklı hızlarda kayan dokular ve kumlanma: kameradan veya oyundan gelen görüntü gibi.
fn film(en: u32, boy: u32, k: u32) -> Vec<u8> {
    let doku = |x: u32, y: u32, o: u32| {
        let (a, b) = (x >> o, y >> o);
        (a.wrapping_mul(73856093) ^ b.wrapping_mul(19349663)).wrapping_mul(2654435761) >> 25
    };
    (0..en * boy)
        .flat_map(|i| {
            let (x, y) = (i % en, i / en);
            let r = if y > boy / 2 { doku(x + k * 9, y + k * 2, 2) + doku(x + k * 9, y + k * 2, 5) } else { doku(x + k * 3, y, 3) + (x + y + k * 5) % 512 / 4 };
            let r = (r + doku(x ^ (k * 977), y, 0) / 8).min(255) as u8;
            [r, r / 2 + 60, 255 - r, 255]
        })
        .collect()
}

fn main() {
    let t0 = Instant::now();
    for h in [(1920u32, 1080u32), (1280, 720)] {
        let kay: Vec<_> = (0..24).map(|k| kare(h.0, h.1, k * 12, 9999)).collect();
        let filmler: Vec<_> = (0..24).map(|k| film(h.0, h.1, k)).collect();
        let yaz: Vec<_> = (0..24).map(|k| kare(h.0, h.1, 0, k * 2)).collect();
        for (ad, tur, kar) in [
            ("ekran/düşük", UsageType::ScreenContentRealTime, Complexity::Low),
            ("kamera/düşük", UsageType::CameraVideoRealTime, Complexity::Low),
        ] {
            for iplik in [1u16] {
                for (icerik, kareler) in [("kaydırma", &kay), ("yazma", &yaz), ("film", &filmler)] {
                    let ayar = EncoderConfig::new()
                        .bitrate(BitRate::from_bps(4_000_000))
                        .max_frame_rate(FrameRate::from_hz(15.0))
                        .usage_type(tur)
                        .complexity(kar)
                        .rate_control_mode(RateControlMode::Bitrate)
                        .skip_frames(true)
                        .adaptive_quantization(false)
                        .background_detection(false)
                        .num_threads(iplik);
                    let mut k = Encoder::with_api_config(OpenH264API::from_source(), ayar).unwrap();
                    let mut yuv = YUVBuffer::new(h.0 as usize, h.1 as usize);
                    let (mut sure, mut bayt, mut atilan, mut ilk) = (vec![], 0, 0, 0);
                    for (n, b) in kareler.iter().enumerate() {
                        let t = Instant::now();
                        yuv.read_bgra8(BgraSliceU8::new(b, (h.0 as usize, h.1 as usize)));
                        let v = k.encode_at(&yuv, Timestamp::from_millis(n as u64 * 67)).unwrap().to_vec();
                        if n == 0 { ilk = v.len(); continue }
                        if v.is_empty() { atilan += 1 } else { bayt += v.len(); sure.push(t.elapsed().as_secs_f32() * 1000.0) }
                    }
                    sure.sort_by(f32::total_cmp);
                    println!("{h:?} {ad:12} iplik {iplik} {icerik:8}: ortanca {:5.1} ms, en kötü {:5.1} ms, ilk {} kB, kare {} kB, atlanan {atilan}/23", sure.get(sure.len() / 2).unwrap_or(&0.), sure.last().unwrap_or(&0.), ilk / 1000, bayt / sure.len().max(1) / 1000);
                }
            }
        }
    }
    println!("toplam {:?}", t0.elapsed());
}
