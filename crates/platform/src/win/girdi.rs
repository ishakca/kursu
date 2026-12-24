//! Uzaktan fare ve klavye.

use super::masaustu::{GUVENLI, Masaustu};
use super::perde::KANCA_MS;
use anyhow::{Context, Result};
use proto::{FareTusu, Girdi};
use std::cell::Cell;
use std::collections::HashSet;
use std::sync::{LazyLock, mpsc};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Gönderdiğimiz girdinin işareti; `Engel` bunu taşımayanı yutar. Öğrencinin bir programı
/// taklit edemesin diye her çalışmada rastgeledir. Windows kancaya yalnızca alt 32 biti iletir.
static IMZA: LazyLock<usize> = LazyLock::new(|| std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0) as u32 as usize | 1);

struct Kanca(HHOOK);

impl Drop for Kanca {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

fn kancalar() -> Result<[Kanca; 2]> {
    let ac = |tur, yordam| -> Result<Kanca> { Ok(Kanca(unsafe { SetWindowsHookExW(tur, Some(yordam), Some(GetModuleHandleW(None)?.into()), 0) }?)) };
    Ok([ac(WH_MOUSE_LL, fare_geldi)?, ac(WH_KEYBOARD_LL, tus_geldi)?])
}

// Öğretmenin imleci bıraktığı yer; o hiç oynatmadıysa engel kurulduğundaki yer.
thread_local!(static YER: Cell<Option<POINT>> = const { Cell::new(None) });

extern "system" fn fare_geldi(kod: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if kod == HC_ACTION as i32 {
        let f = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        if f.dwExtraInfo != *IMZA {
            yerinde_tut();
            return LRESULT(1);
        }
        // İmleç henüz oraya varmadı; o arada öğrencinin olayı gelirse eski yer hatırlanmamalı.
        if wp.0 as u32 == WM_MOUSEMOVE {
            YER.set(Some(f.pt));
        }
    }
    unsafe { CallNextHookEx(None, kod, wp, lp) }
}

extern "system" fn tus_geldi(kod: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if kod == HC_ACTION as i32 && unsafe { (*(lp.0 as *const KBDLLHOOKSTRUCT)).dwExtraInfo } != *IMZA {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, kod, wp, lp) }
}

/// Kancalar yenilenirken gelen tek tük hareket yutulamaz; imleç bir sonraki olayda geri konur.
fn yerinde_tut() {
    let mut p = POINT::default();
    if unsafe { GetCursorPos(&mut p) }.is_err() {
        return;
    }
    match YER.get() {
        None => YER.set(Some(p)),
        Some(y) if y != p => drop(unsafe { SetCursorPos(y.x, y.y) }),
        _ => {}
    }
}

/// Öğretmenden gelmeyen fare ve klavye olaylarını imlece ulaşmadan yutar. Kancalar yalnızca
/// kuruldukları masaüstünde çalışır ve ileti döngüsü ister; bu yüzden kendi iş parçacığı vardır.
struct Engel {
    no: u32,
    is: Option<JoinHandle<()>>,
}

impl Engel {
    fn kur(masaustu: &str) -> Result<Self> {
        let (ad, (tx, rx)) = (masaustu.to_string(), mpsc::channel());
        let is = std::thread::Builder::new().name("girdi-engeli".into()).spawn(move || {
            let mut k = match Masaustu::ac(&ad).and_then(Masaustu::baglan).and_then(|_| kancalar()) {
                Ok(k) => k,
                Err(e) => return drop(tx.send(Err(e))),
            };
            unsafe {
                // Windows yanıtı geciken kancayı atlar, o olay imlece ulaşır.
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                SetTimer(None, 0, KANCA_MS, None);
                let _ = tx.send(Ok(GetCurrentThreadId()));
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                    // Windows geciken kancayı haber vermeden kaldırabilir. Yenisi eskisinden önce kurulur.
                    if m.message == WM_TIMER
                        && let Ok(y) = kancalar()
                    {
                        k = y;
                        // Fare durduysa düzeltecek bir olay gelmez.
                        if YER.get().is_some() {
                            yerinde_tut();
                        }
                    }
                }
            }
            drop(k);
        })?;
        Ok(Self { no: rx.recv().context("girdi engeli başlamadı")??, is: Some(is) })
    }
}

impl Drop for Engel {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.no, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(is) = self.is.take() {
            let _ = is.join();
        }
    }
}

