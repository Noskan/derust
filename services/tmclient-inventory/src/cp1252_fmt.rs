//! Zero-allocation CP1252 inline byte strings and safe printf-subset formatter for `strdef.bin`.

use tmclient_common::types::{MAX_STRING, MAX_STRING_LENGTH};

/// Default `g_pMessageStringTable` indices backing `SGridControl::m_szParamString[49]` (`SGrid.cpp:21-71`).
pub const DEFAULT_PARAM_MSG_INDICES: [usize; 49] = [
    73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 174, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99,
    140, 100, 101, 102, 103, 104, 105, 128, 129, 130, 80, 79, 104, 79, 162, 163, 164, 165, 166, 169, 171,
];

/// Stack-allocated CP1252 byte buffer (`160` bytes capacity, always NUL-terminated for C FFI).
///
/// # Examples
/// ```
/// use tmclient_inventory::cp1252_fmt::{FmtArg, InlineText, c_snprintf};
///
/// let mut line = InlineText::new();
/// c_snprintf(&mut line, b"Pre\xe7o : %d (%s:%d%%)", &[
///     FmtArg::Int(1050),
///     FmtArg::Bytes(b"Imposto"),
///     FmtArg::Int(5),
/// ]);
/// assert_eq!(line.as_bytes(), b"Pre\xe7o : 1050 (Imposto:5%)");
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InlineText {
    bytes: [u8; 160],
    len: u8,
}

impl Default for InlineText {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for InlineText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "\"{}\"", String::from_utf8_lossy(self.as_bytes()))
    }
}

impl InlineText {
    /// Creates an empty NUL-terminated [`InlineText`].
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0u8; 160],
            len: 0,
        }
    }

    /// Resets the buffer to empty (`""`).
    #[inline]
    pub fn clear(&mut self) {
        self.bytes[0] = 0;
        self.len = 0;
    }

    /// Returns the active CP1252 byte slice (excluding the trailing NUL).
    #[inline]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    /// Returns a NUL-terminated `160`-byte array reference ready for C FFI `const char*`.
    #[inline]
    #[must_use]
    pub const fn as_c_buf(&self) -> &[u8; 160] {
        &self.bytes
    }

    /// Replaces the contents with `src` truncated at the first NUL byte or `159` bytes.
    #[inline]
    pub fn set_bytes(&mut self, src: &[u8]) {
        self.len = 0;
        self.push_bytes(src);
        self.bytes[usize::from(self.len)] = 0;
    }

    /// Appends `src` up to the first NUL byte or `159`-byte capacity.
    #[inline]
    pub fn push_bytes(&mut self, src: &[u8]) {
        let nul_end = src.iter().position(|&b| b == 0).unwrap_or(src.len());
        let cap_left = 159usize.saturating_sub(usize::from(self.len));
        let take = nul_end.min(cap_left);
        let start = usize::from(self.len);
        self.bytes[start..start + take].copy_from_slice(&src[..take]);
        self.len = (start + take) as u8;
        self.bytes[usize::from(self.len)] = 0;
    }

    /// Appends a single non-NUL byte if capacity allows.
    #[inline]
    pub fn push_byte(&mut self, b: u8) {
        if b != 0 && self.len < 159 {
            let idx = usize::from(self.len);
            self.bytes[idx] = b;
            self.len += 1;
            self.bytes[idx + 1] = 0;
        }
    }

    /// Appends a signed 32-bit decimal integer with optional minimum width and `'0'`/`' '` padding.
    pub fn push_i32_padded(&mut self, val: i32, min_width: usize, zero_pad: bool) {
        let mut tmp = [0u8; 16];
        let neg = val < 0;
        let mut mag: u32 = if neg { val.wrapping_neg() as u32 } else { val as u32 };
        let mut pos = 16usize;
        if mag == 0 {
            pos -= 1;
            tmp[pos] = b'0';
        } else {
            while mag > 0 {
                pos -= 1;
                tmp[pos] = b'0' + (mag % 10) as u8;
                mag /= 10;
            }
        }
        let digits = 16 - pos;
        let total = digits + usize::from(neg);
        let pad = min_width.saturating_sub(total);
        if neg && zero_pad {
            self.push_byte(b'-');
        }
        for _ in 0..pad {
            self.push_byte(if zero_pad { b'0' } else { b' ' });
        }
        if neg && !zero_pad {
            self.push_byte(b'-');
        }
        self.push_bytes(&tmp[pos..16]);
    }

    /// Appends an unsigned 32-bit decimal integer.
    pub fn push_u32(&mut self, mut val: u32) {
        let mut tmp = [0u8; 16];
        let mut pos = 16usize;
        if val == 0 {
            pos -= 1;
            tmp[pos] = b'0';
        } else {
            while val > 0 {
                pos -= 1;
                tmp[pos] = b'0' + (val % 10) as u8;
                val /= 10;
            }
        }
        self.push_bytes(&tmp[pos..16]);
    }
}

