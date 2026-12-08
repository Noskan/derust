//! Zero-allocation Safe Rust text, comma, color-brightness, and C-template formatters
//! replacing `SControl_Text.cpp::SText::{SetText, SetTextColor}`.
//!
//! Fixes **Latent Bugs #1 & #2**:
//! - Never mutates or writes comma-expanded strings back into the caller's input buffer
//!   (eliminating the stack buffer overflow on `OnControl_InputOk`'s `char szText[11]` for
//!   any trade gold `>= 1,000` and `.rodata` mutation hazards).
//! - Eliminates `size_t` `0 - 1` wraparound and 32-bit `atoi()` truncation on 64-bit EXP.
//! - Stores font colors by value without self-referential `pFont = &m_Font` pointers.

/// Thousands-separator formatting mode matching `SText::m_cComma`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum CommaMode {
    /// Raw text after underscore-to-space normalization (`m_cComma == 0`).
    #[default]
    None = 0,
    /// Single string with thousands commas and preserved space padding (`m_cComma == 1`).
    Plain = 1,
    /// 4-segment color-coded thousands split (`m_cComma == 2`).
    Segmented4 = 2,
}

impl CommaMode {
    /// Converts a legacy `m_cComma` byte into a typed [`CommaMode`].
    #[must_use]
    pub const fn from_raw(v: i8) -> Self {
        match v {
            1 => Self::Plain,
            2 => Self::Segmented4,
            _ => Self::None,
        }
    }
}

/// Returns the slice of `buf` up to the first NUL byte (`0`).
#[must_use]
#[inline]
pub fn cstr_slice(buf: &[u8]) -> &[u8] {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..end]
}

/// Copies `src` (up to NUL or `dst.len() - 1`) into `dst` and writes a trailing NUL byte.
#[inline]
pub fn copy_cstr(dst: &mut [u8], src: &[u8]) -> usize {
    if dst.is_empty() {
        return 0;
    }
    let clean = cstr_slice(src);
    let n = clean.len().min(dst.len() - 1);
    dst[..n].copy_from_slice(&clean[..n]);
    dst[n] = 0;
    n
}

/// Adjusts an ARGB font color for high screen brightness (`RenderDevice::m_nBright > 58`),
/// matching `SText::SetTextColor` bit-for-bit.
///
/// # Examples
///
/// ```
/// use tmclient_ui::text_format::compute_bright_text_color;
/// assert_eq!(compute_bright_text_color(0xFFAA_BBCC, 58), 0xFFAA_BBCC);
/// assert_eq!(compute_bright_text_color(0xFF20_1005, 80), 0xFF00_0000);
/// ```
#[must_use]
#[inline]
pub const fn compute_bright_text_color(color: u32, device_bright: i32) -> u32 {
    if device_bright > 58 {
        let delta = device_bright - 40;
        let r0 = ((color >> 16) & 0xFF) as i32 - delta;
        let g0 = ((color >> 8) & 0xFF) as i32 - delta;
        let b0 = (color & 0xFF) as i32 - delta;
        let r = if r0 < 0 { 0 } else { r0 as u32 };
        let g = if g0 < 0 { 0 } else { g0 as u32 };
        let b = if b0 < 0 { 0 } else { b0 as u32 };
        (color & 0xFF00_0000) | (r << 16) | (g << 8) | b
    } else {
        color
    }
}

/// Value-semantic state of an `SText` widget (4 text segments + 4 font colors).
#[derive(Clone, Debug)]
pub struct STextState {
    pub comma_mode: CommaMode,
    pub gc_color: u32,
    pub font_colors: [u32; 4],
    pub check_zero: i32,
    pub primary: [u8; 256],
    pub seg2: [u8; 256],
    pub seg3: [u8; 256],
    pub seg4: [u8; 256],
}

impl Default for STextState {
    fn default() -> Self {
        Self {
            comma_mode: CommaMode::None,
            gc_color: 0xFFFF_FFFF,
            font_colors: [0xFFFF_FFFF; 4],
            check_zero: 0,
            primary: [0; 256],
            seg2: [0; 256],
            seg3: [0; 256],
            seg4: [0; 256],
        }
    }
}

