//! Öğretmen konsolu. İş mantığı `merkez`dedir; burada yalnızca arayüz köprüsü bulunur.
#![windows_subsystem = "windows"]

use anyhow::Context;
use merkez::{Gorunum, Merkez, OdevSonucu, Olay, depo};
use proto::*;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent, http};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tokio::sync::broadcast::error::RecvError;

type M<'a> = State<'a, Arc<Merkez>>;
/// Odaktaki cihaz ve arayüzün verdiği odak numarası.
type Odak = std::sync::Mutex<(Option<String>, u16)>;
/// Bu açılışta toplanan ödevlerin klasörleri; arayüz yalnızca bunları açtırabilir.
type OdevKlasorleri = std::sync::Mutex<Vec<PathBuf>>;
type Sonuc<T = ()> = Result<T, String>;
/// Sınıf dosyaları açılamadıysa nedeni. O zaman `Merkez` yoktur, yalnızca `geri_yukle` çalışır.
struct AcilisSorunu(Option<String>);

fn metin(e: impl Into<anyhow::Error>) -> String {
    format!("{:#}", e.into())
}

#[tauri::command]
fn acilis_sorunu(s: State<AcilisSorunu>) -> Option<String> {
    s.0.clone()
}

#[tauri::command]
fn gorunum(m: M) -> Gorunum {
    m.gorunum()
}

#[tauri::command]
fn adresler(m: M) -> Vec<String> {
    m.adresler()
}

/// Olayları JSON, odak karelerini ikili olarak arayüze akıtır.
/// Kare başlığı (12 bayt, küçük uçlu): tür, anahtar, en u16, boy u16, odak numarası u16, sıra u32.
#[tauri::command]
fn dinle(app: AppHandle, m: M, olay: Channel<serde_json::Value>, kare: Channel<InvokeResponseBody>) {
    let mut r = m.olaylar();
    tauri::async_runtime::spawn(async move {
        loop {
            let gitti = match r.recv().await {
                Ok(Olay::Degisti) => olay.send(json!({ "tur": "degisti" })),
                Ok(Olay::Izgara { cihaz, sira }) => olay.send(json!({ "tur": "izgara", "cihaz": cihaz, "sira": sira })),
                Ok(Olay::Bildirim(b)) => olay.send(json!({ "tur": "bildirim", "metin": b })),
                Ok(Olay::Dosya { cihaz, ad, yuzde, hata }) => olay.send(json!({ "tur": "dosya", "cihaz": cihaz, "ad": ad, "yuzde": yuzde, "hata": hata })),
                Ok(Olay::Odev { biten, toplam }) => olay.send(json!({ "tur": "odev", "biten": biten, "toplam": toplam })),
                Ok(Olay::Odak { cihaz, kare: k }) => {
                    let (odak, no) = app.state::<Odak>().lock().unwrap().clone();
                    // Kuyrukta kalmış, önceki öğrenciye ait kare.
                    if odak.as_ref() != Some(&cihaz) {
                        continue;
                    }
                    let mut v = Vec::with_capacity(k.veri.len() + 12);
                    v.extend([(k.tur == KareTuru::H264) as u8, k.anahtar as u8]);
                    v.extend(k.en.to_le_bytes());
                    v.extend(k.boy.to_le_bytes());
                    v.extend(no.to_le_bytes());
                    v.extend(k.sira.to_le_bytes());
                    v.extend(&k.veri);
                    kare.send(InvokeResponseBody::Raw(v))
                }
                // Olay kaçtıysa arayüz durumu baştan okusun.
                Err(RecvError::Lagged(_)) => olay.send(json!({ "tur": "degisti" })),
                Err(RecvError::Closed) => return,
            };
            if gitti.is_err() {
                // Sayfa yenilendi; yeni sayfa kendi dinleyicisini açar.
                return;
            }
        }
    });
}

#[tauri::command]
fn kilitle(m: M, cihazlar: Vec<String>, metin: Option<String>) -> Sonuc {
    m.kilitle(&cihazlar, metin.as_deref()).map_err(self::metin)
}

#[tauri::command]
fn kisitla(m: M, cihazlar: Vec<String>, kisit: kisit::Kisit) -> Sonuc {
    m.kisitla(&cihazlar, kisit).map_err(metin)
}

