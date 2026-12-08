//! Safe parser for WYD `.msa` static and effect meshes (`TMMesh::LoadMsa`) and
//! `Mesh\MeshList.txt` index tables.
//!
//! ## Latent Bugs Eliminated
//! - **Division by zero on `m_sizeVertex == 0`** (`TMMesh.cpp:630`).
//! - **Unbounded `m_AttRange[32]` `fread` overflow** (`TMMesh.cpp:497`) when `m_dwAttCount > 32`.
//! - **Past-NUL read `&szFileName[nIndex + 2]` & `szPathName[24]` overflow** (`TMMesh.cpp:503-508`).
//! - **Vertex `#1` OOB seed read, uninitialized last-vertex `(tu2, tv2)`, and off-by-one AABB**
//!   (`TMMesh.cpp:676-703`): legacy code seeded AABB from vertex `#1` (reading past VRAM on
//!   1-vertex meshes) and iterated `0..nNumVertex - 1`, leaving the last vertex's secondary UVs
//!   uninitialized and excluded from `m_fMin*..m_fMax*`.

use crate::binary_cursor::BinaryCursor;
use crate::error::AssetError;

/// Maximum attribute ranges supported per `TMMesh` (`m_AttRange[32]`).
pub const MAX_MSA_ATTRIBUTES: usize = 32;
/// Maximum common mesh entries in `MeshManager::m_stCommonMesh`.
pub const MAX_COMMON_MESH: usize = 4096;

/// Direct3D `D3DXATTRIBUTERANGE` sub-mesh draw span (`20` bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MsaAttributeRange {
    /// Material/attribute subset identifier.
    pub attrib_id: u32,
    /// Starting triangle index (`FaceStart`).
    pub face_start: u32,
    /// Triangle primitive count (`FaceCount`).
    pub face_count: u32,
    /// Starting vertex index (`VertexStart`).
    pub vertex_start: u32,
    /// Vertex count (`VertexCount`).
    pub vertex_count: u32,
}

/// 3D axis-aligned bounding box, geometric center, and cull radius (`>= 1.0`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshBounds3 {
    /// Minimum X coordinate across all vertices.
    pub min_x: f32,
    /// Maximum X coordinate across all vertices.
    pub max_x: f32,
    /// Minimum Y coordinate across all vertices.
    pub min_y: f32,
    /// Maximum Y coordinate across all vertices.
    pub max_y: f32,
    /// Minimum Z coordinate across all vertices.
    pub min_z: f32,
    /// Maximum Z coordinate across all vertices.
    pub max_z: f32,
    /// Bounding-box midpoint `((max + min) * 0.5)`.
    pub center: [f32; 3],
    /// Maximum absolute coordinate magnitude (floored at `1.0`).
    pub radius: f32,
}

impl Default for MeshBounds3 {
    fn default() -> Self {
        Self {
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
            min_z: 0.0,
            max_z: 0.0,
            center: [0.0; 3],
            radius: 1.0,
        }
    }
}

/// Computes bug-free 3D bounds over `vertex_count` vertices stored with `floats_per_vertex` stride.
pub fn compute_bounds_from_floats(vbuf: &[f32], floats_per_vertex: usize, vertex_count: usize) -> MeshBounds3 {
    if vertex_count == 0 || floats_per_vertex < 3 || vbuf.len() < vertex_count * floats_per_vertex {
        return MeshBounds3::default();
    }
    let mut min_x = vbuf[0];
    let mut max_x = min_x;
    let mut min_y = vbuf[1];
    let mut max_y = min_y;
    let mut min_z = vbuf[2];
    let mut max_z = min_z;

    for vtx in vbuf.chunks_exact(floats_per_vertex).take(vertex_count) {
        let (vx, vy, vz) = (vtx[0], vtx[1], vtx[2]);
        if vx < min_x {
            min_x = vx;
        }
        if vx > max_x {
            max_x = vx;
        }
        if vy < min_y {
            min_y = vy;
        }
        if vy > max_y {
            max_y = vy;
        }
        if vz < min_z {
            min_z = vz;
        }
        if vz > max_z {
            max_z = vz;
        }
    }

    let mut radius = 1.0_f32;
    for c in [
        max_x.abs(),
        min_x.abs(),
        max_y.abs(),
        min_y.abs(),
        max_z.abs(),
        min_z.abs(),
    ] {
        if c > radius {
            radius = c;
        }
    }
    MeshBounds3 {
        min_x,
        max_x,
        min_y,
        max_y,
        min_z,
        max_z,
        center: [(max_x + min_x) * 0.5, (max_y + min_y) * 0.5, (max_z + min_z) * 0.5],
        radius,
    }
}

