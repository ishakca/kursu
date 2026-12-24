//! Öğrenciye gösterilen pencereler: kilit/tam ekran yayın perdesi ve yayın penceresi.
//! Öğretmen istemedikçe hiçbiri açılmaz. Her biri kendi iş parçacığında ve kendi masaüstünde yaşar.

use super::ekran::baslik;
use super::genis;
use super::girdi::Enjektor;
use super::masaustu::{GUVENLI, Masaustu, VARSAYILAN};
use crate::{Icerik, PerdeKipi};
use anyhow::{Context, Result, anyhow};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const YENILE: u32 = WM_APP;
const KAPAN: u32 = WM_APP + 1;
/// Kilit masaüstünden çıkılıp çıkılmadığına bakma aralığı.
const NOBET: Duration = Duration::from_millis(50);
/// Kancaları yenileme aralığı.
pub(super) const KANCA_MS: u32 = 250;
/// Bir kaçışın ağırlığı (nöbet turu, 2 sn). Bu süre dolmadan ikincisi olursa saldırı sayılır.
const KACIS: u32 = 40;

#[derive(Clone, Copy, PartialEq)]
enum Tur {
    TamEkran,
    Pencere,
}

/// Kilit masaüstünde yeni bir tuşa basılınca, o anda basılı tüm tuşlarla (tarama kodunun alt baytı)
/// çağrılır. Klavye kancasının içinde çalışır: hemen dönmelidir.
pub type TusGozcu = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

struct Durum {
    tur: Tur,
    icerik: Mutex<Icerik>,
    /// Yalnızca `TamEkran` türünde: nöbette geri dönülecek masaüstü.
    kilit: Option<Masaustu>,
    tus: Option<TusGozcu>,
}
// Masaüstü tutamacı süreç genelinde geçerlidir.
unsafe impl Send for Durum {}
unsafe impl Sync for Durum {}

pub struct Perde {
    pencere: isize,
    durum: Arc<Durum>,
    is: Option<JoinHandle<()>>,
    /// Göndericisi düşünce nöbet biter.
    nobet: Option<(mpsc::Sender<()>, JoinHandle<()>)>,
}

impl Perde {
    /// `tus` yalnızca tam ekranda, yani öğrencinin kendi masaüstünün dışında dinler.
    pub fn ac(kip: PerdeKipi, icerik: Icerik, tus: TusGozcu) -> Result<Self> {
        let tam = kip == PerdeKipi::TamEkran;
        Self::baslat(if tam { Tur::TamEkran } else { Tur::Pencere }, icerik, tam.then_some(tus))
    }

    fn baslat(tur: Tur, icerik: Icerik, tus: Option<TusGozcu>) -> Result<Self> {
        let kilit = (tur == Tur::TamEkran).then(Masaustu::kilit_olustur).transpose()?;
        let durum = Arc::new(Durum { tur, icerik: Mutex::new(icerik), kilit, tus });
        let (tx, rx) = mpsc::channel();
        let d = durum.clone();
        let is = std::thread::Builder::new().name("perde".into()).spawn(move || {
            match pencere_ac(&d) {
                Ok(p) => {
                    let _ = tx.send(Ok(p.0 as isize));
                    ileti_dongusu();
                    KANCA.take();
                    if d.kilit.is_some() {
                        let _ = Masaustu::ac(VARSAYILAN).and_then(|m| m.goster());
                    }
                }
                Err(e) => drop(tx.send(Err(e))),
            }
        })?;
        let pencere = rx.recv().map_err(|_| anyhow!("perde iş parçacığı durdu"))??;
        let mut p = Self { pencere, durum, is: Some(is), nobet: None };
        if p.durum.kilit.is_some() {
            let (tx, rx) = mpsc::channel();
            let d = p.durum.clone();
            p.nobet = Some((tx, std::thread::Builder::new().name("nobet".into()).spawn(move || nobet(&d, &rx))?));
        }
        Ok(p)
    }

    fn ilet(&self, ileti: u32) {
        let _ = unsafe { PostMessageW(Some(HWND(self.pencere as _)), ileti, WPARAM(0), LPARAM(0)) };
    }

    pub fn goster(&self, icerik: Icerik) {
        *self.durum.icerik.lock().unwrap() = icerik;
        self.ilet(YENILE);
    }
}

impl Drop for Perde {
    fn drop(&mut self) {
        // Önce nöbet: perde kapanırken ekranı kilit masaüstüne geri götürmesin.
        if let Some((dur, is)) = self.nobet.take() {
            drop(dur);
            let _ = is.join();
        }
        self.ilet(KAPAN);
        if let Some(is) = self.is.take() {
            let _ = is.join();
        }
    }
}

