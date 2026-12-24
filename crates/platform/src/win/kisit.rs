//! Ders kısıtlamalarının Windows karşılığı: ağ süzgeci, program kapatma, USB kilidi.
//! Üçü de SYSTEM (en az yönetici) yetkisi ister. Ağ süzgeci ve USB kilidi sürece bağlıdır:
//! servis çökse bile Windows ikisini de kendiliğinden kaldırır.

use super::genis;
use super::oturum::{Surec, ham, sahip, sistem_klasoru};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::core::{GUID, PCWSTR, PWSTR};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgKipi {
    /// Yalnızca yerel ağ.
    Kapali,
    /// Yerel ağ, ad çözümleme ve site kurallarına uyan tarayıcılar.
    Tarayici,
}

/// Yaşadığı sürece internete çıkışı kısıtlar.
pub struct AgKisiti(HANDLE);

impl Drop for AgKisiti {
    fn drop(&mut self) {
        // Oturum "dynamic": kapanınca bütün süzgeçleri silinir.
        unsafe { FwpmEngineClose0(self.0) };
    }
}

fn kod(k: u32) -> Result<()> {
    ensure!(k == 0, "ağ süzgeci kurulamadı (0x{k:08X})");
    Ok(())
}

struct ProgramKimligi(*mut FWP_BYTE_BLOB);

impl ProgramKimligi {
    fn yeni(yol: &Path) -> Result<Self> {
        let mut b = std::ptr::null_mut();
        kod(unsafe { FwpmGetAppIdFromFileName0(PCWSTR(genis(&yol.to_string_lossy()).as_ptr()), &mut b) }).with_context(|| yol.display().to_string())?;
        Ok(Self(b))
    }

    fn kosul(&self) -> FWPM_FILTER_CONDITION0 {
        kosul(FWPM_CONDITION_ALE_APP_ID, FWP_BYTE_BLOB_TYPE, FWP_CONDITION_VALUE0_0 { byteBlob: self.0 })
    }
}

impl Drop for ProgramKimligi {
    fn drop(&mut self) {
        unsafe { FwpmFreeMemory0((&raw mut self.0).cast::<*mut c_void>()) };
    }
}