#[tauri::command]
fn kombinasyon_ayarla(m: M, tuslar: Vec<u8>) -> Sonuc {
    m.kombinasyon_ayarla(tuslar).map_err(metin)
}

#[tauri::command]
fn izle(m: M, o: State<Odak>, izgara: bool, odak: Option<String>, no: u16, jpeg: bool, denetim: bool) {
    *o.lock().unwrap() = (odak.clone(), no);
    let kip = if jpeg { Izleme::OdakJpeg } else { Izleme::Odak };
    m.izle(izgara, odak.map(|c| (c, kip)), izgara);
    m.denetle(denetim);
}

#[tauri::command]
fn anahtar_kare(m: M, cihaz: String) {
    m.anahtar_kare_iste(&cihaz);
}

#[tauri::command]
fn girdi(m: M, cihaz: String, girdiler: Vec<Girdi>) {
    girdiler.into_iter().for_each(|g| m.girdi(&cihaz, g));
}

/// Komutu her cihaza yollar; başarısız olanların `[cihaz, neden]` listesini döndürür.
#[tauri::command]
async fn komut(m: M<'_>, cihazlar: Vec<String>, komut: Komut) -> Sonuc<Vec<(String, String)>> {
    let isler: Vec<_> = cihazlar
        .into_iter()
        .map(|c| {
            let (m, k) = (m.inner().clone(), komut.clone());
            tauri::async_runtime::spawn(async move { m.komut(&c, k).await.err().map(|e| (c, metin(e))) })
        })
        .collect();
    let mut hatalar = Vec::new();
    for i in isler {
        hatalar.extend(i.await.map_err(metin)?);
    }
    Ok(hatalar)
}

#[tauri::command]
async fn pencereler(m: M<'_>, cihaz: String) -> Sonuc<Vec<Pencere>> {
    match m.komut(&cihaz, Komut::PencereListele).await.map_err(metin)? {
        Yanit::Pencereler(p) => Ok(p),
        Yanit::Tamam => Err("beklenmeyen yanıt".into()),
    }
}

#[tauri::command]
fn yayin_baslat(m: M, cihazlar: Vec<String>, tam_ekran: bool) -> Sonuc {
    m.yayin_baslat(&cihazlar, if tam_ekran { YayinKipi::TamEkran } else { YayinKipi::Pencere }).map_err(metin)
}

#[tauri::command]
fn yayin_durdur(m: M) {
    m.yayin_durdur();
}

#[tauri::command]
async fn uyandir(m: M<'_>, cihazlar: Vec<String>) -> Sonuc<usize> {
    m.uyandir(&cihazlar).await.map_err(metin)
}

/// Dosya seçtirip gönderir. Seçilen dosyanın adını, vazgeçilirse `null` döndürür.
#[tauri::command]
async fn dosya_gonder(app: AppHandle, m: M<'_>, cihazlar: Vec<String>) -> Sonuc<Option<String>> {
    let Some(yol) = dosya_sec(&app, None).await? else { return Ok(None) };
    let ad = yol.file_name().map(|a| a.to_string_lossy().into_owned());
    m.dosya_gonder(&cihazlar, yol).await.map_err(metin)?;
    Ok(ad)
}

/// Ödevleri Belgeler\Sınıf Ödevleri altına toplar. Açılan klasörün yolunu (dosya geldiyse) ve sonuçları döndürür.
#[tauri::command]
async fn odev_topla(app: AppHandle, m: M<'_>, k: State<'_, OdevKlasorleri>, cihazlar: Vec<String>, ad: String) -> Sonuc<(Option<PathBuf>, Vec<OdevSonucu>)> {
    let ust = app.path().document_dir().map_err(metin)?.join("Sınıf Ödevleri");
    let r = m.odev_topla(&cihazlar, &ust, &ad).await.map_err(metin)?;
    k.lock().unwrap().extend(r.0.clone());
    Ok(r)
}

