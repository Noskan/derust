//! `.bon` skeleton hierarchy, `BoneAni4.txt` + `ValidIndex.bin` + `.ani` clip loader,
//! `4x` sub-frame quaternion Slerp evaluator, `64`-slot world bone hierarchy solver,
//! `40`-bone `.msh` GPU palette mapper, and weapon/saddle attachment matrix builder.

#![forbid(unsafe_code)]

use std::f32::consts::PI;
use tmclient_assets::{
    bone_ani::{
        AnimationLookupTable, BoneAniCatalogEntry, BoneLink, MAX_BONE_ANIMATION_LIST, MAX_VALID_ANI_SLOTS,
        parse_ani_quaternions_into, parse_bon_skeleton, parse_bone_ani_catalog, parse_valid_index_bin,
    },
    error::AssetError,
    msh_parser::ParsedSkinMsh,
    skin_resolver::{SkinFrameParams, compute_skin_frame_tick},
};

use crate::{
    skin_render::{
        IDENTITY_MAT4, IDENTITY_MAT4_4X4, MAX_SKELETON_BONE_ID, MAX_SKIN_PALETTE_BONES, MAX_WORLD_BONES_64,
        hand_bone_pair, mat4_mul_d3d, mat4_rotation_ypr_d3d, mat4_translation_d3d, mat16_to_4x4,
    },
    vfs::AssetVfs,
};

const EXT_BONES: usize = MAX_SKELETON_BONE_ID - MAX_WORLD_BONES_64;
const MAX_BON_BYTES: usize = 256 * 8;

/// Metadata for a single loaded `.ani` clip inside a [`LoadedSkeletonEntry`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[rustfmt::skip]
pub struct LoadedAniClip { pub valid_id: i32, pub base_tick: u32, pub num_ticks: u32 }

/// Decoded `.bon` hierarchy and concatenated `.ani` keyframe streams for one `BoneAni4.txt` slot.
#[derive(Debug, Clone)]
#[rustfmt::skip]
pub struct LoadedSkeletonEntry {
    pub catalog: BoneAniCatalogEntry, pub links: Vec<BoneLink>, pub num_ani_frames: u32,
    pub clips: Vec<LoadedAniClip>, pub quats: Vec<[f32; 4]>, pub translations: Vec<[f32; 3]>,
    pub raw_matrices: Vec<[f32; 16]>,
}

/// Parameters controlling [`SkeletonAnimCache::evaluate_pose`].
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
pub struct AnimEvalRequest {
    pub bone_ani_index: usize, pub clip_index: usize, pub server_time_ms: u32, pub start_time_ms: u32,
    pub start_offset_ms: u32, pub fps: u32, pub smooth_subframe: bool, pub root_transform: [f32; 16],
    pub left_weapon_mesh: i16, pub rotate_hands: [bool; 2], pub look_mesh0: i16,
    /// Optional previous `(clip_index, frame_offset, blend_tick_0_to_9)` for 10-tick Slerp transition (`TMSkinMesh.cpp:570-619`, `D7-16`).
    pub blend_from: Option<(usize, u32, u32)>,
}

impl Default for AnimEvalRequest {
    fn default() -> Self {
        #[rustfmt::skip]
        let r = Self {
            bone_ani_index: 0, clip_index: 0, server_time_ms: 0, start_time_ms: 0, start_offset_ms: 0,
            fps: 30, smooth_subframe: true, root_transform: IDENTITY_MAT4, left_weapon_mesh: 0,
            rotate_hands: [false; 2], look_mesh0: 0, blend_from: None,
        };
        r
    }
}

/// Evaluated world-space skeleton pose, weapon attachment matrices, and spine/saddle `out_matrix`.
#[derive(Debug, Clone)]
#[rustfmt::skip]
pub struct EvaluatedSkeletonPose {
    pub frame_offset: u32, pub subframe_alpha: f32, pub world_bones_64: [[f32; 16]; MAX_WORLD_BONES_64],
    ext_world_bones: [[f32; 16]; EXT_BONES], pub right_hand_matrix: [f32; 16],
    pub left_hand_matrix: [f32; 16], pub out_matrix: [f32; 16],
}

