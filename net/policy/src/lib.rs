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
//! - [`Backoff`]: espera exponencial de 1 a 60 s con variación aleatoria.
//! - [`packet`]: clasificador IPv4/IPv6 que nunca entra en pánico con bytes
//!   arbitrarios.
//!
//! La regla de oro es «fallar cerrado»: ante cualquier duda la respuesta es
//! [`Route::Block`].
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod backoff;
mod controller;
mod mode;
pub mod packet;
mod route;

pub use backoff::{Backoff, BACKOFF_MAX, BACKOFF_MIN};
pub use controller::{Controller, Generation, Rejected, Transition};
pub use mode::{Mode, Proto, Route, State};
pub use route::{route, route_codes};
