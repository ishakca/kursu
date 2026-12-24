//! Öğrencilerin teslim klasörlerini öğretmen bilgisayarına toplama.
//!
//! Gelen adlar ve içerik güvenilmezdir: her ad denetlenir, dosyalar internetten inmiş gibi işaretlenir.

use crate::{Merkez, Olay, kirp};
use ag::tasima::oncelik;
use anyhow::{Context, Result, bail, ensure};
use proto::*;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

/// Yavaş davranan bir öğrenci sırayı ötekilere kapatmasın.
const AZAMI_SURE: Duration = Duration::from_secs(15 * 60);
/// Bayt/saniye. Bundan yavaşı ya kopmak üzeredir ya da sırayı bilerek tutuyordur.
const ASGARI_HIZ: u64 = 10 * 1024;
const SESSIZLIK: Duration = Duration::from_secs(60);
/// Öğrenciden gelen ad noktayla başlayamadığı için çakışmaz.
const YARIM: &str = ".yarim";
/// Öğretmenin diski bundan az kalana dek doldurulmaz.
const BOS_KALSIN: u64 = 2 << 30;

#[derive(Debug, Clone, Default, Serialize)]
pub struct OdevSonucu {
    pub cihaz: String,
    pub dosya: usize,
    /// `ad: neden`
    pub atlanan: Vec<String>,
    /// Doluysa toplama yarıda kaldı; `dosya` kadarı yine de alınmıştır.
    pub hata: Option<String>,
}

impl Merkez {
    /// Ödevleri `ust/<ad>/<bilgisayar>` altına toplar; açılan klasörü ve her bilgisayarın sonucunu
    /// döndürür. Hiç dosya gelmediyse klasör bırakılmaz.
    pub async fn odev_topla(self: &Arc<Self>, cihazlar: &[String], ust: &Path, ad: &str) -> Result<(Option<PathBuf>, Vec<OdevSonucu>)> {
        fs::create_dir_all(ust).await.context("ödev klasörü açılamadı")?;
        let kok = bos_klasor(ust, &dogrula::klasor_adi(ad)).await?;
        let (biten, toplam) = (Arc::new(AtomicUsize::new(0)), cihazlar.len());
        let isler: Vec<_> = cihazlar
            .iter()
            .map(|c| {
                let (m, c, kok, biten) = (self.clone(), c.clone(), kok.clone(), biten.clone());
                tokio::spawn(async move {
                    let mut a = Alici { sonuc: OdevSonucu { cihaz: c.clone(), ..Default::default() }, ..Default::default() };
                    let r = m.tek_topla(&c, &kok, &mut a).await;
                    a.birak().await;
                    if let Some(k) = &a.klasor {
                        // Dosya gelmediyse içinde en çok boş klasör vardır.
                        if a.sonuc.dosya == 0 {
                            let _ = fs::remove_dir_all(k).await;
                        }
                    }
                    a.sonuc.hata = r.err().map(|e| format!("{e:#}"));
                    m.bildir(Olay::Odev { biten: biten.fetch_add(1, Ordering::Relaxed) + 1, toplam });
                    a.sonuc
                })
            })
            .collect();
        let mut sonuclar = Vec::with_capacity(isler.len());
        for i in isler {
            sonuclar.push(i.await?);
        }
        let bos = fs::remove_dir(&kok).await.is_ok();
        Ok(((!bos).then_some(kok), sonuclar))
    }

    async fn tek_topla(&self, cihaz: &str, kok: &Path, a: &mut Alici) -> Result<()> {
        let _izin = self.odev_sirasi.acquire().await?;
        let (bag, ad) = {
            let ic = self.ic();
            let b = ic.bagli.get(cihaz).context("bilgisayar bağlı değil")?;
            let ad = ic.depo.cihaz(cihaz).map(|c| c.ad.clone()).unwrap_or_default();
            (b.b.clone(), b.durum.kullanici.as_ref().map_or(ad.clone(), |k| format!("{ad} ({k})")))
        };
        a.hedef = (kok.to_path_buf(), dogrula::klasor_adi(&ad));
        timeout(AZAMI_SURE, async {
            let mut oku = timeout(SESSIZLIK, async {
                let (mut yaz, oku) = bag.open_bi().await?;
                yaz.set_priority(oncelik::DOSYA)?;
                tel::yaz(&mut yaz, &Akis::OdevTopla).await?;
                yaz.finish()?;
                anyhow::Ok(oku)
            })
            .await
            .context("bilgisayar yanıt vermedi")??;
            let bas = Instant::now();
            loop {
                let sn = bas.elapsed().as_secs();
                ensure!(sn < 60 || a.boyut / sn >= ASGARI_HIZ, "aktarım çok yavaş");
                let p = timeout(SESSIZLIK, tel::oku(&mut oku, AZAMI_MESAJ)).await.context("bilgisayar yanıt vermedi")??;
                match p.context("aktarım yarıda kesildi")? {
                    OdevParca::Son(r) => {
                        ensure!(r.is_err() || a.acik.is_none(), "aktarım yarıda kesildi");
                        return r.map_err(|e| anyhow::anyhow!(kirp(&e, 200)));
                    }
                    p => a.al(p).await?,
                }
            }
        })
        .await
        .context("çok uzun sürdü")?
    }
}

