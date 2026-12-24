//! Görüntü ölçekleme ve kodlama. Bütün görüntüler sıkı dizilmiş BGRA'dır.

pub mod cozucu;

use anyhow::{Context, Result};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images::Image, images::ImageRef};
use openh264::{OpenH264API, Timestamp};
use openh264::encoder::*;
use openh264::formats::{BgraSliceU8, YUVBuffer};
use std::time::{Duration, Instant};

/// Oranı bozmadan `(azami_en, azami_boy)` içine sığan çift sayılı boyut. Büyütmez.
pub fn sigdir((en, boy): (u32, u32), (azami_en, azami_boy): (u32, u32)) -> (u32, u32) {
    let o = (azami_en as f64 / en as f64).min(azami_boy as f64 / boy as f64).min(1.0);
    let c = |n: u32| ((n as f64 * o).round() as u32 & !1).max(16);
    (c(en), c(boy))
}

#[derive(Default)]
pub struct Olcekleyici {
    r: Resizer,
    cikti: Vec<u8>,
}

impl Olcekleyici {
    /// Boyut aynıysa kopyalamadan girdiyi döndürür.
    pub fn olcekle<'a>(&'a mut self, bgra: &'a [u8], (en, boy): (u32, u32), (hen, hboy): (u32, u32)) -> Result<&'a [u8]> {
        if (en, boy) == (hen, hboy) {
            return Ok(bgra);
        }
        self.cikti.resize((hen * hboy * 4) as usize, 0);
        let kaynak = ImageRef::new(en, boy, bgra, PixelType::U8x4)?;
        let mut hedef = Image::from_slice_u8(hen, hboy, &mut self.cikti, PixelType::U8x4)?;
        // Kutu süzgeci küçültmede yazıları okunur tutar ve en ucuzudur.
        let secenek = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Box)).use_alpha(false);
        self.r.resize(&kaynak, &mut hedef, &secenek)?;
        Ok(&self.cikti)
    }

    /// Görüntünün `kesit` (x, y, en, boy) bölgesini aynı boyuta büyütür.
    pub fn buyut<'a>(&'a mut self, bgra: &[u8], (en, boy): (u32, u32), (x, y, ken, kboy): (f64, f64, f64, f64)) -> Result<&'a [u8]> {
        self.cikti.resize((en * boy * 4) as usize, 0);
        let kaynak = ImageRef::new(en, boy, bgra, PixelType::U8x4)?;
        let mut hedef = Image::from_slice_u8(en, boy, &mut self.cikti, PixelType::U8x4)?;
        let secenek = ResizeOptions::new().crop(x, y, ken, kboy).resize_alg(ResizeAlg::Interpolation(FilterType::Bilinear)).use_alpha(false);
        self.r.resize(&kaynak, &mut hedef, &secenek)?;
        Ok(&self.cikti)
    }
}

pub fn jpeg(bgra: &[u8], (en, boy): (u32, u32), kalite: u8) -> Result<Vec<u8>> {
    let mut v = Vec::with_capacity(bgra.len() / 20);
    let mut k = jpeg_encoder::Encoder::new(&mut v, kalite);
    k.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    k.encode(bgra, en.try_into()?, boy.try_into()?, jpeg_encoder::ColorType::Bgra)?;
    Ok(v)
}

/// Kodlama bu süreyi aşarsa (saniyede 10 karenin altı) çözünürlük düşürülür.
const AZAMI_KODLAMA: Duration = Duration::from_millis(100);
const BASAMAKLAR: [(u32, u32); 4] = [(1920, 1080), (1600, 900), (1280, 720), (960, 540)];

/// H.264 kodlayıcı (openh264, işlemcide). Bilgisayar yetişemezse çözünürlüğü kendisi düşürür.
///
/// shortcut: donanım kodlayıcı yok; eski işlemcide hareketli görüntü 720p'ye iner. Okullarda
/// bu yetmezse Windows'ta Media Foundation kodlayıcısı eklenmeli.
pub struct Kodlayici {
    k: Encoder,
    yuv: YUVBuffer,
    olcek: Olcekleyici,
    kaynak: (u32, u32),
    boyut: (u32, u32),
    basamak: usize,
    film: bool,
    bps: u32,
    acilis: Instant,
    ortalama: Duration,
}

pub struct Kodlanan {
    pub anahtar: bool,
    pub boyut: (u32, u32),
    pub veri: Vec<u8>,
}

impl Kodlayici {
    pub fn yeni(kaynak: (u32, u32), bps: u32) -> Result<Self> {
        Self::basamakla(kaynak, bps, 0, false)
    }

