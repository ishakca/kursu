//! Öğretmen çekirdeği: sınıf kimliği, cihaz listesi, bağlantılar, istenen durum.
//! Arayüzden bağımsızdır; arayüz `Olay`ları dinler ve `Merkez` işlevlerini çağırır.

pub mod depo;
mod baglanti;
mod dosya;
mod odev;
mod yayin;

use ag::kare::KareGonderici;
use ag::kimlik::{KayitDosyasi, SinifCa, esleme_kodu, esleme_taahhudu, hex, onay_kodu, parmak_izi, pem_der, rastgele};
use ag::tasima::{KOD_KAPANDI, KOD_KAYITSIZ, sunucu};
use anyhow::{Context, Result, bail, ensure};
use depo::{Cihaz, Depo};
pub use odev::OdevSonucu;
use proto::kilit::Kilit;
use proto::kisit::Kisit;
use proto::*;
use quinn::{Connection, Endpoint};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot};

/// Kayıt penceresi unutulup açık kalmasın.
const KAYIT_SURESI: Duration = Duration::from_secs(4 * 3600);
const AZAMI_BEKLEYEN: usize = 200;
const AZAMI_BEKLEYEN_IP: usize = 4;
/// Pencere bir kez açıldığında denenebilecek tanışma. Sınırsız olsa biri, öğrencinin ekranındaki
/// kod çıkana dek yeniden deneyebilirdi.
const AZAMI_ESLEME: u32 = 500;

#[derive(Debug, Clone)]
pub enum Olay {
    /// Cihaz listesi, durumlar veya bekleyen kayıtlar değişti; `gorunum` yeniden okunmalı.
    Degisti,
    /// Yeni küçük resim; `izgara` ile alınır.
    Izgara { cihaz: String, sira: u32 },
    /// Odaktaki öğrencinin karesi.
    Odak { cihaz: String, kare: Arc<Kare> },
    Bildirim(String),
    Dosya { cihaz: String, ad: String, yuzde: u8, hata: Option<String> },
    /// Ödev toplama sürüyor; sonuç `odev_topla`dan döner.
    Odev { biten: usize, toplam: usize },
}

