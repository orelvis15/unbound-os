//! Prefijos IP (`10.66.0.2/32`, `::/0`) para direcciones y `allowed_ips`.

use std::net::IpAddr;
use std::str::FromStr;

/// Prefijo IPv4 o IPv6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    /// Dirección (tal como se escribió; no se normaliza).
    pub addr: IpAddr,
    /// Longitud del prefijo.
    pub prefix: u8,
}

impl Cidr {
    /// `true` si `ip` pertenece al prefijo (misma familia).
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let bits = u32::from(self.prefix);
                if bits == 0 {
                    return true;
                }
                let mask = u32::MAX << (32 - bits);
                u32::from(net) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let bits = u32::from(self.prefix);
                if bits == 0 {
                    return true;
                }
                let mask = u128::MAX << (128 - bits);
                u128::from(net) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }

    /// `true` si es IPv4.
    pub fn is_ipv4(&self) -> bool {
        self.addr.is_ipv4()
    }
}

impl FromStr for Cidr {
    type Err = ();

    fn from_str(s: &str) -> Result<Cidr, ()> {
        let (addr, prefix) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s, None),
        };
        let addr: IpAddr = addr.parse().map_err(|_| ())?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(p) => {
                if p.is_empty() || !p.bytes().all(|c| c.is_ascii_digit()) || p.len() > 3 {
                    return Err(());
                }
                p.parse::<u8>().map_err(|_| ())?
            }
            None => max,
        };
        if prefix > max {
            return Err(());
        }
        Ok(Cidr { addr, prefix })
    }
}

/// `true` si algún prefijo contiene `ip`.
pub fn any_contains(list: &[Cidr], ip: IpAddr) -> bool {
    list.iter().any(|c| c.contains(ip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_match() {
        let all4: Cidr = "0.0.0.0/0".parse().unwrap();
        let all6: Cidr = "::/0".parse().unwrap();
        let host: Cidr = "10.66.0.2/32".parse().unwrap();
        let net: Cidr = "10.66.0.0/16".parse().unwrap();
        let v6net: Cidr = "fd00:1::/64".parse().unwrap();
        assert!(all4.contains("1.2.3.4".parse().unwrap()));
        assert!(!all4.contains("::1".parse().unwrap()));
        assert!(all6.contains("2001:db8::1".parse().unwrap()));
        assert!(host.contains("10.66.0.2".parse().unwrap()));
        assert!(!host.contains("10.66.0.3".parse().unwrap()));
        assert!(net.contains("10.66.255.1".parse().unwrap()));
        assert!(!net.contains("10.67.0.1".parse().unwrap()));
        assert!(v6net.contains("fd00:1::abcd".parse().unwrap()));
        assert!(!v6net.contains("fd00:2::1".parse().unwrap()));
        let bare: Cidr = "10.0.0.1".parse().unwrap();
        assert_eq!(bare.prefix, 32);
    }

    #[test]
    fn rejects_garbage() {
        for s in [
            "",
            "/",
            "1.2.3.4/",
            "1.2.3.4/33",
            "::/129",
            "1.2.3/8",
            "x/1",
            "1.2.3.4/+1",
            "1.2.3.4/0001",
            "1.2.3.4/-1",
            "host.example/32",
        ] {
            assert!(s.parse::<Cidr>().is_err(), "{s}");
        }
    }
}
