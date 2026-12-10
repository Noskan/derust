//! Wave 19 Part D (`vfx-skills-19`) integration suite: `naga` & headless `wgpu` validation of
//! `vfx_billboard.wgsl` (`AlphaDefault` + `AdditiveBright`, `depth_write_enabled: false`),
//! real `Derust/Effect/EffectTextureList.bin` (`552` populated slots) resolution & upload,
//! `48`-frame Catmull-Rom/Slerp sword swing ribbons, `TMArrow`, all **19 `TMEffect*` families**,
//! all **24 visual skills**, and `0x0367`/`0x039D`/`0x039E`/`0x0338`/`0x03B2` -> `TMFont3` projection.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
#[rustfmt::skip]
use tmclient::{
    camera::Camera3D, gpu::{GpuContext, GpuTextureCache, Pipeline2D}, scenes::new_wire_pkt, vfs::AssetVfs,
    vfx_render::{ArrowSpawnSpec, EffectFamily19, EffectSpawnSpec, EffectsArena19, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO, OPCODE_CNF_MOB_KILL, OPCODE_REQ_SUMMON, SkillCastRequest, SkillsVfxDirector24, SwSwingSpawnSpec, VFX_BILLBOARD_WGSL, VfxBillboardPipeline, VfxBlendMode, VfxSceneManager, VfxUniforms, VfxVertexGpu, VisualSkill24, ensure_effect_tex_resident, eval_vfx_fog_cpu, resolve_effect_tex_index},
    widgets::UiDrawPrimitive,
};
#[rustfmt::skip]
use tmclient_assets::{tex_list_soa::{TEXTURE_LIST_RECORD_SIZE, TextureTableSoA}, tex_policy::TextureCategory, tex_set_atlas::UiTextureAtlas};
use tmclient_vfx::{d3d_math::mat4_identity as d3d_identity, sw_swing_soa::resolve_sw_mix_color};

fn find_derust_dir() -> Option<PathBuf> {
    [
        Path::new("../build/derust-cliente/Derust"),
        Path::new("build/derust-cliente/Derust"),
        Path::new("/home/noskan/Documentos/derust/build/derust-cliente/Derust"),
    ]
    .into_iter()
    .find(|p| p.join("Effect/EffectTextureList.bin").is_file())
    .map(Path::to_path_buf)
}

fn build_attack_pkt(opcode: u16, size: usize, attacker: u16, skill: i16, crit: i8, dams: &[(u16, i32)]) -> Vec<u8> {
    let mut pkt = new_wire_pkt(size, opcode, attacker, 1_000);
    for (off, val) in [(34, 100_u16), (36, 100), (38, 106), (40, 100), (42, attacker)] {
        pkt[off..off + 2].copy_from_slice(&val.to_le_bytes());
    }
    pkt[48] = crit as u8;
    pkt[56..58].copy_from_slice(&skill.to_le_bytes());
    for (idx, &(tid, dmg)) in dams.iter().enumerate() {
        let off = 60 + idx * 8;
        pkt[off..off + 2].copy_from_slice(&tid.to_le_bytes());
        pkt[off + 4..off + 8].copy_from_slice(&dmg.to_le_bytes());
    }
    pkt
}

