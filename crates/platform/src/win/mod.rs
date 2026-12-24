pub mod ekran;
pub mod girdi;
pub mod guncelleme;
pub mod ipc;
pub mod kablosuz;
pub mod kisit;
pub mod kurulum;
pub mod masaustu;
pub mod oturum;
pub mod pencere;
pub mod perde;
pub mod politika;
pub mod sifrele;
pub mod tarayici;
pub mod yetkisiz;

use std::time::Duration;

/// Açılıştan beri geçen süre; uyku dahil, sistem saatinden bağımsız.
pub fn an() -> Duration {
    Duration::from_millis(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() })
}

pub(crate) fn genis(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// DPI ölçeklemesi yüzünden yakalama ve pencere boyutları yanlış çıkmasın.
pub fn surec_hazirla() {
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Yerel saat, `2026-01-31 09:05:07`.
pub fn saat() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Servisin konsolu olmadığı için standart hatayı dosyaya yönlendirir. 2 MB'ı aşan eski
/// günlük `.eski` olarak saklanır.
pub fn gunluk_ac(yol: &std::path::Path) -> anyhow::Result<()> {
    use std::os::windows::io::IntoRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Console::*};
    if std::fs::metadata(yol).is_ok_and(|m| m.len() > 2 << 20) {
        let _ = std::fs::rename(yol, yol.with_extension("eski"));
    }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(yol)?;
    unsafe { SetStdHandle(STD_ERROR_HANDLE, HANDLE(f.into_raw_handle())) }?;
    Ok(())
}
