// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! IDs de sobre vistos, persistidos por cubos horarios de caducidad (`s.<hora>`)
//! para resistir reinicios (§6: ≥ 65 536 o 24 h). Un ID visto se rechaza como
//! duplicado; el cubo se borra entero una hora después de caducar todo lo que contiene.

use crate::envelope::tokens;
use crate::error::Error;
use crate::store::{PersistentStore, StoreError};
use crate::util::{ByteReader, ByteWriter, hex};
use hashlink::LinkedHashSet;
use std::collections::{BTreeMap, HashMap};

/// Fallo al cargar o guardar: de almacenamiento o de ejecución (como en Java).
#[derive(Debug)]
pub(crate) enum SeenError {
    Store(StoreError),
    Runtime(Error),
}

impl From<StoreError> for SeenError {
    fn from(e: StoreError) -> Self {
        SeenError::Store(e)
    }
}

impl From<Error> for SeenError {
    fn from(e: Error) -> Self {
        SeenError::Runtime(e)
    }
}

#[derive(Debug, Default)]
pub(crate) struct SeenSet {
    max_entries: i64,
    buckets: BTreeMap<i64, LinkedHashSet<String>>,
    index: HashMap<String, i64>,
}

impl SeenSet {
    pub fn new(max_entries: i32) -> Self {
        SeenSet {
            max_entries: i64::from(max_entries),
            buckets: BTreeMap::new(),
            index: HashMap::new(),
        }
    }

    pub fn load(&mut self, store: &dyn PersistentStore) -> Result<(), SeenError> {
        for key in store.list("s.")? {
            let suffix = &key[2..];
            let hour: i64 = suffix
                .parse()
                .map_err(|_| Error::InvalidArgument(format!("For input string: \"{suffix}\"")))?;
            let Some(b) = store.read(&key)? else { continue };
            let mut r = ByteReader::new(&b);
            let mut set = LinkedHashSet::new();
            while r.remaining() >= 16 {
                let id = hex::encode(&r.bytes(16)?);
                if !set.contains(&id) {
                    set.insert(id.clone());
                }
                self.index.insert(id, hour);
            }
            self.buckets.insert(hour, set);
        }
        Ok(())
    }

    pub fn contains(&self, id_hex: &str) -> bool {
        self.index.contains_key(id_hex)
    }

    pub fn add(
        &mut self,
        store: &dyn PersistentStore,
        id_hex: &str,
        expires_at: i64,
    ) -> Result<(), StoreError> {
        if self.index.contains_key(id_hex) {
            return Ok(());
        }
        let hour = tokens::epoch_hour(expires_at);
        let set = self.buckets.entry(hour).or_default();
        if !set.contains(id_hex) {
            set.insert(id_hex.to_string());
        }
        self.index.insert(id_hex.to_string(), hour);
        self.persist(store, hour)?;
        while self.index.len() as i64 > self.max_entries && self.buckets.len() > 1 {
            let first = *self.buckets.keys().next().expect("no vacío");
            self.drop_bucket(store, first)?;
        }
        Ok(())
    }

    pub fn purge(&mut self, store: &dyn PersistentStore, now: i64) -> Result<(), StoreError> {
        let limit = tokens::epoch_hour(now).wrapping_sub(1);
        while let Some(&first) = self.buckets.keys().next() {
            if first >= limit {
                break;
            }
            self.drop_bucket(store, first)?;
        }
        Ok(())
    }

    pub fn size(&self) -> usize {
        self.index.len()
    }

    fn drop_bucket(&mut self, store: &dyn PersistentStore, hour: i64) -> Result<(), StoreError> {
        if let Some(set) = self.buckets.remove(&hour) {
            for id in set.iter() {
                self.index.remove(id);
            }
        }
        store.delete(&format!("s.{hour}"))
    }

    fn persist(&self, store: &dyn PersistentStore, hour: i64) -> Result<(), StoreError> {
        let set = &self.buckets[&hour];
        let mut w = ByteWriter::with_capacity(set.len() * 16);
        for id in set.iter() {
            // Los IDs vienen de hex::encode o de comprobaciones is_hex: siempre válidos.
            let b = hex::decode(id).map_err(|e| StoreError::Other(e.to_string()))?;
            w.bytes(&b);
        }
        store.write(&format!("s.{hour}"), &w.into_vec())
    }
}
