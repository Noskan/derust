//! Direct3D9 row-vector `4x4` matrix, Shepperd quaternion, shortest-arc Slerp, Catmull-Rom
//! spline, and `24`-byte `FVF-322` (`RDLVERTEX`) vertex primitives shared by VFX kernels.

/// Direct3D9 `FVF = 322` (`D3DFVF_XYZ | D3DFVF_DIFFUSE | D3DFVF_TEX1`) constant.
pub const FVF_322_RDLVERTEX: u32 = 322;

/// `24`-byte Direct3D9 `RDLVERTEX` (`FVF = 322`: `x, y, z, diffuse, tu, tv`).
///
/// Matches `struct RDLVERTEX` in `client/src/common/Structures.h` byte-for-byte.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::d3d_math::Fvf322Vertex;
///
/// let v = Fvf322Vertex { x: 1.0, y: 2.0, z: 3.0, diffuse: 0xFFFF_FFFF, tu: 0.5, tv: 1.0 };
/// assert_eq!(core::mem::size_of_val(&v), 24);
/// ```
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fvf322Vertex {
    /// World-space X coordinate.
    pub x: f32,
    /// World-space Y coordinate.
    pub y: f32,
    /// World-space Z coordinate.
    pub z: f32,
    /// Packed `0xAARRGGBB` diffuse vertex color.
    pub diffuse: u32,
    /// Horizontal texture coordinate `u`.
    pub tu: f32,
    /// Vertical texture coordinate `v`.
    pub tv: f32,
}

const _: () = assert!(core::mem::size_of::<Fvf322Vertex>() == 24);

/// Returns a `4x4` row-major identity matrix.
#[inline]
pub const fn mat4_identity() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ]
}

/// Extracts `[qx, qy, qz, qw]` from a Direct3D9 row-major `4x4` rotation matrix
/// (`D3DXQuaternionRotationMatrix` Shepperd method).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::d3d_math::{mat4_from_quat, mat4_identity, quat_from_mat4};
///
/// let q = quat_from_mat4(&mat4_identity());
/// assert!((q[3] - 1.0).abs() < 1e-6);
/// let m = mat4_from_quat(q);
/// assert!((m[0] - 1.0).abs() < 1e-6 && (m[5] - 1.0).abs() < 1e-6);
/// ```
#[inline]
pub fn quat_from_mat4(m: &[f32; 16]) -> [f32; 4] {
    let (m11, m12, m13) = (m[0], m[1], m[2]);
    let (m21, m22, m23) = (m[4], m[5], m[6]);
    let (m31, m32, m33) = (m[8], m[9], m[10]);
    let tr = m11 + m22 + m33;
    if tr + 1.0 > 0.0 {
        let s = (tr + 1.0).sqrt();
        let inv = 0.5 / s;
        [(m23 - m32) * inv, (m31 - m13) * inv, (m12 - m21) * inv, 0.5 * s]
    } else if m11 >= m22 && m11 >= m33 {
        let s = (1.0 + m11 - m22 - m33).max(0.0).sqrt();
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        [0.5 * s, (m12 + m21) * inv, (m13 + m31) * inv, (m23 - m32) * inv]
    } else if m22 > m33 {
        let s = (1.0 + m22 - m11 - m33).max(0.0).sqrt();
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        [(m12 + m21) * inv, 0.5 * s, (m23 + m32) * inv, (m31 - m13) * inv]
    } else {
        let s = (1.0 + m33 - m11 - m22).max(0.0).sqrt();
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        [(m13 + m31) * inv, (m23 + m32) * inv, 0.5 * s, (m12 - m21) * inv]
    }
}

/// Precomputed shortest-arc spherical interpolation parameters between two unit quaternions.
#[derive(Clone, Copy, Debug)]
pub struct SlerpArc {
    q0: [f32; 4],
    q1: [f32; 4],
    om: f32,
    inv_sin: f32,
    use_trig: bool,
}

