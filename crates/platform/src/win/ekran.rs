//! Ekran yakalama: önce DXGI Desktop Duplication, olmazsa GDI.
//! Yalnızca birincil ekran yakalanır.

use super::masaustu::Masaustu;
use crate::Degisim;
use anyhow::{Context, Result, bail, ensure};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Magnification::{MagGetFullscreenTransform, MagInitialize};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

enum Kaynak {
    Dxgi { baglam: ID3D11DeviceContext, kopya: IDXGIOutputDuplication, ara: ID3D11Texture2D },
    Gdi { son: Option<Instant> },
}

/// Tek bir iş parçacığında açılıp kullanılmalıdır (bkz. `Masaustu::baglan`).
pub struct Yakalayici {
    kaynak: Kaynak,
    en: u32,
    boy: u32,
    /// Fare imleci olmadan son görüntü.
    temiz: Vec<u8>,
    imlecli: Vec<u8>,
    dib: Dib,
    /// İmlecin yeri ve biçimi, Büyüteç'in durumu.
    imlec: (POINT, isize, (f32, i32, i32)),
    /// Yanlışsa Windows imleci görüntünün içine kendisi çizmiştir ya da imleç bu ekranda değildir.
    imlec_ayri: bool,
    /// Açıldığı masaüstünün adı.
    masaustu: String,
}

impl Yakalayici {
    pub fn ac() -> Result<Self> {
        let masaustu = Masaustu::girdi().context("etkin masaüstü açılamadı")?;
        let ad = masaustu.ad()?;
        masaustu.baglan()?;
        let (kaynak, en, boy) = match dxgi_ac() {
            Ok(k) => k,
            // Eski sürücü, sanal ekran kartı veya dolu yakalama sınırı.
            Err(_) => {
                let (en, boy) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
                (Kaynak::Gdi { son: None }, en as u32, boy as u32)
            }
        };
        if en == 0 || boy == 0 || en > 16384 || boy > 16384 {
            bail!("bağlı ekran yok");
        }
        let mut dib = Dib::yeni(en, boy)?;
        // DXGI ilk kareyi ancak ekranda bir şey değişince verebilir; o zamana dek boş kalmasın.
        let _ = dib.ekrandan_al();
        let temiz = dib.baytlar().to_vec();
        Ok(Self { kaynak, en, boy, temiz, imlecli: Vec::new(), dib, imlec: Default::default(), imlec_ayri: true, masaustu: ad })
    }

    pub fn boyut(&self) -> (u32, u32) {
        (self.en, self.boy)
    }

