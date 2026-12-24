//! Deneme için: konsolun veri klasöründen kayıt dosyası üretir (konsoldaki "Kaydet…" ile aynı içerik).
//! `kayit_yaz <veri klasörü> <hedef dosya>`
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let (d, ca) = merkez::depo::Depo::ac(a[1].as_ref())?;
    let k = ag::kimlik::KayitDosyasi {
        sinif: ca.sinif,
        sinif_adi: d.sinif_adi().into(),
        ca: ca.sertifika,
        anahtar: d.kayit_anahtari().into(),
        adresler: vec!["127.0.0.1".into()],
        port: proto::QUIC_PORT,
    };
    Ok(std::fs::write(&a[2], serde_json::to_vec(&k)?)?)
}
