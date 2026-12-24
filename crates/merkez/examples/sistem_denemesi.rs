//! Kurulum paketini GERÇEKTEN kurar, SYSTEM servisini dener ve kaldırır. Yönetici ister.
//! Ekranı birkaç kez, toplam iki dakika kadar kilitler. Sonuç: `sistem-denemesi.txt`

use anyhow::{Context, Result, bail, ensure};
use merkez::{Merkez, Olay};
use proto::kisit::{Internet, Kisit};
use proto::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const POLITIKA: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System";

/// Deneme nasıl biterse bitsin (panik dahil) bilgisayar kilitli kalmasın.
struct Koruma;
impl Drop for Koruma {
    fn drop(&mut self) {
        if Path::new(KALDIR).exists() {
            let _ = Command::new(KALDIR).arg("/S").status();
        }
    }
}
const KALDIR: &str = r"C:\Program Files\SinifYonetim\kaldir.exe";

struct Rapor(Mutex<std::fs::File>);
impl Rapor {
    fn yaz(&self, m: impl std::fmt::Display) {
        println!("{m}");
        let _ = writeln!(self.0.lock().unwrap(), "{m}");
    }

    async fn bekle(&self, ne: &str, sn: u64, mut f: impl FnMut() -> bool) -> Result<()> {
        let t = Instant::now();
        while !f() {
            ensure!(t.elapsed() < Duration::from_secs(sn), "OLMADI: {ne}");
            sleep(Duration::from_millis(20)).await;
        }
        self.yaz(format_args!("tamam: {ne} ({} ms)", t.elapsed().as_millis()));
        Ok(())
    }
}

/// `(başarılı mı, çıktı)`
fn calistir(exe: &str, args: &[&str]) -> (bool, String) {
    match Command::new(exe).args(args).output() {
        Ok(c) => (c.status.success(), String::from_utf8_lossy(&c.stdout).trim().to_string()),
        Err(e) => (false, e.to_string()),
    }
}

fn servis_var() -> bool {
    calistir("sc", &["query", "SinifYonetim"]).0
}

fn gorev_yoneticisi_kapali() -> bool {
    calistir("reg", &["query", POLITIKA, "/v", "DisableTaskMgr"]).1.contains("0x1")
}

fn sor(s: &str) -> String {
    print!("{s} ");
    let _ = std::io::stdout().flush();
    let mut c = String::new();
    let _ = std::io::stdin().read_line(&mut c);
    c.trim().to_string()
}

/// Ctrl+Alt+K
const TUSLAR: [u8; 3] = [0x1D, 0x38, 0x25];

/// Bu süreç, öğrencinin faresinin yerine geçer: imleci oynatabiliyor mu?
fn fare_calisiyor() -> bool {
    let konum = || calistir("powershell", &["-NoProfile", "-Command", "Add-Type -AssemblyName System.Windows.Forms; [string][System.Windows.Forms.Cursor]::Position"]).1;
    let oynat = |n| drop(std::thread::spawn(move || drop(platform::girdi::Enjektor::default().uygula(Girdi::FareTasi { x: n, y: n }))).join());
    oynat(20_000);
    let bir = konum();
    oynat(40_000);
    bir != konum()
}

/// Öğrencinin yetkisiyle, ekranı 15 saniye boyunca durmadan kendi masaüstüne geri çevirir.
fn saldirgan() {
    let bas = Instant::now();
    while bas.elapsed() < Duration::from_secs(15) {
        let _ = platform::masaustu::Masaustu::ac(platform::masaustu::VARSAYILAN).and_then(|m| m.goster());
        std::thread::sleep(Duration::from_millis(2));
    }
}

