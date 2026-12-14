// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Extensión 0x30 de entrega diferida (ver `apps/meshcore/EXTENSION.md`): sobre
//! opaco, cifrado Noise_X con relleno, destinos rotatorios y tramas de enlace.

use crate::crypto::{self, RandomSource, X25519KeyPair};
use crate::error::{Error, Result, check};
use crate::noise::{HandshakePattern, HandshakeState};
use crate::util::{ByteReader, ByteWriter, bytes, hex};
use std::sync::Arc;
use zeroize::Zeroizing;

/// Sobre opaco de entrega diferida (serialización canónica v1):
///
/// ```text
/// cabecera inmutable (autenticada como prólogo Noise):
///   u8 version=1 | id(16) | destino(16) | u64 expires_ms | u8 max_hops
/// campo mutable (fuera de la autenticación):
///   u8 hops_left
/// u16 ct_len (≤ 16384) | ct (mensaje Noise_X)
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    id: [u8; 16],
    token: [u8; 16],
    pub expires_at: i64,
    pub max_hops: u8,
    pub hops_left: u8,
    ciphertext: Vec<u8>,
}

pub const VERSION: u8 = 1;
pub const ID_SIZE: usize = 16;
pub const TOKEN_SIZE: usize = 16;
pub const HEADER_SIZE: usize = 1 + ID_SIZE + TOKEN_SIZE + 8 + 1;
pub const MAX_CIPHERTEXT: usize = 16 * 1024;
pub const MAX_HOPS: u8 = 4;
pub const MAX_LIFETIME_MS: i64 = 24 * 3600 * 1000;
pub const MAX_ENCODED: usize = HEADER_SIZE + 1 + 2 + MAX_CIPHERTEXT;
const PROLOGUE_LABEL: &[u8] = b"unbound/envelope/v1\0";

impl Envelope {
    pub fn new(
        id: [u8; 16],
        token: [u8; 16],
        expires_at: i64,
        max_hops: i32,
        hops_left: i32,
        ciphertext: Vec<u8>,
    ) -> Result<Self> {
        if !(1..=i32::from(MAX_HOPS)).contains(&max_hops) {
            return Err(Error::InvalidArgument("max_hops fuera de 1..4".into()));
        }
        if !(0..=255).contains(&hops_left) {
            return Err(Error::InvalidArgument("hops_left fuera de rango".into()));
        }
        if ciphertext.len() > MAX_CIPHERTEXT {
            return Err(Error::InvalidArgument("texto cifrado > 16 KiB".into()));
        }
        Ok(Envelope {
            id,
            token,
            expires_at,
            max_hops: max_hops as u8,
            hops_left: hops_left as u8,
            ciphertext,
        })
    }

    pub fn id(&self) -> [u8; 16] {
        self.id
    }

    pub fn id_hex(&self) -> String {
        hex::encode(&self.id)
    }

    pub fn token(&self) -> [u8; 16] {
        self.token
    }

    pub fn ciphertext(&self) -> &[u8] {
        &self.ciphertext
    }

    pub fn ciphertext_length(&self) -> usize {
        self.ciphertext.len()
    }

    pub fn with_hops_left(&self, h: u8) -> Envelope {
        Envelope {
            hops_left: h,
            ..self.clone()
        }
    }

    /// Cabecera inmutable, en su forma canónica.
    pub fn header_of(id: &[u8; 16], token: &[u8; 16], expires_at: i64, max_hops: u8) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(HEADER_SIZE);
        w.u8(VERSION)
            .bytes(id)
            .bytes(token)
            .u64(expires_at)
            .u8(max_hops);
        w.into_vec()
    }

    pub fn header(&self) -> Vec<u8> {
        Self::header_of(&self.id, &self.token, self.expires_at, self.max_hops)
    }

    /// Prólogo Noise = etiqueta de dominio || cabecera inmutable.
    pub fn prologue(header: &[u8]) -> Vec<u8> {
        bytes::concat(&[PROLOGUE_LABEL, header])
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(HEADER_SIZE + 3 + self.ciphertext.len());
        w.bytes(&self.header())
            .u8(self.hops_left)
            .u16(self.ciphertext.len() as u16)
            .bytes(&self.ciphertext);
        w.into_vec()
    }

    pub fn encoded_length(&self) -> usize {
        HEADER_SIZE + 3 + self.ciphertext.len()
    }

    /// Decodificación estructural. Comprueba versión, max_hops, la longitud declarada
    /// (≤ 16 KiB y exacta) antes de reservar memoria. La caducidad y los saltos
    /// restantes los valida la política del nodo.
    pub fn decode(b: &[u8]) -> Result<Self> {
        check(b.len() >= HEADER_SIZE + 3, "sobre truncado")?;
        check(b.len() <= MAX_ENCODED, "sobre demasiado grande")?;
        let mut r = ByteReader::new(b);
        check(r.u8()? == VERSION, "versión de sobre desconocida")?;
        let id = r.array::<16>()?;
        let token = r.array::<16>()?;
        let expires = r.u64()?;
        let max_hops = r.u8()?;
        check((1..=MAX_HOPS).contains(&max_hops), "max_hops inválido")?;
        let hops_left = r.u8()?;
        let ct_len = r.u16()? as usize;
        check(ct_len <= MAX_CIPHERTEXT, "texto cifrado > 16 KiB")?;
        check(
            ct_len == r.remaining(),
            "longitud del texto cifrado incoherente",
        )?;
        Envelope::new(
            id,
            token,
            expires,
            i32::from(max_hops),
            i32::from(hops_left),
            r.bytes(ct_len)?,
        )
    }
}

