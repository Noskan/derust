//! Unified `48 B` `.msh` skeletal skinning pipeline, `.bon`/`.ani` quaternion Slerp
//! hierarchy evaluator, and `TMHuman` part/weapon/cape/costume/mount visual assembler
//! (**Phase 3 — Wave 18 Part A**).

#![forbid(unsafe_code)]

use bytemuck::{Pod, Zeroable};
use std::f32::consts::{FRAC_PI_2, PI};
use tmclient_assets::{legend_stage::LegendStageDecision, msh_parser::ParsedSkinMsh};

pub mod human_assembler;
pub mod skeleton_cache;
pub mod skin_pipeline;

pub use human_assembler::{
    ActorVisualRequest, AssembledActorParts, AssembledMountVisual, AssembledSkinPart, AssembledWeaponMsa,
    HumanPartSlot, HumanVisualAssembler, evaluate_weapon_sheen, resolve_human_costume_type, resolve_human_expand,
};
pub use skeleton_cache::{
    AnimEvalRequest, EvaluatedSkeletonPose, LoadedAniClip, LoadedSkeletonEntry, SkeletonAnimCache, quat_slerp,
    quat_to_d3d_matrix,
};
pub use skin_pipeline::{CachedSkinMeshGpu, SKINNED_MSH_WGSL, SkinMeshGpuCache, SkinMeshLoadError, SkinnedMshPipeline};

/// Maximum bone matrices uploaded per `.msh` draw call (`40` `mat4x4<f32>` palette slots).
pub const MAX_SKIN_PALETTE_BONES: usize = 40;
/// Dense 64-slot world bone matrix snapshot size (`[[f32; 16]; 64]`).
pub const MAX_WORLD_BONES_64: usize = 64;
/// Maximum addressable skeleton bone frame ID (`TMSkinMesh::m_pframeToAnimate[100]`).
pub const MAX_SKELETON_BONE_ID: usize = 100;

/// Legacy Direct3D9 `.msh` FVF for 1-bone rigid skinning (`36 B` stride).
pub const FVF_SKIN_1BONE: u32 = 4374;
/// Legacy Direct3D9 `.msh` FVF for 2-bone blended skinning (`40 B` stride).
pub const FVF_SKIN_2BONE: u32 = 4376;
/// Legacy Direct3D9 `.msh` FVF for 3-bone blended skinning (`44 B` stride).
pub const FVF_SKIN_3BONE: u32 = 4378;
/// Legacy Direct3D9 `.msh` FVF for 4-bone blended skinning (`48 B` stride).
pub const FVF_SKIN_4BONE: u32 = 4380;

/// Packed `flags.w` bit `0`: activates mouse-over silhouette/edge extrusion and solid `edge_color`.
pub const SKIN_FLAG_EDGE_PASS: u32 = 1;
/// Packed `flags.w` bit `1`: disables fragment alpha-test discard (dye `116..=125` coats).
pub const SKIN_FLAG_DISABLE_ALPHA_TEST: u32 = 2;
/// Packed `flags.w` bit `2`: binds Stage-1 sheen sampler coordinates to `uv0` instead of scrolling view UVs.
pub const SKIN_FLAG_STAGE1_UV0: u32 = 4;
/// Packed `flags.w` bit `3`: renders translucent stealth/ghost skin using `mat_diffuse.a * tex0.a` (`D7-16`).
pub const SKIN_FLAG_TRANSLUCENT: u32 = 8;

/// Fixed Direct3D9 `skinmesh1..4.bin` character directional light `normalize(-1, 1, 1)` (`CMesh.cpp:645-647`).
pub const SKIN_D3D_LIGHT_DIR: [f32; 3] = [-0.577_350_26, 0.577_350_26, 0.577_350_26];

/// Flat row-major `4x4` identity matrix (`[f32; 16]`).
#[rustfmt::skip]
pub const IDENTITY_MAT4: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Structured `4x4` identity matrix (`[[f32; 4]; 4]`).
#[rustfmt::skip]
pub const IDENTITY_MAT4_4X4: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0],
];