async fn kilitten_kacma(r: &Rapor, m: &Merkez, hepsi: &[String]) -> Result<()> {
    println!("\n>>> Bir program 15 saniye boyunca kilidi aşmaya çalışacak. Ekran saniyede bir titreyebilir.");
    println!(">>> Masaüstünüzü görebilirsiniz ama fareniz ve klavyeniz çalışmamalı.");
    sor(">>> Hazır olunca Enter'a basın.");
    m.kilitle(hepsi, Some("Sistem denemesi: kilitten kaçma."))?;
    r.bekle("kilit", 5, || m.gorunum().cihazlar[0].kilitli).await?;
    let k = Komut::UygulamaAc { yol: std::env::current_exe()?.display().to_string(), argumanlar: vec!["saldirgan".into()] };
    m.komut(&hepsi[0], k).await.map_err(|e| anyhow::anyhow!("{e:#}"))?;
    let bas = Instant::now();
    let kapandi = r.bekle("kaçma denemesinde fare kapandı", 5, || !fare_calisiyor()).await;
    let mut acik = 0;
    while kapandi.is_ok() && bas.elapsed() < Duration::from_secs(12) {
        acik += fare_calisiyor() as u32;
    }
    let acildi = r.bekle("saldırı bitince fare açıldı", 30, fare_calisiyor).await;
    let kilitli = m.gorunum().cihazlar[0].kilitli;
    m.kilitle(hepsi, None)?;
    r.bekle("kilit açma", 5, || !m.gorunum().cihazlar[0].kilitli).await?;
    kapandi?;
    ensure!(acik == 0, "saldırı sırasında fare {acik} kez çalıştı");
    ensure!(kilitli, "saldırı kilidi kaldırdı");
    r.yaz(format_args!("SORU: saldırıda masaüstü kullanılabildi -> {}", sor("O sırada masaüstünüzde bir şeye tıklayabildiniz veya yazabildiniz mi? (h, ya da nasıl)")));
    acildi
}

async fn denetim_ve_kombinasyon(r: &Rapor, m: &Merkez, hepsi: &[String]) -> Result<()> {
    let c = &hepsi[0];
    ensure!(fare_calisiyor(), "fare denemesi baştan çalışmıyor; denemede fareye dokunmayın");
    println!("\n>>> 20 saniye boyunca fareniz ve klavyeniz çalışmayacak. Deneyin; Ctrl+Alt+Del'e basıp Esc'e de basın.");
    sor(">>> Hazır olunca Enter'a basın.");
    m.izle(true, Some((c.clone(), Izleme::Odak)), false);
    m.denetle(true);
    r.bekle("öğrencinin faresi kapandı", 10, || !fare_calisiyor()).await?;
    sleep(Duration::from_secs(20)).await;
    let kapali = !fare_calisiyor();
    m.denetle(false);
    r.bekle("öğrencinin faresi açıldı", 10, fare_calisiyor).await?;
    ensure!(kapali, "öğrencinin faresi denetim sırasında açıldı");
    r.yaz(format_args!("SORU: denetimde fare ve klavye çalıştı -> {}", sor("O sırada fareniz veya klavyeniz masaüstünde bir işe yaradı mı? (h, ya da nasıl)")));

    m.kilitle(hepsi, Some("Sistem denemesi: birkaç saniye içinde tuş kombinasyonuyla açılacak."))?;
    r.bekle("kilit", 5, || m.gorunum().cihazlar[0].kilitli).await?;
    m.denetle(true);
    sleep(Duration::from_secs(2)).await;
    for basili in [true, false] {
        TUSLAR.iter().for_each(|k| m.girdi(c, Girdi::Tus { kod: *k as u16, basili }));
    }
    let r2 = r.bekle("kombinasyon kilidi açtı", 5, || !m.gorunum().cihazlar[0].kilitli && !m.gorunum().cihazlar[0].kilit_istendi).await;
    m.izle(true, None, false);
    r2?;
    r.bekle("kilitten sonra da fare açıldı", 10, fare_calisiyor).await
}

