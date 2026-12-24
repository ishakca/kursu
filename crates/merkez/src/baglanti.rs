//! Gelen bağlantılar: kayıt istekleri ve öğrenci oturumları.

use crate::{Bagli, Merkez, Olay};
use ag::kare::{self, KareGonderici};
use ag::tasima::{KOD_KAYITSIZ, KOD_PROTOKOL, KOD_YENILENDI, Rol, oncelik, rol};
use anyhow::{Context, Result, ensure};
use proto::suzgec::{Karar, Suzgec};
use proto::*;
use quinn::Connection;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::time::{sleep, timeout};

const EL_SIKISMA: Duration = Duration::from_secs(5);
/// Bozuk davranan bir öğrenci arayüzü olaya boğmasın: en çok saniyede 100 mesaj ve 100 kare.
const NEFES: Duration = Duration::from_millis(10);
/// 320×180 bir küçük resim bunun onda birinden küçüktür.
const AZAMI_IZGARA: usize = 128 * 1024;

pub(crate) async fn kabul(m: Arc<Merkez>) {
    // Kimliği belirsiz bağlantılar belleği dolduramasın; tek bilgisayar da bütün yerleri kapamasın.
    let sinir = Arc::new(Semaphore::new(128));
    let mut ip_siniri: HashMap<IpAddr, Arc<Semaphore>> = HashMap::new();
    while let Some(gelen) = m.uc.accept().await {
        // Adresin gerçek olduğu doğrulanmadan yer ayrılmaz.
        if !gelen.remote_address_validated() {
            let _ = gelen.retry();
            continue;
        }
        let ip = gelen.remote_address().ip();
        // Yük testinde bütün öğrenciler aynı bilgisayardadır.
        let kendi = ip_siniri.entry(ip).or_insert_with(|| Arc::new(Semaphore::new(if ip.is_loopback() { 128 } else { 4 }))).clone();
        let (Ok(izin), Ok(ip_izni)) = (sinir.clone().try_acquire_owned(), kendi.try_acquire_owned()) else {
            gelen.refuse();
            continue;
        };
        let izin = (izin, ip_izni);
        let m = m.clone();
        tokio::spawn(async move {
            let Ok(Ok(b)) = timeout(EL_SIKISMA, async { gelen.await }).await else { return };
            match rol(&b) {
                Some(Rol::Kayit) => {
                    let _ = timeout(EL_SIKISMA, kayit(&m, &b)).await;
                    // Yanıt karşıya ulaşsın diye istemcinin kapatması beklenir.
                    let _ = timeout(EL_SIKISMA, b.closed()).await;
                }
                Some(Rol::Esleme) => {
                    let _ = timeout(EL_SIKISMA, esleme(&m, &b)).await;
                    let _ = timeout(EL_SIKISMA, b.closed()).await;
                }
                Some(Rol::Ogrenci(p)) => {
                    let cihaz = m.ic().depo.parmak_izinden(&p).cloned();
                    drop(izin);
                    match cihaz {
                        Some(c) => ogrenci(&m, &b, &c).await,
                        None => b.close(KOD_KAYITSIZ, b""),
                    }
                }
                None => b.close(KOD_PROTOKOL, b""),
            }
        });
    }
}

async fn kayit(m: &Merkez, b: &Connection) -> Result<()> {
    let (mut yaz, mut oku) = b.accept_bi().await?;
    let i: KayitIstegi = tel::oku(&mut oku, 32 * 1024).await?.context("boş istek")?;
    let y = m.kayit_istegi(i, b.remote_address().ip()).unwrap_or_else(|e| KayitYaniti::Reddedildi(format!("{e:#}")));
    tel::yaz(&mut yaz, &y).await?;
    yaz.finish()?;
    Ok(())
}

