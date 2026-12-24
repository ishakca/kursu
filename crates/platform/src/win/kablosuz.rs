//! Kablosuz ağ: ders sırasında kapatılan bağlantıyı geri getirir ve gecikmeyi düşük tutar.

use super::genis;
use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{ConvertInterfaceGuidToLuid, ConvertInterfaceLuidToIndex, GetBestInterface};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::core::{GUID, PCWSTR, PWSTR};

/// Windows'ta kayıtlı bir kablosuz ağ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ag {
    pub ad: String,
    /// Öğrenci ağı "unutursa" geri yüklemek için. Parola, Windows'un bu bilgisayara özel
    /// şifrelemesiyle kapalı durur.
    pub xml: Option<String>,
}

pub struct Kablosuz(HANDLE);

// Tutamaç bir işaretçi değil, servis tarafındaki oturumun numarasıdır.
unsafe impl Send for Kablosuz {}

impl Drop for Kablosuz {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

/// `Wlan*` işlevlerinin ayırdığı bellek.
struct Bellek<T>(*mut T);

impl<T> Drop for Bellek<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WlanFreeMemory(self.0 as *const c_void) };
        }
    }
}

fn metin(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

#[derive(Debug, PartialEq, Eq)]
enum Adim {
    Yok,
    RadyoAc,
    Baglan,
}

/// `bagli`: şu an bağlı olunan ağ. `degistir`: başka ağa bağlıysa ayrılınsın mı?
/// `zorla`: ağ listede görünmese de dene (gizli ağ, bayat liste).
fn adim(radyo_kapali: bool, durum: WLAN_INTERFACE_STATE, bagli: Option<&str>, hedef: &str, degistir: bool, zorla: bool, hedef_gorunur: impl Fn() -> bool) -> Adim {
    if radyo_kapali {
        return Adim::RadyoAc;
    }
    match bagli {
        Some(b) if b != hedef && degistir && hedef_gorunur() => Adim::Baglan,
        None if durum == wlan_interface_state_disconnected && (zorla || hedef_gorunur()) => Adim::Baglan,
        // Doğru ağda ya da bağlanmak üzere.
        _ => Adim::Yok,
    }
}

impl Kablosuz {
    /// Kablosuz kartı veya Windows'un kablosuz servisi yoksa `None`.
    pub fn ac() -> Option<Self> {
        let (mut surum, mut h) = (0, HANDLE::default());
        (unsafe { WlanOpenHandle(2, None, &mut surum, &mut h) } == 0).then_some(Self(h))
    }

    /// Windows'un kablosuz servisi yeniden başladıysa tutamaç geçersizdir; yenisi açılmalı.
    pub fn saglam(&self) -> bool {
        let mut l = std::ptr::null_mut();
        let r = unsafe { WlanEnumInterfaces(self.0, None, &mut l) };
        drop(Bellek(l));
        r == 0
    }

    fn kartlar(&self) -> Vec<(GUID, WLAN_INTERFACE_STATE)> {
        let mut l = std::ptr::null_mut();
        if unsafe { WlanEnumInterfaces(self.0, None, &mut l) } != 0 || l.is_null() {
            return vec![];
        }
        let l = Bellek(l);
        let k = unsafe { std::slice::from_raw_parts(&raw const (*l.0).InterfaceInfo as *const WLAN_INTERFACE_INFO, (*l.0).dwNumberOfItems as usize) };
        k.iter().map(|k| (k.InterfaceGuid, k.isState)).collect()
    }

    /// `T`, `soru`nun belgelenen yanıt türü olmalıdır.
    unsafe fn sor<T: Copy>(&self, kart: &GUID, soru: WLAN_INTF_OPCODE) -> Option<T> {
        let (mut boy, mut veri) = (0, std::ptr::null_mut());
        if unsafe { WlanQueryInterface(self.0, kart, soru, None, &mut boy, &mut veri, None) } != 0 {
            return None;
        }
        let veri = Bellek(veri);
        (!veri.0.is_null() && boy as usize >= size_of::<T>()).then(|| unsafe { veri.0.cast::<T>().read_unaligned() })
    }

    fn bagli_ag(&self, kart: &GUID) -> Option<String> {
        let b: WLAN_CONNECTION_ATTRIBUTES = unsafe { self.sor(kart, wlan_intf_opcode_current_connection) }?;
        (b.isState == wlan_interface_state_connected).then(|| metin(&b.strProfileName))
    }

    fn profil(&self, kart: &GUID, ad: &str) -> Option<String> {
        let (mut xml, ad) = (PWSTR::null(), genis(ad));
        if unsafe { WlanGetProfile(self.0, kart, PCWSTR(ad.as_ptr()), None, &mut xml, None, None) } != 0 {
            return None;
        }
        let xml = Bellek(xml.0);
        if xml.0.is_null() {
            return None;
        }
        unsafe { PCWSTR(xml.0).to_string() }.ok()
    }

    /// `hedef`e giden yol kablosuzdan geçiyorsa o ağ. Kabloluysa `None`.
    pub fn yol(&self, hedef: Ipv4Addr) -> Option<Ag> {
        let mut en_iyi = 0;
        if unsafe { GetBestInterface(u32::from_ne_bytes(hedef.octets()), &mut en_iyi) } != 0 {
            return None;
        }
        self.kartlar().iter().find_map(|(k, _)| {
            let (mut luid, mut no) = (Default::default(), 0);
            let tamam = unsafe { ConvertInterfaceGuidToLuid(k, &mut luid).0 == 0 && ConvertInterfaceLuidToIndex(&luid, &mut no).0 == 0 };
            if !tamam || no != en_iyi {
                return None;
            }
            let ad = self.bagli_ag(k)?;
            Some(Ag { xml: self.profil(k, &ad), ad })
        })
    }

    pub fn bagli_mi(&self, ag: &Ag) -> bool {
        self.kartlar().iter().any(|(k, _)| self.bagli_ag(k).as_ref() == Some(&ag.ad))
    }

    /// Kartın ağ taramasını ve güç tasarrufunu erteler; ikisi de anlık yüzlerce ms gecikme yapabilir.
    /// Ayar bu nesne yaşadıkça geçerlidir ve bağlantı kopunca sıfırlanır: düzenli çağrılmalı.
    pub fn hizlandir(&self, acik: bool) {
        for (k, durum) in self.kartlar() {
            if durum == wlan_interface_state_connected && unsafe { self.sor::<i32>(&k, wlan_intf_opcode_media_streaming_mode) }.map(|v| v != 0) != Some(acik) {
                let v = acik as i32;
                unsafe { WlanSetInterface(self.0, &k, wlan_intf_opcode_media_streaming_mode, 4, (&raw const v).cast(), None) };
            }
        }
    }

    /// Kablosuzun yazılım anahtarı (Windows'taki Wi-Fi düğmesi). Değişen olduysa `true`.
    pub fn radyo(&self, kart: &GUID, acik: bool) -> bool {
        let Some(r) = (unsafe { self.sor::<WLAN_RADIO_STATE>(kart, wlan_intf_opcode_radio_state) }) else { return false };
        let istenen = if acik { dot11_radio_state_on } else { dot11_radio_state_off };
        let mut degisti = false;
        for p in &r.PhyRadioState[..(r.dwNumberOfPhys as usize).min(64)] {
            if p.dot11SoftwareRadioState != istenen {
                let yeni = WLAN_PHY_RADIO_STATE { dot11SoftwareRadioState: istenen, ..*p };
                degisti |= unsafe { WlanSetInterface(self.0, kart, wlan_intf_opcode_radio_state, size_of_val(&yeni) as u32, (&raw const yeni).cast(), None) } == 0;
            }
        }
        degisti
    }

    fn radyo_kapali(&self, kart: &GUID) -> bool {
        unsafe { self.sor::<WLAN_RADIO_STATE>(kart, wlan_intf_opcode_radio_state) }
            .is_some_and(|r| r.PhyRadioState[..(r.dwNumberOfPhys as usize).min(64)].iter().any(|p| p.dot11SoftwareRadioState == dot11_radio_state_off && p.dot11HardwareRadioState != dot11_radio_state_off))
    }

    fn gorunur(&self, kart: &GUID, ad: &str) -> bool {
        let mut l = std::ptr::null_mut();
        if unsafe { WlanGetAvailableNetworkList(self.0, kart, 0, None, &mut l) } != 0 || l.is_null() {
            return false;
        }
        let l = Bellek(l);
        let k = unsafe { std::slice::from_raw_parts(&raw const (*l.0).Network as *const WLAN_AVAILABLE_NETWORK, (*l.0).dwNumberOfItems as usize) };
        // Unutulan ağın profil adı boş gelir. Windows profile ağın adını verir, o yüzden ad yeter.
        k.iter().any(|a| metin(&a.strProfileName) == ad || a.dot11Ssid.ucSSID[..(a.dot11Ssid.uSSIDLength as usize).min(32)] == *ad.as_bytes())
    }

    /// Bir adım atar, ne yaptığını döndürür. Kartın hazırlanması sürdüğü için birkaç saniyede bir çağrılmalı.
    /// `zorla` seyrek verilmeli: ağları taratır ve görünmeyen ağı da dener.
    pub fn geri_getir(&self, ag: &Ag, degistir: bool, zorla: bool) -> Option<&'static str> {
        if self.bagli_mi(ag) {
            return None;
        }
        let mut yapilan = None;
        for (k, durum) in self.kartlar() {
            if zorla {
                unsafe { WlanScan(self.0, &k, None, None, None) };
            }
            match adim(self.radyo_kapali(&k), durum, self.bagli_ag(&k).as_deref(), &ag.ad, degistir, zorla, || self.gorunur(&k, &ag.ad)) {
                Adim::Yok => {}
                Adim::RadyoAc => {
                    if self.radyo(&k, true) {
                        yapilan = Some("kapatılan kablosuz açıldı");
                    }
                }
                Adim::Baglan => {
                    let ad = genis(&ag.ad);
                    if let Some(xml) = &ag.xml
                        && self.profil(&k, &ag.ad).as_ref() != Some(xml)
                    {
                        let (xml, mut neden) = (genis(xml), 0);
                        unsafe { WlanSetProfile(self.0, &k, 0, PCWSTR(xml.as_ptr()), PCWSTR::null(), true, None, &mut neden) };
                    }
                    let p = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(ad.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
                    if unsafe { WlanConnect(self.0, &k, &p, None) } == 0 {
                        yapilan = Some("sınıfın kablosuz ağına yeniden bağlanılıyor");
                    }
                }
            }
        }
        yapilan
    }

    /// Yalnızca deneme programı içindir.
    pub fn hizli_mi(&self) -> bool {
        self.kartlar().iter().any(|(k, _)| unsafe { self.sor::<i32>(k, wlan_intf_opcode_media_streaming_mode) } == Some(1))
    }

    /// Yalnızca deneme programı içindir.
    pub fn hepsinin_radyosu(&self, acik: bool) -> bool {
        self.kartlar().iter().fold(false, |d, (k, _)| self.radyo(k, acik) || d)
    }
}

/// Süreç kapanana dek kablosuz gecikmesini düşük tutar (öğretmen konsolu).
pub fn hizli_tut() {
    std::thread::spawn(|| {
        let mut k = None;
        loop {
            if k.as_ref().is_none_or(|k: &Kablosuz| !k.saglam()) {
                k = Kablosuz::ac();
            }
            if let Some(k) = &k {
                k.hizlandir(true);
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dogru_adim() {
        let (acik, kapali) = (wlan_interface_state_connected, wlan_interface_state_disconnected);
        let a = |radyo, durum, bagli, degistir, gorunur| adim(radyo, durum, bagli, "okul", degistir, false, || gorunur);
        assert_eq!(a(true, kapali, None, false, false), Adim::RadyoAc);
        assert_eq!(a(false, kapali, None, false, true), Adim::Baglan);
        assert_eq!(a(false, kapali, None, true, false), Adim::Yok, "evdeki ağa bağlanmayı bozma");
        assert_eq!(adim(false, kapali, None, "okul", false, true, || false), Adim::Baglan, "gizli ağ");
        assert_eq!(a(false, wlan_interface_state_discovering, None, true, true), Adim::Yok, "bağlanırken araya girme");
        assert_eq!(a(false, acik, Some("okul"), true, true), Adim::Yok);
        assert_eq!(a(false, acik, Some("telefon"), true, true), Adim::Baglan);
        assert_eq!(a(false, acik, Some("telefon"), false, true), Adim::Yok, "öğretmene bağlıyken ağ değiştirme");
        assert_eq!(a(false, acik, Some("telefon"), true, false), Adim::Yok, "evde: sınıfın ağı ortada yok");
    }

    /// Kablosuz kartı olmayan bilgisayarda da geçmeli; bağlantıyı değiştirmez.
    #[test]
    fn okuma() {
        let Some(k) = Kablosuz::ac() else { return };
        assert_eq!(k.yol(Ipv4Addr::LOCALHOST), None);
        if let Some(ag) = k.yol(Ipv4Addr::new(192, 0, 2, 1)) {
            assert!(k.bagli_mi(&ag));
            assert_eq!(k.geri_getir(&ag, true, false), None, "bağlıyken bir şey yapmamalı");
            assert!(!ag.xml.unwrap_or_default().contains("<protected>false"), "parola açık okunmamalı");
        }
        k.hizlandir(true);
    }
}
