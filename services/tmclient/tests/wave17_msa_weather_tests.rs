//! Wave 17 Part B integration and unit tests (`static_msa.wgsl`, `MsaMeshCache`,
//! `FieldWorldObjects` on real Armia `Field1616.dat` + `cdata.bin`, and `SkyAndWeather3D`).

#![forbid(unsafe_code)]

use std::{
    env,
    f32::consts::FRAC_PI_2,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tmclient::{
    gpu::{GpuContext, GpuTextureCache, TextureHandle},
    vfs::AssetVfs,
    world_render::{
        field_scene_3d::{ATTR_GATE_BLOCK_MASK, FieldSceneStepInput, FieldWorldObjects, WorldShipInstance},
        msa_gpu::{
            MsaBlendVariant, MsaCombinerMode, MsaDrawUniforms, MsaMeshCache, MsaVertexGpu, STATIC_MSA_WGSL,
            StaticMsaPipeline, build_msa_model_matrix, compute_msa_uv_scroll_uniform, pack_msa_draw_flags,
        },
        sky_weather::{SkyAndWeather3D, WeatherStepInput, WeatherVertex3D},
    },
};
use tmclient_assets::{
    legend_stage::evaluate_legend_multitex_stage,
    msa_parser::MsaAttributeRange,
    msa_uv_anim::step_msa_uv_scroll,
    object_mask::{MASK_BYTES, OBJECT_MASK_ENC_KEYS},
    tex_policy::TextureCategory,
};
use tmclient_world::{
    ATTR_MAP_BYTES, ATTR_MAP_DIM, ATTR_ROOF_MASK, GATE_STATE_CLOSED, GATE_STATE_LOCKED, GATE_STATE_OPEN,
    GATE_STATE_OPENING, SCENE_TYPE_FIELD,
};

fn global_data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/global")
}