impl SlerpArc {
    /// Precomputes hemisphere alignment, arc angle `acos(dot)`, and `1 / sin(om)` once per segment.
    #[inline]
    pub fn new(q0: [f32; 4], mut q1: [f32; 4]) -> Self {
        let mut cos_om = q0[0] * q1[0] + q0[1] * q1[1] + q0[2] * q1[2] + q0[3] * q1[3];
        if cos_om < 0.0 {
            cos_om = -cos_om;
            for c in &mut q1 {
                *c = -*c;
            }
        }
        let use_trig = 1.0 - cos_om > 1e-6;
        let (om, inv_sin) = if use_trig {
            let angle = cos_om.clamp(-1.0, 1.0).acos();
            (angle, 1.0 / angle.sin())
        } else {
            (0.0, 0.0)
        };
        Self {
            q0,
            q1,
            om,
            inv_sin,
            use_trig,
        }
    }

    /// Evaluates the quaternion along this precomputed shortest arc at `t in [0, 1]`.
    #[inline]
    pub fn eval(&self, t: f32) -> [f32; 4] {
        let (s0, s1) = if self.use_trig {
            (
                ((1.0 - t) * self.om).sin() * self.inv_sin,
                (t * self.om).sin() * self.inv_sin,
            )
        } else {
            (1.0 - t, t)
        };
        [
            s0 * self.q0[0] + s1 * self.q1[0],
            s0 * self.q0[1] + s1 * self.q1[1],
            s0 * self.q0[2] + s1 * self.q1[2],
            s0 * self.q0[3] + s1 * self.q1[3],
        ]
    }
}

/// Spherical linear interpolation between two unit quaternions (`D3DXQuaternionSlerp`),
/// choosing the shortest hemisphere arc and falling back to Nlerp when nearly collinear.
#[inline]
pub fn quat_slerp(q0: [f32; 4], q1: [f32; 4], t: f32) -> [f32; 4] {
    SlerpArc::new(q0, q1).eval(t)
}

/// Builds a Direct3D9 row-major `4x4` rotation matrix from `[qx, qy, qz, qw]`
/// (`D3DXMatrixRotationQuaternion`).
#[inline]
pub fn mat4_from_quat(q: [f32; 4]) -> [f32; 16] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

/// Multiplies a single `1x4` row vector `row` by a row-major `4x4` matrix `b` (`row * b`).
#[inline]
pub fn row4_mul_mat4(row: [f32; 4], b: &[f32; 16]) -> [f32; 4] {
    [
        row[0] * b[0] + row[1] * b[4] + row[2] * b[8] + row[3] * b[12],
        row[0] * b[1] + row[1] * b[5] + row[2] * b[9] + row[3] * b[13],
        row[0] * b[2] + row[1] * b[6] + row[2] * b[10] + row[3] * b[14],
        row[0] * b[3] + row[1] * b[7] + row[2] * b[11] + row[3] * b[15],
    ]
}

/// Multiplies two row-major `4x4` Direct3D9 matrices (`a * b`).
#[inline]
pub fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for (r, row_out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *row_out = row4_mul_mat4([a[r * 4], a[r * 4 + 1], a[r * 4 + 2], a[r * 4 + 3]], b);
    }
    out
}

/// Transforms a 3D point by a row-major `4x4` matrix with homogeneous divide
/// (`D3DXVec3TransformCoord`).
#[inline]
pub fn transform_coord(v: [f32; 3], m: &[f32; 16]) -> [f32; 3] {
    let x = v[0] * m[0] + v[1] * m[4] + v[2] * m[8] + m[12];
    let y = v[0] * m[1] + v[1] * m[5] + v[2] * m[9] + m[13];
    let z = v[0] * m[2] + v[1] * m[6] + v[2] * m[10] + m[14];
    let w = v[0] * m[3] + v[1] * m[7] + v[2] * m[11] + m[15];
    if w.abs() > 1e-12 {
        [x / w, y / w, z / w]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Evaluates a 1D uniform cubic Catmull-Rom spline across control points `p0..=p3` at `t in [0, 1]`.
#[inline]
pub fn catmull_rom_1d(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}
