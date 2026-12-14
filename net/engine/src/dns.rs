//! DNS: mensajes, resolvedor virtual del modo Tor y sonda de WireGuard.
//!
//! En modo Tor no hay resolución local. Una consulta A recibe una IP ficticia
//! de 198.18.0.0/15 y el motor recuerda «IP ficticia → nombre»; al abrir el
//! flujo TCP hacia esa IP, se conecta por nombre a través de Tor (resolución
//! en el nodo de salida). AAAA responde NOERROR sin respuestas, de modo que
//! las aplicaciones usan IPv4.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use crate::config::normalize_hostname;

/// Tipo A.
pub const TYPE_A: u16 = 1;
/// Tipo AAAA.
pub const TYPE_AAAA: u16 = 28;
/// Clase IN.
pub const CLASS_IN: u16 = 1;

/// NOERROR.
pub const RCODE_NOERROR: u8 = 0;
/// FORMERR.
pub const RCODE_FORMERR: u8 = 1;
/// NOTIMP.
pub const RCODE_NOTIMP: u8 = 4;
/// REFUSED.
pub const RCODE_REFUSED: u8 = 5;

/// TTL de las respuestas ficticias. Corto para limitar reutilizaciones tras
/// el reciclado del conjunto.
pub const FAKE_TTL: u32 = 30;

/// Error de análisis DNS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DnsError {
    /// Mensaje truncado.
    Truncated,
    /// Formato no admitido (punteros en la pregunta, varias preguntas…).
    Format,
}

/// Pregunta DNS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Nombre tal como llegó, en minúsculas y sin punto final ("" = raíz).
    pub name: String,
    /// Tipo.
    pub qtype: u16,
    /// Clase.
    pub qclass: u16,
    /// Fin de la sección de pregunta dentro del mensaje.
    pub end: usize,
}

/// Cabecera DNS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Identificador.
    pub id: u16,
    /// Indicadores.
    pub flags: u16,
    /// Número de preguntas.
    pub qdcount: u16,
    /// Número de respuestas.
    pub ancount: u16,
}

impl Header {
    /// Bit QR (respuesta).
    pub fn is_response(&self) -> bool {
        self.flags & 0x8000 != 0
    }

    /// Código de operación.
    pub fn opcode(&self) -> u8 {
        ((self.flags >> 11) & 0x0f) as u8
    }

    /// Código de respuesta.
    pub fn rcode(&self) -> u8 {
        (self.flags & 0x000f) as u8
    }
}

/// Lee la cabecera.
pub fn parse_header(msg: &[u8]) -> Result<Header, DnsError> {
    let h = msg.get(..12).ok_or(DnsError::Truncated)?;
    let be = |i: usize| u16::from_be_bytes([h[i], h[i + 1]]);
    Ok(Header {
        id: be(0),
        flags: be(2),
        qdcount: be(4),
        ancount: be(6),
    })
}

/// Lee la única pregunta de un mensaje (sin punteros de compresión).
pub fn parse_question(msg: &[u8]) -> Result<Question, DnsError> {
    let h = parse_header(msg)?;
    if h.qdcount != 1 {
        return Err(DnsError::Format);
    }
    let mut off = 12usize;
    let mut name = String::new();
    loop {
        let len = usize::from(*msg.get(off).ok_or(DnsError::Truncated)?);
        off += 1;
        if len == 0 {
            break;
        }
        if len > 63 {
            // Punteros (0xC0) o tipos de etiqueta extendidos.
            return Err(DnsError::Format);
        }
        let label = msg.get(off..off + len).ok_or(DnsError::Truncated)?;
        if !name.is_empty() {
            name.push('.');
        }
        for &c in label {
            if !c.is_ascii() || c == b'.' || c.is_ascii_control() || c == b' ' {
                return Err(DnsError::Format);
            }
            name.push(c.to_ascii_lowercase() as char);
        }
        if name.len() > 253 {
            return Err(DnsError::Format);
        }
        off += len;
    }
    let tail = msg.get(off..off + 4).ok_or(DnsError::Truncated)?;
    Ok(Question {
        name,
        qtype: u16::from_be_bytes([tail[0], tail[1]]),
        qclass: u16::from_be_bytes([tail[2], tail[3]]),
        end: off + 4,
    })
}