fn build_synthetic_msa_bytes(src_fvf: u32, tex_name_11: &[u8; 11]) -> Vec<u8> {
    let (stride, mut b) = (if src_fvf == 322 { 24_u32 } else { 32 }, Vec::new());
    b.extend(
        [src_fvf, stride, 1, 0, 0, 1, 0, 3]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    b.extend_from_slice(tex_name_11);
    b.extend_from_slice(&6_u32.to_le_bytes());
    b.extend([0_u16, 1, 2].into_iter().flat_map(u16::to_le_bytes));
    b.extend_from_slice(&(stride * 3).to_le_bytes());
    for k in [0.0_f32, 1.0, 2.0] {
        b.extend([k, k + 0.5, -k].into_iter().flat_map(f32::to_le_bytes));
        if src_fvf == 322 {
            b.extend_from_slice(&0x80FF_4020_u32.to_le_bytes());
        } else {
            b.extend([0.0_f32, 1.0, 0.0].into_iter().flat_map(f32::to_le_bytes));
        }
        b.extend([0.25_f32, 0.75].into_iter().flat_map(f32::to_le_bytes));
    }
    b
}

#[test]
fn wgsl_static_msa_parses_validates_and_compiles_headless() {
    assert_eq!(core::mem::size_of::<MsaVertexGpu>(), 56);
    assert_eq!(core::mem::size_of::<MsaDrawUniforms>(), 240);
    assert_eq!(core::mem::size_of::<WeatherVertex3D>(), 24);
    let module = wgpu::naga::front::wgsl::parse_str(STATIC_MSA_WGSL).expect("static_msa.wgsl must parse");
    let (flags, caps) = (
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    );
    wgpu::naga::valid::Validator::new(flags, caps)
        .validate(&module)
        .expect("static_msa.wgsl must validate");
    let eps: Vec<_> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(eps, vec!["vs_main", "fs_main"]);
    if let Some(ctx) = GpuContext::new_headless_if_available() {
        let pipe = StaticMsaPipeline::for_context(&ctx);
        let model = build_msa_model_matrix([1.0, 2.0, 3.0], [0.5, 0.0, 0.0], [1.0, 1.0]);
        let u = MsaDrawUniforms {
            model,
            flags: pack_msa_draw_flags(true, true, 0),
            ..Default::default()
        };
        pipe.update_uniforms(ctx.queue(), &u);
        let _ = (
            pipe.pipeline_for(MsaBlendVariant::OpaqueAlphaTest),
            pipe.pipeline_for(MsaBlendVariant::AlphaBlend),
            pipe.pipeline_for(MsaBlendVariant::AdditiveBright),
        );
    }
}

#[test]
fn legend_combiner_mappings_and_uniform_uv_scroll_parity() {
    let (c0, a0, c1, a1) = ([0.5_f32, 0.25, 0.4], 0.5_f32, [0.4_f32, 0.8, 0.5], 0.25_f32);
    assert_eq!(MsaCombinerMode::SingleTex.eval_cpu(c0, a0, c1, a1), c0);
    assert_eq!(MsaCombinerMode::Modulate.eval_cpu(c0, a0, c1, a1), [0.2, 0.2, 0.2]);
    assert_eq!(MsaCombinerMode::Modulate2x.eval_cpu(c0, a0, c1, a1), [0.4, 0.4, 0.4]);
    assert_eq!(MsaCombinerMode::Modulate4x.eval_cpu(c0, a0, c1, a1), [0.8, 0.8, 0.8]);
    assert_eq!(MsaCombinerMode::Add.eval_cpu(c0, a0, c1, a1), [0.9, 1.0, 0.9]);
    let smooth = MsaCombinerMode::AddSmooth.eval_cpu(c0, a0, c1, a1);
    assert!((smooth[0] - 0.7).abs() < 1e-6 && (smooth[1] - 0.85).abs() < 1e-6);
    assert_eq!(
        MsaCombinerMode::ModulateAlphaAddColor.eval_cpu(c0, a0, c1, a1),
        [0.7, 0.65, 0.65]
    );
    let lerped = MsaCombinerMode::Lerp.eval_cpu(c0, a0, c1, a1);
    assert!((lerped[0] - 0.475).abs() < 1e-6 && (lerped[1] - 0.3875).abs() < 1e-6);
    assert_eq!(
        (
            MsaCombinerMode::from_d3d_color_op(5),
            MsaCombinerMode::from_d3d_color_op(6)
        ),
        (MsaCombinerMode::Modulate2x, MsaCombinerMode::Modulate4x)
    );
    for ((mt, lt, tag, low), expected) in [
        ((0_i16, 0_i16, b'N', false), (MsaCombinerMode::SingleTex, 1.0)),
        ((5, 4, b'A', false), (MsaCombinerMode::Modulate, 2.0)),
        ((9, 7, b'A', true), (MsaCombinerMode::Add, 1.0)),
        ((9, 7, b'A', false), (MsaCombinerMode::AddSmooth, 1.0)),
        ((9, 7, b'C', false), (MsaCombinerMode::ModulateAlphaAddColor, 1.0)),
        ((5, 116, b'A', false), (MsaCombinerMode::Lerp, 1.0)),
    ] {
        assert_eq!(
            MsaCombinerMode::from_legend_decision(&evaluate_legend_multitex_stage(mt, lt, tag, false, false, low)),
            expected
        );
    }
    #[rustfmt::skip]
    let range = [MsaAttributeRange { attrib_id: 0, face_start: 0, face_count: 1, vertex_start: 0, vertex_count: 1 }];
    assert_eq!(compute_msa_uv_scroll_uniform(1, 322, 1_500), ([0.0, 0.0], 0));
    for c_multi in [0_u8, 1, 2, 3, 4, 5, 6, 7, 100, 101] {
        for t_ms in [750_u32, 2_500, 5_600] {
            let (mut vbuf, mut first) = ([0.0_f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.35, 0.65, 0.35, 0.65], false);
            let _ = step_msa_uv_scroll(&mut vbuf, 530, &range, c_multi, t_ms, &mut first);
            let (d, tgt) = compute_msa_uv_scroll_uniform(c_multi, 530, t_ms);
            let (d1, d2) = if tgt == 1 { (d, [0.0; 2]) } else { ([0.0; 2], d) };
            assert!((vbuf[6] - (0.35 + d1[0])).abs() < 1e-6 && (vbuf[7] - (0.65 + d1[1])).abs() < 1e-6);
            assert!((vbuf[8] - (0.35 + d2[0])).abs() < 1e-6 && (vbuf[9] - (0.65 + d2[1])).abs() < 1e-6);
        }
    }
}

#[test]
fn msa_mesh_cache_loads_meshlist_object_bin_and_fvf_530_322_via_vfs() {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = env::temp_dir().join(format!("tmclient_w17_msa_{stamp}"));
    for sub in ["Mesh", "Effect"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for (rel, bytes) in [
        (
            "Mesh/MeshList.txt",
            b"10 Mesh\\house01.msa\r\n20 Effect\\aura01.msa\r\n".to_vec(),
        ),
        ("Mesh/house01.msa", build_synthetic_msa_bytes(274, b"house01.wys")),
        ("Effect/aura01.msa", build_synthetic_msa_bytes(322, b"aura01.wyt\0")),
    ] {
        fs::write(dir.join(rel), bytes).unwrap();
    }
    let (mut obj_bin, mut csum) = (vec![0_u8; 2 * MASK_BYTES + 4], 0_i32);
    for (j, slot) in obj_bin[..2 * MASK_BYTES].iter_mut().enumerate() {
        let (m, y) = ((j / MASK_BYTES) as i32, ((j % MASK_BYTES) / 16) as i32);
        let enc = (((j * 3) & 3) as u8)
            .wrapping_add(OBJECT_MASK_ENC_KEYS[j % 170])
            .wrapping_add(j as u8);
        *slot = enc;
        csum = csum.wrapping_add((i32::from(enc as i8) % 4) + 2 * y + 5 * m);
    }
    obj_bin[2 * MASK_BYTES..].copy_from_slice(&csum.to_le_bytes());
    fs::write(dir.join("object.bin"), &obj_bin).unwrap();

    let (vfs, tex_cache) = (AssetVfs::from_dir(&dir).unwrap(), GpuTextureCache::new(false, 0));
    let mut cache = MsaMeshCache::from_vfs(&vfs).unwrap();
    assert_eq!(cache.object_masks().unwrap().mask_count(), 2);
    assert_eq!(cache.ensure_loaded(10, &vfs, &tex_cache, None).unwrap().dst_fvf, 530);
    let eff = cache.ensure_loaded(20, &vfs, &tex_cache, None).unwrap();
    assert_eq!(
        (eff.dst_fvf, eff.is_effect_namespace, eff.vertices.len()),
        (322, true, 3)
    );
    let (_, mode, s0, h_eff) = cache.resolve_sheen(&tex_cache, 10, 15, 0, false, false);
    assert_eq!((mode, s0), (MsaCombinerMode::AddSmooth, 2.0));
    assert_eq!(h_eff, TextureHandle::from_category(TextureCategory::Effect, 456));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_armia_field_dat_and_cdata_load_roof_fade_windmill_and_gates() {
    let vfs = AssetVfs::from_dir(&global_data_dir()).expect("index data/global");
    let cdata = FieldWorldObjects::load_cdata_from_vfs(&vfs).expect("parse data/global/cdata.bin");
    let mut world = FieldWorldObjects::load_chunk_for_world_pos(&vfs, Some(&cdata), 2100.0, 2100.0).unwrap();
    assert_eq!((world.chunk_xy(), world.records().len()), ([16, 16], 1398));
    let h0_rec = world.records()[world.houses().iter().find(|h| h.house_type == 0).unwrap().record_idx];
    let roof_id = h0_rec.obj_type + 1;
    #[rustfmt::skip]
    let base_inp = FieldSceneStepInput {
        server_time_ms: 5_000, focus_pos: [h0_rec.world_x + 40.0, h0_rec.world_y + 40.0],
        camera_pos: [h0_rec.world_x, 15.0, h0_rec.world_y - 12.0], open_house: false,
        dungeon_zone: 0, war_clan: 0, spring_tree: false, light_rgb: [0.7; 3], back_light_rgb: [0.4; 3],
    };

    let far_out = world.step_and_collect_draws(&base_inp, None, |_| 2.0, |_, _| true);
    let far_roof = far_out
        .draws
        .iter()
        .find(|d| d.mesh_id == roof_id && d.world_pos[0] == h0_rec.world_x)
        .unwrap();
    assert_eq!(
        (far_roof.blend_variant, far_roof.tint_rgba[3]),
        (MsaBlendVariant::OpaqueAlphaTest, 1.0)
    );

    let near_inp = FieldSceneStepInput {
        focus_pos: [h0_rec.world_x + 2.0, h0_rec.world_y + 1.0],
        ..base_inp
    };
    let near_out = world.step_and_collect_draws(
        &near_inp,
        None,
        |_| 2.0,
        |p, r| (p[0] - h0_rec.world_x).abs() <= r + 5.0,
    );
    assert!(near_out.culled_count > 500);
    let near_roof = near_out
        .draws
        .iter()
        .find(|d| d.mesh_id == roof_id && d.world_pos[0] == h0_rec.world_x)
        .unwrap();
    assert!(near_roof.blend_variant == MsaBlendVariant::AlphaBlend && (0.15..1.0).contains(&near_roof.tint_rgba[3]));

    let open_inp = FieldSceneStepInput {
        open_house: true,
        ..near_inp
    };
    let open_out = world.step_and_collect_draws(&open_inp, None, |_| 2.0, |_, _| true);
    assert!(
        open_out
            .draws
            .iter()
            .all(|d| !(d.mesh_id == roof_id && d.world_pos[0] == h0_rec.world_x))
    );

    let mut attr_map = vec![0_u8; ATTR_MAP_BYTES];
    let g_idx = world
        .add_gate(400, 141, [2100.0, 0.0, 2100.0], 0.0, GATE_STATE_LOCKED, 1_000)
        .unwrap();
    #[rustfmt::skip]
    let ship = WorldShipInstance { mesh_id: 900, cur_pos: [2100.0; 2], target_pos: [2120.0, 2110.0], base_height: 1.0, cur_angle: 0.0, phase: 0.5 };
    let _ = world.add_ship(ship);
    assert_eq!(
        world.ray_pick_locked_gate([2100.0, 1.0, 2095.0], [0.0, 0.0, 1.0]),
        Some(g_idx)
    );

    let g_inp = FieldSceneStepInput {
        focus_pos: [2100.0, 2100.0],
        ..base_inp
    };
    let _ = world.step_and_collect_draws(&g_inp, Some(&mut attr_map), |_| 2.0, |_, _| true);
    let cell_idx = ((2100 / 4) * ATTR_MAP_DIM) + (2100 / 4);
    assert_ne!(attr_map[cell_idx] & ATTR_GATE_BLOCK_MASK, 0);

    assert_eq!(world.set_gate_state(g_idx, GATE_STATE_OPENING, 2_000), Some(true));
    let _ = world.step_and_collect_draws(
        &FieldSceneStepInput {
            server_time_ms: 3_500,
            ..g_inp
        },
        Some(&mut attr_map),
        |_| 2.0,
        |_, _| true,
    );
    assert_eq!(world.gates()[g_idx].state, GATE_STATE_OPEN);
    assert!(
        (world.gates()[g_idx].last_step.open_angle - FRAC_PI_2).abs() < 1e-5
            && attr_map[cell_idx] & ATTR_GATE_BLOCK_MASK == 0
    );
    let _ = world.set_gate_state(g_idx, GATE_STATE_CLOSED, 4_000);
    assert_eq!(world.gates()[g_idx].state, GATE_STATE_CLOSED);
}

#[test]
fn sky_and_weather_3d_day_night_dungeon_and_sea_rain_snow_batches() {
    let vfs = AssetVfs::from_dir(&global_data_dir()).expect("index data/global");
    let mut attr = vfs.read("Env/AttributeMap.dat").expect("read real AttributeMap.dat");
    assert_eq!(attr.len(), ATTR_MAP_BYTES);
    for row in &mut attr.as_chunks_mut::<ATTR_MAP_DIM>().0[515..535] {
        row[515..535].fill(0);
    }
    let mut engine = SkyAndWeather3D::new(0x1234_5678);
    let sea_idx = engine.add_sea_patch([2100.0, 0.0, 2100.0], 4, 4, 0xCC33_88CC);
    engine.set_precipitation(true, true, 1.2);
    #[rustfmt::skip]
    let inp_day = WeatherStepInput { server_time_ms: 1_000, focus_height: 12.0, scene_type: SCENE_TYPE_FIELD, ..Default::default() };
    let day = engine.step_frame(&inp_day, Some(&attr));
    let sea_msa_len = engine.sea_patches()[sea_idx].build_msa_triangle_vertices().len();
    assert_eq!(
        (day.sun_flares.len(), day.sea_vertices.len(), sea_msa_len),
        (12, 96, 96)
    );
    assert!(!day.rain_vertices.is_empty() && day.rain_vertices.len().is_multiple_of(6));
    assert!(!day.snow_vertices.is_empty() && day.snow_vertices.len().is_multiple_of(6));
    assert_eq!(day.snow_vertices[0].to_msa_vertex_gpu().pos, day.snow_vertices[0].pos);

    engine.set_weather_state(3, 2_000, 0);
    let night = engine.step_frame(
        &WeatherStepInput {
            server_time_ms: 3_000,
            ..inp_day
        },
        Some(&attr),
    );
    assert!(
        night.moon_billboard.is_some()
            && night.star_vertices.len() == 120
            && day.sea_vertices[0].pos[1] != night.sea_vertices[0].pos[1]
    );
    let dungeon = engine.step_frame(
        &WeatherStepInput {
            server_time_ms: 4_000,
            dungeon_zone: 1,
            ..inp_day
        },
        Some(&attr),
    );
    assert!(dungeon.sun_flares.is_empty() && dungeon.moon_billboard.is_none() && dungeon.sky.fog_end <= 70.0);

    for row in &mut attr.as_chunks_mut::<ATTR_MAP_DIM>().0[515..535] {
        row[515..535].fill(ATTR_ROOF_MASK);
    }
    let indoor = engine.step_frame(
        &WeatherStepInput {
            server_time_ms: 4_500,
            ..inp_day
        },
        Some(&attr),
    );
    assert!(indoor.rain_vertices.is_empty() && indoor.snow_vertices.is_empty());
}