#[tauri::command]
fn odev_klasoru_ac(k: State<OdevKlasorleri>, yol: PathBuf) -> Sonuc {
    if !k.lock().unwrap().contains(&yol) {
        return Err("klasör bulunamadı".into());
    }
    std::process::Command::new("explorer.exe").arg(yol).spawn().map(drop).map_err(metin)
}

async fn dosya_sec(app: &AppHandle, suzgec: Option<(&str, &str)>) -> Sonuc<Option<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut d = app.dialog().file();
    if let Some((ad, uzanti)) = suzgec {
        d = d.add_filter(ad, &[uzanti]);
    }
    d.pick_file(move |y| drop(tx.send(y)));
    rx.await.map_err(metin)?.map(|y| y.into_path().map_err(metin)).transpose()
}

async fn kaydet(app: &AppHandle, ad: &str, veri: &[u8]) -> Sonuc<bool> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(ad).save_file(move |y| drop(tx.send(y)));
    let Some(y) = rx.await.map_err(metin)? else { return Ok(false) };
    std::fs::write(y.into_path().map_err(metin)?, veri).map_err(|e| format!("kaydedilemedi: {e}"))?;
    Ok(true)
}

#[tauri::command]
fn kayit_penceresi(m: M, acik: bool) {
    m.kayit_penceresi(acik);
}

#[tauri::command]
async fn kayit_dosyasi(app: AppHandle, m: M<'_>) -> Sonuc<bool> {
    let v = m.kayit_dosyasi().map_err(metin)?;
    kaydet(&app, "kayit.json", &v).await
}

#[tauri::command]
fn kaydi_onayla(m: M, kimlikler: Vec<String>) {
    m.kaydi_onayla(&kimlikler);
}

#[tauri::command]
fn kaydi_reddet(m: M, kimlik: String) {
    m.kaydi_reddet(&kimlik);
}

#[tauri::command]
fn sinif_adlandir(m: M, ad: String) -> Sonuc {
    m.sinif_adlandir(&ad).map_err(metin)
}

#[tauri::command]
fn cihaz_adlandir(m: M, cihaz: String, ad: String) -> Sonuc {
    m.cihaz_adlandir(&cihaz, &ad).map_err(metin)
}

#[tauri::command]
fn cihaz_sil(m: M, cihaz: String) -> Sonuc {
    m.cihaz_sil(&cihaz).map_err(metin)
}

#[tauri::command]
async fn yedekle(app: AppHandle, m: M<'_>, parola: String) -> Sonuc<bool> {
    let v = m.yedekle(&parola).map_err(metin)?;
    kaydet(&app, "sinif-yedegi.sinif", &v).await
}

/// Başarılıysa program yeni sınıfla yeniden başlar.
#[tauri::command]
async fn geri_yukle(app: AppHandle, parola: String) -> Sonuc<bool> {
    let Some(y) = dosya_sec(&app, Some(("Sınıf yedeği", "sinif"))).await? else { return Ok(false) };
    let v = std::fs::read(y).map_err(metin)?;
    depo::yedek_denetle(&v, &parola).map_err(metin)?;
    // Önce eski sınıf kapanır; açık kalsaydı cihaz listesini geri yüklenenin üzerine yazabilirdi.
    if let Some(m) = app.try_state::<Arc<Merkez>>() {
        m.kapat().await;
    }
    if let Err(e) = klasor(&app).and_then(|k| depo::geri_yukle(&k, &v, &parola)) {
        app.dialog().message(format!("{e:#}")).kind(MessageDialogKind::Error).title("Yedek yüklenemedi").blocking_show();
    }
    app.restart()
}

#[tauri::command]
async fn yeni_surum() -> Sonuc<Option<String>> {
    platform::guncelleme::yeni_surum().await.map_err(metin)
}

/// Yeni sürümü indirip kurar ve programı yeniden açar. Olmazsa program açık kalır.
#[tauri::command]
async fn guncelle(app: AppHandle) -> Sonuc {
    use platform::guncelleme;
    let Some(s) = guncelleme::yeni_surum().await.map_err(metin)? else { return Ok(()) };
    let exe = klasor(&app).map_err(metin)?.join("Kursu-Ogretmen.exe");
    guncelleme::indir(&s, &exe).await.map_err(metin)?;
    let e = exe.clone();
    let r = tauri::async_runtime::spawn_blocking(move || guncelleme::yonetici_kur(&e)).await.map_err(metin)?;
    let _ = std::fs::remove_file(&exe);
    r.map_err(metin)?;
    if let Some(m) = app.try_state::<Arc<Merkez>>() {
        m.kapat().await;
    }
    app.restart()
}

