//! Órdenes para el anfitrión Java, acumuladas durante una llamada y devueltas
//! como resultado (nunca se llama a Java mientras se aplica un mensaje).
//!
//! ```text
//! órdenes = "UBC1" n:u32 orden*
//! orden   = 1 n:u32 lote[n]                    (aplicar parches)
//!         | 2 id:u64 fuente:cadena args:bytes   (suscribir)
//!         | 3 id:u64                            (retirar suscripción)
//!         | 4 mensaje:cadena                    (composición rechazada)
//! ```
//!
//! Lo decodifica `apps/uihost/.../Commands.java`.

use std::cell::RefCell;
use std::rc::Rc;

use unbound_ui::HostSink;

pub const MAGIC: &[u8; 4] = b"UBC1";

#[derive(Default)]
struct Buf {
    count: u32,
    bytes: Vec<u8>,
}

/// Cola compartida entre el motor (como [`HostSink`]) y la frontera JNI.
#[derive(Clone, Default)]
pub struct CommandQueue(Rc<RefCell<Buf>>);

impl CommandQueue {
    pub fn new() -> CommandQueue {
        CommandQueue::default()
    }

    /// Devuelve y vacía las órdenes pendientes; `None` si no hay.
    pub fn take(&self) -> Option<Vec<u8>> {
        let mut b = self.0.borrow_mut();
        if b.count == 0 {
            return None;
        }
        let mut out = Vec::with_capacity(8 + b.bytes.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&b.count.to_le_bytes());
        out.append(&mut b.bytes);
        b.count = 0;
        Some(out)
    }

    pub fn compose_error(&self, message: &str) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(4);
        put_bytes(&mut b.bytes, message.as_bytes());
    }

    /// Un [`HostSink`] para el motor que escribe en esta cola.
    pub fn sink(&self) -> Box<dyn HostSink> {
        Box::new(self.clone())
    }
}

fn put_bytes(w: &mut Vec<u8>, b: &[u8]) {
    let n = u32::try_from(b.len()).expect("orden demasiado grande");
    w.extend_from_slice(&n.to_le_bytes());
    w.extend_from_slice(b);
}

impl HostSink for CommandQueue {
    fn apply(&mut self, batch: Vec<u8>) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(1);
        put_bytes(&mut b.bytes, &batch);
    }

    fn subscribe(&mut self, id: u64, source: &str, args: &[u8]) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(2);
        b.bytes.extend_from_slice(&id.to_le_bytes());
        put_bytes(&mut b.bytes, source.as_bytes());
        put_bytes(&mut b.bytes, args);
    }

    fn unsubscribe(&mut self, id: u64) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(3);
        b.bytes.extend_from_slice(&id.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_layout_matches_the_java_decoder() {
        let q = CommandQueue::new();
        assert_eq!(q.take(), None);
        let mut s = q.sink();
        s.subscribe(1, "unbound.tunnel.status", &[9, 8]);
        s.apply(vec![0xaa, 0xbb]);
        s.unsubscribe(1);
        q.compose_error("x");
        let got = q.take().unwrap();
        let mut want = b"UBC1".to_vec();
        want.extend_from_slice(&4u32.to_le_bytes());
        want.push(2);
        want.extend_from_slice(&1u64.to_le_bytes());
        want.extend_from_slice(&21u32.to_le_bytes());
        want.extend_from_slice(b"unbound.tunnel.status");
        want.extend_from_slice(&2u32.to_le_bytes());
        want.extend_from_slice(&[9, 8]);
        want.push(1);
        want.extend_from_slice(&2u32.to_le_bytes());
        want.extend_from_slice(&[0xaa, 0xbb]);
        want.push(3);
        want.extend_from_slice(&1u64.to_le_bytes());
        want.push(4);
        want.extend_from_slice(&1u32.to_le_bytes());
        want.push(b'x');
        assert_eq!(got, want);
        assert_eq!(q.take(), None, "se vacía al tomarla");
    }
}
