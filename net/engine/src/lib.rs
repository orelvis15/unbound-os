//! Motor de red nativo de Unbound OS (`libunboundnet.so`).
//!
//! Todo el tráfico de aplicaciones de la interfaz TUN sale por Tor o por
//! WireGuard, o no sale («fallar cerrado»):
//!
//! - **BLOCK** (por defecto y ante cualquier error): se lee y se descarta
//!   todo.
//! - **VPN**: WireGuard con [`gotatun`]; READY_VPN solo tras handshake y una
//!   consulta DNS real respondida por el túnel.
//! - **TOR**: Arti en proceso; TCP por flujos Tor, DNS virtual con IP
//!   ficticias y resolución remota; UDP, QUIC, STUN e ICMP descartados.
//!
//! La política pura vive en [`unbound_policy`] y la configuración firmada en
//! [`unbound_config`]; [`jni_core`] las expone a `apps/tunnel` (control del
//! túnel en Rust con paridad exacta con Java). Ver `net/README.md` y
//! `net/engine/README.md` (esquema de `configJson`).

pub mod callbacks;
pub mod cidr;
pub mod config;
pub mod dns;
pub mod engine;
pub mod io;
pub mod jni_api;
pub mod jni_core;
#[cfg(feature = "diagnostics")]
pub mod jni_diag;
pub mod jni_service;
pub mod keys;
pub mod stats;
pub mod tor;
mod vpn;
pub mod wire;

pub use callbacks::Callbacks;
pub use engine::{start, EngineHandle, GenerationGate, StartOptions, STOP_TIMEOUT};
pub use io::{MemoryIo, MemoryPeer, PacketIo, TunFd};
pub use stats::{Counters, StatsReport};
pub use unbound_policy::{Mode, Proto, Route, State};
