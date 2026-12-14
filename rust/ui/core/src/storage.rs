//! Escritura atómica de archivos, port de `android.util.AtomicFile`
//! (AOSP `frameworks/base/core/java/android/util/AtomicFile.java`, rama de
//! Android 17 de GrapheneOS; Apache-2.0).
//!
//! Se escribe en `<base>.new`, se sincroniza con `fsync` y se renombra sobre
//! `<base>`, que el sistema de archivos sustituye de forma atómica. Una
//! escritura interrumpida deja como mucho un `.new` huérfano, que la lectura
//! siguiente descarta. Se respeta también el formato antiguo (`<base>.bak`,
//! que gana si existe) y el caso de un directorio en lugar de `<base>`, igual
//! que el original. Las pruebas son las de `AtomicFileTest.java`.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AtomicFile {
    base: PathBuf,
    new: PathBuf,
    legacy_backup: PathBuf,
}

/// Escritura en curso: terminarla con [`AtomicFile::finish_write`] o
/// descartarla con [`AtomicFile::fail_write`]. Si se suelta sin más, el
/// archivo anterior queda intacto (como «abort» en las pruebas de AOSP).
pub struct Writer {
    file: File,
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn with_suffix(base: &Path, suffix: &str) -> PathBuf {
    let mut s = base.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// `AtomicFile.rename`: si el destino es un directorio se borra antes (API
/// de hecho del original); los errores solo se registran.
fn rename(source: &Path, target: &Path) {
    if target.is_dir() {
        let _ = fs::remove_dir(target);
    }
    let _ = fs::rename(source, target);
}

impl AtomicFile {
    pub fn new(base: impl Into<PathBuf>) -> AtomicFile {
        let base = base.into();
        AtomicFile {
            new: with_suffix(&base, ".new"),
            legacy_backup: with_suffix(&base, ".bak"),
            base,
        }
    }

    pub fn base_file(&self) -> &Path {
        &self.base
    }

    /// Borra el archivo y sus auxiliares.
    pub fn delete(&self) {
        let _ = fs::remove_file(&self.base);
        let _ = fs::remove_file(&self.new);
        let _ = fs::remove_file(&self.legacy_backup);
    }

    pub fn start_write(&self) -> io::Result<Writer> {
        if self.legacy_backup.exists() {
            rename(&self.legacy_backup, &self.base);
        }
        match File::create(&self.new) {
            Ok(file) => Ok(Writer { file }),
            Err(first) => {
                if let Some(parent) = self.new.parent()
                    && create_private_dirs(parent).is_err()
                    && !parent.is_dir()
                {
                    return Err(io::Error::new(
                        first.kind(),
                        format!(
                            "Failed to create directory for {}: {first}",
                            self.new.display()
                        ),
                    ));
                }
                File::create(&self.new)
                    .map(|file| Writer { file })
                    .map_err(|e| {
                        io::Error::new(
                            e.kind(),
                            format!("Failed to create new file {}: {e}", self.new.display()),
                        )
                    })
            }
        }
    }

    /// Sincroniza, cierra y sustituye el archivo base.
    pub fn finish_write(&self, w: Writer) -> io::Result<()> {
        let sync = w.file.sync_all();
        drop(w);
        rename(&self.new, &self.base);
        sync
    }

    /// Descarta la escritura: el archivo base queda como estaba.
    pub fn fail_write(&self, w: Writer) {
        let _ = w.file.sync_all();
        drop(w);
        let _ = fs::remove_file(&self.new);
    }

    /// Abre el contenido confirmado. `NotFound` si no hay ninguno.
    pub fn open_read(&self) -> io::Result<File> {
        if self.legacy_backup.exists() {
            rename(&self.legacy_backup, &self.base);
        }
        if self.new.exists() && self.base.exists() {
            let _ = fs::remove_file(&self.new);
        }
        // FileInputStream no abre directorios: FileNotFoundException.
        if self.base.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "es un directorio"));
        }
        File::open(&self.base)
    }

    pub fn exists(&self) -> bool {
        self.base.exists() || self.legacy_backup.exists()
    }

    pub fn read_fully(&self) -> io::Result<Vec<u8>> {
        let mut v = Vec::new();
        self.open_read()?.read_to_end(&mut v)?;
        Ok(v)
    }

    /// Contenido confirmado o `None` si no hay.
    pub fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match self.read_fully() {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Escribe todo `bytes` y lo confirma; si falla, no toca el anterior.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let mut w = self.start_write()?;
        if let Err(e) = w.write_all(bytes) {
            self.fail_write(w);
            return Err(e);
        }
        self.finish_write(w)
    }
}

