//! Öğretmenden dosya alma. Yarım kalan aktarım, aynı dosya yeniden gönderilince sürer.

use anyhow::{Context, Result, bail, ensure};
use proto::{DosyaBasligi, DosyaYaniti, dogrula, tel};
use quinn::{RecvStream, SendStream};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

/// Dosyayı alır; başarılıysa son yolunu döndürür.
pub async fn al(b: DosyaBasligi, yaz: &mut SendStream, oku: &mut RecvStream, klasor: &Path) -> Result<PathBuf> {
    let sonuc = govde(&b, yaz, oku, klasor).await;
    let yanit = sonuc.as_ref().map(|_| ()).map_err(|e| format!("{e:#}"));
    tel::yaz(yaz, &yanit).await?;
    yaz.finish()?;
    sonuc
}

async fn govde(b: &DosyaBasligi, yaz: &mut SendStream, oku: &mut RecvStream, klasor: &Path) -> Result<PathBuf> {
    let on = async {
        let ad = dogrula::dosya_adi(&b.ad).map_err(anyhow::Error::msg)?;
        fs::create_dir_all(klasor).await?;
        // Adı içeriğe bağlı: farklı bir dosyanın yarım kalanına eklenemez.
        let parca = klasor.join(format!(".{}.parca", ag::kimlik::hex(&b.sha256)));
        // Yazma paylaşılmaz: aynı dosya aynı anda iki kez gelirse ikincisi parçayı bozamaz. Okuma
        // (1) antivirüs için, silme (4) açıkken yerine taşıyabilmek için paylaşılır.
        let mut f = OpenOptions::new().create(true).truncate(false).write(true).share_mode(1 | 4).open(&parca).await.context("dosya yazılamıyor veya zaten aktarılıyor")?;
        if f.metadata().await?.len() > b.boyut {
            f.set_len(0).await?;
        }
        let var = f.seek(std::io::SeekFrom::End(0)).await?;
        anyhow::Ok((ad, parca, var, f))
    };
    let (ad, parca, var, mut f) = match on.await {
        Ok(o) => o,
        Err(e) => {
            tel::yaz(yaz, &DosyaYaniti::Reddedildi(format!("{e:#}"))).await?;
            return Err(e);
        }
    };
    tel::yaz(yaz, &DosyaYaniti::Basla(var)).await?;
    let mut tampon = vec![0; 256 * 1024];
    let mut kalan = b.boyut - var;
    while kalan > 0 {
        let Some(n) = oku.read(&mut tampon).await? else { break };
        ensure!(n as u64 <= kalan, "bildirilenden fazla veri geldi");
        f.write_all(&tampon[..n]).await?;
        kalan -= n as u64;
    }
    f.sync_all().await?;
    // Yarım parça bilerek bırakılır; sonraki gönderim buradan sürer.
    ensure!(kalan == 0, "aktarım yarıda kesildi");
    if ozet(&parca).await? != b.sha256 {
        fs::remove_file(&parca).await?;
        bail!("dosya bozuk geldi, yeniden gönderin");
    }
    let yol = yerlestir(&parca, klasor, ad, &b.sha256).await;
    drop(f);
    yol
}

pub async fn ozet(yol: &Path) -> Result<[u8; 32]> {
    let mut f = File::open(yol).await?;
    f.rewind().await?;
    let mut h = Sha256::new();
    let mut tampon = vec![0; 1 << 20];
    loop {
        match f.read(&mut tampon).await? {
            0 => return Ok(h.finalize().into()),
            n => h.update(&tampon[..n]),
        }
    }
}

/// Aynı adlı farklı dosyanın üzerine yazmaz: "ödev.docx" → "ödev (2).docx".
async fn yerlestir(parca: &Path, klasor: &Path, ad: &str, sha: &[u8; 32]) -> Result<PathBuf> {
    let p = Path::new(ad);
    let govde = p.file_stem().unwrap_or_default().to_string_lossy();
    let uzanti = p.extension().map(|u| format!(".{}", u.to_string_lossy())).unwrap_or_default();
    for n in 1..1000 {
        let hedef = klasor.join(if n == 1 { ad.to_string() } else { format!("{govde} ({n}){uzanti}") });
        if fs::try_exists(&hedef).await? {
            if ozet(&hedef).await? == *sha {
                fs::remove_file(parca).await?;
                return Ok(hedef);
            }
            continue;
        }
        fs::rename(parca, &hedef).await?;
        return Ok(hedef);
    }
    bail!("aynı adda çok fazla dosya var")
}