/// Reusable arena holding decoded `.msa` attributes, texture stems, `u16` indices, and `f32` vertices.
#[derive(Debug, Clone, Default)]
pub struct ParsedMsaMesh {
    /// Output Direct3D Flexible Vertex Format (`322` unchanged, otherwise `src_fvf + 256`).
    pub dst_fvf: u32,
    /// Output byte stride per vertex (`src_stride` if `src_fvf == 322`, else `src_stride + 8`).
    pub dst_vertex_size: u32,
    /// Number of vertices in `vertices_f32` (`vertices_f32.len() / (dst_vertex_size / 4)`).
    pub vertex_count: u32,
    /// Whether the `.msa` path resides in the `effect\` namespace.
    pub is_effect_namespace: bool,
    /// Fallback stem extracted from the `.msa` file name itself (without directory or `.msa`).
    pub file_stem: String,
    /// Sub-mesh attribute ranges (`1..=32`).
    pub attributes: Vec<MsaAttributeRange>,
    /// Cleaned texture stems (without directory or extension) per attribute range.
    pub texture_stems: Vec<String>,
    /// 16-bit triangle index buffer (`ib_bytes / 2` elements).
    pub indices_u16: Vec<u16>,
    /// Expanded IEEE-754 `f32` vertex buffer ready for `IDirect3DVertexBuffer9` upload.
    pub vertices_f32: Vec<f32>,
    /// Full-mesh bounding box, center, and cull radius.
    pub bounds: MeshBounds3,
}

/// Splits a `.msa` relative path (e.g. `"effect\\\\fireeagle.msa"` or `"mesh\\Bownew1.msa"`)
/// into `(is_effect_dir, base_stem)` safely without assuming backslashes exist.
pub fn split_msa_path_namespace_and_stem(file_path: &str) -> (bool, &str) {
    let first_sep = file_path.find(['\\', '/']);
    let is_effect = first_sep
        .map(|idx| file_path[..idx].eq_ignore_ascii_case("effect"))
        .unwrap_or(false);
    let base = file_path
        .rsplit(['\\', '/'])
        .find(|seg| !seg.is_empty())
        .unwrap_or(file_path);
    let stem = base.split('.').next().unwrap_or(base);
    (is_effect, stem)
}

#[inline]
fn extract_raw11_stem(raw11: &[u8]) -> &str {
    let nul = raw11.iter().position(|&b| b == 0).unwrap_or(raw11.len());
    let s = core::str::from_utf8(&raw11[..nul]).unwrap_or("");
    let base = s.rsplit(['\\', '/']).next().unwrap_or(s);
    base.split('.').next().unwrap_or(base)
}

