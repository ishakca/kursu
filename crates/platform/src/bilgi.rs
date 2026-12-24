//! Bilgisayar künyesi ve kaynak kullanımı (iki platformda ortak).

use proto::Kunye;
use std::net::{IpAddr, Ipv4Addr};
use sysinfo::{Networks, System};

/// Ölçüm desteklenmiyorsa sıfır döner; bilgi amaçlıdır, izlemeyi engellememeli.
pub struct Olcer(Option<System>);

impl Default for Olcer {
    fn default() -> Self {
        Self(System::new().ok())
    }
}

impl Olcer {
    /// `(cpu, ram)` yüzde olarak. CPU, önceki çağrıdan bu yana geçen sürenin ortalamasıdır.
    pub fn oku(&mut self) -> (u8, u8) {
        let Some(s) = &mut self.0 else { return (0, 0) };
        s.refresh_cpu_usage();
        s.refresh_memory();
        let ram = s.used_memory() * 100 / s.total_memory().max(1);
        (s.global_cpu_usage().clamp(0.0, 100.0) as u8, ram.min(100) as u8)
    }
}

pub fn kunye() -> Kunye {
    let mut mac: Vec<[u8; 6]> = Networks::new_with_refreshed_list()
        .iter()
        .flat_map(|n| n.iter())
        .filter(|(_, a)| a.ip_networks().iter().any(|i| i.addr.is_ipv4() && !i.addr.is_loopback()))
        .map(|(_, a)| a.mac_address().0)
        .filter(|m| *m != [0; 6])
        .collect();
    mac.sort_unstable();
    mac.dedup();
    mac.truncate(8);
    Kunye {
        surum: proto::SURUM,
        ad: System::host_name().unwrap_or_else(|_| "adsız".into()),
        isletim: System::long_os_version().unwrap_or_else(|_| std::env::consts::OS.into()),
        mac,
    }
}

fn ipv4_aglari() -> Vec<(Ipv4Addr, u8)> {
    Networks::new_with_refreshed_list()
        .iter()
        .flat_map(|n| n.values())
        .flat_map(|a| a.ip_networks().to_vec())
        .filter_map(|n| match n.addr {
            IpAddr::V4(a) if !a.is_loopback() && !a.is_link_local() => Some((a, n.prefix)),
            _ => None,
        })
        .collect()
}

pub fn yerel_adresler() -> Vec<Ipv4Addr> {
    ipv4_aglari().into_iter().map(|(a, _)| a).collect()
}

/// Her ağ kartının alt ağ yayın adresi. 255.255.255.255 birden çok kart varken yalnızca
/// birinden çıktığı için tek başına yetmez.
pub fn yayin_adresleri() -> Vec<Ipv4Addr> {
    let mut y: Vec<_> = ipv4_aglari().into_iter().map(|(a, on)| yayin(a, on)).collect();
    y.push(Ipv4Addr::BROADCAST);
    y.sort_unstable();
    y.dedup();
    y
}

fn yayin(a: Ipv4Addr, on: u8) -> Ipv4Addr {
    Ipv4Addr::from_bits(a.to_bits() | u32::MAX.checked_shr(on as u32).unwrap_or(0))
}

#[test]
fn yayin_adresi() {
    assert_eq!(yayin(Ipv4Addr::new(10, 1, 2, 3), 22), Ipv4Addr::new(10, 1, 3, 255));
    assert_eq!(yayin(Ipv4Addr::new(10, 1, 2, 3), 32), Ipv4Addr::new(10, 1, 2, 3));
    assert_eq!(yayin(Ipv4Addr::new(10, 1, 2, 3), 0), Ipv4Addr::BROADCAST);
}