fn encode_name(out: &mut Vec<u8>, name: &str) {
    if !name.is_empty() {
        for label in name.split('.') {
            out.push(label.len() as u8);
            out.extend_from_slice(label.as_bytes());
        }
    }
    out.push(0);
}

/// Construye una consulta recursiva de una pregunta.
pub fn build_query(id: u16, name: &str, qtype: u16) -> Vec<u8> {
    let mut m = Vec::with_capacity(18 + name.len());
    m.extend_from_slice(&id.to_be_bytes());
    m.extend_from_slice(&0x0100u16.to_be_bytes()); // RD
    m.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]);
    encode_name(&mut m, name);
    m.extend_from_slice(&qtype.to_be_bytes());
    m.extend_from_slice(&CLASS_IN.to_be_bytes());
    m
}

/// Construye una respuesta a `query` con `rcode` y, opcionalmente, un
/// registro A.
pub fn build_response(
    query: &[u8],
    q: Option<&Question>,
    rcode: u8,
    a: Option<Ipv4Addr>,
) -> Option<Vec<u8>> {
    let h = parse_header(query).ok()?;
    let mut m = Vec::with_capacity(64);
    m.extend_from_slice(&h.id.to_be_bytes());
    // QR=1, opcode copiado, RD copiado, RA=1.
    let flags = 0x8000 | (h.flags & 0x7800) | (h.flags & 0x0100) | 0x0080 | u16::from(rcode & 0x0f);
    m.extend_from_slice(&flags.to_be_bytes());
    let qd: u16 = q.is_some().into();
    let an: u16 = (q.is_some() && a.is_some()).into();
    m.extend_from_slice(&qd.to_be_bytes());
    m.extend_from_slice(&an.to_be_bytes());
    m.extend_from_slice(&[0, 0, 0, 0]);
    if let Some(q) = q {
        m.extend_from_slice(query.get(12..q.end)?);
        if let Some(ip) = a {
            m.extend_from_slice(&[0xc0, 0x0c]); // puntero a la pregunta
            m.extend_from_slice(&TYPE_A.to_be_bytes());
            m.extend_from_slice(&CLASS_IN.to_be_bytes());
            m.extend_from_slice(&FAKE_TTL.to_be_bytes());
            m.extend_from_slice(&4u16.to_be_bytes());
            m.extend_from_slice(&ip.octets());
        }
    }
    Some(m)
}

