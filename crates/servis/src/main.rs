//! Öğrenci servisi.
//!
//! `kur [kayit.json]` · `kaldir` · `durum` · `calistir --klasor <k>` (geliştirme)
//! `bul <klasör>`, `denetle <kayit.json>`, `durdur` ve `durum-yaz <dosya>` kurulum programı içindir.

use anyhow::{Context, Result, bail};
use servis::{Ayar, kayit};
use std::path::{Path, PathBuf};
use tokio::sync::watch;

fn main() {
    if let Err(e) = komut() {
        eprintln!("HATA: {e:#}");
        std::process::exit(1);
    }
}

fn komut() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["hizmet"] => isletim::hizmet(),
        // Dosyasız: güncelleme, eldeki kayıt korunur.
        ["kur"] => isletim::kur(None),
        ["kur", dosya] => isletim::kur(Some(dosya.as_ref())),
        ["denetle", dosya] => kayit::kayit_denetle(dosya.as_ref()).map(drop),
        ["durdur"] => isletim::durdur(),
        ["durum-yaz", dosya] => {
            // NSIS yalnızca UTF-16 dosyayı Türkçe karakterleri bozmadan okur.
            utf16_yaz(dosya.as_ref(), &durum(&Ayar::kurulu()?)?)
        }
        ["bul", hedef] => bul(hedef.as_ref()),
        ["kaldir"] => isletim::kaldir(),
        ["durum"] => {
            println!("{}", durum(&Ayar::kurulu()?)?);
            Ok(())
        }
        ["calistir", "--klasor", k] => {
            let klasor = PathBuf::from(k);
            calistir(Ayar { gelenler: klasor.join("gelenler"), teslim: Some(klasor.join("teslim")), klasor, ..Ayar::kurulu()? }, async { drop(tokio::signal::ctrl_c().await) })
        }
        _ => bail!("kullanım: servis kur [kayit.json] | kaldir | durum | calistir --klasor <klasör>"),
    }
}

fn utf16_yaz(yol: &Path, s: &str) -> Result<()> {
    Ok(std::fs::write(yol, s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())?)
}

/// Dosyasız kurulum: öğretmenden alınan `kayit.json` ile kodu (olmazsa nedenini) `sonuc.txt`ye yazar.
fn bul(hedef: &Path) -> Result<()> {
    let r = (|| {
        platform::kurulum::klasorleri_hazirla()?;
        let a = Ayar::kurulu()?;
        let (dosya, kod) = tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(kayit::esle(&a.klasor))?;
        std::fs::write(hedef.join("kayit.json"), dosya)?;
        Ok(kod)
    })();
    utf16_yaz(&hedef.join("sonuc.txt"), &r.as_ref().map_or_else(|e: &anyhow::Error| format!("{e:#}"), String::clone))?;
    r.map(drop)
}

fn durum(a: &Ayar) -> Result<String> {
    let k = kayit::kayit_oku(&a.klasor).context("yönetici olarak çalıştırdığınızdan emin olun")?;
    Ok(match kayit::kimlik_oku(&a.klasor) {
        Some(_) => format!("Sınıf: {}. Bu bilgisayar kayıtlı.", k.sinif_adi),
        None => format!("Sınıf: {}. Öğretmen onayı bekleniyor. Onay kodu: {}", k.sinif_adi, kayit::kod(&a.klasor)?),
    })
}

fn calistir(a: Ayar, dur: impl Future<Output = ()> + Send + 'static) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?.block_on(async {
        let (tx, rx) = watch::channel(false);
        tokio::spawn(async move {
            dur.await;
            let _ = tx.send(true);
            // `rx` sahipleri kapanışı görene dek kanal açık kalmalı.
            tx.closed().await;
        });
        servis::calistir(a, rx).await
    })
}

mod isletim {
    use super::*;
    use platform::gunluk;
    use std::ffi::{OsStr, OsString};
    use std::time::{Duration, Instant};
    use windows_service::service::*;
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    use windows_service::{define_windows_service, service_dispatcher};

    const AD: &str = "SinifYonetim";

    define_windows_service!(ffi_ana, ana);

    pub fn hizmet() -> Result<()> {
        service_dispatcher::start(AD, ffi_ana).context("bu komutu yalnızca Windows servis yöneticisi çalıştırabilir")
    }

    fn ana(_: Vec<OsString>) {
        if let Err(e) = govde() {
            gunluk!("servis durdu: {e:#}");
        }
    }

