//! Órdenes para el anfitrión Java, acumuladas durante una llamada y devueltas
//! como resultado (nunca se llama a Java mientras se aplica un mensaje).
//!
//! ```text
//! órdenes = "UBC1" n:u32 orden*
//! orden   = 1 n:u32 lote[n]                    (aplicar parches)
//!         | 2 id:u64 fuente:cadena args:bytes   (suscribir)
//!         | 3 id:u64                            (retirar suscripción)
//!         | 4 mensaje:cadena                    (composición rechazada)
//!         | 5 tema:u8 escala:f32 dirección:u8   (aspecto de la ventana)
//!         | 6 id:u64 destino:cadena args:bytes  (orden de una sola vez)
//!         | 7 activo:u8                         (la app atiende «atrás»)
//!         | 8                                   (volver a colocar sin parches)
//! ```
//!
//! Lo decodifica `apps/uihost/.../Commands.java`.

use std::cell::RefCell;
use std::rc::Rc;

use unbound_ui::{Appearance, HostSink};

pub const MAGIC: &[u8; 4] = b"UBC1";

#[derive(Default)]
struct Buf {
    count: u32,
    bytes: Vec<u8>,
    appearance: Appearance,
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

    /// Último aspecto pedido por la app (para la dirección del diseño).
    pub fn appearance(&self) -> Appearance {
        self.0.borrow().appearance
    }

    /// La colocación cambió sin parches (la app desplazó una lista): el
    /// anfitrión debe pedir otra pasada.
    pub fn relayout(&self) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(8);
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

    fn call(&mut self, id: u64, target: &str, args: &[u8]) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(6);
        b.bytes.extend_from_slice(&id.to_le_bytes());
        put_bytes(&mut b.bytes, target.as_bytes());
        put_bytes(&mut b.bytes, args);
    }

    fn back_handler(&mut self, enabled: bool) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(7);
        b.bytes.push(u8::from(enabled));
    }

    fn appearance(&mut self, a: Appearance) {
        let mut b = self.0.borrow_mut();
        b.count += 1;
        b.bytes.push(5);
        b.bytes.extend_from_slice(&a.encode());
        b.appearance = a;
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
        s.appearance(unbound_ui::Appearance {
            theme: unbound_ui::ThemeMode::Dark,
            text_scale: 1.25,
            direction: unbound_ui::DirectionMode::Rtl,
        });
        let got = q.take().unwrap();
        let mut want = b"UBC1".to_vec();
        want.extend_from_slice(&5u32.to_le_bytes());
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
        want.push(5);
        want.push(2);
        want.extend_from_slice(&1.25f32.to_le_bytes());
        want.push(2);
        assert_eq!(got, want);
        assert_eq!(q.appearance().direction, unbound_ui::DirectionMode::Rtl);
        assert_eq!(q.take(), None, "se vacía al tomarla");
    }

    #[test]
    fn back_and_relayout_are_one_byte_commands() {
        let q = CommandQueue::new();
        let mut s = q.sink();
        s.back_handler(true);
        q.relayout();
        s.back_handler(false);
        let mut want = b"UBC1".to_vec();
        want.extend_from_slice(&3u32.to_le_bytes());
        want.extend_from_slice(&[7, 1, 8, 7, 0]);
        assert_eq!(q.take().unwrap(), want);
    }

    #[test]
    fn a_call_is_one_command_with_its_id_target_and_args() {
        let q = CommandQueue::new();
        let mut s = q.sink();
        s.call(7, "unbound.tunnel.setMode", &[1]);
        let mut want = b"UBC1".to_vec();
        want.extend_from_slice(&1u32.to_le_bytes());
        want.push(6);
        want.extend_from_slice(&7u64.to_le_bytes());
        want.extend_from_slice(&22u32.to_le_bytes());
        want.extend_from_slice(b"unbound.tunnel.setMode");
        want.extend_from_slice(&1u32.to_le_bytes());
        want.push(1);
        assert_eq!(q.take().unwrap(), want);
    }
}