#[test]
fn wgsl_vfx_billboard_validates_via_naga_and_renders_alpha_and_additive_headless() {
    assert_eq!(core::mem::size_of::<VfxVertexGpu>(), 32);
    assert_eq!(VfxVertexGpu::buffer_layout().array_stride, 32);
    assert_eq!(core::mem::size_of::<VfxUniforms>(), 208);

    let rgba = VfxVertexGpu::new([1.0, 2.0, 3.0], 0xB464_3219, [0.5, 0.25]).unpacked_rgba();
    assert!((rgba[3] - (180.0 / 255.0)).abs() < 1e-5 && (rgba[0] - (100.0 / 255.0)).abs() < 1e-5);

    let fog_rgb = [0.25, 0.45, 0.75];
    assert_eq!(
        eval_vfx_fog_cpu(
            [1.0, 0.8, 0.4],
            100.0,
            [20.0, 80.0],
            fog_rgb,
            VfxBlendMode::AdditiveBright
        ),
        [0.0; 3]
    );
    assert_eq!(
        eval_vfx_fog_cpu(
            [1.0, 0.8, 0.4],
            100.0,
            [20.0, 80.0],
            fog_rgb,
            VfxBlendMode::AlphaDefault
        ),
        fog_rgb
    );

    let module = wgpu::naga::front::wgsl::parse_str(VFX_BILLBOARD_WGSL).expect("vfx_billboard.wgsl must parse");
    let mut validator = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    );
    validator.validate(&module).expect("vfx_billboard.wgsl must validate");
    let eps: Vec<&str> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(eps, vec!["vs_main", "fs_main"]);

    if let Some(ctx) = GpuContext::new_headless_if_available() {
        let pipe = VfxBillboardPipeline::for_context(&ctx);
        let cam = Camera3D::from_look_at([0.0, 6.0, -10.0], [0.0, 1.5, 0.0], 800.0 / 600.0);
        let mut fx = EffectsArena19::with_capacity(16);
        fx.spawn_effect(
            EffectSpawnSpec::new(EffectFamily19::BillBoard, [0.0, 1.5, 0.0], 0xFFFF_FFFF, [1000, 1000])
                .with_blend(VfxBlendMode::AlphaDefault),
        );
        fx.spawn_effect(EffectSpawnSpec::new(
            EffectFamily19::EffectCharge,
            [1.0, 1.0, 0.0],
            0xB4FF_8844,
            [1000, 1000],
        ));
        fx.step_all(1500, 0.016, |_| None);
        let (verts, batches) = fx.build_batches(&cam);
        assert!(batches.iter().any(|b| b.blend == VfxBlendMode::AlphaDefault));
        assert!(batches.iter().any(|b| b.blend == VfxBlendMode::AdditiveBright));

        let vb = pipe.create_vertex_buffer(ctx.device(), ctx.queue(), &verts);
        let u_alpha = VfxUniforms::from_camera(&cam, fog_rgb, [20.0, 90.0], VfxBlendMode::AlphaDefault);
        let (_, bg_alpha) = pipe.create_draw_binding(ctx.device(), ctx.queue(), &u_alpha);
        let (_, bg_add) = pipe.create_draw_binding(
            ctx.device(),
            ctx.queue(),
            &u_alpha.with_blend(VfxBlendMode::AdditiveBright),
        );

        let mut enc = ctx
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("w19_vfx") });
        {
            #[rustfmt::skip]
            let c_att = [Some(wgpu::RenderPassColorAttachment {
                view: ctx.offscreen_color_view().unwrap(), depth_slice: None, resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })];
            #[rustfmt::skip]
            let d_att = Some(wgpu::RenderPassDepthStencilAttachment {
                view: ctx.depth_view(), stencil_ops: None,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
            });
            #[rustfmt::skip]
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("w19_vfx_pass"), color_attachments: &c_att, depth_stencil_attachment: d_att,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            rp.set_vertex_buffer(0, vb.slice(..));
            rp.set_bind_group(1, pipe.white_bind_group(), &[]);
            for b in &batches {
                rp.set_pipeline(pipe.pipeline_for(b.blend));
                rp.set_bind_group(
                    0,
                    if b.blend == VfxBlendMode::AlphaDefault {
                        &bg_alpha
                    } else {
                        &bg_add
                    },
                    &[],
                );
                rp.draw(b.vertex_range.clone(), 0..1);
            }
        }
        ctx.queue().submit(core::iter::once(enc.finish()));
    }
}

