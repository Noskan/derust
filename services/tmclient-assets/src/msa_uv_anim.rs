//! Multi-pass UV scroll animation kernel for `FVF == 530` (`RDVERTEX2`, 10-float stride)
//! static and effect `.msa` meshes (`TMMesh::Render` lines 71–152).
//!
//! Clamps every `MsaAttributeRange` (`VertexStart..VertexStart + VertexCount`) to the
//! actual vertex buffer length so malformed `.msa` ranges can never write out of bounds.

use crate::msa_parser::MsaAttributeRange;

/// Float count of an expanded `RDVERTEX2` (`pos[3]`, `normal[3]`, `tu1, tv1`, `tu2, tv2`).
pub const RDVERTEX2_FLOATS: usize = 10;

/// Steps in-place secondary/primary UV scroll coordinates on an `FVF == 530` vertex buffer
/// according to `c_multi` (`1..=7`, `100`, `101`) and `server_time_ms`.
///
/// Returns the number of vertices updated (`0` when `c_multi == 0` or `dst_fvf != 530`).
///
/// # Examples
///
/// ```
/// use tmclient_assets::msa_parser::MsaAttributeRange;
/// use tmclient_assets::msa_uv_anim::step_msa_uv_scroll;
///
/// let mut vbuf = [0.0_f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.25, 0.5, 0.25, 0.5];
/// let ranges = [MsaAttributeRange {
///     attrib_id: 0,
///     face_start: 0,
///     face_count: 1,
///     vertex_start: 0,
///     vertex_count: 1,
/// }];
/// let mut first = true;
/// let updated = step_msa_uv_scroll(&mut vbuf, 530, &ranges, 1, 1000, &mut first);
/// assert_eq!(updated, 1);
/// assert!((vbuf[8] - 0.5).abs() < 1e-6);
/// assert!((vbuf[9] - 0.75).abs() < 1e-6);
/// ```
pub fn step_msa_uv_scroll(
    vertices_f32: &mut [f32],
    dst_fvf: u32,
    ranges: &[MsaAttributeRange],
    c_multi: u8,
    server_time_ms: u32,
    first_frame: &mut bool,
) -> usize {
    if c_multi == 0 || dst_fvf != 530 {
        return 0;
    }
    let total_vtx = vertices_f32.len() / RDVERTEX2_FLOATS;
    if total_vtx == 0 {
        return 0;
    }
    let progress = if c_multi == 100 {
        ((server_time_ms % 8000) as f32) / 8000.0
    } else {
        ((server_time_ms % 4000) as f32) / 4000.0
    };

    let mut updated = 0_usize;
    for ar in ranges {
        let start = (ar.vertex_start as usize).min(total_vtx);
        let end = start.saturating_add(ar.vertex_count as usize).min(total_vtx);
        if start >= end {
            continue;
        }
        let span = &mut vertices_f32[start * RDVERTEX2_FLOATS..end * RDVERTEX2_FLOATS];
        let v_chunks = span.as_chunks_mut::<RDVERTEX2_FLOATS>().0;
        match c_multi {
            1 => {
                for v in v_chunks {
                    v[8] = v[6] + progress;
                    v[9] = v[7] + progress;
                }
            }
            2 => {
                for v in v_chunks {
                    v[8] = v[6] + progress;
                }
            }
            3 => {
                for v in v_chunks {
                    v[9] = v[7] + progress;
                }
            }
            4 => {
                for v in v_chunks {
                    v[8] = v[6] - progress;
                }
            }
            5 => {
                for v in v_chunks {
                    v[9] = v[7] - progress;
                }
            }
            6 => {
                if *first_frame {
                    for v in v_chunks {
                        v[9] = v[7];
                    }
                    *first_frame = false;
                } else {
                    for v in v_chunks {
                        v[7] = v[9] - progress;
                    }
                }
            }
            7 => {
                let delta = (f64::from(progress) * 3.0) as f32;
                for v in v_chunks {
                    v[6] = v[8] - delta;
                }
            }
            100 => {
                let delta = (f64::from(progress) * 2.0) as f32;
                for v in v_chunks {
                    v[6] = v[8] - delta;
                }
            }
            101 => {
                if *first_frame {
                    for v in v_chunks {
                        v[9] = v[7];
                    }
                    *first_frame = false;
                } else {
                    for v in v_chunks {
                        v[7] = v[9] - progress;
                        v[6] = v[8] + progress;
                    }
                }
            }
            _ => continue,
        }
        updated += end - start;
    }
    updated
}
