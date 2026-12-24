//! Kilit süresince Ctrl+Alt+Del ekranındaki kaçış yollarını gizleyen Windows politikaları.
//!
//! Eski değerler, değişiklikten ÖNCE diske yazılır. Elektrik kesilse bile servis sonraki
//! açılışta ya da o kullanıcının sonraki oturumunda geri alır.
//!
//! Öğrenci kendi kovanındaki anahtarı bağlantıyla HKLM'ye yönlendiremez: Windows, kullanıcı
//! kovanından makine kovanına giden bağlantıyı izlemez ve `Policies` ona salt okunurdur.

use anyhow::Result;
use windows_registry::{Key, LOCAL_MACHINE, USERS};

const YEDEK: &str = r"SOFTWARE\SinifYonetim\PolitikaYedek";
const SISTEM: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
const GEZGIN: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
/// Yedekte "bu değer önceden yoktu" işareti; politikalar yalnızca 0 veya 1 olur.
const YOKTU: u32 = u32::MAX;

const KULLANICI: &[(&str, &str)] =
    &[(SISTEM, "DisableTaskMgr"), (SISTEM, "DisableLockWorkstation"), (SISTEM, "DisableChangePassword"), (GEZGIN, "NoLogoff")];
const MAKINE: &[(&str, &str)] = &[(SISTEM, "HideFastUserSwitching")];
const MAKINE_YEDEGI: &str = "makine";

fn uygula_kok(kok: &Key, yedek_kok: &Key, yedek_adi: &str, degerler: &[(&str, &str)]) -> Result<()> {
    // Yedek zaten varsa önceki kilitten kalmadır; üzerine yazmak özgün değeri kaybettirir.
    if yedek_kok.open(format!(r"{YEDEK}\{yedek_adi}")).is_err() {
        let y = yedek_kok.create(format!(r"{YEDEK}\{yedek_adi}"))?;
        for (yol, ad) in degerler {
            y.set_u32(ad, kok.open(yol).and_then(|k| k.get_u32(ad)).unwrap_or(YOKTU))?;
        }
    }
    for (yol, ad) in degerler {
        kok.create(yol)?.set_u32(ad, 1)?;
    }
    Ok(())
}

fn geri_al_kok(kok: &Key, yedek_kok: &Key, yedek_adi: &str, degerler: &[(&str, &str)]) -> Result<()> {
    let Ok(y) = yedek_kok.open(format!(r"{YEDEK}\{yedek_adi}")) else { return Ok(()) };
    for (yol, ad) in degerler {
        // Yarım yazılmış yedekte olmayan değere dokunulmamıştır.
        let Ok(eski) = y.get_u32(ad) else { continue };
        let k = kok.create(yol)?;
        if eski == YOKTU {
            // Zaten silinmişse sorun değil.
            let _ = k.remove_value(ad);
        } else {
            k.set_u32(ad, eski)?;
        }
    }
    yedek_kok.open(YEDEK)?.remove_tree(yedek_adi)?;
    Ok(())
}

pub fn uygula(oturum: u32) -> Result<()> {
    if !super::oturum::sistem_mi() {
        return Ok(());
    }
    uygula_kok(LOCAL_MACHINE, LOCAL_MACHINE, MAKINE_YEDEGI, MAKINE)?;
    // Oturum açık değilse (giriş ekranı) kullanıcı politikası da gerekmez.
    if let Ok(sid) = super::oturum::kullanici_sid(oturum) {
        uygula_kok(&USERS.open(&sid)?, LOCAL_MACHINE, &sid, KULLANICI)?;
    }
    Ok(())
}

/// Bekleyen bütün geri almaları yapar. Kovanı yüklü olmayan (oturumu kapalı) kullanıcıların
/// yedeği kalır; servis her oturum açılışında bu işlevi yeniden çağırır.
pub fn geri_al() -> Result<()> {
    geri_al_kok(LOCAL_MACHINE, LOCAL_MACHINE, MAKINE_YEDEGI, MAKINE)?;
    let mut sonuc = Ok(());
    for sid in yedekler() {
        if let Ok(kovan) = USERS.options().read().write().open(&sid)
            && let Err(e) = geri_al_kok(&kovan, LOCAL_MACHINE, &sid, KULLANICI)
        {
            // Bir kullanıcının sorunu ötekileri kısıtlı bırakmasın.
            sonuc = Err(e.context(sid));
        }
    }
    sonuc
}

