//! Öğrencinin masaüstündeki teslim klasörünü öğretmene gönderme. Dosyalar öğrencide kalır.
//!
//! Klasör baştan sona öğrencinin kendi yetkisiyle okunur: içine konan bir bağlantı ona kapalı
//! dosyaları açamaz. Yanıt vermeyen bir ağ yoluna bağlanmışsa okuma sonsuza dek takılabilir; bu
//! yüzden servisin kapanışını bekletmeyen ayrı bir iş parçacığında yapılır.

use anyhow::{Context, Result, ensure};
use platform::{gunluk, oturum};
use proto::*;
use quinn::SendStream;
use std::fs::{self, File, ReadDir};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::time::timeout;

pub const KLASOR: &str = "Ödev Teslim";
/// Yüz binlerce boş klasör taramayı bitmez hale getirmesin.
const AZAMI_GIRDI: usize = 5000;
/// Öğretmenin bekleme süresinden kısa olmalı ki neden bildirilebilsin.
const SESSIZLIK: Duration = Duration::from_secs(45);
/// Takılan okuma en çok bir iş parçacığı tutar.
static SIRA: Semaphore = Semaphore::const_new(1);

/// `sabit` verilmezse o anda oturumu açık öğrencinin masaüstündeki klasör.
fn klasorde<T>(sabit: Option<&Path>, is: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let ac = |k: &Path| {
        fs::create_dir_all(k).with_context(|| format!("{KLASOR} klasörü açılamadı"))?;
        is(k)
    };
    match sabit {
        Some(k) => ac(k),
        None => {
            let o = oturum::aktif().filter(|o| oturum::kullanici(*o).is_some()).context("açık oturum yok")?;
            oturum::kullanici_olarak(o, |m| ac(&m.join(KLASOR)))
        }
    }
}

/// Klasörü önceden açar; öğrenci ödevini koyacak yeri görsün.
pub fn hazirla(sabit: Option<PathBuf>) {
    // Yanıt vermeyen bir masaüstü yolunda her bağlantıda yeni bir iş parçacığı takılmasın.
    static HAZIR: Semaphore = Semaphore::const_new(1);
    let Ok(izin) = HAZIR.try_acquire() else { return };
    std::thread::spawn(move || {
        let _izin = izin;
        if let Err(e) = klasorde(sabit.as_deref(), |_| Ok(())) {
            gunluk!("ödev klasörü: {e:#}");
        }
    });
}

enum Girdi {
    Klasor(ReadDir),
    Dosya(File, u64),
}

struct Okuyucu {
    tx: mpsc::Sender<OdevParca>,
    girdi: usize,
    dosya: usize,
    atlanan: usize,
    boyut: u64,
}

impl Okuyucu {
    fn yolla(&self, p: OdevParca) -> Result<()> {
        self.tx.blocking_send(p).ok().context("toplama yarıda kesildi")
    }

