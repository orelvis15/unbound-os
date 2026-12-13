//! Fuzzing del clasificador: ninguna entrada puede provocar pánico, y los
//! desplazamientos devueltos siempre quedan dentro del búfer.
#![no_main]

use core::net::{Ipv4Addr, Ipv6Addr};

use libfuzzer_sys::fuzz_target;
use unbound_policy::packet::{classify, VirtualDns};

fuzz_target!(|data: &[u8]| {
    let dns = VirtualDns {
        v4: Some(Ipv4Addr::new(10, 111, 0, 53)),
        v6: Some(Ipv6Addr::new(0xfd75, 0x6e62, 0x6f75, 0, 0, 0, 0, 0x53)),
    };
    if let Ok(info) = classify(data, &dns) {
        assert!(info.total_len <= data.len());
        assert!(info.l4_offset <= info.total_len);
        if info.src_port.is_some() {
            assert!(!info.fragment);
        }
    }
    // Sin resolvedor virtual configurado tampoco debe fallar.
    let _ = classify(data, &VirtualDns::default());
});
