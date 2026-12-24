//! Ajan sürecini etkin oturumda ayakta tutar ve kanalını yönetir.

use anyhow::{Context, Result};
use platform::{gunluk, guvenli_yaz, ipc, oturum, politika};
use proto::kilit::KilitDurumu;
use proto::*;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, sleep, timeout};

/// Kilidin diskteki kopyası. Klasörü öğrenci okuyamaz: içinde tuş kombinasyonu vardır.
pub const KILIT: &str = "kilit.json";

/// Yeni ajana aktarılacak durum. Ajan, servis ya da bilgisayar yeniden başlasa da kilit geri gelir.
struct Son {
    istenen: Istenen,
    kilit: KilitDurumu,
    yol: PathBuf,
}

impl Son {
    fn oku(klasor: &Path) -> Self {
        let yol = klasor.join(KILIT);
        let kilit = match std::fs::read(&yol) {
            Ok(v) => serde_json::from_slice(&v).unwrap_or_else(|e| {
                gunluk!("{KILIT} okunamadı: {e}");
                KilitDurumu::default()
            }),
            Err(_) => KilitDurumu::default(),
        };
        Self { istenen: Istenen::default(), kilit, yol }
    }

    fn kilit_degistir<T>(&mut self, is: impl FnOnce(&mut KilitDurumu) -> T) -> T {
        let once = self.kilit.clone();
        let r = is(&mut self.kilit);
        if self.kilit != once
            && let Err(e) = serde_json::to_vec(&self.kilit).map_err(Into::into).and_then(|v| guvenli_yaz(&self.yol, &v))
        {
            gunluk!("kilit durumu diske yazılamadı: {e:#}");
        }
        r
    }

    /// Mesajın ajana gidecek hâlini döndürür: kombinasyonla açılmış kilit yeniden uygulanmaz,
    /// öğretmene açıldığı bildirilir.
    fn gor(&mut self, m: AjanaMesaj, ajandan: &mpsc::Sender<AjandanMesaj>) -> AjanaMesaj {
        match m {
            AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(mut i)) => {
                let (kilit, tuslar) = (i.kilit.take(), std::mem::take(&mut i.tuslar));
                if let Some(no) = self.kilit_degistir(|k| k.iste(kilit, tuslar)) {
                    // Beklenmez (bkz. `ajansiz`). Kaybolursa yalnızca konsoldaki yazı geç düzelir.
                    let _ = ajandan.try_send(AjandanMesaj::Ogrenci(OgrenciMesaji::KilitAcildi(no)));
                }
                self.istenen = i;
                AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(self.yeni_ajana()))
            }
            AjanaMesaj::Koptu => {
                self.istenen = Istenen::default();
                m
            }
            m => m,
        }
    }

    fn yeni_ajana(&self) -> Istenen {
        Istenen { kilit: self.kilit.kilit.clone(), tuslar: self.kilit.tuslar.clone(), ..self.istenen.clone() }
    }
}

/// Diskteki duruma göre bu bilgisayar kilitli mi?
pub fn kilitli(klasor: &Path) -> bool {
    Son::oku(klasor).kilit.kilit.is_some()
}

/// `klasor`: ajan günlüğünün ve kalıcı kilidin yeri.
pub async fn yonet(exe: PathBuf, klasor: PathBuf, mut ajana: mpsc::Receiver<AjanaMesaj>, ajandan: mpsc::Sender<AjandanMesaj>, mut kapat: watch::Receiver<bool>) {
    let mut son = Son::oku(&klasor);
    let gunluk_yolu = klasor.join("ajan.log");
    let mut hata_beklemesi = Duration::ZERO;
    while !*kapat.borrow() {
        // Oturum yokken veya ajan yeniden başlarken de öğretmenin mesajları işlenir.
        let Some(o) = oturum::aktif().filter(|_| hata_beklemesi.is_zero()) else {
            let sure = hata_beklemesi.max(Duration::from_millis(500));
            hata_beklemesi = Duration::ZERO;
            tokio::select! {
                _ = sleep(sure) => {}
                m = ajana.recv() => match m {
                    Some(m) => ajansiz(son.gor(m, &ajandan), &ajandan),
                    None => return,
                },
                _ = kapat.changed() => {}
            }
            continue;
        };
        let bas = platform::an();
        if let Err(e) = oturumda(o, &exe, &gunluk_yolu, &mut son, &mut ajana, &ajandan, &mut kapat).await {
            gunluk!("ajan durdu (oturum {o}): {e:#}");
        }
        // Ajan nasıl biterse bitsin kısıtlamalar kalmamalı; yenisi gerekirse yeniden uygular.
        politikayi_geri_al();
        // Öğrenci ajanı kapattıysa hemen, sürekli çöküyorsa seyrek yeniden başlat.
        if platform::an() - bas < Duration::from_secs(5) {
            hata_beklemesi = Duration::from_secs(2);
        }
    }
}

