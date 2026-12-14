// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Lector y escritor big-endian con límites, y utilidades sobre bytes
//! (equivalentes a `ByteReader`, `ByteWriter` y `Bytes` de meshcore).

use crate::error::{Error, Result};
use crate::util::java;
use std::cmp::Ordering;

/// Lector big-endian con comprobación de límites antes de cada reserva de memoria.
#[derive(Debug, Clone)]
pub struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> ByteReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        ByteReader {
            buf,
            pos: 0,
            end: buf.len(),
        }
    }

    /// Lector sobre `buf[offset..offset + length]`.
    pub fn with_range(buf: &'a [u8], offset: usize, length: usize) -> Result<Self> {
        match offset.checked_add(length) {
            Some(end) if end <= buf.len() => Ok(ByteReader {
                buf,
                pos: offset,
                end,
            }),
            _ => Err(Error::InvalidArgument("rango fuera del búfer".into())),
        }
    }

    pub fn remaining(&self) -> usize {
        self.end - self.pos
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn is_exhausted(&self) -> bool {
        self.pos >= self.end
    }

    fn need(&self, n: usize, what: &str) -> Result<()> {
        if self.remaining() < n {
            return Err(Error::Wire(format!(
                "truncado leyendo {what} ({n} > {})",
                self.remaining()
            )));
        }
        Ok(())
    }

    pub fn u8(&mut self) -> Result<u8> {
        self.need(1, "u8")?;
        let v = self.buf[self.pos];
        self.pos += 1;
        Ok(v)
    }

    pub fn u16(&mut self) -> Result<u16> {
        self.need(2, "u16")?;
        let v = u16::from_be_bytes([self.buf[self.pos], self.buf[self.pos + 1]]);
        self.pos += 2;
        Ok(v)
    }

    pub fn u32(&mut self) -> Result<u32> {
        self.need(4, "u32")?;
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.buf[self.pos..self.pos + 4]);
        self.pos += 4;
        Ok(u32::from_be_bytes(b))
    }

    /// u64 leído como `long` de Java (con signo).
    pub fn u64(&mut self) -> Result<i64> {
        self.need(8, "u64")?;
        let mut b = [0u8; 8];
        b.copy_from_slice(&self.buf[self.pos..self.pos + 8]);
        self.pos += 8;
        Ok(i64::from_be_bytes(b))
    }

    /// Lee n bytes; comprueba que existan antes de reservar.
    pub fn bytes(&mut self, n: usize) -> Result<Vec<u8>> {
        self.need(n, &format!("{n} bytes"))?;
        let out = self.buf[self.pos..self.pos + n].to_vec();
        self.pos += n;
        Ok(out)
    }

    /// Lee exactamente N bytes en un array.
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.need(N, &format!("{N} bytes"))?;
        let mut out = [0u8; N];
        out.copy_from_slice(&self.buf[self.pos..self.pos + N]);
        self.pos += N;
        Ok(out)
    }

    pub fn rest(&mut self) -> Result<Vec<u8>> {
        self.bytes(self.remaining())
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.need(n, "skip")?;
        self.pos += n;
        Ok(())
    }
}

/// Escritor big-endian (orden de red).
#[derive(Debug, Clone, Default)]
pub struct ByteWriter {
    out: Vec<u8>,
}

impl ByteWriter {
    pub fn new() -> Self {
        Self::with_capacity(64)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        ByteWriter {
            out: Vec::with_capacity(capacity.max(16)),
        }
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.out.push(v);
        self
    }

    /// u16 de un valor que el llamante garantiza en rango.
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.out.extend_from_slice(&v.to_be_bytes());
        self
    }

    /// u16 con la comprobación de `ByteWriter.u16` de Java (IllegalArgumentException).
    pub fn u16_checked(&mut self, v: usize) -> Result<&mut Self> {
        let v = u16::try_from(v)
            .map_err(|_| Error::InvalidArgument(format!("u16 fuera de rango: {v}")))?;
        Ok(self.u16(v))
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.out.extend_from_slice(&v.to_be_bytes());
        self
    }

    /// u32 con la comprobación de `ByteWriter.u32` de Java.
    pub fn u32_checked(&mut self, v: usize) -> Result<&mut Self> {
        let v = u32::try_from(v)
            .map_err(|_| Error::InvalidArgument(format!("u32 fuera de rango: {v}")))?;
        Ok(self.u32(v))
    }

    /// u64 de un `long` de Java (se escriben sus 64 bits).
    pub fn u64(&mut self, v: i64) -> &mut Self {
        self.out.extend_from_slice(&v.to_be_bytes());
        self
    }

    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.out.extend_from_slice(b);
        self
    }

    pub fn size(&self) -> usize {
        self.out.len()
    }

    pub fn to_vec(&self) -> Vec<u8> {
        self.out.clone()
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.out
    }
}

/// Concatena varios trozos.
pub fn concat(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
    for p in parts {
        out.extend_from_slice(p);
    }
    out
}

/// Bytes UTF-8 de una cadena (`String.getBytes(UTF_8)`; en Rust siempre es UTF-8 válido).
pub fn utf8(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

/// UTF-8 con sustitución (U+FFFD) exactamente como `new String(b, UTF_8)` de Java.
pub fn from_utf8(b: &[u8]) -> String {
    java::decode_utf8(b)
}

/// true si los bytes son UTF-8 estrictamente válido.
pub fn is_valid_utf8(b: &[u8]) -> bool {
    std::str::from_utf8(b).is_ok()
}

/// Comparación en tiempo constante respecto al contenido.
pub fn constant_time_equals(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut r = 0u8;
    for (x, y) in a.iter().zip(b) {
        r |= x ^ y;
    }
    r == 0
}

/// Comparación lexicográfica sin signo (`Arrays.compareUnsigned`).
pub fn compare_unsigned(a: &[u8], b: &[u8]) -> Ordering {
    a.cmp(b)
}

/// Borra un búfer.
pub fn wipe(b: &mut [u8]) {
    zeroize::Zeroize::zeroize(b);
}