/// Valida que `msg` responde a la consulta (`id`, `name`, `qtype`) con
/// NOERROR. Usado por la sonda de verificación de WireGuard.
pub fn is_valid_answer(msg: &[u8], id: u16, name: &str, qtype: u16) -> bool {
    let Ok(h) = parse_header(msg) else {
        return false;
    };
    if h.id != id || !h.is_response() || h.opcode() != 0 || h.rcode() != RCODE_NOERROR {
        return false;
    }
    match parse_question(msg) {
        Ok(q) => q.name == name && q.qtype == qtype && q.qclass == CLASS_IN,
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------

/// Conjunto acotado de IP ficticias en 198.18.0.0/15.
#[derive(Debug)]
pub struct FakeIpPool {
    capacity: u32,
    next: u32,
    by_index: HashMap<u32, String>,
    by_name: HashMap<String, u32>,
}

const FAKE_BASE: u32 = u32::from_be_bytes([198, 18, 0, 0]);
const FAKE_SIZE: u32 = 1 << 17; // /15

impl FakeIpPool {
    /// Capacidad por defecto.
    pub const DEFAULT_CAPACITY: u32 = 16_384;

    /// Conjunto con `capacity` entradas como máximo (1..=131070).
    pub fn new(capacity: u32) -> FakeIpPool {
        FakeIpPool {
            capacity: capacity.clamp(1, FAKE_SIZE - 2),
            next: 0,
            by_index: HashMap::new(),
            by_name: HashMap::new(),
        }
    }

    /// `true` si `ip` está en 198.18.0.0/15.
    pub fn in_range(ip: Ipv4Addr) -> bool {
        u32::from(ip) & !(FAKE_SIZE - 1) == FAKE_BASE
    }

    fn ip_of(index: u32) -> Ipv4Addr {
        // Se omite 198.18.0.0.
        Ipv4Addr::from(FAKE_BASE + 1 + index)
    }

    /// IP ficticia para `name` (reutiliza la existente). Si el conjunto está
    /// lleno, recicla la entrada más antigua.
    pub fn assign(&mut self, name: &str) -> Ipv4Addr {
        if let Some(&i) = self.by_name.get(name) {
            return Self::ip_of(i);
        }
        let i = self.next;
        self.next = (self.next + 1) % self.capacity;
        if let Some(old) = self.by_index.remove(&i) {
            self.by_name.remove(&old);
        }
        self.by_index.insert(i, name.to_string());
        self.by_name.insert(name.to_string(), i);
        Self::ip_of(i)
    }

    /// Nombre asociado a una IP ficticia.
    pub fn lookup(&self, ip: Ipv4Addr) -> Option<&str> {
        if !Self::in_range(ip) {
            return None;
        }
        let i = u32::from(ip).checked_sub(FAKE_BASE + 1)?;
        self.by_index.get(&i).map(String::as_str)
    }

    /// Entradas en uso.
    pub fn len(&self) -> usize {
        self.by_index.len()
    }

    /// `true` si está vacío.
    pub fn is_empty(&self) -> bool {
        self.by_index.is_empty()
    }
}

/// Resolvedor virtual: contesta una consulta sin salir del dispositivo.
///
/// Devuelve la respuesta, o `None` si el mensaje debe descartarse (no es una
/// consulta o es ilegible).
pub fn answer_virtual(query: &[u8], pool: &mut FakeIpPool) -> Option<Vec<u8>> {
    let h = parse_header(query).ok()?;
    if h.is_response() {
        return None;
    }
    if h.opcode() != 0 {
        return build_response(query, None, RCODE_NOTIMP, None);
    }
    let q = match parse_question(query) {
        Ok(q) => q,
        Err(_) => return build_response(query, None, RCODE_FORMERR, None),
    };
    if q.qclass != CLASS_IN {
        return build_response(query, Some(&q), RCODE_NOTIMP, None);
    }
    let Some(name) = normalize_hostname(&q.name) else {
        return build_response(query, Some(&q), RCODE_REFUSED, None);
    };
    match q.qtype {
        TYPE_A => {
            let ip = pool.assign(&name);
            build_response(query, Some(&q), RCODE_NOERROR, Some(ip))
        }
        // AAAA y cualquier otro tipo: NOERROR sin respuestas.
        _ => build_response(query, Some(&q), RCODE_NOERROR, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_answer(resp: &[u8]) -> Option<Ipv4Addr> {
        let h = parse_header(resp).ok()?;
        if h.ancount != 1 {
            return None;
        }
        let q = parse_question(resp).ok()?;
        let rr = resp.get(q.end..q.end + 16)?;
        assert_eq!(&rr[..2], &[0xc0, 0x0c]);
        assert_eq!(u16::from_be_bytes([rr[2], rr[3]]), TYPE_A);
        Some(Ipv4Addr::new(rr[12], rr[13], rr[14], rr[15]))
    }

    #[test]
    fn a_query_gets_fake_ip_and_is_stable() {
        let mut pool = FakeIpPool::new(100);
        let q = build_query(0x1234, "Example.COM", TYPE_A);
        let r = answer_virtual(&q, &mut pool).unwrap();
        let h = parse_header(&r).unwrap();
        assert_eq!(h.id, 0x1234);
        assert!(h.is_response());
        assert_eq!(h.rcode(), RCODE_NOERROR);
        let ip = a_answer(&r).unwrap();
        assert!(FakeIpPool::in_range(ip));
        assert_eq!(pool.lookup(ip), Some("example.com"));
        let r2 = answer_virtual(&build_query(7, "example.com", TYPE_A), &mut pool).unwrap();
        assert_eq!(a_answer(&r2), Some(ip));
        assert!(is_valid_answer(&r, 0x1234, "example.com", TYPE_A));
        assert!(!is_valid_answer(&r, 0x1235, "example.com", TYPE_A));
        assert!(!is_valid_answer(&q, 0x1234, "example.com", TYPE_A));
    }

    #[test]
    fn aaaa_is_noerror_without_answers() {
        let mut pool = FakeIpPool::new(100);
        let r = answer_virtual(&build_query(9, "example.com", TYPE_AAAA), &mut pool).unwrap();
        let h = parse_header(&r).unwrap();
        assert_eq!(h.rcode(), RCODE_NOERROR);
        assert_eq!(h.ancount, 0);
        assert_eq!(h.qdcount, 1);
        assert!(pool.is_empty());
        // Otros tipos (HTTPS = 65) tampoco reciben respuesta.
        let r = answer_virtual(&build_query(9, "example.com", 65), &mut pool).unwrap();
        assert_eq!(parse_header(&r).unwrap().ancount, 0);
    }

    #[test]
    fn malformed_and_odd_queries() {
        let mut pool = FakeIpPool::new(10);
        assert_eq!(answer_virtual(&[1, 2, 3], &mut pool), None);
        // Respuesta (QR=1): se descarta.
        let mut q = build_query(1, "a.b", TYPE_A);
        q[2] |= 0x80;
        assert_eq!(answer_virtual(&q, &mut pool), None);
        // Puntero de compresión en la pregunta: FORMERR.
        let mut q = build_query(1, "a.b", TYPE_A);
        q[12] = 0xc0;
        let r = answer_virtual(&q, &mut pool).unwrap();
        assert_eq!(parse_header(&r).unwrap().rcode(), RCODE_FORMERR);
        // Nombre inválido: REFUSED.
        let r = answer_virtual(&build_query(1, "-x.com", TYPE_A), &mut pool).unwrap();
        assert_eq!(parse_header(&r).unwrap().rcode(), RCODE_REFUSED);
        // Clase CH: NOTIMP.
        let mut q = build_query(1, "a.b", TYPE_A);
        let n = q.len();
        q[n - 1] = 3;
        let r = answer_virtual(&q, &mut pool).unwrap();
        assert_eq!(parse_header(&r).unwrap().rcode(), RCODE_NOTIMP);
        // Opcode distinto de QUERY: NOTIMP.
        let mut q = build_query(1, "a.b", TYPE_A);
        q[2] |= 0x10;
        let r = answer_virtual(&q, &mut pool).unwrap();
        assert_eq!(parse_header(&r).unwrap().rcode(), RCODE_NOTIMP);
        assert!(pool.is_empty());
    }

    #[test]
    fn pool_is_bounded_and_recycles_oldest() {
        let mut pool = FakeIpPool::new(3);
        let a = pool.assign("a.test");
        let b = pool.assign("b.test");
        let c = pool.assign("c.test");
        assert_eq!(pool.len(), 3);
        let d = pool.assign("d.test");
        assert_eq!(d, a);
        assert_eq!(pool.len(), 3);
        assert_eq!(pool.lookup(a), Some("d.test"));
        assert_eq!(pool.lookup(b), Some("b.test"));
        assert_eq!(pool.lookup(c), Some("c.test"));
        assert_eq!(pool.assign("b.test"), b);
        assert_eq!(pool.lookup("198.18.200.1".parse().unwrap()), None);
        assert_eq!(pool.lookup("10.0.0.1".parse().unwrap()), None);
        assert!(FakeIpPool::in_range("198.19.255.255".parse().unwrap()));
        assert!(!FakeIpPool::in_range("198.20.0.1".parse().unwrap()));
        assert!(!FakeIpPool::in_range("198.17.255.255".parse().unwrap()));
    }

    #[test]
    fn never_panics_on_garbage() {
        let mut x: u32 = 12345;
        let mut pool = FakeIpPool::new(8);
        for len in 0..300usize {
            let msg: Vec<u8> = (0..len)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect();
            let _ = answer_virtual(&msg, &mut pool);
            let _ = is_valid_answer(&msg, 1, "a", 1);
        }
    }
}
