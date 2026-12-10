//! Wave 17 Part A integration & real-data verification suite:
//! - Headless `wgpu::naga` WGSL parser + full `Validator` verification of `terrain.wgsl`
//! - `Camera3D` left-handed `[0, 1]` clip-space depth, `ui_preview_view_proj` (`SetMatrixForUI`),
//!   isometric presets, 6-plane Gribb-Hartmann frustum sphere test, and `< 1e-3` `pick_ground_tile` precision
//! - Real `data/global/cdata.bin` + Armia `(2100, 2100)` (`Env/Field1616.trn` + `Env/Field1716.trn`)
//!   checksum verification, `48 B` `TerrainVertex` VB/IB generation, quake Y wave, dungeon UV scroll,
//!   `3x3` (`128x128` -> `512x512`) `UI/m%02d%02d.wyt` minimap composition, and headless `wgpu` draw pass.

#![forbid(unsafe_code)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use tmclient::{
    camera::{Camera3D, UI_PREVIEW_DEFAULT_DIST, mat4_mul_vec4},
    gpu::{GpuContext, GpuTextureCache, MINIMAP_DIM, Pipeline2D, TextureHandle},
    vfs::AssetVfs,
    world_render::terrain_gpu::{
        MINIMAP_TILE_DIM, TERRAIN_STAGE1_DISABLED, TERRAIN_STAGE1_MODULATE2X, TERRAIN_WGSL, TerrainChunkManager,
        TerrainCullMode, TerrainLoadError, TerrainPipeline, TerrainUniforms, TerrainVertex,
    },
};
use tmclient_world::{
    AttachSide, ChecksumMatrix, FileTileInfo, GroundChunkSoA, SCENE_TYPE_FIELD, TrnError,
    trn_codec::{CHUNK_TILE_COUNT, TILE_PAYLOAD_BYTES, parse_trn_bytes},
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "tmc-w17-{tag}-{}-{ns}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn build_wyt_solid_128(bgra: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(22 + MINIMAP_TILE_DIM * MINIMAP_TILE_DIM * 4);
    out.extend_from_slice(b"WT10");
    let mut hdr = [0_u8; 18];
    (hdr[2], hdr[16], hdr[17]) = (2, 32, 0x28);
    hdr[12..14].copy_from_slice(&(MINIMAP_TILE_DIM as u16).to_le_bytes());
    hdr[14..16].copy_from_slice(&(MINIMAP_TILE_DIM as u16).to_le_bytes());
    out.extend_from_slice(&hdr);
    out.extend(core::iter::repeat_n(bgra, MINIMAP_TILE_DIM * MINIMAP_TILE_DIM).flatten());
    out
}

fn build_flat_trn(pos_x: u8, pos_y: u8, height_step: i8, s_tile_index: i16) -> Vec<u8> {
    let mut trn = vec![5, b'F', b'i', b'e', b'l', b'd', pos_x, pos_y];
    let rec = FileTileInfo {
        c_height: height_step,
        s_tile_index,
        s_back_tile_index: 2,
        dw_color: 0x00FF_FFFF,
        ..Default::default()
    }
    .to_le_bytes();
    trn.extend(core::iter::repeat_n(rec, CHUNK_TILE_COUNT).flatten());
    trn
}

fn patch_overlay_cdata_for_trn(cdata: &mut [u8], trn_bytes: &[u8]) {
    let parsed = parse_trn_bytes(trn_bytes, None, false).unwrap();
    let hdr_end = 1 + (trn_bytes[0] as usize).min(128) + 2;
    let sum = ChecksumMatrix::compute_tile_checksum(
        parsed.pos_x,
        parsed.pos_y,
        &trn_bytes[hdr_end..hdr_end + TILE_PAYLOAD_BYTES],
    );
    let off = ((parsed.pos_y as usize) * 32 + (parsed.pos_x as usize)) * 4;
    cdata[off..off + 4].copy_from_slice(&sum.to_le_bytes());
}