    fn govde() -> Result<()> {
        let ayar = Ayar::kurulu()?;
        platform::gunluk_ac(&ayar.klasor.join("servis.log"))?;
        gunluk!("servis başladı, sürüm {}", env!("CARGO_PKG_VERSION"));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let kol = service_control_handler::register(AD, move |k| match k {
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            ServiceControl::Stop | ServiceControl::Shutdown => {
                let _ = tx.send(());
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        })?;
        let bildir = |s: ServiceState, kod: u32| {
            kol.set_service_status(ServiceStatus {
                service_type: ServiceType::OWN_PROCESS,
                current_state: s,
                controls_accepted: if s == ServiceState::Running { ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN } else { ServiceControlAccept::empty() },
                exit_code: ServiceExitCode::Win32(kod),
                checkpoint: 0,
                wait_hint: Duration::from_secs(10),
                process_id: None,
            })
        };
        bildir(ServiceState::Running, 0)?;
        let r = calistir(ayar, async move {
            rx.recv().await;
        });
        // Sıfırdan farklı kod, Windows'un kurtarma ayarıyla servisi yeniden başlatmasını sağlar.
        bildir(ServiceState::Stopped, r.is_err() as u32)?;
        r
    }

    pub fn kur(dosya: Option<&Path>) -> Result<()> {
        // Öğrencinin yazabildiği bir klasörden kurulursa dosyayı değiştirip SYSTEM yetkisi alırdı.
        let exe = std::env::current_exe()?;
        let korumali = std::env::var_os("ProgramFiles").context("ProgramFiles tanımsız")?;
        anyhow::ensure!(exe.canonicalize()?.starts_with(std::path::Path::new(&korumali).canonicalize()?), "servis yalnızca {} altından kurulabilir; Kursu-Ogrenci.exe kullanın", korumali.display());
        platform::kurulum::klasorleri_hazirla().context("yönetici olarak çalıştırın")?;
        let ayar = Ayar::kurulu()?;
        match dosya {
            Some(d) => kayit::kayit_yerlestir(&ayar.klasor, d)?,
            None => drop(kayit::kayit_oku(&ayar.klasor)?),
        }
        durdur_ve_sil()?;
        // Anahtar servis başlamadan üretilir; ikisi aynı anda üretirse kodlar tutmaz.
        kayit::kod(&ayar.klasor)?;
        let y = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CREATE_SERVICE)?;
        let s = y.create_service(
            &ServiceInfo {
                name: AD.into(),
                display_name: "Kürsü Öğrenci Servisi".into(),
                service_type: ServiceType::OWN_PROCESS,
                start_type: ServiceStartType::AutoStart,
                error_control: ServiceErrorControl::Normal,
                executable_path: exe,
                launch_arguments: vec!["hizmet".into()],
                dependencies: vec![],
                account_name: None, // LocalSystem
                account_password: None,
            },
            ServiceAccess::ALL_ACCESS,
        )?;
        s.set_description("Öğretmen bilgisayarıyla güvenli bağlantı kurar.")?;
        let yeniden = |sn| ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(sn) };
        s.update_failure_actions(ServiceFailureActions {
            reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
            reboot_msg: None,
            command: None,
            actions: Some(vec![yeniden(1), yeniden(5), yeniden(30)]),
        })?;
        s.set_failure_actions_on_non_crash_failures(true)?;
        s.start::<&OsStr>(&[])?;
        println!("{}", durum(&ayar)?);
        Ok(())
    }

    pub fn kaldir() -> Result<()> {
        durdur_ve_sil()?;
        // Servis kendisi de geri alır; zorla durdurulmuş olabileceği için bir kez daha.
        if let Err(e) = platform::politika::hepsini_geri_al() {
            eprintln!("politikalar geri alınamadı: {e:#}");
        }
        // Kimlik silinir; öğrencilere gönderilmiş dosyalara dokunulmaz.
        let (ozel, _) = platform::kurulum::klasorler();
        if ozel.exists() {
            std::fs::remove_dir_all(&ozel)?;
        }
        Ok(())
    }

    /// Servis kayıtlı kalır: kurulum yarıda kesilirse bilgisayar açılınca yine başlar.
    pub fn durdur() -> Result<()> {
        let y = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
        let Ok(s) = y.open_service(AD, ServiceAccess::QUERY_STATUS | ServiceAccess::STOP) else { return Ok(()) };
        if s.query_status()?.current_state != ServiceState::Stopped {
            let _ = s.stop();
            let bas = Instant::now();
            while s.query_status()?.current_state != ServiceState::Stopped {
                if bas.elapsed() > Duration::from_secs(15) {
                    bail!("eski servis durmadı; bilgisayarı yeniden başlatıp tekrar deneyin");
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        Ok(())
    }

    fn durdur_ve_sil() -> Result<()> {
        durdur()?;
        let y = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
        let Ok(s) = y.open_service(AD, ServiceAccess::DELETE) else { return Ok(()) };
        s.delete()?;
        drop(s);
        // Silme, son tutamaç kapanınca tamamlanır.
        let bas = Instant::now();
        while y.open_service(AD, ServiceAccess::QUERY_STATUS).is_ok() && bas.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }
}
