//! Configuración del túnel de Unbound OS en Rust puro: paquetes firmados
//! (`ConfigBundle`) y JSON del motor (`EngineConfig`).
//!
//! Es un crate aparte de `unbound-policy` porque necesita criptografía
//! (`ring`, ya presente en el motor por rustls y gotatun) y un analizador
//! JSON, y `unbound-policy` se mantiene sin dependencias para compilarse con
//! Soong dentro del árbol AOSP.
//!
//! La regla es la paridad exacta con el código Java de `apps/tunnel`, que es
//! el oráculo (docs/RUST-NATIVO.md): el paquete se analiza con un puerto del
//! org.json de la JVM ([`json`]) con sus números ([`jnum`]) y su Base64
//! ([`base64`]), porque cualquier diferencia en lo que se acepta sería una
//! diferencia de seguridad.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod base64;
pub mod bundle;
pub mod engine_config;
pub mod jnum;
pub mod json;
