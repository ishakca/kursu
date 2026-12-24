//! Alıcı tarafında kare sırası denetimi: eksik kareden sonraki bağımlı kareler
//! çözücüye verilmez, yoksa sonraki anahtar kareye kadar bozuk görüntü çıkar.

use crate::{Kare, KareTuru};

#[derive(Debug, PartialEq, Eq)]
pub enum Karar {
    Goster,
    /// At; yeni bir anahtar kare iste.
    AnahtarIste,
    /// At; anahtar kare zaten istendi.
    Bekle,
}

#[derive(Debug, Default)]
pub struct Suzgec {
    /// Çözücünün durumunun geçerli olduğu son H.264 karesi.
    son: Option<u32>,
    istendi: bool,
}

impl Suzgec {
    pub fn bak(&mut self, kare: &Kare) -> Karar {
        if kare.tur == KareTuru::Jpeg {
            // Araya JPEG girdiyse kodlayıcı değişmiştir; sıradaki H.264 anahtar olmalı.
            self.son = None;
            self.istendi = false;
            return Karar::Goster;
        }
        if kare.anahtar || self.son.is_some_and(|s| s.wrapping_add(1) == kare.sira) {
            self.son = Some(kare.sira);
            self.istendi = false;
            return Karar::Goster;
        }
        self.son = None;
        if std::mem::replace(&mut self.istendi, true) { Karar::Bekle } else { Karar::AnahtarIste }
    }

    /// Çözücü hata verdi.
    pub fn bozuldu(&mut self) {
        self.son = None;
        self.istendi = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(sira: u32, anahtar: bool) -> Kare {
        Kare { tur: KareTuru::H264, anahtar, sira, en: 1, boy: 1, veri: vec![] }
    }

    #[test]
    fn bosluktan_sonra_anahtar_bekler() {
        let mut s = Suzgec::default();
        assert_eq!(s.bak(&h(5, false)), Karar::AnahtarIste);
        assert_eq!(s.bak(&h(6, false)), Karar::Bekle);
        assert_eq!(s.bak(&h(7, true)), Karar::Goster);
        assert_eq!(s.bak(&h(8, false)), Karar::Goster);
        assert_eq!(s.bak(&h(10, false)), Karar::AnahtarIste);
        assert_eq!(s.bak(&h(11, true)), Karar::Goster);
        s.bozuldu();
        assert_eq!(s.bak(&h(12, false)), Karar::AnahtarIste);
        let mut j = h(13, true);
        j.tur = KareTuru::Jpeg;
        assert_eq!(s.bak(&j), Karar::Goster);
        assert_eq!(s.bak(&h(u32::MAX, true)), Karar::Goster);
        assert_eq!(s.bak(&h(0, false)), Karar::Goster);
    }
}
