//! String search, bloom masks, dot-separated counter formatting, and zero-allocation
//! stack-buffer loot summaries (`client/src/ui/QolHub.cpp:173-280`).
//!
//! # Examples
//!
//! ```
//! use tmclient_gameplay::qol_catalog::{LOOT_GRADE_ALL, LOOT_GRADE_D, LOOT_GRADE_F, LOOT_QUALITY_ALL, LOOT_QUALITY_ARCANE};
//! use tmclient_gameplay::qol_format::{
//!     contains_case_insensitive, format_grade_summary, format_quality_summary, format_uint_with_dots,
//! };
//!
//! assert!(contains_case_insensitive("Nippleheim (Gelo)", "gelo"));
//! assert_eq!(format_uint_with_dots(0), "0");
//! assert_eq!(format_uint_with_dots(987_654_321), "987.654.321");
//! assert_eq!(format_grade_summary(LOOT_GRADE_ALL), "Grades: Todas (A-F)");
//! assert_eq!(format_grade_summary(LOOT_GRADE_D | LOOT_GRADE_F), "Grades: D F");
//! assert_eq!(format_quality_summary(LOOT_QUALITY_ALL), "Qualidades: Todas");
//! assert_eq!(format_quality_summary(LOOT_QUALITY_ARCANE), "Qualidades: Arc");
//! ```

use crate::qol_catalog::{LOOT_GRADE_ALL, LOOT_QUALITY_ALL, QUALITY_SHORT_LABELS, QolTpDestination};

/// Computes a lossless 64-bit ASCII-lowercased byte-presence bloom mask (`bit = lower(b) & 63`).
#[inline]
pub fn ascii_bloom_mask(bytes: &[u8]) -> u64 {
    let mut mask = 0u64;
    for &b in bytes {
        let low = b.to_ascii_lowercase();
        mask |= 1u64 << (low & 63);
    }
    mask
}

/// Substring search over already ASCII-lowercased byte slices (`needle` non-empty).
#[inline]
pub fn contains_prelowered(haystack_lower: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.len() > haystack_lower.len() {
        return false;
    }
    let first = needle_lower[0];
    let rest = &needle_lower[1..];
    let end = haystack_lower.len() - needle_lower.len();
    for i in 0..=end {
        if haystack_lower[i] == first && &haystack_lower[i + 1..i + 1 + rest.len()] == rest {
            return true;
        }
    }
    false
}

