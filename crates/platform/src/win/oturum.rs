//! Kullanıcı oturumları ve başka oturumda süreç başlatma. Çoğu işlev SYSTEM yetkisi ister;
//! geliştirme sırasında (sıradan kullanıcı) aynı oturumda çalışan karşılıkları kullanılır.

use super::genis;
use anyhow::{Context, Result, ensure};
use proto::Guc;
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
use windows::core::{PCWSTR, PWSTR};

pub(super) fn sahip(h: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(h.0) }
}

pub(super) fn ham(h: &OwnedHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}

pub(super) fn kendi_tokenim(erisim: TOKEN_ACCESS_MASK) -> Result<OwnedHandle> {
    let mut t = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), erisim, &mut t) }?;
    Ok(sahip(t))
}

fn token_kullanicisi<T>(token: HANDLE, f: impl FnOnce(PSID) -> T) -> Result<T> {
    // TOKEN_USER + en uzun SID; hizalama için u64.
    let mut b = [0u64; 32];
    let mut n = 0;
    unsafe { GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr().cast()), size_of_val(&b) as u32, &mut n) }?;
    Ok(f(unsafe { (*b.as_ptr().cast::<TOKEN_USER>()).User.Sid }))
}

/// Bu süreç SYSTEM olarak mı çalışıyor?
pub fn sistem_mi() -> bool {
    static S: OnceLock<bool> = OnceLock::new();
    *S.get_or_init(|| {
        kendi_tokenim(TOKEN_QUERY)
            .and_then(|t| token_kullanicisi(ham(&t), |s| unsafe { IsWellKnownSid(s, WinLocalSystemSid) }.as_bool()))
            .unwrap_or(false)
    })
}

/// Ekranın başındaki oturum. Geçiş sırasında kısa süre `None` olabilir.
pub fn aktif() -> Option<u32> {
    if !sistem_mi() {
        return Some(benim());
    }
    Some(unsafe { WTSGetActiveConsoleSessionId() }).filter(|o| *o != u32::MAX && *o != 0)
}

/// Bu sürecin çalıştığı oturum.
pub fn benim() -> u32 {
    let mut o = 0;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut o) };
    o
}

/// Oturum açmış kullanıcının adı; giriş ekranındaysa `None`.
pub fn kullanici(oturum: u32) -> Option<String> {
    let mut p = PWSTR::null();
    let mut n = 0;
    unsafe {
        WTSQuerySessionInformationW(None, oturum, WTSUserName, &mut p, &mut n).ok()?;
        let ad = p.to_string().ok();
        WTSFreeMemory(p.0.cast());
        ad.filter(|a| !a.is_empty())
    }
}

/// Oturumdaki kullanıcının SID metni (HKEY_USERS altındaki kovanın adı).
pub fn kullanici_sid(oturum: u32) -> Result<String> {
    let t = kullanici_tokeni(oturum)?;
    token_kullanicisi(ham(&t), |s| unsafe {
        let mut p = PWSTR::null();
        Authorization::ConvertSidToStringSidW(s, &mut p)?;
        let m = p.to_string();
        LocalFree(Some(HLOCAL(p.0.cast())));
        Ok(m?)
    })?
}

fn kullanici_tokeni(oturum: u32) -> Result<OwnedHandle> {
    if !sistem_mi() {
        return kendi_tokenim(TOKEN_ALL_ACCESS);
    }
    let mut t = HANDLE::default();
    unsafe { WTSQueryUserToken(oturum, &mut t) }.context("oturum açmış kullanıcı yok")?;
    Ok(sahip(t))
}

