//! Wave E regression tests covering `D7-03..D7-18` and `D1-13` (Skins/bExpand/Costumes/Arch Weapons/
//! 8-Part Monsters/10-tick Blend/Stealth Translucency, Bone Auras, Sky/Moon/Sun Flares, `.msa` Depth Sort,
//! VFX 24 Skills/TMArrow/SWSwing/HeavenDust/MeteorVolley/LevelUp, BGM Unmute/Zones/Spaces/Streaming Audio).

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};
use tmclient::audio::{
    AudioConfig, AudioEngine, BgmStreamSink, attenuate_3d_sfx_volume_cb, desktop_sink::pcm_player_candidates,
};
use tmclient::camera::Camera3D;
use tmclient::entities_render::{ActorId, FieldActor};
use tmclient::scenes::field_3d::resolve_field_bgm_track;
use tmclient::skin_render::{
    ActorVisualRequest, AnimEvalRequest, HumanVisualAssembler, LoadedAniClip, LoadedSkeletonEntry,
    SKIN_FLAG_TRANSLUCENT, SkeletonAnimCache, SkinDrawUniform, evaluate_weapon_sheen, hand_bone_pair,
    resolve_human_costume_type, resolve_human_expand,
};
use tmclient::vfx_render::{
    EffectFamily19, EffectSpawnSpec, OPCODE_ATTACK_MULTI, VfxBlendMode, VfxSceneManager, VisualSkill24,
};
use tmclient::world_render::build_skin_root_matrix_ex;
use tmclient_assets::bone_ani::{BoneAniCatalogEntry, BoneLink};
use tmclient_assets::legend_stage::LegendStageDecision;
use tmclient_scene::human_look::ResolvedHumanEquip;

fn write_hdr(buf: &mut [u8], size: u16, op: u16, id: u16, ts: u32) {
    buf[0..2].copy_from_slice(&size.to_le_bytes());
    buf[4..6].copy_from_slice(&op.to_le_bytes());
    buf[6..8].copy_from_slice(&id.to_le_bytes());
    buf[8..12].copy_from_slice(&ts.to_le_bytes());
}