/// Decodes a binary `.msa` buffer into a reusable [`ParsedMsaMesh`] arena with zero per-vertex
/// heap allocations when `out` has warm capacity.
///
/// # Examples
///
/// ```
/// use tmclient_assets::msa_parser::{ParsedMsaMesh, parse_msa_into};
///
/// let mut bin = Vec::new();
/// bin.extend_from_slice(&274_u32.to_le_bytes()); // FVF 274 -> expanded to 530 (+2 floats)
/// bin.extend_from_slice(&32_u32.to_le_bytes());  // 32B = 8 floats (pos3, norm3, uv2)
/// bin.extend_from_slice(&1_u32.to_le_bytes());   // 1 attribute range
/// for v in [0_u32, 0, 1, 0, 1] {
///     bin.extend_from_slice(&v.to_le_bytes());
/// }
/// bin.extend_from_slice(b"Bownew1.tga"); // 11-byte embedded texture name
/// bin.extend_from_slice(&6_u32.to_le_bytes());   // 3 u16 indices
/// for idx in [0_u16, 0, 0] {
///     bin.extend_from_slice(&idx.to_le_bytes());
/// }
/// bin.extend_from_slice(&32_u32.to_le_bytes());  // 1 vertex * 32 bytes
/// for f in [2.0_f32, -3.0, 4.0, 0.0, 1.0, 0.0, 0.25, 0.75] {
///     bin.extend_from_slice(&f.to_le_bytes());
/// }
///
/// let mut mesh = ParsedMsaMesh::default();
/// parse_msa_into("mesh\\Bownew1.msa", &bin, &mut mesh).unwrap();
/// assert_eq!((mesh.dst_fvf, mesh.dst_vertex_size, mesh.vertex_count), (530, 40, 1));
/// assert_eq!(&mesh.vertices_f32[8..10], &[0.25, 0.75]); // last vertex UV2 initialized!
/// assert_eq!(mesh.bounds.radius, 4.0);
/// ```
pub fn parse_msa_into(file_path: &str, buf: &[u8], out: &mut ParsedMsaMesh) -> Result<(), AssetError> {
    if file_path.is_empty() {
        return Err(AssetError::InvalidHeader {
            reason: "empty msa file path",
        });
    }
    let mut cur = BinaryCursor::new(buf);
    let src_fvf = cur.read_u32_le("msa dwFVF")?;
    let src_vtx_sz = cur.read_u32_le("msa m_sizeVertex")?;
    let att_cnt = cur.read_u32_le("msa m_dwAttCount")?;

    if src_vtx_sz < 12 || (src_vtx_sz & 3) != 0 {
        return Err(AssetError::InvalidVertexStride { stride: src_vtx_sz });
    }
    if att_cnt == 0 || (att_cnt as usize) > MAX_MSA_ATTRIBUTES {
        return Err(AssetError::AttributeCountOverflow { count: att_cnt });
    }

    let (is_effect, file_stem) = split_msa_path_namespace_and_stem(file_path);
    let aa_override = file_stem.as_bytes().starts_with(b"aa");

    out.is_effect_namespace = is_effect;
    out.file_stem.clear();
    out.file_stem.push_str(file_stem);
    out.attributes.clear();
    out.texture_stems.clear();

    for _ in 0..att_cnt {
        out.attributes.push(MsaAttributeRange {
            attrib_id: cur.read_u32_le("msa AttribId")?,
            face_start: cur.read_u32_le("msa FaceStart")?,
            face_count: cur.read_u32_le("msa FaceCount")?,
            vertex_start: cur.read_u32_le("msa VertexStart")?,
            vertex_count: cur.read_u32_le("msa VertexCount")?,
        });
    }

    for _ in 0..att_cnt {
        let raw11 = cur.read_slice(11, "msa 11-byte texture name")?;
        let stem = if aa_override {
            file_stem
        } else {
            let s = extract_raw11_stem(raw11);
            if s.is_empty() { file_stem } else { s }
        };
        out.texture_stems.push(stem.to_owned());
    }

    let ib_bytes = cur.read_u32_le("msa index buffer byte size")? as usize;
    if (ib_bytes & 1) != 0 {
        return Err(AssetError::InvalidHeader {
            reason: "msa odd index buffer byte size",
        });
    }
    let ib_raw = cur.read_slice(ib_bytes, "msa index buffer payload")?;
    out.indices_u16.clear();
    out.indices_u16.reserve(ib_bytes / 2);
    for &pair in ib_raw.as_chunks::<2>().0 {
        out.indices_u16.push(u16::from_le_bytes(pair));
    }

    let vb_bytes = cur.read_u32_le("msa vertex buffer byte size")? as usize;
    let vb_raw = cur.read_slice(vb_bytes, "msa vertex buffer payload")?;

    let vtx_sz = src_vtx_sz as usize;
    let num_vtx = vb_bytes / vtx_sz;
    let src_floats = vtx_sz / 4;
    let (dst_fvf, added_floats) = if src_fvf == 322 {
        (src_fvf, 0_usize)
    } else {
        (src_fvf.wrapping_add(256), 2_usize)
    };
    let dst_floats = src_floats + added_floats;

    out.dst_fvf = dst_fvf;
    out.dst_vertex_size = (dst_floats * 4) as u32;
    out.vertex_count = num_vtx as u32;

    out.vertices_f32.clear();
    out.vertices_f32.resize(num_vtx * dst_floats, 0.0);

    for (v_src, v_dst) in vb_raw
        .chunks_exact(vtx_sz)
        .zip(out.vertices_f32.chunks_exact_mut(dst_floats))
    {
        for (&f_src, f_dst) in v_src.as_chunks::<4>().0.iter().zip(v_dst.iter_mut()) {
            *f_dst = f32::from_le_bytes(f_src);
        }
        if dst_fvf == 530 && dst_floats >= 10 {
            v_dst[8] = v_dst[6];
            v_dst[9] = v_dst[7];
        }
    }

    out.bounds = compute_bounds_from_floats(&out.vertices_f32, dst_floats, num_vtx);
    Ok(())
}

/// Convenience allocating wrapper around [`parse_msa_into`].
pub fn parse_msa(file_path: &str, buf: &[u8]) -> Result<ParsedMsaMesh, AssetError> {
    let mut out = ParsedMsaMesh::default();
    parse_msa_into(file_path, buf, &mut out)?;
    Ok(out)
}

/// Parses `Mesh\MeshList.txt` (`"<index> <path>"` lines) into a `4,096`-slot path table.
pub fn parse_common_mesh_list(text: &str) -> Vec<Option<String>> {
    let mut table = vec![None; MAX_COMMON_MESH];
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(idx_str), Some(path_str)) = (parts.next(), parts.next()) else {
            continue;
        };
        if let Ok(idx) = idx_str.parse::<usize>()
            && idx < MAX_COMMON_MESH
        {
            table[idx] = Some(path_str.to_owned());
        }
    }
    table
}
