// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Máquina de estados portada de freedom-mesh (NoiseSession.kt, GPL-3.0-or-later).
//! Sesión Noise_XX con un par Neo Mambí y gestor de sesiones.

use super::packet::PeerId;
use crate::crypto::{RandomSource, X25519KeyPair};
use crate::error::{Error, Result};
use crate::noise::{CipherState, HandshakePattern, HandshakeState, TransportPair};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    None,
    Initiating,
    Responding,
    Established,
    Failed,
}

/// Resultado de procesar un NOISE_HANDSHAKE.
#[derive(Debug, Clone, Default)]
pub struct Step {
    /// Mensaje de handshake a enviar (o `None`).
    pub outgoing: Option<Vec<u8>>,
    pub established: bool,
    pub failed: bool,
    /// Cargas en espera que deben cifrarse y enviarse ya.
    pub flush: Vec<Vec<u8>>,
}

/// Sesión Noise_XX: prólogo vacío, cargas de handshake vacías (32/96/64 bytes),
/// sin rekey. NOISE_ENCRYPTED = ChaChaPoly(ct||tag) con AD vacía y sin nonce
/// explícito: exige entrega en orden.
pub struct NoiseSession {
    local_static: X25519KeyPair,
    random: Option<Arc<dyn RandomSource>>,
    state: SessionState,
    handshake: Option<HandshakeState>,
    transport: Option<TransportPair>,
    remote_static: Option<[u8; 32]>,
    pending: Vec<Vec<u8>>,
    fixed_ephemeral: Option<X25519KeyPair>,
}

impl NoiseSession {
    pub fn new(local_static: X25519KeyPair, random: Option<Arc<dyn RandomSource>>) -> Self {
        NoiseSession {
            local_static,
            random,
            state: SessionState::None,
            handshake: None,
            transport: None,
            remote_static: None,
            pending: Vec::new(),
            fixed_ephemeral: None,
        }
    }

    /// Solo para vectores: fija la efímera del próximo handshake.
    pub fn with_fixed_ephemeral(mut self, e: X25519KeyPair) -> Self {
        self.fixed_ephemeral = Some(e);
        self
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn is_established(&self) -> bool {
        self.state == SessionState::Established
    }

    pub fn is_handshaking(&self) -> bool {
        matches!(
            self.state,
            SessionState::Initiating | SessionState::Responding
        )
    }

    pub fn remote_static(&self) -> Option<[u8; 32]> {
        self.remote_static
    }

    fn new_handshake(&self, initiator: bool) -> Result<HandshakeState> {
        let h = if initiator {
            HandshakeState::initiator(
                HandshakePattern::XX,
                &[],
                self.local_static.clone(),
                None,
                self.random.clone(),
            )?
        } else {
            HandshakeState::responder(
                HandshakePattern::XX,
                &[],
                self.local_static.clone(),
                self.random.clone(),
            )?
        };
        Ok(match &self.fixed_ephemeral {
            Some(e) => h.with_fixed_ephemeral(e.clone()),
            None => h,
        })
    }

    /// Inicia como iniciador y devuelve msg1 (-> e).
    pub fn initiate(&mut self) -> Result<Vec<u8>> {
        if self.state != SessionState::None {
            return Err(Error::IllegalState("la sesión no está en NONE".into()));
        }
        let mut h = self.new_handshake(true)?;
        let m1 = h.write_message(&[]);
        self.handshake = Some(h);
        let m1 = m1?;
        self.state = SessionState::Initiating;
        Ok(m1)
    }

    pub fn process(&mut self, message: &[u8]) -> Step {
        match self.try_process(message) {
            Ok(step) => step,
            Err(_) => self.fail(),
        }
    }

    fn try_process(&mut self, message: &[u8]) -> Result<Step> {
        match self.state {
            SessionState::None => {
                let mut h = self.new_handshake(false)?;
                let r = h.read_message(message).and_then(|_| h.write_message(&[]));
                self.handshake = Some(h);
                let m2 = r?;
                self.state = SessionState::Responding;
                Ok(Step {
                    outgoing: Some(m2),
                    ..Step::default()
                })
            }
            SessionState::Initiating => {
                let h = self
                    .handshake
                    .as_mut()
                    .ok_or_else(|| Error::IllegalState("sin handshake".into()))?;
                h.read_message(message)?;
                let m3 = h.write_message(&[])?;
                self.establish(Some(m3))
            }
            SessionState::Responding => {
                let h = self
                    .handshake
                    .as_mut()
                    .ok_or_else(|| Error::IllegalState("sin handshake".into()))?;
                h.read_message(message)?;
                self.establish(None)
            }
            _ => Ok(self.fail()),
        }
    }

    fn establish(&mut self, outgoing: Option<Vec<u8>>) -> Result<Step> {
        let h = self
            .handshake
            .as_mut()
            .ok_or_else(|| Error::IllegalState("sin handshake".into()))?;
        let transport = h.transport()?;
        self.remote_static = h.remote_static();
        self.transport = Some(transport);
        self.handshake = None;
        self.state = SessionState::Established;
        let flush = std::mem::take(&mut self.pending);
        Ok(Step {
            outgoing,
            established: true,
            failed: false,
            flush,
        })
    }

    fn fail(&mut self) -> Step {
        self.state = SessionState::Failed;
        self.handshake = None;
        self.pending.clear();
        Step {
            failed: true,
            ..Step::default()
        }
    }

    pub fn queue_pending(&mut self, plaintext: &[u8]) -> bool {
        if !self.is_handshaking() {
            return false;
        }
        self.pending.push(plaintext.to_vec());
        true
    }

    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>> {
        match (&mut self.transport, self.state) {
            (Some(t), SessionState::Established) => t.send.encrypt_with_ad(&[], plaintext),
            _ => Err(Error::IllegalState("sesión no establecida".into())),
        }
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        match (&mut self.transport, self.state) {
            (Some(t), SessionState::Established) => t.receive.decrypt_with_ad(&[], ciphertext),
            _ => Err(Error::IllegalState("sesión no establecida".into())),
        }
    }

    /// Acceso para pruebas: CipherState de envío.
    pub fn send_cipher(&self) -> Option<&CipherState> {
        self.transport.as_ref().map(|t| &t.send)
    }
}

struct Tracked {
    session: NoiseSession,
    seq: i64,
}

/// Una sesión por par, con tope de 256. Al expulsar se prefieren las sesiones no
/// establecidas y, entre ellas, la usada hace más tiempo.
pub struct NoiseSessionManager {
    sessions: HashMap<PeerId, Tracked>,
    local_static: X25519KeyPair,
    random: Option<Arc<dyn RandomSource>>,
    counter: i64,
}

impl NoiseSessionManager {
    pub const MAX_SESSIONS: usize = 256;