/// Right-hand (`[0]`) and left-hand (`[1]`) weapon attachment bone IDs for skeletons `0..20` (`g_dwHandIndex`).
#[rustfmt::skip]
pub const HAND_BONE_INDICES: [[u32; 2]; 20] = [
    [19, 25], [18, 24], [15, 21], [15, 21], [12, 18], [22, 28], [23, 29], [20, 26], [24, 30], [23, 31],
    [32, 17], [22, 35], [34, 44], [34, 44], [34, 44], [34, 44], [34, 44], [34, 44], [34, 44], [34, 44],
];

/// Returns `[right_hand_bone_id, left_hand_bone_id]` for `bone_ani_index` (`D7-15`: includes `45/46/47`).
pub const fn hand_bone_pair(bone_ani_index: usize) -> [u32; 2] {
    if bone_ani_index < HAND_BONE_INDICES.len() {
        HAND_BONE_INDICES[bone_ani_index]
    } else {
        match bone_ani_index {
            45 | 46 => [19, 25],
            47 => [15, 21],
            _ => [0, 0],
        }
    }
}

/// Normalized lowercase slash-separated `.msh` cache stem (`"mesh\\CH010101.msh"` -> `"mesh/ch010101"`).
pub fn normalize_msh_stem(path_or_stem: &str) -> String {
    let segs: Vec<String> = path_or_stem
        .trim()
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
        .map(str::to_ascii_lowercase)
        .collect();
    let j = segs.join("/");
    j.strip_suffix(".msh").map_or(j.clone(), str::to_owned)
}

/// Unified `48 B` POD GPU skeletal vertex consumed by `skinned_msh.wgsl` (`12 + 12 + 8 + 4 + 12 = 48 B`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct SkinnedVertexGpu {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u8; 4],
    pub weights: [f32; 3],
}

const _: [(); 48] = [(); core::mem::size_of::<SkinnedVertexGpu>()];

impl SkinnedVertexGpu {
    const ATTRIBS: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint8x4, 4 => Float32x3];

    /// `wgpu` vertex buffer layout descriptor (`array_stride = 48` bytes).
    pub const fn buffer_layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: core::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }

    /// Reconstructs the fourth bone weight `w3 = max(0.0, 1.0 - w0 - w1 - w2)` identically to WGSL.
    pub fn reconstruct_w3(&self) -> f32 {
        (1.0 - self.weights[0] - self.weights[1] - self.weights[2]).max(0.0)
    }

    /// Returns all four effective blend weights `[w0, w1, w2, w3]`.
    pub fn weights4(&self) -> [f32; 4] {
        [self.weights[0], self.weights[1], self.weights[2], self.reconstruct_w3()]
    }
}

/// `176 B` per-frame camera, directional light, sheen progress, and linear fog uniform (`@group(0)`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct SkinSceneUniform {
    pub view: [[f32; 4]; 4],
    pub proj: [[f32; 4]; 4],
    pub light_dir: [f32; 4],
    pub fog_color: [f32; 4],
    pub fog_params: [f32; 4],
}

const _: [(); 176] = [(); core::mem::size_of::<SkinSceneUniform>()];

impl Default for SkinSceneUniform {
    fn default() -> Self {
        let (mut s, d) = (Self::zeroed(), 0.577_350_26_f32);
        (s.view, s.proj) = (IDENTITY_MAT4_4X4, IDENTITY_MAT4_4X4);
        (s.light_dir, s.fog_color, s.fog_params) = ([-d, d, d, 0.0], [0.5, 0.6, 0.7, 1.0], [40.0, 120.0, 1.0, 0.01]);
        s
    }
}

/// `2640 B` per-part `40`-bone palette, material, Stage-0/1 sheen ops, and edge-pass uniform (`@group(1)`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct SkinDrawUniform {
    pub bones: [[[f32; 4]; 4]; MAX_SKIN_PALETTE_BONES],
    pub mat_diffuse: [f32; 4],
    pub mat_amb_emissive: [f32; 4],
    pub edge_color: [f32; 4],
    pub edge_params: [f32; 4],
    pub flags: [u32; 4],
}

const _: [(); 2640] = [(); core::mem::size_of::<SkinDrawUniform>()];

