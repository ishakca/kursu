//! Windows masaüstü nesneleri (Default, Winlogon ve kendi kilit masaüstümüz).

use super::genis;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::core::PCWSTR;

pub const VARSAYILAN: &str = "Default";
pub const GUVENLI: &str = "Winlogon";
/// Kilit masaüstü adlarının başı; devamı rastgeledir.
const KILIT: &str = "SinifKilit-";

pub struct Masaustu(HDESK);

impl Drop for Masaustu {
    fn drop(&mut self) {
        let _ = unsafe { CloseDesktop(self.0) };
    }
}

impl Masaustu {
    /// Kullanıcının o anda gördüğü masaüstü. Winlogon için SYSTEM yetkisi gerekir.
    pub fn girdi() -> Result<Self> {
        Ok(Self(unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_ACCESS_FLAGS(GENERIC_ALL.0)) }?))
    }

    pub fn ac(ad: &str) -> Result<Self> {
        let ad = genis(ad);
        Ok(Self(unsafe { OpenDesktopW(PCWSTR(ad.as_ptr()), DESKTOP_CONTROL_FLAGS(0), false, GENERIC_ALL.0) }?))
    }

    pub(crate) fn kilit_olustur() -> Result<Self> {
        // Ad her seferinde yeni ve tahmin edilemez: öğrenci aynı adla önceden masaüstü açarsa
        // `CreateDesktopW` izinleri yok sayıp onunkini döndürürdü.
        let ad = genis(&format!("{KILIT}{:016x}", std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0)));
        // SYSTEM iken öğrencinin programları bu masaüstünü açamasın.
        let izin = super::oturum::sistem_mi().then(|| Izin::yeni("D:P(A;;GA;;;SY)")).transpose()?;
        let m = unsafe {
            CreateDesktopW(PCWSTR(ad.as_ptr()), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, izin.as_ref().map(|i| &i.oznitelik as *const _))
        };
        Ok(Self(m.context("kilit masaüstü oluşturulamadı")?))
    }

    pub fn ad(&self) -> Result<String> {
        let h = HANDLE(self.0.0);
        // Uzunluğu önce sorulur: öğrenci çok uzun adlı bir masaüstü açabilir.
        let mut n = 0;
        let _ = unsafe { GetUserObjectInformationW(h, UOI_NAME, None, 0, Some(&mut n)) };
        let mut b = vec![0u16; (n as usize).div_ceil(2)];
        unsafe { GetUserObjectInformationW(h, UOI_NAME, Some(b.as_mut_ptr().cast()), (b.len() * 2) as u32, None) }?;
        Ok(String::from_utf16_lossy(&b).trim_end_matches('\0').to_string())
    }

    /// Bu iş parçacığını masaüstüne bağlar. İş parçacığının penceresi veya kancası varsa
    /// başarısız olur; bu yüzden yakalama ve girdi kendi iş parçacıklarında çalışır.
    pub fn baglan(self) -> Result<()> {
        thread_local!(static BAGLI: RefCell<Option<Bagli>> = const { RefCell::new(None) });
        let ilk = BAGLI.with(|b| b.borrow().as_ref().map(|b| b.ilk));
        let ilk = match ilk {
            Some(i) => i,
            None => unsafe { GetThreadDesktop(GetCurrentThreadId()) }?,
        };
        unsafe { SetThreadDesktop(self.0) }.context("iş parçacığı masaüstüne bağlanamadı")?;
        // Tutamaç, iş parçacığı bağlı kaldıkça yaşamalı; öncekini ancak şimdi kapatabiliriz.
        if let Some(eski) = BAGLI.with(|b| b.replace(Some(Bagli { m: self, ilk }))) {
            drop(eski.birak());
        }
        Ok(())
    }

    pub fn goster(&self) -> Result<()> {
        unsafe { SwitchDesktop(self.0) }.context("masaüstüne geçilemedi")
    }
}

/// İş parçacığının bağlı olduğu masaüstü. İş parçacığı biterken ilk masaüstüne dönülür;
/// yoksa bağlı masaüstünün tutamacı kapatılamaz ve sızar.
struct Bagli {
    m: Masaustu,
    ilk: HDESK,
}

impl Bagli {
    /// Zaten başka bir masaüstüne geçildi: yalnızca tutamacı geri ver.
    fn birak(self) -> Masaustu {
        let kendisi = ManuallyDrop::new(self);
        unsafe { std::ptr::read(&kendisi.m) }
    }
}

impl Drop for Bagli {
    fn drop(&mut self) {
        let _ = unsafe { SetThreadDesktop(self.ilk) };
    }
}

/// Kilit yokken ekran kilit masaüstünde kalmışsa geri döner: önceki ajan kilitliyken çökmüş ya da
/// kilit, Ctrl+Alt+Del ekranı açıkken kaldırılmış olabilir (o sırada masaüstü değiştirilemez).
pub fn varsayilana_don() -> Result<()> {
    if Masaustu::girdi().and_then(|m| m.ad()).is_ok_and(|a| a.starts_with(KILIT)) {
        Masaustu::ac(VARSAYILAN)?.goster()?;
    }
    Ok(())
}

/// SDDL metninden güvenlik tanımlayıcısı.
pub(crate) struct Izin {
    pub oznitelik: SECURITY_ATTRIBUTES,
}

impl Izin {
    pub fn yeni(sddl: &str) -> Result<Self> {
        let sddl = genis(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(sddl.as_ptr()), SDDL_REVISION_1, &mut sd, None) }?;
        Ok(Self {
            oznitelik: SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() },
        })
    }
}

impl Drop for Izin {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        unsafe { LocalFree(Some(HLOCAL(self.oznitelik.lpSecurityDescriptor))) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adlar() {
        // Ekranda bir şey değişmez: masaüstleri açılır ama onlara geçilmez.
        let (a, b) = (Masaustu::kilit_olustur().unwrap(), Masaustu::kilit_olustur().unwrap());
        assert!(a.ad().unwrap().starts_with(KILIT));
        assert_ne!(a.ad().unwrap(), b.ad().unwrap(), "kilit adı önceden bilinmemeli");
        let uzun = "u".repeat(150);
        let g = genis(&uzun);
        let m = unsafe { CreateDesktopW(PCWSTR(g.as_ptr()), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None) };
        assert_eq!(Masaustu(m.unwrap()).ad().unwrap(), uzun);
    }
}
