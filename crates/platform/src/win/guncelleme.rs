//! Yeni sürümü GitHub'dan bulur, indirir ve kurar.
//!
//! Dosyalar henüz imzalı değil: güven, HTTPS'e ve depoyu yöneten GitHub hesabına dayanır.
// shortcut: Windows'un curl'ü sistemdeki vekil sunucu ayarını okumaz; internete yalnızca vekil
// sunucuyla çıkan okullarda güncelleme bulunamaz. Gerekirse WinHTTP'ye geçilmeli.

use super::oturum::{ham, sahip, sistem_klasoru};
use anyhow::{Context, Result, ensure};
use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::core::{HSTRING, PCWSTR, w};

const SURUMLER: &str = "https://github.com/ishakca/kursu/releases";

async fn curl(args: &[&OsStr]) -> Result<String> {
    let c = tokio::process::Command::new(sistem_klasoru().join("curl.exe"))
        // `-q`: kullanıcının curl ayar dosyası okunmasın.
        .args(["-q", "-sS", "--fail", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20"])
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .await
        .context("curl çalıştırılamadı")?;
    ensure!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr).trim());
    Ok(String::from_utf8_lossy(&c.stdout).into_owned())
}

fn coz(s: &str) -> Option<[u32; 3]> {
    let mut p = s.split('.').map(|n| n.parse().ok());
    let v = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(v)
}

/// `releases/latest` adresinin yönlendirdiği sürüm, `simdiki`nden yeniyse.
fn yeni_mi(adres: &str, simdiki: &str) -> Result<Option<String>> {
    let s = adres.trim().strip_prefix(SURUMLER).and_then(|s| s.strip_prefix("/tag/v")).and_then(coz).context("son sürüm okunamadı")?;
    Ok((Some(s) > coz(simdiki)).then(|| s.map(|n| n.to_string()).join(".")))
}

/// Çalışandan yeni bir sürüm yayınlandıysa numarası. API yerine yönlendirme okunur: API'nin saatlik
/// istek sınırı, internete tek adresle çıkan bir okulda dolardı.
pub async fn yeni_surum() -> Result<Option<String>> {
    let adres = format!("{SURUMLER}/latest");
    let y = curl(&["--max-time", "30", "-o", "NUL", "-w", "%{redirect_url}", &adres].map(OsStr::new)).await?;
    yeni_mi(&y, env!("CARGO_PKG_VERSION"))
}

/// `surum`, `yeni_surum`den gelmelidir. Hata dönerse `hedef` eksik olabilir, çalıştırılmamalıdır.
pub async fn indir(surum: &str, hedef: &Path) -> Result<()> {
    let ad = hedef.file_name().and_then(OsStr::to_str).context("dosya adı yok")?;
    let adres = format!("{SURUMLER}/download/v{surum}/{ad}");
    let secenek = ["-L", "--max-time", "900", "--max-filesize", "104857600", "-o"].map(OsStr::new);
    curl(&[&secenek[..], &[hedef.as_os_str(), OsStr::new(&adres)]].concat()).await.map(drop)
}

/// Kurulumu yönetici izni isteyerek sessiz çalıştırır ve bitmesini bekler.
pub fn yonetici_kur(exe: &Path) -> Result<()> {
    let exe = HSTRING::from(exe);
    let mut b = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: w!("/S"),
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut b).context("yönetici izni verilmedi")?;
        ensure!(!b.hProcess.is_invalid(), "kurulum başlatılamadı");
        let s = sahip(b.hProcess);
        WaitForSingleObject(ham(&s), INFINITE);
        let mut kod = 1;
        GetExitCodeProcess(ham(&s), &mut kod)?;
        ensure!(kod == 0, "kurulum tamamlanamadı (kod {kod})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surum_karsilastirma() {
        let y = |s: &str, simdiki| yeni_mi(&format!("{SURUMLER}/tag/v{s}"), simdiki).ok();
        assert_eq!(y("0.10.0", "0.9.3"), Some(Some("0.10.0".into())), "metin olarak karşılaştırılmamalı");
        assert_eq!(y("0.3.0", "0.3.0"), Some(None));
        assert_eq!(y("0.2.9", "0.3.0"), Some(None), "eskiye dönülmemeli");
        for kotu in ["", "1.2", "1.2.3.4", "1.2.3-beta", "1.2.3/../x"] {
            assert_eq!(y(kotu, "0.3.0"), None, "{kotu}");
        }
        // Okulun giriş sayfasına yönlendirme gibi.
        assert!(yeni_mi("https://ornek.com/releases/tag/v9.0.0", "0.3.0").is_err());
        assert!(yeni_mi("", "0.3.0").is_err());
    }

    #[tokio::test]
    #[ignore = "internet ister"]
    async fn yayindaki_surum_iner() {
        yeni_surum().await.unwrap();
        let k = std::env::temp_dir().join(format!("sinif-guncelleme-{}", std::process::id()));
        std::fs::create_dir_all(&k).unwrap();
        let exe = k.join("Kursu-Ogrenci.exe");
        indir("0.3.0", &exe).await.unwrap();
        assert!(std::fs::read(&exe).unwrap().starts_with(b"MZ"));
        assert!(indir("0.0.0", &exe).await.is_err());
        std::fs::remove_dir_all(&k).unwrap();
    }
}
