//! E/S de paquetes: descriptor TUN real o canales en memoria para pruebas.
//!
//! El motor usa exactamente dos hilos de E/S (lectura y escritura) que llaman
//! a [`PacketIo`] con esperas acotadas. `stop` los une con `join`, de modo
//! que al volver ningún hilo toca el descriptor.

use std::io;
use std::os::fd::RawFd;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

/// Origen y destino de paquetes IP completos (un paquete por operación).
pub trait PacketIo: Send + Sync + 'static {
    /// Espera hasta `timeout` un paquete. `Ok(None)` si no llegó ninguno.
    fn recv_timeout(&self, buf: &mut [u8], timeout: Duration) -> io::Result<Option<usize>>;

    /// Escribe un paquete. Puede bloquear brevemente.
    fn send(&self, packet: &[u8]) -> io::Result<()>;
}

// ---------------------------------------------------------------------------
// Descriptor TUN.

/// Descriptor TUN recibido de Java. **No** es propietario: nunca lo cierra.
///
/// Se pone en modo no bloqueante mientras se usa y se restauran los
/// indicadores originales al liberarlo.
pub struct TunFd {
    fd: RawFd,
    original_flags: libc::c_int,
}

impl TunFd {
    /// Envuelve `fd` sin tomar su propiedad.
    pub fn new(fd: RawFd) -> io::Result<TunFd> {
        if fd < 0 {
            return Err(io::Error::from_raw_os_error(libc::EBADF));
        }
        // SAFETY: fcntl con F_GETFL/F_SETFL sobre un entero; no hay punteros.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: ídem.
        if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(TunFd {
            fd,
            original_flags: flags,
        })
    }

    fn poll(&self, events: libc::c_short, timeout: Duration) -> io::Result<bool> {
        let mut pfd = libc::pollfd {
            fd: self.fd,
            events,
            revents: 0,
        };
        let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
        // SAFETY: un único pollfd válido en la pila.
        let r = unsafe { libc::poll(&mut pfd, 1, ms) };
        if r < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                return Ok(false);
            }
            return Err(e);
        }
        if r == 0 {
            return Ok(false);
        }
        if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(io::Error::from_raw_os_error(libc::EBADF));
        }
        Ok(pfd.revents & (events | libc::POLLHUP) != 0)
    }
}

impl PacketIo for TunFd {
    fn recv_timeout(&self, buf: &mut [u8], timeout: Duration) -> io::Result<Option<usize>> {
        if !self.poll(libc::POLLIN, timeout)? {
            return Ok(None);
        }
        // SAFETY: `buf` es un búfer válido de `buf.len()` octetos.
        let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 {
            let e = io::Error::last_os_error();
            return match e.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
                _ => Err(e),
            };
        }
        if n == 0 {
            // Fin de fichero: la interfaz desapareció.
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        Ok(Some(n as usize))
    }

    fn send(&self, packet: &[u8]) -> io::Result<()> {
        for _ in 0..3 {
            // SAFETY: `packet` es un búfer válido de `packet.len()` octetos.
            let n = unsafe { libc::write(self.fd, packet.as_ptr().cast(), packet.len()) };
            if n >= 0 {
                return Ok(());
            }
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::WouldBlock => {
                    self.poll(libc::POLLOUT, Duration::from_millis(50))?;
                }
                io::ErrorKind::Interrupted => {}
                _ => return Err(e),
            }
        }
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }
}

impl Drop for TunFd {
    fn drop(&mut self) {
        // Restaura los indicadores; el descriptor sigue abierto (es de Java).
        // SAFETY: fcntl sobre un entero.
        unsafe {
            libc::fcntl(self.fd, libc::F_SETFL, self.original_flags);
        }
    }
}

// ---------------------------------------------------------------------------
// E/S en memoria para pruebas en el anfitrión.

/// Extremo del motor de una TUN en memoria.
pub struct MemoryIo {
    inbound: Mutex<mpsc::Receiver<Vec<u8>>>,
    outbound: mpsc::Sender<Vec<u8>>,
}

/// Extremo de prueba: inyecta paquetes «de las aplicaciones» y recoge los
/// que el motor escribe en la TUN.
pub struct MemoryPeer {
    to_engine: mpsc::Sender<Vec<u8>>,
    from_engine: mpsc::Receiver<Vec<u8>>,
}

impl MemoryIo {
    /// Crea un par conectado.
    pub fn pair() -> (MemoryIo, MemoryPeer) {
        let (to_engine, inbound) = mpsc::channel();
        let (outbound, from_engine) = mpsc::channel();
        (
            MemoryIo {
                inbound: Mutex::new(inbound),
                outbound,
            },
            MemoryPeer {
                to_engine,
                from_engine,
            },
        )
    }
}

impl PacketIo for MemoryIo {
    fn recv_timeout(&self, buf: &mut [u8], timeout: Duration) -> io::Result<Option<usize>> {
        let rx = self
            .inbound
            .lock()
            .map_err(|_| io::Error::other("memory io poisoned"))?;
        match rx.recv_timeout(timeout) {
            Ok(p) => {
                let n = p.len().min(buf.len());
                buf[..n].copy_from_slice(&p[..n]);
                Ok(Some(n))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(io::Error::from(io::ErrorKind::UnexpectedEof))
            }
        }
    }

    fn send(&self, packet: &[u8]) -> io::Result<()> {
        self.outbound
            .send(packet.to_vec())
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
    }
}

impl MemoryPeer {
    /// Inyecta un paquete como si lo enviara una aplicación.
    pub fn send(&self, packet: Vec<u8>) {
        let _ = self.to_engine.send(packet);
    }

    /// Espera un paquete escrito por el motor.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<Vec<u8>> {
        self.from_engine.recv_timeout(timeout).ok()
    }

    /// Recoge todo lo escrito durante `window`.
    pub fn drain_for(&self, window: Duration) -> Vec<Vec<u8>> {
        let deadline = std::time::Instant::now() + window;
        let mut out = Vec::new();
        loop {
            let now = std::time::Instant::now();
            if now >= deadline {
                return out;
            }
            match self.from_engine.recv_timeout(deadline - now) {
                Ok(p) => out.push(p),
                Err(_) => return out,
            }
        }
    }
}