/// Destino opaco rotatorio. Con el emparejamiento mutuo por QR ambos extremos
/// conocen la clave estática del otro y derivan un secreto de par:
///
/// ```text
/// K = HKDF-SHA256(ikm = X25519(s_propia, S_par), salt = "unbound/pair/v1",
///                 info = min(S_a,S_b) || max(S_a,S_b), 32)
/// destino = HMAC-SHA256(K, "unbound/dest/v1\0" || S_destinatario || u64 hora_época)[0..16]
/// ```
pub mod tokens {
    use super::*;

    pub const HOUR_MS: i64 = 3_600_000;
    const PAIR_SALT: &[u8] = b"unbound/pair/v1";
    const DEST_LABEL: &[u8] = b"unbound/dest/v1\0";

    pub fn pair_key(
        my_static_private: &[u8; 32],
        my_static_public: &[u8; 32],
        peer_static_public: &[u8; 32],
    ) -> Result<Zeroizing<[u8; 32]>> {
        let dh = crypto::x25519(my_static_private, peer_static_public)?;
        let mine_first = bytes::compare_unsigned(my_static_public, peer_static_public).is_le();
        let info = if mine_first {
            bytes::concat(&[my_static_public, peer_static_public])
        } else {
            bytes::concat(&[peer_static_public, my_static_public])
        };
        let k = crypto::hkdf(&dh[..], PAIR_SALT, &info, 32);
        let mut out = Zeroizing::new([0u8; 32]);
        out.copy_from_slice(&k);
        Ok(out)
    }

    pub fn epoch_hour(millis: i64) -> i64 {
        millis.div_euclid(HOUR_MS)
    }

    pub fn token(
        pair_key: &[u8; 32],
        recipient_static_public: &[u8; 32],
        epoch_hour: i64,
    ) -> [u8; 16] {
        let mut w = ByteWriter::with_capacity(DEST_LABEL.len() + 40);
        w.bytes(DEST_LABEL)
            .bytes(recipient_static_public)
            .u64(epoch_hour);
        let mac = crypto::hmac_sha256(pair_key, &[&w.into_vec()]);
        let mut out = [0u8; TOKEN_SIZE];
        out.copy_from_slice(&mac[..TOKEN_SIZE]);
        out
    }
}

/// Cifrado del sobre con el patrón unidireccional estándar
/// `Noise_X_25519_ChaChaPoly_SHA256`: el remitente conoce la estática fijada del
/// destinatario (`<- s`) y envía `-> e, es, s, ss`. La cabecera inmutable entra
/// como prólogo. Carga interior con relleno a cubos de tamaño:
///
/// ```text
/// u8 kind | MESSAGE: u64 sent_at | u32 len | cuerpo
///         | RECEIPT: ref_id(16) | u64 delivered_at
/// relleno a cero hasta 128, 256, ..., 8192 o 16288 bytes
/// ```
pub mod sealing {
    use super::*;

    pub const KIND_MESSAGE: u8 = 0x01;
    pub const KIND_RECEIPT: u8 = 0x02;
    /// Carga máxima: 16384 − e(32) − s cifrada(48) − etiqueta(16).
    pub const MAX_PLAINTEXT: usize = MAX_CIPHERTEXT - 32 - 48 - 16;
    pub const MAX_BODY: usize = MAX_PLAINTEXT - 1 - 8 - 4;
    const BUCKETS: [usize; 8] = [128, 256, 512, 1024, 2048, 4096, 8192, MAX_PLAINTEXT];

