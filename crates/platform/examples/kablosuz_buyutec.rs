//! Bilgisayar boştayken elle çalıştırılır: ekranı birkaç saniye büyütür, kablosuzu bir kez kapatır.
//! `kablosuz_buyutec` hepsini dener · `oku` yalnızca okur, hiçbir şeyi değiştirmez.

use platform::ekran::Yakalayici;
use platform::kablosuz::Kablosuz;
use std::fmt::Write as _;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};
use windows::Win32::UI::Magnification::*;

/// İki görüntünün ortalama farkı (0-255); `kesit` verilirse ikincinin o bölgesi büyütülmüş sayılır.
fn fark(a: &[u8], b: &[u8], (en, boy): (usize, usize), kesit: Option<(f64, f64, f64, f64)>) -> f64 {
    let (x0, y0, ken, kboy) = kesit.unwrap_or((0.0, 0.0, en as f64, boy as f64));
    let (mut t, mut n) = (0u64, 0u64);
    for y in (0..boy).step_by(7) {
        for x in (0..en).step_by(7) {
            let i = (y * en + x) * 4 + 1;
            let j = ((y0 + y as f64 * kboy / boy as f64) as usize * en + (x0 + x as f64 * ken / en as f64) as usize) * 4 + 1;
            t += a[i].abs_diff(b[j]) as u64;
            n += 1;
        }
    }
    t as f64 / n as f64
}

fn buyutec(r: &mut String) -> anyhow::Result<()> {
    let mut y = Yakalayici::ac()?;
    let (en, boy) = y.boyut();
    for _ in 0..10 {
        y.bekle(Duration::from_millis(50))?;
    }
    let once = y.goruntu(false).to_vec();
    writeln!(r, "yakalama {} {en}x{boy}, büyüteç şu an {:?}", y.yontem(), y.buyutec())?;
    unsafe { MagInitialize() }.ok()?;
    let (mut hata, mut kare, mut baska_surec) = (0, 0, String::new());
    let bas = Instant::now();
    for n in 0..100 {
        unsafe { MagSetFullscreenTransform(2.0, 200 + n, 100 + n) }.ok()?;
        match y.bekle(Duration::from_millis(30)) {
            Ok(d) => kare += d.goruntu as u32,
            Err(_) => {
                hata += 1;
                y = Yakalayici::ac()?;
            }
        }
        if n == 50 {
            let c = std::process::Command::new(std::env::current_exe()?).arg("oku").output()?;
            baska_surec = String::from_utf8_lossy(&c.stdout).lines().next().unwrap_or_default().to_string();
        }
    }
    let _ = y.bekle(Duration::from_millis(100));
    let (bolge, sonra) = (y.buyutec(), y.goruntu(false).to_vec());
    unsafe { MagSetFullscreenTransform(1.0, 0, 0) }.ok()?;
    writeln!(r, "büyütülürken {:?}: {kare} kare, {hata} kesilme, bölge {bolge:?}", bas.elapsed())?;
    writeln!(r, "başka süreçten: {baska_surec}")?;
    let boyut = (en as usize, boy as usize);
    writeln!(r, "yakalanan, düz ekrana göre fark {:.1}, büyütülmüşe göre fark {:.1}", fark(&sonra, &once, boyut, None), fark(&sonra, &once, boyut, bolge))?;
    Ok(())
}

fn kablosuz(r: &mut String) -> anyhow::Result<()> {
    let k = Kablosuz::ac().ok_or_else(|| anyhow::anyhow!("kablosuz yok"))?;
    let Some(ag) = k.yol(Ipv4Addr::new(192, 0, 2, 1)) else { anyhow::bail!("bu bilgisayar ağa kablosuzdan bağlı değil") };
    writeln!(r, "kapatma isteği kabul edildi: {}", k.hepsinin_radyosu(false))?;
    std::thread::sleep(Duration::from_secs(3));
    writeln!(r, "kapandı: {}", !k.bagli_mi(&ag))?;
    let (bas, mut tur) = (Instant::now(), 0);
    while !k.bagli_mi(&ag) && bas.elapsed() < Duration::from_secs(40) {
        if let Some(n) = k.geri_getir(&ag, true, tur % 8 == 7) {
            writeln!(r, "{:>5} ms: {n}", bas.elapsed().as_millis())?;
        }
        tur += 1;
        std::thread::sleep(Duration::from_secs(2));
    }
    writeln!(r, "geri bağlandı: {} ({} ms)", k.bagli_mi(&ag), bas.elapsed().as_millis())?;
    // Bir şey ters gittiyse kablosuz kapalı kalmasın.
    k.hepsinin_radyosu(true);
    Ok(())
}

fn main() -> anyhow::Result<()> {
    platform::surec_hazirla();
    if std::env::args().nth(1).as_deref() == Some("oku") {
        println!("bölge {:?}", Yakalayici::ac()?.buyutec_oku());
        if let Some(k) = Kablosuz::ac() {
            println!("yol kablosuz: {}", k.yol(Ipv4Addr::new(192, 0, 2, 1)).is_some());
            k.hizlandir(true);
            println!("düşük gecikme kipi açılabiliyor: {}", k.hizli_mi());
            k.hizlandir(false);
            println!("kapatınca: {}", k.hizli_mi());
        }
        return Ok(());
    }
    println!("Ekran birkaç saniye büyüyecek, sonra kablosuz kapanıp kendiliğinden açılacak. Bir dakika bekleyin.");
    let mut r = String::new();
    for (ad, f) in [("BÜYÜTEÇ", buyutec as fn(&mut String) -> anyhow::Result<()>), ("KABLOSUZ", kablosuz)] {
        writeln!(r, "{ad}")?;
        if let Err(e) = f(&mut r) {
            writeln!(r, "HATA: {e:#}")?;
        }
    }
    let _ = unsafe { MagSetFullscreenTransform(1.0, 0, 0) };
    let yol = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kablosuz-buyutec.txt");
    std::fs::write(&yol, &r)?;
    println!("{r}\nBitti; sonuç kablosuz-buyutec.txt dosyasına yazıldı. Kapatmak için Enter'a basın.");
    let _ = std::io::stdin().read_line(&mut String::new());
    Ok(())
}
