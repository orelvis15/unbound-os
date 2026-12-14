// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Errores del núcleo. Reproducen la taxonomía de excepciones de meshcore para
//! que cada punto que en Java captura una clase concreta capture aquí la misma.

use std::fmt;

/// Error del núcleo. Cada variante corresponde a una excepción de meshcore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `WireFormatException`: datos recibidos que no cumplen el formato o los límites.
    Wire(String),
    /// `IllegalArgumentException`: argumento fuera de contrato.
    InvalidArgument(String),
    /// `IllegalStateException`: operación en un estado que no la admite.
    IllegalState(String),
    /// `CryptoException`: etiqueta AEAD inválida, clave débil, firma inválida...
    Crypto(String),
}

impl Error {
    /// true si en Java sería una `RuntimeException` (todas menos `CryptoException`).
    pub fn is_runtime(&self) -> bool {
        !matches!(self, Error::Crypto(_))
    }

    /// Texto del error, sin la clase.
    pub fn message(&self) -> &str {
        match self {
            Error::Wire(m)
            | Error::InvalidArgument(m)
            | Error::IllegalState(m)
            | Error::Crypto(m) => m,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Error::Wire(_) => "formato de cable",
            Error::InvalidArgument(_) => "argumento inválido",
            Error::IllegalState(_) => "estado inválido",
            Error::Crypto(_) => "criptografía",
        };
        write!(f, "{kind}: {}", self.message())
    }
}

impl std::error::Error for Error {}

/// Resultado con [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// `WireFormatException.check`: error de formato si la condición no se cumple.
pub fn check(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::Wire(message.to_string()))
    }
}