/// Konsol haber vermeden yok olur: kilit kalmalı, bilgisayarın başındaki kombinasyon açmalı.
async fn konsol_cokmesi(r: &Rapor, m: Arc<Merkez>, rt: tokio::runtime::Runtime, klasor: &Path) -> Result<Arc<Merkez>> {
    let hepsi = [m.gorunum().cihazlar[0].kimlik.clone()];
    println!("\n>>> Son kilit: ekrandaki yazıyı izleyin. Takılırsa en geç iki dakika içinde kendiliğinden açılır.");
    sor(">>> Hazır olunca Enter'a basın.");
    m.kilitle(&hepsi, Some("Öğretmen bilgisayarı çökmüş sayılıyor. Bir dakika hiçbir şeye basmadan bekleyin, sonra Ctrl + Alt + K tuşlarına birlikte basın."))?;
    r.bekle("kilit", 5, || m.gorunum().cihazlar[0].kilitli).await?;
    r.bekle("Görev Yöneticisi kısıtlandı", 3, gorev_yoneticisi_kapali).await?;
    rt.shutdown_background();
    drop(m);
    sleep(Duration::from_secs(55)).await;
    let kaldi = gorev_yoneticisi_kapali();
    let acildi = r.bekle("öğretmen yokken kombinasyon kilidi açtı", 60, || !gorev_yoneticisi_kapali()).await;
    // Kombinasyon çalışmadıysa da kilit burada açılır: yeni konsol kilit istemez.
    let mut kalan = 20;
    let m = loop {
        match Merkez::ac(klasor, QUIC_PORT, KESIF_PORT).await {
            Ok(m) => break m,
            Err(e) if kalan == 0 => return Err(e),
            // Eski konsolun bağlantı noktası henüz boşalmamış olabilir.
            Err(_) => sleep(Duration::from_millis(500)).await,
        }
        kalan -= 1;
    };
    r.bekle("yeni konsola bağlandı ve kilit yok", 60, || m.gorunum().cihazlar.first().is_some_and(|c| c.bagli && !c.kilitli) && !gorev_yoneticisi_kapali()).await?;
    ensure!(kaldi, "kilit 55 saniye dolmadan açıldı (tuşlara erken basmadıysanız hata)");
    acildi.map(|_| m)
}

/// Öğrencinin kendi yetkisiyle bir cmd satırı çalıştırır ve çıktısını döndürür.
async fn ogrenci_olarak(m: &Merkez, c: &str, kok: &Path, satir: &str) -> Result<String> {
    let cikti = kok.join("cikti.txt");
    let _ = std::fs::remove_file(&cikti);
    let bat = kok.join("is.cmd");
    std::fs::write(&bat, format!("@chcp 65001 >nul\r\n@({satir}) > \"{0}.x\" 2>&1\r\n@ren \"{0}.x\" cikti.txt\r\n", cikti.display()))?;
    let k = Komut::UygulamaAc { yol: r"C:\Windows\System32\cmd.exe".into(), argumanlar: vec!["/c".into(), bat.display().to_string()] };
    m.komut(c, k).await.map_err(|e| anyhow::anyhow!("{e:#}"))?;
    // Engellenen bağlantı ve ilk kez açılan tarayıcı yavaş yanıt verir.
    for _ in 0..600 {
        if let Ok(v) = std::fs::read(&cikti) {
            return Ok(String::from_utf8_lossy(&v).trim().to_string());
        }
        sleep(Duration::from_millis(50)).await;
    }
    bail!("öğrenci yetkisiyle çalışan komut çıktı vermedi")
}

fn site_politikasi() -> String {
    [r"Google\Chrome", r"Microsoft\Edge"].map(|t| calistir("reg", &["query", &format!(r"HKLM\SOFTWARE\Policies\{t}"), "/s"]).1.lines().filter(|s| s.contains("REG_")).collect::<String>()).concat()
}

fn tarayici_yedegi_var() -> bool {
    calistir("reg", &["query", r"HKLM\SOFTWARE\SinifYonetim\TarayiciYedek"]).0
}