    fn basamakla(kaynak: (u32, u32), bps: u32, basamak: usize, film: bool) -> Result<Self> {
        let boyut = sigdir(kaynak, BASAMAKLAR[basamak]);
        let ayar = EncoderConfig::new()
            .bitrate(BitRate::from_bps(bps))
            // Denetimde 30 kare beslenince de yetiyor; 30 yazılırsa yayında (15 kare) boşluklar uzuyor.
            .max_frame_rate(FrameRate::from_hz(15.0))
            // Ekran ayarı yazıda az veri harcar. NASM'sız derlemede video ve oyunda 10 kat
            // yavaşlar (1080p'de 600 ms'ye karşı 60 ms); NASM ile ikisi de 20 ms'nin altında.
            .usage_type(if film { UsageType::CameraVideoRealTime } else { UsageType::ScreenContentRealTime })
            .complexity(Complexity::Low)
            .rate_control_mode(RateControlMode::Bitrate)
            .skip_frames(true)
            // Ekran içeriğinde desteklenmiyor; açık kalırsa her açılışta uyarı basar.
            .adaptive_quantization(false)
            .background_detection(false)
            // Anahtar kare yalnızca istenince: düzenli üretilirse bant genişliği dalgalanır.
            .intra_frame_period(IntraFramePeriod::from_num_frames(0))
            // Üst sınır 51 kalır (kodlayıcı ekran ayarında kendisi 35'e indirir). Alt sınır verilmezse
            // 26 olur ve ağ boşken bile harflerin çevresinde leke kalır (35 dB yerine 38 dB).
            .qp(QpRange::new(12, 51))
            .vui(VuiConfig::bt601())
            .num_threads(1);
        let k = Encoder::with_api_config(OpenH264API::from_source(), ayar).context("H.264 kodlayıcı açılamadı")?;
        let yuv = YUVBuffer::new(boyut.0 as usize, boyut.1 as usize);
        Ok(Self { k, yuv, olcek: Olcekleyici::default(), kaynak, boyut, basamak, film, bps, acilis: Instant::now(), ortalama: Duration::ZERO })
    }

    /// Kodlayıcı yeniden açılmaz: her hız değişiminde büyük bir anahtar kare gitmesi, zaten
    /// zorlanan ağı tıkardı.
    pub fn hiz_degistir(&mut self, bps: u32) -> Result<()> {
        use openh264_sys2::{ENCODER_OPTION_BITRATE, ENCODER_OPTION_MAX_BITRATE, SPATIAL_LAYER_ALL, TagBitrateInfo};
        let mut b = TagBitrateInfo { iLayer: SPATIAL_LAYER_ALL, iBitrate: bps.try_into()? };
        // Üst sınır hızın altında kalamaz: artarken önce sınır, azalırken önce hız.
        let mut sira = [ENCODER_OPTION_MAX_BITRATE, ENCODER_OPTION_BITRATE];
        if bps < self.bps {
            sira.reverse();
        }
        // Kodlayıcı değeri çağrı sırasında okur, göstericiyi saklamaz.
        if sira.into_iter().all(|s| unsafe { self.k.raw_api().set_option(s, (&raw mut b).cast()) } == 0) {
            self.bps = bps;
        } else {
            // Henüz kare kodlanmadıysa ayar kabul edilmez.
            *self = Self::basamakla(self.kaynak, bps, self.basamak, self.film)?;
        }
        Ok(())
    }

    pub fn bps(&self) -> u32 {
        self.bps
    }

    pub fn kaynak(&self) -> (u32, u32) {
        self.kaynak
    }

