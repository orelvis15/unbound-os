// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Errores de la API del nodo. Reproducen las excepciones de `MeshNode` de
//! meshcore para que la fachada JNI lance exactamente las mismas: la comprobada
//! `MeshException` (con su motivo), `IOException` (solo al construir) y las no
//! comprobadas (`IllegalArgumentException`, `IllegalStateException`...).

use crate::error::Error;
use crate::store::StoreError;
use std::fmt;

/// Motivo de `MeshException`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    UnknownContact,
    IdentityChanged,
    InvalidArgument,
    QueueFull,
    Storage,
}

impl Reason {
    /// Nombre de la constante Java.
    pub fn name(self) -> &'static str {
        match self {
            Reason::UnknownContact => "UNKNOWN_CONTACT",
            Reason::IdentityChanged => "IDENTITY_CHANGED",
            Reason::InvalidArgument => "INVALID_ARGUMENT",
            Reason::QueueFull => "QUEUE_FULL",
            Reason::Storage => "STORAGE",
        }
    }
}

/// `MeshException`: fallo esperado de una operación de la API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshError {
    pub reason: Reason,
    pub message: String,
}

impl MeshError {
    pub fn new(reason: Reason, message: impl Into<String>) -> Self {
        MeshError {
            reason,
            message: message.into(),
        }
    }
}

/// Clase de una excepción no comprobada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeKind {
    IllegalArgument,
    IllegalState,
    /// `WireFormatException`.
    WireFormat,
    /// Cualquier otra `RuntimeException` (p. ej. un `NullPointerException`).
    Other,
}

/// Error de la API del nodo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeError {
    /// `MeshException` (solo `send_local` la devuelve tal cual).
    Mesh(MeshError),
    /// `IOException` del almacén al construir el nodo.
    Io(String),
    /// Excepción no comprobada.
    Runtime { kind: RuntimeKind, message: String },
}

impl NodeError {
    pub(crate) fn runtime(kind: RuntimeKind, message: impl Into<String>) -> Self {
        NodeError::Runtime {
            kind,
            message: message.into(),
        }
    }

    pub fn reason(&self) -> Option<Reason> {
        match self {
            NodeError::Mesh(m) => Some(m.reason),
            _ => None,
        }
    }
}

impl fmt::Display for NodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeError::Mesh(m) => write!(f, "{}: {}", m.reason.name(), m.message),
            NodeError::Io(m) => write!(f, "E/S: {m}"),
            NodeError::Runtime { kind, message } => write!(f, "{kind:?}: {message}"),
        }
    }
}

impl std::error::Error for NodeError {}

/// Fallo dentro de una operación bajo el cerrojo (lo que en Java sale de `body.run()`).
#[derive(Debug)]
pub(crate) enum Fail {
    Mesh(MeshError),
    Io(String),
    Runtime(RuntimeKind, String),
}

pub(crate) type Fr<T> = Result<T, Fail>;

impl Fail {
    pub fn mesh(reason: Reason, message: impl Into<String>) -> Self {
        Fail::Mesh(MeshError::new(reason, message))
    }

    /// Equivalente a un `NullPointerException` de Java (estado interno incoherente).
    pub fn npe(what: &str) -> Self {
        Fail::Runtime(RuntimeKind::Other, format!("NullPointerException: {what}"))
    }

    pub fn into_node_error(self) -> NodeError {
        match self {
            Fail::Mesh(m) => NodeError::Mesh(m),
            Fail::Io(m) => NodeError::Io(m),
            Fail::Runtime(kind, message) => NodeError::Runtime { kind, message },
        }
    }
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        match e {
            Error::Wire(m) => Fail::Runtime(RuntimeKind::WireFormat, m),
            Error::InvalidArgument(m) => Fail::Runtime(RuntimeKind::IllegalArgument, m),
            Error::IllegalState(m) => Fail::Runtime(RuntimeKind::IllegalState, m),
            Error::Crypto(m) => Fail::Runtime(RuntimeKind::Other, m),
        }
    }
}

impl From<StoreError> for Fail {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Io(e) => Fail::Io(e.to_string()),
            StoreError::InvalidKey(k) => Fail::Runtime(
                RuntimeKind::IllegalArgument,
                format!("clave de registro inválida: {k}"),
            ),
            StoreError::Other(m) => Fail::Runtime(RuntimeKind::Other, m),
        }
    }
}
