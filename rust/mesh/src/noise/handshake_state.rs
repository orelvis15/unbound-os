// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! HandshakeState de Noise (§5.3) para Noise_XX / Noise_X _25519_ChaChaPoly_SHA256.
//! Compatible con freedom-mesh: el prólogo vacío también se mezcla (MixHash("")).

use super::symmetric_state::SymmetricState;
use super::{CipherState, HandshakePattern, Token};
use crate::crypto::{self, RandomSource, X25519KeyPair};
use crate::error::{Error, Result};
use std::sync::Arc;

pub const MAX_MESSAGE: usize = 65535;
const DHLEN: usize = 32;

/// Pareja de CipherState de transporte.
#[derive(Debug, Clone)]
pub struct TransportPair {
    pub send: CipherState,
    pub receive: CipherState,
}

pub struct HandshakeState {
    pattern: HandshakePattern,
    initiator: bool,
    ss: SymmetricState,
    s: X25519KeyPair,
    random: Option<Arc<dyn RandomSource>>,
    e: Option<X25519KeyPair>,
    fixed_ephemeral: Option<X25519KeyPair>,
    rs: Option<[u8; 32]>,
    re: Option<[u8; 32]>,
    index: usize,
    split: Option<(CipherState, CipherState)>,
}

impl HandshakeState {
    fn new(
        pattern: HandshakePattern,
        initiator: bool,
        prologue: &[u8],
        s: X25519KeyPair,
        rs: Option<[u8; 32]>,
        random: Option<Arc<dyn RandomSource>>,
    ) -> Result<Self> {
        let mut ss = SymmetricState::new(pattern.protocol_name());
        ss.mix_hash(prologue);
        if pattern.responder_static_premessage() {
            let responder_static = if initiator { rs } else { Some(s.public_key()) };
            let Some(responder_static) = responder_static else {
                return Err(Error::InvalidArgument(
                    "el patrón requiere la estática del respondedor".into(),
                ));
            };
            ss.mix_hash(&responder_static);
        }
        Ok(HandshakeState {
            pattern,
            initiator,
            ss,
            s,
            random,
            e: None,
            fixed_ephemeral: None,
            rs,
            re: None,
            index: 0,
            split: None,
        })
    }

    pub fn initiator(
        p: HandshakePattern,
        prologue: &[u8],
        s: X25519KeyPair,
        remote_static: Option<[u8; 32]>,
        random: Option<Arc<dyn RandomSource>>,
    ) -> Result<Self> {
        Self::new(p, true, prologue, s, remote_static, random)
    }

    pub fn responder(
        p: HandshakePattern,
        prologue: &[u8],
        s: X25519KeyPair,
        random: Option<Arc<dyn RandomSource>>,
    ) -> Result<Self> {
        Self::new(p, false, prologue, s, None, random)
    }

    /// Fija la efímera (solo vectores de prueba). Debe llamarse antes del token "e".
    pub fn with_fixed_ephemeral(mut self, ephemeral: X25519KeyPair) -> Self {
        self.fixed_ephemeral = Some(ephemeral);
        self
    }

    pub fn is_initiator(&self) -> bool {
        self.initiator
    }

    pub fn is_finished(&self) -> bool {
        self.index >= self.pattern.messages().len()
    }

    /// true si el siguiente mensaje lo escribe este lado.
    pub fn is_my_turn(&self) -> bool {
        !self.is_finished() && (self.index.is_multiple_of(2) == self.initiator)
    }

    pub fn remote_static(&self) -> Option<[u8; 32]> {
        self.rs
    }

    pub fn handshake_hash(&self) -> [u8; 32] {
        self.ss.handshake_hash()
    }

