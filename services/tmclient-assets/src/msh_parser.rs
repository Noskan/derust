//! Safe parser for WYD `.msh` skeletal skin mesh parts (`CMesh::LoadMesh`).
//!
//! ## Latent Bugs Eliminated
//! - **Fixed 160-byte `m_dwNames` heap buffer overflow** (`CMesh.cpp:848-850`): legacy code
//!   called `malloc(160)` (`40` `DWORD`s) and then `fread(..., 4, m_numPalette, handle)` without
//!   checking `m_numPalette <= 40` (also overflowing `CMesh::m_pBoneOffset[40]` in `LinkBones`).
//! - **Broken `FLT_MIN`/`FLT_MAX` AABB sentinels (`1.175494f` / `3.402823f` missing exponents)
//!   & skipped final vertex (`i < nNumVertex - 1`)** (`TMMesh.cpp:24-29`, `CMesh.cpp:875-890`).

use crate::binary_cursor::BinaryCursor;
use crate::error::AssetError;
use crate::msa_parser::MeshBounds3;

/// Maximum bone palette matrices supported by Direct3D9 vertex shader constants (`40` bones).
pub const MAX_SKIN_PALETTE: usize = 40;

/// 32-byte binary header of a WYD `.msh` skeletal mesh file.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MshHeader {
    /// Parent bone ID (`dwParentID`).
    pub parent_id: u32,
    /// Target bone node ID (`m_dwID`).
    pub bone_id: u32,
    /// Direct3D Flexible Vertex Format (`m_dwFVF`).
    pub fvf: u32,
    /// Byte stride per vertex (`m_sizeVertex`, e.g. `40`, `44`, `48`).
    pub vertex_size: u32,
    /// Per-vertex bone blend weight influence count (`1..=4`).
    pub num_face_influence: u32,
    /// Number of bones in this mesh's inverse-bind offset palette (`0..=40`).
    pub num_palette: u32,
    /// Total vertex count (`VertexCount`).
    pub vertex_count: u32,
    /// Total 16-bit index count (`FaceCount`; triangle count is `index_count / 3`).
    pub index_count: u32,
}

/// Decoded `.msh` skeletal mesh ready for GPU vertex/index buffer upload.
#[derive(Debug, Clone, Default)]
pub struct ParsedSkinMsh {
    /// Validated 32-byte `.msh` header.
    pub header: MshHeader,
    /// Triangle primitive count (`header.index_count / 3`).
    pub num_faces: u32,
    /// Inverse-bind `4x4` bone matrices (`num_palette * 16` IEEE-754 floats).
    pub bone_matrices_f32: Vec<f32>,
    /// Skeleton bone IDs corresponding to each palette slot (`num_palette` `u32`s).
    pub bone_names: Vec<u32>,
    /// Raw little-endian vertex stream (`vertex_count * vertex_size` bytes) for `IDirect3DVertexBuffer9`.
    pub vertex_bytes: Vec<u8>,
    /// Raw little-endian 16-bit index stream (`index_count * 2` bytes) for `IDirect3DIndexBuffer9`.
    pub index_bytes: Vec<u8>,
    /// Exact full-mesh 3D bounding box, center, and cull radius (`0..vertex_count`).
    pub bounds: MeshBounds3,
}