/// Arayüzün gördüğü durum.
#[derive(Debug, Clone, Serialize)]
pub struct Gorunum {
    pub sinif_adi: String,
    pub kayit_acik: bool,
    pub yayin: bool,
    /// Kilit açma kombinasyonu ayarlanmış mı? Tuşların kendisi arayüze verilmez.
    pub kombinasyon: bool,
    pub cihazlar: Vec<CihazGorunumu>,
    pub bekleyenler: Vec<BekleyenGorunumu>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CihazGorunumu {
    pub kimlik: String,
    pub ad: String,
    pub isletim: String,
    pub bagli: bool,
    /// Öğrenci bilgisayarının bildirdiği gerçek durum.
    pub kilitli: bool,
    /// Öğretmenin istediği durum; ikisi farklıysa uygulanıyor demektir.
    pub kilit_istendi: bool,
    pub yayin_istendi: bool,
    /// Bu bilgisayar için istenen kısıtlama ve öğrencinin bildirdiği sorun.
    pub kisit: Option<Kisit>,
    pub kisit_hatasi: Option<String>,
    pub kullanici: Option<String>,
    pub pencere: Option<String>,
    pub cpu: u8,
    pub ram: u8,
    pub ekran_sorunu: Option<String>,
    pub izgara_sira: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BekleyenGorunumu {
    pub kimlik: String,
    pub ad: String,
    pub kod: String,
}

struct Bekleyen {
    ad: String,
    csr: String,
    kod: String,
    onay: bool,
    ip: IpAddr,
}

struct Bagli {
    no: u64,
    b: Connection,
    tx: mpsc::Sender<OgretmenMesaji>,
    gonderici: Arc<tokio::sync::Mutex<KareGonderici>>,
    son_istenen: Istenen,
    durum: Durum,
    kilitli: bool,
    kisit_hatasi: Option<String>,
    izgara: Option<(u32, Arc<Vec<u8>>)>,
}

#[derive(Default)]
struct Ic {
    depo: Depo,
    bagli: HashMap<String, Bagli>,
    bekleyen: BTreeMap<String, Bekleyen>,
    kayit_bitis: Option<Instant>,
    esleme: u32,
    kilit: HashMap<String, Kilit>,
    kisit: HashMap<String, Kisit>,
    yayin: Option<yayin::Yayin>,
    izgara: bool,
    odak: Option<(String, Izleme)>,
    /// Odaktaki öğrencinin faresi ve klavyesi kapalı mı?
    denetim: bool,
    baslik_gonder: bool,
    sorular: HashMap<u64, (String, oneshot::Sender<Result<Yanit, String>>)>,
}

pub struct Merkez {
    ca: SinifCa,
    uc: Endpoint,
    ic: Mutex<Ic>,
    olaylar: broadcast::Sender<Olay>,
    sayac: AtomicU64,
    dosya_sirasi: tokio::sync::Semaphore,
    /// Ayrı: toplamayı bilerek uzatan bir öğrenci dosya göndermeyi durdurmasın.
    odev_sirasi: tokio::sync::Semaphore,
    /// Arayüz iş parçacığı gibi tokio dışından çağrılınca da görev başlatabilmek için.
    rt: tokio::runtime::Handle,
}

impl Merkez {
    /// `klasor` boşsa yeni sınıf oluşturur. Tokio çalışma zamanı içinde çağrılmalıdır.
    pub async fn ac(klasor: &Path, port: u16, kesif_portu: u16) -> Result<Arc<Self>> {
        let (depo, ca) = Depo::ac(klasor)?;
        let uc = sunucu(&ca.sertifika, &ca.ogretmen_kimligi()?, SocketAddr::from(([0, 0, 0, 0], port)))
            .with_context(|| format!("{port} numaralı bağlantı noktası açılamadı. Program zaten açık olabilir"))?;
        let m = Arc::new(Self {
            uc,
            ic: Mutex::new(Ic { depo, ..Default::default() }),
            olaylar: broadcast::channel(4096).0,
            sayac: AtomicU64::new(1),
            // shortcut: aynı anda 4 öğrenciye dosya gider, hız sınırı yok; yayın sırasında
            // dosya gönderimi görüntüyü bozarsa toplam hız sınırı eklenmeli.
            dosya_sirasi: tokio::sync::Semaphore::new(4),
            odev_sirasi: tokio::sync::Semaphore::new(4),
            rt: tokio::runtime::Handle::current(),
            ca,
        });
        let (sinif, port) = (m.ca.sinif.clone(), m.adres()?.port());
        let zayif = Arc::downgrade(&m);
        let acik = {
            let m = zayif.clone();
            move || m.upgrade().is_some_and(|m| m.ic().kayit_acik())
        };
        tokio::spawn(async move {
            if let Err(e) = ag::kesif::yanitla(kesif_portu, sinif, port, acik).await
                && let Some(m) = zayif.upgrade()
            {
                m.bildir(Olay::Bildirim(format!("Otomatik keşif çalışmıyor, öğrenciler sabit adresle bağlanacak: {e:#}")));
            }
        });
        tokio::spawn(baglanti::kabul(m.clone()));
        Ok(m)
    }

    fn ic(&self) -> MutexGuard<'_, Ic> {
        self.ic.lock().unwrap()
    }

    fn bildir(&self, o: Olay) {
        // Dinleyen yoksa sorun değil.
        let _ = self.olaylar.send(o);
    }

    pub fn olaylar(&self) -> broadcast::Receiver<Olay> {
        self.olaylar.subscribe()
    }

    pub fn adres(&self) -> Result<SocketAddr> {
        Ok(self.uc.local_addr()?)
    }

    /// Öğrencilere kapanış bildirilir; kilitler çözülür. İkinci kez çağrılabilir.
    pub async fn kapat(&self) {
        self.yayin_durdur();
        self.uc.close(KOD_KAPANDI, b"");
        let _ = tokio::time::timeout(Duration::from_secs(2), self.uc.wait_idle()).await;
    }

    pub fn gorunum(&self) -> Gorunum {
        let ic = self.ic();
        let yayindakiler = ic.yayin.as_ref().map(|y| &y.alicilar);
        Gorunum {
            sinif_adi: ic.depo.sinif_adi().into(),
            kayit_acik: ic.kayit_acik(),
            yayin: ic.yayin.is_some(),
            kombinasyon: !ic.depo.kilit_tuslari().is_empty(),
            bekleyenler: ic.bekleyen.iter().filter(|(_, b)| !b.onay).map(|(k, b)| BekleyenGorunumu { kimlik: k.clone(), ad: b.ad.clone(), kod: b.kod.clone() }).collect(),
            cihazlar: ic
                .depo
                .cihazlar()
                .map(|(k, c)| {
                    let b = ic.bagli.get(k);
                    let d = b.map(|b| b.durum.clone()).unwrap_or_default();
                    CihazGorunumu {
                        kimlik: k.clone(),
                        ad: c.ad.clone(),
                        isletim: c.isletim.clone(),
                        bagli: b.is_some(),
                        kilitli: b.is_some_and(|b| b.kilitli),
                        kilit_istendi: ic.kilit.contains_key(k),
                        yayin_istendi: yayindakiler.is_some_and(|y| y.contains(k)),
                        kisit: ic.kisit.get(k).cloned(),
                        kisit_hatasi: b.and_then(|b| b.kisit_hatasi.clone()),
                        kullanici: d.kullanici,
                        pencere: d.pencere,
                        cpu: d.cpu,
                        ram: d.ram,
                        ekran_sorunu: d.ekran_sorunu,
                        izgara_sira: b.and_then(|b| b.izgara.as_ref()).map(|i| i.0),
                    }
                })
                .collect(),
        }
    }

    pub fn izgara(&self, cihaz: &str) -> Option<Arc<Vec<u8>>> {
        self.ic().bagli.get(cihaz)?.izgara.as_ref().map(|i| i.1.clone())
    }

    // --- Kayıt ---

    pub fn kayit_penceresi(&self, acik: bool) {
        let mut ic = self.ic();
        ic.kayit_bitis = acik.then(|| Instant::now() + KAYIT_SURESI);
        ic.esleme = 0;
        if !acik {
            // Onaylanmış ama sertifikasını henüz almamış olanlar kalsın.
            ic.bekleyen.retain(|_, b| b.onay);
        }
        drop(ic);
        self.bildir(Olay::Degisti);
    }

    /// Bu bilgisayarın adresleri; öğrenciye elle girilecekse gösterilir.
    pub fn adresler(&self) -> Vec<String> {
        platform::bilgi::yerel_adresler().iter().map(ToString::to_string).collect()
    }

    /// Öğrenci kurulumunda kullanılacak dosya.
    pub fn kayit_dosyasi(&self) -> Result<Vec<u8>> {
        let ic = self.ic();
        let mut adresler = self.adresler();
        // DHCP adresi değişirse Windows ağında adla da bulunabilsin.
        adresler.push(platform::bilgi::kunye().ad);
        Ok(serde_json::to_vec_pretty(&KayitDosyasi {
            sinif: self.ca.sinif.clone(),
            sinif_adi: ic.depo.sinif_adi().into(),
            ca: self.ca.sertifika.clone(),
            anahtar: ic.depo.kayit_anahtari().into(),
            adresler,
            port: self.adres()?.port(),
        })?)
    }

    pub fn kaydi_onayla(&self, kimlikler: &[String]) {
        let mut ic = self.ic();
        for k in kimlikler {
            if let Some(b) = ic.bekleyen.get_mut(k) {
                b.onay = true;
            }
        }
        drop(ic);
        self.bildir(Olay::Degisti);
    }

    pub fn kaydi_reddet(&self, kimlik: &str) {
        self.ic().bekleyen.remove(kimlik);
        self.bildir(Olay::Degisti);
    }

    fn kayit_istegi(&self, i: KayitIstegi, ip: IpAddr) -> Result<KayitYaniti> {
        let mut ic = self.ic();
        if i.surum != SURUM {
            return Ok(KayitYaniti::Reddedildi(format!("sürüm uyuşmuyor: öğrenci {}, öğretmen {SURUM}", i.surum)));
        }
        if hex(&i.anahtar) != ic.depo.kayit_anahtari() {
            return Ok(KayitYaniti::Reddedildi("kayıt dosyası eski".into()));
        }
        let kimlik = parmak_izi(i.csr.as_bytes())[..16].to_string();
        let ad = temiz_ad(&i.ad);
        // Onaylanan cihaz, öğretmen pencereyi hemen kapatsa da sertifikasını alabilmeli.
        if !ic.kayit_acik() && !ic.bekleyen.get(&kimlik).is_some_and(|b| b.onay) {
            return Ok(KayitYaniti::Reddedildi("öğretmen konsolunda kayıt kapalı".into()));
        }
        if let Some(b) = ic.bekleyen.get(&kimlik) {
            if !b.onay {
                return Ok(KayitYaniti::Bekliyor);
            }
            let sertifika = self.ca.ogrenci_imzala(&b.csr, &kimlik)?;
            let der = pem_der(&sertifika)?;
            let eski = ic.depo.cihaz(&kimlik).cloned();
            let c = Cihaz { parmak_izi: parmak_izi(&der), ad: eski.map_or(ad, |e| e.ad), ..Default::default() };
            ic.depo.cihaz_yaz(&kimlik, c)?;
            ic.bekleyen.remove(&kimlik);
            drop(ic);
            self.bildir(Olay::Degisti);
            return Ok(KayitYaniti::Onaylandi { sertifika });
        }
        ensure!(ic.yer_var(ip), "çok fazla bekleyen kayıt");
        // Kod hesabı yavaştır; kilit altında yapılmaz.
        drop(ic);
        let kod = onay_kodu(&i.csr)?;
        ic = self.ic();
        ensure!(ic.yer_var(ip), "kayıt kapandı ya da doldu");
        ic.bekleyen.entry(kimlik).or_insert(Bekleyen { ad, csr: i.csr, kod, onay: false, ip });
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(KayitYaniti::Bekliyor)
    }

    /// Dosyasız kayıt, ilk adım: öğrenciye gidecek sınıf dosyası.
    fn esleme_basla(&self, i: &EslemeBasla) -> Result<Vec<u8>> {
        ensure!(i.surum == SURUM, "sürüm uyuşmuyor: öğrenci {}, öğretmen {SURUM}", i.surum);
        {
            let mut ic = self.ic();
            ensure!(ic.kayit_acik(), "öğretmen konsolunda kayıt kapalı");
            ensure!(ic.esleme < AZAMI_ESLEME, "çok fazla deneme yapıldı; öğretmen Bilgisayar ekle penceresini kapatıp açsın");
            ic.esleme += 1;
        }
        self.kayit_dosyasi()
    }

    /// Dosyasız kayıt, son adım. Sertifikayı, onaydan sonra servis `kayit_istegi` ile alır.
    fn esleme_ac(&self, taahhut: &[u8; 32], dosya: &[u8], rastgele: &[u8; 32], a: EslemeAc, ip: IpAddr) -> Result<KayitYaniti> {
        ensure!(esleme_taahhudu(&a.rastgele, &a.csr) == *taahhut, "geçersiz istek");
        let kod = esleme_kodu(dosya, &a.csr, &a.rastgele, rastgele);
        let kimlik = parmak_izi(a.csr.as_bytes())[..16].to_string();
        let mut ic = self.ic();
        // Kurulum yeniden çalıştırıldıysa kod değişir; eski onay da geçmez.
        ic.bekleyen.remove(&kimlik);
        ensure!(ic.yer_var(ip), "kayıt kapandı ya da doldu");
        ic.bekleyen.insert(kimlik, Bekleyen { ad: temiz_ad(&a.ad), csr: a.csr, kod, onay: false, ip });
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(KayitYaniti::Bekliyor)
    }

    // --- Cihaz ve sınıf ayarları ---

    pub fn sinif_adlandir(&self, ad: &str) -> Result<()> {
        self.ic().depo.sinif_adlandir(temiz_ad(ad))?;
        self.bildir(Olay::Degisti);
        Ok(())
    }

    pub fn cihaz_adlandir(&self, cihaz: &str, ad: &str) -> Result<()> {
        let mut ic = self.ic();
        let mut c = ic.depo.cihaz(cihaz).context("cihaz yok")?.clone();
        c.ad = temiz_ad(ad);
        ic.depo.cihaz_yaz(cihaz, c)?;
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(())
    }

    /// Listeden silinen cihaz bir daha bağlanamaz; yeniden kaydolması gerekir.
    pub fn cihaz_sil(&self, cihaz: &str) -> Result<()> {
        let mut ic = self.ic();
        ic.depo.cihaz_sil(cihaz)?;
        ic.kilit.remove(cihaz);
        ic.kisit.remove(cihaz);
        // Yanıt bekleyen komutlar süre dolana dek beklemesin.
        ic.sorular.retain(|_, (c, _)| c != cihaz);
        if let Some(b) = ic.bagli.remove(cihaz) {
            b.b.close(KOD_KAYITSIZ, b"");
        }
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(())
    }

    pub fn yedekle(&self, parola: &str) -> Result<Vec<u8>> {
        // Şifreleme bilerek yavaştır; bu sırada sınıf kilitli kalmasın.
        let depo = self.ic().depo.clone();
        depo.yedekle(&self.ca, parola)
    }

    // --- İstenen durum ---

    /// Bağlı öğrencilere hemen, ötekilere bağlandıklarında gider.
    pub fn kombinasyon_ayarla(&self, tuslar: Vec<u8>) -> Result<()> {
        dogrula::kilit_tuslari(&tuslar).map_err(anyhow::Error::msg)?;
        let mut ic = self.ic();
        ic.depo.kilit_tuslari_yaz(tuslar)?;
        self.yansit(&mut ic);
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(())
    }

    /// `metin` boş değilse kilitler, `None` ise çözer. Kilit kendiliğinden açılmadığı için, konsol
    /// çökerse çıkış yolu kalsın diye önce kombinasyon ayarlanmış olmalıdır.
    pub fn kilitle(&self, cihazlar: &[String], metin: Option<&str>) -> Result<()> {
        let mut ic = self.ic();
        ensure!(metin.is_none() || !ic.depo.kilit_tuslari().is_empty(), "önce kilit açma kombinasyonunu ayarlayın");
        for c in cihazlar {
            match metin {
                Some(m) => {
                    let k = Kilit { no: u64::from_le_bytes(rastgele()), metin: m.chars().take(500).collect() };
                    ic.kilit.insert(c.clone(), k);
                }
                None => drop(ic.kilit.remove(c)),
            }
        }
        self.yansit(&mut ic);
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(())
    }

    /// Kısıtlamanın tamamını değiştirir; varsayılan değer hepsini kaldırır.
    pub fn kisitla(&self, cihazlar: &[String], k: Kisit) -> Result<()> {
        let k = k.dogrula().map_err(anyhow::Error::msg)?;
        let mut ic = self.ic();
        for c in cihazlar {
            if k == Kisit::default() {
                ic.kisit.remove(c);
            } else {
                ic.kisit.insert(c.clone(), k.clone());
            }
        }
        self.yansit(&mut ic);
        drop(ic);
        self.bildir(Olay::Degisti);
        Ok(())
    }

    /// Odaktaki öğrencinin faresini ve klavyesini kapatır, öğretmeninkini ona bağlar.
    pub fn denetle(&self, acik: bool) {
        let mut ic = self.ic();
        ic.denetim = acik;
        self.yansit(&mut ic);
    }

    /// Hangi ekranların izleneceği. Küçük resimler yalnızca `izgara` doğruyken istenir.
    pub fn izle(&self, izgara: bool, odak: Option<(String, Izleme)>, baslik_gonder: bool) {
        let mut ic = self.ic();
        // Denetim, başka bir öğrenciye geçince sürmemeli.
        ic.denetim &= odak.as_ref().map(|o| &o.0) == ic.odak.as_ref().map(|o| &o.0);
        (ic.izgara, ic.odak, ic.baslik_gonder) = (izgara, odak, baslik_gonder);
        if !izgara {
            // Eski görüntü, izleme kapandıktan sonra bellekte kalmasın.
            ic.bagli.values_mut().for_each(|b| b.izgara = None);
        }
        self.yansit(&mut ic);
    }

    /// Değişen istenen durumları bağlı cihazlara gönderir.
    fn yansit(&self, ic: &mut Ic) {
        let yeni: Vec<_> = ic.bagli.keys().map(|k| (k.clone(), ic.istenen(k))).collect();
        for (k, i) in yeni {
            let b = ic.bagli.get_mut(&k).unwrap();
            if b.son_istenen != i {
                b.son_istenen = i.clone();
                b.gonder(OgretmenMesaji::Istenen(i));
            }
        }
    }

    // --- Komutlar ---

    pub async fn komut(&self, cihaz: &str, komut: Komut) -> Result<Yanit> {
        let id = self.sayac.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut ic = self.ic();
            ensure!(ic.bagli.contains_key(cihaz), "bilgisayar bağlı değil");
            ic.sorular.insert(id, (cihaz.into(), tx));
            ic.bagli[cihaz].gonder(OgretmenMesaji::Komut { id, komut });
        }
        let r = tokio::time::timeout(Duration::from_secs(10), rx).await;
        self.ic().sorular.remove(&id);
        match r {
            Ok(Ok(Ok(y))) => Ok(y),
            Ok(Ok(Err(e))) => bail!(e),
            Ok(Err(_)) => bail!("bağlantı koptu"),
            Err(_) => bail!("bilgisayar yanıt vermedi"),
        }
    }