    pub fn write_message(&mut self, payload: &[u8]) -> Result<Vec<u8>> {
        if !self.is_my_turn() {
            return Err(Error::IllegalState("no es el turno de escribir".into()));
        }
        let mut out = Vec::with_capacity(128 + payload.len());
        for &t in self.pattern.messages()[self.index] {
            match t {
                Token::E => {
                    if self.e.is_some() {
                        return Err(Error::IllegalState("efímera ya fijada".into()));
                    }
                    let e = match (&self.fixed_ephemeral, &self.random) {
                        (Some(f), _) => f.clone(),
                        (None, Some(r)) => X25519KeyPair::generate(r.as_ref()),
                        (None, None) => {
                            return Err(Error::IllegalState("sin fuente de aleatoriedad".into()));
                        }
                    };
                    let epub = e.public_key();
                    self.e = Some(e);
                    out.extend_from_slice(&epub);
                    self.ss.mix_hash(&epub);
                }
                Token::S => {
                    let ct = self.ss.encrypt_and_hash(&self.s.public_key())?;
                    out.extend_from_slice(&ct);
                }
                _ => {
                    if let Err(e) = self.dh(t) {
                        return Err(match e {
                            Error::Crypto(_) => {
                                Error::IllegalState("DH inválido al escribir".into())
                            }
                            other => other,
                        });
                    }
                }
            }
        }
        let ct = self.ss.encrypt_and_hash(payload)?;
        out.extend_from_slice(&ct);
        self.index += 1;
        if self.is_finished() {
            self.split = Some(self.ss.split());
        }
        if out.len() > MAX_MESSAGE {
            return Err(Error::InvalidArgument(
                "mensaje Noise demasiado largo".into(),
            ));
        }
        Ok(out)
    }

    /// Procesa un mensaje entrante y devuelve su carga. Falla si el mensaje es inválido.
    pub fn read_message(&mut self, message: &[u8]) -> Result<Vec<u8>> {
        if self.is_finished() || self.is_my_turn() {
            return Err(Error::IllegalState("no es el turno de leer".into()));
        }
        if message.len() > MAX_MESSAGE {
            return Err(Error::Crypto("mensaje Noise demasiado largo".into()));
        }
        let mut pos = 0usize;
        for &t in self.pattern.messages()[self.index] {
            match t {
                Token::E => {
                    if message.len() - pos < DHLEN {
                        return Err(Error::Crypto("token e truncado".into()));
                    }
                    let mut re = [0u8; 32];
                    re.copy_from_slice(&message[pos..pos + DHLEN]);
                    pos += DHLEN;
                    self.re = Some(re);
                    self.ss.mix_hash(&re);
                }
                Token::S => {
                    let len = if self.ss.has_key() {
                        DHLEN + crypto::TAG_SIZE
                    } else {
                        DHLEN
                    };
                    if message.len() - pos < len {
                        return Err(Error::Crypto("token s truncado".into()));
                    }
                    let ct = &message[pos..pos + len];
                    pos += len;
                    let pt = self.ss.decrypt_and_hash(ct)?;
                    let rs: [u8; 32] = pt.try_into().map_err(|_| {
                        Error::Crypto("estática remota de longitud inválida".into())
                    })?;
                    self.rs = Some(rs);
                }
                _ => self.dh(t)?,
            }
        }
        let payload = self.ss.decrypt_and_hash(&message[pos..])?;
        self.index += 1;
        if self.is_finished() {
            self.split = Some(self.ss.split());
        }
        Ok(payload)
    }

    fn dh(&mut self, t: Token) -> Result<()> {
        let missing_e = || Error::IllegalState("efímera local ausente".into());
        let (private, public): (&[u8; 32], Option<[u8; 32]>) = match t {
            Token::Ee => (
                self.e.as_ref().ok_or_else(missing_e)?.private_key(),
                self.re,
            ),
            Token::Es => {
                if self.initiator {
                    (
                        self.e.as_ref().ok_or_else(missing_e)?.private_key(),
                        self.rs,
                    )
                } else {
                    (self.s.private_key(), self.re)
                }
            }
            Token::Se => {
                if self.initiator {
                    (self.s.private_key(), self.re)
                } else {
                    (
                        self.e.as_ref().ok_or_else(missing_e)?.private_key(),
                        self.rs,
                    )
                }
            }
            Token::Ss => (self.s.private_key(), self.rs),
            _ => return Err(Error::IllegalState("token sin DH".into())),
        };
        let Some(public) = public else {
            return Err(Error::Crypto(format!(
                "falta clave remota para {}",
                format!("{t:?}").to_uppercase()
            )));
        };
        let shared = crypto::x25519(private, &public)?;
        self.ss.mix_key(&shared[..]);
        Ok(())
    }

    /// Par de transporte según el rol: el iniciador envía con c1 y recibe con c2.
    pub fn transport(&mut self) -> Result<TransportPair> {
        let Some((c1, c2)) = self.split.take() else {
            return Err(Error::IllegalState("handshake no terminado".into()));
        };
        Ok(if self.initiator {
            TransportPair {
                send: c1,
                receive: c2,
            }
        } else {
            TransportPair {
                send: c2,
                receive: c1,
            }
        })
    }
}
