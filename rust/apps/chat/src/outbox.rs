//! Bandeja de salida: mensajes enviados y el avance de sus recibos.
//!
//! El transporte es una simulación determinista (la misma que la referencia
//! en Compose): cada mensaje recibe una serie fija de recibos a tiempos fijos
//! desde su envío, con duplicados y fuera de orden según su id. Los estados
//! solo avanzan (`Enviando < Enviado < Entregado < Leído`): un recibo repetido
//! o atrasado no cambia nada. El cursor de recibos se guarda con el mensaje,
//! así que tras reiniciar el proceso cada recibo se aplica una vez y los que
//! vencieron mientras tanto llegan juntos.

/// Estado de entrega de un mensaje, en el orden en que avanza.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum State {
    Sending = 0,
    Sent = 1,
    Delivered = 2,
    Read = 3,
}

impl State {
    fn from_u8(v: u8) -> Option<State> {
        Some(match v {
            0 => State::Sending,
            1 => State::Sent,
            2 => State::Delivered,
            3 => State::Read,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            State::Sending => "Enviando",
            State::Sent => "Enviado",
            State::Delivered => "Entregado",
            State::Read => "Leído",
        }
    }
}

/// Recibos que manda el transporte simulado para el mensaje `id`: (ms desde
/// el envío, estado). Uno de cada tres repite «Entregado»; otro de cada tres
/// recibe «Leído» antes que «Entregado».
pub fn receipts(id: u32) -> &'static [(u64, State)] {
    const PLAIN: &[(u64, State)] = &[
        (400, State::Sent),
        (900, State::Delivered),
        (1500, State::Read),
    ];
    const DUPLICATE: &[(u64, State)] = &[
        (400, State::Sent),
        (900, State::Delivered),
        (1000, State::Delivered),
        (1500, State::Read),
    ];
    const OUT_OF_ORDER: &[(u64, State)] = &[
        (400, State::Sent),
        (900, State::Read),
        (1200, State::Delivered),
    ];
    match id % 3 {
        1 => DUPLICATE,
        2 => OUT_OF_ORDER,
        _ => PLAIN,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: u32,
    pub text: String,
    /// Momento del envío, en ms desde la época Unix.
    pub sent_ms: u64,
    pub state: State,
    /// Índice del siguiente recibo de [`receipts`] que falta por llegar.
    pub next_receipt: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outbox {
    next_id: u32,
    messages: Vec<Message>,
}

/// Recibo pendiente más próximo.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub at_ms: u64,
    pub id: u32,
    pub index: u8,
}

const MAGIC: &[u8; 4] = b"UCH1";

impl Outbox {
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Añade un mensaje nuevo y devuelve su id.
    pub fn send(&mut self, text: String, now_ms: u64) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.messages.push(Message {
            id,
            text,
            sent_ms: now_ms,
            state: State::Sending,
            next_receipt: 0,
        });
        id
    }

    /// Aplica el recibo `index` del mensaje `id`. Solo cuenta si es el
    /// siguiente que falta (un recibo ya aplicado se ignora) y el estado nunca
    /// retrocede. Devuelve si cambió algo que haya que guardar.
    pub fn receipt(&mut self, id: u32, index: u8) -> bool {
        let Some(m) = self.messages.iter_mut().find(|m| m.id == id) else {
            return false;
        };
        let list = receipts(id);
        if index != m.next_receipt || usize::from(index) >= list.len() {
            return false;
        }
        m.next_receipt += 1;
        m.state = m.state.max(list[usize::from(index)].1);
        true
    }

    /// El recibo pendiente que vence antes (el de menor id si empatan).
    pub fn next_due(&self) -> Option<Due> {
        self.messages
            .iter()
            .filter_map(|m| {
                let (after, _) = receipts(m.id).get(usize::from(m.next_receipt))?;
                Some(Due {
                    at_ms: m.sent_ms.saturating_add(*after),
                    id: m.id,
                    index: m.next_receipt,
                })
            })
            .min_by_key(|d| (d.at_ms, d.id))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = Vec::with_capacity(16 + self.messages.len() * 32);
        w.extend_from_slice(MAGIC);
        w.extend_from_slice(&self.next_id.to_le_bytes());
        w.extend_from_slice(&(self.messages.len() as u32).to_le_bytes());
        for m in &self.messages {
            w.extend_from_slice(&m.id.to_le_bytes());
            w.extend_from_slice(&m.sent_ms.to_le_bytes());
            w.push(m.state as u8);
            w.push(m.next_receipt);
            w.extend_from_slice(&(m.text.len() as u32).to_le_bytes());
            w.extend_from_slice(m.text.as_bytes());
        }
        w
    }

