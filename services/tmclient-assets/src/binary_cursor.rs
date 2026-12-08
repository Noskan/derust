//! Safe, bounds-checked little-endian binary reader over immutable byte slices.
//!
//! Replaces unchecked `fread`, `_read`, and raw struct casts in the legacy C++17
//! DirectX 9 loaders with deterministic slice cursors that never read past buffer
//! bounds or produce unaligned pointer UB.

use crate::error::AssetError;

/// Zero-copy little-endian cursor over an in-memory asset slice.
///
/// # Examples
///
/// ```
/// use tmclient_assets::binary_cursor::BinaryCursor;
///
/// let data = [0x34, 0x12, 0x78, 0x56, 0x00, 0x00, 0x80, 0x3F];
/// let mut cur = BinaryCursor::new(&data);
/// assert_eq!(cur.read_u16_le("tag").unwrap(), 0x1234);
/// assert_eq!(cur.read_u16_le("ver").unwrap(), 0x5678);
/// assert_eq!(cur.read_f32_le("scale").unwrap(), 1.0_f32);
/// assert_eq!(cur.remaining(), 0);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct BinaryCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BinaryCursor<'a> {
    /// Wraps a byte slice starting at offset `0`.
    #[inline]
    pub const fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// Current byte offset from the start of the underlying slice.
    #[inline]
    pub const fn position(&self) -> usize {
        self.pos
    }

    /// Number of unread bytes remaining in the slice.
    #[inline]
    pub const fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    /// Returns `true` when all bytes in the slice have been consumed.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    /// Consumes and returns a sub-slice of length `len`, or `AssetError::Truncated`.
    #[inline]
    pub fn read_slice(&mut self, len: usize, context: &'static str) -> Result<&'a [u8], AssetError> {
        let end = self.pos.checked_add(len).ok_or(AssetError::Truncated {
            context,
            needed: len,
            available: self.remaining(),
        })?;
        if end > self.buf.len() {
            return Err(AssetError::Truncated {
                context,
                needed: len,
                available: self.remaining(),
            });
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    /// Reads a single unsigned byte.
    #[inline]
    pub fn read_u8(&mut self, context: &'static str) -> Result<u8, AssetError> {
        let s = self.read_slice(1, context)?;
        Ok(s[0])
    }

    /// Reads a little-endian `u16`.
    #[inline]
    pub fn read_u16_le(&mut self, context: &'static str) -> Result<u16, AssetError> {
        let s = self.read_slice(2, context)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }

    /// Reads a little-endian `u32`.
    #[inline]
    pub fn read_u32_le(&mut self, context: &'static str) -> Result<u32, AssetError> {
        let s = self.read_slice(4, context)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    /// Reads a little-endian `i32`.
    #[inline]
    pub fn read_i32_le(&mut self, context: &'static str) -> Result<i32, AssetError> {
        let s = self.read_slice(4, context)?;
        Ok(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    /// Reads a little-endian IEEE-754 `f32`.
    #[inline]
    pub fn read_f32_le(&mut self, context: &'static str) -> Result<f32, AssetError> {
        let s = self.read_slice(4, context)?;
        Ok(f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    /// Reads a fixed-width byte field of `width` bytes and trims at the first NUL (`0x00`),
    /// returning the prefix up to `max_chars` bytes without ever reading past `width`.
    #[inline]
    pub fn read_cstr_bytes(
        &mut self,
        width: usize,
        max_chars: usize,
        context: &'static str,
    ) -> Result<&'a [u8], AssetError> {
        let raw = self.read_slice(width, context)?;
        let cap = raw.len().min(max_chars);
        let nul_pos = raw[..cap].iter().position(|&b| b == 0).unwrap_or(cap);
        Ok(&raw[..nul_pos])
    }
}
