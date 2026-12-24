//! Yetkisi kısıtlı yardımcı süreç. Ağdan gelen görüntüyü çözen C++ kütüphanesi (openh264)
//! SYSTEM olarak değil, burada çalışır; bir açığı ele geçiren kod dosyalara yazamaz ve
//! başka süreç başlatamaz.

use super::genis;
use super::oturum::{ham, kendi_tokenim, komut_satiri, sahip};
use anyhow::{Context, Result};
use std::fs::File;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows::Win32::System::Threading::*;
use windows::core::{PCWSTR, PWSTR};

pub struct Yetkisiz {
    pub girdi: File,
    pub cikti: File,
    pub surec: KisitliSurec,
}

/// Düşürülünce süreç de sonlanır.
pub struct KisitliSurec {
    surec: OwnedHandle,
    _is: OwnedHandle,
}

impl KisitliSurec {
    /// Sürecin bitmesini kısa süre bekler; tanılama içindir.
    pub fn cikis_kodu(&self) -> Option<u32> {
        let mut k = 0;
        unsafe {
            (WaitForSingleObject(ham(&self.surec), 1000) == WAIT_OBJECT_0).then_some(())?;
            GetExitCodeProcess(ham(&self.surec), &mut k).ok()?;
        }
        Some(k)
    }
}

/// `(bizde kalan uç, sürece verilen uç)`; yalnızca sürecin ucu devralınabilir.
fn boru(surec_okur: bool) -> Result<(OwnedHandle, OwnedHandle)> {
    let (mut o, mut y) = (HANDLE::default(), HANDLE::default());
    unsafe { CreatePipe(&mut o, &mut y, None, 1 << 20) }?;
    let (o, y) = (sahip(o), sahip(y));
    let (biz, onlar) = if surec_okur { (y, o) } else { (o, y) };
    unsafe { SetHandleInformation(ham(&onlar), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }?;
    Ok((biz, onlar))
}

fn sid(tur: WELL_KNOWN_SID_TYPE) -> Result<[u32; 17]> {
    let mut s = [0u32; 17];
    let mut n = size_of_val(&s) as u32;
    unsafe { CreateWellKnownSid(tur, None, Some(PSID(s.as_mut_ptr().cast())), &mut n) }?;
    Ok(s)
}

pub fn baslat(exe: &Path, args: &[&str]) -> Result<Yetkisiz> {
    let benim = kendi_tokenim(TOKEN_ALL_ACCESS)?;
    // Kısıtlayıcı SID'ler: erişim ancak bu gruplara da izin verilmişse olur. SYSTEM'e açık
    // ama Everyone/Users'a kapalı dosyalar (ör. cihaz anahtarı) böylece okunamaz.
    let mut gruplar = [sid(WinWorldSid)?, sid(WinBuiltinUsersSid)?, sid(WinRestrictedCodeSid)?];
    let kisit = gruplar.each_mut().map(|g| SID_AND_ATTRIBUTES { Sid: PSID(g.as_mut_ptr().cast()), Attributes: 0 });
    let mut yonetici = sid(WinBuiltinAdministratorsSid)?;
    let cikar = [SID_AND_ATTRIBUTES { Sid: PSID(yonetici.as_mut_ptr().cast()), Attributes: 0 }];
    let mut token = HANDLE::default();
    unsafe { CreateRestrictedToken(ham(&benim), DISABLE_MAX_PRIVILEGE, Some(&cikar), None, Some(&kisit), &mut token) }?;
    let token = sahip(token);
    let mut dusuk = sid(WinLowLabelSid)?;
    let etiket = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: PSID(dusuk.as_mut_ptr().cast()), Attributes: SE_GROUP_INTEGRITY as u32 } };
    unsafe { SetTokenInformation(ham(&token), TokenIntegrityLevel, (&raw const etiket).cast(), size_of_val(&etiket) as u32) }?;

    // Tek süreç: yardımcı başka program başlatamaz. İş nesnesi kapanınca yardımcı da kapanır.
    let is = sahip(unsafe { CreateJobObjectW(None, PCWSTR::null()) }?);
    let mut sinir = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    sinir.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    sinir.BasicLimitInformation.ActiveProcessLimit = 1;
    sinir.ProcessMemoryLimit = 512 << 20;
    unsafe { SetInformationJobObject(ham(&is), JobObjectExtendedLimitInformation, (&raw const sinir).cast(), size_of_val(&sinir) as u32) }?;

    let (girdi, onun_girdisi) = boru(true)?;
    let (cikti, onun_ciktisi) = boru(false)?;
    let bilgi = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: ham(&onun_girdisi),
        hStdOutput: ham(&onun_ciktisi),
        ..Default::default()
    };
    let mut satir = komut_satiri(exe, args);
    let uygulama = genis(&exe.to_string_lossy());
    let mut p = PROCESS_INFORMATION::default();
    let surec = unsafe {
        CreateProcessAsUserW(
            Some(ham(&token)),
            PCWSTR(uygulama.as_ptr()),
            Some(PWSTR(satir.as_mut_ptr())),
            None,
            None,
            true,
            DETACHED_PROCESS | CREATE_SUSPENDED,
            None,
            PCWSTR::null(),
            &bilgi,
            &mut p,
        )
        .context("yardımcı süreç başlatılamadı")?;
        let (surec, dizi) = (sahip(p.hProcess), sahip(p.hThread));
        if let Err(e) = AssignProcessToJobObject(ham(&is), ham(&surec)) {
            let _ = TerminateProcess(ham(&surec), 1);
            return Err(e.into());
        }
        ResumeThread(ham(&dizi));
        surec
    };
    Ok(Yetkisiz { girdi: girdi.into(), cikti: cikti.into(), surec: KisitliSurec { surec, _is: is } })
}