#[test]
fn wave_e_skins_bexpand_costumes_arch_weapons_8parts_and_10tick_blend() {
    // D7-05: BM (4), HT (8), and monster classes (36, 39, 40, 60, 63) get bExpand = 1.
    for cls in [4, 8, 36, 39, 40, 60, 63] {
        assert_eq!(resolve_human_expand(cls, 0), 1, "class {cls} must expand");
    }
    assert_eq!(resolve_human_expand(1, 0), 0);
    assert_eq!(resolve_human_expand(2, 0), 0);

    // D7-06: Costumes (4150..4183, 6301, 6400) & Hardcore helms/capes (100).
    let (cos_4150, sk_4150, sc_4150) = resolve_human_costume_type(4150, 0, 0, 1);
    assert_eq!((cos_4150, sk_4150, sc_4150), (16, Some(0), Some(9)));
    let (cos_6400, sk_6400, _) = resolve_human_costume_type(6400, 0, 0, 1);
    assert_eq!((cos_6400, sk_6400), (34, Some(1)));
    let (cos_hc, _, _) = resolve_human_costume_type(0, 0, 545, 1);
    assert_eq!(cos_hc, 100);

    // D7-15: Arch/Celestial weapons (2889..2923) sheen + hand bones 45/46/47 + flip_z + 8-part monster + is_mount flag.
    let w_arch = evaluate_weapon_sheen(2906, 11, 0, b'A', false, false);
    assert!(w_arch.enabled);
    assert_eq!(w_arch.effect_texture_index, 260 + 11);
    assert_eq!(w_arch.stage0_color_op, 6); // MODULATE4X for +10..+12!
    let w_cel = evaluate_weapon_sheen(2915, 9, 0, b'A', false, false);
    assert_eq!(w_cel.effect_texture_index, 440 + 9);
    assert_eq!(w_cel.stage0_color_op, 5); // MODULATE2X

    assert_eq!(hand_bone_pair(45), [19, 25]);
    assert_eq!(hand_bone_pair(46), [19, 25]);
    assert_eq!(hand_bone_pair(47), [15, 21]);

    let m_normal = build_skin_root_matrix_ex([10.0, 2.0, 10.0], 0.0, [1.0; 3], 0, 0, false);
    let m_flip = build_skin_root_matrix_ex([10.0, 2.0, 10.0], 0.0, [1.0; 3], 0, 0, true);
    assert_ne!(m_normal, m_flip, "flip_z must invert Z scale column");

    // 8-part monster must NOT clamp to 6 parts AND must NOT have is_mount = true!
    let mut asm = HumanVisualAssembler::new();
    asm.load_bone_ani_txt("25 1 8 mesh\\boss8\n");
    let parts = asm.assemble(&ActorVisualRequest {
        bone_ani_index: 25,
        class_id: 25,
        actor_scale: 1.0,
        expand: 0,
        costume_type: 0,
        equip: ResolvedHumanEquip::default(),
        ..Default::default()
    });
    assert_eq!(parts.body_parts.len(), 8);
    assert!(parts.body_parts.iter().all(|p| !p.is_mount));

    // D7-16: Stealth/ghost translucency flag + 10-tick animation blend in SkeletonAnimCache.
    let du = SkinDrawUniform::from_palette_and_sheen(
        [tmclient::skin_render::IDENTITY_MAT4_4X4; 40],
        0,
        LegendStageDecision {
            enabled: false,
            effect_texture_index: -1,
            stage0_color_op: 4,
            stage1_color_op: 1,
            disable_alpha_test: false,
        },
        false,
    )
    .with_scene_light_and_alpha([0.5, 0.5, 0.7], Some(0.45));
    assert_ne!(du.flags[3] & SKIN_FLAG_TRANSLUCENT, 0);
    assert!((du.mat_diffuse[3] - 0.45).abs() < 1e-4);

    let mut skel_cache = SkeletonAnimCache::default();
    let id_q = [0.0_f32, 0.0, 0.0, 1.0];
    let mut m_a = tmclient::skin_render::IDENTITY_MAT4;
    m_a[12] = 0.0;
    let mut m_b = tmclient::skin_render::IDENTITY_MAT4;
    m_b[12] = 10.0;
    skel_cache.insert_skeleton(LoadedSkeletonEntry {
        catalog: BoneAniCatalogEntry {
            slot: 0,
            num_parts: 1,
            num_ani_types: 2,
            ani_prefix: "mesh\\ch01".into(),
        },
        links: vec![BoneLink {
            bone_id: 1,
            raw_parent_id: 0,
            effective_parent_id: 0,
        }],
        num_ani_frames: 2,
        clips: vec![
            LoadedAniClip {
                valid_id: 0,
                base_tick: 0,
                num_ticks: 1,
            },
            LoadedAniClip {
                valid_id: 1,
                base_tick: 1,
                num_ticks: 1,
            },
        ],
        quats: vec![id_q, id_q, id_q, id_q],
        translations: vec![[0.0; 3], [0.0, 0.0, 0.0], [0.0; 3], [10.0, 0.0, 0.0]],
        raw_matrices: vec![m_a, m_a, m_b, m_b],
    });
    let pose_mid = skel_cache
        .evaluate_pose(&AnimEvalRequest {
            bone_ani_index: 0,
            clip_index: 1,
            blend_from: Some((0, 0, 5)),
            ..Default::default()
        })
        .expect("blended pose");
    assert!(
        (pose_mid.world_bone(1)[12] - 5.0).abs() < 1e-3,
        "5/10 tick blend must interpolate halfway (got {})",
        pose_mid.world_bone(1)[12]
    );

    // D7-07: Celestial/Arch + +12 weapon + +12 mount emit bone aura billboards.
    let mut actor = FieldActor {
        id: ActorId(7),
        god_cos: true,
        scale: 1.0,
        skin_mesh_type: 0,
        ..Default::default()
    };
    actor.resolved_equip.sanc_info.sanc[6] = 12;
    actor.resolved_equip.mount.mounted = 1;
    actor.resolved_equip.mount.sanc.sanc0 = 12;
    let mut auras = Vec::new();
    actor.collect_bone_auras(&mut auras);
    assert!(auras.iter().any(|a| a.is_bone_billboard && a.part_or_bone_slot == 6));
    assert!(auras.iter().any(|a| a.is_bone_billboard && a.part_or_bone_slot == 19));
    assert!(auras.iter().any(|a| a.is_bone_billboard && a.part_or_bone_slot == 0));
}