/// `is`i oturumdaki kullanıcının yetkisiyle çalıştırır ve masaüstünün yolunu verir. Kullanıcının
/// değiştirebildiği yerlere SYSTEM olarak dokunulursa bağlantı hilesiyle ona kapalı dosyalar açılırdı.
pub fn kullanici_olarak<T>(oturum: u32, is: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    struct Donus;
    impl Drop for Donus {
        fn drop(&mut self) {
            // Yanlış kimlikle sürmektense servis yeniden başlasın.
            if unsafe { RevertToSelf() }.is_err() {
                std::process::abort();
            }
        }
    }
    let t = kullanici_tokeni(oturum)?;
    let masaustu = unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DONT_VERIFY, Some(ham(&t))).context("masaüstü bulunamadı")?;
        let y = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        PathBuf::from(y?)
    };
    unsafe { ImpersonateLoggedOnUser(ham(&t)) }.context("kullanıcının yetkisine geçilemedi")?;
    let _donus = Donus;
    is(&masaustu)
}

/// Başlatılmış süreç.
pub struct Surec {
    pub(super) tutamac: OwnedHandle,
    pub no: u32,
}

impl Surec {
    pub fn calisiyor(&self) -> bool {
        unsafe { WaitForSingleObject(ham(&self.tutamac), 0) == WAIT_TIMEOUT }
    }

    /// Kendiliğinden kapanması için `sure` kadar bekler, kapanmazsa sonlandırır.
    pub fn bitir(self, sure: Duration) {
        unsafe {
            if WaitForSingleObject(ham(&self.tutamac), sure.as_millis() as u32) == WAIT_TIMEOUT {
                let _ = TerminateProcess(ham(&self.tutamac), 1);
            }
        }
    }
}

/// `CommandLineToArgvW` kurallarına göre tırnaklama. Yanlış yapılırsa bir argüman ikiye
/// bölünür ve öğretmenin yazdığı metin fazladan parametre olarak çalışır.
fn tirnakla(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '\n', '\x0b', '"']) {
        return a.into();
    }
    let mut s = String::from('"');
    let mut ters = 0;
    for c in a.chars() {
        if c == '\\' {
            ters += 1;
            continue;
        }
        s.extend(std::iter::repeat_n('\\', if c == '"' { ters * 2 + 1 } else { ters }));
        ters = 0;
        s.push(c);
    }
    s.extend(std::iter::repeat_n('\\', ters * 2));
    s + "\""
}

pub(super) fn komut_satiri(exe: &Path, args: &[&str]) -> Vec<u16> {
    let mut s = format!("\"{}\"", exe.display());
    for a in args {
        s.push(' ');
        s.push_str(&tirnakla(a));
    }
    genis(&s)
}

fn token_ile_baslat(token: &OwnedHandle, exe: &Path, args: &[&str], pencereli: bool) -> Result<Surec> {
    let mut satir = komut_satiri(exe, args);
    let uygulama = genis(&exe.to_string_lossy());
    let mut masaustu = genis("winsta0\\default");
    let bilgi = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(masaustu.as_mut_ptr()), ..Default::default() };
    let mut sonuc = PROCESS_INFORMATION::default();
    let mut ortam: *mut c_void = std::ptr::null_mut();
    let klasor = genis(&exe.parent().context("program yolu tam değil")?.to_string_lossy());
    unsafe {
        // Servisin ortamı öğrencinin programına geçmemeli. Geliştirmede ise geçmeli:
        // deneme ayarları ortam değişkeniyle verilir.
        if sistem_mi() {
            CreateEnvironmentBlock(&mut ortam, Some(ham(token)), false)?;
        }
        let r = CreateProcessAsUserW(
            Some(ham(token)),
            PCWSTR(uygulama.as_ptr()),
            Some(PWSTR(satir.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT | if pencereli { PROCESS_CREATION_FLAGS(0) } else { CREATE_NO_WINDOW },
            (!ortam.is_null()).then_some(ortam.cast_const()),
            PCWSTR(klasor.as_ptr()),
            &bilgi,
            &mut sonuc,
        );
        if !ortam.is_null() {
            let _ = DestroyEnvironmentBlock(ortam);
        }
        r.with_context(|| format!("başlatılamadı: {}", exe.display()))?;
        let _ = CloseHandle(sonuc.hThread);
    }
    Ok(Surec { tutamac: sahip(sonuc.hProcess), no: sonuc.dwProcessId })
}

/// Ajanı verilen oturumda, bu sürecin kimliğiyle (kurulu sistemde SYSTEM) başlatır.
/// Standart kullanıcı böylece ajanı Görev Yöneticisi'nden kapatamaz.
pub fn ajan_baslat(oturum: u32, exe: &Path, args: &[&str]) -> Result<Surec> {
    let benim = kendi_tokenim(TOKEN_ALL_ACCESS)?;
    if !sistem_mi() {
        return token_ile_baslat(&benim, exe, args, false);
    }
    let mut t = HANDLE::default();
    unsafe { DuplicateTokenEx(ham(&benim), TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut t) }?;
    let t = sahip(t);
    unsafe { SetTokenInformation(ham(&t), TokenSessionId, (&raw const oturum).cast(), 4) }.context("oturum atanamadı")?;
    token_ile_baslat(&t, exe, args, false)
}

pub(super) fn sistem_klasoru() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32")
}

