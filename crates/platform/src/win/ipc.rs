//! Servis ile ajan arasındaki yerel kanal (named pipe).

use super::masaustu::Izin;
use anyhow::{Result, ensure};
use std::os::windows::io::AsRawHandle;
use std::time::Duration;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerSessionId};

pub type SunucuKanali = NamedPipeServer;
pub type IstemciKanali = NamedPipeClient;

pub struct Dinleyici(NamedPipeServer);

impl Dinleyici {
    /// `ad`, tahmin edilemeyen bir değer olmalıdır; kanal ajan başlatılmadan önce açılır.
    pub fn ac(ad: &str) -> Result<Self> {
        // Varsayılan izinler Everyone'a okuma verir. SY: SYSTEM, OW: kanalı açan (geliştirme).
        let mut izin = Izin::yeni("D:P(A;;GA;;;SY)(A;;GA;;;OW)")?;
        let p = unsafe {
            ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .max_instances(1)
                .in_buffer_size(1 << 20)
                .out_buffer_size(1 << 20)
                .create_with_security_attributes_raw(yol(ad), (&raw mut izin.oznitelik).cast())
        }?;
        Ok(Self(p))
    }

    /// Bağlananın gerçekten bizim başlattığımız süreç olduğunu doğrular.
    pub async fn kabul(self, beklenen: u32) -> Result<SunucuKanali> {
        self.0.connect().await?;
        let mut no = 0;
        unsafe { GetNamedPipeClientProcessId(HANDLE(self.0.as_raw_handle()), &mut no) }?;
        ensure!(no == beklenen, "kanala beklenmeyen süreç bağlandı: {no}");
        Ok(self.0)
    }
}

pub async fn baglan(ad: &str) -> Result<IstemciKanali> {
    let mut kalan = 50;
    let k = loop {
        match ClientOptions::new().open(yol(ad)) {
            Ok(k) => break k,
            Err(e) if kalan == 0 => return Err(e.into()),
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
        kalan -= 1;
    };
    // Servis tam bu sırada çökerse öğrenci aynı adla kendi kanalını açabilir. Servis 0 numaralı
    // oturumdadır; öğrencinin programları orada çalışamaz.
    let mut oturum = 0;
    unsafe { GetNamedPipeServerSessionId(HANDLE(k.as_raw_handle()), &mut oturum) }?;
    ensure!(oturum == 0 || !super::oturum::sistem_mi(), "kanalı servis açmamış");
    Ok(k)
}

fn yol(ad: &str) -> String {
    format!(r"\\.\pipe\sinif-{ad}")
}
