//! Kurulu sistemdeki klasörler ve izinleri.

use super::genis;
use super::masaustu::Izin;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT, SetNamedSecurityInfoW};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::core::PCWSTR;

fn ortam(ad: &str, yoksa: &str) -> PathBuf {
    std::env::var_os(ad).map_or_else(|| yoksa.into(), PathBuf::from)
}

/// `(özel, gelen dosyalar)`. Gelenler herkesin masaüstünde görünür.
pub fn klasorler() -> (PathBuf, PathBuf) {
    (ortam("ProgramData", r"C:\ProgramData").join("SinifYonetim"), ortam("PUBLIC", r"C:\Users\Public").join("Desktop").join("Sınıf Dosyaları"))
}

/// Klasör SYSTEM veya Yöneticiler'e ait, gerçek (bağlantı olmayan) bir klasör mü?
fn guvenilir(yol: &Path) -> Result<bool> {
    // Bağlantıyı izlemez: Windows'ta junction da `is_symlink` sayılır.
    if !std::fs::symlink_metadata(yol)?.is_dir() {
        return Ok(false);
    }
    let ad = genis(&yol.to_string_lossy());
    let (mut sahip, mut sd) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    unsafe {
        GetNamedSecurityInfoW(PCWSTR(ad.as_ptr()), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut sahip), None, None, None, &mut sd).ok()?;
        let r = [WinLocalSystemSid, WinBuiltinAdministratorsSid].into_iter().any(|t| IsWellKnownSid(sahip, t).as_bool());
        LocalFree(Some(HLOCAL(sd.0)));
        Ok(r)
    }
}

/// Klasörü verilen izinlerle hazırlar. Öğrenciler `ProgramData` altında klasör açabildiği için,
/// kurulumdan önce aynı adla açılmış yabancı bir klasör veya bağlantı kullanılmaz; kenara alınır.
/// Yoksa klasörün sahibi sınıf anahtarını değiştirip kendi "öğretmenini" tanıtabilirdi.
fn klasor_hazirla(yol: &Path, sddl: &str) -> Result<()> {
    if yol.symlink_metadata().is_ok() {
        if guvenilir(yol)? {
            return izin_ver(yol, sddl);
        }
        let ad = yol.file_name().unwrap_or_default().to_string_lossy();
        let yedek = (1..).map(|n| yol.with_file_name(format!("{ad}.yabanci-{n}"))).find(|y| y.symlink_metadata().is_err()).unwrap();
        std::fs::rename(yol, &yedek).with_context(|| format!("yabancı klasör kenara alınamadı: {}", yol.display()))?;
    }
    if let Some(ust) = yol.parent() {
        std::fs::create_dir_all(ust)?;
    }
    // İzin, klasörle aynı anda verilir; araya girilirse "zaten var" hatasıyla durur.
    let izin = Izin::yeni(sddl)?;
    let ad = genis(&yol.to_string_lossy());
    unsafe { CreateDirectoryW(PCWSTR(ad.as_ptr()), Some(&izin.oznitelik)) }.with_context(|| format!("klasör açılamadı: {}", yol.display()))
}

fn izin_ver(yol: &Path, sddl: &str) -> Result<()> {
    let izin = Izin::yeni(sddl)?;
    let ad = genis(&yol.to_string_lossy());
    let (mut var, mut sil, mut acl) = (Default::default(), Default::default(), std::ptr::null_mut());
    unsafe {
        GetSecurityDescriptorDacl(PSECURITY_DESCRIPTOR(izin.oznitelik.lpSecurityDescriptor), &mut var, &mut acl, &mut sil)?;
        SetNamedSecurityInfoW(PCWSTR(ad.as_ptr()), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, None, None, Some(acl), None).ok()?;
    }
    Ok(())
}

/// Klasörün bulunduğu diskte kullanıcının kullanabileceği boş alan (bayt).
pub fn bos_alan(klasor: &Path) -> Result<u64> {
    let mut n = 0;
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&windows::core::HSTRING::from(klasor), Some(&mut n), None, None) }.context("boş disk alanı okunamadı")?;
    Ok(n)
}

/// SY: SYSTEM, BA: Yöneticiler, BU: Kullanıcılar (yalnızca okuma).
pub fn klasorleri_hazirla() -> Result<()> {
    let (ozel, gelen) = klasorler();
    klasor_hazirla(&ozel, "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")?;
    klasor_hazirla(&gelen, "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FRFX;;;BU)")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sıradan kullanıcının önceden açtığı bağlantı ve klasör kullanılmamalı, hedefine dokunulmamalı.
    #[test]
    fn yabanci_klasor_kenara_alinir() {
        let k = std::env::temp_dir().join(format!("sinif-klasor-{}", super::super::an().as_nanos()));
        let (hedef, yol) = (k.join("saldirgan"), k.join("SinifYonetim"));
        std::fs::create_dir_all(&hedef).unwrap();
        std::fs::write(hedef.join("kayit.json"), "sahte").unwrap();
        let c = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&yol).arg(&hedef).output().unwrap();
        assert!(c.status.success());
        // Sahip belirtilmez: testte yönetici değiliz. OW: klasörü açan.
        let izin = "D:P(A;OICI;FA;;;OW)";
        klasor_hazirla(&yol, izin).unwrap();
        assert!(!yol.symlink_metadata().unwrap().is_symlink());
        assert!(!yol.join("kayit.json").exists());
        assert!(hedef.join("kayit.json").exists());
        // Bağlantı değil ama sahibi öğrenci: o da kullanılmaz.
        std::fs::write(yol.join("kayit.json"), "sahte").unwrap();
        klasor_hazirla(&yol, izin).unwrap();
        assert!(!yol.join("kayit.json").exists());
        izin_ver(&yol, izin).unwrap();
        std::fs::remove_dir_all(&k).unwrap();
    }
}