fn kacis_say(sayac: u32, disarida: bool) -> u32 {
    if disarida { (sayac + KACIS).min(KACIS * 5) } else { sayac.saturating_sub(1) }
}

/// Ekranı kilit masaüstünde tutar. Öğrencinin bir programı ekranı sürekli kendi masaüstüne geri
/// çevirebilir (`SwitchDesktop`); açık tutamacı elinden alınamadığı için bu önlenemez. O zaman
/// fare ve klavye kapatılır: görse bile kullanamaz. Saldırı bitince 8 saniyede geri açılır; o
/// arada tuş kombinasyonu çalışmaz, öğretmenin açması çalışır.
fn nobet(d: &Durum, dur: &mpsc::Receiver<()>) {
    let Some(k) = &d.kilit else { return };
    let mut girdi = Enjektor::default();
    let (mut kacis, mut tur, mut surdu, mut engelli) = (0u32, 0u32, false, false);
    while let Err(mpsc::RecvTimeoutError::Timeout) = dur.recv_timeout(NOBET) {
        let kilitte = Masaustu::girdi().and_then(|m| m.ad()).is_ok_and(|a| k.ad().is_ok_and(|b| a == b));
        let guvenlide = !kilitte && guvenli_masaustunde();
        let disarida = !kilitte && !guvenlide;
        kacis = kacis_say(kacis, disarida);
        tur = tur.wrapping_add(1);
        let saldiri = kacis > KACIS;
        // Giriş kapandıktan sonra saniyede bir: her turda çekişmek ekranı rahatsız edecek hızda titretirdi.
        if disarida && (!engelli || tur.is_multiple_of(20)) {
            let _ = k.goster();
        }
        if saldiri != surdu {
            surdu = saldiri;
            crate::gunluk!("kilitten kaçma denemesi {}", if saldiri { "sürüyor" } else { "bitti" });
            if !saldiri {
                engelli = false;
                girdi.engeli_kaldir();
            }
        }
        // Öğrenci bizi dışlayan bir masaüstü açtıysa giriş oradan kapatılamaz (`Err`); kilit masaüstü
        // gösterildiği anda kapatılır ve öyle kalır. Ctrl+Alt+Del ise yeniden açar.
        if saldiri && girdi.engelle().is_ok() {
            engelli = true;
        }
        engelli &= !guvenlide;
    }
    if surdu {
        girdi.engeli_kaldir();
    }
}

#[test]
fn yinelenen_kacis_saldiridir() {
    // Ctrl+Alt+Del'den dönüş tek kaçış sayılır.
    let tek = kacis_say(0, true);
    assert!(tek <= KACIS);
    assert!(kacis_say(kacis_say(tek, false), true) > KACIS);
    let sakin = |s, n| (0..n).fold(s, |s, _| kacis_say(s, false));
    assert!(kacis_say(sakin(tek, KACIS), true) <= KACIS);
    let surekli = (0..1000).fold(0, |s, _| kacis_say(s, true));
    assert!(sakin(surekli, KACIS * 4 - 1) > KACIS && sakin(surekli, KACIS * 4) <= KACIS);
}

fn ileti_dongusu() {
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn pencere_ac(d: &Arc<Durum>) -> Result<HWND> {
    // Kilit masaüstü ayrı bir tutamaçla açılır; `Durum` içindeki nöbet için kalır.
    match &d.kilit {
        Some(k) => Masaustu::ac(&k.ad()?)?.baglan()?,
        None => Masaustu::ac(VARSAYILAN)?.baglan()?,
    }
    unsafe {
        let ornek: HINSTANCE = GetModuleHandleW(None)?.into();
        let sinif = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(yordam),
            hInstance: ornek,
            hCursor: if d.tur == Tur::Pencere { LoadCursorW(None, IDC_ARROW)? } else { HCURSOR::default() },
            lpszClassName: if d.tur == Tur::Pencere { w!("SinifYayin") } else { w!("SinifPerde") },
            ..Default::default()
        };
        RegisterClassExW(&sinif); // ikinci çağrı "zaten var" der, sorun değil
        let (ex, bicim, x, y, en, boy) = match d.tur {
            Tur::TamEkran => (
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                WS_POPUP,
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            ),
            Tur::Pencere => {
                let (e, b) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
                (WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW, e / 2 - 24, 24, e / 2, b / 2)
            }
        };
        let p = CreateWindowExW(ex, sinif.lpszClassName, w!("Öğretmen yayını"), bicim, x, y, en, boy, None, None, Some(ornek), Some(Arc::as_ptr(d).cast()))
            .context("pencere açılamadı")?;
        let _ = ShowWindow(p, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(p);
        if let Some(t) = &d.tus
            && let Err(e) = kanca_kur(t)
        {
            // Kilit yine de çalışmalı; nöbette yeniden denenir.
            crate::gunluk!("tuş kombinasyonu dinlenemiyor: {e:#}");
        }
        if d.kilit.is_some() {
            SetTimer(Some(p), 1, KANCA_MS, None);
        }
        if let Some(k) = &d.kilit
            && !guvenli_masaustunde()
            && let Err(e) = k.goster()
        {
            let _ = DestroyWindow(p);
            return Err(e);
        }
        Ok(p)
    }
}

struct Kanca {
    tutamac: HHOOK,
    tus: TusGozcu,
    /// Sanal tuş → tarama kodunun alt baytı. Sağ ve sol Ctrl, Shift, Alt aynı koda düşer.
    basili: HashMap<u32, u8>,
}

impl Drop for Kanca {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.tutamac) };
    }
}

