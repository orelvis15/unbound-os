//! Llamadas del motor hacia el servicio VPN (`EngineCallbacks.java`).
//!
//! El motor solo conoce este trait; la implementación JNI está en
//! [`crate::jni_api`] y las pruebas usan implementaciones en memoria.

use std::net::{IpAddr, SocketAddr};
use std::os::fd::RawFd;

use unbound_policy::State;

/// Contrato de `EngineCallbacks`. Se invoca desde hilos del motor; las
/// implementaciones deben ser rápidas y no lanzar.
pub trait Callbacks: Send + Sync + 'static {
    /// Protege un socket de transporte del motor (`VpnService.protect`).
    ///
    /// Si devuelve `false` el motor cierra el socket sin enviar nada.
    fn protect(&self, fd: RawFd) -> bool;

    /// Direcciones de un servidor de un puente webtunnel o snowflake, con el DNS de la red
    /// física. Es la única consulta que sale fuera del túnel. Puede bloquear
    /// lo que tarde el DNS del sistema; vacío si no hay respuesta.
    fn resolve(&self, _host: &str) -> Vec<IpAddr> {
        Vec::new()
    }

    /// Conexión con `target` a través de un contacto de la malla que comparte
    /// su conexión (docs/SALIDA-MALLA.md): un extremo de un socket local ya
    /// unido con la pasarela, que pasa a ser del motor, o `None`. Puede
    /// bloquear lo que tarde la apertura (unos 15 s como mucho).
    fn egress_dial(&self, _target: SocketAddr) -> Option<RawFd> {
        None
    }

    /// UID propietario de un flujo visto en la TUN, o -1 si no se puede
    /// atribuir de forma fiable. `ip_protocol` es 6 (TCP) o 17 (UDP).
    fn owner_uid(&self, ip_protocol: u8, src: SocketAddr, dst: SocketAddr) -> i32;

    /// Cambio de estado para la generación indicada. `cause` es un texto
    /// corto sin identificadores.
    fn on_state(&self, generation: u64, state: State, cause: &str);
}