#[cfg(unix)]
fn create_private_dirs(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    // S_IRWXU | S_IRWXG | S_IXOTH, como FileUtils.setPermissions en el original.
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o771)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dirs(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

#[cfg(test)]
mod tests {
    //! `frameworks/base/core/tests/utiltests/src/android/util/AtomicFileTest.java`.
    use super::*;

    const BASE: &str = "base";
    const NEW: &str = "base.new";
    const BAK: &str = "base.bak";
    const DIR: &str = "base.dir";
    const BASE_BYTES: &[u8] = b"base";
    const EXISTING_NEW_BYTES: &[u8] = b"unnew";
    const NEW_BYTES: &[u8] = b"new";
    const LEGACY_BACKUP_BYTES: &[u8] = b"bak";

    #[derive(Clone, Copy, Debug)]
    enum Action {
        Finish,
        Fail,
        Abort,
        ReadFinish,
    }
    use Action::*;

    type Case = (
        &'static str,
        &'static [&'static str],
        Option<Action>,
        Option<&'static [u8]>,
    );

    #[rustfmt::skip]
    const CASES: &[Case] = &[
        ("none + none = none", &[], None, None),
        ("none + finish = new", &[], Some(Finish), Some(NEW_BYTES)),
        ("none + fail = none", &[], Some(Fail), None),
        ("none + abort = none", &[], Some(Abort), None),
        ("base + none = base", &[BASE], None, Some(BASE_BYTES)),
        ("base + finish = new", &[BASE], Some(Finish), Some(NEW_BYTES)),
        ("base + fail = base", &[BASE], Some(Fail), Some(BASE_BYTES)),
        ("base + abort = base", &[BASE], Some(Abort), Some(BASE_BYTES)),
        ("new + none = none", &[NEW], None, None),
        ("new + finish = new", &[NEW], Some(Finish), Some(NEW_BYTES)),
        ("new + fail = none", &[NEW], Some(Fail), None),
        ("new + abort = none", &[NEW], Some(Abort), None),
        ("bak + none = bak", &[BAK], None, Some(LEGACY_BACKUP_BYTES)),
        ("bak + finish = new", &[BAK], Some(Finish), Some(NEW_BYTES)),
        ("bak + fail = bak", &[BAK], Some(Fail), Some(LEGACY_BACKUP_BYTES)),
        ("bak + abort = bak", &[BAK], Some(Abort), Some(LEGACY_BACKUP_BYTES)),
        ("base & new + none = base", &[BASE, NEW], None, Some(BASE_BYTES)),
        ("base & new + finish = new", &[BASE, NEW], Some(Finish), Some(NEW_BYTES)),
        ("base & new + fail = base", &[BASE, NEW], Some(Fail), Some(BASE_BYTES)),
        ("base & new + abort = base", &[BASE, NEW], Some(Abort), Some(BASE_BYTES)),
        ("base & bak + none = bak", &[BASE, BAK], None, Some(LEGACY_BACKUP_BYTES)),
        ("base & bak + finish = new", &[BASE, BAK], Some(Finish), Some(NEW_BYTES)),
        ("base & bak + fail = bak", &[BASE, BAK], Some(Fail), Some(LEGACY_BACKUP_BYTES)),
        ("base & bak + abort = bak", &[BASE, BAK], Some(Abort), Some(LEGACY_BACKUP_BYTES)),
        ("new & bak + none = bak", &[NEW, BAK], None, Some(LEGACY_BACKUP_BYTES)),
        ("new & bak + finish = new", &[NEW, BAK], Some(Finish), Some(NEW_BYTES)),
        ("new & bak + fail = bak", &[NEW, BAK], Some(Fail), Some(LEGACY_BACKUP_BYTES)),
        ("new & bak + abort = bak", &[NEW, BAK], Some(Abort), Some(LEGACY_BACKUP_BYTES)),
        ("base & new & bak + none = bak", &[BASE, NEW, BAK], None, Some(LEGACY_BACKUP_BYTES)),
        ("base & new & bak + finish = new", &[BASE, NEW, BAK], Some(Finish), Some(NEW_BYTES)),
        ("base & new & bak + fail = bak", &[BASE, NEW, BAK], Some(Fail), Some(LEGACY_BACKUP_BYTES)),
        ("base & new & bak + abort = bak", &[BASE, NEW, BAK], Some(Abort), Some(LEGACY_BACKUP_BYTES)),
        ("base.dir + none = none", &[DIR], None, None),
        ("base.dir + finish = new", &[DIR], Some(Finish), Some(NEW_BYTES)),
        ("base.dir + fail = none", &[DIR], Some(Fail), None),
        ("base.dir + abort = none", &[DIR], Some(Abort), None),
        ("base.dir & new + none = none", &[DIR, NEW], None, None),
        ("base.dir & new + finish = new", &[DIR, NEW], Some(Finish), Some(NEW_BYTES)),
        ("base.dir & new + fail = none", &[DIR, NEW], Some(Fail), None),
        ("base.dir & new + abort = none", &[DIR, NEW], Some(Abort), None),
        ("base.dir & bak + none = bak", &[DIR, BAK], None, Some(LEGACY_BACKUP_BYTES)),
        ("base.dir & bak + finish = new", &[DIR, BAK], Some(Finish), Some(NEW_BYTES)),
        ("base.dir & bak + fail = bak", &[DIR, BAK], Some(Fail), Some(LEGACY_BACKUP_BYTES)),
        ("base.dir & bak + abort = bak", &[DIR, BAK], Some(Abort), Some(LEGACY_BACKUP_BYTES)),
        ("base.dir & new & bak + none = bak", &[DIR, NEW, BAK], None, Some(LEGACY_BACKUP_BYTES)),
        ("base.dir & new & bak + finish = new", &[DIR, NEW, BAK], Some(Finish), Some(NEW_BYTES)),
        ("base.dir & new & bak + fail = bak", &[DIR, NEW, BAK], Some(Fail), Some(LEGACY_BACKUP_BYTES)),
        ("base.dir & new & bak + abort = bak", &[DIR, NEW, BAK], Some(Abort), Some(LEGACY_BACKUP_BYTES)),
        ("none + read & finish = new", &[], Some(ReadFinish), Some(NEW_BYTES)),
    ];

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "unbound-atomicfile-{}-{}-{tag}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn aosp_atomic_file_cases() {
        assert_eq!(CASES.len(), 49);
        for (i, &(name, existing, action, expected)) in CASES.iter().enumerate() {
            let dir = tempdir(&i.to_string());
            let base = dir.join(BASE);
            for &f in existing {
                match f {
                    BASE => fs::write(&base, BASE_BYTES).unwrap(),
                    NEW => fs::write(dir.join(NEW), EXISTING_NEW_BYTES).unwrap(),
                    BAK => fs::write(dir.join(BAK), LEGACY_BACKUP_BYTES).unwrap(),
                    DIR => fs::create_dir(&base).unwrap(),
                    _ => unreachable!(),
                }
            }
            let af = AtomicFile::new(&base);
            if let Some(action) = action {
                let mut w = af.start_write().unwrap();
                w.write_all(NEW_BYTES).unwrap();
                match action {
                    Finish => af.finish_write(w).unwrap(),
                    Fail => af.fail_write(w),
                    Abort => drop(w),
                    ReadFinish => {
                        let e = af.open_read().unwrap_err();
                        assert_eq!(e.kind(), io::ErrorKind::NotFound, "{name}");
                        af.finish_write(w).unwrap();
                    }
                }
            }
            match expected {
                Some(bytes) => assert_eq!(af.read_fully().unwrap(), bytes, "{name}"),
                None => assert_eq!(
                    af.open_read().map(|_| ()).unwrap_err().kind(),
                    io::ErrorKind::NotFound,
                    "{name}"
                ),
            }
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn start_write_when_new_file_is_directory_fails_to_create_new_file() {
        let dir = tempdir("newdir");
        let base = dir.join("self_contained_base");
        fs::create_dir(with_suffix(&base, ".new")).unwrap();
        let e = AtomicFile::new(&base)
            .start_write()
            .map(|_| ())
            .unwrap_err();
        assert!(e.to_string().contains("Failed to create new file"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_write_when_parent_is_file_fails_to_create_directory() {
        let dir = tempdir("parentfile");
        let parent = dir.join("parent_file");
        fs::write(&parent, b"").unwrap();
        let e = AtomicFile::new(parent.join("child"))
            .start_write()
            .map(|_| ())
            .unwrap_err();
        assert!(e.to_string().contains("Failed to create directory"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_creates_missing_parents_and_read_returns_none_when_absent() {
        let dir = tempdir("parents");
        let af = AtomicFile::new(dir.join("a/b/prefs"));
        assert_eq!(af.read().unwrap(), None);
        af.write(b"x").unwrap();
        assert_eq!(af.read().unwrap().as_deref(), Some(&b"x"[..]));
        assert!(!with_suffix(af.base_file(), ".new").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
