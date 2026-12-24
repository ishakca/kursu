//! Ders sırasında kablosuzun kapatılmasına karşı nöbet.
//!
//! Yalnızca ders sürerken çalışır: öğretmen konsolu kapatınca ya da öğretmenle son temastan
//! iki saat sonra durur. Öğrenci evde kablosuzunu istediği gibi kapatabilir.

use platform::kablosuz::{Ag, Kablosuz};
use platform::{gunluk, guvenli_yaz};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;

const DOSYA: &str = "kablosuz.json";
const DERS: u64 = 2 * 3600;
const TUR: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Ders {
    /// Öğretmene kablosuzdan bağlanıldıysa o ağ ve son temasın saati.
    ag: Option<(Ag, u64)>,
    bagli: bool,
}

pub struct Nobet {
    yol: PathBuf,
    ders: Mutex<Ders>,
    /// Kablosuz geri geldi: yeniden bağlanmak için beklemeye gerek yok.
    pub uyan: Notify,
}

fn saat() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |s| s.as_secs())
}

impl Nobet {
    pub fn baslat(klasor: &std::path::Path) -> Arc<Self> {
        let yol = klasor.join(DOSYA);
        let ag = std::fs::read(&yol).ok().and_then(|v| serde_json::from_slice::<(String, Option<String>, u64)>(&v).ok());
        let n = Arc::new(Self { yol, ders: Mutex::new(Ders { ag: ag.map(|(ad, xml, son)| (Ag { ad, xml }, son)), bagli: false }), uyan: Notify::new() });
        let zayif = Arc::downgrade(&n);
        std::thread::spawn(move || dongu(&zayif));
        n
    }

    fn yaz(&self, ag: &Option<(Ag, u64)>) {
        let r = match ag {
            Some((a, son)) => serde_json::to_vec(&(&a.ad, &a.xml, son)).map_err(Into::into).and_then(|v| guvenli_yaz(&self.yol, &v)),
            None => std::fs::remove_file(&self.yol).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(Into::into),
        };
        if let Err(e) = r {
            gunluk!("kablosuz bilgisi yazılamadı: {e:#}");
        }
    }

    pub fn baglandi(&self, ogretmen: IpAddr) {
        let ag = match ogretmen {
            IpAddr::V4(a) => Kablosuz::ac().and_then(|k| k.yol(a)),
            IpAddr::V6(_) => None,
        };
        let mut d = self.ders.lock().unwrap();
        *d = Ders { ag: ag.map(|a| (a, saat())), bagli: true };
        self.yaz(&d.ag);
    }

    /// `bitti`: öğretmen konsolu bilerek kapattı.
    pub fn koptu(&self, bitti: bool) {
        let mut d = self.ders.lock().unwrap();
        d.bagli = false;
        if bitti {
            d.ag = None;
        } else if let Some(a) = &mut d.ag {
            a.1 = saat();
        }
        self.yaz(&d.ag);
    }

    /// Ders sürüyorsa korunacak ağ ve öğretmene bağlı olup olmadığı.
    fn korunan(&self) -> Option<(Ag, bool)> {
        let mut d = self.ders.lock().unwrap();
        let (bagli, simdi) = (d.bagli, saat());
        let (ag, son) = d.ag.as_mut()?;
        // Bağlıyken yeniden başlatılırsa son temas eski görünmesin.
        let yenile = bagli && simdi.abs_diff(*son) > 300;
        if yenile {
            *son = simdi;
        }
        // Saat geri veya ileri atlamışsa da ders bitmiş sayılır.
        let sonuc = (bagli || simdi.abs_diff(*son) < DERS).then(|| (ag.clone(), bagli));
        if yenile {
            self.yaz(&d.ag);
        }
        sonuc
    }
}

fn dongu(n: &Weak<Nobet>) {
    let mut k: Option<Kablosuz> = None;
    let mut vardi = true;
    for tur in 1u32.. {
        std::thread::sleep(TUR);
        let Some(n) = n.upgrade() else { return };
        let Some((ag, bagli)) = n.korunan() else {
            // Tutamaç kapanınca gecikme ayarı da eski haline döner; pil boşuna harcanmaz.
            k = None;
            continue;
        };
        if k.as_ref().is_none_or(|k| !k.saglam()) {
            k = Kablosuz::ac();
        }
        let Some(k) = &k else { continue };
        if let Some(ne) = k.geri_getir(&ag, !bagli, tur.is_multiple_of(8)) {
            gunluk!("{ne}");
        }
        let var = k.bagli_mi(&ag);
        if var {
            k.hizlandir(true);
            if !vardi {
                n.uyan.notify_one();
            }
        }
        vardi = var;
    }
}

#[test]
fn yalniz_ders_surerken_korur() {
    let k = std::env::temp_dir().join(format!("sinif-kablosuz-{}", std::process::id()));
    std::fs::create_dir_all(&k).unwrap();
    let ag = |son| Some((Ag { ad: "okul".into(), xml: None }, son));
    let n = Nobet { yol: k.join(DOSYA), ders: Mutex::default(), uyan: Notify::new() };
    assert!(n.korunan().is_none());
    n.ders.lock().unwrap().ag = ag(saat() - 60);
    assert!(n.korunan().is_some_and(|a| !a.1));
    n.koptu(false);
    assert!(Nobet::baslat(&k).korunan().is_some(), "yeniden başlatınca unutulmamalı");
    n.ders.lock().unwrap().ag = ag(saat() - DERS - 1);
    assert!(n.korunan().is_none(), "ders çoktan bitti");
    n.ders.lock().unwrap().bagli = true;
    assert!(n.korunan().is_some_and(|a| a.1), "uzun derste korunmalı");
    n.koptu(true);
    assert!(n.korunan().is_none() && !k.join(DOSYA).exists());
    std::fs::remove_dir_all(&k).unwrap();
}
