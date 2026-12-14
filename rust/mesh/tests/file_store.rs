// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `FileStoreTest` y compatibilidad del formato en disco con meshcore: un
//! fichero por clave con los bytes del registro tal cual, temporales `*.tmp`.

use std::fs;
use unbound_mesh::store::{FileStore, MemoryStore, PersistentStore, StoreError};

#[test]
fn write_read_replace_delete_and_list() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("s");
    let s = FileStore::open(&dir).unwrap();
    s.write("q.aa", &[1]).unwrap();
    s.write("q.bb", &[2]).unwrap();
    s.write("o.cc", &[3]).unwrap();
    s.write("q.aa", &[4, 5]).unwrap();
    assert_eq!(Some(vec![4, 5]), s.read("q.aa").unwrap());
    assert_eq!(vec!["q.aa", "q.bb"], s.list("q.").unwrap());
    s.delete("q.bb").unwrap();
    s.delete("q.nope").unwrap();
    assert_eq!(None, s.read("q.bb").unwrap());
    // Otra instancia sobre el mismo directorio (reinicio) ve lo mismo.
    let again = FileStore::open(&dir).unwrap();
    assert_eq!(Some(vec![4, 5]), again.read("q.aa").unwrap());
    assert_eq!(Some(vec![3]), again.read("o.cc").unwrap());
}

#[test]
fn orphan_temp_files_from_a_crash_are_ignored_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("c");
    let s = FileStore::open(&dir).unwrap();
    s.write("q.aa", &[1, 2, 3]).unwrap();
    // Simula una escritura interrumpida antes del rename atómico.
    let real = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .find(|n| !n.ends_with(".tmp"))
        .unwrap();
    fs::write(dir.join(format!("{real}.tmp")), [9]).unwrap();
    let again = FileStore::open(&dir).unwrap();
    assert_eq!(Some(vec![1, 2, 3]), again.read("q.aa").unwrap());
    assert_eq!(vec!["q.aa"], again.list("q.").unwrap());
    assert!(
        !fs::read_dir(&dir).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp"))
    );
}

#[test]
fn keys_are_validated() {
    let tmp = tempfile::tempdir().unwrap();
    let s = FileStore::open(tmp.path().join("k")).unwrap();
    for bad in ["../x", "A", "", "a/b", &"x".repeat(121), ".hidden"] {
        match s.write(bad, &[]) {
            Err(StoreError::InvalidKey(_)) => {}
            other => panic!("clave aceptada: {bad} {other:?}"),
        }
    }
    let m = MemoryStore::new();
    assert!(matches!(m.write("A", &[]), Err(StoreError::InvalidKey(_))));
}

/// Directorio escrito como lo hace meshcore (un fichero por clave, un temporal
/// huérfano con su nombre `clave.<nanoTime>.tmp`): el almacén Rust lo lee igual.
#[test]
fn reads_a_directory_laid_out_by_the_java_store() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("identity"), [1, 2, 3]).unwrap();
    fs::write(dir.join("c.0011"), [4]).unwrap();
    fs::write(dir.join("q.aa"), [5, 6]).unwrap();
    fs::write(dir.join("q.aa.123456789.tmp"), [9, 9]).unwrap();
    let s = FileStore::open(dir).unwrap();
    assert_eq!(Some(vec![1, 2, 3]), s.read("identity").unwrap());
    assert_eq!(vec!["c.0011"], s.list("c.").unwrap());
    assert_eq!(vec!["q.aa"], s.list("q.").unwrap());
    assert!(!dir.join("q.aa.123456789.tmp").exists());
    // Y lo que escribe Rust es el registro tal cual, legible sin el almacén.
    s.write("o.ff", &[7, 8]).unwrap();
    assert_eq!(vec![7, 8], fs::read(dir.join("o.ff")).unwrap());
}