/// İnternet, site, program ve USB kısıtlaması; öğrencinin kendi yetkisiyle.
async fn kisitlama(r: &Rapor, m: &Merkez, hepsi: &[String], kok: &Path) -> Result<()> {
    let c = &hepsi[0];
    println!("\n>>> Şimdi kısıtlamalar denenecek (yaklaşık bir dakika). Ekran kilitlenmez.");
    println!(">>> İnternet birkaç kez kesilir, açık Chrome ve Edge pencereleri KAPANIR, USB diskler kısa süre açılmaz.");
    sor(">>> Tarayıcıdaki ve USB'deki işinizi kaydedip kapatın, sonra Enter'a basın.");
    let sorun = || m.gorunum().cihazlar[0].kisit_hatasi.clone();
    let uygula = async |k: Kisit| -> Result<()> {
        m.kisitla(hepsi, k)?;
        // Tarayıcıların kapatılması 5 saniye sürebilir.
        sleep(Duration::from_secs(7)).await;
        ensure!(sorun().is_none(), "kısıtlama uygulanamadı: {:?}", sorun());
        ensure!(m.gorunum().cihazlar[0].bagli, "kısıtlama öğretmen bağlantısını kesti");
        Ok(())
    };
    let ag_acik = async || Ok::<_, anyhow::Error>(ogrenci_olarak(m, c, kok, "curl -s -m 8 -o nul -w %%{http_code} https://example.com").await?.contains("200"));
    ensure!(ag_acik().await?, "internet zaten yok; kısıtlama denenemedi");
    let onceki = site_politikasi();

    uygula(Kisit { internet: Internet::Kapali, ..Default::default() }).await?;
    ensure!(!ag_acik().await?, "internet kapalıyken siteye ulaşıldı");
    r.yaz("tamam: internet kapandı, öğretmen bağlantısı sürüyor");

    let edge = [r"C:\Program Files (x86)", r"C:\Program Files"].map(|k| format!(r"{k}\Microsoft\Edge\Application\msedge.exe")).into_iter().find(|y| Path::new(y).exists()).context("Edge yok")?;
    let sayfa = async |s: &str| {
        let satir = format!("start \"\" /b /wait \"{edge}\" --headless=new --disable-gpu --no-first-run --user-data-dir=\"{}\" --dump-dom {s}", kok.join("edge").display());
        Ok::<_, anyhow::Error>(ogrenci_olarak(m, c, kok, &satir).await?.contains("Example Domain"))
    };
    uygula(Kisit { internet: Internet::Yalniz(vec!["example.com".into()]), ..Default::default() }).await?;
    let (izinli, oteki, program) = (sayfa("https://example.com").await?, sayfa("https://example.org").await?, ag_acik().await?);
    ensure!(izinli && !oteki && !program, "yalnızca izinli site: izinli açıldı={izinli}, öteki açıldı={oteki}, tarayıcı dışı program çıktı={program}");
    r.yaz("tamam: yalnızca izinli site açılıyor, başka program internete çıkamıyor");
    uygula(Kisit { internet: Internet::Haric(vec!["example.com".into()]), ..Default::default() }).await?;
    let (yasak, oteki) = (sayfa("https://example.com").await?, sayfa("https://example.org").await?);
    ensure!(!yasak && oteki, "yasaklı site: yasaklı açıldı={yasak}, öteki açıldı={oteki}");
    r.yaz("tamam: yasaklı site açılmıyor, ötekiler açılıyor");

    let oyun = kok.join("yasakdeneme.exe");
    std::fs::copy(r"C:\Windows\System32\PING.EXE", &oyun)?;
    let calisiyor = || calistir("tasklist", &["/FI", "IMAGENAME eq yasakdeneme.exe"]).1.contains("yasakdeneme");
    m.komut(c, Komut::UygulamaAc { yol: oyun.display().to_string(), argumanlar: vec!["-n".into(), "60".into(), "127.0.0.1".into()] }).await?;
    r.bekle("deneme programı açıldı", 5, calisiyor).await?;
    m.kisitla(hepsi, Kisit { uygulamalar: vec!["yasakdeneme".into()], ..Default::default() })?;
    r.bekle("yasak program kapandı", 5, || !calisiyor()).await?;

    uygula(Kisit { usb: true, ..Default::default() }).await?;
    r.yaz(format_args!("SORU: engelliyken USB açıldı -> {}", sor(">>> USB belleğiniz varsa takıp açmayı deneyin. Açıldı mı? (e/h, bellek yoksa: yok)")));
    ensure!(sorun().is_none(), "USB: {:?}", sorun());

    m.kisitla(hepsi, Kisit::default())?;
    sleep(Duration::from_secs(2)).await;
    ensure!(ag_acik().await?, "kısıtlama kalkınca internet geri gelmedi");
    ensure!(site_politikasi() == onceki && !tarayici_yedegi_var(), "site listeleri eski haline dönmedi");
    r.yaz(format_args!("SORU: engel kalkınca USB açıldı -> {}", sor(">>> USB şimdi açılıyor mu? (e/h, bellek yoksa: yok)")));
    r.yaz("tamam: bütün kısıtlamalar kalktı");
    Ok(())
}

