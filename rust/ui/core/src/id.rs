//! Identificadores generacionales y arena de nodos.
//!
//! Un `NodeId` combina la posición en la arena y su generación. Al borrar un
//! nodo la posición se reutiliza con otra generación, así que un evento que
//! llega tarde con el identificador viejo no puede activar el control nuevo
//! que ocupa el mismo hueco (§21.2.3 de la Parte II, R-01).

/// Identificador estable de un nodo retenido mientras exista.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct NodeId {
    pub index: u32,
    pub generation: u32,
}

impl NodeId {
    /// La raíz: el contenedor del anfitrión. Existe siempre.
    pub const ROOT: NodeId = NodeId {
        index: 0,
        generation: 0,
    };

    /// Representación compacta para la frontera con el anfitrión.
    pub fn to_u64(self) -> u64 {
        (u64::from(self.generation) << 32) | u64::from(self.index)
    }

    pub fn from_u64(v: u64) -> NodeId {
        NodeId {
            index: v as u32,
            generation: (v >> 32) as u32,
        }
    }
}

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// Arena con reutilización de huecos y generaciones crecientes.
pub(crate) struct Arena<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    live: usize,
}

impl<T> Arena<T> {
    pub(crate) fn new() -> Self {
        Arena {
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }

    pub(crate) fn insert(&mut self, value: T) -> NodeId {
        self.live += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            return NodeId {
                index,
                generation: slot.generation,
            };
        }
        let index = u32::try_from(self.slots.len()).expect("más de 2^32 nodos");
        self.slots.push(Slot {
            generation: 0,
            value: Some(value),
        });
        NodeId {
            index,
            generation: 0,
        }
    }

    /// Huecos reservados (vivos y libres): la memoria de la arena.
    pub(crate) fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn get(&self, id: NodeId) -> Option<&T> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.value.as_ref()
    }

    pub(crate) fn get_mut(&mut self, id: NodeId) -> Option<&mut T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.value.as_mut()
    }

    /// Retira el valor y deja el hueco con la generación siguiente.
    pub(crate) fn remove(&mut self, id: NodeId) -> Option<T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        let value = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.index);
        self.live -= 1;
        Some(value)
    }

    pub(crate) fn len(&self) -> usize {
        self.live
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reused_slot_gets_a_new_generation() {
        let mut a = Arena::new();
        let x = a.insert("x");
        assert_eq!(a.remove(x), Some("x"));
        let y = a.insert("y");
        assert_eq!(x.index, y.index);
        assert_ne!(x, y);
        assert_eq!(
            a.get(x),
            None,
            "el identificador viejo no ve el valor nuevo"
        );
        assert_eq!(a.get(y), Some(&"y"));
        assert_eq!(a.remove(x), None);
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn u64_round_trip() {
        let id = NodeId {
            index: 7,
            generation: 0xdead_beef,
        };
        assert_eq!(NodeId::from_u64(id.to_u64()), id);
    }
}
