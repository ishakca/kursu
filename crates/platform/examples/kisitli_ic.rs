//! `deneme kisitli` tarafından kısıtlı süreç olarak başlatılır; neye erişebildiğini yazar.
use std::io::Read;

fn main() {
    let yol = std::env::args().nth(2).unwrap();
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s).unwrap();
    println!("boru: {s}");
    println!("kullanıcı dosyası okuma: {:?}", std::fs::read(&yol).map(|_| "OKUNDU").map_err(|e| e.kind()));
    println!("kullanıcı dosyası yazma: {:?}", std::fs::write(&yol, "y").map(|_| "YAZILDI").map_err(|e| e.kind()));
    println!("süreç başlatma: {:?}", std::process::Command::new(r"C:\Windows\System32\whoami.exe").output().map(|_| "BAŞLADI").map_err(|e| e.to_string()));
}