/// Parses a `.msh` byte slice into a reusable [`ParsedSkinMsh`] arena.
///
/// # Examples
///
/// ```
/// use tmclient_assets::msh_parser::{ParsedSkinMsh, parse_msh_into};
///
/// let mut raw = Vec::new();
/// for h in [0_u32, 69, 4376, 12, 2, 1, 2, 3] {
///     raw.extend_from_slice(&h.to_le_bytes());
/// }
/// // 1 bone matrix (16 floats) + 1 bone name
/// for _ in 0..16 {
///     raw.extend_from_slice(&0.0_f32.to_le_bytes());
/// }
/// raw.extend_from_slice(&5_u32.to_le_bytes());
/// // 2 vertices * 12 bytes (x, y, z)
/// for f in [-2.0_f32, 0.5, 1.0, 3.5, -1.0, -0.5] {
///     raw.extend_from_slice(&f.to_le_bytes());
/// }
/// // 3 u16 indices
/// for idx in [0_u16, 1, 0] {
///     raw.extend_from_slice(&idx.to_le_bytes());
/// }
///
/// let mut msh = ParsedSkinMsh::default();
/// parse_msh_into(&raw, &mut msh).unwrap();
/// assert_eq!((msh.header.bone_id, msh.num_faces), (69, 1));
/// assert_eq!((msh.bounds.min_x, msh.bounds.max_x, msh.bounds.radius), (-2.0, 3.5, 3.5));
/// ```
pub fn parse_msh_into(buf: &[u8], out: &mut ParsedSkinMsh) -> Result<(), AssetError> {
    let mut cur = BinaryCursor::new(buf);
    let hdr = MshHeader {
        parent_id: cur.read_u32_le("msh dwParentID")?,
        bone_id: cur.read_u32_le("msh m_dwID")?,
        fvf: cur.read_u32_le("msh m_dwFVF")?,
        vertex_size: cur.read_u32_le("msh m_sizeVertex")?,
        num_face_influence: cur.read_u32_le("msh m_numFaceInflunce")?,
        num_palette: cur.read_u32_le("msh m_numPalette")?,
        vertex_count: cur.read_u32_le("msh VertexCount")?,
        index_count: cur.read_u32_le("msh FaceCount")?,
    };

    if hdr.vertex_size < 12 || (hdr.vertex_size & 3) != 0 {
        return Err(AssetError::InvalidVertexStride {
            stride: hdr.vertex_size,
        });
    }
    if !(1..=4).contains(&hdr.num_face_influence) {
        return Err(AssetError::InvalidFaceInfluence {
            influence: hdr.num_face_influence,
        });
    }
    if (hdr.num_palette as usize) > MAX_SKIN_PALETTE {
        return Err(AssetError::PaletteCountOverflow { count: hdr.num_palette });
    }

    let pal = hdr.num_palette as usize;
    let mat_bytes = cur.read_slice(pal * 64, "msh bone palette matrices")?;
    let name_bytes = cur.read_slice(pal * 4, "msh bone palette IDs")?;

    let vtx_sz = hdr.vertex_size as usize;
    let vcnt = hdr.vertex_count as usize;
    let icnt = hdr.index_count as usize;
    let vb_total = vcnt.checked_mul(vtx_sz).ok_or(AssetError::InvalidHeader {
        reason: "msh vertex buffer size overflow",
    })?;
    let ib_total = icnt.checked_mul(2).ok_or(AssetError::InvalidHeader {
        reason: "msh index buffer size overflow",
    })?;

    let v_raw = cur.read_slice(vb_total, "msh vertex payload")?;
    let i_raw = cur.read_slice(ib_total, "msh index payload")?;

    out.header = hdr;
    out.num_faces = hdr.index_count / 3;

    out.bone_matrices_f32.clear();
    out.bone_matrices_f32.reserve(pal * 16);
    for &chunk in mat_bytes.as_chunks::<4>().0 {
        out.bone_matrices_f32.push(f32::from_le_bytes(chunk));
    }

    out.bone_names.clear();
    out.bone_names.reserve(pal);
    for &chunk in name_bytes.as_chunks::<4>().0 {
        out.bone_names.push(u32::from_le_bytes(chunk));
    }

    out.vertex_bytes.clear();
    out.vertex_bytes.extend_from_slice(v_raw);
    out.index_bytes.clear();
    out.index_bytes.extend_from_slice(i_raw);

    out.bounds = compute_bounds_from_raw_vertices(v_raw, vtx_sz, vcnt);
    Ok(())
}

/// Computes 3D bounds directly over raw little-endian vertex bytes without copying to `Vec<f32>`.
pub fn compute_bounds_from_raw_vertices(v_raw: &[u8], vtx_sz: usize, vcnt: usize) -> MeshBounds3 {
    if vcnt == 0 || vtx_sz < 12 || v_raw.len() < vcnt * vtx_sz {
        return MeshBounds3::default();
    }
    let read_xyz = |v: &[u8]| -> (f32, f32, f32) {
        (
            f32::from_le_bytes([v[0], v[1], v[2], v[3]]),
            f32::from_le_bytes([v[4], v[5], v[6], v[7]]),
            f32::from_le_bytes([v[8], v[9], v[10], v[11]]),
        )
    };
    let (mut min_x, mut min_y, mut min_z) = read_xyz(&v_raw[..12]);
    let (mut max_x, mut max_y, mut max_z) = (min_x, min_y, min_z);

    for v in v_raw.chunks_exact(vtx_sz).take(vcnt) {
        let (vx, vy, vz) = read_xyz(v);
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

/// Convenience allocating wrapper around [`parse_msh_into`].
pub fn parse_msh(buf: &[u8]) -> Result<ParsedSkinMsh, AssetError> {
    let mut out = ParsedSkinMsh::default();
    parse_msh_into(buf, &mut out)?;
    Ok(out)
}