    fn gez(&mut self, liste: ReadDir, ust: &[String]) -> Result<()> {
        for g in liste {
            self.girdi += 1;
            ensure!(self.girdi <= AZAMI_GIRDI, "klasörde çok fazla dosya var, kalanı alınmadı");
            let g = g?;
            let ad = g.file_name().to_string_lossy().into_owned();
            // Office'in açık belge için tuttuğu geçici dosya ve Windows'un kendi dosyaları.
            if ad.starts_with("~$") || ["desktop.ini", "thumbs.db"].contains(&ad.to_lowercase().as_str()) {
                continue;
            }
            let yol = [ust, std::slice::from_ref(&ad)].concat();
            match self.bak(&g, &ad, yol.len()) {
                Ok(Girdi::Klasor(l)) => self.gez(l, &yol)?,
                Ok(Girdi::Dosya(f, boyut)) => self.dosya(f, boyut, yol)?,
                Err(neden) => {
                    self.atlanan += 1;
                    if self.atlanan <= ODEV_AZAMI_ATLANAN {
                        self.yolla(OdevParca::Atlandi { ad: yol.join("\\"), neden })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Alınamayacaksa nedenini döndürür.
    fn bak(&self, g: &fs::DirEntry, ad: &str, derinlik: usize) -> Result<Girdi, String> {
        let okunamadi = |e: std::io::Error| format!("okunamadı: {e}");
        dogrula::odev_adi(ad)?;
        // Bağlantıyı izlemez.
        let tur = g.file_type().map_err(okunamadi)?;
        if tur.is_symlink() {
            return Err("kısayol, dosyanın kendisi değil".into());
        }
        if derinlik > ODEV_AZAMI_DERINLIK {
            return Err("çok fazla iç içe klasör".into());
        }
        if tur.is_dir() {
            return fs::read_dir(g.path()).map(Girdi::Klasor).map_err(okunamadi);
        }
        if self.dosya == ODEV_AZAMI_DOSYA {
            return Err(format!("en fazla {ODEV_AZAMI_DOSYA} dosya toplanır"));
        }
        let f = File::open(g.path()).map_err(okunamadi)?;
        let boyut = f.metadata().map_err(okunamadi)?.len();
        if self.boyut.saturating_add(boyut) > ODEV_AZAMI_BOYUT {
            return Err(format!("toplam {} MB sınırını aşıyor", ODEV_AZAMI_BOYUT >> 20));
        }
        Ok(Girdi::Dosya(f, boyut))
    }

    fn dosya(&mut self, f: File, boyut: u64, yol: Vec<String>) -> Result<()> {
        self.dosya += 1;
        self.boyut += boyut;
        let ad = yol.join("\\");
        self.yolla(OdevParca::Dosya(yol))?;
        // Gönderilirken büyüyen dosya sınırı aşmasın.
        let mut f = f.take(boyut);
        loop {
            let mut v = vec![0; 128 * 1024];
            match f.read(&mut v) {
                Ok(0) => return self.yolla(OdevParca::Bitti),
                Ok(n) => {
                    v.truncate(n);
                    self.yolla(OdevParca::Veri(v))?;
                }
                Err(e) => return self.yolla(OdevParca::Atlandi { ad, neden: format!("okunamadı: {e}") }),
            }
        }
    }
}

fn oku(tx: mpsc::Sender<OdevParca>, sabit: Option<&Path>) -> Result<()> {
    klasorde(sabit, |k| {
        let mut o = Okuyucu { tx, girdi: 0, dosya: 0, atlanan: 0, boyut: 0 };
        o.gez(fs::read_dir(k).with_context(|| format!("{KLASOR} klasörü okunamadı"))?, &[])?;
        if o.atlanan > ODEV_AZAMI_ATLANAN {
            o.yolla(OdevParca::Atlandi { ad: format!("{} dosya daha", o.atlanan - ODEV_AZAMI_ATLANAN), neden: "liste çok uzun".into() })?;
        }
        Ok(())
    })
}

// shortcut: yarıda kesilen toplama baştan başlar; öğrenciler yüzlerce MB teslim ederse
// `dosya` modülündeki gibi kaldığı yerden sürmeli.
pub async fn gonder(yaz: &mut SendStream, sabit: Option<&Path>) -> Result<usize> {
    let mut n = 0;
    let sonuc = async {
        let sira = timeout(Duration::from_secs(10), SIRA.acquire()).await.context("önceki toplama hâlâ sürüyor")??;
        let (tx, mut rx) = mpsc::channel(4);
        let sabit = sabit.map(Path::to_path_buf);
        std::thread::spawn(move || {
            let _sira = sira;
            let r = oku(tx.clone(), sabit.as_deref()).map_err(|e| format!("{e:#}"));
            let _ = tx.blocking_send(OdevParca::Son(r));
        });
        loop {
            // Kanal `Son` gelmeden kapanırsa eksik ödev tamam sayılmaz.
            let p = timeout(SESSIZLIK, rx.recv()).await.context("klasör okunurken yanıt gelmedi")?.context("okuma yarıda kesildi")?;
            if let OdevParca::Son(r) = p {
                return r.map_err(anyhow::Error::msg);
            }
            tel::yaz(yaz, &p).await?;
            n += (p == OdevParca::Bitti) as usize;
        }
    }
    .await;
    tel::yaz(yaz, &OdevParca::Son(sonuc.as_ref().map(|_| ()).map_err(|e: &anyhow::Error| format!("{e:#}")))).await?;
    yaz.finish()?;
    sonuc.map(|()| n)
}