thread_local!(static KANCA: RefCell<Option<Kanca>> = const { RefCell::new(None) });

fn kanca_ac() -> Result<HHOOK> {
    Ok(unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(tus_geldi), Some(GetModuleHandleW(None)?.into()), 0) }?)
}

/// Varsa öncekinin yerine geçer; basılı tuşlar unutulmaz.
fn kanca_kur(tus: &TusGozcu) -> Result<()> {
    let tutamac = kanca_ac()?;
    let eski = KANCA.take();
    let basili = eski.as_ref().map(|k| k.basili.clone()).unwrap_or_default();
    KANCA.set(Some(Kanca { tutamac, tus: tus.clone(), basili }));
    // Eski kanca burada, `KANCA` ödünçte değilken kaldırılır.
    drop(eski);
    Ok(())
}

extern "system" fn tus_geldi(kod: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if kod == HC_ACTION as i32 {
        let t = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        // AltGr'nin ürettiği sahte Ctrl gibi tuşların kodu bir bayta sığmaz.
        if let Ok(tarama) = u8::try_from(t.scanCode) {
            // Ctrl ve Alt'ın sağı solu yalnızca üst baytla ayrılır, Shift'inki ayrı koddur.
            let tarama = if tarama == 0x36 { 0x2A } else { tarama };
            KANCA.with(|k| {
                let Ok(mut k) = k.try_borrow_mut() else { return };
                let Some(k) = &mut *k else { return };
                if matches!(wp.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
                    k.basili.remove(&t.vkCode);
                    return;
                }
                // Ctrl+Alt+Del ekranındayken bırakılan tuşlar görülmez.
                k.basili.retain(|vk, _| unsafe { GetAsyncKeyState(*vk as i32) } < 0);
                // Basılı tutulan tuş yinelenir; yalnızca ilki sayılır.
                if k.basili.insert(t.vkCode, tarama).is_none() {
                    let kodlar: std::collections::HashSet<u8> = k.basili.values().copied().collect();
                    (k.tus)(kodlar.into_iter().collect());
                }
            });
        }
    }
    unsafe { CallNextHookEx(None, kod, wp, lp) }
}

/// Winlogon (giriş ekranı, UAC, Ctrl+Alt+Del) etkinken masaüstü değiştirilmez: kullanıcı
/// parola yazıyor olabilir. Oradan dönülünce nöbet kilidi yeniden öne getirir.
fn guvenli_masaustunde() -> bool {
    // SYSTEM değilken Winlogon açılamaz; açılamıyorsa oradayız demektir. SYSTEM ise onu
    // açabilir: açılamayan masaüstü, öğrencinin bizi dışlayarak açtığı kendi masaüstüdür.
    Masaustu::girdi().and_then(|m| m.ad()).map_or(!super::oturum::sistem_mi(), |a| a == GUVENLI)
}