#[test]
fn real_derust_effect_texture_list_resolves_552_slots_and_uploads() {
    let mut syn_raw = vec![0_u8; TEXTURE_LIST_RECORD_SIZE * 4];
    syn_raw[..16].copy_from_slice(b"Effect\\smog.wys\0");
    syn_raw[TEXTURE_LIST_RECORD_SIZE * 3..TEXTURE_LIST_RECORD_SIZE * 3 + 17].copy_from_slice(b"Effect\\Swing.wys\0");
    let mut syn_cache = GpuTextureCache::new(true, 0);
    syn_cache.set_table(TextureCategory::Effect, TextureTableSoA::from_global_bytes(&syn_raw, 4));
    assert_eq!(resolve_effect_tex_index(&syn_cache, "0"), Some(0));
    assert_eq!(resolve_effect_tex_index(&syn_cache, "1"), None);
    assert_eq!(resolve_effect_tex_index(&syn_cache, "Effect\\Swing.wyt"), Some(3));
    assert_eq!(resolve_effect_tex_index(&syn_cache, "smog"), Some(0));

    let Some(derust) = find_derust_dir() else { return };
    let vfs = AssetVfs::from_dir(&derust).expect("index Derust VFS");
    let raw = vfs
        .read("Effect/EffectTextureList.bin")
        .expect("read EffectTextureList.bin");
    let total_slots = raw.len() / TEXTURE_LIST_RECORD_SIZE;
    assert_eq!(total_slots, 600);
    let table = TextureTableSoA::from_global_bytes(&raw, total_slots);
    let populated = (0..table.len()).filter(|&i| !table.name_bytes(i).is_empty()).count();
    assert_eq!(populated, 552);

    let ctx_opt = GpuContext::new_headless_if_available();
    let pipe2d_opt = ctx_opt.as_ref().map(Pipeline2D::for_context);
    let mut cache = GpuTextureCache::new(ctx_opt.as_ref().is_none_or(|c| c.supports_bc_compression), 0);
    cache.set_table(TextureCategory::Effect, table);

    for (q, exp) in [
        ("3", Some(3)),
        ("Effect\\Swing.wyt", Some(3)),
        ("Swing", Some(3)),
        ("levelup", Some(54)),
    ] {
        assert_eq!(resolve_effect_tex_index(&cache, q), exp);
    }
    let gpu_ctx = match (&ctx_opt, &pipe2d_opt) {
        (Some(c), Some(p)) => Some((c.device(), c.queue(), p)),
        _ => None,
    };
    let h_swing = ensure_effect_tex_resident(&mut cache, Some(&vfs), gpu_ctx, 3, 1_000).expect("upload Swing.wys");
    assert!(cache.dimensions(h_swing).unwrap().0 >= 16);
    if let (Some(c), Some(view)) = (&ctx_opt, cache.get(h_swing).and_then(|e| e.view())) {
        let _bg = VfxBillboardPipeline::for_context(c).create_tex_bind_group(c.device(), view);
    }
}

#[test]
fn catmull_rom_sword_swings_arrows_and_all_19_tmeffect_families_emit_batches() {
    assert_eq!(EffectFamily19::ALL.len(), 19);
    assert_eq!(resolve_sw_mix_color(144), Some(0));
    let cam = Camera3D::default();

    let mut chg_arena = EffectsArena19::with_capacity(4);
    chg_arena.spawn_effect(
        EffectSpawnSpec::new(EffectFamily19::EffectCharge, [5.0, 1.0, 5.0], 0xB45A_2D14, [1000, 1000]).with_sub_type(1),
    );
    chg_arena.step_all(1500, 0.016, |_| None);
    let (chg_verts, _) = chg_arena.build_batches(&cam);
    assert!(!chg_verts.is_empty());
    assert_eq!(
        (chg_verts[0].color_argb >> 24) & 0xFF,
        0xB4,
        "TMEffectCharge must preserve scaled dwA"
    );

    let mut sw_arena = EffectsArena19::with_capacity(8);
    let sw_id = sw_arena.spawn_sw_swing(SwSwingSpawnSpec {
        mix_effect: 95,
        start_ms: 1000,
        ..Default::default()
    });
    for (k, _) in [0_u8; 8].iter().enumerate() {
        let a = (k as f32) * 0.25;
        sw_arena.push_swing_sample(sw_id, [a, 1.0, 0.0], [a, 2.4, 0.5]);
    }
    let sl_id = sw_arena.spawn_sw_swing(SwSwingSpawnSpec {
        weapon_type: 33,
        start_ms: 1000,
        ..Default::default()
    });
    let mut m_eff = d3d_identity();
    (m_eff[12], m_eff[13], m_eff[14]) = (2.0, 1.5, 3.0);
    sw_arena.step_swing_slerp_frame(sl_id, 1600, 6, d3d_identity(), m_eff);
    #[rustfmt::skip]
    sw_arena.spawn_arrow(ArrowSpawnSpec { start_pos: [0.0, 1.5, 0.0], target_pos: [12.0, 1.5, 0.0], arc_height: 2.0, proj_type: 151, level: 3, start_ms: 1000 });
    sw_arena.step_all(1300, 0.016, |_| None);
    let (sw_verts, sw_batches) = sw_arena.build_batches(&cam);
    assert!(sw_verts.len() >= 90 && !sw_batches.is_empty());

    let mut all19 = EffectsArena19::with_capacity(64);
    for (idx, fam) in EffectFamily19::ALL.into_iter().enumerate() {
        let sub = if fam == EffectFamily19::EffectLevelUp { -1 } else { 2 };
        let spec = EffectSpawnSpec::new(fam, [idx as f32, 2.0, 4.0], 0xDDFF_AA66, [1000, 1200])
            .with_end([idx as f32 + 1.5, 3.5, 6.0])
            .with_sub_type(sub);
        let id = all19.spawn_effect(spec);
        if fam == EffectFamily19::EffectSwSwing {
            all19.push_swing_sample(id, [0.0, 1.0, 0.0], [0.0, 2.2, 0.0]);
            all19.push_swing_sample(id, [1.0, 1.1, 0.0], [1.0, 2.3, 0.0]);
        }
    }
    all19.step_all(1500, 0.016, |_| Some(([3.0, 1.0, 3.0], 0.5, false)));
    let (v19, b19) = all19.build_batches(&cam);
    assert!(v19.len() > 150 && !b19.is_empty() && !all19.screen_quads_2d.is_empty());
}