    /// `None` si los bytes no son una bandeja válida (incluidos estados o
    /// cursores imposibles e ids repetidos).
    pub fn decode(b: &[u8]) -> Option<Outbox> {
        let mut r = Reader { b, i: 0 };
        if r.take(4)? != MAGIC {
            return None;
        }
        let next_id = r.u32()?;
        let n = r.u32()? as usize;
        let mut messages = Vec::with_capacity(n.min(4096));
        for _ in 0..n {
            let id = r.u32()?;
            let sent_ms = r.u64()?;
            let state = State::from_u8(r.u8()?)?;
            let next_receipt = r.u8()?;
            let len = r.u32()? as usize;
            let text = String::from_utf8(r.take(len)?.to_vec()).ok()?;
            if id >= next_id
                || usize::from(next_receipt) > receipts(id).len()
                || messages.iter().any(|m: &Message| m.id == id)
            {
                return None;
            }
            messages.push(Message {
                id,
                text,
                sent_ms,
                state,
                next_receipt,
            });
        }
        (r.i == b.len()).then_some(Outbox { next_id, messages })
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.i.checked_add(n)?;
        let s = self.b.get(self.i..end)?;
        self.i = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aplica en orden todos los recibos que vencen hasta `now`.
    fn run_until(o: &mut Outbox, now: u64) -> usize {
        let mut n = 0;
        while let Some(d) = o.next_due().filter(|d| d.at_ms <= now) {
            assert!(o.receipt(d.id, d.index));
            n += 1;
        }
        n
    }

    #[test]
    fn every_message_ends_read_whatever_the_receipt_order() {
        let mut o = Outbox::default();
        for i in 0..6 {
            o.send(format!("m{i}"), 1000 + i * 10);
        }
        run_until(&mut o, 100_000);
        assert!(o.messages().iter().all(|m| m.state == State::Read));
        assert_eq!(o.next_due(), None);
    }

    #[test]
    fn states_never_go_back() {
        let mut o = Outbox::default();
        o.send("a".into(), 0);
        o.send("b".into(), 0);
        o.send("c".into(), 0); // id 2: «Leído» antes que «Entregado»
        run_until(&mut o, 900);
        assert_eq!(o.messages()[2].state, State::Read);
        // El «Entregado» atrasado llega después y no lo baja.
        run_until(&mut o, 1200);
        assert_eq!(o.messages()[2].state, State::Read);
        // id 1: «Entregado» dos veces; la segunda no cambia el estado.
        assert_eq!(o.messages()[1].state, State::Delivered);
        assert_eq!(o.messages()[1].next_receipt, 3);
    }

    #[test]
    fn a_receipt_applies_once() {
        let mut o = Outbox::default();
        let id = o.send("hola".into(), 0);
        assert!(o.receipt(id, 0));
        assert!(!o.receipt(id, 0), "repetido");
        assert!(!o.receipt(id, 2), "adelantado");
        assert!(!o.receipt(99, 0), "mensaje desconocido");
        assert_eq!(o.messages()[0].state, State::Sent);
    }

    #[test]
    fn receipts_due_while_stopped_arrive_together_after_a_restart() {
        let mut o = Outbox::default();
        o.send("hola".into(), 10_000);
        run_until(&mut o, 10_400);
        assert_eq!(o.messages()[0].state, State::Sent);
        // Muere el proceso; vuelve mucho después con lo guardado.
        let mut back = Outbox::decode(&o.encode()).unwrap();
        assert_eq!(run_until(&mut back, 60_000), 2, "solo los que faltaban");
        assert_eq!(back.messages()[0].state, State::Read);
    }

    #[test]
    fn encoding_round_trips_and_rejects_damage() {
        let mut o = Outbox::default();
        o.send("¿Qué tal? 👩‍👩‍👧 مرحبا".into(), 1_765_000_000_000);
        o.send(String::new(), 5);
        run_until(&mut o, 1_765_000_000_950);
        let b = o.encode();
        assert_eq!(Outbox::decode(&b), Some(o.clone()));
        for cut in 0..b.len() {
            assert_eq!(Outbox::decode(&b[..cut]), None, "cortado en {cut}");
        }
        let mut extra = b.clone();
        extra.push(0);
        assert_eq!(Outbox::decode(&extra), None);
        let mut bad_state = b.clone();
        bad_state[4 + 4 + 4 + 4 + 8] = 9;
        assert_eq!(Outbox::decode(&bad_state), None);
    }
}