    /// Contenido descifrado de un sobre.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Opened {
        pub sender_static: [u8; 32],
        pub kind: u8,
        pub time: i64,
        pub body: Option<Vec<u8>>,
        pub ref_id: Option<[u8; 16]>,
    }

    pub fn message_payload(sent_at: i64, body: &[u8]) -> Result<Vec<u8>> {
        if body.len() > MAX_BODY {
            return Err(Error::InvalidArgument(format!("cuerpo > {MAX_BODY} bytes")));
        }
        let mut w = ByteWriter::with_capacity(13 + body.len());
        w.u8(KIND_MESSAGE)
            .u64(sent_at)
            .u32(body.len() as u32)
            .bytes(body);
        pad(w.into_vec())
    }

    pub fn receipt_payload(ref_id: &[u8; 16], delivered_at: i64) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(25);
        w.u8(KIND_RECEIPT).bytes(ref_id).u64(delivered_at);
        pad(w.into_vec()).expect("un recibo siempre cabe")
    }

    fn pad(mut p: Vec<u8>) -> Result<Vec<u8>> {
        for b in BUCKETS {
            if p.len() <= b {
                p.resize(b, 0);
                return Ok(p);
            }
        }
        Err(Error::InvalidArgument("carga demasiado grande".into()))
    }

    /// Sella la carga para el destinatario y devuelve el texto cifrado del sobre.
    pub fn seal(
        sender: &X25519KeyPair,
        recipient_static: &[u8; 32],
        header: &[u8],
        payload: &[u8],
        random: Arc<dyn RandomSource>,
    ) -> Result<Vec<u8>> {
        let mut hs = HandshakeState::initiator(
            HandshakePattern::X,
            &Envelope::prologue(header),
            sender.clone(),
            Some(*recipient_static),
            Some(random),
        )?;
        hs.write_message(payload)
    }

    /// Variante con efímera fija (vectores).
    pub fn seal_with_ephemeral(
        sender: &X25519KeyPair,
        recipient_static: &[u8; 32],
        header: &[u8],
        payload: &[u8],
        ephemeral: X25519KeyPair,
    ) -> Result<Vec<u8>> {
        let hs = HandshakeState::initiator(
            HandshakePattern::X,
            &Envelope::prologue(header),
            sender.clone(),
            Some(*recipient_static),
            None,
        )?;
        hs.with_fixed_ephemeral(ephemeral).write_message(payload)
    }

    /// Abre un sobre dirigido a `me`. Falla (Crypto) si la autenticación falla o la carga es inválida.
    pub fn open(me: &X25519KeyPair, env: &Envelope) -> Result<Opened> {
        let mut hs = HandshakeState::responder(
            HandshakePattern::X,
            &Envelope::prologue(&env.header()),
            me.clone(),
            None,
        )?;
        let pt = hs.read_message(env.ciphertext())?;
        let rs = hs
            .remote_static()
            .ok_or_else(|| Error::Crypto("sin estática remota".into()))?;
        let parsed = (|| -> Result<Opened> {
            let mut r = ByteReader::new(&pt);
            let kind = r.u8()?;
            if kind == KIND_MESSAGE {
                let sent_at = r.u64()?;
                let len = r.u32()? as usize;
                check(
                    len <= r.remaining() && len <= MAX_BODY,
                    "longitud de cuerpo inválida",
                )?;
                let body = r.bytes(len)?;
                Ok(Opened {
                    sender_static: rs,
                    kind,
                    time: sent_at,
                    body: Some(body),
                    ref_id: None,
                })
            } else if kind == KIND_RECEIPT {
                let refid = r.array::<16>()?;
                let at = r.u64()?;
                Ok(Opened {
                    sender_static: rs,
                    kind,
                    time: at,
                    body: None,
                    ref_id: Some(refid),
                })
            } else {
                Err(Error::Crypto("tipo de carga desconocido".into()))
            }
        })();
        parsed.map_err(|e| match e {
            Error::Wire(_) => Error::Crypto("carga interior mal formada".into()),
            other => other,
        })
    }
}

/// Tramas de enlace de la extensión (payload del paquete 0x30, salto único, TTL 1):
///
/// ```text
/// u8 ext_version=1 | u8 subtipo
///  0x01 OFFER    u8 n | n × (id 16 | destino 16 | u16 ct_len | u64 expires | u8 hops_left)
///  0x02 REQUEST  u8 n | n × id 16
///  0x03 ENVELOPE sobre canónico
///  0x04 HOP_ACK  u8 n | n × (id 16 | u8 código)
/// ```
pub mod link_frame {
    use super::*;

    pub const EXT_VERSION: u8 = 1;
    pub const OFFER: u8 = 0x01;
    pub const REQUEST: u8 = 0x02;
    pub const ENVELOPE: u8 = 0x03;
    pub const HOP_ACK: u8 = 0x04;