#[test]
#[rustfmt::skip]
fn all_24_visual_skills_enforce_bug_guards_and_meteor_impact_burst() {
    assert_eq!(VisualSkill24::ALL.len(), 24);
    let (mut fx, mut dir) = (EffectsArena19::with_capacity(128), SkillsVfxDirector24::with_capacity(32));

    let sh_rep = dir.cast_skill(SkillCastRequest { skill: VisualSkill24::MagicShield, owner_xy: [124.5, 338.25], owner_height: 2.75, caster_id: Some(10), start_ms: 1000, ..Default::default() }, &mut fx);
    assert_eq!(sh_rep.spawn_pos, [124.5, 2.75, 338.25], "MagicShield must use owner_xy[1] for Z");

    let ds_oob = dir.cast_skill(SkillCastRequest { skill: VisualSkill24::DoubleSwing, level: 99, start_ms: 1000, ..Default::default() }, &mut fx);
    assert!(!ds_oob.has_lightmap, "DoubleSwing level 99 must guard has_lightmap == false");

    let ex_neg = dir.cast_skill(SkillCastRequest { skill: VisualSkill24::Explosion2, level: -3, start_ms: 1000, ..Default::default() }, &mut fx);
    assert!(!ex_neg.fire_spec_valid, "Explosion2 negative level must guard fire_spec_valid == false");

    let met = dir.cast_skill(SkillCastRequest { skill: VisualSkill24::MeteorStorm, level: 0, start_pos: [0.0; 3], target_pos: [10.0, 1.0, 10.0], start_ms: 1000, ..Default::default() }, &mut fx);
    assert!(met.sfx_ids.contains(&160));
    let _ = dir.step_skills(1200, 60.0, |_| None, &mut fx);
    let before_imp = fx.particle_soa.pos_x.len();
    let imp_sfx = dir.step_skills(1000 + met.life_ms + 50, 60.0, |_| None, &mut fx);
    assert!(imp_sfx.contains(&162) && fx.particle_soa.pos_x.len() >= before_imp + 14);

    for (idx, sk) in VisualSkill24::ALL.into_iter().enumerate() {
        let base = [idx as f32 * 2.0, 1.0, 4.0];
        let rep = dir.cast_skill(SkillCastRequest { skill: sk, level: 0, start_pos: base, target_pos: [base[0] + 5.0, 1.0, 9.0], owner_xy: [base[0], base[2]], owner_height: 1.0, start_ms: 2000, fps: 60.0, ..Default::default() }, &mut fx);
        assert!(!rep.sfx_ids.is_empty(), "skill {sk:?} should emit cast SFX");
    }
    let volley_sfx = dir.cast_meteor_volley([12.0, 1.0, 12.0], 2000, false, &mut fx);
    assert!(!volley_sfx.is_empty());
    let _ = dir.step_skills(2300, 60.0, |_| None, &mut fx);
    fx.step_all(2300, 0.016, |_| None);
    let (verts, batches) = fx.build_batches(&Camera3D::default());
    assert!(!verts.is_empty() && !batches.is_empty());
}