/// Kayıt dosyası olmayan bilgisayarla tanışma; bkz. `proto::EslemeBasla`.
async fn esleme(m: &Merkez, b: &Connection) -> Result<()> {
    let (mut yaz, mut oku) = b.accept_bi().await?;
    let i: EslemeBasla = tel::oku(&mut oku, 1024).await?.context("boş istek")?;
    match m.esleme_basla(&i) {
        Err(e) => tel::yaz(&mut yaz, &EslemeTeklifi::Reddedildi(format!("{e:#}"))).await?,
        Ok(dosya) => {
            let rastgele = ag::kimlik::rastgele::<32>();
            tel::yaz(&mut yaz, &EslemeTeklifi::Sinif { dosya: dosya.clone(), rastgele }).await?;
            let a: EslemeAc = tel::oku(&mut oku, 32 * 1024).await?.context("yarım istek")?;
            let y = m.esleme_ac(&i.taahhut, &dosya, &rastgele, a, b.remote_address().ip()).unwrap_or_else(|e| KayitYaniti::Reddedildi(format!("{e:#}")));
            tel::yaz(&mut yaz, &y).await?;
        }
    }
    yaz.finish()?;
    Ok(())
}

async fn ogrenci(m: &Arc<Merkez>, b: &Connection, cihaz: &str) {
    let no = m.sayac.fetch_add(1, Ordering::Relaxed);
    let r = oturum(m, b, cihaz, no).await;
    let mut ic = m.ic();
    // Yerine yeni bağlantı geldiyse onu silme.
    if ic.bagli.get(cihaz).is_some_and(|x| x.no == no) {
        ic.bagli.remove(cihaz);
        // Yanıt bekleyen komutlar hemen "bağlantı koptu" görsün.
        ic.sorular.retain(|_, (c, _)| c != cihaz);
    }
    drop(ic);
    if let Err(e) = r
        && b.close_reason().is_none()
    {
        platform::gunluk!("{cihaz}: {e:#}");
        b.close(KOD_PROTOKOL, b"");
    }
    m.bildir(Olay::Degisti);
}

async fn oturum(m: &Arc<Merkez>, b: &Connection, cihaz: &str, no: u64) -> Result<()> {
    let (mut yaz, mut oku) = timeout(EL_SIKISMA, b.accept_bi()).await??;
    yaz.set_priority(oncelik::KONTROL)?;
    let ilk = timeout(EL_SIKISMA, tel::oku::<OgrenciMesaji>(&mut oku, AZAMI_MESAJ)).await??;
    let Some(OgrenciMesaji::Merhaba(k)) = ilk else { anyhow::bail!("ilk mesaj Merhaba değil") };
    if k.surum != SURUM {
        m.bildir(Olay::Bildirim(format!("{} farklı bir sürüm kullanıyor; öğrenci programını güncelleyin", crate::temiz_ad(&k.ad))));
        anyhow::bail!("sürüm uyuşmuyor");
    }
    ensure!(k.mac.len() <= 16, "geçersiz künye");

    let (tx, mut rx) = mpsc::channel(256);
    {
        let mut ic = m.ic();
        let mut c = ic.depo.cihaz(cihaz).context("cihaz silindi")?.clone();
        c.isletim = crate::temiz_ad(&k.isletim);
        c.mac = k.mac;
        ic.depo.cihaz_yaz(cihaz, c)?;
        let i = ic.istenen(cihaz);
        let _ = tx.try_send(OgretmenMesaji::Istenen(i.clone()));
        let gonderici = Arc::new(tokio::sync::Mutex::new(KareGonderici::yeni(b.clone(), kare::YOLDA_YAYIN)));
        let yeni = Bagli { no, b: b.clone(), tx, gonderici, son_istenen: i, durum: Durum::default(), kilitli: false, kisit_hatasi: None, izgara: None };
        if let Some(e) = ic.bagli.insert(cihaz.into(), yeni) {
            e.b.close(KOD_YENILENDI, b"");
        }
        if let Some(y) = &ic.yayin {
            y.anahtar_iste();
        }
    }
    m.bildir(Olay::Degisti);

    let yazici = async {
        loop {
            tel::yaz(&mut yaz, &rx.recv().await.context("oturum kapandı")?).await?;
        }
        #[allow(unreachable_code)]
        anyhow::Ok(())
    };
    let okuyucu = async {
        while let Some(x) = tel::oku::<OgrenciMesaji>(&mut oku, AZAMI_MESAJ).await? {
            mesaj(m, cihaz, no, x)?;
            sleep(NEFES).await;
        }
        anyhow::Ok(())
    };
    let kareler = async {
        let mut suzgec = Suzgec::default();
        loop {
            // Yarıda iptal edilen akış; süzgeç sıra boşluğunu sonraki karede görür.
            let Some(k) = kare::al(b).await? else { continue };
            kare_geldi(m, cihaz, no, k, &mut suzgec);
            sleep(NEFES).await;
        }
        #[allow(unreachable_code)]
        anyhow::Ok(())
    };
    tokio::select! {
        r = yazici => r,
        r = okuyucu => r,
        r = kareler => r,
    }
}

