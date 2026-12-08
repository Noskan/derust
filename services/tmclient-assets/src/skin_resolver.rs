//! Pure Safe Rust character/mount part path, costume, mantle, God2 exception, and
//! animation frame-tick resolver (`TMSkinMesh::RestoreDeviceObjects`, `SetCostume`,
//! `SetOldCostume`, `MantleException`, `God2Exception`, and `FrameMove`).
//!
//! ## Latent Bugs Eliminated
//! - **Off-by-one `<= MAX_BONE_ANIMATION_LIST` (`100`) OOB read** in `TMSkinMesh::FrameMove`
//!   (`TMSkinMesh.cpp:436`).
//! - **Unsigned `dwMod -= 2` underflow (`1u - 2u = 0xFFFFFFFFu`)** on bone slot `49`
//!   (`TMSkinMesh.cpp:440-441`).

use crate::bone_ani::MAX_BONE_ANIMATION_LIST;

/// Returns `true` if `texture` is one of the WYD Global mantle textures (`mt0101170..200.wyt`
/// excluding `194`) mapped to the shared `mesh\mt010131.msh` geometry.
#[inline]
pub fn is_mantle_exception(texture: &str) -> bool {
    let Some(num_str) = texture
        .strip_prefix("mesh\\mt0101")
        .and_then(|s| s.strip_suffix(".wyt"))
    else {
        return false;
    };
    let Ok(id) = num_str.parse::<u32>() else {
        return false;
    };
    (170..=200).contains(&id) && id != 194
}

/// Returns `true` when `ani_name` (e.g. `"mesh\\dr02"`) uses part-1 shared texture
/// numbering (`TMSkinMesh::God2Exception`, `TMSkinMesh.cpp:1946-2003`).
#[inline]
pub fn is_god2_exception(ani_name: &str, part_index: u32) -> bool {
    let b = ani_name.as_bytes();
    if b.len() < 7 {
        return false;
    }
    let (c5, c6) = (b[5], b[6]);
    let c8 = b.get(8).copied().unwrap_or(0);
    if c5 == b'g' || c5 == b'o' {
        return true;
    }
    if c5 == b'd' && c6 == b'r' && c8 == b'2' && part_index == 1 {
        return true;
    }
    if c5 == b'd' && c6 == b'r' && c8 == b'1' {
        return true;
    }
    if c5 == b'b' && c6 == b'd' && part_index == 1 {
        return true;
    }
    if c5 == b'b' && matches!(c6, b'e' | b'o' | b'm' | b'n' | b'l') {
        return true;
    }
    if c5 == b'h' && c6 == b'y' {
        return true;
    }
    if c5 == b's' && c6 == b'p' {
        return true;
    }
    if c5 == b'c' && matches!(c6, b'r' | b'b') {
        return true;
    }
    if c5 == b'w' && matches!(c6, b'b' | b'f') {
        return true;
    }
    if c5 == b'm' && matches!(c6, b'i' | b'o') {
        return true;
    }
    if c5 == b't' && matches!(c6, b'w' | b'r' | b'g') {
        return true;
    }
    if c5 == b'h' && c6 == b's' && part_index == 1 {
        return true;
    }
    (c5 == b'e' && c6 == b't') || (c5 == b'r' && c6 == b'c') || (c5 == b'f' && c6 == b'n')
}

fn step_costume_msh(prefix: &str, num: u32, digits: usize, cos_step: &mut i32) -> String {
    let s = if (1..=6).contains(&*cos_step) { *cos_step } else { 1 };
    *cos_step = if s == 6 { 1 } else { s + 1 };
    if digits == 3 {
        format!("{prefix}{s:02}{num:03}.msh")
    } else {
        format!("{prefix}{s:02}{num:02}.msh")
    }
}

fn patch_tail_digits(s: &mut String, patches: &[(usize, u8)]) {
    let mut bytes = core::mem::take(s).into_bytes();
    let len = bytes.len();
    for &(back_off, ch) in patches {
        if len >= back_off {
            bytes[len - back_off] = ch;
        }
    }
    *s = String::from_utf8(bytes).unwrap_or_default();
}