    pub fn new(local_static: X25519KeyPair, random: Option<Arc<dyn RandomSource>>) -> Self {
        NoiseSessionManager {
            sessions: HashMap::new(),
            local_static,
            random,
            counter: 0,
        }
    }

    pub fn get(&mut self, peer: &PeerId) -> Option<&mut NoiseSession> {
        let t = self.sessions.get_mut(peer)?;
        self.counter += 1;
        t.seq = self.counter;
        Some(&mut t.session)
    }

    pub fn get_or_create(&mut self, peer: &PeerId) -> &mut NoiseSession {
        if self.sessions.contains_key(peer) {
            self.counter += 1;
            let t = self.sessions.get_mut(peer).expect("presente");
            t.seq = self.counter;
            return &mut t.session;
        }
        if self.sessions.len() >= Self::MAX_SESSIONS {
            self.evict();
        }
        self.counter += 1;
        let n = NoiseSession::new(self.local_static.clone(), self.random.clone());
        &mut self
            .sessions
            .entry(*peer)
            .or_insert(Tracked {
                session: n,
                seq: self.counter,
            })
            .session
    }

    /// Acceso sin tocar el orden de uso (la referencia que meshcore conserva en una variable).
    pub fn peek_mut(&mut self, peer: &PeerId) -> Option<&mut NoiseSession> {
        self.sessions.get_mut(peer).map(|t| &mut t.session)
    }

    pub fn remove(&mut self, peer: &PeerId) {
        self.sessions.remove(peer);
    }

    pub fn clear(&mut self) {
        self.sessions.clear();
    }

    pub fn size(&self) -> usize {
        self.sessions.len()
    }

    fn evict(&mut self) {
        let mut victim: Option<PeerId> = None;
        for only_half_open in [true, false] {
            let mut best = i64::MAX;
            for (k, t) in &self.sessions {
                if only_half_open && t.session.is_established() {
                    continue;
                }
                if t.seq < best {
                    best = t.seq;
                    victim = Some(*k);
                }
            }
            if victim.is_some() {
                break;
            }
        }
        if let Some(v) = victim {
            self.sessions.remove(&v);
        }
    }
}