/// Öğrencinin masaüstündeki teslim klasörü.
fn teslim_klasoru() -> Result<PathBuf> {
    use platform::oturum;
    oturum::kullanici_olarak(oturum::aktif().context("açık oturum yok")?, |m| Ok(m.join("Ödev Teslim")))
}

/// Öğrenci ödevinin yanına kimlik klasörüne giden bir bağlantı koyar; yalnızca ödev gelmeli.
async fn odev(r: &Rapor, m: &Arc<Merkez>, hepsi: &[String], kok: &Path) -> Result<()> {
    let teslim = teslim_klasoru()?;
    r.bekle("Ödev Teslim klasörü masaüstünde", 20, || teslim.is_dir()).await?;
    let (dosya, bag) = (teslim.join("sinif-odev-denemesi.txt"), teslim.join("sinif-odev-bag"));
    ensure!(!dosya.exists() && !bag.exists(), "önceki denemenin dosyaları duruyor: {}", teslim.display());
    let sonuc = async {
        ogrenci_olarak(m, &hepsi[0], kok, &format!("echo deneme> \"{}\" & mklink /J \"{}\" C:\\ProgramData\\SinifYonetim", dosya.display(), bag.display())).await?;
        ensure!(dosya.exists() && std::fs::symlink_metadata(&bag).is_ok(), "deneme dosyaları konamadı");
        let (yol, s) = m.odev_topla(hepsi, &kok.join("odev"), "deneme").await?;
        ensure!(s[0].hata.is_none(), "ödev toplanamadı: {:?}", s[0].hata);
        ensure!(s[0].atlanan.iter().any(|a| a.starts_with("sinif-odev-bag")), "bağlantı atlanmadı: {:?}", s[0].atlanan);
        let pc = std::fs::read_dir(yol.context("hiç ödev gelmedi")?)?.next().context("bilgisayar klasörü yok")??.path();
        ensure!(std::fs::read_to_string(pc.join("sinif-odev-denemesi.txt"))?.trim() == "deneme" && !pc.join("sinif-odev-bag").exists(), "toplanan dosyalar yanlış");
        Ok(())
    }
    .await;
    // Bağlantının yalnızca kendisi silinir, gösterdiği klasör değil.
    let _ = std::fs::remove_dir(&bag);
    let _ = std::fs::remove_file(&dosya);
    sonuc?;
    r.yaz("tamam: ödev öğrencinin yetkisiyle toplandı, kapalı klasöre giden bağlantı izlenmedi");
    Ok(())
}