    pub fn yontem(&self) -> &'static str {
        if matches!(self.kaynak, Kaynak::Dxgi { .. }) { "DXGI" } else { "GDI" }
    }

    /// En fazla `sure` bekler. Hata, yakalayıcının yeniden açılması gerektiği anlamına gelir;
    /// masaüstü veya çözünürlük değiştiğinde bu olağandır.
    pub fn bekle(&mut self, sure: Duration) -> Result<Degisim> {
        let goruntu = match &mut self.kaynak {
            Kaynak::Dxgi { baglam, kopya, ara } => {
                let mut bilgi = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut kaynak = None;
                let sonuc = unsafe { kopya.AcquireNextFrame(sure.as_millis() as u32, &mut bilgi, &mut kaynak) };
                // Sıfırsa fareyle ilgili alanlar doldurulmamıştır.
                if sonuc.is_ok() && bilgi.LastMouseUpdateTime != 0 {
                    self.imlec_ayri = bilgi.PointerPosition.Visible.as_bool();
                }
                match sonuc {
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => false,
                    Err(e) => return Err(e).context("yakalama kesildi"),
                    // Sıfırsa yalnızca fare oynamıştır.
                    Ok(()) if bilgi.LastPresentTime == 0 => {
                        unsafe { kopya.ReleaseFrame() }?;
                        false
                    }
                    Ok(()) => {
                        let sonuc = (|| {
                            let doku: ID3D11Texture2D = kaynak.context("boş kare")?.cast()?;
                            unsafe { baglam.CopyResource(&*ara, &doku) };
                            anyhow::Ok(())
                        })();
                        // Kare hemen bırakılmalı; tutulursa masaüstü çizimi yavaşlar.
                        unsafe { kopya.ReleaseFrame() }?;
                        sonuc?;
                        dokudan_oku(baglam, ara, self.en, self.boy, &mut self.temiz)?;
                        true
                    }
                }
            }
            Kaynak::Gdi { son } => {
                // GDI değişikliği bildirmez; görüntü alınıp öncekiyle karşılaştırılır.
                std::thread::sleep(son.map_or(Duration::ZERO, |s| sure.saturating_sub(s.elapsed())));
                *son = Some(Instant::now());
                if Masaustu::girdi()?.ad()? != self.masaustu {
                    bail!("masaüstü değişti");
                }
                if unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } != (self.en as i32, self.boy as i32) {
                    bail!("çözünürlük değişti");
                }
                self.dib.ekrandan_al()?;
                let yeni = self.dib.baytlar();
                let farkli = yeni != self.temiz;
                if farkli {
                    self.temiz.copy_from_slice(yeni);
                }
                farkli
            }
        };
        let simdi = imlec_bilgisi().map(|c| (c.ptScreenPos, c.hCursor.0 as isize)).unwrap_or_default();
        let simdi = (simdi.0, simdi.1, donusum());
        let imlec = std::mem::replace(&mut self.imlec, simdi) != simdi;
        Ok(Degisim { goruntu, imlec })
    }

    /// Son görüntü. `imlec` istenirse fare işareti üzerine çizilir.
    pub fn goruntu(&mut self, imlec: bool) -> &[u8] {
        if imlec && self.imlec_ayri && self.imlec_ciz().is_some() { &self.imlecli } else { &self.temiz }
    }

    /// Büyüteç tam ekran açıkken kullanıcının gördüğü bölge (x, y, en, boy). Yakalanan görüntü
    /// büyütülmemiştir: Windows büyütmeyi sonradan, yalnızca ekrana giden görüntüye uygular.
    pub fn buyutec(&self) -> Option<(f64, f64, f64, f64)> {
        bolge(self.imlec.2, self.en, self.boy)
    }

    /// `buyutec`, son `bekle` çağrısını beklemeden.
    pub fn buyutec_oku(&self) -> Option<(f64, f64, f64, f64)> {
        bolge(donusum(), self.en, self.boy)
    }

    fn imlec_ciz(&mut self) -> Option<()> {
        let c = imlec_bilgisi()?;
        let mut b = ICONINFO::default();
        unsafe { GetIconInfo(HICON(c.hCursor.0), &mut b) }.ok()?;
        for n in [b.hbmColor, b.hbmMask] {
            if !n.is_invalid() {
                let _ = unsafe { DeleteObject(n.into()) };
            }
        }
        self.dib.baytlar_mut().copy_from_slice(&self.temiz);
        let (x, y) = (c.ptScreenPos.x - b.xHotspot as i32, c.ptScreenPos.y - b.yHotspot as i32);
        unsafe { DrawIconEx(self.dib.dc, x, y, HICON(c.hCursor.0), 0, 0, 0, None, DI_NORMAL) }.ok()?;
        self.imlecli.clear();
        self.imlecli.extend_from_slice(self.dib.baytlar());
        Some(())
    }
}

fn imlec_bilgisi() -> Option<CURSORINFO> {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut c) }.ok()?;
    (c.flags == CURSOR_SHOWING).then_some(c)
}

/// Büyüteç'in tam ekran büyütmesi: oran ve görünen bölgenin sol üst köşesi.
fn donusum() -> (f32, i32, i32) {
    static HAZIR: std::sync::Once = std::sync::Once::new();
    HAZIR.call_once(|| {
        let _ = unsafe { MagInitialize() };
    });
    let mut d = (1.0, 0, 0);
    if unsafe { MagGetFullscreenTransform(&mut d.0, &mut d.1, &mut d.2) }.as_bool() { d } else { (1.0, 0, 0) }
}

fn bolge((oran, x, y): (f32, i32, i32), en: u32, boy: u32) -> Option<(f64, f64, f64, f64)> {
    let (en, boy, oran) = (en as f64, boy as f64, oran as f64);
    // Büyütülen, öteki ekransa bu ekranın görüntüsü olduğu gibi kalır.
    if !oran.is_finite() || oran <= 1.01 || x < 0 || y < 0 || x as f64 >= en || y as f64 >= boy {
        return None;
    }
    // Tam sayı: yuvarlama hatası bölgeyi görüntünün dışına taşırmasın.
    let (ken, kboy) = ((en / oran).floor().max(1.0), (boy / oran).floor().max(1.0));
    Some(((x as f64).min(en - ken), (y as f64).min(boy - kboy), ken, kboy))
}

#[test]
fn buyutec_bolgesi() {
    assert_eq!(bolge((1.0, 0, 0), 1920, 1080), None);
    assert_eq!(bolge((2.0, 100, 50), 1920, 1080), Some((100.0, 50.0, 960.0, 540.0)));
    assert_eq!(bolge((2.0, 1900, 1079), 1920, 1080), Some((960.0, 540.0, 960.0, 540.0)), "ekranın dışına taşmamalı");
    assert_eq!(bolge((2.0, 2000, 0), 1920, 1080), None);
    assert_eq!(bolge((f32::NAN, 0, 0), 1920, 1080), None);
}