#[test]
fn terrain_wgsl_parses_and_passes_full_naga_validation() {
    assert_eq!(
        (
            core::mem::size_of::<TerrainVertex>(),
            core::mem::size_of::<TerrainUniforms>()
        ),
        (48, 160)
    );
    let module = wgpu::naga::front::wgsl::parse_str(TERRAIN_WGSL).expect("terrain.wgsl must parse cleanly");
    let mut validator = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    );
    validator
        .validate(&module)
        .expect("terrain.wgsl must pass full Naga WGSL validation");
    let eps: Vec<&str> = module.entry_points.iter().map(|ep| ep.name.as_str()).collect();
    assert_eq!(eps, vec!["vs_main", "fs_main"]);
}

#[test]
fn camera3d_lh_zero_to_one_depth_presets_frustum_ui_preview_and_sub_millimeter_picking() {
    let mut cam = Camera3D::from_look_at([0.0, 0.0, -10.0], [0.0, 0.0, 0.0], 800.0 / 600.0);
    (cam.z_near, cam.z_far) = (1.0, 200.0);

    let ndc_near = cam.project_world_to_ndc([0.0, 0.0, -9.0]).unwrap();
    let ndc_far = cam.project_world_to_ndc([0.0, 0.0, 190.0]).unwrap();
    let ndc_ru = cam.project_world_to_ndc([2.0, 3.0, 10.0]).unwrap();
    assert!(ndc_near[2].abs() < 1e-5 && (ndc_far[2] - 1.0).abs() < 1e-5);
    assert!(ndc_ru[0] > 0.0 && ndc_ru[1] > 0.0 && (0.0..=1.0).contains(&ndc_ru[2]));

    assert!(cam.sphere_in_frustum([0.0, 0.0, 20.0], 1.0) && cam.sphere_in_frustum([0.0, 0.0, -9.4], 0.5));
    assert!(!cam.sphere_in_frustum([0.0, 0.0, -9.8], 0.5) && cam.sphere_in_frustum([0.0, 0.0, 190.4], 0.5));
    assert!(!cam.sphere_in_frustum([0.0, 0.0, 191.0], 0.5) && !cam.sphere_in_frustum([150.0, 0.0, 10.0], 2.0));

    let c0 = mat4_mul_vec4(
        Camera3D::ui_preview_view_proj(4.0 / 3.0, UI_PREVIEW_DEFAULT_DIST, 0.0),
        [0.0, 0.0, 0.0, 1.0],
    );
    assert!(
        (c0[0] / c0[3]).abs() < 1e-6 && (c0[1] / c0[3]).abs() < 1e-6 && (c0[2] / c0[3]) > 0.0 && (c0[2] / c0[3]) < 1.0
    );

    let mut field_cam = Camera3D::new(1024.0 / 768.0);
    field_cam.set_focus_pos([2100.0, 0.0, 2100.0]);
    assert_eq!(
        [
            field_cam.cycle_preset(false).new_mode,
            field_cam.cycle_preset(false).new_mode,
            field_cam.cycle_preset(false).new_mode
        ],
        [1, 2, 0]
    );
    assert_eq!(field_cam.cycle_preset(true).new_mode, 2);
    field_cam.set_quarter_view(false);
    let h0 = field_cam.horizon_angle;
    field_cam.orbit_and_zoom(40, -25, -240);
    assert!((field_cam.horizon_angle - h0).abs() > 0.1 && (field_cam.sight_length - 6.0).abs() < 1e-4);

    let mut open_chunk = GroundChunkSoA::default();
    open_chunk
        .load_trn_bytes(&build_flat_trn(1, 1, 25, 40), None, false)
        .unwrap();
    let (vp_w, vp_h) = (1280.0_f32, 720.0_f32);
    let mut pick_cam = Camera3D::new(vp_w / vp_h);

    for (focus, target) in [
        ([192.0_f32, 2.5, 192.0], [192.0_f32, 2.5, 192.0]),
        ([192.0, 2.5, 192.0], [186.35, 2.5, 189.80]),
        ([192.0, 2.5, 192.0], [198.75, 2.5, 196.25]),
        ([253.0, 2.5, 253.0], [253.50, 2.5, 253.50]),
    ] {
        pick_cam.set_focus_pos(focus);
        let [sx, sy, sz] = pick_cam.project_world_to_screen(target, vp_w, vp_h).unwrap();
        assert!((0.0..=1.0).contains(&sz));
        let (hit, ok) = pick_cam.pick_ground_tile(&open_chunk, sx, sy, vp_w, vp_h, false, [0.0; 3]);
        let err = ((hit[0] - target[0]).powi(2) + (hit[1] - target[1]).powi(2) + (hit[2] - target[2]).powi(2)).sqrt();
        assert!(
            ok && err < 1e-3,
            "pick_ground_tile world error {err} >= 1e-3 (hit={hit:?}, expected={target:?})"
        );
    }
}