impl Default for SkinDrawUniform {
    fn default() -> Self {
        let mut s = Self::zeroed();
        s.bones = [IDENTITY_MAT4_4X4; MAX_SKIN_PALETTE_BONES];
        (s.mat_diffuse, s.mat_amb_emissive) = ([1.0, 1.0, 1.0, 1.0], [0.3, 0.3, 0.3, 1.0]);
        (s.edge_color, s.edge_params, s.flags) = ([1.0, 1.0, 1.0, 0.65], [0.02, 0.0, 0.0, 0.0], [0, 4, 1, 0]);
        s
    }
}

impl SkinDrawUniform {
    /// Builds a [`SkinDrawUniform`] from a `40`-bone palette, `bone_ani_index`, and [`LegendStageDecision`].
    pub fn from_palette_and_sheen(
        bones: [[[f32; 4]; 4]; MAX_SKIN_PALETTE_BONES],
        bone_ani_index: u32,
        sheen: LegendStageDecision,
        is_dye: bool,
    ) -> Self {
        let bits = (u32::from(sheen.disable_alpha_test) * SKIN_FLAG_DISABLE_ALPHA_TEST)
            | (u32::from(is_dye) * SKIN_FLAG_STAGE1_UV0);
        let (mat_diffuse, mat_amb_emissive) = if is_dye && sheen.enabled {
            ([0.1, 0.1, 0.1, 0.89], [0.55, 0.55, 0.55, 0.89])
        } else if sheen.stage0_color_op == 5 {
            // `D3DTOP_MODULATE2X` (`* 2.0`) paired with `TMHuman_Animation.cpp:314` ground-light scaling
            // keeps `+7..+15` refined armor luminous while preserving surface detail instead of white blowout.
            ([0.48, 0.48, 0.48, 1.0], [0.16, 0.16, 0.16, 1.0])
        } else {
            ([0.92, 0.92, 0.92, 1.0], [0.28, 0.28, 0.28, 1.0])
        };
        let s1 = if sheen.enabled { sheen.stage1_color_op } else { 1 };
        #[rustfmt::skip]
        return Self { bones, mat_diffuse, mat_amb_emissive, flags: [bone_ani_index, sheen.stage0_color_op, s1, bits], ..Self::default() };
    }

    /// Scales diffuse/ambient material lighting by `TMSky` RGB and optionally enables stealth/ghost translucency (`D7-16`).
    pub fn with_scene_light_and_alpha(mut self, light_rgb: [f32; 3], translucent_alpha: Option<f32>) -> Self {
        let [lr, lg, lb] = light_rgb.map(|c| c.clamp(0.25, 1.35));
        self.mat_diffuse[0] = (self.mat_diffuse[0] * lr).clamp(0.05, 1.25);
        self.mat_diffuse[1] = (self.mat_diffuse[1] * lg).clamp(0.05, 1.25);
        self.mat_diffuse[2] = (self.mat_diffuse[2] * lb).clamp(0.05, 1.25);
        self.mat_amb_emissive[0] = (self.mat_amb_emissive[0] * lr).clamp(0.05, 1.0);
        self.mat_amb_emissive[1] = (self.mat_amb_emissive[1] * lg).clamp(0.05, 1.0);
        self.mat_amb_emissive[2] = (self.mat_amb_emissive[2] * lb).clamp(0.05, 1.0);
        if let Some(a) = translucent_alpha {
            self.mat_diffuse[3] = a.clamp(0.15, 0.85);
            self.flags[3] |= SKIN_FLAG_TRANSLUCENT;
        }
        self
    }

    /// Clones `self` configured for the second mouse-over silhouette/highlight pass.
    pub fn as_highlight_pass(&self, edge_color: [f32; 4], extrude: f32, shift: [f32; 3]) -> Self {
        let mut copy = *self;
        copy.edge_color = edge_color;
        copy.edge_params = [extrude, shift[0], shift[1], shift[2]];
        copy.flags[3] |= SKIN_FLAG_EDGE_PASS;
        copy
    }
}

