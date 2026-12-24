//! İşletim sistemi katmanı (Windows). `unsafe` yalnızca burada bulunur.

pub mod bilgi;

/// Günlüğe zamanıyla birlikte bir satır yazar (standart hata; bkz. `gunluk_ac`).
#[macro_export]
macro_rules! gunluk {
    ($($a:tt)*) => { eprintln!("{} {}", $crate::saat(), format_args!($($a)*)) };
}

mod win;
pub use win::*;

/// Sıkı dizilmiş (satır başına `en * 4` bayt), yukarıdan aşağı BGRA görüntü.
#[derive(Debug, Clone, Default)]
pub struct Goruntu {
    pub en: u32,
    pub boy: u32,
    pub bgra: Vec<u8>,
}

/// Son bakıştan beri ne değişti?
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Degisim {
    pub goruntu: bool,
    pub imlec: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerdeKipi {
    /// Ayrı masaüstünde tam ekran; kullanıcı buradan başka bir yere geçemez.
    TamEkran,
    /// Kullanıcının masaüstünde sıradan bir pencere.
    Pencere,
}

/// Perdede gösterilen.
#[derive(Debug, Clone)]
pub enum Icerik {
    Metin { baslik: String, metin: String },
    Goruntu(Goruntu),
}

/// Önce geçici dosyaya yazar; elektrik kesilirse eski dosya sağlam kalır.
pub fn guvenli_yaz(yol: &std::path::Path, veri: &[u8]) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::io::Write;
    let gecici = yol.with_extension("gecici");
    let mut f = std::fs::File::create(&gecici).with_context(|| format!("yazılamadı: {}", gecici.display()))?;
    f.write_all(veri)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&gecici, yol)?;
    Ok(())
}