/// Applies WYD costume mesh/texture overrides (`SetCostume` / `SetOldCostume` / `SetRenewOldCostume`)
/// for `cos_type` (`-1..=34`), advancing `cos_step` (`1..=6 -> 1`).
pub fn apply_costume_override(cos_type: i32, cos_step: &mut i32, tex_out: &mut String, msh_out: &mut String) {
    match cos_type {
        8 | 9 => {
            *tex_out = if cos_type == 9 {
                "mesh\\WhiteSanta.wyt".to_owned()
            } else {
                "mesh\\RedSanta.wyt".to_owned()
            };
            *msh_out = step_costume_msh("mesh\\ch02", 96, 2, cos_step);
        }
        10 | 11 => {
            *tex_out = if cos_type == 11 {
                "mesh\\BlueRudol.wyt".to_owned()
            } else {
                "mesh\\PurpleRudol.wyt".to_owned()
            };
            *msh_out = step_costume_msh("mesh\\ch02", 94, 2, cos_step);
        }
        12 | 13 | 34 => {
            *tex_out = match cos_type {
                13 => "mesh\\WhitePolice.wys",
                34 => "mesh\\GreenPolice.wys",
                _ => "mesh\\BlackPolice.wys",
            }
            .to_owned();
            *msh_out = step_costume_msh("mesh\\ch02", 95, 2, cos_step);
        }
        14 => {
            *tex_out = "mesh\\DeathCos2.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 89, 2, cos_step);
        }
        15 => {
            *tex_out = "mesh\\DeathCos.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch02", 89, 2, cos_step);
        }
        16..=18 => {
            let num = (99 + (cos_type - 16)) as u32;
            let digits = if num >= 100 { 3 } else { 2 };
            *tex_out = if digits == 3 {
                format!("mesh\\ch0101{num:03}.wys")
            } else {
                format!("mesh\\ch0101{num:02}.wys")
            };
            *msh_out = step_costume_msh("mesh\\ch01", num, digits, cos_step);
        }
        19 | 20 => {
            *tex_out = if cos_type == 19 {
                "mesh\\ch0101103.wys".to_owned()
            } else {
                "mesh\\ch0102103.wys".to_owned()
            };
            *msh_out = step_costume_msh("mesh\\ch01", 103, 3, cos_step);
        }
        21 | 22 => {
            *tex_out = "mesh\\ch0101102.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 102, 3, cos_step);
        }
        23 => {
            *tex_out = "mesh\\ch0101104.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 104, 3, cos_step);
        }
        24 => {
            *tex_out = "mesh\\ch0101106.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 106, 3, cos_step);
        }
        25 => {
            *tex_out = "mesh\\ch0101105.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 105, 3, cos_step);
        }
        26..=33 => {
            let num = (107 + (cos_type - 26)) as u32;
            *tex_out = format!("mesh\\ch0101{num:03}.wys");
            *msh_out = step_costume_msh("mesh\\ch01", num, 3, cos_step);
        }
        -1 => {
            *tex_out = "mesh\\ch0101115.wys".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 115, 3, cos_step);
        }
        1 => {
            let s = if (1..=6).contains(&*cos_step) { *cos_step } else { 1 };
            let num = if s <= 2 { 61 } else { 57 };
            *tex_out = format!("mesh\\ch02{s:02}{num:02}.wyt");
            *msh_out = format!("mesh\\ch02{s:02}{num:02}.msh");
            *cos_step = if s == 6 { 1 } else { s + 1 };
        }
        2 => {
            if tex_out.starts_with("mesh\\ch0101") || tex_out.starts_with("mesh\\ch0201") {
                patch_tail_digits(tex_out, &[(9, b'1'), (6, b'3'), (5, b'0')]);
            } else if tex_out.starts_with("mesh\\ch01") || tex_out.starts_with("mesh\\ch02") {
                patch_tail_digits(tex_out, &[(9, b'1'), (6, b'3'), (5, b'1')]);
            }
            if msh_out.starts_with("mesh\\ch0101") || msh_out.starts_with("mesh\\ch0201") {
                patch_tail_digits(msh_out, &[(9, b'1'), (6, b'3'), (5, b'0')]);
            } else if msh_out.starts_with("mesh\\ch01") || msh_out.starts_with("mesh\\ch02") {
                patch_tail_digits(msh_out, &[(9, b'1'), (6, b'3'), (5, b'1')]);
            }
        }
        3 => {
            *tex_out = "mesh\\SpiderCos.wyt".to_owned();
            *msh_out = step_costume_msh("mesh\\ch02", 90, 2, cos_step);
        }
        4 => {
            if tex_out.starts_with("mesh\\ch0102") {
                patch_tail_digits(tex_out, &[(9, b'1'), (7, b'1'), (6, b'3'), (5, b'7')]);
            } else if tex_out.starts_with("mesh\\ch01") || tex_out.starts_with("mesh\\ch02") {
                patch_tail_digits(tex_out, &[(9, b'1'), (6, b'3'), (5, b'7')]);
            }
            if msh_out.starts_with("mesh\\ch01") || msh_out.starts_with("mesh\\ch02") {
                patch_tail_digits(msh_out, &[(9, b'1'), (6, b'3'), (5, b'7')]);
            }
        }
        5 => {
            let s = if (1..=6).contains(&*cos_step) { *cos_step } else { 1 };
            let tex_part = if s == 2 { 1 } else { s };
            *tex_out = format!("mesh\\ch02{tex_part:02}17.wyt");
            *msh_out = format!("mesh\\ch02{s:02}17.msh");
            *cos_step = if s == 6 { 1 } else { s + 1 };
        }
        6 => {
            *tex_out = "mesh\\ch010195.wyt".to_owned();
            *msh_out = step_costume_msh("mesh\\ch01", 95, 2, cos_step);
        }
        7 => {
            let s = if (1..=6).contains(&*cos_step) { *cos_step } else { 1 };
            *tex_out = format!("mesh\\ch02{s:02}97.wyt");
            *msh_out = format!("mesh\\ch02{s:02}97.msh");
            *cos_step = if s == 6 { 1 } else { s + 1 };
        }
        _ => {}
    }
}