/// Programı öğrencinin kendi yetkisiyle başlatır; asla SYSTEM olarak değil.
pub fn uygulama_ac(oturum: u32, yol: &str, args: &[String]) -> Result<()> {
    let p = Path::new(yol);
    ensure!(p.is_absolute() && !yol.contains('"'), "programın tam yolu gerekli");
    ensure!(p.extension().is_some_and(|u| u.eq_ignore_ascii_case("exe")), "yalnızca .exe açılabilir");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    token_ile_baslat(&kullanici_tokeni(oturum)?, p, &args, true).map(drop)
}

pub fn web_ac(oturum: u32, adres: &str) -> Result<()> {
    let adres = proto::dogrula::web_adresi(adres).map_err(anyhow::Error::msg)?;
    let exe = sistem_klasoru().join("rundll32.exe");
    token_ile_baslat(&kullanici_tokeni(oturum)?, &exe, &["url.dll,FileProtocolHandler", adres], true).map(drop)
}

pub fn guc(oturum: u32, g: Guc) -> Result<()> {
    if g == Guc::OturumuKapat {
        return unsafe { WTSLogoffSession(None, oturum, false) }.context("oturum kapatılamadı");
    }
    let secim = if g == Guc::Kapat { "/s" } else { "/r" };
    let d = std::process::Command::new(sistem_klasoru().join("shutdown.exe")).args([secim, "/f", "/t", "5"]).status()?;
    ensure!(d.success(), "kapatma isteği reddedildi");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::CommandLineToArgvW;

    #[test]
    fn tirnaklama_windows_ile_uyusur() {
        let args = ["düz", "", "a b", r#"tır"nak"#, r"son\", r"boş luk\", r#"\\"x\\ y\"#, "/c", "&calc"];
        let satir = komut_satiri(Path::new(r"C:\Program Files\x.exe"), &args);
        let cozulen: Vec<String> = unsafe {
            let mut n = 0;
            let p = CommandLineToArgvW(PCWSTR(satir.as_ptr()), &mut n);
            (0..n as usize).map(|i| (*p.add(i)).to_string().unwrap()).collect()
        };
        assert_eq!(cozulen[1..], args);
    }

    #[test]
    fn kullanici_yetkisine_gecip_doner() {
        let temsil = || unsafe {
            let mut t = HANDLE::default();
            OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut t).map(|()| drop(sahip(t))).is_ok()
        };
        let m = kullanici_olarak(benim(), |m| {
            assert!(temsil());
            Ok(m.to_path_buf())
        });
        assert!(m.unwrap().is_absolute() && !temsil());
        // Hata ve panikte de geri dönülür.
        assert!(kullanici_olarak(benim(), |_| -> Result<()> { anyhow::bail!("x") }).is_err() && !temsil());
        assert!(std::panic::catch_unwind(|| kullanici_olarak(benim(), |_| -> Result<()> { panic!("bilerek") })).is_err() && !temsil());
    }

    #[test]
    fn program_yolu_denetlenir() {
        for kotu in ["calc.exe", r"C:\a.bat", r"C:\a.exe /c x", r#"C:\a".exe"#] {
            assert!(uygulama_ac(0, kotu, &[]).is_err(), "{kotu}");
        }
    }
}