impl EvaluatedSkeletonPose {
    /// Reads the world matrix for `bone_id` across `0..100` (`IDENTITY_MAT4` if `>= 100`).
    pub fn world_bone(&self, bone_id: u32) -> [f32; 16] {
        let i = bone_id as usize;
        let ext = i
            .checked_sub(MAX_WORLD_BONES_64)
            .and_then(|e| self.ext_world_bones.get(e));
        self.world_bones_64.get(i).or(ext).copied().unwrap_or(IDENTITY_MAT4)
    }

    /// Maps `(palette_bone_names, inv_bind_matrices)` into the `40`-bone GPU palette `[[[f32; 4]; 4]; 40]`.
    pub fn build_gpu_palette(&self, names: &[u32], inv_binds: &[[f32; 16]]) -> [[[f32; 4]; 4]; MAX_SKIN_PALETTE_BONES] {
        let mut pal = [IDENTITY_MAT4_4X4; MAX_SKIN_PALETTE_BONES];
        for ((dst, &bid), inv) in pal.iter_mut().zip(names).zip(inv_binds) {
            *dst = mat16_to_4x4(&mat4_mul_d3d(inv, &self.world_bone(bid)));
        }
        pal
    }

    /// Builds the `40`-bone GPU palette directly from a [`ParsedSkinMsh`].
    pub fn build_msh_gpu_palette(&self, msh: &ParsedSkinMsh) -> [[[f32; 4]; 4]; MAX_SKIN_PALETTE_BONES] {
        self.build_gpu_palette(&msh.bone_names, msh.bone_matrices_f32.as_chunks::<16>().0)
    }
}

/// Shortest-arc unit quaternion spherical linear interpolation (`D3DXQuaternionSlerp`).
pub fn quat_slerp(qa: [f32; 4], mut qb: [f32; 4], t: f32) -> [f32; 4] {
    let ct = t.clamp(0.0, 1.0);
    let mut cos_w = qa[0] * qb[0] + qa[1] * qb[1] + qa[2] * qb[2] + qa[3] * qb[3];
    if cos_w < 0.0 {
        (cos_w, qb) = (-cos_w, [-qb[0], -qb[1], -qb[2], -qb[3]]);
    }
    let (s0, s1) = if 1.0 - cos_w > 1e-4 {
        let om = cos_w.min(1.0).acos();
        (((1.0 - ct) * om).sin() / om.sin(), (ct * om).sin() / om.sin())
    } else {
        (1.0 - ct, ct)
    };
    #[rustfmt::skip]
    let r = [qa[0] * s0 + qb[0] * s1, qa[1] * s0 + qb[1] * s1, qa[2] * s0 + qb[2] * s1, qa[3] * s0 + qb[3] * s1];
    let n = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2] + r[3] * r[3]).sqrt();
    #[rustfmt::skip]
    return if n > 1e-6 { [r[0] / n, r[1] / n, r[2] / n, r[3] / n] } else { [0.0, 0.0, 0.0, 1.0] };
}

/// Converts `[qx, qy, qz, qw]` into a Direct3D9 row-major `4x4` rotation matrix (`D3DXMatrixRotationQuaternion`).
pub fn quat_to_d3d_matrix(q: &[f32; 4]) -> [f32; 16] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let ((xx, yy, zz), (xy, xz, yz), (wx, wy, wz)) =
        ((x * x, y * y, z * z), (x * y, x * z, y * z), (w * x, w * y, w * z));
    #[rustfmt::skip]
    let out = [
        1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0, 2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0,
        2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    out
}

/// Cache of `BoneAni4.txt` catalog entries, `.bon` skeletons, `.ani` quaternion/translation streams,
/// and the `60x60x56` [`AnimationLookupTable`].
#[derive(Debug, Clone)]
pub struct SkeletonAnimCache {
    skeletons: Vec<Option<LoadedSkeletonEntry>>,
    lookup: AnimationLookupTable,
}

impl Default for SkeletonAnimCache {
    fn default() -> Self {
        #[rustfmt::skip]
        return Self { skeletons: vec![None; MAX_BONE_ANIMATION_LIST], lookup: AnimationLookupTable::default() };
    }
}

