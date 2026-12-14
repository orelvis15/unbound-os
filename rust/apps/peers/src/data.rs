//! Datos sintéticos de APP-3, idénticos a
//! `tests/reference/peers-compose/.../Peers.kt`: 10 000 pares con nombre,
//! vista previa, hora y mensajes sin leer deterministas. Nada sale del
//! dispositivo; sirven para medir la lista.

use std::collections::HashMap;

/// Pares iniciales.
pub const INITIAL: u32 = 10_000;

const FIRST: [&str; 23] = [
    "Ana", "Bruno", "Carmen", "Darío", "Elena", "Fidel", "Gloria", "Héctor", "Irene", "Jorge",
    "Karla", "Luis", "Marta", "Néstor", "Olga", "Pablo", "Raquel", "Sergio", "Tania", "Ulises",
    "Vilma", "Yoel", "Zoe",
];
const LAST: [&str; 21] = [
    "Acosta",
    "Báez",
    "Castro",
    "Díaz",
    "Espinosa",
    "Fuentes",
    "García",
    "Hernández",
    "Iglesias",
    "Jiménez",
    "López",
    "Martínez",
    "Núñez",
    "Ortiz",
    "Pérez",
    "Quintana",
    "Rodríguez",
    "Suárez",
    "Torres",
    "Valdés",
    "Zayas",
];
const PREVIEW: [&str; 17] = [
    "¿Nos vemos mañana?",
    "Ya llegué",
    "Te mando la foto luego",
    "Sin cobertura, escribo después",
    "Recibido",
    "¿Tienes señal ahí?",
    "Gracias",
    "Voy en camino",
    "Avísame cuando puedas",
    "Perfecto",
    "Mañana sin falta",
    "¿Qué tal todo?",
    "Listo",
    "Un abrazo",
    "Nos vemos en el parque",
    "¿Sabes algo de Luis?",
    "Todo bien por aquí",
];

pub fn name(id: u32) -> String {
    if id >= INITIAL {
        format!("Par nuevo {}", id - INITIAL + 1)
    } else {
        let f = FIRST[(id as usize) % FIRST.len()];
        let l = LAST[(id as usize / FIRST.len()) % LAST.len()];
        format!("{f} {l}")
    }
}

/// Iniciales: primera letra de las dos primeras palabras, en mayúscula.
pub fn initials(id: u32) -> String {
    name(id)
        .split(' ')
        .take(2)
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

pub fn preview(id: u32) -> &'static str {
    PREVIEW[(id as usize * 7) % PREVIEW.len()]
}

