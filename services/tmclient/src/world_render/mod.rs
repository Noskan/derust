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
use tmclient_entities::anisound_table::AniSoundTable;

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

/// Allocates and populates a 4-byte-aligned GPU vertex or index buffer.
pub(crate) fn alloc_vbuf(dev: &wgpu::Device, q: &wgpu::Queue, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    let size = ((bytes.len().max(4) + 3) & !3) as u64;
    let b = dev.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !bytes.is_empty() {
        q.write_buffer(&b, 0, bytes);
    }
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

/// Resolves `skin_ani_slot` against `AniSoundTable` and loaded `.ani` clips in `cache`.
#[must_use]
pub fn resolve_clip_index(
    cache: &SkeletonAnimCache,
    ani: &AniSoundTable,
    bone_ani: usize,
    skin_ani_slot: i32,
) -> usize {
    let Some(skel) = cache.skeleton(bone_ani) else {
        return 0;
    };
    if skel.clips.is_empty() {
        return 0;
    }
    let mapped = ani.ani(bone_ani as i32, skin_ani_slot) as i32;
    let target = if mapped > 0 { mapped } else { skin_ani_slot.max(0) };
    skel.clips
        .iter()
        .position(|c| c.valid_id == target)
        .unwrap_or_else(|| (skin_ani_slot.max(0) as usize).min(skel.clips.len() - 1))
}

/// Builds the Direct3D9 root transform matching `TMSkinMesh::Render` (`TMSkinMesh.cpp:658-706`).
#[must_use]
pub fn build_skin_root_matrix(
    pos: [f32; 3],
    yaw: f32,
    mut scale: [f32; 3],
    bone_ani: usize,
    ani_slot: i32,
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
    let rs = mat4_mul_d3d(&rot, &mat4_scaling_d3d(scale[0], scale[1], scale[2]));
    mat4_mul_d3d(&rs, &mat4_translation_d3d(pos[0], pos[1], pos[2]))
}