    /// `None`: bit hızını tutturmak için kare atlandı; görüntü sonra yeniden verilmelidir.
    pub fn kodla(&mut self, bgra: &[u8], anahtar: bool) -> Result<Option<Kodlanan>> {
        let t = Instant::now();
        let resim = self.olcek.olcekle(bgra, self.kaynak, self.boyut)?;
        self.yuv.read_bgra8(BgraSliceU8::new(resim, (self.boyut.0 as usize, self.boyut.1 as usize)));
        if anahtar {
            self.k.force_intra_frame();
        }
        // Zaman damgası olmadan bit hızı denetimi şaşar ve karelerin çoğu atlanır.
        let b = self.k.encode_at(&self.yuv, Timestamp::from_millis(self.acilis.elapsed().as_millis() as u64))?;
        let veri = b.to_vec();
        let k = Kodlanan { anahtar: b.frame_type() == FrameType::IDR, boyut: self.boyut, veri };
        if k.veri.is_empty() {
            return Ok(None);
        }
        self.ortalama = (self.ortalama * 7 + t.elapsed()) / 8;
        if self.ortalama > AZAMI_KODLAMA && (!self.film || self.basamak + 1 < BASAMAKLAR.len()) {
            // Önce film ayarı denenir, yetmezse çözünürlük düşer. Yeni kodlayıcının ilk karesi
            // kendiliğinden anahtardır.
            *self = Self::basamakla(self.kaynak, self.bps, self.basamak + self.film as usize, true)?;
        }
        Ok(Some(k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boyutlar() {
        assert_eq!(sigdir((1920, 1080), (320, 180)), (320, 180));
        assert_eq!(sigdir((1366, 768), (1920, 1080)), (1366, 768));
        assert_eq!(sigdir((1080, 1920), (320, 180)), (100, 180));
        assert_eq!(sigdir((1365, 767), (4000, 4000)), (1364, 766));
    }

    #[test]
    fn yavaslayinca_once_film_sonra_boyut() {
        let mut k = Kodlayici::yeni((1920, 1080), 4_000_000).unwrap();
        let kare = vec![90; 1920 * 1080 * 4];
        let mut gorulen = vec![];
        for _ in 0..=BASAMAKLAR.len() {
            k.ortalama = AZAMI_KODLAMA * 10;
            let c = k.kodla(&kare, false).unwrap().unwrap();
            assert!(c.anahtar, "her geçiş anahtar kareyle başlamalı");
            gorulen.push((k.film, k.basamak));
        }
        assert_eq!(gorulen[..2], [(true, 0), (true, 1)]);
        assert_eq!(gorulen.last(), Some(&(true, BASAMAKLAR.len() - 1)));
    }

    #[test]
    fn hiz_degisince_ogrenilen_ayar_kalir() {
        let mut k = Kodlayici::basamakla((1920, 1080), 4_000_000, 2, true).unwrap();
        k.hiz_degistir(1_000_000).unwrap();
        assert_eq!((k.bps(), k.boyut, k.film), (1_000_000, (1280, 720), true));
        // Sürerken: yeni anahtar kare çıkmaz ve hız gerçekten düşer.
        let mut k = Kodlayici::yeni((640, 360), 4_000_000).unwrap();
        // Ekranın yalnızca bir şeridi değişir: hepsi değişse sahne değişimi sayılıp anahtar kare çıkardı.
        let mut x = 1u32;
        let mut boyut = |k: &mut Kodlayici| {
            (0..20).fold((0, 0), |(boy, anahtar), _| {
                let g: Vec<u8> = (0..640 * 360).flat_map(|i| { if i % 640 >= 100 { return [200; 4]; } x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x | 0xFF00_0000).to_le_bytes() }).collect();
                std::thread::sleep(Duration::from_millis(30));
                k.kodla(&g, false).unwrap().map_or((boy, anahtar), |c| (boy + c.veri.len(), anahtar + c.anahtar as u32))
            })
        };
        boyut(&mut k);
        let hizli = boyut(&mut k);
        k.hiz_degistir(500_000).unwrap();
        let yavas = boyut(&mut k);
        assert_eq!((hizli.1, yavas.1), (0, 0));
        assert!(yavas.0 * 2 < hizli.0, "{hizli:?} {yavas:?}");
    }

    #[test]
    fn buyutec_dogru_bolgeyi_gosterir() {
        // Sağ alt çeyrek beyaz, gerisi siyah.
        let g: Vec<u8> = (0..64 * 32u32).flat_map(|i| [if i % 64 >= 32 && i / 64 >= 16 { 255u8 } else { 0 }; 4]).collect();
        let mut o = Olcekleyici::default();
        assert!(o.buyut(&g, (64, 32), (33.0, 17.0, 31.0, 15.0)).unwrap().iter().all(|b| *b == 255));
        assert!(o.buyut(&g, (64, 32), (0.0, 0.0, 31.0, 15.0)).unwrap().iter().all(|b| *b == 0));
    }

    #[test]
    fn jpeg_gecerli() {
        let mut o = Olcekleyici::default();
        let k = o.olcekle(&[200; 640 * 360 * 4], (640, 360), (320, 180)).unwrap();
        assert!(k.iter().all(|b| *b == 200));
        let j = jpeg(k, (320, 180), 60).unwrap();
        assert_eq!((&j[..2], &j[j.len() - 2..]), (&[0xFF, 0xD8][..], &[0xFF, 0xD9][..]));
    }
}