/// Typed argument for [`c_snprintf`], eliminating variadic C format-string UB.
#[derive(Clone, Copy, Debug)]
pub enum FmtArg<'a> {
    /// Signed integer (`%d`).
    Int(i32),
    /// Unsigned integer (`%u`).
    Uint(u32),
    /// Single byte character (`%c`).
    Char(u8),
    /// Raw CP1252 byte string (`%s`).
    Bytes(&'a [u8]),
}

/// Safe stack-only C `snprintf` formatter supporting `%%`, `%[0][width]d`, `%u`, `%c`, and `%s`.
pub fn c_snprintf(out: &mut InlineText, fmt: &[u8], args: &[FmtArg<'_>]) {
    out.clear();
    let end = fmt.iter().position(|&b| b == 0).unwrap_or(fmt.len());
    let mut i = 0usize;
    let mut arg_idx = 0usize;

    while i < end {
        if fmt[i] != b'%' {
            out.push_byte(fmt[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= end {
            break;
        }
        if fmt[i] == b'%' {
            out.push_byte(b'%');
            i += 1;
            continue;
        }
        let mut zero_pad = false;
        if fmt[i] == b'0' {
            zero_pad = true;
            i += 1;
        }
        let mut width = 0usize;
        while i < end && fmt[i].is_ascii_digit() {
            width = width.saturating_mul(10).saturating_add((fmt[i] - b'0') as usize);
            i += 1;
        }
        if i >= end {
            break;
        }
        let spec = fmt[i];
        i += 1;
        let Some(&arg) = args.get(arg_idx) else {
            continue;
        };
        arg_idx += 1;
        match (spec, arg) {
            (b'd', FmtArg::Int(v)) => out.push_i32_padded(v, width, zero_pad),
            (b'd', FmtArg::Uint(v)) => out.push_i32_padded(v as i32, width, zero_pad),
            (b'u', FmtArg::Uint(v)) => out.push_u32(v),
            (b'u', FmtArg::Int(v)) => out.push_u32(v as u32),
            (b'c', FmtArg::Char(c)) => out.push_byte(c),
            (b'c', FmtArg::Int(v)) => out.push_byte((v & 0xFF) as u8),
            (b's', FmtArg::Bytes(s)) => out.push_bytes(s),
            _ => {}
        }
    }
}

/// Bounds-checked view over a decoded `2000 x 128` `strdef.bin` buffer (`g_pMessageStringTable`).
#[derive(Clone, Copy, Debug)]
pub struct MessageTableView<'a> {
    raw: &'a [u8],
}

impl<'a> MessageTableView<'a> {
    /// Wraps a decoded `strdef.bin` byte slice.
    #[must_use]
    pub const fn new(raw: &'a [u8]) -> Self {
        Self { raw }
    }

    /// Returns the CP1252 slice up to NUL for message `index`, or `b""` if out of bounds.
    #[inline]
    #[must_use]
    pub fn get(&self, index: usize) -> &'a [u8] {
        if index >= MAX_STRING {
            return b"";
        }
        let start = index * MAX_STRING_LENGTH;
        let end = start + MAX_STRING_LENGTH;
        let Some(slot) = self.raw.get(start..end) else {
            return b"";
        };
        let nul = slot.iter().position(|&b| b == 0).unwrap_or(slot.len());
        &slot[..nul]
    }
}
