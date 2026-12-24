//! Öğrencinin açık pencereleri.

use super::masaustu::{Masaustu, VARSAYILAN};
use anyhow::{Context, Result, bail, ensure};
use proto::Pencere;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

fn baslik(p: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(p, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn surec_no(p: HWND) -> u32 {
    let mut n = 0;
    unsafe { GetWindowThreadProcessId(p, Some(&mut n)) };
    n
}

pub fn aktif_baslik() -> Option<String> {
    let p = unsafe { GetForegroundWindow() };
    (!p.is_invalid()).then(|| baslik(p)).filter(|b| !b.is_empty())
}

fn uygun(p: HWND) -> bool {
    unsafe {
        let mut gizli = 0u32;
        // Askıdaki mağaza uygulamaları "görünür" sayılır ama ekranda değildir.
        let _ = DwmGetWindowAttribute(p, DWMWA_CLOAKED, (&raw mut gizli).cast(), 4);
        IsWindowVisible(p).as_bool()
            && gizli == 0
            && GetWindow(p, GW_OWNER).is_err()
            && GetWindowLongW(p, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
            && surec_no(p) != std::process::id()
            && !["Progman", "WorkerW", "Shell_TrayWnd"].contains(&sinif(p).as_str())
            && !baslik(p).is_empty()
    }
}

fn sinif(p: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(p, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn surec_adi(no: u32) -> String {
    unsafe {
        let Ok(s) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, no) else { return String::new() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let r = QueryFullProcessImageNameW(s, PROCESS_NAME_FORMAT(0), PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(s);
        if r.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&b[..n as usize]).rsplit('\\').next().unwrap_or("").to_string()
    }
}

pub fn listele() -> Result<Vec<Pencere>> {
    // Kilitliyken de kullanıcının masaüstü listelensin diye geçici bir iş parçacığı kullanılır.
    std::thread::spawn(|| {
        Masaustu::ac(VARSAYILAN)?.baglan()?;
        unsafe extern "system" fn topla(p: HWND, l: LPARAM) -> BOOL {
            let liste = unsafe { &mut *(l.0 as *mut Vec<HWND>) };
            liste.push(p);
            (liste.len() < 4096).into()
        }
        let mut hepsi: Vec<HWND> = Vec::new();
        let r = unsafe { EnumWindows(Some(topla), LPARAM(&raw mut hepsi as isize)) };
        // Sınıra gelip durmak da hata olarak döner.
        ensure!(r.is_ok() || hepsi.len() >= 4096, "pencereler okunamadı");
        Ok(hepsi
            .into_iter()
            .filter(|p| uygun(*p))
            .take(100)
            .map(|p| Pencere { kimlik: p.0 as u64, baslik: baslik(p), surec: surec_adi(surec_no(p)) })
            .collect())
    })
    .join()
    .unwrap_or_else(|_| bail!("pencere listesi alınamadı"))
}

/// Chrome ve Edge'den kapanmalarını ister; açık sekmeleri sonra geri yüklenebilir.
pub fn tarayicilari_kapat() -> Result<()> {
    for p in listele()?.iter().filter(|p| super::kisit::tarayici_mi(&p.surec)) {
        // Bu arada kapanmış olabilir.
        let _ = kapat(p.kimlik, false);
    }
    Ok(())
}

/// Yalnızca `listele` ölçütlerine uyan pencereler kapatılabilir; böylece keyfi bir
/// kimlikle sistem süreçleri sonlandırılamaz.
pub fn kapat(kimlik: u64, zorla: bool) -> Result<()> {
    std::thread::spawn(move || {
        Masaustu::ac(VARSAYILAN)?.baglan()?;
        let p = HWND(kimlik as usize as *mut _);
        ensure!(unsafe { IsWindow(Some(p)) }.as_bool() && uygun(p), "pencere artık açık değil");
        if !zorla {
            return unsafe { PostMessageW(Some(p), WM_CLOSE, WPARAM(0), LPARAM(0)) }.context("kapatma isteği iletilemedi");
        }
        let no = surec_no(p);
        ensure!(!surec_adi(no).eq_ignore_ascii_case("explorer.exe"), "Windows Gezgini zorla kapatılamaz");
        unsafe {
            let s = OpenProcess(PROCESS_TERMINATE, false, no).context("program kapatılamadı")?;
            let r = TerminateProcess(s, 1);
            let _ = CloseHandle(s);
            r.context("program kapatılamadı")
        }
    })
    .join()
    .unwrap_or_else(|_| bail!("pencere kapatılamadı"))
}
