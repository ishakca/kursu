//! H.264 çözücü. Yetkisiz bir yardımcı süreçte çalışır: `calistir` o süreçte,
//! `coz` ve `bgra` ajanda kullanılır. İkisi arasında yalnızca iki boru vardır.
//!
//! İstek: `u32 uzunluk, H.264`. Yanıt: `u16 en, u16 boy, I420` (0x0: görüntü çıkmadı).

use anyhow::{Result, ensure};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::io::{ErrorKind, Read, Write};

const AZAMI_EN: usize = 4096;
const AZAMI_BOY: usize = 2304;

pub fn calistir(mut girdi: impl Read, mut cikti: impl Write) -> Result<()> {
    let mut c = Decoder::new()?;
    let mut paket = Vec::new();
    let mut yanit = Vec::new();
    loop {
        let mut n = [0; 4];
        match girdi.read_exact(&mut n) {
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(()),
            r => r?,
        }
        let n = u32::from_le_bytes(n) as usize;
        ensure!(n <= proto::AZAMI_KARE, "paket çok büyük");
        paket.resize(n, 0);
        girdi.read_exact(&mut paket)?;
        yanit.clear();
        yanit.extend_from_slice(&[0; 4]);
        // Çözme hatası ölümcül değildir; ajan anahtar kare ister.
        if let Ok(Some(k)) = c.decode(&paket) {
            let (en, boy) = k.dimensions();
            if en <= AZAMI_EN && boy <= AZAMI_BOY && en % 2 == 0 && boy % 2 == 0 {
                yanit[..2].copy_from_slice(&(en as u16).to_le_bytes());
                yanit[2..].copy_from_slice(&(boy as u16).to_le_bytes());
                let (ya, ua, va) = k.strides();
                for (d, adim, e, b) in [(k.y(), ya, en, boy), (k.u(), ua, en / 2, boy / 2), (k.v(), va, en / 2, boy / 2)] {
                    d.chunks(adim).take(b).for_each(|s| yanit.extend_from_slice(&s[..e]));
                }
            }
        }
        cikti.write_all(&yanit)?;
        cikti.flush()?;
    }
}

/// Bir kareyi yardımcıya çözdürür. Yardımcıya güvenilmez: boyutlar burada sınanır.
/// `None`: görüntü çıkmadı, anahtar kare gerekir. Hata: yardımcı bozuldu, yeniden başlat.
pub fn coz(girdi: &mut impl Write, cikti: &mut impl Read, h264: &[u8], i420: &mut Vec<u8>) -> Result<Option<(u32, u32)>> {
    girdi.write_all(&(h264.len() as u32).to_le_bytes())?;
    girdi.write_all(h264)?;
    girdi.flush()?;
    let mut b = [0; 4];
    cikti.read_exact(&mut b)?;
    let (en, boy) = (u16::from_le_bytes([b[0], b[1]]) as usize, u16::from_le_bytes([b[2], b[3]]) as usize);
    if en == 0 || boy == 0 {
        return Ok(None);
    }
    ensure!(en <= AZAMI_EN && boy <= AZAMI_BOY && en % 2 == 0 && boy % 2 == 0, "geçersiz görüntü boyutu {en}x{boy}");
    i420.resize(en * boy * 3 / 2, 0);
    cikti.read_exact(i420)?;
    Ok(Some((en as u32, boy as u32)))
}

/// Sınırlı aralıklı BT.601 I420 → BGRA (kodlayıcının dönüşümünün tersi).
pub fn bgra(i420: &[u8], (en, boy): (u32, u32), hedef: &mut Vec<u8>) {
    let (en, boy) = (en as usize, boy as usize);
    assert_eq!(i420.len(), en * boy * 3 / 2);
    let (y, uv) = i420.split_at(en * boy);
    let (u, v) = uv.split_at(en * boy / 4);
    hedef.resize(en * boy * 4, 255);
    for (n, (satir, ys)) in hedef.chunks_exact_mut(en * 4).zip(y.chunks_exact(en)).enumerate() {
        let k = n / 2 * (en / 2);
        let renk = u[k..k + en / 2].iter().zip(&v[k..k + en / 2]);
        for ((p, y2), (u, v)) in satir.chunks_exact_mut(8).zip(ys.chunks_exact(2)).zip(renk) {
            let (u, v) = (*u as i32 - 128, *v as i32 - 128);
            let (b, g, r) = (516 * u + 128, -100 * u - 208 * v + 128, 409 * v + 128);
            for (p, y) in p.chunks_exact_mut(4).zip(y2) {
                let y = 298 * (*y as i32 - 16);
                p[0] = ((y + b) >> 8).clamp(0, 255) as u8;
                p[1] = ((y + g) >> 8).clamp(0, 255) as u8;
                p[2] = ((y + r) >> 8).clamp(0, 255) as u8;
                p[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kodlayici;

    fn cerceve(p: &[u8]) -> Vec<u8> {
        [&(p.len() as u32).to_le_bytes()[..], p].concat()
    }

    #[test]
    fn kodla_ve_coz() {
        let boyut = (320, 180);
        // Dört renkli bölge; renk dönüşümünün iki yönde uyuştuğunu gösterir.
        let renk = [[20u8, 30, 200, 255], [200, 40, 20, 255], [30, 180, 30, 255], [240, 240, 240, 255]];
        let resim: Vec<u8> = (0..boyut.0 * boyut.1).flat_map(|i| renk[(i % 320 / 160 + i / 320 / 90 * 2) as usize]).collect();
        let mut k = Kodlayici::yeni(boyut, 2_000_000).unwrap();
        let ilk = k.kodla(&resim, false).unwrap().unwrap();
        assert!(ilk.anahtar && ilk.boyut == boyut);
        let ilk = ilk.veri;
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(k.kodla(&resim, true).unwrap().unwrap().anahtar, "istenen anahtar kare üretilmedi");

        // Bozuk veri yardımcıyı düşürmemeli, sonraki sağlam kare çözülmeli.
        let istek = [cerceve(&[7; 100]), cerceve(&[]), cerceve(&ilk)].concat();
        let mut yanit = Vec::new();
        calistir(&istek[..], &mut yanit).unwrap();
        let mut oku = &yanit[..];
        let mut i420 = Vec::new();
        for _ in 0..2 {
            assert_eq!(coz(&mut Vec::new(), &mut oku, &[], &mut i420).unwrap(), None);
        }
        assert_eq!(coz(&mut Vec::new(), &mut oku, &[], &mut i420).unwrap(), Some(boyut));
        let mut cikti = Vec::new();
        bgra(&i420, boyut, &mut cikti);
        for (x, y) in [(80, 45), (240, 45), (80, 135), (240, 135)] {
            let i = (y * 320 + x) * 4;
            for c in 0..3 {
                assert!(resim[i + c].abs_diff(cikti[i + c]) <= 8, "({x},{y}) {:?} {:?}", &resim[i..i + 4], &cikti[i..i + 4]);
            }
        }
    }

    #[test]
    fn yalan_boyut_reddedilir() {
        let mut y = Vec::new();
        for b in [[0xFF; 4], [0, 32, 0, 32], [3, 0, 2, 0]] {
            assert!(coz(&mut Vec::new(), &mut &b[..], &[], &mut y).is_err());
        }
    }
}