fn politikayi_geri_al() {
    if let Err(e) = politika::geri_al() {
        gunluk!("politikalar geri alınamadı: {e:#}");
    }
}

fn politikayi_ayarla(oturum_no: u32, tam_ekran: bool) {
    politikayi_geri_al();
    if tam_ekran && let Err(e) = politika::uygula(oturum_no) {
        gunluk!("politikalar uygulanamadı: {e:#}");
    }
}

/// Çalışan ajan yokken gelen komutlar yanıtsız kalmasın.
fn ajansiz(m: AjanaMesaj, ajandan: &mpsc::Sender<AjandanMesaj>) {
    if let AjanaMesaj::Ogretmen(OgretmenMesaji::Komut { id, .. }) = m {
        let sonuc = Err("Bu bilgisayarda şu anda açık oturum yok".to_string());
        // Beklenmez: bağlantı tarafı da bizi bekliyorsa iki taraf kilitlenirdi.
        let _ = ajandan.try_send(AjandanMesaj::Ogrenci(OgrenciMesaji::Sonuc { id, sonuc }));
    }
}

async fn oturumda(
    oturum_no: u32,
    exe: &Path,
    gunluk_yolu: &Path,
    son: &mut Son,
    ajana: &mut mpsc::Receiver<AjanaMesaj>,
    ajandan: &mpsc::Sender<AjandanMesaj>,
    kapat: &mut watch::Receiver<bool>,
) -> Result<()> {
    let ad = ag::kimlik::hex(&ag::kimlik::rastgele::<16>());
    let dinleyici = ipc::Dinleyici::ac(&ad)?;
    let surec = oturum::ajan_baslat(oturum_no, exe, &[&ad, &gunluk_yolu.to_string_lossy()])?;
    let kanal = timeout(Duration::from_secs(10), dinleyici.kabul(surec.no)).await;
    let kanal = match kanal.context("ajan bağlanmadı").and_then(|k| k) {
        Ok(k) => k,
        Err(e) => {
            surec.bitir(Duration::ZERO);
            return Err(e);
        }
    };
    let (mut oku, mut yaz) = tokio::io::split(kanal);

    // `tel::oku` yarıda kesilemediği için kendi görevinde.
    let (gelen_tx, mut gelen) = mpsc::channel::<AjandanMesaj>(4);
    let okuyucu = tokio::spawn(async move {
        while let Ok(Some(m)) = tel::oku(&mut oku, AZAMI_KARE).await {
            if gelen_tx.send(m).await.is_err() {
                break;
            }
        }
    });
    let mut nobet = interval(Duration::from_secs(1));
    let sonuc = async {
        gonder(&mut yaz, &AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(son.yeni_ajana()))).await?;
        // Bağlantı tarafı doluyken burada beklenirse, o da bizi beklediğinde iki taraf kilitlenir;
        // bu yüzden iletilemeyen mesaj elde tutulup öteki yön işlenmeye devam eder.
        let mut elde: Option<AjandanMesaj> = None;
        let (mut tam_ekran, mut kullanici) = (false, None);
        loop {
            tokio::select! {
                m = ajana.recv() => {
                    let Some(m) = m else { return Ok(()) };
                    gonder(&mut yaz, &son.gor(m, ajandan)).await?;
                }
                izin = ajandan.reserve(), if elde.is_some() => {
                    izin.context("servis kapanıyor")?.send(elde.take().unwrap());
                }
                m = gelen.recv(), if elde.is_none() => match m.context("ajan kapandı")? {
                    AjandanMesaj::TamEkran(t) => {
                        tam_ekran = t;
                        politikayi_ayarla(oturum_no, t);
                    }
                    m => {
                        if let AjandanMesaj::Ogrenci(OgrenciMesaji::KilitAcildi(no)) = m {
                            son.kilit_degistir(|k| k.ac(no));
                        }
                        elde = Some(m);
                    }
                },
                _ = nobet.tick() => {
                    // Kullanıcı değiştirildi: yeni oturumda yeni ajan gerekir.
                    if oturum::aktif() != Some(oturum_no) {
                        return Ok(());
                    }
                    // Oturum numarası giriş ekranında da aynıdır. Kullanıcı girince, önceki kilitten
                    // (ör. elektrik kesintisi) kalan kısıtlaması ancak şimdi geri alınabilir.
                    let k = oturum::kullanici_sid(oturum_no).ok();
                    if k != kullanici {
                        kullanici = k;
                        politikayi_ayarla(oturum_no, tam_ekran);
                    }
                }
                _ = async { drop(kapat.wait_for(|k| *k).await) } => return Ok(()),
            }
        }
    }
    .await;
    // Kanalın iki ucu da bırakılınca ajan kilidi çözüp kendisi çıkar.
    okuyucu.abort();
    let _ = okuyucu.await;
    drop(yaz);
    tokio::task::spawn_blocking(move || surec.bitir(Duration::from_secs(3))).await?;
    sonuc
}

