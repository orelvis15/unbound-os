// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Noise Protocol Framework para `Noise_XX_25519_ChaChaPoly_SHA256`,
//! `Noise_X_25519_ChaChaPoly_SHA256` y `Noise_IK_25519_ChaChaPoly_SHA256` (sin
//! patrones propios). Port fiel de la
//! máquina de estados de meshcore: así la efímera se puede fijar en las pruebas y
//! los errores son los mismos en cada paso.

mod cipher_state;
mod handshake_state;
mod symmetric_state;

pub use cipher_state::CipherState;
pub use handshake_state::{HandshakeState, MAX_MESSAGE, TransportPair};

/// Tokens de los patrones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Token {
    E,
    S,
    Ee,
    Es,
    Se,
    Ss,
}

/// Patrones usados por Unbound.
///
/// - XX: el de Neo Mambí, interactivo y mutuamente autenticado.
/// - X: patrón unidireccional estándar (§7.4) para sobres diferidos: el remitente
///   conoce la clave estática del destinatario y envía la suya cifrada.
/// - IK: interactivo, el iniciador conoce la estática del respondedor y manda la
///   suya cifrada en el primer mensaje. Lo usan los canales de salida por la malla
///   (`egress`): solo quien ya conoce la clave de la pasarela puede empezar. No es
///   de meshcore ni de Neo Mambí.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakePattern {
    XX,
    X,
    IK,
}

const XX_MESSAGES: &[&[Token]] = &[
    &[Token::E],
    &[Token::E, Token::Ee, Token::S, Token::Es],
    &[Token::S, Token::Se],
];
const X_MESSAGES: &[&[Token]] = &[&[Token::E, Token::Es, Token::S, Token::Ss]];
const IK_MESSAGES: &[&[Token]] = &[
    &[Token::E, Token::Es, Token::S, Token::Ss],
    &[Token::E, Token::Ee, Token::Se],
];

impl HandshakePattern {
    pub fn protocol_name(self) -> &'static str {
        match self {
            HandshakePattern::XX => "Noise_XX_25519_ChaChaPoly_SHA256",
            HandshakePattern::X => "Noise_X_25519_ChaChaPoly_SHA256",
            HandshakePattern::IK => "Noise_IK_25519_ChaChaPoly_SHA256",
        }
    }

    /// Pre-mensaje "<- s": el iniciador conoce de antemano la estática del respondedor.
    pub(crate) fn responder_static_premessage(self) -> bool {
        matches!(self, HandshakePattern::X | HandshakePattern::IK)
    }

    pub fn is_one_way(self) -> bool {
        matches!(self, HandshakePattern::X)
    }

    pub fn message_count(self) -> usize {
        self.messages().len()
    }

    pub(crate) fn messages(self) -> &'static [&'static [Token]] {
        match self {
            HandshakePattern::XX => XX_MESSAGES,
            HandshakePattern::X => X_MESSAGES,
            HandshakePattern::IK => IK_MESSAGES,
        }
    }
}