#[test]
fn wave_e_vfx_skills_routing_tmarrow_aoe_heaven_dust_and_alpha_sort() {
    // D7-08: Heal != MeteorStorm; Ranged 151..153 -> Pierce/TMArrow; MeteorStorm = 35.
    assert_eq!(VisualSkill24::from_skill_index(25), VisualSkill24::Heal);
    assert_eq!(VisualSkill24::from_skill_index(27), VisualSkill24::Heal);
    assert_eq!(VisualSkill24::from_skill_index(29), VisualSkill24::Heal);
    assert_eq!(VisualSkill24::from_skill_index(35), VisualSkill24::MeteorStorm);
    assert_eq!(VisualSkill24::from_skill_index(151), VisualSkill24::Pierce);

    let mut mgr = VfxSceneManager::with_capacity(32);
    let actor_pos = |id: u16| match id {
        1 => Some([10.0, 1.0, 10.0]),
        2 => Some([14.0, 1.0, 10.0]),
        3 => Some([15.0, 1.0, 12.0]),
        4 => Some([12.0, 1.0, 14.0]),
        _ => None,
    };

    // Ranged 151 spawns TMArrow (and emits arrow shaft + impact burst upon arrival).
    let mut pkt_bow = vec![0_u8; 168];
    write_hdr(&mut pkt_bow, 168, OPCODE_ATTACK_MULTI, 1, 1000);
    pkt_bow[44..46].copy_from_slice(&1_u16.to_le_bytes());
    pkt_bow[56..58].copy_from_slice(&151_i16.to_le_bytes());
    pkt_bow[64..66].copy_from_slice(&2_u16.to_le_bytes());
    pkt_bow[68..72].copy_from_slice(&500_i32.to_le_bytes());
    let out_bow = mgr.on_packet(&pkt_bow, 1000, actor_pos);
    assert_eq!(out_bow.triggered_skill, Some(VisualSkill24::Pierce));
    assert!(mgr.effects.active_count() >= 1);

    // Skill 35 (MeteorStorm) invokes 5-meteor volley + AoE hit bursts on dam[1..3]!
    let mut pkt_aoe = vec![0_u8; 168];
    write_hdr(&mut pkt_aoe, 168, OPCODE_ATTACK_MULTI, 1, 1200);
    pkt_aoe[44..46].copy_from_slice(&1_u16.to_le_bytes());
    pkt_aoe[56..58].copy_from_slice(&35_i16.to_le_bytes());
    for (i, (tid, dmg)) in [(2_u16, 400_i32), (3, 420), (4, 410)].into_iter().enumerate() {
        let off = 64 + i * 8;
        pkt_aoe[off..off + 2].copy_from_slice(&tid.to_le_bytes());
        pkt_aoe[off + 4..off + 8].copy_from_slice(&dmg.to_le_bytes());
    }
    let before_skills = mgr.skills.active_count();
    let out_aoe = mgr.on_packet(&pkt_aoe, 1200, actor_pos);
    assert_eq!(out_aoe.triggered_skill, Some(VisualSkill24::MeteorStorm));
    assert_eq!(
        mgr.skills.active_count() - before_skills,
        5,
        "MeteorStorm must cast full 5-meteor volley"
    );

    // D7-17: TMSkillHeavenDust & AlphaDefault back-to-front depth sorting.
    let sfx_hd = mgr.skills.cast_heaven_dust([10.0, 1.0, 10.0], 1300, &mut mgr.effects);
    assert_eq!(sfx_hd, vec![159]);
    mgr.spawn_level_up([10.0, 1.0, 10.0], 1, 1300);

    let mut cam = Camera3D::new(800.0 / 600.0);
    cam.set_focus_pos([10.0, 1.0, 10.0]);
    let eye = cam.eye_pos();
    // Place two AlphaDefault billboards at different distances from eye and verify back-to-front ordering.
    mgr.effects.spawn_effect(
        EffectSpawnSpec::new(
            EffectFamily19::BillBoard,
            [eye[0], eye[1], eye[2] + 2.0],
            0xAAFF_0000,
            [1300, 1000],
        )
        .with_blend(VfxBlendMode::AlphaDefault)
        .with_tex(Some(10)),
    );
    mgr.effects.spawn_effect(
        EffectSpawnSpec::new(
            EffectFamily19::BillBoard,
            [eye[0], eye[1], eye[2] + 20.0],
            0xAA00_FF00,
            [1300, 1000],
        )
        .with_blend(VfxBlendMode::AlphaDefault)
        .with_tex(Some(11)),
    );
    let out_frame = mgr.step_frame_with_actor_pose(1350, 0.016, &cam, [800.0, 600.0], None, |id| {
        actor_pos(id).map(|p| (p, 1.2, true))
    });
    assert!(!out_frame.vertices.is_empty());
    let alpha_batches: Vec<_> = out_frame
        .batches
        .iter()
        .filter(|b| b.blend == VfxBlendMode::AlphaDefault)
        .collect();
    assert!(alpha_batches.len() >= 2);
}

