//! Öğretmenin CA anahtarı için DPAPI: dosya başka bir Windows hesabında açılamaz.

use anyhow::{Context, Result};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::*;
use windows::core::PCWSTR;

fn blob(v: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: v.len() as u32, pbData: v.as_ptr().cast_mut() }
}

unsafe fn al(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let v = std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(b.pbData.cast())));
        v
    }
}

pub fn koru(veri: &[u8]) -> Result<Vec<u8>> {
    let mut c = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&blob(veri), PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut c).context("anahtar korunamadı")?;
        Ok(al(c))
    }
}

pub fn ac(veri: &[u8]) -> Result<Vec<u8>> {
    let mut c = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&blob(veri), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut c)
            .context("sınıf anahtarı bu Windows hesabında açılamıyor")?;
        Ok(al(c))
    }
}

#[test]
fn koru_ve_ac() {
    let k = koru(b"gizli").unwrap();
    assert!(!k.windows(5).any(|p| p == b"gizli"));
    assert_eq!(ac(&k).unwrap(), b"gizli");
    let mut bozuk = k.clone();
    *bozuk.last_mut().unwrap() ^= 1;
    assert!(ac(&bozuk).is_err());
}
