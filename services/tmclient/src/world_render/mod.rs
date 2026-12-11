//! 3D world rendering pipelines and scene managers (**Phase 3 — Wave 17**).
//!
//! Exposes:
//! - [`terrain_gpu`]: Multi-texture `FVF 594` `.trn` terrain WGSL pipeline (`terrain.wgsl`),
//!   `TerrainChunkManager` (`Env/FieldXXYY.trn` + `cdata.bin` + neighbor stitching), and
//!   `3x3` (`128x128` -> `512x512`) `UI/m%02d%02d.wyt` dynamic minimap composition.
//! - [`msa_gpu`]: Unified `FVF 530` & `FVF 322` static/effect `.msa` WGSL pipeline
//!   (`static_msa.wgsl`), Stage-1 `Legend`/`Sanc` combiners, uniform UV scroll, and
//!   `MsaMeshCache` (`MeshList.txt` + `object.bin` + `.msa`).
//! - [`field_scene_3d`]: `Env/FieldXXYY.dat` 3D structure loader (`FieldWorldObjects`),
//!   house roof proximity fade, windmills, waterfalls, interactive gates, swaying trees, and ships.
//! - [`sky_weather`]: Day/night/dungeon sky cycle (`evaluate_sky_frame`), animated `TMSea`
//!   water meshes, and `TMRain` / `TMSnow` `FVF 322` (`WeatherVertex3D`) particle batches.

#![forbid(unsafe_code)]

pub mod field_scene_3d;
pub mod msa_gpu;
pub mod sky_weather;
pub mod terrain_gpu;

pub use field_scene_3d::{
    ATTR_GATE_BLOCK_MASK, FieldSceneStepInput, FieldSceneStepOutput, FieldWorldLoadError, FieldWorldObjects,
    MsaInstanceDraw, WorldGateInstance, WorldHouseState, WorldShipInstance, WorldTreeState,
};
pub use msa_gpu::{
    CachedMsaMesh, MSA_FLAG_FOG, MSA_FLAG_LIGHTING, MsaBlendVariant, MsaCacheError, MsaCombinerMode, MsaDrawUniforms,
    MsaMeshCache, MsaVertexGpu, STATIC_MSA_WGSL, StaticMsaPipeline, build_msa_model_matrix,
    compute_msa_uv_scroll_uniform, convert_parsed_msa_vertices, pack_msa_draw_flags,
};
pub use sky_weather::{
    RAIN_EFFECT_TEXTURE_INDEX, SNOW_EFFECT_TEXTURE_INDEX, SeaSurfacePatch, SkyAndWeather3D, WeatherBatches3D,
    WeatherStepInput, WeatherVertex3D,
};
pub use terrain_gpu::{
    MINIMAP_TILE_DIM, TERRAIN_STAGE1_ADD, TERRAIN_STAGE1_ALPHA_BLEND, TERRAIN_STAGE1_DISABLED, TERRAIN_STAGE1_MODULATE,
    TERRAIN_WGSL, TerrainChunkManager, TerrainCullMode, TerrainDrawBatch, TerrainFrameMesh, TerrainLoadError,
    TerrainPipeline, TerrainUniforms, TerrainVertex,
};

use core::f32::consts::FRAC_PI_2;
use tmclient_assets::tex_policy::TextureCategory;
use tmclient_entities::{anisound_table::AniSoundTable, motion_fsm::resolve_head_ext_class};

use crate::{
    gpu::{GpuContext, GpuTextureCache, Pipeline2D, TextureHandle},
    skin_render::{SkeletonAnimCache, mat4_mul_d3d, mat4_rotation_ypr_d3d, mat4_scaling_d3d, mat4_translation_d3d},
    try_upload_vfs_categorized_tex,
    vfs::AssetVfs,
};

/// Lazily uploads a categorized texture slot from `vfs` into `cache` when not already resident.
pub(crate) fn ensure_tex(
    (ctx, p2d, cache, vfs, now_ms): (&GpuContext, &Pipeline2D, &mut GpuTextureCache, &AssetVfs, u32),
    cat: TextureCategory,
    idx: Option<usize>,
) -> Option<TextureHandle> {
    try_upload_vfs_categorized_tex(
        cache,
        Some(vfs),
        Some((ctx.device(), ctx.queue(), p2d)),
        cat,
        idx?,
        now_ms,
    )
}

/// Writes `bytes` into `buf` at offset `0`, zero-padding trailing bytes to `wgpu::COPY_BUFFER_ALIGNMENT` (`4`).
pub(crate) fn write_buf_aligned(q: &wgpu::Queue, buf: &wgpu::Buffer, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    if bytes.len().is_multiple_of(4) {
        q.write_buffer(buf, 0, bytes);
    } else {
        let mut padded = bytes.to_vec();
        padded.resize((bytes.len() + 3) & !3, 0);
        q.write_buffer(buf, 0, &padded);
    }
}