fn yedekler() -> Vec<String> {
    LOCAL_MACHINE.open(YEDEK).and_then(|y| Ok(y.keys()?.collect())).unwrap_or_default()
}

/// Program kaldırılırken: oturumu kapalı kullanıcıların kovanını geçici yükleyip geri alır,
/// çünkü sonraki oturumlarında bunu yapacak servis artık olmayacak. Yönetici ister.
pub fn hepsini_geri_al() -> Result<()> {
    let reg = |a: &[&str]| std::process::Command::new(super::oturum::sistem_klasoru().join("reg.exe")).args(a).output().is_ok_and(|c| c.status.success());
    let mut sonuc = super::tarayici::geri_al().and(geri_al());
    for sid in yedekler() {
        // Oturumu açık olanlara `geri_al` zaten baktı.
        if USERS.open(&sid).is_ok() {
            continue;
        }
        let profil = LOCAL_MACHINE.open(format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}")).and_then(|k| k.get_string("ProfileImagePath"));
        // Profili silinmiş kullanıcının geri alınacak ayarı da yoktur.
        let Ok(profil) = profil else { continue };
        let profil = profil.replace("%SystemDrive%", &std::env::var("SystemDrive").unwrap_or_default());
        // Ad kullanıcıya özel: biri bırakılamazsa ötekiler yine de yüklenebilsin.
        let gecici = format!("SinifYonetim-{sid}");
        let kovan = format!(r"HKU\{gecici}");
        if !reg(&["load", &kovan, &format!(r"{profil}\NTUSER.DAT")]) {
            sonuc = Err(anyhow::anyhow!("{profil}: kullanıcı ayarları açılamadı"));
            continue;
        }
        let r = USERS.options().read().write().open(&gecici).map_err(Into::into).and_then(|k| geri_al_kok(&k, LOCAL_MACHINE, &sid, KULLANICI));
        if r.is_err() {
            sonuc = r;
        }
        // Antivirüs kısa süre açık tutabilir. Bırakılmazsa kullanıcı geçici profille açılır.
        let birakildi = (0..25).any(|_| {
            let b = reg(&["unload", &kovan]);
            if !b {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            b
        });
        if !birakildi {
            sonuc = Err(anyhow::anyhow!("{profil}: ayarlar bırakılamadı, bilgisayarı yeniden başlatın"));
        }
    }
    if sonuc.is_ok() {
        let _ = LOCAL_MACHINE.remove_tree(r"SOFTWARE\SinifYonetim");
    }
    sonuc
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_registry::CURRENT_USER;

    /// Gerçek politikalara dokunmadan, geçici bir anahtar altında dener.
    #[test]
    fn uygular_ve_eskiye_doner() {
        const T: &str = r"Software\SinifYonetimTest";
        let _ = CURRENT_USER.remove_tree(T);
        let k = CURRENT_USER.create(T).unwrap();
        k.create(SISTEM).unwrap().set_u32("DisableTaskMgr", 0).unwrap();
        let oku = |yol: &str, ad: &str| k.open(yol).and_then(|k| k.get_u32(ad)).ok();

        uygula_kok(&k, &k, "x", KULLANICI).unwrap();
        assert_eq!(oku(SISTEM, "DisableTaskMgr"), Some(1));
        assert_eq!(oku(GEZGIN, "NoLogoff"), Some(1));
        // Çökme sonrası ikinci kilit özgün yedeği ezmemeli.
        uygula_kok(&k, &k, "x", KULLANICI).unwrap();
        geri_al_kok(&k, &k, "x", KULLANICI).unwrap();
        assert_eq!(oku(SISTEM, "DisableTaskMgr"), Some(0));
        assert_eq!(oku(SISTEM, "DisableLockWorkstation"), None);
        assert_eq!(oku(GEZGIN, "NoLogoff"), None);
        assert!(k.open(format!(r"{YEDEK}\x")).is_err());
        geri_al_kok(&k, &k, "x", KULLANICI).unwrap();
        CURRENT_USER.remove_tree(T).unwrap();
    }
}