impl STextState {
    /// Resets text terminators and colors in `O(1)` without zeroing 1 KB of payload bytes.
    #[inline]
    pub fn reset(&mut self) {
        self.comma_mode = CommaMode::None;
        self.gc_color = 0xFFFF_FFFF;
        self.font_colors = [0xFFFF_FFFF; 4];
        self.check_zero = 0;
        self.primary[0] = 0;
        self.seg2[0] = 0;
        self.seg3[0] = 0;
        self.seg4[0] = 0;
    }

    /// Returns the primary NUL-terminated text slice.
    #[must_use]
    pub fn text(&self) -> &[u8] {
        cstr_slice(&self.primary)
    }

    /// Updates `gc_color` and `font_colors[0]` using [`compute_bright_text_color`].
    pub fn set_text_color(&mut self, color: u32, device_bright: i32) {
        let adj = compute_bright_text_color(color, device_bright);
        self.gc_color = adj;
        self.font_colors[0] = adj;
    }

    /// Formats `input` into internal 256-byte buffers without mutating `input`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tmclient_ui::text_format::{CommaMode, STextState};
    /// let mut st = STextState::default();
    /// st.comma_mode = CommaMode::Plain;
    /// // Safe even on a tiny 10-byte slice that overflowed C++ char szText[11]:
    /// st.set_text(Some(b"   1250000"), 0);
    /// assert_eq!(st.text(), b"   1,250,000");
    /// ```
    pub fn set_text(&mut self, input: Option<&[u8]>, check_zero: i32) {
        let mut work = [0_u8; 256];
        let mut is_null_or_single_space = true;

        if let Some(raw) = input {
            let n = copy_cstr(&mut work, raw);
            for b in &mut work[..n] {
                if *b == b'_' {
                    *b = b' ';
                }
            }
            if &work[..n] != b" " {
                is_null_or_single_space = false;
            }
        }

        if is_null_or_single_space {
            self.primary[0] = 0;
            self.font_colors[0] = self.gc_color;
            self.check_zero = check_zero;
            if self.comma_mode == CommaMode::Segmented4 {
                self.seg2[0] = 0;
                self.seg3[0] = 0;
                self.seg4[0] = 0;
                self.font_colors[1] = 0xFF88_FF88;
                self.font_colors[2] = 0xFFFF_FF66;
                self.font_colors[3] = 0xFFFF_FFFF;
            }
            return;
        }

        let work_len = cstr_slice(&work).len();
        if self.comma_mode == CommaMode::None && self.text() == &work[..work_len] {
            return;
        }

        if work_len > 0 && matches!(self.comma_mode, CommaMode::Plain | CommaMode::Segmented4) {
            let all_digits_or_spaces = work[..work_len].iter().all(|&b| b.is_ascii_digit() || b == b' ');
            let has_nonzero_digit = work[..work_len].iter().any(|&b| (b'1'..=b'9').contains(&b));

            if all_digits_or_spaces && has_nonzero_digit {
                let mut digits = [0_u8; 256];
                let mut d_len = 0_usize;
                let mut space_count = 0_usize;
                for &b in &work[..work_len] {
                    if b == b' ' {
                        space_count += 1;
                    } else if d_len < 255 {
                        digits[d_len] = b;
                        d_len += 1;
                    }
                }

                let mut formatted = [0_u8; 256];
                let mut f_len = 0_usize;
                let pad = space_count.min(255);
                formatted[..pad].fill(b' ');
                f_len += pad;

                for (idx, &d) in digits[..d_len].iter().enumerate() {
                    if idx > 0 && (d_len - idx).is_multiple_of(3) && f_len < 255 {
                        formatted[f_len] = b',';
                        f_len += 1;
                    }
                    if f_len < 255 {
                        formatted[f_len] = d;
                        f_len += 1;
                    }
                }
                formatted[f_len] = 0;
                work = formatted;
            }
        }

        let final_len = cstr_slice(&work).len().min(255);
        self.primary[..final_len].copy_from_slice(&work[..final_len]);
        self.primary[final_len] = 0;
        self.font_colors[0] = self.gc_color;
        self.check_zero = check_zero;

        if self.comma_mode == CommaMode::Segmented4 {
            let mut lens = [0_usize; 4];
            let mut comma_count = 0_usize;
            for &b in &work[..final_len] {
                if b == b',' {
                    comma_count += 1;
                }
                let slot = comma_count.min(3);
                let dst = match slot {
                    0 => &mut self.primary,
                    1 => &mut self.seg2,
                    2 => &mut self.seg3,
                    _ => &mut self.seg4,
                };
                let pos = lens[slot];
                if pos < 255 {
                    dst[pos] = b;
                    lens[slot] = pos + 1;
                }
            }
            self.primary[lens[0]] = 0;
            self.seg2[lens[1]] = 0;
            self.seg3[lens[2]] = 0;
            self.seg4[lens[3]] = 0;
            self.font_colors = [0xFFDD_FFDD, 0xFF88_FF88, 0xFFFF_FF66, 0xFFFF_FFFF];
        }
    }
}

