//! Política de red de Unbound OS.
//!
//! Este crate contiene solo decisiones puras y deterministas, sin E/S ni
//! dependencias, para que pueda auditarse y probarse por separado del motor:
//!
//! - [`Mode`], [`State`], [`Proto`] y [`Route`] con los mismos códigos
//!   enteros que `NativeEngine.java`.
//! - [`route`]: el modelo de referencia de la especificación (§10).
//! - [`Controller`]: tabla de transiciones de estado (§5) y descarte de
//!   eventos de generaciones anteriores (NET-08).
//! - [`Backoff`]: espera exponencial de 1 a 60 s con variación aleatoria
//!   (misma fórmula que `core/Backoff.java`).
//! - [`packet`]: clasificador IPv4/IPv6 que nunca entra en pánico con bytes
//!   arbitrarios.
//!
//! Y el núcleo del servicio del túnel, portado de `apps/tunnel/.../core` con
//! paridad exacta con Java (que sigue siendo el oráculo, docs/RUST-NATIVO.md):
//!
//! - [`tunnel`]: `TunnelController` (modos, generaciones, ciclo de vida del
//!   motor, reintentos y último fallo) con el entorno [`tunnel::Env`].
//! - [`procnet`]: `ProcNetOwner` (UID dueño de una conexión en Android 8–9).
//! - [`bridges`]: puentes de Tor que pone la persona y cuándo puede salir Tor
//!   sin ellos.
//! - [`cause`]: textos de `TunnelStatus.describeCause`.
//! - [`service`]: las reglas de los servicios Android del túnel (API de
//!   control, permiso de cambio de modo, vigía, direcciones internas,
//!   restricciones, perfil, arranque, DNS privado y claves).
//! - [`jlang`]: las primitivas de Java que hacen falta para decidir igual
//!   (UTF-16, `parseInt`, `trim`, `split`, `readLine`, UTF-8 de la JDK).
//!
//! La regla de oro es «fallar cerrado»: ante cualquier duda la respuesta es
//! [`Route::Block`].
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod backoff;
pub mod bridges;
pub mod cause;
mod controller;
pub mod jlang;
mod mode;
pub mod packet;
pub mod procnet;
mod route;
pub mod service;
pub mod tunnel;

pub use backoff::{Backoff, BACKOFF_MAX, BACKOFF_MAX_MILLIS, BACKOFF_MIN, BACKOFF_MIN_MILLIS};
pub use controller::{Controller, Generation, Rejected, Transition};
pub use mode::{Mode, Proto, Route, State};
pub use route::{route, route_codes};