/// Normalizes a decoded [`ParsedSkinMsh`] across FVFs `4374`, `4376`, `4378`, and `4380` into `48 B` [`SkinnedVertexGpu`]s.
pub fn normalize_msh_to_gpu_vertices(msh: &ParsedSkinMsh) -> Vec<SkinnedVertexGpu> {
    let influences = match msh.header.fvf {
        FVF_SKIN_1BONE => 1_usize,
        FVF_SKIN_2BONE => 2,
        FVF_SKIN_3BONE => 3,
        FVF_SKIN_4BONE => 4,
        _ => (msh.header.num_face_influence as usize).clamp(1, 4),
    };
    let (wf, stride, vcnt) = (
        influences - 1,
        msh.header.vertex_size as usize,
        msh.header.vertex_count as usize,
    );
    if vcnt == 0 || stride < 36 + wf * 4 || msh.vertex_bytes.len() < vcnt.saturating_mul(stride) {
        return Vec::new();
    }
    let pal_lim = msh.header.num_palette.clamp(1, MAX_SKIN_PALETTE_BONES as u32) as u8;
    let cj = |j: u8| if j < pal_lim { j } else { 0 };
    let rf = |s: &[u8], o: usize| f32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);

    let mut out = Vec::with_capacity(vcnt);
    for raw in msh.vertex_bytes.chunks_exact(stride).take(vcnt) {
        let (pos, ioff) = ([rf(raw, 0), rf(raw, 4), rf(raw, 8)], 12 + wf * 4);
        let rj = [cj(raw[ioff]), cj(raw[ioff + 1]), cj(raw[ioff + 2]), cj(raw[ioff + 3])];
        let (joints, weights) = match influences {
            1 => ([rj[0], 0, 0, 0], [1.0, 0.0, 0.0]),
            2 => ([rj[0], rj[1], 0, 0], [rf(raw, 12), (1.0 - rf(raw, 12)).max(0.0), 0.0]),
            3 => (
                [rj[0], rj[1], rj[2], 0],
                [rf(raw, 12), rf(raw, 16), (1.0 - rf(raw, 12) - rf(raw, 16)).max(0.0)],
            ),
            _ => (rj, [rf(raw, 12), rf(raw, 16), rf(raw, 20)]),
        };
        let (no, uo) = (ioff + 4, ioff + 16);
        let mut v = SkinnedVertexGpu::zeroed();
        (v.pos, v.normal, v.uv) = (
            pos,
            [rf(raw, no), rf(raw, no + 4), rf(raw, no + 8)],
            [rf(raw, uo), rf(raw, uo + 4)],
        );
        (v.joints, v.weights) = (joints, weights);
        out.push(v);
    }
    out
}

/// Multiplies two row-major Direct3D9 `4x4` matrices (`out = a * b`, applying `a` then `b`).
pub fn mat4_mul_d3d(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for (ro, ra) in out.as_chunks_mut::<4>().0.iter_mut().zip(a.as_chunks::<4>().0) {
        let (a0, a1, a2, a3) = (ra[0], ra[1], ra[2], ra[3]);
        ro[0] = a0 * b[0] + a1 * b[4] + a2 * b[8] + a3 * b[12];
        ro[1] = a0 * b[1] + a1 * b[5] + a2 * b[9] + a3 * b[13];
        ro[2] = a0 * b[2] + a1 * b[6] + a2 * b[10] + a3 * b[14];
        ro[3] = a0 * b[3] + a1 * b[7] + a2 * b[11] + a3 * b[15];
    }
    out
}

/// Builds a Direct3D9 row-major `4x4` translation matrix (`row3 = [tx, ty, tz, 1.0]`).
#[rustfmt::skip]
pub const fn mat4_translation_d3d(tx: f32, ty: f32, tz: f32) -> [f32; 16] {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0]
}