/// Scalar ASCII case-insensitive substring check (`ContainsCaseInsensitive`, `QolHub.cpp:173-196`).
pub fn contains_case_insensitive(haystack: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return true;
    }
    let hb = haystack.as_bytes();
    if nb.len() > hb.len() {
        return false;
    }
    let limit = hb.len() - nb.len();
    for start in 0..=limit {
        let mut matched = true;
        for i in 0..nb.len() {
            if !hb[start + i].eq_ignore_ascii_case(&nb[i]) {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

/// Scalar destination search across `name` and `desc_line1..3` (`MatchesSearch`, `QolHub.cpp:198-206`).
pub fn matches_search_scalar(dest: &QolTpDestination, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    contains_case_insensitive(dest.name, query)
        || contains_case_insensitive(dest.desc_line1, query)
        || contains_case_insensitive(dest.desc_line2, query)
        || contains_case_insensitive(dest.desc_line3, query)
}

/// Formats `value` with `.` thousand separators into `out` without heap allocation.
#[inline]
pub fn write_uint_with_dots(mut value: u32, out: &mut [u8; 16]) -> &str {
    if value == 0 {
        out[0] = b'0';
        return "0";
    }
    let mut digits = [0u8; 10];
    let mut dlen = 0usize;
    while value > 0 {
        digits[dlen] = b'0' + (value % 10) as u8;
        value /= 10;
        dlen += 1;
    }
    let mut pos = 0usize;
    for i in 0..dlen {
        let rem = dlen - i;
        if i > 0 && rem.is_multiple_of(3) {
            out[pos] = b'.';
            pos += 1;
        }
        out[pos] = digits[dlen - 1 - i];
        pos += 1;
    }
    core::str::from_utf8(&out[..pos]).unwrap_or("0")
}

/// Formats an `u32` with `.` thousand separators (`FormatUintWithDots`, `QolHub.cpp:208-222`).
pub fn format_uint_with_dots(value: u32) -> String {
    let mut buf = [0u8; 16];
    write_uint_with_dots(value, &mut buf).to_owned()
}

/// Zero-allocation stack-buffer grade summary (`FormatGradeSummary`).
#[inline]
pub fn write_grade_summary(grade_mask: u8, buf: &mut [u8; 32]) -> &[u8] {
    let masked = grade_mask & LOOT_GRADE_ALL;
    if masked == LOOT_GRADE_ALL {
        return b"Grades: Todas (A-F)";
    }
    if masked == 0 {
        return b"Grades: Nenhuma";
    }
    buf[..8].copy_from_slice(b"Grades: ");
    let mut pos = 8usize;
    for i in 0..6u8 {
        if (masked & (1u8 << i)) != 0 {
            if pos > 8 {
                buf[pos] = b' ';
                pos += 1;
            }
            buf[pos] = b'A' + i;
            pos += 1;
        }
    }
    &buf[..pos]
}

/// Zero-allocation stack-buffer armor quality summary (`FormatQualitySummary`).
#[inline]
pub fn write_quality_summary(quality_mask: u8, buf: &mut [u8; 48]) -> &[u8] {
    let masked = quality_mask & LOOT_QUALITY_ALL;
    if masked == LOOT_QUALITY_ALL {
        return b"Qualidades: Todas";
    }
    if masked == 0 {
        return b"Qualidades: Nenhuma";
    }
    buf[..12].copy_from_slice(b"Qualidades: ");
    let mut pos = 12usize;
    for (i, label) in QUALITY_SHORT_LABELS.iter().enumerate() {
        if (masked & (1u8 << i)) != 0 {
            if pos > 12 {
                buf[pos] = b'/';
                pos += 1;
            }
            let lb = label.as_bytes();
            buf[pos..pos + lb.len()].copy_from_slice(lb);
            pos += lb.len();
        }
    }
    &buf[..pos]
}

/// Zero-allocation stack-buffer HUD tooltip formatter (`QolHub.cpp:405-413`).
#[inline]
pub fn write_hud_tooltip(enabled: bool, sold_count: u32, gold_earned: u32, buf: &mut [u8; 128]) -> &[u8] {
    let mut s_buf = [0u8; 16];
    let mut g_buf = [0u8; 16];
    let sold = write_uint_with_dots(sold_count, &mut s_buf).as_bytes();
    let gold = write_uint_with_dots(gold_earned, &mut g_buf).as_bytes();
    let p1: &[u8] = if enabled {
        b"Hub de Qualidade de Vida [F5]\nFiltro de Drop: ATIVO\nFiltrados: "
    } else {
        b"Hub de Qualidade de Vida [F5]\nFiltro de Drop: Desativado\nFiltrados: "
    };
    let mut pos = p1.len();
    buf[..pos].copy_from_slice(p1);
    buf[pos..pos + sold.len()].copy_from_slice(sold);
    pos += sold.len();
    buf[pos..pos + 10].copy_from_slice(b" | Gold: +");
    pos += 10;
    buf[pos..pos + gold.len()].copy_from_slice(gold);
    pos += gold.len();
    &buf[..pos]
}

/// Formats active equipment grade bitmask (`FormatGradeSummary`).
pub fn format_grade_summary(grade_mask: u8) -> String {
    let mut buf = [0u8; 32];
    String::from_utf8_lossy(write_grade_summary(grade_mask, &mut buf)).into_owned()
}

/// Formats active armor quality bitmask (`FormatQualitySummary`).
pub fn format_quality_summary(quality_mask: u8) -> String {
    let mut buf = [0u8; 48];
    String::from_utf8_lossy(write_quality_summary(quality_mask, &mut buf)).into_owned()
}

/// Formats the HUD `[F5]` button hover tooltip (`QolHub.cpp:405-413`).
pub fn format_hud_tooltip(enabled: bool, sold_count: u32, gold_earned: u32) -> String {
    let mut buf = [0u8; 128];
    String::from_utf8_lossy(write_hud_tooltip(enabled, sold_count, gold_earned, &mut buf)).into_owned()
}