#[test]
#[rustfmt::skip]
fn attack_0x0367_and_combat_packets_trigger_vfx_and_project_tmfont3_damage() {
    let mut atlas_txt = String::new();
    for set in [137_u32, 138, 139, 140, 141] {
        atlas_txt.push_str(&format!("[Dmg{set}]\nSetIndex: {set}\nItemCount: 16\n"));
        for (g, _) in [0_u8; 16].iter().enumerate() { atlas_txt.push_str(&format!("10,{},0,14,18,0,0\n", g * 14)); }
    }
    let (atlas, mut mgr) = (UiTextureAtlas::parse_text(&atlas_txt), VfxSceneManager::with_capacity(32));
    let actor_pos = |id: u16| match id { 1 => Some([100.0, 1.0, 100.0]), 2 => Some([102.0, 1.0, 100.0]), 3 => Some([103.0, 1.0, 101.0]), 4 => Some([101.0, 1.0, 102.0]), _ => None };

    let pkt_367 = build_attack_pkt(OPCODE_ATTACK_MULTI, 168, 1, 27, 1, &[(2, 1450), (3, -320), (4, 0)]);
    let out_367 = mgr.on_packet(&pkt_367, 1000, actor_pos);
    // double_critical = 1 (bit 0 = Double Attack): positive hit 1450 splits into 2 staggered hits,
    // plus 1 Heal (-320) and 1 Miss (0) = 4 floating pops.
    assert!(out_367.handled && out_367.spawned_damage_count == 4);
    assert_eq!(out_367.triggered_skill, Some(VisualSkill24::MeteorStorm));

    let pkt_39d = build_attack_pkt(OPCODE_ATTACK_ONE, 72, 1, -1, 0, &[(2, 275)]);
    assert!(mgr.on_packet(&pkt_39d, 1000, actor_pos).handled);

    let pkt_39e = build_attack_pkt(OPCODE_ATTACK_TWO, 80, 1, -1, 2, &[(99, 810), (3, 405)]);
    assert_eq!(mgr.on_packet(&pkt_39e, 1000, actor_pos).spawned_damage_count, 2);

    let mut pkt_338 = new_wire_pkt(32, OPCODE_CNF_MOB_KILL, 1, 1050);
    pkt_338[16..18].copy_from_slice(&2_u16.to_le_bytes());
    pkt_338[18..20].copy_from_slice(&1_u16.to_le_bytes());
    assert!(mgr.on_packet(&pkt_338, 1050, actor_pos).handled);

    let mut pkt_3b2 = new_wire_pkt(32, OPCODE_REQ_SUMMON, 1, 1060);
    pkt_3b2[16..22].copy_from_slice(b"Evoker");
    assert_eq!(
        mgr.on_packet(&pkt_3b2, 1060, actor_pos).triggered_skill,
        Some(VisualSkill24::Summon)
    );
    assert_eq!(mgr.last_summoner_name.as_deref(), Some("Evoker"));

    let mut cam = Camera3D::new(800.0 / 600.0);
    cam.set_focus_pos([101.5, 1.5, 100.5]);
    let frame_sprites = mgr.step_frame(1350, 0.016, &cam, [800.0, 600.0], Some(&atlas), actor_pos);
    assert!(!frame_sprites.vertices.is_empty() && !frame_sprites.batches.is_empty());
    assert!(
        frame_sprites
            .ui_primitives
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::SpriteQuad { .. }))
    );

    let frame_fallback = mgr.step_frame(1400, 0.016, &cam, [800.0, 600.0], None, actor_pos);
    assert!(
        frame_fallback
            .ui_primitives
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::TextLabel { .. }))
    );
}
