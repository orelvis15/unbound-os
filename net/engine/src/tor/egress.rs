//! Pasarela de la salida por la malla (docs/SALIDA-MALLA.md).
//!
//! Un contacto sin red pide, a través del servicio de malla, una conexión con
//! un relé de Tor. Este teléfono la abre como abre las suyas, con un socket
//! protegido, y copia bytes entre ella y el socket local que trae el servicio
//! de malla. Solo si:
//!
//! - su propio Tor está listo (`READY_TOR`) y sale por la red, no por la malla
//!   (un solo salto);
//! - el destino es el ORPort de un relé de su consenso.
//!
//! Así la pasarela no sirve de salida para otra cosa que Tor: un contacto no
//! puede usarla para llegar a una web con la IP de la pasarela.

use std::net::SocketAddr;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpStream, UnixStream};
use tokio_util::sync::CancellationToken;
use unbound_policy::State;

use super::runtime::connect_protected;
use super::{Protector, TorBackend};
use crate::engine::Shared;

/// Resultados de [`relay`]: los mismos números que `unbound_mesh::egress::code`.
pub mod code {
    pub const OK: u8 = 0;
    pub const NOT_RELAY: u8 = 2;
    pub const UNREACHABLE: u8 = 3;
    pub const NO_TOR: u8 = 4;
}

/// Plazo para conectar con el relé; por debajo de los 15 s que espera el cliente.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Comprueba el destino y conecta con él.
pub(crate) async fn open(
    backend: &dyn TorBackend,
    protector: &Protector,
    target: SocketAddr,
) -> Result<TcpStream, u8> {
    if !backend.is_relay(target) {
        return Err(code::NOT_RELAY);
    }
    match tokio::time::timeout(CONNECT_TIMEOUT, connect_protected(protector, target)).await {
        Ok(Ok(s)) => Ok(s),
        _ => Err(code::UNREACHABLE),
    }
}

/// Copia en los dos sentidos hasta que uno cierre. Al parar el motor, su
/// runtime suelta esta tarea y con ella los dos sockets.
pub(crate) async fn pump(mut local: UnixStream, mut remote: TcpStream) {
    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
}

/// Lo necesario para reenviar sin retener el motor.
pub struct RelayContext {
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) shared: Arc<Shared>,
    pub(crate) cancel: CancellationToken,
}

impl RelayContext {
    /// Reenvía la conexión del socket local `fd` (pasa a ser del motor) hacia
    /// `target`. Bloquea hasta saber si conectó: [`code`].
    pub fn relay(&self, fd: OwnedFd, target: SocketAddr) -> u8 {
        let local = std::os::unix::net::UnixStream::from(fd);
        if self.shared.state() != State::ReadyTor || !self.shared.relay_allowed() {
            return code::NO_TOR;
        }
        let Some(backend) = self.shared.tor_backend() else {
            return code::NO_TOR;
        };
        if local.set_nonblocking(true).is_err() {
            return code::UNREACHABLE;
        }
        let protector = Protector::for_engine(&self.shared);
        let cancel = self.cancel.clone();
        self.runtime.block_on(async move {
            let Ok(local) = UnixStream::from_std(local) else {
                return code::UNREACHABLE;
            };
            // Si el motor para mientras conecta, se vuelve antes de que se
            // apaguen los temporizadores del runtime.
            let opened = tokio::select! {
                r = open(backend.as_ref(), &protector, target) => r,
                _ = cancel.cancelled() => Err(code::NO_TOR),
            };
            match opened {
                Ok(remote) => {
                    tokio::spawn(pump(local, remote));
                    code::OK
                }
                Err(c) => c,
            }
        })
    }
}