fn kosul(alan: GUID, tur: FWP_DATA_TYPE, deger: FWP_CONDITION_VALUE0_0) -> FWPM_FILTER_CONDITION0 {
    FWPM_FILTER_CONDITION0 { fieldKey: alan, matchType: FWP_MATCH_EQUAL, conditionValue: FWP_CONDITION_VALUE0 { r#type: tur, Anonymous: deger } }
}

/// Yerel ağ, bağlantı-yerel, çoklu yayın ve bu bilgisayarın kendisi.
const YEREL4: [([u8; 4], u32); 7] = [([10, 0, 0, 0], 8), ([172, 16, 0, 0], 12), ([192, 168, 0, 0], 16), ([169, 254, 0, 0], 16), ([127, 0, 0, 0], 8), ([224, 0, 0, 0], 4), ([255; 4], 32)];
const YEREL6: [(u128, u8); 4] = [(1, 128), (0xfe80 << 112, 10), (0xfc00 << 112, 7), (0xff00 << 112, 8)];

/// Site kurallarını uygulayan tarayıcılar; yalnızca öğrencinin değiştiremeyeceği yerdekiler.
// shortcut: kullanıcı klasörüne kurulmuş Chrome ve başka tarayıcılar liste kiplerinde internete
// çıkamaz. Okul Firefox istiyorsa onun politika dosyası (policies.json) da yazılmalı.
fn tarayicilar() -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|k| [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe"].map(|t| Path::new(&k).join(t)))
        .filter(|y| y.exists())
        .collect()
}

impl AgKisiti {
    pub fn kur(kip: AgKipi) -> Result<Self> {
        let mut ad = genis("Sinif Yonetim");
        let tanim = FWPM_DISPLAY_DATA0 { name: PWSTR(ad.as_mut_ptr()), ..Default::default() };
        let oturum = FWPM_SESSION0 { displayData: tanim, flags: FWPM_SESSION_FLAG_DYNAMIC, txnWaitTimeoutInMSec: 5000, ..Default::default() };
        let mut h = HANDLE::default();
        const VARSAYILAN: u32 = u32::MAX; // RPC_C_AUTHN_DEFAULT
        kod(unsafe { FwpmEngineOpen0(PCWSTR::null(), VARSAYILAN, None, Some(&oturum), &mut h) })?;
        let motor = Self(h);

        let alt = GUID::new()?;
        // Yarım kurulmuş süzgeç öğretmen bağlantısını kesmesin diye hepsi birden devreye girer.
        kod(unsafe { FwpmTransactionBegin0(h, 0) })?;
        kod(unsafe { FwpmSubLayerAdd0(h, &FWPM_SUBLAYER0 { subLayerKey: alt, displayData: tanim, weight: u16::MAX, ..Default::default() }, None) })?;

        let mut programlar = vec![ProgramKimligi::yeni(&std::env::current_exe()?)?];
        if kip == AgKipi::Tarayici {
            for t in tarayicilar() {
                programlar.push(ProgramKimligi::yeni(&t)?);
            }
        }
        let programlar_k: Vec<_> = programlar.iter().map(ProgramKimligi::kosul).collect();
        let svchost = ProgramKimligi::yeni(&sistem_klasoru().join("svchost.exe"))?;
        let windows_kapisi = |kapi| [svchost.kosul(), kosul(FWPM_CONDITION_IP_REMOTE_PORT, FWP_UINT16, FWP_CONDITION_VALUE0_0 { uint16: kapi })];
        // DHCP sunucusu genel bir adresteyse kira yenilenemez, öğretmen bağlantısı da kopardı.
        let (dns, dhcp) = (windows_kapisi(53), windows_kapisi(67));

        let mut a4 = YEREL4.map(|(a, n)| FWP_V4_ADDR_AND_MASK { addr: u32::from_be_bytes(a), mask: u32::MAX << (32 - n) });
        let mut a6 = YEREL6.map(|(a, n)| FWP_V6_ADDR_AND_MASK { addr: a.to_be_bytes(), prefixLength: n });
        let yerel4: Vec<_> = a4.iter_mut().map(|a| kosul(FWPM_CONDITION_IP_REMOTE_ADDRESS, FWP_V4_ADDR_MASK, FWP_CONDITION_VALUE0_0 { v4AddrMask: a })).collect();
        let yerel6: Vec<_> = a6.iter_mut().map(|a| kosul(FWPM_CONDITION_IP_REMOTE_ADDRESS, FWP_V6_ADDR_MASK, FWP_CONDITION_VALUE0_0 { v6AddrMask: a })).collect();

        // Aynı alandaki koşullardan birinin, farklı alanlardakilerin hepsinin tutması gerekir.
        let ekle = |katman: GUID, izin: bool, kosullar: &[FWPM_FILTER_CONDITION0]| {
            let f = FWPM_FILTER0 {
                displayData: tanim,
                layerKey: katman,
                subLayerKey: alt,
                // Engel, başka bir güvenlik duvarının izin kuralıyla aşılamaz.
                flags: if izin { FWPM_FILTER_FLAGS(0) } else { FWPM_FILTER_FLAG_CLEAR_ACTION_RIGHT },
                weight: FWP_VALUE0 { r#type: FWP_UINT8, Anonymous: FWP_VALUE0_0 { uint8: izin as u8 } },
                numFilterConditions: kosullar.len() as u32,
                filterCondition: if kosullar.is_empty() { std::ptr::null_mut() } else { kosullar.as_ptr().cast_mut() },
                action: FWPM_ACTION0 { r#type: if izin { FWP_ACTION_PERMIT } else { FWP_ACTION_BLOCK }, ..Default::default() },
                ..Default::default()
            };
            kod(unsafe { FwpmFilterAdd0(h, &f, None, None) })
        };
        for (katman, yerel) in [(FWPM_LAYER_ALE_AUTH_CONNECT_V4, &yerel4), (FWPM_LAYER_ALE_AUTH_CONNECT_V6, &yerel6)] {
            ekle(katman, true, yerel)?;
            ekle(katman, true, &programlar_k)?;
            ekle(katman, true, &dhcp)?;
            if kip == AgKipi::Tarayici {
                ekle(katman, true, &dns)?;
            }
            ekle(katman, false, &[])?;
        }
        kod(unsafe { FwpmTransactionCommit0(h) })?;
        Ok(motor)
    }
}

fn dosya_adi(s: HANDLE) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    unsafe { QueryFullProcessImageNameW(s, PROCESS_NAME_FORMAT(0), PWSTR(b.as_mut_ptr()), &mut n) }.ok()?;
    String::from_utf16_lossy(&b[..n as usize]).rsplit('\\').next().map(Into::into)
}

/// Kullanıcı oturumlarında çalışan, adı uyan süreçler.
fn surecler(uyar: impl Fn(&str) -> bool) -> Result<Vec<Surec>> {
    let mut sonuc = Vec::new();
    unsafe {
        let g = sahip(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut var = Process32FirstW(ham(&g), &mut e).is_ok();
        while var {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let mut oturum = 0;
            if uyar(&String::from_utf16_lossy(&e.szExeFile[..n]))
                && ProcessIdToSessionId(e.th32ProcessID, &mut oturum).is_ok()
                && oturum != 0
                && let Ok(s) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, e.th32ProcessID)
            {
                let tutamac = sahip(s);
                // Numara bu arada başka bir sürece geçmiş olabilir.
                if dosya_adi(s).is_some_and(|a| uyar(&a)) {
                    sonuc.push(Surec { tutamac, no: e.th32ProcessID });
                }
            }
            var = Process32NextW(ham(&g), &mut e).is_ok();
        }
    }
    Ok(sonuc)
}

/// Listedeki programları kapatır (`proto::kisit::uygulama_engelli`).
pub fn programlari_kapat(liste: &[String]) -> Result<()> {
    for s in surecler(|ad| proto::kisit::uygulama_engelli(ad, liste))? {
        s.bitir(Duration::ZERO);
    }
    Ok(())
}

pub(super) fn tarayici_mi(ad: &str) -> bool {
    ["chrome.exe", "msedge.exe"].iter().any(|t| ad.eq_ignore_ascii_case(t))
}

/// Şu anda açık olan Chrome ve Edge süreçleri.
pub fn acik_tarayicilar() -> Result<Vec<Surec>> {
    surecler(tarayici_mi)
}

/// Takılı USB bellek ve diskleri, yaşadığı sürece kimsenin açamayacağı şekilde kilitli tutar.
// shortcut: yalnızca sürücü harfi alan birimler; kabloyla bağlanan telefonlar (MTP) kapsam
// dışıdır. Öğrenciler telefonla dosya taşırsa aygıt kurulum politikası gerekir.
#[derive(Default)]
pub struct UsbKilidi(HashMap<char, OwnedHandle>);

fn birim_ac(harf: char, erisim: u32) -> windows::core::Result<OwnedHandle> {
    let yol = genis(&format!(r"\\.\{harf}:"));
    unsafe { CreateFileW(PCWSTR(yol.as_ptr()), erisim, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.map(sahip)
}

fn denetim_istegi(b: &OwnedHandle, kod: u32) -> windows::core::Result<()> {
    let mut n = 0;
    unsafe { DeviceIoControl(ham(b), kod, None, 0, None, 0, Some(&mut n), None) }
}

fn usb_mi(b: &OwnedHandle) -> bool {
    let soru = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    // Yanıtın sonunda değişken uzunlukta metinler bulunur; hizalama için u64.
    let mut yanit = [0u64; 128];
    let mut n = 0;
    let r = unsafe {
        DeviceIoControl(
            ham(b),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const soru).cast()),
            size_of_val(&soru) as u32,
            Some(yanit.as_mut_ptr().cast()),
            size_of_val(&yanit) as u32,
            Some(&mut n),
            None,
        )
    };
    r.is_ok() && n as usize >= size_of::<STORAGE_DEVICE_DESCRIPTOR>() && unsafe { (*yanit.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()).BusType } == BusTypeUsb
}

impl UsbKilidi {
    /// Yeni takılanları kilitler, çıkarılanları bırakır. Kilitlenemeyen varsa hata döner.
    pub fn tur(&mut self) -> Result<()> {
        // Bellek ya da okuyucudaki kart çıkarıldıysa tutamaç işe yaramaz; aynı harfe başkası takılabilir.
        // Bazı harici diskler bu soruyu hiç desteklemez; onların kilidi bırakılmaz.
        let takili = |b: &OwnedHandle| denetim_istegi(b, IOCTL_STORAGE_CHECK_VERIFY).map_or_else(|e| e.code() == ERROR_INVALID_FUNCTION.to_hresult(), |()| true);
        self.0.retain(|_, b| usb_mi(b) && takili(b));
        let sistem = std::env::var("SystemDrive").ok().and_then(|s| s.chars().next()).unwrap_or('C').to_ascii_uppercase();
        let harfler = unsafe { GetLogicalDrives() };
        let mut sonuc = Ok(());
        for harf in ('A'..='Z').enumerate().filter(|(i, h)| harfler >> i & 1 == 1 && *h != sistem).map(|(_, h)| h) {
            if self.0.contains_key(&harf) || !birim_ac(harf, 0).is_ok_and(|b| usb_mi(&b)) {
                continue;
            }
            match kilitle(harf) {
                Ok(b) => drop(self.0.insert(harf, b)),
                // Boş kart okuyucu ya da o anda çıkarılan bellek.
                Err(e) if [ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE, ERROR_FILE_NOT_FOUND, ERROR_DEVICE_NOT_CONNECTED].iter().any(|k| e.code() == k.to_hresult()) => {}
                Err(e) => sonuc = Err(e).with_context(|| format!("USB bellek engellenemedi ({harf}:)")),
            }
        }
        sonuc
    }
}

fn kilitle(harf: char) -> windows::core::Result<OwnedHandle> {
    // Yazma korumalı bellek yazma yetkisiyle açılmaz.
    let b = birim_ac(harf, GENERIC_READ.0 | GENERIC_WRITE.0).or_else(|_| birim_ac(harf, GENERIC_READ.0))?;
    let istek = |k| denetim_istegi(&b, k);
    // Açık dosya varsa kilitlenmez; önce bellektekiler diske yazılır, sonra birim zorla ayrılır.
    let _ = unsafe { FlushFileBuffers(ham(&b)) };
    if istek(FSCTL_LOCK_VOLUME).is_err() {
        istek(FSCTL_DISMOUNT_VOLUME)?;
        istek(FSCTL_LOCK_VOLUME)?;
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Yetkisiz de çalışır: hiçbir şeyi kilitlemez veya kapatmaz.
    #[test]
    fn surec_ve_birim_okunur() {
        let ben = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        if super::super::oturum::benim() != 0 {
            assert!(surecler(|a| a == ben).unwrap().iter().any(|s| s.no == std::process::id()));
        }
        assert!(surecler(|a| a == "boyle-bir-program-yok.exe").unwrap().is_empty());
        let sistem = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
        assert!(!usb_mi(&birim_ac(sistem, 0).unwrap()), "sistem diski USB sayıldı");
        assert!(tarayicilar().iter().all(|t| t.is_absolute()));
    }
}