/// Allocates and populates a 4-byte-aligned GPU vertex or index buffer.
pub(crate) fn alloc_vbuf(dev: &wgpu::Device, q: &wgpu::Queue, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    let size = ((bytes.len().max(16) + 3) & !3) as u64;
    let b = dev.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    write_buf_aligned(q, &b, bytes);
    b
}

/// Begins the shared `Depth24Plus` 3D + 2D `wgpu::RenderPass` cleared to `[r, g, b, a]` and depth `1.0`.
pub(crate) fn begin_main_pass<'a>(
    enc: &'a mut wgpu::CommandEncoder,
    color_view: &'a wgpu::TextureView,
    depth_view: &'a wgpu::TextureView,
    [r, g, b, a]: [f32; 4],
) -> wgpu::RenderPass<'a> {
    let c = wgpu::Color {
        r: f64::from(r),
        g: f64::from(g),
        b: f64::from(b),
        a: f64::from(a),
    };
    let ops = wgpu::Operations {
        load: wgpu::LoadOp::Clear(c),
        store: wgpu::StoreOp::Store,
    };
    let dops = Some(wgpu::Operations {
        load: wgpu::LoadOp::Clear(1.0),
        store: wgpu::StoreOp::Store,
    });
    let ca = [Some(wgpu::RenderPassColorAttachment {
        view: color_view,
        depth_slice: None,
        resolve_target: None,
        ops,
    })];
    let da = Some(wgpu::RenderPassDepthStencilAttachment {
        view: depth_view,
        depth_ops: dops,
        stencil_ops: None,
    });
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("tmc_3d_2d_pass"),
        color_attachments: &ca,
        depth_stencil_attachment: da,
        ..Default::default()
    })
}

/// Lazily loads `slot` (`0..100`) `.bon`/`.ani` data from `vfs` into `cache` on first encounter.
pub fn ensure_skeleton_slot(cache: &mut SkeletonAnimCache, vfs: &AssetVfs, slot: usize) {
    if cache.skeleton(slot).is_some_and(|s| !s.clips.is_empty()) {
        return;
    }
    if let Ok(one) = SkeletonAnimCache::from_vfs_slots(vfs, &[slot])
        && let Some(entry) = one.skeleton(slot).cloned()
    {
        cache.insert_skeleton(entry);
    }
}

/// Maps `(bone_ani, class_id, mounted, weapon_types, has_shield, face_mesh)` to `m_nWeaponTypeIndex` (`0..=15`)
/// matching `TMHuman::CheckWeapon` (`TMHuman_Animation.cpp:1232-1834`).
#[must_use]
pub const fn resolve_weapon_anim_index(
    bone_ani: usize,
    class_id: i32,
    mounted: bool,
    [w_r, w_l]: [i32; 2],
    (has_shield, face_mesh): (bool, i16),
) -> usize {
    let wl = if w_l != 0 { w_l } else { w_r };
    let dual = w_l > 0 && w_r > 0;
    match class_id {
        26 | 33 | 40 => return 0,
        36 => {
            return match wl {
                1 | 31 | 61 => 11,
                11 => 15,
                13 => 12,
                21..=23 => 13,
                3 | 63 => 14,
                _ => 0,
            };
        }
        37 => return 11,
        60 => return if wl == 11 { 1 } else { 0 },
        61 => return 1,
        62 => {
            return if matches!(wl, 1 | 2 | 11 | 12 | 31 | 61 | 62) {
                1
            } else {
                0
            };
        }
        _ => {}
    }
    match (bone_ani, mounted) {
        (0, false) => match wl {
            0 if has_shield => 2,
            1 | 11 | 31 | 61 => {
                if dual {
                    4
                } else {
                    1
                }
            }
            2 | 12 | 62 if dual => 4,
            2 | 12 | 62 if has_shield => 3,
            2 | 12 | 62 | 32 | 33 => 5,
            3 | 63 => 6,
            13 => 7,
            21..=23 => 8,
            104 => 9,
            102 | 103 => 10,
            101 => 3,
            _ => 0,
        },
        (0 | 1, true) => match wl {
            0 if has_shield => 3,
            1 | 2 | 11 | 12 | 31 | 61 | 62 | 102 | 103 => {
                if dual {
                    2
                } else {
                    1
                }
            }
            3 | 13 | 21..=23 | 32 | 33 | 63 => 4,
            101 => 5,
            _ => 0,
        },
        (1, false) => match wl {
            0 if has_shield => 2,
            3 | 63 => 10,
            1 | 2 | 11 | 12 | 31 | 61 | 62 if dual => 4,
            1 | 2 | 11 | 12 | 31 | 61 | 62 if has_shield => 3,
            1 | 2 | 11 | 12 | 31 | 61 | 62 => 1,
            21..=23 => 5,
            102 | 103 => 3,
            13 => 7,
            32 | 33 => 9,
            101 => 6,
            _ => 0,
        },
        (2, false) => match wl {
            101 => 1,
            12 => 2,
            0 if has_shield => 5,
            1 | 11 => 5,
            13 | 21 => 3,
            31..=33 => 4,
            _ => 0,
        },
        (2, true) => match wl {
            101 => 1,
            1 | 11..=13 | 31..=33 => 5,
            _ => 0,
        },
        (3, false) if face_mesh == 1 => 1,
        (4, _) => match wl {
            1 | 11 | 61 => 1,
            13 | 21..=23 => 2,
            102 | 103 => 3,
            _ => 0,
        },
        _ => 0,
    }
}

