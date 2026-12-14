// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Tramas con prefijo de longitud u32 big-endian (≤ 64 KiB) para transportes de flujo.

use std::io::{self, Read, Write};

pub struct LengthPrefixedFraming;

impl LengthPrefixedFraming {
    pub const MAX_FRAME: usize = 64 * 1024;

    pub fn write(out: &mut dyn Write, frame: &[u8]) -> io::Result<()> {
        if frame.len() > Self::MAX_FRAME {
            return Err(io::Error::other("trama demasiado grande"));
        }
        out.write_all(&(frame.len() as u32).to_be_bytes())?;
        out.write_all(frame)?;
        out.flush()
    }

    /// `None` al final limpio del flujo.
    pub fn read(input: &mut dyn Read) -> io::Result<Option<Vec<u8>>> {
        let mut first = [0u8; 1];
        loop {
            match input.read(&mut first) {
                Ok(0) => return Ok(None),
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        let mut rest = [0u8; 3];
        input.read_exact(&mut rest)?;
        let n = u32::from_be_bytes([first[0], rest[0], rest[1], rest[2]]) as usize;
        if n > Self::MAX_FRAME {
            return Err(io::Error::other(format!("longitud de trama inválida: {n}")));
        }
        let mut frame = vec![0u8; n];
        input.read_exact(&mut frame).map_err(|e| {
            if e.kind() == io::ErrorKind::UnexpectedEof {
                io::Error::other("trama truncada")
            } else {
                e
            }
        })?;
        Ok(Some(frame))
    }
}