async fn adimlar(r: &Rapor, m: &Arc<Merkez>, kok: &Path, kurulum: &Path) -> Result<()> {
    m.kayit_penceresi(true);
    m.kombinasyon_ayarla(TUSLAR.into())?;
    let kayit = kok.join("kayit.json");
    std::fs::write(&kayit, m.kayit_dosyasi()?)?;
    let d = Command::new(kurulum).arg("/S").arg(format!("/KAYIT={}", kayit.display())).status()?;
    ensure!(d.success(), "kurulum başarısız: {d}");
    r.yaz("tamam: sessiz kurulum");
    let (_, s) = calistir("sc", &["qc", "SinifYonetim"]);
    ensure!(s.contains("LocalSystem"), "servis SYSTEM değil: {s}");

    r.bekle("kayıt isteği", 30, || !m.gorunum().bekleyenler.is_empty()).await?;
    let b = m.gorunum().bekleyenler.remove(0);
    let (_, durum) = calistir(r"C:\Program Files\SinifYonetim\servis.exe", &["durum"]);
    ensure!(durum.contains(&b.kod), "onay kodu tutmuyor: {durum}");
    m.kaydi_onayla(&[b.kimlik]);
    r.bekle("bağlantı ve oturumdaki ajan", 30, || m.gorunum().cihazlar.first().is_some_and(|c| c.bagli && c.ekran_sorunu.is_none() && c.ram > 0)).await?;
    let c = m.gorunum().cihazlar[0].kimlik.clone();
    let hepsi = [c.clone()];
    m.izle(true, None, false);
    r.bekle("küçük resim (SYSTEM ajan)", 10, || m.izgara(&c).is_some()).await?;

    let kim = ogrenci_olarak(m, &c, kok, "whoami").await?;
    ensure!(!kim.to_lowercase().contains("system"), "program SYSTEM olarak açıldı: {kim}");
    r.yaz("tamam: programlar öğrencinin yetkisiyle açılıyor");
    let o = ogrenci_olarak(m, &c, kok, "taskkill /F /IM ajan.exe").await?;
    r.yaz(format_args!("öğrenci ajanı kapatmayı dener: {o}"));
    let o = ogrenci_olarak(m, &c, kok, "sc stop SinifYonetim").await?;
    r.yaz(format_args!("öğrenci servisi durdurmayı dener: {}", o.replace("\r\n", " ")));
    let o = ogrenci_olarak(m, &c, kok, r"dir C:\ProgramData\SinifYonetim").await?;
    ensure!(!o.contains("kimlik.json"), "öğrenci kimlik dosyalarını görebiliyor");
    r.yaz("tamam: kimlik klasörü öğrenciye kapalı");
    ensure!(calistir("sc", &["query", "SinifYonetim"]).1.contains("RUNNING") && m.gorunum().cihazlar[0].bagli, "servis durmuş");

    let ornek = kok.join("sinif-denemesi.txt");
    std::fs::write(&ornek, "deneme")?;
    let mut olaylar = m.olaylar();
    m.dosya_gonder(&hepsi, ornek).await?;
    let hata = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match olaylar.recv().await {
                Ok(Olay::Dosya { hata: Some(h), .. }) => return Some(h),
                Ok(Olay::Dosya { yuzde: 100, .. }) => return None,
                _ => {}
            }
        }
    })
    .await?;
    ensure!(hata.is_none(), "dosya: {hata:?}");
    let gelen = platform::kurulum::klasorler().1.join("sinif-denemesi.txt");
    let o = ogrenci_olarak(m, &c, kok, &format!("type \"{0}\" & echo x>> \"{0}\"", gelen.display())).await?;
    ensure!(o.starts_with("deneme") && std::fs::read(&gelen)? == b"deneme", "gelen dosya izinleri yanlış: {o}");
    r.yaz("tamam: gelen dosyayı öğrenci okuyabiliyor, değiştiremiyor");

    odev(r, m, &hepsi, kok).await?;
    kisitlama(r, m, &hepsi, kok).await?;

    println!("\n>>> Ekran 15 saniye kilitlenecek. Kilitliyken şunları deneyin:");
    println!(">>> Ctrl+Alt+Del (sonra Esc), Win+L, Alt+Tab, Ctrl+Shift+Esc, Win+D");
    sor(">>> Açık işinizi kaydedin ve hazır olunca Enter'a basın.");
    m.kilitle(&hepsi, Some("Sistem denemesi: 15 saniye sonra kendiliğinden açılır."))?;
    r.bekle("kilit", 5, || m.gorunum().cihazlar[0].kilitli).await?;
    r.bekle("Görev Yöneticisi kısıtlandı", 3, gorev_yoneticisi_kapali).await?;
    sleep(Duration::from_secs(15)).await;
    ensure!(m.gorunum().cihazlar[0].kilitli, "kilit kendiliğinden kalktı");
    m.kilitle(&hepsi, None)?;
    r.bekle("kilit açma", 5, || !m.gorunum().cihazlar[0].kilitli).await?;
    r.bekle("kısıtlama geri alındı", 5, || !gorev_yoneticisi_kapali()).await?;
    for s in [
        "Ctrl+Alt+Del ekranında Görev Yöneticisi, Kilitle veya Oturumu kapat görünüyor muydu? (e/h)",
        "Esc'ten sonra kilit ekranı geri geldi mi? (e/h)",
        "Kilitliyken herhangi bir yolla masaüstünüze ulaşabildiniz mi? (h, ya da nasıl)",
    ] {
        r.yaz(format_args!("SORU: {s} -> {}", sor(s)));
    }

    denetim_ve_kombinasyon(r, m, &hepsi).await?;
    kilitten_kacma(r, m, &hepsi).await?;

    println!("\n>>> Ekran yeniden kilitlenecek. HEMEN Ctrl+Alt+Del'e basın ve o ekranda 10 saniye bekleyin, sonra Esc'e basın.");
    println!(">>> Kilit, siz o ekrandayken kaldırılacak; Esc'ten sonra masaüstünüz gelmeli.");
    println!(">>> Boş bir ekranda kalırsanız: Ctrl+Alt+Del → sağ alttaki güç düğmesi → Yeniden başlat.");
    sor(">>> Hazır olunca Enter'a basın.");
    m.kilitle(&hepsi, Some("Şimdi Ctrl+Alt+Del'e basın, 10 saniye bekleyin, sonra Esc'e basın."))?;
    r.bekle("kilit", 5, || m.gorunum().cihazlar[0].kilitli).await?;
    sleep(Duration::from_secs(7)).await;
    m.kilitle(&hepsi, None)?;
    r.bekle("kilit açma", 5, || !m.gorunum().cihazlar[0].kilitli).await?;
    r.yaz(format_args!("SORU: Esc'ten sonra masaüstü geldi -> {}", sor("Esc'ten sonra masaüstünüz kendiliğinden geldi mi? (e/h)")));

    sor("\n>>> Şimdi ekran yaklaşık 10 saniye daha kilitlenecek; bu sırada servis zorla kapatılacak. Enter'a basın.");
    m.kilitle(&hepsi, Some("Sistem denemesi: servis çökmesi."))?;
    r.bekle("kilit", 5, || m.gorunum().cihazlar[0].kilitli).await?;
    ensure!(calistir("taskkill", &["/F", "/IM", "servis.exe"]).0, "servis öldürülemedi");
    r.bekle("çökme görüldü", 15, || !m.gorunum().cihazlar[0].bagli).await?;
    r.bekle("servis kendiliğinden dönüp kilidi geri kurdu", 40, || m.gorunum().cihazlar[0].bagli && m.gorunum().cihazlar[0].kilitli).await?;
    m.kilitle(&hepsi, None)?;
    r.bekle("kilit açma", 5, || !m.gorunum().cihazlar[0].kilitli).await?;
    r.bekle("kısıtlama geri alındı", 5, || !gorev_yoneticisi_kapali()).await?;
    Ok(())
}

