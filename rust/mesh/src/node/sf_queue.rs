// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Cola de almacenamiento y reenvío con los límites de §6: perfil (32 MiB),
//! por vecino (2 MiB) y cuota de consentimiento. Lo propio tiene prioridad: para
//! hacer sitio a un sobre propio se expulsan primero los ajenos que antes caducan;
//! nunca al revés.

use super::config::MeshConfig;
use super::records::QueueItem;
use hashlink::LinkedHashMap;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    Accepted,
    QueueFull,
    NeighbourFull,
    QuotaExceeded,
}

#[derive(Debug, Default)]
pub(crate) struct StoreForwardQueue {
    items: LinkedHashMap<String, QueueItem>,
    per_neighbour: HashMap<String, i64>,
    total_bytes: i64,
    relay_bytes: i64,
}

impl StoreForwardQueue {
    pub fn can_accept_relay(
        &self,
        size: i64,
        neighbour: &str,
        cfg: &MeshConfig,
        quota: i64,
    ) -> Admission {
        if self.total_bytes + size > cfg.profile_queue_bytes {
            return Admission::QueueFull;
        }
        if self.relay_bytes + size > quota {
            return Admission::QuotaExceeded;
        }
        if self.per_neighbour.get(neighbour).copied().unwrap_or(0) + size
            > cfg.neighbour_queue_bytes
        {
            return Admission::NeighbourFull;
        }
        Admission::Accepted
    }

    /// Admite el elemento; los ajenos expulsados para hacer sitio se añaden a `evicted`.
    pub fn admit(
        &mut self,
        item: QueueItem,
        cfg: &MeshConfig,
        quota: i64,
        evicted: &mut Vec<QueueItem>,
    ) -> Admission {
        let size = item.size();
        if !item.is_own() {
            let a = self.can_accept_relay(size, &item.neighbour, cfg, quota);
            if a != Admission::Accepted {
                return a;
            }
        } else if self.total_bytes + size > cfg.profile_queue_bytes {
            let own_bytes = self.total_bytes - self.relay_bytes;
            if own_bytes + size > cfg.profile_queue_bytes {
                return Admission::QueueFull;
            }
            let mut relays: Vec<(String, i64)> = self
                .items
                .values()
                .filter(|q| !q.is_own())
                .map(|q| (q.envelope.id_hex(), q.envelope.expires_at))
                .collect();
            relays.sort_by_key(|r| r.1);
            for (id, _) in relays {
                if self.total_bytes + size <= cfg.profile_queue_bytes {
                    break;
                }
                if let Some(v) = self.remove(&id) {
                    evicted.push(v);
                }
            }
        }
        self.put(item);
        Admission::Accepted
    }

    /// `put`: sustituye conservando la posición, o añade al final.
    pub fn put(&mut self, item: QueueItem) {
        let key = item.envelope.id_hex();
        if let Some(old) = self.items.replace(key.clone(), item) {
            Self::account(
                &mut self.total_bytes,
                &mut self.relay_bytes,
                &mut self.per_neighbour,
                &old,
                -1,
            );
        }
        if let Some(new) = self.items.get(&key) {
            Self::account(
                &mut self.total_bytes,
                &mut self.relay_bytes,
                &mut self.per_neighbour,
                new,
                1,
            );
        }
    }

    pub fn get(&self, id_hex: &str) -> Option<&QueueItem> {
        self.items.get(id_hex)
    }

    pub fn get_mut(&mut self, id_hex: &str) -> Option<&mut QueueItem> {
        self.items.get_mut(id_hex)
    }

    pub fn remove(&mut self, id_hex: &str) -> Option<QueueItem> {
        let q = self.items.remove(id_hex)?;
        Self::account(
            &mut self.total_bytes,
            &mut self.relay_bytes,
            &mut self.per_neighbour,
            &q,
            -1,
        );
        Some(q)
    }

    /// Instantánea de los IDs en orden de inserción (`all()` de meshcore).
    pub fn ids(&self) -> Vec<String> {
        self.items.keys().cloned().collect()
    }

    pub fn values(&self) -> impl Iterator<Item = &QueueItem> {
        self.items.values()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut QueueItem> {
        self.items.values_mut()
    }

    pub fn total_bytes(&self) -> i64 {
        self.total_bytes
    }

    pub fn relay_bytes(&self) -> i64 {
        self.relay_bytes
    }

    fn account(
        total: &mut i64,
        relay: &mut i64,
        per: &mut HashMap<String, i64>,
        q: &QueueItem,
        sign: i64,
    ) {
        let s = sign * q.size();
        *total += s;
        if !q.is_own() {
            *relay += s;
            let v = per.get(&q.neighbour).copied().unwrap_or(0) + s;
            if v <= 0 {
                per.remove(&q.neighbour);
            } else {
                per.insert(q.neighbour.clone(), v);
            }
        }
    }
}
