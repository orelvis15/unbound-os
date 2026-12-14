// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Red en memoria determinista para pruebas y simulaciones: los nodos se conectan
//! y desconectan a voluntad, las tramas se entregan en orden FIFO al llamar a
//! `pump()` y se pueden perder o duplicar con una semilla fija. Reproduce el orden
//! de `InMemoryNetwork` de meshcore (incluido el de sus `HashSet` y su `Random`).

use super::{Link, Transport, TransportListener};
use crate::util::java::{JavaRandom, JavaStringHashMap};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

enum Task {
    Up {
        node: String,
        peer: String,
    },
    Down {
        node: String,
        peer: String,
    },
    Receive {
        dst: String,
        from: String,
        frame: Vec<u8>,
    },
}

#[derive(Default)]
struct Node {
    peers: JavaStringHashMap<()>,
    listener: Option<Arc<dyn TransportListener>>,
}

struct Inner {
    nodes: HashMap<String, Node>,
    queue: VecDeque<Task>,
    rnd: JavaRandom,
    drop_rate: f64,
    duplicate_rate: f64,
    delivered: i64,
    dropped: i64,
}

/// Red en memoria (`InMemoryNetwork`).
#[derive(Clone)]
pub struct InMemoryNetwork {
    inner: Arc<Mutex<Inner>>,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    fn node(&self, name: &str) -> &Node {
        self.nodes
            .get(name)
            .unwrap_or_else(|| panic!("nodo desconocido {name}"))
    }

    fn node_mut(&mut self, name: &str) -> &mut Node {
        self.nodes
            .get_mut(name)
            .unwrap_or_else(|| panic!("nodo desconocido {name}"))
    }
}

impl InMemoryNetwork {
    pub fn new(seed: i64) -> Self {
        InMemoryNetwork {
            inner: Arc::new(Mutex::new(Inner {
                nodes: HashMap::new(),
                queue: VecDeque::new(),
                rnd: JavaRandom::new(seed),
                drop_rate: 0.0,
                duplicate_rate: 0.0,
                delivered: 0,
                dropped: 0,
            })),
        }
    }

    pub fn with_loss(self, drop_rate: f64, duplicate_rate: f64) -> Self {
        {
            let mut g = lock(&self.inner);
            g.drop_rate = drop_rate;
            g.duplicate_rate = duplicate_rate;
        }
        self
    }

    /// Transporte del nodo `name` (se crea la primera vez).
    pub fn transport(&self, name: &str) -> Arc<dyn Transport> {
        lock(&self.inner).nodes.entry(name.to_string()).or_default();
        Arc::new(MemTransport {
            net: self.inner.clone(),
            name: name.to_string(),
        })
    }

    pub fn connect(&self, a: &str, b: &str) {
        let mut g = lock(&self.inner);
        g.node(a);
        g.node(b);
        if g.node(a).peers.contains_key(b) {
            return;
        }
        g.node_mut(a).peers.insert(b.to_string(), ());
        g.node_mut(b).peers.insert(a.to_string(), ());
        g.queue.push_back(Task::Up {
            node: a.to_string(),
            peer: b.to_string(),
        });
        g.queue.push_back(Task::Up {
            node: b.to_string(),
            peer: a.to_string(),
        });
    }

    pub fn disconnect(&self, a: &str, b: &str) {
        let mut g = lock(&self.inner);
        g.node(a);
        g.node(b);
        if g.node_mut(a).peers.remove(b).is_none() {
            return;
        }
        g.node_mut(b).peers.remove(a);
        g.queue.push_back(Task::Down {
            node: a.to_string(),
            peer: b.to_string(),
        });
        g.queue.push_back(Task::Down {
            node: b.to_string(),
            peer: a.to_string(),
        });
    }

    /// Desconecta `a` de todos sus vecinos (en el orden de una copia `HashSet`).
    pub fn isolate(&self, a: &str) {
        let peers = {
            let g = lock(&self.inner);
            JavaStringHashMap::copy_of(&g.node(a).peers).keys()
        };
        for p in peers {
            self.disconnect(a, &p);
        }
    }

    pub fn is_connected(&self, a: &str, b: &str) -> bool {
        lock(&self.inner).node(a).peers.contains_key(b)
    }

    /// Entrega todo lo pendiente (incluido lo que se genere al entregar).
    pub fn pump(&self) -> usize {
        let mut n = 0;
        while n < 1_000_000 {
            let task = lock(&self.inner).queue.pop_front();
            let Some(task) = task else { break };
            self.run(task);
            n += 1;
        }
        n
    }

    pub fn delivered_frames(&self) -> i64 {
        lock(&self.inner).delivered
    }

    pub fn dropped_frames(&self) -> i64 {
        lock(&self.inner).dropped
    }

    fn run(&self, task: Task) {
        match task {
            Task::Up { node, peer } => {
                let listener = {
                    let g = lock(&self.inner);
                    let n = g.node(&node);
                    match &n.listener {
                        Some(l) if n.peers.contains_key(&peer) => l.clone(),
                        _ => return,
                    }
                };
                let link: Arc<dyn Link> = Arc::new(MemLink {
                    net: self.inner.clone(),
                    from: node,
                    to: peer,
                });
                listener.on_link_up(link);
            }
            Task::Down { node, peer } => {
                let listener = lock(&self.inner).node(&node).listener.clone();
                if let Some(l) = listener {
                    l.on_link_down(&peer);
                }
            }
            Task::Receive { dst, from, frame } => {
                let listener = {
                    let mut g = lock(&self.inner);
                    let n = g.node(&dst);
                    let l = match &n.listener {
                        Some(l) if n.peers.contains_key(&from) => l.clone(),
                        _ => return,
                    };
                    g.delivered += 1;
                    l
                };
                listener.on_frame(&from, &frame);
            }
        }
    }
}

struct MemTransport {
    net: Arc<Mutex<Inner>>,
    name: String,
}

impl Transport for MemTransport {
    fn start(&self, listener: Arc<dyn TransportListener>) {
        let mut g = lock(&self.net);
        let peers = {
            let n = g.node_mut(&self.name);
            n.listener = Some(listener);
            n.peers.keys()
        };
        for p in peers {
            g.queue.push_back(Task::Up {
                node: self.name.clone(),
                peer: p,
            });
        }
    }

    fn stop(&self) {
        lock(&self.net).node_mut(&self.name).listener = None;
    }
}

struct MemLink {
    net: Arc<Mutex<Inner>>,
    from: String,
    to: String,
}

impl Link for MemLink {
    fn id(&self) -> String {
        self.to.clone()
    }

    fn max_frame_size(&self) -> i32 {
        509
    }

    fn send(&self, frame: &[u8]) -> bool {
        let mut g = lock(&self.net);
        match g.nodes.get(&self.from) {
            Some(src) if src.peers.contains_key(&self.to) => {}
            _ => return false,
        }
        if g.drop_rate > 0.0 && g.rnd.next_double() < g.drop_rate {
            g.dropped += 1;
            return true;
        }
        g.queue.push_back(Task::Receive {
            dst: self.to.clone(),
            from: self.from.clone(),
            frame: frame.to_vec(),
        });
        if g.duplicate_rate > 0.0 && g.rnd.next_double() < g.duplicate_rate {
            g.queue.push_back(Task::Receive {
                dst: self.to.clone(),
                from: self.from.clone(),
                frame: frame.to_vec(),
            });
        }
        true
    }
}