impl SkeletonAnimCache {
    /// Loads `Mesh/BoneAni4.txt`, optional `Mesh/ValidIndex.bin`, and all referenced `.bon`/`.ani` assets.
    pub fn from_vfs(vfs: &AssetVfs) -> Result<Self, AssetError> {
        Self::from_vfs_filtered(vfs, None)
    }

    /// Loads the full catalog and `AnimationLookupTable` while decoding `.bon`/`.ani` streams only for `slots`.
    pub fn from_vfs_slots(vfs: &AssetVfs, slots: &[usize]) -> Result<Self, AssetError> {
        Self::from_vfs_filtered(vfs, Some(slots))
    }

    fn from_vfs_filtered(vfs: &AssetVfs, filter: Option<&[usize]>) -> Result<Self, AssetError> {
        let rd = |ps: &[&str]| ps.iter().find_map(|p| vfs.read(p).ok());
        let err = AssetError::InvalidHeader {
            reason: "missing BoneAni4.txt",
        };
        let cat_b = rd(&["Mesh/BoneAni4.txt", "BoneAni4.txt"]).ok_or(err)?;
        let valid_t = rd(&["Mesh/ValidIndex.bin", "ValidIndex.bin"]).and_then(|b| parse_valid_index_bin(&b).ok());
        let (mut cache, mut sq) = (Self::default(), Vec::new());
        for entry in parse_bone_ani_catalog(&String::from_utf8_lossy(&cat_b)) {
            let (slot, load_ani) = (entry.slot, filter.is_none_or(|f| f.contains(&entry.slot)));
            let Ok(bon_b) = vfs.read(&format!("{}.bon", entry.ani_prefix)) else {
                continue;
            };
            let (true, Ok(raw_links)) = (bon_b.len() <= MAX_BON_BYTES, parse_bon_skeleton(&bon_b)) else {
                continue;
            };
            let (links, mut clips, mut quats, mut translations, mut raw_matrices) = (
                topo_sort_links(&raw_links),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            // Match `TMSkinMesh.cpp:512-569`: normal playback interpolates raw `4x4` `matAnimation` matrices
            // for all skeletons (including humans `ch01`/`ch02`, which carry `det = -1` mirrored limb bones
            // and non-unit bone scales).
            let (mut num_ani_frames, mut file_idx, mut base_tick) = (0_u32, 0_i16, 0_u32);
            let vids = valid_t.as_ref().and_then(|t| t.get(slot));
            for (n_fi, _) in [0_u8; MAX_VALID_ANI_SLOTS].iter().enumerate().take(entry.num_ani_types) {
                let vid = vids.and_then(|r| r.get(n_fi).copied()).unwrap_or(n_fi as i32);
                let ani_path = format!("{}{:04}.ani", entry.ani_prefix, vid.saturating_add(1));
                if !vfs.exists(&ani_path) {
                    continue;
                }
                cache.lookup.register_loaded_clip(slot, vid, file_idx);
                if load_ani
                    && let Ok(ani) = vfs.read(&ani_path)
                    && let Ok((ticks, frames)) = parse_ani_quaternions_into(&ani, &mut sq)
                    && (ticks > 0 && frames > 0)
                {
                    num_ani_frames = frames;
                    quats.extend_from_slice(&sq);
                    let f4 = |c: &[u8], o: usize| f32::from_le_bytes([c[o], c[o + 1], c[o + 2], c[o + 3]]);
                    let (tr_base, rm_base) = (translations.len(), raw_matrices.len());
                    let mut tr_ok = Vec::with_capacity(sq.len());
                    for c in ani.get(8..).unwrap_or(&[]).as_chunks::<64>().0.iter().take(sq.len()) {
                        let mat: [f32; 16] = core::array::from_fn(|k| f4(c, k * 4));
                        let ok = mat.iter().all(|v| v.is_finite() && v.abs() <= 1.0e4);
                        tr_ok.push(ok);
                        translations.push(if ok { [mat[12], mat[13], mat[14]] } else { [0.0; 3] });
                        raw_matrices.push(if ok { mat } else { IDENTITY_MAT4 });
                    }
                    let (nt, nf) = (ticks as usize, frames as usize);
                    if nf > 0 && tr_ok.len() == nt * nf && tr_ok.iter().any(|&ok| !ok) {
                        for bone in 0..nf {
                            let valid_t = (0..nt).find(|&t| tr_ok[t * nf + bone]);
                            let mut last_tr = valid_t.map_or([0.0; 3], |t| translations[tr_base + t * nf + bone]);
                            let mut last_rm = valid_t.map_or(IDENTITY_MAT4, |t| raw_matrices[rm_base + t * nf + bone]);
                            for t in 0..nt {
                                let idx = t * nf + bone;
                                if tr_ok[idx] {
                                    last_tr = translations[tr_base + idx];
                                    last_rm = raw_matrices[rm_base + idx];
                                } else {
                                    translations[tr_base + idx] = last_tr;
                                    raw_matrices[rm_base + idx] = last_rm;
                                }
                            }
                        }
                    }
                    #[rustfmt::skip]
                    clips.push(LoadedAniClip { valid_id: vid, base_tick, num_ticks: ticks });
                    base_tick = base_tick.saturating_add(ticks);
                }
                file_idx = file_idx.saturating_add(1);
            }
            #[rustfmt::skip]
            let loaded = LoadedSkeletonEntry { catalog: entry, links, num_ani_frames, clips, quats, translations, raw_matrices };
            cache.skeletons[slot] = Some(loaded);
        }
        Ok(cache)
    }

    /// Inserts or replaces a skeleton slot programmatically.
    pub fn insert_skeleton(&mut self, mut entry: LoadedSkeletonEntry) {
        let slot = entry.catalog.slot;
        if slot < self.skeletons.len() {
            entry.links = topo_sort_links(&entry.links);
            self.skeletons[slot] = Some(entry);
        }
    }

    /// Returns the loaded skeleton definition for `bone_ani_index` (`0..100`).
    pub fn skeleton(&self, bone_ani_index: usize) -> Option<&LoadedSkeletonEntry> {
        self.skeletons.get(bone_ani_index).and_then(Option::as_ref)
    }

    /// Immutable reference to the `60x60x56` weapon/motion [`AnimationLookupTable`].
    pub fn lookup(&self) -> &AnimationLookupTable {
        &self.lookup
    }

    /// Evaluates `req` with `4x` sub-frame `matAnimation` interpolation (or quaternion Slerp when
    /// `raw_matrices` is empty) and parent-to-child hierarchy propagation.
    pub fn evaluate_pose(&self, req: &AnimEvalRequest) -> Option<EvaluatedSkeletonPose> {
        let skel = self.skeleton(req.bone_ani_index)?;
        let clip = skel.clips.get(req.clip_index)?;
        if skel.num_ani_frames == 0 || skel.num_ani_frames as usize > MAX_SKELETON_BONE_ID {
            return None;
        }
        #[rustfmt::skip]
        let fp = SkinFrameParams {
            bone_ani_index: req.bone_ani_index as i32, server_time_ms: req.server_time_ms,
            start_time_ms: req.start_time_ms, start_offset_ms: req.start_offset_ms, fps: req.fps,
            num_ani_cut: clip.num_ticks, ani_base_index: clip.base_tick, num_ani_frame: skel.num_ani_frames,
        };
        let tick = compute_skin_frame_tick(fp)?;
        let dw_mod = clip.num_ticks.saturating_sub(2 * u32::from(req.bone_ani_index == 49));
        let eff_fps = if req.fps == 0 { 30 } else { req.fps };
        let dt = req.start_time_ms.wrapping_add(req.server_time_ms);
        let sub = ((dt.wrapping_sub(req.start_offset_ms) / eff_fps) % (dw_mod.max(1) * 4)) % 4;
        let a = sub as f32 * 0.25 * f32::from(u8::from(req.smooth_subframe && dw_mod > 1));
        let (nf, base_a) = (skel.num_ani_frames as usize, tick.matrix_base_addr as usize);
        let base_b = (clip.base_tick.saturating_add((tick.frame_offset + 1) % dw_mod) as usize).saturating_mul(nf);

        let mut local = [IDENTITY_MAT4; MAX_SKELETON_BONE_ID];
        // Match `TMSkinMesh.cpp:512-569`: normal playback linearly interpolates raw `4x4` `matAnimation`
        // matrices for all skeletons (preserving 3ds Max `det = -1` mirrored limbs/wings & bone scales),
        // falling back to quaternion Slerp only when `raw_matrices` is absent.
        if !skel.raw_matrices.is_empty() {
            for (b_idx, dst) in local.iter_mut().enumerate().take(nf) {
                if let Some(&ma) = skel.raw_matrices.get(base_a + b_idx) {
                    *dst = if a > 0.0
                        && let Some(&mb) = skel.raw_matrices.get(base_b + b_idx)
                    {
                        core::array::from_fn(|k| ma[k] + (mb[k] - ma[k]) * a)
                    } else {
                        ma
                    };
                }
            }
        } else {
            for (b_idx, dst) in local.iter_mut().enumerate().take(nf) {
                if let (Some(&qa), Some(&ta)) = (skel.quats.get(base_a + b_idx), skel.translations.get(base_a + b_idx))
                {
                    let (mut q, mut tr) = (qa, ta);
                    if a > 0.0
                        && let (Some(&qb), Some(&tb)) =
                            (skel.quats.get(base_b + b_idx), skel.translations.get(base_b + b_idx))
                    {
                        q = quat_slerp(qa, qb, a);
                        tr = std::array::from_fn(|k| ta[k] + (tb[k] - ta[k]) * a);
                    }
                    *dst = quat_to_d3d_matrix(&q);
                    (dst[12], dst[13], dst[14]) = (tr[0], tr[1], tr[2]);
                }
            }
        }

        // `TMSkinMesh.cpp:570-619` (`D7-16`): 10-tick animation transition blend from previous clip frame.
        if let Some((prev_clip_idx, prev_frame, blend_tick)) = req.blend_from
            && blend_tick < 10
            && let Some(prev_clip) = skel.clips.get(prev_clip_idx)
            && prev_clip.num_ticks > 0
        {
            let prev_tick = prev_clip.base_tick.saturating_add(prev_frame % prev_clip.num_ticks) as usize;
            let prev_base = prev_tick.saturating_mul(nf);
            let cur_w = (blend_tick as f32) / 10.0;
            let prev_w = 1.0 - cur_w;
            if req.bone_ani_index <= 1 && !skel.quats.is_empty() && !skel.translations.is_empty() {
                for (b_idx, dst) in local.iter_mut().enumerate().take(nf) {
                    if let (Some(&qa), Some(&qp), Some(&tp)) = (
                        skel.quats.get(base_a + b_idx),
                        skel.quats.get(prev_base + b_idx),
                        skel.translations.get(prev_base + b_idx),
                    ) {
                        let q = quat_slerp(qa, qp, prev_w);
                        let (tx, ty, tz) = (dst[12], dst[13], dst[14]);
                        *dst = quat_to_d3d_matrix(&q);
                        dst[12] = tx * cur_w + tp[0] * prev_w;
                        dst[13] = ty * cur_w + tp[1] * prev_w;
                        dst[14] = tz * cur_w + tp[2] * prev_w;
                    }
                }
            } else if !skel.raw_matrices.is_empty() {
                for (b_idx, dst) in local.iter_mut().enumerate().take(nf) {
                    if let Some(&mp) = skel.raw_matrices.get(prev_base + b_idx) {
                        for k in 0..16 {
                            dst[k] = dst[k] * cur_w + mp[k] * prev_w;
                        }
                    }
                }
            }
        }

        let mut world_all = [IDENTITY_MAT4; MAX_SKELETON_BONE_ID];
        world_all[0] = req.root_transform;
        for l in &skel.links {
            let (pid, bid) = (l.effective_parent_id as usize, l.bone_id as usize);
            if bid > 0 && bid < MAX_SKELETON_BONE_ID && pid < MAX_SKELETON_BONE_ID {
                world_all[bid] = mat4_mul_d3d(&local[bid], &world_all[pid]);
            }
        }
        let (mut world_bones_64, mut ext_world_bones) =
            ([IDENTITY_MAT4; MAX_WORLD_BONES_64], [IDENTITY_MAT4; EXT_BONES]);
        world_bones_64.copy_from_slice(&world_all[..MAX_WORLD_BONES_64]);
        ext_world_bones.copy_from_slice(&world_all[MAX_WORLD_BONES_64..]);
        let (right_hand_matrix, left_hand_matrix) = compute_hand_matrices(&world_all, req);
        #[rustfmt::skip]
        let spine = match req.bone_ani_index {
            0 | 1 | 54 | 56 | 57 => 6, 2 | 4 | 39 => 7, 3 => 9, 8 => 16,
            20 if req.look_mesh0 == 7 => 3, 20 | 30 | 31 => 4, 25 | 28 | 38 => 3, 29 => 5, 40 => 15, _ => 0,
        };
        #[rustfmt::skip]
        let pose = EvaluatedSkeletonPose {
            frame_offset: tick.frame_offset, subframe_alpha: a, world_bones_64, ext_world_bones,
            right_hand_matrix, left_hand_matrix, out_matrix: world_all[spine],
        };
        Some(pose)
    }
}

fn topo_sort_links(raw: &[BoneLink]) -> Vec<BoneLink> {
    let (mut vis, mut sorted) = ([false; MAX_SKELETON_BONE_ID], Vec::with_capacity(raw.len()));
    let lim = MAX_SKELETON_BONE_ID as u32;
    vis[0] = true;
    let mut pending: Vec<_> = raw
        .iter()
        .copied()
        .filter(|l| l.bone_id < lim && l.effective_parent_id < lim)
        .collect();
    while !pending.is_empty() {
        let before = pending.len();
        pending.retain(|l| {
            let ok = vis[l.effective_parent_id as usize];
            if ok {
                vis[l.bone_id as usize] = true;
                sorted.push(*l);
            }
            !ok
        });
        if pending.len() == before {
            break;
        }
    }
    sorted
}

fn compute_hand_matrices(world: &[[f32; 16]; MAX_SKELETON_BONE_ID], req: &AnimEvalRequest) -> ([f32; 16], [f32; 16]) {
    let [rh_id, lh_id] = hand_bone_pair(req.bone_ani_index);
    if (rh_id == 0 && lh_id == 0)
        || (rh_id as usize) >= MAX_SKELETON_BONE_ID
        || (lh_id as usize) >= MAX_SKELETON_BONE_ID
    {
        return (world[0], world[0]);
    }
    let d = if req.bone_ani_index == 1 { 0.07 } else { 0.1 };
    let sh = -0.05 * f32::from(u8::from((1701..=1800).contains(&req.left_weapon_mesh)));
    let (ry, rz, rt) = if req.rotate_hands[0] {
        (0.0, PI, 0.01)
    } else {
        (PI, 0.0, sh + 0.01)
    };
    let r_adj = mat4_mul_d3d(&mat4_translation_d3d(-d, rt, 0.0), &mat4_rotation_ypr_d3d(ry, 0.0, rz));
    #[rustfmt::skip]
    let (tx, ty, yw, pt, rl) = if req.rotate_hands[1] { (-d, 0.01, PI, 0.0, 0.0) } else {
        match req.bone_ani_index {
            1 => (-d, -0.01, -0.261_799_4, -0.174_532_94, PI), 6 => (-d * 0.5, -0.01, -0.349_065_87, 0.0, PI),
            9 => (-d * 1.6, 0.03, 0.0, 0.0, PI), _ => (-d, -0.01, 0.0, 0.0, PI),
        }
    };
    let l_adj = mat4_mul_d3d(&mat4_translation_d3d(tx, ty, 0.0), &mat4_rotation_ypr_d3d(yw, pt, rl));
    (
        mat4_mul_d3d(&r_adj, &world[rh_id as usize]),
        mat4_mul_d3d(&l_adj, &world[lh_id as usize]),
    )
}
