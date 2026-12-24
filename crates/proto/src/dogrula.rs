//! Ağdan gelen metinlerin denetimi.

/// Dosya adını denetler. Yol içeren, gizli veya Windows'ta özel anlamı olan adlar reddedilir;
/// "düzeltmek" yerine reddetmek, iki farklı adın aynı dosyaya düşmesini de önler.
pub fn dosya_adi(ad: &str) -> Result<&str, &'static str> {
    if ad.is_empty() || ad.len() > 200 {
        return Err("dosya adı boş veya çok uzun");
    }
    if ad.starts_with('.') || ad.ends_with(['.', ' ']) || ad.starts_with(' ') {
        return Err("dosya adı nokta veya boşlukla başlayamaz ya da bitemez");
    }
    if ad.chars().any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)) {
        return Err("dosya adında izin verilmeyen karakter var");
    }
    let kok = ad.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numarali = |on: &str| kok.strip_prefix(on).is_some_and(|k| k.chars().count() == 1 && "0123456789¹²³".contains(k));
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&kok.as_str()) || numarali("COM") || numarali("LPT") {
        return Err("bu ad Windows'ta ayrılmış");
    }
    Ok(ad)
}

/// Yazı yönünü değiştirip uzantıyı gizleyebilen işaretler: "ödev[RLO]fdp.exe" → "ödevexe.pdf".
fn yon_isareti(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Öğrenciden öğretmene gelen dosya ve klasör adı. Klasörde yalnızca durmaları bile öğretmen
/// bilgisayarını öğrencinin adresine bağlayabilen (simge yolu) kısayol türleri alınmaz.
pub fn odev_adi(ad: &str) -> Result<&str, &'static str> {
    dosya_adi(ad)?;
    if ad.contains(yon_isareti) {
        return Err("dosya adında izin verilmeyen karakter var");
    }
    // "ödev.{GUID}" klasörünü Gezgin kendi özel klasörlerinden biri gibi açar.
    if ad.contains(".{") {
        return Err("dosya adında izin verilmeyen karakter var");
    }
    let k = ad.to_lowercase();
    if ["lnk", "url", "scf", "pif", "library-ms", "search-ms", "searchconnector-ms", "website", "appref-ms"].iter().any(|u| k.strip_suffix(u).is_some_and(|k| k.ends_with('.'))) {
        return Err("kısayol, dosyanın kendisi değil");
    }
    if ["desktop.ini", "autorun.inf"].contains(&k.as_str()) {
        return Err("sistem dosyası");
    }
    Ok(ad)
}

/// Serbest metni (bilgisayar, kullanıcı veya ödev adı) klasör adına çevirir.
pub fn klasor_adi(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || yon_isareti(c) || r#"\/:*?"<>|{}"#.contains(c) { '_' } else { c }).take(48).collect();
    let t = t.trim_matches([' ', '.']);
    if odev_adi(t).is_ok() { t.into() } else { format!("_{t}") }
}

/// Yalnızca http(s). `file:` ve özel protokoller program başlatabildiği için reddedilir.
pub fn web_adresi(url: &str) -> Result<&str, &'static str> {
    let kucuk = url.to_ascii_lowercase();
    let kalan = kucuk.strip_prefix("https://").or_else(|| kucuk.strip_prefix("http://"));
    if !kalan.is_some_and(|k| k.starts_with(|c: char| c.is_alphanumeric() || c == '[')) {
        return Err("adres http:// veya https:// ile başlamalı");
    }
    if url.len() > 2000 || url.chars().any(|c| c.is_control() || c.is_whitespace() || r#""'<>`\^|"#.contains(c)) {
        return Err("adres çok uzun veya geçersiz karakter içeriyor");
    }
    Ok(url)
}

/// Site adını sadeleştirir: `https://www.eba.gov.tr/ders?x` → `eba.gov.tr`. Kural bütün alt alan
/// adlarını kapsadığı için `www.` atılır; kalsaydı asıl adres kural dışında kalırdı.
pub fn site(s: &str) -> Result<String, String> {
    let k = s.trim().to_ascii_lowercase();
    let k = k.split_once("://").map_or(k.as_str(), |(_, k)| k);
    let k = k.split(['/', '?', '#']).next().unwrap_or("");
    let k = k.split_once(':').map_or(k, |(k, _)| k).trim_end_matches('.');
    let k = k.strip_prefix("*.").unwrap_or(k);
    let k = k.strip_prefix("www.").unwrap_or(k);
    let parca = |p: &str| (1..=63).contains(&p.len()) && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if k.len() > 253 || !k.contains('.') || !k.split('.').all(parca) {
        return Err(format!("site adresi geçersiz: {}", s.trim().chars().take(80).collect::<String>()));
    }
    Ok(k.into())
}

/// Program adını sadeleştirir: `C:\\Oyun\\Steam.exe` → `steam`.
pub fn uygulama(s: &str) -> Result<String, String> {
    let k = s.trim().to_lowercase();
    let k = k.rsplit(['\\', '/']).next().unwrap_or("");
    let k = k.strip_suffix(".exe").unwrap_or(k).trim();
    let kisa: String = s.trim().chars().take(80).collect();
    // Kısa ad, ilgisiz birçok programın başına uyar.
    if !(3..=60).contains(&k.chars().count()) || k.chars().any(|c| c.is_control() || r#":*?"<>|"#.contains(c)) {
        return Err(format!("program adı en az 3 harf olmalı ve özel karakter içermemeli: {kisa}"));
    }
    if crate::kisit::KORUNAN.contains(&k) {
        return Err(format!("Windows'un çalışması için gerekli, yasaklanamaz: {kisa}"));
    }
    Ok(k.into())
}