/// Input parameters for [`compute_skin_frame_tick`] (`TMSkinMesh::FrameMove`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinFrameParams {
    /// Skeleton slot index (`0..100`).
    pub bone_ani_index: i32,
    /// Current server clock in milliseconds.
    pub server_time_ms: u32,
    /// Animation start timestamp (`m_dwStartTime`).
    pub start_time_ms: u32,
    /// Phase offset (`m_dwStartOffset`).
    pub start_offset_ms: u32,
    /// Milliseconds per animation step (`m_dwFPS`, defaults to `30` if `0`).
    pub fps: u32,
    /// Keyframe cut count for the active clip (`numAniCut[m_nAniIndex]`).
    pub num_ani_cut: u32,
    /// Base keyframe index in the packed matrix buffer (`m_nAniBaseIndex`).
    pub ani_base_index: u32,
    /// Number of bones per keyframe (`numAniFrame`).
    pub num_ani_frame: u32,
}

/// Resolved animation tick address computed by `TMSkinMesh::FrameMove`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinFrameTick {
    /// Intra-clip frame offset (`m_dwOffset = (dwOffset % (4 * dwMod)) / 4`).
    pub frame_offset: u32,
    /// Absolute tick (`frame_offset + ani_base_index`).
    pub tick: u32,
    /// Matrix base address (`num_ani_frame * tick`).
    pub matrix_base_addr: u32,
}

/// Computes the active bone matrix offset for `TMSkinMesh::FrameMove`, fixing both the
/// `bone_ani_index == 100` off-by-one OOB read and the unsigned `dwMod -= 2` underflow
/// on bone slot `49`.
///
/// # Examples
///
/// ```
/// use tmclient_assets::skin_resolver::{SkinFrameParams, compute_skin_frame_tick};
///
/// let underflow_case = SkinFrameParams {
///     bone_ani_index: 49,
///     server_time_ms: 1200,
///     start_time_ms: 0,
///     start_offset_ms: 0,
///     fps: 30,
///     num_ani_cut: 1,
///     ani_base_index: 0,
///     num_ani_frame: 28,
/// };
/// assert_eq!(compute_skin_frame_tick(underflow_case), None);
///
/// let tick = compute_skin_frame_tick(SkinFrameParams {
///     bone_ani_index: 0,
///     num_ani_cut: 10,
///     ani_base_index: 5,
///     server_time_ms: 600,
///     ..underflow_case
/// })
/// .unwrap();
/// assert_eq!((tick.frame_offset, tick.tick, tick.matrix_base_addr), (5, 10, 280));
/// ```
#[inline]
pub fn compute_skin_frame_tick(p: SkinFrameParams) -> Option<SkinFrameTick> {
    if p.bone_ani_index < 0 || (p.bone_ani_index as usize) >= MAX_BONE_ANIMATION_LIST {
        return None;
    }
    let effective_fps = if p.fps == 0 { 30 } else { p.fps };
    let elapsed = p
        .start_time_ms
        .wrapping_add(p.server_time_ms)
        .wrapping_sub(p.start_offset_ms);
    let dw_mod = if p.bone_ani_index == 49 {
        p.num_ani_cut.saturating_sub(2)
    } else {
        p.num_ani_cut
    };
    if dw_mod == 0 {
        return None;
    }
    let span = dw_mod.saturating_mul(4);
    if span == 0 {
        return None;
    }
    let dw_offset = (elapsed / effective_fps) % span;
    let frame_offset = dw_offset / 4;
    let tick = frame_offset.saturating_add(p.ani_base_index);
    let matrix_base_addr = p.num_ani_frame.saturating_mul(tick);
    Some(SkinFrameTick {
        frame_offset,
        tick,
        matrix_base_addr,
    })
}