async fn gonder(yaz: &mut (impl tokio::io::AsyncWrite + Unpin), m: &AjanaMesaj) -> Result<()> {
    timeout(Duration::from_secs(5), tel::yaz(yaz, m)).await.context("ajan yanıt vermiyor")??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kilit_diskten_geri_gelir_ve_kombinasyonla_kalkar() {
        let k = std::env::temp_dir().join(format!("sinif-kilit-{}", ag::kimlik::hex(&ag::kimlik::rastgele::<6>())));
        std::fs::create_dir_all(&k).unwrap();
        let (tx, mut rx) = mpsc::channel(4);
        let istek = |no, izleme| {
            let kilit = Some(proto::kilit::Kilit { no, metin: "x".into() });
            AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(Istenen { kilit, tuslar: vec![1, 2, 3], izleme, denetim: true, ..Default::default() }))
        };
        let mut s = Son::oku(&k);
        assert_eq!(s.gor(istek(1, Izleme::Odak), &tx), istek(1, Izleme::Odak));
        // Bağlantı kopunca izleme ve denetim biter, kilit kalır; servis yeniden başlasa da.
        s.gor(AjanaMesaj::Koptu, &tx);
        for s in [&s, &Son::oku(&k)] {
            let y = s.yeni_ajana();
            assert_eq!((y.izleme, y.denetim, y.tuslar.len(), y.kilit.map(|k| k.no)), (Izleme::Bosta, false, 3, Some(1)));
        }
        // Çevrimdışı açılan kilit, servis yeniden başlayıp öğretmene bağlanınca geri gelmez.
        s.kilit_degistir(|k| k.ac(1));
        let mut s = Son::oku(&k);
        assert!(s.yeni_ajana().kilit.is_none());
        assert!(rx.try_recv().is_err());
        let AjanaMesaj::Ogretmen(OgretmenMesaji::Istenen(i)) = s.gor(istek(1, Izleme::Bosta), &tx) else { panic!() };
        assert!(i.kilit.is_none());
        assert_eq!(rx.try_recv().unwrap(), AjandanMesaj::Ogrenci(OgrenciMesaji::KilitAcildi(1)));
        assert_eq!(s.gor(istek(2, Izleme::Bosta), &tx), istek(2, Izleme::Bosta));
        std::fs::remove_dir_all(&k).unwrap();
    }
}