/// Kilit açma kombinasyonu: sağ/sol ayrımı olmayan (alt bayt) tarama kodları.
pub fn kilit_tuslari(t: &[u8]) -> Result<(), &'static str> {
    if !(3..=6).contains(&t.len()) || t.iter().enumerate().any(|(i, k)| t[..i].contains(k)) {
        return Err("kombinasyon en az üç, en çok altı farklı tuştan oluşmalı");
    }
    // Windows tuşları (5B, 5C) ve ötesi sisteme aittir. Sağ Shift (36) sol Shift (2A) olarak gelir.
    if t.iter().any(|k| !(1..=0x58).contains(k) || *k == 0x36) {
        return Err("kombinasyonda kullanılamayan bir tuş var");
    }
    if [0x1D, 0x38, 0x53].iter().all(|k| t.contains(k)) {
        return Err("Ctrl+Alt+Del Windows'a ayrılmıştır");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kombinasyon_kurallari() {
        assert!(kilit_tuslari(&[0x1D, 0x38, 0x25]).is_ok());
        for k in [&[0x1D, 0x38][..], &[0x1D, 0x1D, 0x38], &[1, 2, 3, 4, 5, 6, 7], &[0x1D, 0x38, 0x53], &[0x1D, 0x5B, 0x25], &[0x2A, 0x36, 0x25], &[0, 1, 2]] {
            assert!(kilit_tuslari(k).is_err(), "{k:?}");
        }
    }

    #[test]
    fn odev_ve_klasor_adlari() {
        for iyi in ["ödev.docx", "Ali Ç. ödev (2).sb3", "proje", "lnk.txt"] {
            assert!(odev_adi(iyi).is_ok(), "{iyi}");
        }
        for kotu in ["..", r"a\b", "a/b", "C:x", "x:gizli", "CON.txt", ".gizli", "ödev.LNK", "a.url", "Desktop.ini", "ödev\u{202E}fdp.exe", "ödev.{ED7BA470-8E54-465E-825C-99712043E01C}", ""] {
            assert!(odev_adi(kotu).is_err(), "{kotu:?}");
        }
        for (s, k) in [("LAB1-PC03 (ali)", "LAB1-PC03 (ali)"), (r"..\..\x", "_.._x"), ("24/12 14:30.", "24_12 14_30"), ("nul", "_nul"), ("", "_"), ("...", "_"), ("a.lnk", "_a.lnk"), ("a.{b}", "a._b_")] {
            assert_eq!(klasor_adi(s), k);
        }
        // Sonuç her zaman tek ve geçerli bir ad olmalı.
        for s in ["x.", " . ", "con", "\u{202E}", &"ş. ".repeat(60)] {
            assert!(dosya_adi(&klasor_adi(s)).is_ok(), "{s:?}");
        }
    }

    #[test]
    fn site_ve_program_adlari() {
        for (s, k) in [("https://www.eba.gov.tr/ders?x=1", "eba.gov.tr"), ("EBA.gov.tr.", "eba.gov.tr"), ("*.meb.k12.tr", "meb.k12.tr"), (" http://10.0.0.5:8080/ ", "10.0.0.5"), ("www.tr", "tr.")] {
            let r = site(s);
            if k == "tr." { assert!(r.is_err()) } else { assert_eq!(r.unwrap(), k) }
        }
        for kotu in ["", "*", "https://", "eba", "a..b", "-a.com", "a b.com", "çiçek.com", "a.com\n", "a_b.com", "[::1]"] {
            // Satır sonu kırpılır; gerisi reddedilir.
            assert_eq!(site(kotu).is_ok(), kotu == "a.com\n", "{kotu:?}");
        }
        for (s, k) in [(r"C:\Oyun\Steam.EXE", "steam"), ("roblox", "roblox"), (" Minecraft Launcher ", "minecraft launcher")] {
            assert_eq!(uygulama(s).unwrap(), k);
        }
        for kotu in ["", "ab", "a*b.exe", "explorer.exe", "svchost", r"C:\x\", ".exe"] {
            assert!(uygulama(kotu).is_err(), "{kotu:?}");
        }
    }

    #[test]
    fn dosya_adlari() {
        for iyi in ["ödev.pdf", "proje 1.zip", "a", "com10.txt", "console.log", "İçerik (2).docx"] {
            assert!(dosya_adi(iyi).is_ok(), "{iyi}");
        }
        for kotu in ["", "..", "../a", r"a\b", "a/b", "c:a", "a:akis", "NUL", "nul.txt", "Com1.pdf", "LPT³", "con .txt", ".gizli", "a.", "a ", " a", "a\0b", "a\nb"] {
            assert!(dosya_adi(kotu).is_err(), "{kotu:?}");
        }
        assert!(dosya_adi(&"a".repeat(201)).is_err());
    }

    #[test]
    fn web_adresleri() {
        for iyi in ["https://eba.gov.tr", "HTTP://10.0.0.5:8080/a?b=c&d=%20#e", "http://[::1]/"] {
            assert!(web_adresi(iyi).is_ok(), "{iyi}");
        }
        for kotu in ["", "eba.gov.tr", "file:///c:/windows", "javascript:alert(1)", "https://", "https:///x", "https://a b", "https://a\"b", "ms-settings:"] {
            assert!(web_adresi(kotu).is_err(), "{kotu:?}");
        }
    }
}