fn mesaj(m: &Merkez, cihaz: &str, no: u64, x: OgrenciMesaji) -> Result<()> {
    let mut ic = m.ic();
    let Some(b) = ic.bagli.get_mut(cihaz).filter(|b| b.no == no) else { anyhow::bail!("bağlantı yenilendi") };
    match x {
        OgrenciMesaji::Merhaba(_) => anyhow::bail!("beklenmeyen Merhaba"),
        OgrenciMesaji::Durum(mut d) => {
            for s in [&mut d.kullanici, &mut d.pencere, &mut d.ekran_sorunu].into_iter().flatten() {
                *s = crate::kirp(s, 120);
            }
            if b.durum == d {
                return Ok(());
            }
            b.durum = d;
        }
        OgrenciMesaji::Kilitli(k) => b.kilitli = k,
        OgrenciMesaji::KisitHatasi(h) => b.kisit_hatasi = h.map(|h| crate::kirp(&h, 200)),
        OgrenciMesaji::KilitAcildi(no) => {
            // Bu arada yeni bir kilit istendiyse o geçerlidir.
            if ic.kilit.get(cihaz).is_none_or(|k| k.no != no) {
                return Ok(());
            }
            ic.kilit.remove(cihaz);
            m.yansit(&mut ic);
            let ad = ic.depo.cihaz(cihaz).map_or("", |c| &c.ad).to_string();
            m.bildir(Olay::Bildirim(format!("{ad}: kilit, bilgisayarın başında tuş kombinasyonuyla açıldı")));
        }
        OgrenciMesaji::Sonuc { id, sonuc } => {
            // Bir öğrenci başkasına sorulan soruyu yanıtlayamaz.
            if ic.sorular.get(&id).is_some_and(|(c, _)| c == cihaz)
                && let Some((_, tx)) = ic.sorular.remove(&id)
            {
                // On binlerce uydurma pencere arayüzü dondurmasın.
                let sonuc = match sonuc {
                    Ok(Yanit::Pencereler(mut p)) => {
                        p.truncate(200);
                        for x in &mut p {
                            (x.baslik, x.surec) = (crate::kirp(&x.baslik, 200), crate::kirp(&x.surec, 100));
                        }
                        Ok(Yanit::Pencereler(p))
                    }
                    Err(e) => Err(crate::kirp(&e, 300)),
                    s => s,
                };
                let _ = tx.send(sonuc);
            }
            return Ok(());
        }
        OgrenciMesaji::YayinAnahtarIste => {
            if let Some(y) = ic.yayin.as_ref().filter(|y| y.alicilar.contains(cihaz)) {
                y.anahtar_iste();
            }
            return Ok(());
        }
    }
    drop(ic);
    m.bildir(Olay::Degisti);
    Ok(())
}