fn klasor(app: &AppHandle) -> anyhow::Result<PathBuf> {
    if let Some(k) = std::env::var_os("SINIF_KLASOR") {
        return Ok(k.into());
    }
    Ok(app.path().app_local_data_dir()?)
}

fn ac(app: &AppHandle) -> anyhow::Result<()> {
    let k = klasor(app)?;
    let sorun = match tauri::async_runtime::block_on(Merkez::ac(&k, QUIC_PORT, KESIF_PORT)) {
        Ok(m) => {
            app.manage(m);
            None
        }
        // Yalnızca sınıf dosyaları açılamıyorsa; dolu bağlantı noktasını yedek düzeltmez.
        Err(e) if depo::Depo::ac(&k).is_err() => Some(format!("{e:#}")),
        Err(e) => return Err(e),
    };
    app.manage(AcilisSorunu(sorun));
    let ayar = app.config().app.windows.first().context("pencere ayarı yok")?.clone();
    let mut kalan = 5;
    loop {
        // Önceki konsol çöktüyse WebView2 bir süre "kaynak kullanımda" hatası verebiliyor.
        match tauri::WebviewWindowBuilder::from_config(app, &ayar)?.build() {
            Ok(_) => return Ok(()),
            Err(e) if kalan == 0 => return Err(e).context("arayüz açılamadı (WebView2)"),
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
        kalan -= 1;
    }
}

fn main() {
    platform::surec_hazirla();
    platform::kablosuz::hizli_tut();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Odak::default())
        .manage(OdevKlasorleri::default())
        // Küçük resimler: `<img src="http://izgara.localhost/<cihaz>?<sıra>">`
        .register_uri_scheme_protocol("izgara", |c, istek| {
            let veri = c.app_handle().try_state::<Arc<Merkez>>().and_then(|m| m.izgara(istek.uri().path().trim_start_matches('/')));
            let y = http::Response::builder().header("Content-Type", "image/jpeg").header("Cache-Control", "no-store");
            match veri {
                Some(v) => y.body(v.to_vec()),
                None => y.status(404).body(Vec::new()),
            }
            .expect("geçerli yanıt")
        })
        .setup(|app| {
            if let Err(e) = ac(app.handle()) {
                app.dialog().message(format!("{e:#}")).kind(MessageDialogKind::Error).title("Kürsü açılamadı").blocking_show();
                std::process::exit(1);
            }
            Ok(())
        })
        .on_window_event(|w, o| {
            // WebView2 küçültülünce `visibilitychange` üretmiyor.
            if let WindowEvent::Resized(_) = o
                && let (Ok(k), Some(v)) = (w.is_minimized(), w.app_handle().get_webview_window(w.label()))
            {
                let _ = v.eval(format!("dispatchEvent(new CustomEvent('kucultme', {{ detail: {k} }}))"));
            }
        })
        .invoke_handler(tauri::generate_handler![
            acilis_sorunu, gorunum, adresler, dinle, kilitle, kisitla, kombinasyon_ayarla, izle, anahtar_kare, girdi, komut, pencereler, yayin_baslat, yayin_durdur, uyandir, dosya_gonder, odev_topla, odev_klasoru_ac,
            kayit_penceresi, kayit_dosyasi, kaydi_onayla, kaydi_reddet, sinif_adlandir, cihaz_adlandir, cihaz_sil, yedekle, geri_yukle, yeni_surum, guncelle
        ])
        .build(tauri::generate_context!())
        .expect("arayüz başlatılamadı")
        .run(|app, o| {
            // Pencere kapatılınca da Windows kapanırken de gelir. Haber verilmezse kilitli öğrenciler
            // kilitli kalır.
            if let RunEvent::Exit = o
                && let Some(m) = app.try_state::<Arc<Merkez>>()
            {
                tauri::async_runtime::block_on(m.kapat());
            }
        });
}