/// Penceresi olmayan tek bir iş parçacığında kullanılmalıdır.
#[derive(Default)]
pub struct Enjektor {
    masaustu: Option<String>,
    basili_tus: HashSet<u16>,
    basili_fare: HashSet<u8>,
    /// Kurulduğu masaüstü ve engel.
    engel: Option<(String, Engel)>,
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
    /// Asıl iş `Engel`dedir: `BlockInput` tek başınayken öğrencinin faresi imleci kaydırabiliyordu.
    /// Windows, Ctrl+Alt+Del ekranında ve bu iş parçacığı herhangi bir nedenle bitince girişi kendisi
    /// açar. İlki yüzünden düzenli aralıkla yeniden çağrılmalıdır; zaten kapalıysa bir şey yapmaz.
    pub fn engelle(&mut self) -> Result<()> {
        // Güvenli ekranda açık kalır: öğrenci oradan kendisi dönebilmeli, öğretmen yanıt vermeyebilir.
        let ad = self.bagla()?.to_string();
        if ad == GUVENLI {
            self.engel = None;
            // Ctrl+Alt+Del'de Windows zaten açar; UAC için böyle bir güvence yok.
            let _ = unsafe { BlockInput(false) };
            return Ok(());
        }
        let mut sonuc = Ok(());
        if self.engel.as_ref().is_none_or(|(a, _)| *a != ad) {
            self.engel = None;
            match Engel::kur(&ad) {
                Ok(e) => self.engel = Some((ad, e)),
                Err(e) => sonuc = Err(e),
            }
        }
        if unsafe { BlockInput(true) }.is_err() {
            return sonuc;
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
                    gonder(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: KEYEVENTF_KEYUP | ek, dwExtraInfo: *IMZA, ..Default::default() } } })
                }
            };
            r?;
        }
        sonuc
    }

    /// Öğretmenin basılı bıraktığı tuşları da bırakır.
    pub fn engeli_kaldir(&mut self) {
        self.hepsini_birak();
        self.engel = None;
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
                gonder(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: kod & 0xFF, dwFlags: bayrak, dwExtraInfo: *IMZA, ..Default::default() } } })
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
    gonder(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: veri as u32, dwFlags: bayrak, dwExtraInfo: *IMZA, ..Default::default() } } })
}

fn gonder(g: INPUT) -> Result<()> {
    if unsafe { SendInput(&[g], size_of::<INPUT>() as i32) } != 1 {
        return Err(windows::core::Error::from_thread().into());
    }
    Ok(())
}

/// İmleci birkaç piksel oynatır; o arada gerçek fare de bir an çalışmaz.
#[test]
#[ignore = "fareyi oynatır"]
fn isaretsiz_girdi_yutulur() {
    // Kanca gerçek piksel verir; test de öyle ölçmeli.
    super::surec_hazirla();
    std::thread::spawn(|| {
        let konum = || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            let mut p = Default::default();
            unsafe { GetCursorPos(&mut p) }.unwrap();
            (p.x, p.y)
        };
        let shift = || unsafe { GetAsyncKeyState(0xA0) } < 0;
        // Başka bir programın ya da öğrencinin girdisi gibi: işareti yok.
        let ham = |tur, i| assert_eq!(unsafe { SendInput(&[INPUT { r#type: tur, Anonymous: i }], size_of::<INPUT>() as i32) }, 1);
        let ham_fare = |dx| ham(INPUT_MOUSE, INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } });
        let ham_shift = |bayrak| ham(INPUT_KEYBOARD, INPUT_0 { ki: KEYBDINPUT { wScan: 0x2A, dwFlags: KEYEVENTF_SCANCODE | bayrak, ..Default::default() } });

        let masaustu = Masaustu::girdi().unwrap().ad().unwrap();
        let e = Engel::kur(&masaustu).unwrap();
        let bas = konum();
        // Kancaların birkaç kez yenilendiği süre boyunca durmadan; hızlı bir farenin yaptığı gibi.
        let (t, mut kayma, mut sayi) = (std::time::Instant::now(), 0, 0);
        while t.elapsed() < std::time::Duration::from_millis(1500) {
            ham_fare(25);
            sayi += 1;
            let mut p = Default::default();
            unsafe { GetCursorPos(&mut p) }.unwrap();
            kayma += ((p.x, p.y) != bas) as u32;
        }
        println!("{sayi} hareket, imlecin yerinde olmadığı an: {kayma}");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(konum(), bas, "işaretsiz hareket imleci kaydırdı");
        ham_shift(Default::default());
        let basildi = shift();
        ham_shift(KEYEVENTF_KEYUP);
        assert!(!basildi, "işaretsiz tuş geçti");

        // İkisi aynı anda: imleç hep öğretmenin son koyduğu yerde kalmalı.
        let dur = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ogrenci = std::thread::spawn({
            let dur = dur.clone();
            move || {
                while !dur.load(std::sync::atomic::Ordering::Relaxed) {
                    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 25, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } };
                    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
                }
            }
        });
        let (en, boy) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let olcek = |n: i32, uz: i32| ((n as f64 + 0.5) / uz as f64 * 65536.0) as i32;
        let mut sapma = 0;
        for i in 0..60 {
            let (x, y) = (en / 2 + i * 3, boy / 2 - i * 2);
            fare(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, olcek(x, en), olcek(y, boy), 0).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
            let mut p = Default::default();
            unsafe { GetCursorPos(&mut p) }.unwrap();
            sapma = sapma.max((p.x - x).abs()).max((p.y - y).abs());
        }
        dur.store(true, std::sync::atomic::Ordering::Relaxed);
        ogrenci.join().unwrap();
        println!("birlikte oynatınca en büyük sapma: {sapma} piksel");
        assert!(sapma <= 1);

        let bas = konum();
        let yon = if bas.0 > 100 { -20 } else { 20 };
        fare(MOUSEEVENTF_MOVE, yon, 0, 0).unwrap();
        assert_ne!(konum(), bas, "öğretmenin hareketi yutuldu");
        drop(e);
        let once = konum();
        ham_fare(-yon);
        assert_ne!(konum(), once, "engel kalkınca fare çalışmalı");
        unsafe { SetCursorPos(bas.0, bas.1) }.unwrap();
    })
    .join()
    .unwrap();
}
