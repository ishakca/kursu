//! Uzaktan fare ve klavye.

use super::masaustu::{GUVENLI, Masaustu};
use anyhow::Result;
use proto::{FareTusu, Girdi};
use std::collections::HashSet;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Penceresi olmayan tek bir iş parçacığında kullanılmalıdır.
#[derive(Default)]
pub struct Enjektor {
    masaustu: Option<String>,
    basili_tus: HashSet<u16>,
    basili_fare: HashSet<u8>,
}

impl Enjektor {
    /// Kullanıcının gördüğü masaüstüne bağlanır: UAC veya kilit ekranı açılınca girdi oraya gitmeli.
    fn bagla(&mut self) -> Result<&str> {
        let m = Masaustu::girdi()?;
        let ad = m.ad()?;
        if self.masaustu.as_ref() != Some(&ad) {
            m.baglan()?;
        }
        Ok(self.masaustu.insert(ad))
    }

    /// Öğrencinin faresini ve klavyesini kapatır; bu iş parçacığının girdisi çalışmayı sürdürür.
    /// Windows, Ctrl+Alt+Del ekranında ve bu iş parçacığı herhangi bir nedenle bitince girişi kendisi
    /// açar. İlki yüzünden düzenli aralıkla yeniden çağrılmalıdır; zaten kapalıysa bir şey yapmaz.
    pub fn engelle(&mut self) -> Result<()> {
        // Güvenli ekranda açık kalır: öğrenci oradan kendisi dönebilmeli, öğretmen yanıt vermeyebilir.
        if self.bagla()? == GUVENLI {
            // Ctrl+Alt+Del'de Windows zaten açar; UAC için böyle bir güvence yok.
            let _ = unsafe { BlockInput(false) };
            return Ok(());
        }
        if unsafe { BlockInput(true) }.is_err() {
            return Ok(());
        }
        // Kapatıldığı anda basılı olan tuşların bırakılması artık görülmez; takılı kalırlardı.
        for vk in (1..=254u16).filter(|v| !(0x10..=0x12).contains(v)) {
            if unsafe { GetAsyncKeyState(vk as i32) } >= 0 {
                continue;
            }
            let r = match vk {
                1 => fare(MOUSEEVENTF_LEFTUP, 0, 0, 0),
                2 => fare(MOUSEEVENTF_RIGHTUP, 0, 0, 0),
                4 => fare(MOUSEEVENTF_MIDDLEUP, 0, 0, 0),
                5 | 6 => fare(MOUSEEVENTF_XUP, 0, 0, vk as i32 - 4),
                _ => {
                    // Ok, düzenleme, Windows, sağ Ctrl ve sağ Alt tuşları genişletilmiştir.
                    let ek = if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x6F | 0xA3 | 0xA5) { KEYEVENTF_EXTENDEDKEY } else { Default::default() };
                    gonder(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: KEYEVENTF_KEYUP | ek, ..Default::default() } } })
                }
            };
            r?;
        }
        Ok(())
    }

    /// Öğretmenin basılı bıraktığı tuşları da bırakır.
    pub fn engeli_kaldir(&mut self) {
        self.hepsini_birak();
        // Zaten açıksa hata verir.
        let _ = unsafe { BlockInput(false) };
    }

    pub fn uygula(&mut self, g: Girdi) -> Result<()> {
        self.bagla()?;
        match g {
            Girdi::FareTasi { x, y } => fare(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, x as i32, y as i32, 0),
            Girdi::FareTusu { tus, basili } => {
                if basili { self.basili_fare.insert(tus as u8) } else { self.basili_fare.remove(&(tus as u8)) };
                let bayrak = match (tus, basili) {
                    (FareTusu::Sol, true) => MOUSEEVENTF_LEFTDOWN,
                    (FareTusu::Sol, false) => MOUSEEVENTF_LEFTUP,
                    (FareTusu::Orta, true) => MOUSEEVENTF_MIDDLEDOWN,
                    (FareTusu::Orta, false) => MOUSEEVENTF_MIDDLEUP,
                    (FareTusu::Sag, true) => MOUSEEVENTF_RIGHTDOWN,
                    (FareTusu::Sag, false) => MOUSEEVENTF_RIGHTUP,
                };
                fare(bayrak, 0, 0, 0)
            }
            Girdi::Teker { dikey, yatay } => {
                if dikey != 0 {
                    fare(MOUSEEVENTF_WHEEL, 0, 0, dikey as i32 * 120)?;
                }
                if yatay != 0 {
                    fare(MOUSEEVENTF_HWHEEL, 0, 0, yatay as i32 * 120)?;
                }
                Ok(())
            }
            Girdi::Tus { kod, basili } => {
                if basili { self.basili_tus.insert(kod) } else { self.basili_tus.remove(&kod) };
                let mut bayrak = KEYEVENTF_SCANCODE;
                if kod >> 8 == 0xE0 {
                    bayrak |= KEYEVENTF_EXTENDEDKEY;
                }
                if !basili {
                    bayrak |= KEYEVENTF_KEYUP;
                }
                gonder(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: kod & 0xFF, dwFlags: bayrak, ..Default::default() } } })
            }
        }
    }

    /// Bağlantı koparken basılı kalan tuşlar öğrencinin klavyesini bozmasın.
    fn hepsini_birak(&mut self) {
        for kod in std::mem::take(&mut self.basili_tus) {
            let _ = self.uygula(Girdi::Tus { kod, basili: false });
        }
        for t in std::mem::take(&mut self.basili_fare) {
            let tus = [FareTusu::Sol, FareTusu::Orta, FareTusu::Sag][t as usize];
            let _ = self.uygula(Girdi::FareTusu { tus, basili: false });
        }
    }
}

fn fare(bayrak: MOUSE_EVENT_FLAGS, x: i32, y: i32, veri: i32) -> Result<()> {
    gonder(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: veri as u32, dwFlags: bayrak, ..Default::default() } } })
}

fn gonder(g: INPUT) -> Result<()> {
    if unsafe { SendInput(&[g], size_of::<INPUT>() as i32) } != 1 {
        return Err(windows::core::Error::from_thread().into());
    }
    Ok(())
}