extern "system" fn yordam(p: HWND, ileti: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if ileti == WM_NCCREATE {
            let c = &*(lp.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(p, GWLP_USERDATA, c.lpCreateParams as isize);
            return DefWindowProcW(p, ileti, wp, lp);
        }
        // `Arc<Durum>`, iş parçacığının kapanışında tutulduğu için pencereden uzun yaşar.
        let Some(d) = (GetWindowLongPtrW(p, GWLP_USERDATA) as *const Durum).as_ref() else {
            return DefWindowProcW(p, ileti, wp, lp);
        };
        match ileti {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(p, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(p, &mut r);
                ciz(d, dc, r);
                let _ = EndPaint(p, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            YENILE => {
                let _ = InvalidateRect(Some(p), None, false);
                LRESULT(0)
            }
            WM_TIMER => {
                // Windows, yavaş kalan kancayı haber vermeden kaldırır.
                if let Some(t) = &d.tus {
                    let _ = kanca_kur(t);
                }
                LRESULT(0)
            }
            // Ekran kartı veya çözünürlük değişince perde bütün ekranları kaplamaya devam etsin.
            WM_DISPLAYCHANGE if d.tur == Tur::TamEkran => {
                let _ = SetWindowPos(
                    p,
                    Some(HWND_TOPMOST),
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                    SWP_NOACTIVATE,
                );
                LRESULT(0)
            }
            // Alt+F4 ve kapatma düğmesi: pencereyi yalnızca öğretmen kapatır.
            WM_CLOSE => LRESULT(0),
            WM_SETCURSOR if d.tur == Tur::TamEkran => {
                SetCursor(None);
                LRESULT(1)
            }
            KAPAN => {
                let _ = DestroyWindow(p);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(p, ileti, wp, lp),
        }
    }
}

unsafe fn ciz(d: &Durum, dc: HDC, r: RECT) {
    let (en, boy) = (r.right - r.left, r.bottom - r.top);
    if en <= 0 || boy <= 0 {
        return;
    }
    let boya = |r: RECT, renk: u32| unsafe {
        let f = CreateSolidBrush(COLORREF(renk));
        FillRect(dc, &r, f);
        let _ = DeleteObject(f.into());
    };
    let icerik = d.icerik.lock().unwrap();
    match &*icerik {
        Icerik::Goruntu(g) if g.en > 0 && g.boy > 0 && g.bgra.len() == (g.en * g.boy * 4) as usize => {
            // Oranı koru; kalan kenarları siyah bırak.
            let o = (en as f64 / g.en as f64).min(boy as f64 / g.boy as f64);
            let (w, h) = ((g.en as f64 * o) as i32, (g.boy as f64 * o) as i32);
            let (x, y) = ((en - w) / 2, (boy - h) / 2);
            for k in [
                RECT { left: 0, top: 0, right: en, bottom: y },
                RECT { left: 0, top: y + h, right: en, bottom: boy },
                RECT { left: 0, top: y, right: x, bottom: y + h },
                RECT { left: x + w, top: y, right: en, bottom: y + h },
            ] {
                boya(k, 0);
            }
            unsafe {
                SetStretchBltMode(dc, if o == 1.0 { COLORONCOLOR } else { HALFTONE });
                StretchDIBits(dc, x, y, w, h, 0, 0, g.en as i32, g.boy as i32, Some(g.bgra.as_ptr().cast()), &baslik(g.en, g.boy), DIB_RGB_COLORS, SRCCOPY);
            }
        }
        Icerik::Goruntu(_) => boya(r, 0),
        Icerik::Metin { baslik: ust_yazi, metin: m } => {
            boya(r, 0x2A_170F); // BGR: koyu lacivert
            unsafe {
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0xFFFFFF));
                let yazi = |boyut: i32, kalin: bool| {
                    CreateFontW(-boyut, 0, 0, 0, if kalin { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"))
                };
                let yaz = |metin: &str, f: HFONT, r: &mut RECT, bicim: DRAW_TEXT_FORMAT| {
                    let eski = SelectObject(dc, f.into());
                    let mut m = genis(metin);
                    m.pop();
                    if !m.is_empty() {
                        DrawTextW(dc, &mut m, r, bicim | DT_NOPREFIX);
                    }
                    SelectObject(dc, eski);
                    let _ = DeleteObject(f.into());
                };
                // Birden çok ekranda metin ortadaki çizgiye değil birincil ekrana gelsin.
                let (sol, ust) = if d.tur == Tur::TamEkran { (-GetSystemMetrics(SM_XVIRTUALSCREEN), -GetSystemMetrics(SM_YVIRTUALSCREEN)) } else { (0, 0) };
                let (e, b) = if d.tur == Tur::TamEkran { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } else { (en, boy) };
                let k = |ust_oran: i32, alt_oran: i32| RECT { left: sol + e / 10, right: sol + e * 9 / 10, top: ust + b * ust_oran / 100, bottom: ust + b * alt_oran / 100 };
                if !ust_yazi.is_empty() {
                    yaz(ust_yazi, yazi(b / 14, true), &mut k(30, 45), DT_CENTER | DT_BOTTOM | DT_SINGLELINE);
                }
                yaz(m, yazi(b / 28, false), &mut k(48, 95), DT_CENTER | DT_WORDBREAK);
            }
        }
    }
}

/// Kullanıcının masaüstünde, en üstte bir ileti kutusu. Kendi iş parçacığında açılır.
pub fn mesaj_goster(metin: String) {
    let _ = std::thread::Builder::new().name("mesaj".into()).spawn(move || {
        if Masaustu::ac(VARSAYILAN).and_then(|m| m.baglan()).is_err() {
            return;
        }
        let m = genis(&metin);
        unsafe { MessageBoxW(None, PCWSTR(m.as_ptr()), w!("Öğretmeninizden mesaj"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) };
    });
}