#[test]
fn real_armia_trn_cdata_checksum_terrain_vb_quake_dungeon_scroll_minimap_and_headless_gpu() {
    let global_dir = repo_root().join("data/global");
    let raw_global_vfs = AssetVfs::from_dir(&global_dir).unwrap();
    let mut raw_mgr = TerrainChunkManager::new();
    raw_mgr.load_cdata(&raw_global_vfs).unwrap();
    assert!(matches!(
        raw_mgr.load_chunk_for_world_pos(&raw_global_vfs, 2100.0, 2100.0, true),
        Err(TerrainLoadError::Trn(TrnError::ChecksumMismatch {
            pos_x: 16,
            pos_y: 16,
            ..
        }))
    ));

    let overlay = TempDirGuard::new("client-layer");
    fs::create_dir_all(overlay.0.join("UI")).unwrap();
    let mut layer_cdata = raw_global_vfs.read("cdata.bin").unwrap();
    patch_overlay_cdata_for_trn(&mut layer_cdata, &raw_global_vfs.read("Env/Field1616.trn").unwrap());
    patch_overlay_cdata_for_trn(&mut layer_cdata, &raw_global_vfs.read("Env/Field1716.trn").unwrap());
    fs::write(overlay.0.join("cdata.bin"), &layer_cdata).unwrap();
    fs::write(
        overlay.0.join("UI/m1616.wyt"),
        build_wyt_solid_128([0x44, 0x88, 0xCC, 0xFF]),
    )
    .unwrap();
    fs::write(
        overlay.0.join("UI/m0000.wyt"),
        build_wyt_solid_128([0x05, 0x05, 0x05, 0xFF]),
    )
    .unwrap();

    let vfs = AssetVfs::from_dirs(&global_dir, Some(&overlay.0)).unwrap();
    let mut mgr = TerrainChunkManager::new();
    mgr.load_cdata(&vfs).unwrap();
    assert_eq!(
        TerrainChunkManager::chunk_coords_for_world_pos(2100.0, 2100.0),
        [16, 16]
    );
    let armia = mgr
        .load_chunk_for_world_pos(&vfs, 2100.0, 2100.0, true)
        .expect("Armia Field1616.trn checksum match");
    assert_eq!((armia.offset_index, armia.offset), ([16, 16], [2048.0, 2048.0]));
    assert_eq!(
        mgr.attach_neighbor_chunk(&vfs, 17, 16, true).unwrap(),
        Some(AttachSide::Right)
    );

    let h_armia = mgr.sample_height(2100.0, 2100.0);
    assert!(h_armia > -100.0 && h_armia < 100.0);
    let mut cam = Camera3D::new(1024.0 / 768.0);
    cam.set_focus_pos([2100.0, h_armia, 2100.0]);
    let mesh_calm = mgr.build_visible_mesh(&cam, SCENE_TYPE_FIELD, 5_000);
    assert!(!mesh_calm.vertices.is_empty() && mesh_calm.indices.len() * 4 == mesh_calm.vertices.len() * 6);
    assert!(
        mesh_calm
            .batches
            .iter()
            .all(|b| b.stage1_mode == tmclient::world_render::TERRAIN_STAGE1_MODULATE)
    );
    assert!(mesh_calm.vertices.iter().all(|v| v.color_rgba[3] == 255));

    mgr.trigger_earthquake([26.0, 26.0], 2.5, 5_000);
    let mesh_quake = mgr.build_visible_mesh(&cam, SCENE_TYPE_FIELD, 5_500);
    assert!(
        mesh_calm
            .vertices
            .iter()
            .zip(&mesh_quake.vertices)
            .any(|(a, b)| (a.pos[1] - b.pos[1]).abs() > 1e-4)
    );

    let mut tex_cache = GpuTextureCache::new(true, 20);
    assert_eq!(
        mgr.compose_minimap_3x3(&vfs, &mut tex_cache, None),
        9 * MINIMAP_TILE_DIM * MINIMAP_TILE_DIM
    );
    assert_eq!(
        tex_cache.minimap_pixels()[128 * MINIMAP_DIM + 128],
        u32::from_le_bytes([0xCC, 0x88, 0x44, 0xFF])
    );
    assert_eq!(tex_cache.dimensions(TextureHandle::DYNAMIC_MINIMAP), Some((512, 512)));
    assert!(mgr.minimap_uv_rect([2100.0, 2100.0], 0.6).unwrap().width > 0);

    let dng_dir = TempDirGuard::new("dungeon-trn");
    fs::create_dir_all(dng_dir.0.join("Env")).unwrap();
    let mut dng_trn = build_flat_trn(20, 30, 0, 160);
    dng_trn[8..20].copy_from_slice(
        &FileTileInfo {
            s_tile_index: 28,
            dw_color: 0x00FF_FFFF,
            ..Default::default()
        }
        .to_le_bytes(),
    );
    fs::write(dng_dir.0.join("Env/Field2030.trn"), &dng_trn).unwrap();
    let mut dng_mgr = TerrainChunkManager::new();
    dng_mgr
        .load_center_chunk(&AssetVfs::from_dir(&dng_dir.0).unwrap(), 20, 30, false)
        .unwrap();
    cam.set_focus_pos([20.0 * 128.0 + 10.0, 0.0, 30.0 * 128.0 + 10.0]);
    let dng_mesh = dng_mgr.build_visible_mesh(&cam, SCENE_TYPE_FIELD, 2_500);
    assert!(
        dng_mesh
            .batches
            .iter()
            .any(|b| b.stage1_mode == TERRAIN_STAGE1_DISABLED && (b.scroll_uv01[0] - 0.25).abs() < 1e-5)
    );
    assert!(
        dng_mesh
            .batches
            .iter()
            .any(|b| b.stage1_mode == TERRAIN_STAGE1_MODULATE2X
                && b.tex1_env_idx == 344
                && (b.scroll_uv01[3] - 0.25).abs() < 1e-5)
    );

    if let Some(ctx) = GpuContext::new_headless_if_available() {
        let pipe_2d = Pipeline2D::for_context(&ctx);
        let _ = mgr.compose_minimap_3x3(&vfs, &mut tex_cache, Some((ctx.device(), ctx.queue(), &pipe_2d)));
        let trn_pipe = TerrainPipeline::for_context(&ctx);
        let (vb, ib) = trn_pipe.create_mesh_buffers(ctx.device(), ctx.queue(), &mesh_calm);
        trn_pipe.update_uniforms(ctx.queue(), &TerrainUniforms::from_camera(&cam));
        let mut enc = ctx
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("w17_trn_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: ctx.offscreen_color_view().unwrap(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: ctx.depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mm_view = tex_cache.get(TextureHandle::DYNAMIC_MINIMAP).unwrap().view().unwrap();
            let t_bg = trn_pipe.create_stage_bind_group(ctx.device(), mm_view, mm_view);
            rpass.set_pipeline(trn_pipe.pipeline_for(TerrainCullMode::Back));
            rpass.set_bind_group(0, trn_pipe.uniform_bind_group(), &[]);
            rpass.set_bind_group(1, &t_bg, &[]);
            rpass.set_vertex_buffer(0, vb.slice(..));
            rpass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            for b in &mesh_calm.batches {
                rpass.draw_indexed(b.index_start..b.index_start + b.index_count, 0, 0..1);
            }
        }
        ctx.queue().submit(core::iter::once(enc.finish()));
    }
}