    pub fn girdi(&self, cihaz: &str, g: Girdi) {
        let ic = self.ic();
        if ic.odak.as_ref().is_some_and(|o| o.0 == cihaz)
            && let Some(b) = ic.bagli.get(cihaz)
        {
            // Fare taşımaları kaybolabilir; tuş bırakma kaybolursa `gonder` bağlantıyı keser.
            match g {
                Girdi::FareTasi { .. } => drop(b.tx.try_send(OgretmenMesaji::Girdi(g))),
                _ => b.gonder(OgretmenMesaji::Girdi(g)),
            }
        }
    }

    pub fn anahtar_kare_iste(&self, cihaz: &str) {
        if let Some(b) = self.ic().bagli.get(cihaz) {
            b.gonder(OgretmenMesaji::AnahtarKare);
        }
    }

    /// Kapalı bilgisayarları ağdan açar (Wake-on-LAN).
    pub async fn uyandir(&self, cihazlar: &[String]) -> Result<usize> {
        let mac: Vec<[u8; 6]> = {
            let ic = self.ic();
            cihazlar.iter().filter(|c| !ic.bagli.contains_key(*c)).filter_map(|c| ic.depo.cihaz(c)).flat_map(|c| c.mac.clone()).collect()
        };
        let s = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
        s.set_broadcast(true)?;
        for m in &mac {
            for a in platform::bilgi::yayin_adresleri() {
                let _ = s.send_to(&sihirli_paket(m), (a, 9)).await;
            }
        }
        Ok(mac.len())
    }
}