#[derive(Default)]
struct Alici {
    /// Üst klasör ve bu bilgisayar için istenen ad.
    hedef: (PathBuf, String),
    /// İlk dosya gelince açılır.
    klasor: Option<PathBuf>,
    acik: Option<(Vec<String>, File)>,
    boyut: u64,
    sonuc: OdevSonucu,
}

impl Alici {
    async fn al(&mut self, p: OdevParca) -> Result<()> {
        match p {
            OdevParca::Dosya(yol) => {
                ensure!(self.acik.is_none() && self.sonuc.dosya < ODEV_AZAMI_DOSYA, "beklenmeyen dosya");
                ensure!((1..=ODEV_AZAMI_DERINLIK).contains(&yol.len()), "geçersiz dosya yolu");
                for y in &yol {
                    dogrula::odev_adi(y).map_err(anyhow::Error::msg)?;
                }
                ensure!(platform::kurulum::bos_alan(&self.hedef.0)? > BOS_KALSIN, "bu bilgisayarın diski dolmak üzere");
                let k = match &self.klasor {
                    Some(k) => k,
                    None => self.klasor.insert(bos_klasor(&self.hedef.0, &self.hedef.1).await?),
                };
                self.acik = Some((yol, File::create(k.join(YARIM)).await.context("dosya yazılamadı")?));
            }
            OdevParca::Veri(v) => {
                // Boş parçalarla süre sınırı oyalanmasın.
                ensure!(!v.is_empty(), "boş veri");
                self.boyut += v.len() as u64;
                ensure!(self.boyut <= ODEV_AZAMI_BOYUT, "gelen veri sınırı aşıyor");
                self.acik.as_mut().context("beklenmeyen veri")?.1.write_all(&v).await.context("dosya yazılamadı")?;
            }
            OdevParca::Bitti => {
                let (yol, mut f) = self.acik.take().context("beklenmeyen dosya sonu")?;
                f.flush().await.context("dosya yazılamadı")?;
                f.into_std().await;
                let k = self.klasor.as_ref().context("klasör yok")?;
                let yarim = k.join(YARIM);
                // Windows ve Office, internetten inmiş dosyalardaki gibi açmadan önce uyarsın. FAT
                // biçimli diskte bu işaret yazılamaz.
                let _ = fs::write(format!("{}:Zone.Identifier", yarim.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").await;
                let hedef = yol.iter().fold(k.clone(), |k, y| k.join(y));
                ensure!(!fs::try_exists(&hedef).await?, "aynı adla iki dosya geldi");
                fs::create_dir_all(hedef.parent().context("klasör yok")?).await.context("klasör açılamadı")?;
                fs::rename(&yarim, &hedef).await.context("dosya yazılamadı")?;
                self.sonuc.dosya += 1;
            }
            OdevParca::Atlandi { ad, neden } => {
                self.birak().await;
                ensure!(self.sonuc.atlanan.len() <= ODEV_AZAMI_ATLANAN + ODEV_AZAMI_DOSYA, "çok fazla atlanan dosya");
                self.sonuc.atlanan.push(format!("{}: {}", kirp(&ad, 200), kirp(&neden, 200)));
            }
            OdevParca::Son(_) => bail!("beklenmeyen mesaj"),
        }
        Ok(())
    }

    /// Yarım kalan dosyayı atar.
    async fn birak(&mut self) {
        if let Some((_, f)) = self.acik.take() {
            f.into_std().await;
        }
        if let Some(k) = &self.klasor {
            let _ = fs::remove_file(k.join(YARIM)).await;
        }
    }
}

/// `ust/ad` klasörünü açar; varsa "ad (2)" diye sürer.
async fn bos_klasor(ust: &Path, ad: &str) -> Result<PathBuf> {
    for n in 1..1000 {
        let k = ust.join(if n == 1 { ad.to_string() } else { format!("{ad} ({n})") });
        match fs::create_dir(&k).await {
            Ok(()) => return Ok(k),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("klasör açılamadı: {}", k.display())),
        }
    }
    bail!("aynı adda çok fazla klasör var")
}
