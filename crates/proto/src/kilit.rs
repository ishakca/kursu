//! Kilidin kalıcı durumu ve öğretmenin tuş kombinasyonu. Kilit yalnızca öğretmenin isteğiyle ya da
//! kombinasyonla açılır; bağlantı kopması, çökme ve yeniden başlatma onu kaldırmaz.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Bu kadar yanlış denemeden sonra kombinasyon bir süre dinlenmez.
const DENEME: u32 = 5;
const ILK_BEKLEME: Duration = Duration::from_secs(30);
const AZAMI_BEKLEME: Duration = Duration::from_secs(300);

/// Öğretmenin bir kilitleme isteği.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kilit {
    /// Her istekte yeni ve rastgele. Kombinasyonla açılan kilidin bağlantı dönünce geri gelmemesini,
    /// sonradan istenen yeni kilidin ise uygulanmasını sağlar.
    pub no: u64,
    pub metin: String,
}

/// Servis bunu korumalı klasöre yazar; ajan da aynı kuralı uygular.
#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KilitDurumu {
    pub kilit: Option<Kilit>,
    pub tuslar: Vec<u8>,
    /// Kombinasyonla açılan son kilit.
    acilan: Option<u64>,
}

impl KilitDurumu {
    /// İstenen kilit daha önce kombinasyonla açıldıysa uygulanmaz ve numarası döner.
    pub fn iste(&mut self, kilit: Option<Kilit>, tuslar: Vec<u8>) -> Option<u64> {
        let acilmis = kilit.as_ref().map(|k| k.no).filter(|n| Some(*n) == self.acilan);
        self.kilit = kilit.filter(|_| acilmis.is_none());
        self.tuslar = tuslar;
        acilmis
    }

    /// Kombinasyona basıldı. Bu arada yeni bir kilit istendiyse o kalır.
    pub fn ac(&mut self, no: u64) {
        self.acilan = Some(no);
        self.kilit.take_if(|k| k.no == no);
    }
}

/// Kombinasyonun deneme yanılmayla bulunmasını yavaşlatır.
#[derive(Default)]
pub struct Kombinasyon {
    yanlis: u32,
    kapali: Duration,
}

impl Kombinasyon {
    /// Yeni bir tuşa her basılışta, o anda basılı tuşların tamamıyla çağrılır. Fazladan basılı tuş
    /// kabul edilmez; yoksa bütün klavyeye bastırmak kilidi açardı.
    pub fn dene(&mut self, tuslar: &[u8], basili: &[u8], simdi: Duration) -> bool {
        if simdi < self.kapali || tuslar.is_empty() || basili.len() != tuslar.len() {
            return false;
        }
        if tuslar.iter().all(|t| basili.contains(t)) {
            self.yanlis = 0;
            return true;
        }
        self.yanlis += 1;
        if self.yanlis.is_multiple_of(DENEME) {
            let kat = 1 << (self.yanlis / DENEME - 1).min(4);
            self.kapali = simdi + (ILK_BEKLEME * kat).min(AZAMI_BEKLEME);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kilit(no: u64) -> Option<Kilit> {
        Some(Kilit { no, metin: "x".into() })
    }

    #[test]
    fn kombinasyonla_acilan_kilit_geri_gelmez_yenisi_gelir() {
        let mut d = KilitDurumu::default();
        assert_eq!(d.iste(kilit(1), vec![1, 2, 3]), None);
        assert!(d.kilit.is_some());
        d.ac(1);
        assert!(d.kilit.is_none());
        // Bilgisayar yeniden başlasa ve öğretmen aynı isteği yinelese de.
        let mut d: KilitDurumu = crate::tel::coz(&crate::tel::kodla(&d).unwrap()).unwrap();
        assert_eq!(d.iste(kilit(1), vec![]), Some(1));
        assert!(d.kilit.is_none());
        assert_eq!(d.iste(kilit(2), vec![]), None);
        assert!(d.kilit.is_some());
        // Eski kilit için geç gelen açma, yeni kilidi kaldırmaz.
        d.ac(1);
        assert!(d.kilit.is_some());
        d.iste(None, vec![]);
        assert!(d.kilit.is_none());
    }

    #[test]
    fn kombinasyon_tam_eslesir_ve_deneme_sinirlidir() {
        let sn = Duration::from_secs;
        let (t, mut k) = ([29, 56, 37], Kombinasyon::default());
        assert!(!k.dene(&[], &[], sn(0)), "ayarlanmamış kombinasyon hiçbir şeyi açmaz");
        assert!(!k.dene(&t, &[29, 56], sn(0)));
        assert!(!k.dene(&t, &[29, 56, 37, 38], sn(0)), "fazladan tuş");
        assert!(k.dene(&t, &[37, 29, 56], sn(0)));
        for i in 0..5 {
            assert!(!k.dene(&t, &[29, 56, i], sn(1)));
        }
        assert!(!k.dene(&t, &t, sn(30)), "beklerken doğrusu da kabul edilmez");
        assert!(k.dene(&t, &t, sn(31)));
        // Bekleme uzar ama sınırsız büyümez.
        let mut simdi = sn(1000);
        for _ in 0..50 {
            k.dene(&t, &[1, 2, 3], simdi);
            simdi = simdi.max(k.kapali);
        }
        for _ in 0..5 {
            k.dene(&t, &[1, 2, 3], simdi);
        }
        assert_eq!(k.kapali, simdi + AZAMI_BEKLEME);
    }
}