/// JPEG başlığındaki gerçek boyut. Küçük bir dosya, açılınca gigabaytlar tutan bir görüntü olabilir.
fn jpeg_boyutu(v: &[u8]) -> Option<(u16, u16)> {
    let mut v = v.strip_prefix(&[0xFF, 0xD8])?;
    loop {
        // İşaretten önce fazladan 0xFF gelebilir; çözücü gibi atlanmazsa sahte bir boyut okunurdu.
        while v.starts_with(&[0xFF, 0xFF]) {
            v = &v[1..];
        }
        let &[0xFF, tur, a, b, ref govde @ ..] = v else { return None };
        let uzunluk = u16::from_be_bytes([a, b]) as usize;
        // Uzunluğu olmayan işaretler ve görüntü verisi, boyuttan önce gelmemeli.
        if uzunluk < 2 || matches!(tur, 0x00 | 0x01 | 0xD0..=0xDA) {
            return None;
        }
        // SOF dilimleri; C4, C8 ve CC başka anlama gelir.
        if matches!(tur, 0xC0..=0xCF) && !matches!(tur, 0xC4 | 0xC8 | 0xCC) {
            let &[_, y1, y0, x1, x0, ..] = govde else { return None };
            return Some((u16::from_be_bytes([x1, x0]), u16::from_be_bytes([y1, y0])));
        }
        v = v.get(2 + uzunluk..)?;
    }
}

fn kare_geldi(m: &Merkez, cihaz: &str, no: u64, k: Kare, suzgec: &mut Suzgec) {
    // Ajan en çok 1280×720 (dikey ekranda 720 yüksek) JPEG yollar.
    if k.tur == KareTuru::Jpeg && (k.en.min(k.boy) == 0 || k.en.max(k.boy) > 1280 || jpeg_boyutu(&k.veri) != Some((k.en, k.boy))) {
        return;
    }
    let mut ic = m.ic();
    let odakta = ic.odak.as_ref().is_some_and(|o| o.0 == cihaz);
    let izgara = ic.izgara;
    // Arayüz yetişemiyorsa kareler bellekte birikmesin. Süzgeç boşluğu görüp anahtar kare ister.
    if odakta && m.olaylar.len() > 64 {
        return;
    }
    let Some(b) = ic.bagli.get_mut(cihaz).filter(|b| b.no == no) else { return };
    match suzgec.bak(&k) {
        Karar::Goster => {}
        Karar::Bekle => return,
        Karar::AnahtarIste => return b.gonder(OgretmenMesaji::AnahtarKare),
    }
    let sira = k.sira;
    if odakta {
        drop(ic);
        m.bildir(Olay::Odak { cihaz: cihaz.into(), kare: Arc::new(k) });
    } else if izgara && k.tur == KareTuru::Jpeg && k.en.max(k.boy) <= 320 && k.veri.len() <= AZAMI_IZGARA {
        b.izgara = Some((sira, Arc::new(k.veri)));
        drop(ic);
        m.bildir(Olay::Izgara { cihaz: cihaz.into(), sira });
    }
}

#[test]
fn jpeg_boyutu_basliktan() {
    let j = medya::jpeg(&[0; 32 * 16 * 4], (32, 16), 60).unwrap();
    assert_eq!(jpeg_boyutu(&j), Some((32, 16)));
    let sof = |n: u8| [0xFF, 0xC0, 0, 11, 8, n, n, n, n, 1, 1, 0x11, 0];
    // Dolgu baytı: açıklama diliminin içindeki küçük boyut değil, sonraki gerçek boyut okunmalı.
    let gizli = [&[0xFF, 0xD8, 0xFF, 0xFF, 0xFE, 0, 15][..], &sof(1), &sof(0xFF)].concat();
    assert_eq!(jpeg_boyutu(&gizli), Some((65535, 65535)));
    assert_eq!(jpeg_boyutu(&[&[0xFF, 0xD8, 0xFF, 0x01][..], &sof(1)].concat()), None);
    assert_eq!(jpeg_boyutu(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 2, 0xFF, 0xC2, 0, 11, 8, 0xFF, 0xFF, 0xFF, 0xFF]), Some((65535, 65535)));
    for bozuk in [&[][..], &[7; 100], &j[..20], &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]] {
        assert_eq!(jpeg_boyutu(bozuk), None);
    }
}