impl Ic {
    fn kayit_acik(&self) -> bool {
        self.kayit_bitis.is_some_and(|b| Instant::now() < b)
    }

    fn yer_var(&self, ip: IpAddr) -> bool {
        self.kayit_acik() && self.bekleyen.len() < AZAMI_BEKLEYEN && (ip.is_loopback() || self.bekleyen.values().filter(|b| b.ip == ip).count() < AZAMI_BEKLEYEN_IP)
    }

    fn istenen(&self, cihaz: &str) -> Istenen {
        Istenen {
            kilit: self.kilit.get(cihaz).cloned(),
            izleme: match &self.odak {
                Some((c, i)) if c == cihaz => *i,
                _ if self.izgara => Izleme::Izgara,
                _ => Izleme::Bosta,
            },
            yayin: self.yayin.as_ref().filter(|y| y.alicilar.contains(cihaz)).map(|y| y.kip),
            baslik_gonder: self.baslik_gonder,
            tuslar: self.depo.kilit_tuslari().into(),
            kisit: self.kisit.get(cihaz).cloned().unwrap_or_default(),
            denetim: self.denetim && self.odak.as_ref().is_some_and(|o| o.0 == cihaz),
        }
    }
}

impl Bagli {
    /// Kuyruk ancak öğrenci hiç okumuyorsa dolar. Mesaj atlamak durumu bozar; bağlantı
    /// kesilirse yeniden bağlanınca istenen durum bütünüyle gönderilir.
    fn gonder(&self, m: OgretmenMesaji) {
        if self.tx.try_send(m).is_err() {
            self.b.close(ag::tasima::KOD_PROTOKOL, b"kuyruk dolu");
        }
    }
}

/// Ağdan veya kullanıcıdan gelen ad: denetim karakterleri atılır, uzunluk sınırlanır.
fn temiz_ad(ad: &str) -> String {
    let t = kirp(ad, 64);
    if t.is_empty() { "adsız".into() } else { t }
}

fn kirp(s: &str, n: usize) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).take(n).collect();
    t.trim().into()
}

fn sihirli_paket(mac: &[u8; 6]) -> Vec<u8> {
    [&[0xFF; 6][..], &mac.repeat(16)].concat()
}

/// Rastgele kayıt anahtarı (128 bit).
fn yeni_anahtar() -> String {
    hex(&rastgele::<16>())
}
