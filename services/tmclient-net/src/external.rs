//! Stateless external-slice framing helpers backing `tmclient-ffi` (`CPSock.cpp` in-place cursors).
//!
//! Allows the C++ `CPSock` class to retain its public `pRecvBuffer`, `pSendBuffer`,
//! `nRecvPosition`, `nProcPosition`, `SendQueue`, and `RecvQueue` fields (which legacy scenes read
//! and write directly) while delegating all bounds-checked framing, decryption, and ring compaction
//! to 100% `#![forbid(unsafe_code)]` Rust.

use crate::cipher::decrypt_packet_simd;
use crate::header::{HEADER_SIZE, INIT_CODE, MAX_KEYWORD_QUEUE, RECV_BUFFER_SIZE, verify_recv_queue_keyword};
use crate::session::{ReadErrorCode, ReadOutcome, ReadReject};

/// Compacts unread/unsent bytes `[read_pos..write_pos]` down to index `0` (`Refresh*Buffer`).
///
/// Resets both cursors to `0` if either cursor is negative, inverted, or out of bounds.
///
/// # Examples
///
/// ```rust
/// use tmclient_net::external::compact_ring_buffer;
///
/// let mut buf = *b"XXXXHELLO!";
/// let mut w = 10;
/// let mut r = 4;
/// compact_ring_buffer(&mut buf, &mut w, &mut r);
/// assert_eq!((w, r), (6, 0));
/// assert_eq!(&buf[..6], b"HELLO!");
/// ```
#[inline]
pub fn compact_ring_buffer(buf: &mut [u8], write_pos: &mut i32, read_pos: &mut i32) {
    if *write_pos < 0 || *read_pos < 0 || *write_pos <= *read_pos {
        *read_pos = 0;
        *write_pos = 0;
        return;
    }
    let w = *write_pos as usize;
    let r = *read_pos as usize;
    if w <= buf.len() {
        let left = w - r;
        if r > 0 {
            buf.copy_within(r..w, 0);
        }
        *read_pos = 0;
        *write_pos = left as i32;
    } else {
        *read_pos = 0;
        *write_pos = 0;
    }
}

/// Borrowed receive-cursor & keyword state from an external `CPSock` instance.
pub struct ExternalRecvState<'a> {
    /// Current receive write cursor (`CPSock::nRecvPosition`).
    pub recv_pos: &'a mut i32,
    /// Current framing read cursor (`CPSock::nProcPosition`).
    pub proc_pos: &'a mut i32,
    /// Handshake completion flag (`CPSock::Init`).
    pub init: &'a mut i32,
    /// Session incoming keyword ring (`CPSock::RecvQueue`).
    pub recv_queue: &'a [u8; MAX_KEYWORD_QUEUE],
    /// Incoming keyword ring counter (`CPSock::RecvCount`).
    pub recv_count: &'a mut i32,
    /// Rolling `EncodeByte[4]` parameters (`Basedef.cpp`).
    pub encode_bytes: &'a [u8; 4],
}

/// Frames and decrypts one complete WYD packet from `recv_buf` into 8-byte aligned `aligned_out`.
///
/// # Errors
///
/// Returns [`ReadReject`] on invalid `INIT_CODE`, `RecvQueue` keyword mismatch, or invalid `Size`.
pub fn frame_and_decrypt_external(
    recv_buf: &[u8],
    state: &mut ExternalRecvState<'_>,
    aligned_out: &mut [u8],
) -> Result<Option<ReadOutcome>, ReadReject> {
    if *state.recv_pos < 0
        || *state.proc_pos < 0
        || *state.proc_pos >= *state.recv_pos
        || (*state.recv_pos as usize) > recv_buf.len()
    {
        *state.recv_pos = 0;
        *state.proc_pos = 0;
        return Ok(None);
    }

    if *state.init == 0 {
        if (*state.recv_pos - *state.proc_pos) < 4 {
            return Ok(None);
        }
        let p = *state.proc_pos as usize;
        let code = u32::from_le_bytes([recv_buf[p], recv_buf[p + 1], recv_buf[p + 2], recv_buf[p + 3]]);
        if code != INIT_CODE {
            return Err(ReadReject {
                error_code: ReadErrorCode::InvalidFrame,
                error_type: code as i32,
            });
        }
        *state.init = 1;
        *state.proc_pos += 4;
    }

    let avail = (*state.recv_pos - *state.proc_pos) as usize;
    if avail < HEADER_SIZE {
        return Ok(None);
    }

    let p = *state.proc_pos as usize;
    let size = usize::from(u16::from_le_bytes([recv_buf[p], recv_buf[p + 1]]));
    let header_keyword = recv_buf[p + 2];

    if !verify_recv_queue_keyword(state.recv_queue, state.recv_count, state.encode_bytes, header_keyword) {
        return Err(ReadReject {
            error_code: ReadErrorCode::KeywordMismatch,
            error_type: size as i32,
        });
    }

    if !(HEADER_SIZE..RECV_BUFFER_SIZE).contains(&size) || size > aligned_out.len() {
        *state.recv_pos = 0;
        *state.proc_pos = 0;
        return Err(ReadReject {
            error_code: ReadErrorCode::InvalidFrame,
            error_type: size as i32,
        });
    }

    if size > avail {
        return Ok(None);
    }

    let checksum_ok = decrypt_packet_simd(&recv_buf[p..p + size], &mut aligned_out[..size]).unwrap_or(false);

    *state.proc_pos += size as i32;
    if *state.recv_pos <= *state.proc_pos {
        *state.recv_pos = 0;
        *state.proc_pos = 0;
    }

    if checksum_ok {
        Ok(Some(ReadOutcome {
            len: size,
            error_code: ReadErrorCode::None,
            error_type: 0,
        }))
    } else {
        Ok(Some(ReadOutcome {
            len: size,
            error_code: ReadErrorCode::ChecksumMismatch,
            error_type: size as i32,
        }))
    }
}

/// Frames one unencrypted packet (`CPSock::ReadMessage2`) from `recv_buf` into `aligned_out`.
///
/// # Errors
///
/// Returns [`ReadReject`] when the 16-bit header `Size` is `< 12` or `>= RECV_BUFFER_SIZE`.
pub fn frame_raw_external(
    recv_buf: &[u8],
    recv_pos: &mut i32,
    proc_pos: &mut i32,
    aligned_out: &mut [u8],
) -> Result<Option<usize>, ReadReject> {
    if *recv_pos < 0 || *proc_pos < 0 || *proc_pos >= *recv_pos || (*recv_pos as usize) > recv_buf.len() {
        *recv_pos = 0;
        *proc_pos = 0;
        return Ok(None);
    }
    let avail = (*recv_pos - *proc_pos) as usize;
    if avail < HEADER_SIZE {
        return Ok(None);
    }
    let p = *proc_pos as usize;
    let size = usize::from(u16::from_le_bytes([recv_buf[p], recv_buf[p + 1]]));
    if !(HEADER_SIZE..RECV_BUFFER_SIZE).contains(&size) || size > aligned_out.len() {
        *recv_pos = 0;
        *proc_pos = 0;
        return Err(ReadReject {
            error_code: ReadErrorCode::InvalidFrame,
            error_type: size as i32,
        });
    }
    if size > avail {
        return Ok(None);
    }
    aligned_out[..size].copy_from_slice(&recv_buf[p..p + size]);
    *proc_pos += size as i32;
    if *recv_pos <= *proc_pos {
        *recv_pos = 0;
        *proc_pos = 0;
    }
    Ok(Some(size))
}