/// `teslim`: denemeden önce olmayan, bu yüzden boşsa silinecek ödev klasörü.
async fn kaldir(r: &Rapor, teslim: Option<PathBuf>) -> Result<()> {
    let (ozel, gelen) = platform::kurulum::klasorler();
    if Path::new(KALDIR).exists() {
        Command::new(KALDIR).arg("/S").status()?;
        r.bekle("kaldırma", 40, || !servis_var() && !ozel.exists() && !Path::new(KALDIR).exists()).await?;
    }
    let _ = std::fs::remove_file(gelen.join("sinif-denemesi.txt"));
    // Yalnızca boşsa silinirler.
    let _ = std::fs::remove_dir(&gelen);
    if let Some(t) = teslim {
        let _ = std::fs::remove_dir(t);
    }
    ensure!(!gorev_yoneticisi_kapali(), "kısıtlama kalmış");
    let yedek = calistir("reg", &["query", r"HKLM\SOFTWARE\SinifYonetim\PolitikaYedek", "/s"]).1;
    ensure!(!yedek.contains("Disable"), "politika yedeği kalmış: {yedek}");
    ensure!(!tarayici_yedegi_var(), "site listesi yedeği kalmış");
    r.yaz("tamam: kısıtlama ve servis kalmadı");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("saldirgan") {
        saldirgan();
        return Ok(());
    }
    let proje = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize()?;
    let proje = PathBuf::from(proje.to_string_lossy().trim_start_matches(r"\\?\"));
    let r = Rapor(Mutex::new(std::fs::File::create(proje.join("sistem-denemesi.txt"))?));
    let sonuc = async {
        ensure!(calistir("net", &["session"]).0, "yönetici olarak çalıştırın");
        // Gerçek bir kurulumun kaydını silmemek için.
        ensure!(!servis_var() && !platform::kurulum::klasorler().0.exists(), "bu bilgisayarda öğrenci programı zaten kurulu; deneme onu silerdi");
        let teslim = teslim_klasoru().ok().filter(|t| !t.exists());
        let _koruma = Koruma;
        let kok = std::env::temp_dir().join(format!("sinif-sistem-{}", std::process::id()));
        let klasor = kok.join("ogretmen");
        // Ayrı çalışma zamanı: çökmüş gibi, öğrenciye haber vermeden yok edilebilir.
        let rt = tokio::runtime::Runtime::new()?;
        let k = klasor.clone();
        let m = rt.spawn(async move { Merkez::ac(&k, QUIC_PORT, KESIF_PORT).await }).await?.context("öğretmen konsolu açıksa kapatın")?;
        let a = match adimlar(&r, &m, &kok, &proje.join(r"dagitim\Kursu-Ogrenci.exe")).await {
            Ok(()) => match konsol_cokmesi(&r, m, rt, &klasor).await {
                Ok(m) => {
                    m.kapat().await;
                    Ok(())
                }
                Err(e) => Err(e),
            },
            Err(e) => {
                m.kapat().await;
                rt.shutdown_background();
                Err(e)
            }
        };
        if a.is_err() {
            for g in ["servis.log", "ajan.log"] {
                r.yaz(format_args!("--- {g}\n{}", std::fs::read_to_string(platform::kurulum::klasorler().0.join(g)).unwrap_or_default()));
            }
        }
        let b = kaldir(&r, teslim).await;
        let _ = std::fs::remove_dir_all(&kok);
        a.and(b)
    }
    .await;
    match &sonuc {
        Ok(()) => r.yaz("SONUÇ: hepsi geçti"),
        Err(e) => r.yaz(format_args!("SONUÇ: BAŞARISIZ: {e:#}")),
    }
    sor("Kapatmak için Enter'a basın.");
    Ok(())
}
