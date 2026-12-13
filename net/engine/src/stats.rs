//! Contadores agregados. Nunca contienen direcciones, puertos ni nombres.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};

use serde::Serialize;

/// Contadores del motor (atómicos, sin bloqueo).
#[derive(Debug, Default)]
pub struct Stats {
    /// Paquetes leídos de la TUN (aplicaciones → motor).
    pub packets_in: AtomicU64,
    /// Paquetes escritos en la TUN (motor → aplicaciones).
    pub packets_out: AtomicU64,
    /// Octetos leídos de la TUN.
    pub bytes_in: AtomicU64,
    /// Octetos escritos en la TUN.
    pub bytes_out: AtomicU64,
    /// Descartados por política (estado no verificado, modo, malformados…).
    pub dropped_by_policy: AtomicU64,
    /// UDP descartado (QUIC, STUN y UDP genérico en Tor).
    pub dropped_udp: AtomicU64,
    /// ICMP/ICMPv6 descartado.
    pub dropped_icmp: AtomicU64,
    /// Descartados por colas llenas.
    pub dropped_overflow: AtomicU64,
    /// Consultas DNS atendidas.
    pub dns_queries: AtomicU64,
    /// Flujos TCP activos (Tor).
    pub flows_active: AtomicI64,
    /// Fallos de `protect()`.
    pub protect_failures: AtomicU64,
    /// Algún flujo no pudo atribuirse a un UID.
    pub attribution_failed: AtomicBool,
}

impl Stats {
    /// Suma `n` a un contador.
    #[inline]
    pub fn add(counter: &AtomicU64, n: u64) {
        counter.fetch_add(n, Relaxed);
    }

    /// Suma uno a un contador.
    #[inline]
    pub fn inc(counter: &AtomicU64) {
        counter.fetch_add(1, Relaxed);
    }

    /// Instantánea de los contadores.
    pub fn snapshot(&self) -> Counters {
        Counters {
            packets_in: self.packets_in.load(Relaxed),
            packets_out: self.packets_out.load(Relaxed),
            bytes_in: self.bytes_in.load(Relaxed),
            bytes_out: self.bytes_out.load(Relaxed),
            dropped_by_policy: self.dropped_by_policy.load(Relaxed),
            dropped_udp: self.dropped_udp.load(Relaxed),
            dropped_icmp: self.dropped_icmp.load(Relaxed),
            dropped_overflow: self.dropped_overflow.load(Relaxed),
            dns_queries: self.dns_queries.load(Relaxed),
            flows_active: self.flows_active.load(Relaxed).max(0) as u64,
            protect_failures: self.protect_failures.load(Relaxed),
        }
    }
}

/// Valores de los contadores en un instante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Counters {
    /// Ver [`Stats::packets_in`].
    pub packets_in: u64,
    /// Ver [`Stats::packets_out`].
    pub packets_out: u64,
    /// Ver [`Stats::bytes_in`].
    pub bytes_in: u64,
    /// Ver [`Stats::bytes_out`].
    pub bytes_out: u64,
    /// Ver [`Stats::dropped_by_policy`].
    pub dropped_by_policy: u64,
    /// Ver [`Stats::dropped_udp`].
    pub dropped_udp: u64,
    /// Ver [`Stats::dropped_icmp`].
    pub dropped_icmp: u64,
    /// Ver [`Stats::dropped_overflow`].
    pub dropped_overflow: u64,
    /// Ver [`Stats::dns_queries`].
    pub dns_queries: u64,
    /// Ver [`Stats::flows_active`].
    pub flows_active: u64,
    /// Ver [`Stats::protect_failures`].
    pub protect_failures: u64,
}

/// Documento JSON de `NativeEngine.stats`.
#[derive(Debug, Clone, Serialize)]
pub struct StatsReport {
    /// Modo solicitado.
    pub mode: &'static str,
    /// Estado actual.
    pub state: &'static str,
    /// Generación.
    pub generation: u64,
    /// Contadores.
    #[serde(flatten)]
    pub counters: Counters,
    /// `true` solo si los circuitos se aíslan por UID y todos los flujos se
    /// atribuyeron.
    pub per_app_isolation: bool,
    /// Última causa notificada.
    pub last_cause: String,
}

/// Decremento automático de `flows_active` al terminar un flujo.
pub struct FlowGuard<'a>(&'a AtomicI64);

impl<'a> FlowGuard<'a> {
    /// Cuenta un flujo activo hasta que se libere el guardián.
    pub fn new(counter: &'a AtomicI64) -> FlowGuard<'a> {
        counter.fetch_add(1, Relaxed);
        FlowGuard(counter)
    }
}

impl Drop for FlowGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}