/// Resolves `(bone_ani, skin_ani_slot, weapon_idx, head_index, mounted)` against `AniSoundTable`
/// (`g_MobAniTable` / `g_MobAniTableEx`) and `SkeletonAnimCache::lookup()` (`MeshManager::m_sAnimationArray`),
/// replicating `TMHuman::SetAnimation` (`TMHuman_Animation.cpp:167-178`).
#[must_use]
pub fn resolve_clip_index(
    cache: &SkeletonAnimCache,
    ani: &AniSoundTable,
    bone_ani: usize,
    skin_ani_slot: i32,
    weapon_idx: usize,
    (head_index, mounted): (i16, bool),
) -> usize {
    let Some(skel) = cache.skeleton(bone_ani) else {
        return 0;
    };
    if skel.clips.is_empty() {
        return 0;
    }
    let safe_slot = skin_ani_slot.max(0);
    let ext = (bone_ani < 2)
        .then(|| resolve_head_ext_class(head_index, bone_ani as i32))
        .flatten();
    let tbl_ani = if let Some(ec) = ext {
        ani.ext_ani(ec, bone_ani as i32, safe_slot)
    } else {
        ani.ani(bone_ani as i32, safe_slot)
    };
    let empty_tbl =
        tbl_ani == 0 && safe_slot > 0 && ani.ani(bone_ani as i32, 1) == 0 && ani.speed(bone_ani as i32, 0) == 0;
    let raw_ani = if empty_tbl {
        safe_slot as usize
    } else {
        tbl_ani as usize
    };
    let has_valid_index = skel.clips.first().is_some_and(|c| c.valid_id >= 99);
    let use_anim_array = bone_ani <= 5 && !(mounted && ext.is_none() && bone_ani == 3);
    if has_valid_index && use_anim_array && raw_ani < 56 {
        let idx = cache.lookup().get(bone_ani, weapon_idx, raw_ani).max(0) as usize;
        return idx.min(skel.clips.len() - 1);
    }
    if has_valid_index {
        return raw_ani.min(skel.clips.len() - 1);
    }
    skel.clips
        .iter()
        .position(|c| c.valid_id == raw_ani as i32)
        .unwrap_or_else(|| raw_ani.min(skel.clips.len() - 1))
}

/// Builds the Direct3D9 root transform matching `TMSkinMesh::Render` (`TMSkinMesh.cpp:658-706`),
/// optionally applying `matFlip._33 = -1.0` when `flip_z` (`m_nMeshType == 1`, `D7-15`).
#[must_use]
pub fn build_skin_root_matrix_ex(
    pos: [f32; 3],
    yaw: f32,
    mut scale: [f32; 3],
    bone_ani: usize,
    ani_slot: i32,
    flip_z: bool,
) -> [f32; 16] {
    if bone_ani == 48 {
        scale = scale.map(|s| s * 0.85);
    } else if bone_ani == 47 {
        scale = [1.5; 3];
    }
    let rot = if (45..=57).contains(&bone_ani) {
        let y = if bone_ani == 45 && matches!(ani_slot, 7..=9) {
            yaw
        } else {
            yaw + FRAC_PI_2
        };
        mat4_rotation_ypr_d3d(y, 0.0, 0.0)
    } else {
        mat4_rotation_ypr_d3d(yaw - FRAC_PI_2, -FRAC_PI_2, 0.0)
    };
    let sz = if flip_z { -scale[2] } else { scale[2] };
    let rs = mat4_mul_d3d(&rot, &mat4_scaling_d3d(scale[0], scale[1], sz));
    mat4_mul_d3d(&rs, &mat4_translation_d3d(pos[0], pos[1], pos[2]))
}

/// Builds the Direct3D9 root transform matching `TMSkinMesh::Render` (`TMSkinMesh.cpp:658-706`).
#[must_use]
pub fn build_skin_root_matrix(pos: [f32; 3], yaw: f32, scale: [f32; 3], bone_ani: usize, ani_slot: i32) -> [f32; 16] {
    build_skin_root_matrix_ex(pos, yaw, scale, bone_ani, ani_slot, false)
}
