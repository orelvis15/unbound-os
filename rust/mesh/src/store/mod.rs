// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Almacén de registros clave → bytes. Cada `write` es atómico: tras un corte de
//! corriente el registro tiene el valor anterior o el nuevo, nunca uno parcial.
//! En Android la implementación debe cifrar los registros con una clave de
//! envoltura del Keystore (el núcleo no conoce el Keystore).
//!
//! Claves: `[a-z0-9._-]{1,120}` sin punto inicial. El formato en disco de
//! [`FileStore`] (un fichero por registro con los bytes tal cual) es el mismo que
//! el de `FileStore` de meshcore: ambas versiones leen lo que escribe la otra.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Error del almacén.
#[derive(Debug)]
pub enum StoreError {
    /// Clave inválida (`IllegalArgumentException` en meshcore).
    InvalidKey(String),
    /// Error de E/S (`IOException`).
    Io(io::Error),
    /// Fallo inesperado de una implementación externa (`RuntimeException`).
    Other(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::InvalidKey(k) => write!(f, "clave de registro inválida: {k}"),
            StoreError::Io(e) => write!(f, "error de E/S: {e}"),
            StoreError::Other(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Almacén persistente (`PersistentStore`).
pub trait PersistentStore: Send + Sync {
    /// Devuelve el valor o `None` si no existe.
    fn read(&self, key: &str) -> StoreResult<Option<Vec<u8>>>;
    fn write(&self, key: &str, value: &[u8]) -> StoreResult<()>;
    fn delete(&self, key: &str) -> StoreResult<()>;
    /// Claves que empiezan por el prefijo, en orden lexicográfico.
    fn list(&self, prefix: &str) -> StoreResult<Vec<String>>;
}

/// `PersistentStore.checkKey`.
pub fn check_key(key: &str) -> StoreResult<()> {
    let ok = !key.is_empty()
        && key.encode_utf16().count() <= 120
        && key
            .bytes()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
        && !key.starts_with('.');
    if ok {
        Ok(())
    } else {
        Err(StoreError::InvalidKey(key.to_string()))
    }
}

const TMP_SUFFIX: &str = ".tmp";

/// Almacén transaccional en ficheros: un fichero por registro. Escritura =
/// fichero temporal en el mismo directorio + fsync + renombrado atómico + fsync del
/// directorio. Los temporales huérfanos de un corte se borran al abrir.
#[derive(Debug)]
pub struct FileStore {
    dir: PathBuf,
    lock: Mutex<()>,
    counter: AtomicU64,
}

impl FileStore {
    pub fn open(dir: impl AsRef<Path>) -> io::Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().ends_with(TMP_SUFFIX) {
                match fs::remove_file(entry.path()) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(FileStore {
            dir,
            lock: Mutex::new(()),
            counter: AtomicU64::new(0),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// fsync del directorio para que el renombrado sobreviva a un corte (Linux/Android).
    fn sync_directory(&self) {
        // Algunas plataformas no permiten sincronizar directorios: mejor esfuerzo.
        if let Ok(d) = File::open(&self.dir) {
            let _ = d.sync_all();
        }
    }

    fn temp_name(&self, key: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        self.dir.join(format!("{key}.{nanos}{n}{TMP_SUFFIX}"))
    }
}

impl PersistentStore for FileStore {
    fn read(&self, key: &str) -> StoreResult<Option<Vec<u8>>> {
        check_key(key)?;
        let _g = self.guard();
        match fs::read(self.dir.join(key)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, key: &str, value: &[u8]) -> StoreResult<()> {
        check_key(key)?;
        let _g = self.guard();
        let target = self.dir.join(key);
        let tmp = self.temp_name(key);
        {
            let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            f.write_all(value)?;
            f.sync_all()?;
        }
        if let Err(e) = fs::rename(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        self.sync_directory();
        Ok(())
    }

    fn delete(&self, key: &str) -> StoreResult<()> {
        check_key(key)?;
        let _g = self.guard();
        match fs::remove_file(self.dir.join(key)) {
            Ok(()) => {
                self.sync_directory();
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    fn list(&self, prefix: &str) -> StoreResult<Vec<String>> {
        let _g = self.guard();
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name.ends_with(TMP_SUFFIX) || !name.starts_with(prefix) {
                continue;
            }
            out.push(name);
        }
        out.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        Ok(out)
    }
}

/// Almacén en memoria (pruebas). Sobrevive a "reinicios" si se reutiliza la instancia.
#[derive(Debug, Default)]
pub struct MemoryStore {
    data: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn map(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn size(&self) -> usize {
        self.map().len()
    }
}

impl PersistentStore for MemoryStore {
    fn read(&self, key: &str) -> StoreResult<Option<Vec<u8>>> {
        check_key(key)?;
        Ok(self.map().get(key).cloned())
    }

    fn write(&self, key: &str, value: &[u8]) -> StoreResult<()> {
        check_key(key)?;
        self.map().insert(key.to_string(), value.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> StoreResult<()> {
        self.map().remove(key);
        Ok(())
    }

    fn list(&self, prefix: &str) -> StoreResult<Vec<String>> {
        Ok(self
            .map()
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect())
    }
}