    pub const ACK_ACCEPTED: u8 = 0;
    pub const ACK_DUPLICATE: u8 = 1;
    pub const ACK_REJECTED_POLICY: u8 = 2;
    pub const ACK_REJECTED_INVALID: u8 = 3;

    pub const MAX_ITEMS: usize = 8;

    /// Entrada de una oferta: lo que un vecino necesita para decidir si pide el sobre.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct OfferEntry {
        pub id: [u8; 16],
        pub token: [u8; 16],
        pub ciphertext_length: u16,
        pub expires_at: i64,
        pub hops_left: u8,
    }

    /// Trama decodificada.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct LinkFrame {
        pub subtype: u8,
        pub offers: Vec<OfferEntry>,
        pub ids: Vec<[u8; 16]>,
        pub ack_codes: Vec<u8>,
        pub envelope: Option<Envelope>,
    }

    fn check_count(n: usize) -> Result<()> {
        if !(1..=MAX_ITEMS).contains(&n) {
            return Err(Error::InvalidArgument(format!(
                "entre 1 y {MAX_ITEMS} elementos"
            )));
        }
        Ok(())
    }

    pub fn offer(entries: &[OfferEntry]) -> Result<Vec<u8>> {
        check_count(entries.len())?;
        let mut w = ByteWriter::new();
        w.u8(EXT_VERSION).u8(OFFER).u8(entries.len() as u8);
        for e in entries {
            w.bytes(&e.id)
                .bytes(&e.token)
                .u16(e.ciphertext_length)
                .u64(e.expires_at)
                .u8(e.hops_left);
        }
        Ok(w.into_vec())
    }

    pub fn request(ids: &[[u8; 16]]) -> Result<Vec<u8>> {
        check_count(ids.len())?;
        let mut w = ByteWriter::new();
        w.u8(EXT_VERSION).u8(REQUEST).u8(ids.len() as u8);
        for id in ids {
            w.bytes(id);
        }
        Ok(w.into_vec())
    }

    pub fn envelope(e: &Envelope) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(e.encoded_length() + 2);
        w.u8(EXT_VERSION).u8(ENVELOPE).bytes(&e.encode());
        w.into_vec()
    }

    /// acks: pares (id, código).
    pub fn hop_ack(ids: &[[u8; 16]], codes: &[u8]) -> Result<Vec<u8>> {
        check_count(ids.len())?;
        let mut w = ByteWriter::new();
        w.u8(EXT_VERSION).u8(HOP_ACK).u8(ids.len() as u8);
        for (id, code) in ids.iter().zip(codes) {
            w.bytes(id).u8(*code);
        }
        Ok(w.into_vec())
    }

    pub fn decode(payload: &[u8]) -> Result<LinkFrame> {
        let mut r = ByteReader::new(payload);
        check(r.u8()? == EXT_VERSION, "versión de extensión desconocida")?;
        let sub = r.u8()?;
        let empty = |subtype| LinkFrame {
            subtype,
            offers: vec![],
            ids: vec![],
            ack_codes: vec![],
            envelope: None,
        };
        match sub {
            OFFER => {
                let n = r.u8()? as usize;
                check(
                    (1..=MAX_ITEMS).contains(&n) && r.remaining() == n * 43,
                    "OFFER mal formado",
                )?;
                let mut f = empty(sub);
                for _ in 0..n {
                    f.offers.push(OfferEntry {
                        id: r.array()?,
                        token: r.array()?,
                        ciphertext_length: r.u16()?,
                        expires_at: r.u64()?,
                        hops_left: r.u8()?,
                    });
                }
                Ok(f)
            }
            REQUEST => {
                let n = r.u8()? as usize;
                check(
                    (1..=MAX_ITEMS).contains(&n) && r.remaining() == n * 16,
                    "REQUEST mal formado",
                )?;
                let mut f = empty(sub);
                for _ in 0..n {
                    f.ids.push(r.array()?);
                }
                Ok(f)
            }
            ENVELOPE => {
                let mut f = empty(sub);
                f.envelope = Some(Envelope::decode(&r.rest()?)?);
                Ok(f)
            }
            HOP_ACK => {
                let n = r.u8()? as usize;
                check(
                    (1..=MAX_ITEMS).contains(&n) && r.remaining() == n * 17,
                    "HOP_ACK mal formado",
                )?;
                let mut f = empty(sub);
                for _ in 0..n {
                    f.ids.push(r.array()?);
                    f.ack_codes.push(r.u8()?);
                }
                Ok(f)
            }
            _ => Err(Error::Wire("subtipo de extensión desconocido".into())),
        }
    }
}

pub use link_frame::{LinkFrame, OfferEntry};
pub use sealing::Opened;
