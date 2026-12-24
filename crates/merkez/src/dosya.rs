//! Öğrencilere dosya gönderme.

use crate::{Merkez, Olay};
use ag::tasima::oncelik;
use anyhow::{Context, Result, bail};
use proto::{AZAMI_MESAJ, Akis, DosyaBasligi, DosyaYaniti, dogrula, tel};
use sha2::{Digest, Sha256};
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::time::timeout;

impl Merkez {
    /// Gönderimi başlatır; ilerleme ve sonuç her cihaz için `Olay::Dosya` ile bildirilir.
    pub async fn dosya_gonder(self: &Arc<Self>, cihazlar: &[String], yol: PathBuf) -> Result<()> {
        let ad = yol.file_name().and_then(|a| a.to_str()).context("geçersiz dosya adı")?.to_string();
        dogrula::dosya_adi(&ad).map_err(anyhow::Error::msg)?;
        let (sha256, boyut) = ozet(&yol).await.context("dosya okunamadı")?;
        let b = Arc::new(DosyaBasligi { ad, boyut, sha256 });
        for c in cihazlar {
            let (m, b, yol, c) = (self.clone(), b.clone(), yol.clone(), c.clone());
            tokio::spawn(async move {
                let hata = m.tek_gonder(&c, &b, &yol).await.err().map(|e| format!("{e:#}"));
                m.bildir(Olay::Dosya { cihaz: c, ad: b.ad.clone(), yuzde: if hata.is_none() { 100 } else { 0 }, hata });
            });
        }
        Ok(())
    }

    async fn tek_gonder(&self, cihaz: &str, b: &DosyaBasligi, yol: &Path) -> Result<()> {
        let _izin = self.dosya_sirasi.acquire().await?;
        let bag = self.ic().bagli.get(cihaz).context("bilgisayar bağlı değil")?.b.clone();
        let ac = async {
            let (mut yaz, oku) = bag.open_bi().await?;
            yaz.set_priority(oncelik::DOSYA)?;
            tel::yaz(&mut yaz, &Akis::Dosya(b.clone())).await?;
            anyhow::Ok((yaz, oku))
        };
        // Akış açtırmayan öğrenci de sırayı tutamamalı.
        let (mut yaz, mut oku) = timeout(Duration::from_secs(60), ac).await.context("bilgisayar dosyayı kabul etmiyor")??;
        let bas = match timeout(Duration::from_secs(60), tel::oku(&mut oku, AZAMI_MESAJ)).await.context("yanıt gelmedi")?? {
            Some(DosyaYaniti::Basla(n)) if n <= b.boyut => n,
            Some(DosyaYaniti::Reddedildi(n)) => bail!(n),
            _ => bail!("geçersiz yanıt"),
        };
        let mut f = File::open(yol).await?;
        f.seek(SeekFrom::Start(bas)).await?;
        let mut kalan = b.boyut - bas;
        let mut tampon = vec![0; 256 * 1024];
        let mut son = 0;
        // Yarıda bırakılıp yeniden başlatılırsa okunmuş baytlar kaybolur; bu yüzden tek okuma.
        let yanit = tel::oku::<Result<(), String>>(&mut oku, AZAMI_MESAJ);
        tokio::pin!(yanit);
        while kalan > 0 {
            let n = f.read(&mut tampon).await?;
            if n == 0 {
                bail!("dosya gönderilirken değişti");
            }
            let n = (n as u64).min(kalan) as usize;
            // Öğrenci diske yazamıyorsa hatayı verinin arasında bildirir.
            tokio::select! {
                // Veriyi almayan öğrenci sırayı tutup ötekileri bekletmesin.
                r = timeout(Duration::from_secs(60), yaz.write_all(&tampon[..n])) => r.context("bilgisayar veriyi almıyor")??,
                r = &mut yanit => match r? {
                    Some(Err(e)) => bail!(e),
                    _ => bail!("aktarım yarıda kesildi"),
                },
            }
            kalan -= n as u64;
            let yuzde = ((b.boyut - kalan) * 99 / b.boyut) as u8;
            if yuzde >= son + 5 {
                son = yuzde;
                self.bildir(Olay::Dosya { cihaz: cihaz.into(), ad: b.ad.clone(), yuzde, hata: None });
            }
        }
        yaz.finish()?;
        // Büyük dosyada özet denetimi yavaş diskte dakikalar sürebilir.
        match timeout(Duration::from_secs(600), yanit).await.context("onay gelmedi")?? {
            Some(Ok(())) => Ok(()),
            Some(Err(e)) => bail!(e),
            None => bail!("aktarım yarıda kesildi"),
        }
    }
}

async fn ozet(yol: &Path) -> Result<([u8; 32], u64)> {
    let mut f = File::open(yol).await?;
    let (mut h, mut boyut) = (Sha256::new(), 0);
    let mut tampon = vec![0; 1 << 20];
    loop {
        match f.read(&mut tampon).await? {
            0 => return Ok((h.finalize().into(), boyut)),
            n => {
                h.update(&tampon[..n]);
                boyut += n as u64;
            }
        }
    }
}