/// Builds a Direct3D9 row-major `4x4` scaling matrix.
#[rustfmt::skip]
pub const fn mat4_scaling_d3d(sx: f32, sy: f32, sz: f32) -> [f32; 16] {
    [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// Builds a Direct3D9 `D3DXMatrixRotationYawPitchRoll(yaw, pitch, roll)` matrix (`R_z * R_x * R_y`).
pub fn mat4_rotation_ypr_d3d(yaw: f32, pitch: f32, roll: f32) -> [f32; 16] {
    let ((sy, cy), (sp, cp), (sr, cr)) = (yaw.sin_cos(), pitch.sin_cos(), roll.sin_cos());
    #[rustfmt::skip]
    let out = [
        cr * cy + sr * sp * sy,  sr * cp, -cr * sy + sr * sp * cy, 0.0,
        -sr * cy + cr * sp * sy, cr * cp, sr * sy + cr * sp * cy,  0.0,
        cp * sy,                 -sp,     cp * cy,                 0.0,
        0.0,                     0.0,     0.0,                     1.0,
    ];
    out
}

/// Cape (`Mantle`) spine offset length lookup table by `(class_row, coat_mesh % 20)` (`TMHuman_Render.cpp`).
#[rustfmt::skip]
pub const MANTUA_LEN_TABLE: [[f32; 20]; 4] = [
    [0.09, 0.08, 0.06, 0.07, 0.08, 0.08, 0.08, 0.065, 0.065, 0.055, 0.055, 0.01, 0.08, 0.0, 0.02, 0.01, 0.01, 0.035, 0.1, 0.03],
    [0.1,  0.1,  0.1,  0.1,  0.1,  0.1,  0.08, 0.1,   0.1,   0.1,   0.11,  0.1,  0.08, 0.09, 0.1, 0.1,  0.1,  0.1,   0.1, 0.08],
    [0.08, 0.06, 0.05, 0.07, 0.05, 0.08, 0.08, 0.05,  0.0,   0.11,  0.08,  0.06, 0.055, 0.0, 0.0, 0.0,  0.0,  0.0,   0.1, 0.01],
    [0.1,  0.1,  0.1,  0.1,  0.1,  0.1,  0.08, 0.1,   0.1,   0.1,   0.1,   0.1,  0.1,  0.1,  0.1, 0.1,  0.1,  0.1,   0.1, 0.08],
];

/// Computes `TMSkinMesh::SetVecMantua(n_type, skin_index)` (`TMSkinMesh.cpp:886-943`).
pub fn compute_set_vec_mantua(n_type: i32, skin_index: i32) -> [f32; 16] {
    #[rustfmt::skip]
    let up = match skin_index { 25 => 0.1, 28 | 31 => 0.15, 20 => 0.5, 30 | 39 => 0.25, 29 | 40 => 0.18, 38 => 0.26, _ => 0.0 };
    match n_type {
        1 => mat4_rotation_ypr_d3d(-FRAC_PI_2, up - PI, 0.0),
        2 => mat4_rotation_ypr_d3d(-FRAC_PI_2, up + FRAC_PI_2, 0.0),
        3 => mat4_rotation_ypr_d3d(FRAC_PI_2, -FRAC_PI_2 - (PI / 6.0), 0.0),
        4 => mat4_rotation_ypr_d3d(FRAC_PI_2, -1.370_796_3, 0.0),
        5 => mat4_rotation_ypr_d3d(-FRAC_PI_2, 1.970_796_3, 0.0),
        _ => IDENTITY_MAT4,
    }
}

/// Composes `rot * Trans(len_up, len, 0) * Scale(scale) * base_out` (`TMSkinMesh.cpp:645-649`).
pub fn compose_mantua_base_d3d([f_len, f_scale, f_len2]: [f32; 3], rot: &[f32; 16], base_out: &[f32; 16]) -> [f32; 16] {
    let m1 = mat4_mul_d3d(rot, &mat4_translation_d3d(f_len2, f_len, 0.0));
    mat4_mul_d3d(
        &mat4_mul_d3d(&m1, &mat4_scaling_d3d(f_scale, f_scale, f_scale)),
        base_out,
    )
}

/// Reshapes a flat `[f32; 16]` matrix into `[[f32; 4]; 4]` without altering memory order.
#[rustfmt::skip]
pub const fn mat16_to_4x4(m: &[f32; 16]) -> [[f32; 4]; 4] {
    [[m[0], m[1], m[2], m[3]], [m[4], m[5], m[6], m[7]], [m[8], m[9], m[10], m[11]], [m[12], m[13], m[14], m[15]]]
}

/// Transforms a 3D point `[x, y, z, 1.0]` by a Direct3D9 row-major `4x4` matrix.
pub fn transform_point3_d3d(p: [f32; 3], m: &[f32; 16]) -> [f32; 3] {
    [
        p[0] * m[0] + p[1] * m[4] + p[2] * m[8] + m[12],
        p[0] * m[1] + p[1] * m[5] + p[2] * m[9] + m[13],
        p[0] * m[2] + p[1] * m[6] + p[2] * m[10] + m[14],
    ]
}
