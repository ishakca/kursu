//! Faz 0 denemeleri. `deneme yakala | kisitli | kilit | bekci | engel`
fn main() -> anyhow::Result<()> {
    use platform::masaustu::{Masaustu, VARSAYILAN};
    use platform::{Goruntu, Icerik, PerdeKipi, ekran::Yakalayici, perde::Perde};
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    platform::surec_hazirla();
    let ad = || Masaustu::girdi().and_then(|m| m.ad()).unwrap_or_else(|e| format!("? {e}"));
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("yakala") => {
            let mut y = Yakalayici::ac()?;
            println!("yöntem {} boyut {:?}", y.yontem(), y.boyut());
            let t = Instant::now();
            let (mut kare, mut imlec) = (0, 0);
            while t.elapsed() < Duration::from_secs(3) {
                let d = y.bekle(Duration::from_millis(33))?;
                kare += d.goruntu as u32;
                imlec += d.imlec as u32;
            }
            let dolu = y.goruntu(true).iter().filter(|b| **b != 0).count();
            println!("3 sn: {kare} görüntü, {imlec} imleç değişimi, sıfır olmayan bayt {dolu}");
        }
        // `kisitli_ic` örneğini kısıtlı çalıştırır ve neye erişebildiğini raporlar.
        Some("kisitli") => {
            let exe = std::env::current_exe()?.with_file_name("kisitli_ic.exe");
            let gizli = std::env::temp_dir().join("sinif-kisit-deneme.txt");
            std::fs::write(&gizli, "x")?;
            let mut c = platform::yetkisiz::baslat(&exe, &["ic", &gizli.to_string_lossy()])?;
            c.girdi.write_all(b"merhaba")?;
            drop(c.girdi);
            let mut s = String::new();
            c.cikti.read_to_string(&mut s)?;
            println!("{s}çıkış kodu: {:x?}", c.surec.cikis_kodu());
            std::fs::remove_file(&gizli)?;
            // user32'ye bağlı bir program da kısıtlı başlayabiliyor mu? (çözücüyü ajanla tek exe yapabilir miyiz)
            let mut c = platform::yetkisiz::baslat(&std::env::current_exe()?, &["yardim"])?;
            let mut s = String::new();
            c.cikti.read_to_string(&mut s)?;
            println!("user32 bağlı program: {:?} çıkış {:x?}", s.trim(), c.surec.cikis_kodu());
        }
        // Fareyi yerinden oynatmadan konum eşlemesini, Shift ile tuş yolunu dener.
        Some("girdi") => std::thread::spawn(|| -> anyhow::Result<()> {
            use proto::Girdi;
            use windows::Win32::UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*};
            let mut e = platform::girdi::Enjektor::default();
            let (en, boy) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
            let mut p = Default::default();
            unsafe { GetCursorPos(&mut p) }?;
            let olcek = |n: i32, uz: i32| ((n as f64 + 0.5) / uz as f64 * 65535.0) as u16;
            e.uygula(Girdi::FareTasi { x: olcek(p.x, en), y: olcek(p.y, boy) })?;
            let mut s = p;
            unsafe { GetCursorPos(&mut s) }?;
            println!("fare önce {p:?} sonra {s:?}");
            let shift = || unsafe { GetAsyncKeyState(0xA0) } < 0;
            e.uygula(Girdi::Tus { kod: 0x2A, basili: true })?;
            let basili = shift();
            e.engeli_kaldir();
            println!("Shift basılı: {basili}, bırakınca: {}", shift());
            Ok(())
        }).join().unwrap()?,
        // 10 saniye boyunca gerçek fareyi oynatın: imleç yerinden kıpırdamamalı.
        Some("engel") => std::thread::spawn(|| -> anyhow::Result<()> {
            use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
            let konum = || {
                let mut p = Default::default();
                unsafe { GetCursorPos(&mut p) }.map(|_| p)
            };
            let mut e = platform::girdi::Enjektor::default();
            e.engelle()?;
            let (bas, t, mut kayma) = (konum()?, Instant::now(), 0);
            while t.elapsed() < Duration::from_secs(10) {
                let p = konum()?;
                kayma = kayma.max((p.x - bas.x).abs()).max((p.y - bas.y).abs());
                std::thread::sleep(Duration::from_millis(5));
                e.engelle()?;
            }
            e.engeli_kaldir();
            println!("en büyük kayma: {kayma} piksel");
            Ok(())
        }).join().unwrap()?,
        Some("bekci") => {
            std::thread::sleep(Duration::from_secs(8));
            Masaustu::ac(VARSAYILAN)?.goster()?;
        }
        Some("kilit") => {
            std::process::Command::new(std::env::current_exe()?).arg("bekci").spawn()?;
            println!("önce: {}", ad());
            let t = Instant::now();
            let p = Perde::ac(PerdeKipi::TamEkran, Icerik::Metin { baslik: "Ekran kilitlendi".into(), metin: "Bu bir denemedir, birkaç saniye içinde açılacak.".into() }, std::sync::Arc::new(|t| println!("basılı: {t:?}")))?;
            println!("kilitleme {:?}, etkin masaüstü: {}", t.elapsed(), ad());
            std::thread::sleep(Duration::from_millis(700));
            // Öğrencinin bir programı Default'a dönmeye çalışırsa nöbet geri almalı.
            Masaustu::ac(VARSAYILAN)?.goster()?;
            println!("kaçış denemesi: {}", ad());
            std::thread::sleep(Duration::from_millis(600));
            println!("nöbetten sonra: {}", ad());
            let y = std::thread::spawn(|| -> anyhow::Result<_> {
                let mut y = Yakalayici::ac()?;
                for _ in 0..10 {
                    if y.bekle(Duration::from_millis(50))?.goruntu {
                        break;
                    }
                }
                Ok((y.yontem(), y.goruntu(false)[..4].to_vec()))
            });
            println!("kilit masaüstünde yakalama (sol üst BGRA): {:?}", y.join().unwrap()?);
            let (en, boy) = (1280u32, 720u32);
            let t = Instant::now();
            for n in 0..30u32 {
                let bgra = (0..en * boy).flat_map(|i| [(i % en / 5) as u8, (n * 8) as u8, (i / en / 3) as u8, 255]).collect();
                p.goster(Icerik::Goruntu(Goruntu { en, boy, bgra }));
                std::thread::sleep(Duration::from_millis(15));
            }
            println!("30 yayın karesi {:?}", t.elapsed());
            drop(p);
            println!("sonra: {}", ad());
            platform::masaustu::varsayilana_don()?;
        }
        _ => println!("yakala | kisitli | kilit"),
    }
    Ok(())
}
