//! Ders sırasındaki kısıtlamalar: internet, programlar, USB bellek.

use crate::dogrula;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Internet {
    #[default]
    Acik,
    /// Yalnızca yerel ağ çalışır.
    Kapali,
    /// Yalnızca bu siteler ve alt alan adları.
    Yalniz(Vec<String>),
    /// Bu siteler ve alt alan adları dışında her yer.
    Haric(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kisit {
    pub internet: Internet,
    /// Adı bunlardan biriyle başlayan programlar kapatılır (`dogrula::uygulama`).
    pub uygulamalar: Vec<String>,
    /// USB bellek ve diskler açılamaz.
    pub usb: bool,
}

impl Internet {
    /// Açık sayfalar yeni kurala uymayı sürdürmez: YouTube gibi siteler sayfa değiştirmeden
    /// gezilir. Kural sıkılaşıyorsa tarayıcılar kapatılmalı, gevşiyorsa öğrenci bölünmemeli.
    pub fn tarayici_kapanmali(&self, eski: &Self) -> bool {
        let icinde = |a: &[String], b: &[String]| a.iter().all(|s| b.contains(s));
        match (eski, self) {
            (_, Self::Acik | Self::Kapali) => false,
            (Self::Yalniz(e), Self::Yalniz(y)) => !icinde(e, y),
            (Self::Haric(e), Self::Haric(y)) => !icinde(y, e),
            _ => true,
        }
    }
}

const AZAMI_SITE: usize = 200;
const AZAMI_UYGULAMA: usize = 50;

impl Kisit {
    /// Listeleri sadeleştirir (bkz. `dogrula`). Öğretmende de öğrencide de uygulanır.
    pub fn dogrula(self) -> Result<Self, String> {
        fn liste(l: Vec<String>, azami: usize, f: fn(&str) -> Result<String, String>) -> Result<Vec<String>, String> {
            let mut l = l.iter().map(|s| f(s)).collect::<Result<Vec<_>, _>>()?;
            l.sort();
            l.dedup();
            if l.len() > azami { Err(format!("liste çok uzun (en fazla {azami})")) } else { Ok(l) }
        }
        let internet = match self.internet {
            Internet::Yalniz(l) => Internet::Yalniz(liste(l, AZAMI_SITE, dogrula::site)?),
            Internet::Haric(l) => Internet::Haric(liste(l, AZAMI_SITE, dogrula::site)?),
            i => i,
        };
        if matches!(&internet, Internet::Yalniz(l) | Internet::Haric(l) if l.is_empty()) {
            return Err("en az bir site yazın".into());
        }
        Ok(Self { internet, uygulamalar: liste(self.uygulamalar, AZAMI_UYGULAMA, dogrula::uygulama)?, usb: self.usb })
    }
}

/// Kapatılırsa Windows oturumunu bozan süreçler; hiçbir listeyle kapatılamaz.
pub(crate) const KORUNAN: &[&str] = &[
    "ajan", "applicationframehost", "audiodg", "conhost", "csrss", "ctfmon", "dllhost", "dwm", "explorer", "fontdrvhost", "logonui", "lsass", "rundll32", "runtimebroker",
    "searchapp", "searchhost", "securityhealthsystray", "services", "servis", "shellexperiencehost", "sihost", "smartscreen", "smss", "startmenuexperiencehost", "svchost",
    "system", "taskhostw", "textinputhost", "userinit", "wininit", "winlogon",
];

// shortcut: yalnızca dosya adına bakılır; adı değiştirilen kopya yakalanmaz. Öğrenciler bunu
// yaparsa dosyanın sürüm bilgisindeki özgün ad da karşılaştırılmalı.
pub fn uygulama_engelli(dosya: &str, liste: &[String]) -> bool {
    let ad = dosya.to_lowercase();
    let ad = ad.strip_suffix(".exe").unwrap_or(&ad);
    !KORUNAN.contains(&ad) && liste.iter().any(|l| ad.starts_with(l.as_str()))
}

#[test]
fn tarayici_yalniz_sikilasinca_kapanir() {
    use Internet::*;
    let l = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let k = |eski: Internet, yeni: Internet| yeni.tarayici_kapanmali(&eski);
    assert!(k(Acik, Yalniz(l(&["a"]))) && k(Kapali, Haric(l(&["a"]))) && k(Haric(l(&["a"])), Yalniz(l(&["a"]))));
    assert!(!k(Yalniz(l(&["a"])), Yalniz(l(&["b", "a"]))) && k(Yalniz(l(&["a", "b"])), Yalniz(l(&["a"]))));
    assert!(!k(Haric(l(&["a", "b"])), Haric(l(&["a"]))) && k(Haric(l(&["a"])), Haric(l(&["a", "b"]))));
    assert!(!k(Yalniz(l(&["a"])), Acik) && !k(Acik, Kapali));
}

#[test]
fn listeler_sadelesir() {
    let l = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let k = |internet| Kisit { internet, uygulamalar: l(&["Steam.exe", "steam"]), usb: true }.dogrula();
    let r = k(Internet::Yalniz(l(&["https://www.eba.gov.tr/", "eba.gov.tr"]))).unwrap();
    assert_eq!((r.internet, r.uygulamalar, r.usb), (Internet::Yalniz(l(&["eba.gov.tr"])), l(&["steam"]), true));
    assert!(k(Internet::Haric(vec![])).is_err() && k(Internet::Yalniz(l(&["x"]))).is_err());
    assert!(k(Internet::Haric((0..201).map(|i| format!("s{i}.com")).collect())).is_err());
}

#[test]
fn engelli_uygulamalar() {
    let l = ["roblox".to_string(), "exp".into(), "steam".into()];
    for e in ["RobloxPlayerBeta.exe", "steam.exe", "STEAMWEBHELPER.EXE", "expanse.exe"] {
        assert!(uygulama_engelli(e, &l), "{e}");
    }
    for s in ["explorer.exe", "Explorer.EXE", "winword.exe", "upsteam.exe", ""] {
        assert!(!uygulama_engelli(s, &l), "{s}");
    }
}