/// Hora `HH:MM` con cifras latinas en cualquier idioma.
pub fn time(id: u32) -> String {
    let m = (id as u64 * 37) % 1440;
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn base_unread(id: u32) -> u32 {
    if id < INITIAL && id.is_multiple_of(5) {
        id % 9 + 1
    } else {
        0
    }
}

/// Par que recibe el mensaje número `n` (solo entre los iniciales).
pub fn arrival(n: u32) -> u32 {
    ((n as u64 * 7919 + 5003) % INITIAL as u64) as u32
}

/// Operación del registro: llega un mensaje.
pub const ARRIVAL: i32 = -1;
/// Operación del registro: par nuevo arriba.
pub const NEW: i32 = -2;

/// Lista como registro de operaciones: [`ARRIVAL`], [`NEW`] o un id ≥ 0
/// (leído). Repetir el registro da el mismo orden, así que basta guardarlo.
#[derive(Clone, Debug)]
pub struct PeerList {
    log: Vec<i32>,
    order: Vec<u32>,
    unread: HashMap<u32, u32>,
}

/// Lista inicial: los 10 000 pares sin operaciones (no una lista vacía).
impl Default for PeerList {
    fn default() -> Self {
        PeerList::new(Vec::new())
    }
}

impl PeerList {
    pub fn new(log: Vec<i32>) -> PeerList {
        let mut order: Vec<u32> = (0..INITIAL).collect();
        let mut unread = HashMap::new();
        let (mut arrivals, mut added) = (0u32, 0u32);
        for &op in &log {
            match op {
                ARRIVAL => {
                    let id = arrival(arrivals);
                    arrivals += 1;
                    if let Some(at) = order.iter().position(|&x| x == id) {
                        order.remove(at);
                    }
                    order.insert(0, id);
                    let u = unread.get(&id).copied().unwrap_or_else(|| base_unread(id));
                    unread.insert(id, u + 1);
                }
                NEW => {
                    order.insert(0, INITIAL + added);
                    added += 1;
                }
                id if id >= 0 => {
                    unread.insert(id as u32, 0);
                }
                _ => {}
            }
        }
        PeerList { log, order, unread }
    }

    pub fn log(&self) -> &[i32] {
        &self.log
    }

    pub fn order(&self) -> &[u32] {
        &self.order
    }

    pub fn unread(&self, id: u32) -> u32 {
        self.unread
            .get(&id)
            .copied()
            .unwrap_or_else(|| base_unread(id))
    }

    /// Lista con una operación más. Reconstruir es O(n · operaciones), como
    /// la referencia; con decenas de operaciones no se nota.
    pub fn with(&self, op: i32) -> PeerList {
        let mut log = self.log.clone();
        log.push(op);
        PeerList::new(log)
    }

    /// Registro en bytes: `[1, n:u32 LE, op:i32 LE * n]`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(5 + 4 * self.log.len());
        out.push(1);
        out.extend_from_slice(&(self.log.len() as u32).to_le_bytes());
        for op in &self.log {
            out.extend_from_slice(&op.to_le_bytes());
        }
        out
    }

    pub fn decode(b: &[u8]) -> Option<PeerList> {
        let (&version, rest) = b.split_first()?;
        if version != 1 || rest.len() < 4 {
            return None;
        }
        let n = u32::from_le_bytes(rest[..4].try_into().ok()?) as usize;
        let body = &rest[4..];
        if body.len() != n.checked_mul(4)? {
            return None;
        }
        let log = body
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| i32::from_le_bytes(*c))
            .filter(|&op| op >= NEW)
            .collect();
        Some(PeerList::new(log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_list_has_every_peer() {
        assert_eq!(PeerList::default().order().len(), INITIAL as usize);
    }

    #[test]
    fn data_matches_the_reference() {
        assert_eq!(name(0), "Ana Acosta");
        assert_eq!(name(24), "Bruno Báez");
        assert_eq!(
            name(9999),
            format!("{} {}", FIRST[9999 % 23], LAST[(9999 / 23) % 21])
        );
        assert_eq!(name(INITIAL + 2), "Par nuevo 3");
        assert_eq!(initials(3), "DA");
        assert_eq!(initials(INITIAL), "PN");
        assert_eq!(initials(13), "NA");
        assert_eq!(time(0), "00:00");
        assert_eq!(time(40), "00:40");
        assert_eq!(time(39), "00:03");
        assert_eq!(base_unread(10), 2);
        assert_eq!(base_unread(11), 0);
        assert_eq!(arrival(0), 5003);
        assert_eq!(arrival(1), (7919 + 5003) % 10_000);
    }

    #[test]
    fn log_replays_to_the_same_order() {
        let l = PeerList::default()
            .with(ARRIVAL)
            .with(NEW)
            .with(ARRIVAL)
            .with(5003);
        assert_eq!(l.order()[0], arrival(1));
        assert_eq!(l.order()[1], INITIAL);
        assert_eq!(l.order()[2], 5003);
        assert_eq!(l.order().len(), INITIAL as usize + 1);
        assert_eq!(l.unread(5003), 0);
        assert_eq!(l.unread(arrival(1)), base_unread(arrival(1)) + 1);
        let back = PeerList::decode(&l.encode()).expect("decodifica");
        assert_eq!(back.order(), l.order());
        assert_eq!(back.log(), l.log());
    }

    #[test]
    fn rejects_damaged_logs() {
        assert!(PeerList::decode(&[]).is_none());
        assert!(PeerList::decode(&[2, 0, 0, 0, 0]).is_none());
        assert!(PeerList::decode(&[1, 2, 0, 0, 0, 1, 0, 0, 0]).is_none());
        assert!(PeerList::decode(&[1, 0, 0, 0, 0]).is_some());
    }
}