/// Birincil ekranın bağlı olduğu ekran kartını bulur. Hibrit dizüstülerde varsayılan kartla
/// açılan yakalama "desteklenmiyor" hatası verir.
fn dxgi_ac() -> Result<(Kaynak, u32, u32)> {
    unsafe {
        let fabrika: IDXGIFactory1 = CreateDXGIFactory1()?;
        for k in 0.. {
            let Ok(kart) = fabrika.EnumAdapters1(k) else { break };
            for c in 0.. {
                let Ok(cikis) = kart.EnumOutputs(c) else { break };
                let d = cikis.GetDesc()?;
                if !d.AttachedToDesktop.as_bool() || (d.DesktopCoordinates.left, d.DesktopCoordinates.top) != (0, 0) {
                    continue;
                }
                let (mut aygit, mut baglam) = (None, None);
                D3D11CreateDevice(&kart, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&mut aygit), None, Some(&mut baglam))?;
                let (aygit, baglam) = (aygit.context("aygıt yok")?, baglam.context("bağlam yok")?);
                let kopya = cikis.cast::<IDXGIOutput1>()?.DuplicateOutput(&aygit)?;
                let t = kopya.GetDesc();
                // shortcut: döndürülmüş ekranda DXGI ham (dönmemiş) görüntü verir; GDI doğru
                // yönü verdiği için ona düşülür. Dikey ekranlar yaygınlaşırsa burada döndür.
                if t.Rotation != Common::DXGI_MODE_ROTATION_IDENTITY && t.Rotation != Common::DXGI_MODE_ROTATION_UNSPECIFIED {
                    bail!("ekran döndürülmüş");
                }
                let (en, boy) = (t.ModeDesc.Width, t.ModeDesc.Height);
                let tanim = D3D11_TEXTURE2D_DESC {
                    Width: en,
                    Height: boy,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                };
                let mut ara = None;
                aygit.CreateTexture2D(&tanim, None, Some(&mut ara))?;
                return Ok((Kaynak::Dxgi { baglam, kopya, ara: ara.context("ara doku yok")? }, en, boy));
            }
        }
    }
    bail!("birincil ekran bulunamadı")
}

fn dokudan_oku(baglam: &ID3D11DeviceContext, ara: &ID3D11Texture2D, en: u32, boy: u32, hedef: &mut [u8]) -> Result<()> {
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { baglam.Map(ara, 0, D3D11_MAP_READ, 0, Some(&mut m)) }?;
    let (adim, satir) = (m.RowPitch as usize, en as usize * 4);
    if m.pData.is_null() || adim < satir {
        unsafe { baglam.Unmap(ara, 0) };
        bail!("ekran kartı geçersiz görüntü döndürdü");
    }
    let kaynak = unsafe { std::slice::from_raw_parts(m.pData.cast::<u8>(), adim * (boy as usize - 1) + satir) };
    for (h, k) in hedef.chunks_exact_mut(satir).zip(kaynak.chunks(adim)) {
        h.copy_from_slice(&k[..satir]);
    }
    unsafe { baglam.Unmap(ara, 0) };
    Ok(())
}

/// Bellekte, GDI'ın çizebildiği yukarıdan aşağı 32 bit görüntü.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    eski: HGDIOBJ,
    bitler: *mut u8,
    en: u32,
    boy: u32,
}

impl Dib {
    fn yeni(en: u32, boy: u32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            ensure!(!dc.is_invalid(), "bellek görüntüsü açılamadı");
            let mut bitler = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &baslik(en, boy), DIB_RGB_COLORS, &mut bitler, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e.into());
                }
            };
            let eski = SelectObject(dc, bitmap.into());
            Ok(Self { dc, bitmap, eski, bitler: bitler.cast(), en, boy })
        }
    }

    fn baytlar(&self) -> &[u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bitler, (self.en * self.boy * 4) as usize)
        }
    }

    fn baytlar_mut(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bitler, (self.en * self.boy * 4) as usize)
        }
    }

    fn ekrandan_al(&mut self) -> Result<()> {
        unsafe {
            let ekran = GetDC(None);
            let r = BitBlt(self.dc, 0, 0, self.en as i32, self.boy as i32, Some(ekran), 0, 0, SRCCOPY | CAPTUREBLT);
            ReleaseDC(None, ekran);
            r.context("ekran okunamadı")
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.eski);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub(super) fn baslik(en: u32, boy: u32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: en as i32,
            // Eksi değer: yukarıdan aşağı satır sırası.
            biHeight: -(boy as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}