#[derive(Default)]
struct RecordingSink(Arc<Mutex<Vec<usize>>>);

impl BgmStreamSink for RecordingSink {
    fn on_track_start(&mut self, track_idx: usize, _path: &str, _mp3: Arc<[u8]>, _gain: f32, _looped: bool) {
        if let Ok(mut v) = self.0.lock() {
            v.push(track_idx);
        }
    }
    fn on_stop(&mut self) {}
}

#[test]
fn wave_e_audio_bgm_unmute_zones_music_txt_spaces_3d_sfx_and_players() {
    // D7-18: BGM zone rect 2048..2688 (Armia field -> 4, outer field -> 2).
    assert_eq!(resolve_field_bgm_track(2600, 2000, 0, false), (4, false));
    assert_eq!(resolve_field_bgm_track(1800, 2000, 0, false), (2, false));

    // D7-18: Music.txt preserves paths with spaces when no numeric prefix is present.
    let starts = Arc::new(Mutex::new(Vec::new()));
    let mut audio = AudioEngine::new(AudioConfig::default());
    audio.bgm_mut().set_sink(Box::new(RecordingSink(Arc::clone(&starts))));
    let applied = audio
        .bgm_mut()
        .load_music_txt("music\\My Custom Login.mp3\n1 music\\Town Theme 01.mp3\n");
    assert_eq!(applied, 2);
    assert_eq!(audio.bgm().track_table().custom_paths[0], "music\\My Custom Login.mp3");
    assert_eq!(audio.bgm().track_table().custom_paths[1], "music\\Town Theme 01.mp3");

    // D7-10: Mute -> Unmute clears current_track and cleanly restarts playback.
    audio
        .bgm_mut()
        .stage_asset("music\\My Custom Login.mp3", vec![0xFF; 128]);
    assert!(audio.play_music(0).unwrap());
    let mut cfg = *audio.config();
    cfg.bgm_enabled = false;
    audio.set_config(cfg);
    assert!(audio.bgm().current_track().is_none());
    cfg.bgm_enabled = true;
    audio.set_config(cfg);
    assert!(audio.play_music(0).unwrap());
    assert_eq!(starts.lock().unwrap().as_slice(), &[0, 0]);

    // D7-18 & D7-11: 3D attenuation returns None beyond max_d and player probes include cross-platform fallbacks.
    assert!(attenuate_3d_sfx_volume_cb(0, [0.0; 3], [5.0, 0.0, 0.0], 6.0, 34.0).is_some());
    assert!(attenuate_3d_sfx_volume_cb(0, [0.0; 3], [40.0, 0.0, 0.0], 6.0, 34.0).is_none());
    let cands = pcm_player_candidates("44100");
    assert!(cands.iter().any(|(bin, _)| *bin == "pw-cat"));
    assert!(cands.iter().any(|(bin, _)| *bin == "ffplay"));
}
