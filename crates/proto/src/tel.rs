//! Uzunluk önekli mesaj çerçevesi: 4 bayt (büyük uçlu) uzunluk + postcard gövdesi.

use serde::{Serialize, de::DeserializeOwned};
use std::io::{Error, ErrorKind, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub fn coz<T: DeserializeOwned>(veri: &[u8]) -> Result<T> {
    match postcard::take_from_bytes(veri) {
        Ok((deger, [])) => Ok(deger),
        Ok(_) => Err(Error::new(ErrorKind::InvalidData, "mesajın sonunda fazladan veri var")),
        Err(e) => Err(Error::new(ErrorKind::InvalidData, e)),
    }
}

pub fn kodla<T: Serialize>(mesaj: &T) -> Result<Vec<u8>> {
    postcard::to_stdvec(mesaj).map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

/// Mesajı tek `write_all` ile yazar; iptal edilirse yarım çerçeve kalabilir, bu yüzden
/// yazıcı `select!` kolunda değil kendi görevinde kullanılmalıdır.
pub async fn yaz<T: Serialize>(w: &mut (impl AsyncWrite + Unpin), mesaj: &T) -> Result<()> {
    let govde = kodla(mesaj)?;
    let mut cerceve = Vec::with_capacity(govde.len() + 4);
    cerceve.extend_from_slice(&(govde.len() as u32).to_be_bytes());
    cerceve.extend_from_slice(&govde);
    w.write_all(&cerceve).await?;
    w.flush().await
}

/// Karşı taraf mesaj sınırında düzgün kapattıysa `None` döner.
pub async fn oku<T: DeserializeOwned>(r: &mut (impl AsyncRead + Unpin), azami: usize) -> Result<Option<T>> {
    let mut uzunluk = [0u8; 4];
    if r.read(&mut uzunluk[..1]).await? == 0 {
        return Ok(None);
    }
    r.read_exact(&mut uzunluk[1..]).await?;
    let uzunluk = u32::from_be_bytes(uzunluk) as usize;
    if uzunluk > azami {
        return Err(Error::new(ErrorKind::InvalidData, format!("mesaj çok büyük: {uzunluk} bayt")));
    }
    // Karşı tarafın yalnızca iddia ettiği boyut kadar belleği baştan ayırma.
    let mut govde = Vec::with_capacity(uzunluk.min(64 * 1024));
    r.take(uzunluk as u64).read_to_end(&mut govde).await?;
    if govde.len() != uzunluk {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    coz(&govde).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AZAMI_MESAJ, AjanaMesaj, OgretmenMesaji};

    #[tokio::test]
    async fn gidip_gelir_ve_sinirda_biter() {
        let mut tampon = Vec::new();
        let m = AjanaMesaj::Ogretmen(OgretmenMesaji::AnahtarKare);
        yaz(&mut tampon, &m).await.unwrap();
        yaz(&mut tampon, &AjanaMesaj::Koptu).await.unwrap();
        let mut r = &tampon[..];
        assert_eq!(oku(&mut r, AZAMI_MESAJ).await.unwrap(), Some(m));
        assert_eq!(oku(&mut r, AZAMI_MESAJ).await.unwrap(), Some(AjanaMesaj::Koptu));
        assert_eq!(oku::<AjanaMesaj>(&mut r, AZAMI_MESAJ).await.unwrap(), None);
    }

    #[tokio::test]
    async fn bozuk_girdi_hata_verir() {
        let dev = [0xff, 0xff, 0xff, 0xff, 0];
        assert!(oku::<AjanaMesaj>(&mut &dev[..], AZAMI_MESAJ).await.is_err());
        let yarim = [0, 0, 0, 9, 1];
        assert!(oku::<AjanaMesaj>(&mut &yarim[..], AZAMI_MESAJ).await.is_err());
        let fazla = [0, 0, 0, 2, 1, 1];
        assert!(oku::<AjanaMesaj>(&mut &fazla[..], AZAMI_MESAJ).await.is_err());
    }

    /// Rastgele baytlar hiçbir mesaj çözücüyü çökertmemeli.
    #[test]
    fn rastgele_bayt_cokertmez() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..200_000 {
            let mut b = Vec::new();
            for _ in 0..(x % 48) {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                b.push(x as u8);
            }
            x = x.wrapping_add(0xD134_2543_DE82_EF95);
            let _ = coz::<OgretmenMesaji>(&b);
            let _ = coz::<crate::OgrenciMesaji>(&b);
            let _ = coz::<crate::Kare>(&b);
            let _ = coz::<crate::KayitIstegi>(&b);
            let _ = coz::<crate::Kesif>(&b);
            let _ = coz::<crate::Akis>(&b);
            let _ = coz::<crate::OdevParca>(&b);
        }
    }
}
