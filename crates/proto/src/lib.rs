//! Öğretmen, servis ve ajan arasındaki sözleşme. İşletim sistemi çağrısı içermez.

pub mod dogrula;
pub mod kilit;
pub mod kisit;
pub mod suzgec;
pub mod tel;

use serde::{Deserialize, Serialize};

pub const SURUM: u16 = 4;
pub const QUIC_PORT: u16 = 47110;
pub const KESIF_PORT: u16 = 47111;

/// Kontrol mesajı üst sınırı. Aşan mesaj okunmadan bağlantı kapatılır.
pub const AZAMI_MESAJ: usize = 256 * 1024;
pub const AZAMI_KARE: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Izleme {
    /// Yakalama kapalı, yalnızca durum özeti gider.
    #[default]
    Bosta,
    /// Küçük JPEG, en fazla saniyede bir kare.
    Izgara,
    /// Akıcı görüntü, H.264.
    Odak,
    /// Akıcı görüntü, JPEG: öğretmenin tarayıcı bileşeni H.264 çözemiyorsa.
    OdakJpeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum YayinKipi {
    TamEkran,
    Pencere,
}

/// Öğretmenin bir öğrenci için istediği durumun tamamı. Komut kuyruğu yerine her
/// değişiklikte ve her yeniden bağlanmada bütün olarak gönderilir.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Istenen {
    pub kilit: Option<kilit::Kilit>,
    /// Kilidi bağlantı yokken de açan tuşlar (`dogrula::kilit_tuslari`). Günlüğe yazılmaz.
    pub tuslar: Vec<u8>,
    pub izleme: Izleme,
    pub yayin: Option<YayinKipi>,
    /// Aktif pencere başlığı durum özetine eklensin mi?
    pub baslik_gonder: bool,
    /// Öğretmen bilgisayarı kullanıyor: öğrencinin faresi ve klavyesi kapalıdır.
    pub denetim: bool,
    /// Servis uygular; ajana iletilmez.
    pub kisit: kisit::Kisit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Guc {
    Kapat,
    YenidenBaslat,
    OturumuKapat,
}

/// Bir kez yapılacak işler. Her biri bir kimlikle gider ve bir sonuç döner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Komut {
    Mesaj(String),
    WebAc(String),
    UygulamaAc { yol: String, argumanlar: Vec<String> },
    PencereListele,
    PencereKapat { kimlik: u64, zorla: bool },
    Guc(Guc),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pencere {
    pub kimlik: u64,
    pub baslik: String,
    pub surec: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Yanit {
    Tamam,
    Pencereler(Vec<Pencere>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FareTusu {
    Sol,
    Orta,
    Sag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Girdi {
    /// Yakalanan ekrana göre konum; 0..=65535 aralığına ölçeklenmiş.
    FareTasi { x: u16, y: u16 },
    FareTusu { tus: FareTusu, basili: bool },
    /// Pozitif: yukarı / sağa. Birim: tekerlek çentiği.
    Teker { dikey: i8, yatay: i8 },
    /// PS/2 set 1 tarama kodu; genişletilmiş tuşlarda üst bayt 0xE0.
    Tus { kod: u16, basili: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OgretmenMesaji {
    Istenen(Istenen),
    Komut { id: u64, komut: Komut },
    Girdi(Girdi),
    /// Kod çözücü bozuldu veya yeni açıldı; sıradaki kare anahtar olsun.
    AnahtarKare,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kunye {
    pub surum: u16,
    pub ad: String,
    pub isletim: String,
    /// Uzaktan açma (Wake-on-LAN) için.
    pub mac: Vec<[u8; 6]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Durum {
    pub kullanici: Option<String>,
    pub pencere: Option<String>,
    pub cpu: u8,
    pub ram: u8,
    /// Ekran neden görünmüyor? (oturum yok, yakalama sınırı dolu, Wayland ...)
    pub ekran_sorunu: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OgrenciMesaji {
    /// Kontrol akışının ilk mesajı olmak zorundadır.
    Merhaba(Kunye),
    Durum(Durum),
    Kilitli(bool),
    /// Bu numaralı kilit, bilgisayarın başında öğretmenin tuş kombinasyonuyla açıldı.
    KilitAcildi(u64),
    Sonuc { id: u64, sonuc: Result<Yanit, String> },
    /// Yayın karesi kaçtı veya çözülemedi.
    YayinAnahtarIste,
    /// İstenen kısıtlama neden uygulanamıyor? `None`: sorun kalmadı.
    KisitHatasi(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KareTuru {
    Jpeg,
    H264,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kare {
    pub tur: KareTuru,
    /// Tek başına çözülebilir mi? JPEG'de hep doğrudur.
    pub anahtar: bool,
    pub sira: u32,
    pub en: u16,
    pub boy: u16,
    pub veri: Vec<u8>,
}

/// Servisten ajana (yerel IPC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AjanaMesaj {
    Ogretmen(OgretmenMesaji),
    /// Öğretmen bağlantısı koptu: izleme, denetim ve yayın hemen durur, kilit kalır.
    Koptu,
    Yayin(Kare),
    /// Ağ ekran karelerine yetişemiyor: bit hızını düşür, anahtar kare yolla.
    Yavasla,
    /// Site kuralları değişti: Chrome ve Edge pencerelerini kapat. Kalanı servis sonlandırır.
    TarayiciKapat,
}

/// Ajandan servise (yerel IPC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AjandanMesaj {
    Ogrenci(OgrenciMesaji),
    Kare(Kare),
    /// Yayını çözemiyorum, öğretmenden anahtar kare iste.
    YayinAnahtarIste,
    /// Tam ekran perde açıldı/kapandı; servis Ctrl+Alt+Del politikalarını buna göre uygular.
    TamEkran(bool),
}

/// Bir öğrenciden bir kerede toplanacak ödevin sınırları; iki taraf da denetler.
pub const ODEV_AZAMI_DOSYA: usize = 500;
pub const ODEV_AZAMI_BOYUT: u64 = 500 << 20;
pub const ODEV_AZAMI_DERINLIK: usize = 8;
/// Bildirilen en fazla atlanmış dosya.
pub const ODEV_AZAMI_ATLANAN: usize = 50;

/// Öğretmenin açtığı veri akışının ilk mesajı.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Akis {
    Dosya(DosyaBasligi),
    /// Yanıt: `Son` ile biten `OdevParca` dizisi.
    OdevTopla,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OdevParca {
    /// Yeni dosya: teslim klasörüne göre klasörler ve dosya adı.
    Dosya(Vec<String>),
    Veri(Vec<u8>),
    Bitti,
    /// Alınamayan dosya; yarıda kaldıysa gelen kısmı atılır.
    Atlandi { ad: String, neden: String },
    Son(Result<(), String>),
}

/// Gönderilecek dosyanın başlığı.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DosyaBasligi {
    pub ad: String,
    pub boyut: u64,
    pub sha256: [u8; 32],
}

/// Öğrencinin dosya başlığına yanıtı.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DosyaYaniti {
    /// Bu bayttan itibaren gönder (yarım kalan aktarım sürer).
    Basla(u64),
    Reddedildi(String),
}

/// Cihaz kaydı: ayrı ALPN üzerinde, sertifikasız istemciyle tek istek/yanıt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KayitIstegi {
    pub surum: u16,
    pub anahtar: [u8; 16],
    pub ad: String,
    /// PEM biçiminde sertifika imzalama isteği. Özel anahtar cihazdan çıkmaz.
    pub csr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KayitYaniti {
    Onaylandi { sertifika: String },
    /// Öğretmen henüz onaylamadı; istemci aynı istekle yeniden dener.
    Bekliyor,
    Reddedildi(String),
}

/// Kayıt dosyası olmadan tanışma: ayrı ALPN üzerinde, iki taraf da henüz doğrulanmamışken.
/// Araya giren biri kodu tutturamasın diye öğrenci, öğretmenin rastgele sayısını görmeden önce
/// kendininkine bağlanır (taahhüt); kod ikisinden, dosyadan ve öğrencinin anahtarından türer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EslemeBasla {
    pub surum: u16,
    pub taahhut: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EslemeTeklifi {
    /// `kayit.json` içeriği ve öğretmenin rastgele sayısı.
    Sinif { dosya: Vec<u8>, rastgele: [u8; 32] },
    Reddedildi(String),
}

/// Taahhüdün açılması. Yanıtı `KayitYaniti`dir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EslemeAc {
    pub ad: String,
    pub csr: String,
    pub rastgele: [u8; 32],
}

/// Yerel ağ keşfi. Yalnızca ipucudur: kimlik her zaman TLS ya da eşleme koduyla doğrulanır.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kesif {
    /// Boş sınıf: henüz kaydı olmayan bilgisayar. Yalnızca kayıt penceresi açık öğretmen yanıtlar.
    Ara { sinif: String },
    Buradayim { sinif: String, port: u16 },
}
pub const KESIF_IMZA: &[u8; 4] = b"SNF1";