/// Formats a `printf`-style integer template from `strdef.bin` (`%d`, `%3d`, `%10d`, `%lld`, `%%`)
/// into `out` without `unsafe` or heap allocations.
pub fn format_c_int_template(tmpl: &[u8], args: &[i64], out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let src = cstr_slice(tmpl);
    let cap = out.len() - 1;
    let mut pos = 0_usize;
    let mut i = 0_usize;
    let mut arg_idx = 0_usize;

    while i < src.len() && pos < cap {
        if src[i] != b'%' {
            out[pos] = src[i];
            pos += 1;
            i += 1;
            continue;
        }
        i += 1;
        if i < src.len() && src[i] == b'%' {
            out[pos] = b'%';
            pos += 1;
            i += 1;
            continue;
        }
        let mut zero_pad = false;
        if i < src.len() && src[i] == b'0' {
            zero_pad = true;
            i += 1;
        }
        let mut width = 0_usize;
        while i < src.len() && src[i].is_ascii_digit() {
            width = width.saturating_mul(10).saturating_add((src[i] - b'0') as usize);
            i += 1;
        }
        if src[i..].starts_with(b"lld") || src[i..].starts_with(b"llu") {
            i += 3;
        } else if src[i..].starts_with(b"I64d") || src[i..].starts_with(b"I64u") {
            i += 4;
        } else if i < src.len() {
            i += 1;
        }
        let val = args.get(arg_idx).copied().unwrap_or(0);
        arg_idx += 1;
        pos += write_padded_i64(&mut out[pos..cap], val, width, if zero_pad { b'0' } else { b' ' });
    }
    out[pos] = 0;
    pos
}

/// Writes `val` in base-10 ASCII into `dst`, left-padded to `min_width` with `pad_byte`.
pub fn write_padded_i64(dst: &mut [u8], val: i64, min_width: usize, pad_byte: u8) -> usize {
    let mut rev = [0_u8; 24];
    let mut n = 0_usize;
    let neg = val < 0;
    let mut mag: u64 = val.unsigned_abs();
    if mag == 0 {
        rev[0] = b'0';
        n = 1;
    } else {
        while mag > 0 {
            rev[n] = b'0' + (mag % 10) as u8;
            mag /= 10;
            n += 1;
        }
    }
    if neg && pad_byte == b' ' {
        rev[n] = b'-';
        n += 1;
    }
    let total_pad = min_width.saturating_sub(n + usize::from(neg && pad_byte == b'0'));
    let mut out_pos = 0_usize;
    if neg && pad_byte == b'0' && out_pos < dst.len() {
        dst[out_pos] = b'-';
        out_pos += 1;
    }
    for _ in 0..total_pad {
        if out_pos >= dst.len() {
            return out_pos;
        }
        dst[out_pos] = pad_byte;
        out_pos += 1;
    }
    for &b in rev[..n].iter().rev() {
        if out_pos >= dst.len() {
            break;
        }
        dst[out_pos] = b;
        out_pos += 1;
    }
    out_pos
}
