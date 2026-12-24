//! Chrome ve Edge'in site listeleri (`URLBlocklist`, `URLAllowlist` politikaları).
//!
//! Okulun kendi listeleri değişiklikten ÖNCE yedeklenir ve kısıtlama kalkınca aynen geri gelir;
//! servis yarıda kesilirse sonraki açılışında geri alır. İki tarayıcı da bu anahtarları izler.

use anyhow::Result;
use proto::kisit::Internet;
use windows_registry::{Key, LOCAL_MACHINE};

const YEDEK: &str = r"SOFTWARE\SinifYonetim\TarayiciYedek";
/// Yedek bitince yazılır; yoksa politikalara henüz dokunulmamıştır.
const TAMAM: &str = "tamam";
const LISTELER: [&str; 4] = [
    r"SOFTWARE\Policies\Google\Chrome\URLBlocklist",
    r"SOFTWARE\Policies\Google\Chrome\URLAllowlist",
    r"SOFTWARE\Policies\Microsoft\Edge\URLBlocklist",
    r"SOFTWARE\Policies\Microsoft\Edge\URLAllowlist",
];

fn kopyala(kaynak: &Key, hedef: &Key) -> Result<()> {
    for (ad, deger) in kaynak.values()? {
        hedef.set_value(ad, &deger)?;
    }
    Ok(())
}

fn sil(kok: &Key, yol: &str) -> Result<()> {
    if kok.open(yol).is_ok() {
        kok.remove_tree(yol)?;
    }
    Ok(())
}

fn yaz(kok: &Key, yol: &str, liste: &[String]) -> Result<()> {
    if liste.is_empty() {
        return sil(kok, yol);
    }
    let k = kok.create(yol)?;
    for (i, s) in liste.iter().enumerate() {
        k.set_string((i + 1).to_string(), s)?;
    }
    // Önce yazılır, sonra fazlası silinir: tarayıcı arada boş liste görmesin.
    let fazla: Vec<String> = k.values()?.map(|(ad, _)| ad).filter(|ad| !ad.parse::<usize>().is_ok_and(|n| (1..=liste.len()).contains(&n) && n.to_string() == *ad)).collect();
    for ad in fazla {
        k.remove_value(ad)?;
    }
    Ok(())
}

fn uygula_kok(kok: &Key, engelle: &[String], izin: Option<&[String]>) -> Result<()> {
    if !kok.open(YEDEK).is_ok_and(|y| y.get_u32(TAMAM).is_ok()) {
        sil(kok, YEDEK)?;
        let y = kok.create(YEDEK)?;
        for (i, yol) in LISTELER.iter().enumerate() {
            if let Ok(k) = kok.open(yol) {
                kopyala(&k, &y.create(i.to_string())?)?;
            }
        }
        y.set_u32(TAMAM, 1)?;
    }
    let y = kok.open(YEDEK)?;
    for (i, yol) in LISTELER.iter().enumerate() {
        let eski: Vec<String> = y.open(i.to_string()).and_then(|k| Ok(k.values()?.filter_map(|(_, d)| d.try_into().ok()).collect())).unwrap_or_default();
        let liste = match (i % 2, izin) {
            (0, _) => [engelle, &eski].concat(),
            (_, Some(izin)) => izin.to_vec(),
            // Öğretmenin yasakladığı site okulun izinlileri arasındaysa izin üstün gelirdi.
            _ => eski.into_iter().filter(|e| !engelle.iter().any(|s| e.to_ascii_lowercase().contains(s.as_str()))).collect(),
        };
        yaz(kok, yol, &liste)?;
    }
    Ok(())
}

fn geri_al_kok(kok: &Key) -> Result<()> {
    let Ok(y) = kok.open(YEDEK) else { return Ok(()) };
    if y.get_u32(TAMAM).is_ok() {
        for (i, yol) in LISTELER.iter().enumerate() {
            sil(kok, yol)?;
            if let Ok(e) = y.open(i.to_string()) {
                kopyala(&e, &kok.create(yol)?)?;
            }
        }
        // Yedek silinirken kesilirse yarım yedek, geri gelmiş listelerin yerine geçmesin.
        kok.create(YEDEK)?.remove_value(TAMAM)?;
    }
    sil(kok, YEDEK)
}

/// `Acik` ve `Kapali` site listesi istemez; önceki listeler geri alınır.
pub fn uygula(i: &Internet) -> Result<()> {
    match i {
        Internet::Acik | Internet::Kapali => geri_al(),
        Internet::Haric(s) => uygula_kok(LOCAL_MACHINE, s, None),
        Internet::Yalniz(s) => uygula_kok(LOCAL_MACHINE, &["http://*", "https://*", "ftp://*", "view-source:*"].map(String::from), Some(s)),
    }
}

pub fn geri_al() -> Result<()> {
    geri_al_kok(LOCAL_MACHINE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_registry::CURRENT_USER;

    /// Gerçek politikalara dokunmadan, geçici bir anahtar altında dener.
    #[test]
    fn listeleri_yazar_ve_okulunkileri_geri_getirir() {
        const T: &str = r"Software\SinifYonetimTarayiciTest";
        let _ = CURRENT_USER.remove_tree(T);
        let k = CURRENT_USER.create(T).unwrap();
        let l = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let oku = |i: usize| {
            let mut v: Vec<(String, String)> = k.open(LISTELER[i]).and_then(|k| Ok(k.values()?.map(|(a, d)| (a, d.try_into().unwrap())).collect())).unwrap_or_default();
            v.sort();
            v.into_iter().map(|(a, d)| format!("{a}={d}")).collect::<Vec<_>>()
        };
        let okul = k.create(LISTELER[0]).unwrap();
        okul.set_string("7", "kumar.example").unwrap();
        k.create(LISTELER[1]).unwrap().set_string("1", "Oyun.example/ders").unwrap();

        uygula_kok(&k, &l(&["*"]), Some(&l(&["eba.gov.tr", "tdk.gov.tr"]))).unwrap();
        assert_eq!((oku(0), oku(1)), (l(&["1=*", "2=kumar.example"]), l(&["1=eba.gov.tr", "2=tdk.gov.tr"])));
        assert_eq!((oku(2), oku(3)), (l(&["1=*"]), l(&["1=eba.gov.tr", "2=tdk.gov.tr"])));
        // Kural değişince okulun yedeği ezilmez, önceki izinliler kalmaz.
        uygula_kok(&k, &l(&["oyun.example"]), None).unwrap();
        assert_eq!((oku(0), oku(1), oku(3)), (l(&["1=oyun.example", "2=kumar.example"]), vec![], vec![]));
        geri_al_kok(&k).unwrap();
        assert_eq!((oku(0), oku(1), oku(2)), (l(&["7=kumar.example"]), l(&["1=Oyun.example/ders"]), vec![]));
        assert!(k.open(YEDEK).is_err() && k.open(LISTELER[2]).is_err());
        // Yedeklenirken ya da yedek silinirken kesildiyse politikalara dokunulmaz.
        k.create(YEDEK).unwrap().create("0").unwrap();
        geri_al_kok(&k).unwrap();
        assert_eq!(oku(0), l(&["7=kumar.example"]));
        CURRENT_USER.remove_tree(T).unwrap();
    }
}
