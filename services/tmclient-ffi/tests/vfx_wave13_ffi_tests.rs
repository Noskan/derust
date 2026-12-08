//! Integration tests verifying C ABI struct layouts, null-pointer guards, latent C++ bug
//! regression fixes, and roundtrip execution across `vfx_effects13_ffi` and `vfx_skills13_ffi`.

use core::mem::size_of;
use core::ptr::{null, null_mut};

use tmclient_ffi::vfx_effects13_ffi::*;
use tmclient_ffi::vfx_skills13_ffi::*;
use tmclient_vfx::d3d_math::mat4_identity;
use tmclient_vfx::effect_mesh_soa::*;
use tmclient_vfx::particle_emitters_soa::*;
use tmclient_vfx::skills_aoe_buffs::*;
use tmclient_vfx::skills_melee_magic::*;

#[test]
fn wave13_c_abi_struct_sizes_match_cpp_header_static_asserts() {
    let sizes = [
        (size_of::<EffectFrustumInput>(), 44),
        (size_of::<EffectMeshRenderInput>(), 48),
        (size_of::<EffectMeshRenderParams>(), 28),
        (size_of::<MeshRotateStepInput>(), 84),
        (size_of::<MeshRotateStepOutput>(), 44),
        (size_of::<SkinMeshStepInput>(), 156),
        (size_of::<SkinMeshStepOutput>(), 64),
        (size_of::<ChargeStepInput>(), 72),
        (size_of::<ChargeStepOutput>(), 40),
        (size_of::<StartStepInput>(), 48),
        (size_of::<StartStepOutput>(), 40),
        (size_of::<LevelUpConfig>(), 24),
        (size_of::<DustStepInput>(), 20),
        (size_of::<DustStepOutput>(), 32),
        (size_of::<SparkChainOutput>(), 164),
        (size_of::<FireEffectConfig>(), 20),
        (size_of::<FireEffectStepInput>(), 16),
        (size_of::<FireEffectStepOutput>(), 16),
        (size_of::<Billboard2StepInput>(), 104),
        (size_of::<Billboard2StepOutput>(), 44),
        (size_of::<Billboard3StepInput>(), 68),
        (size_of::<Billboard3StepOutput>(), 32),
        (size_of::<Billboard4StepInput>(), 84),
        (size_of::<Billboard4StepOutput>(), 36),
        (size_of::<MagicShieldStepInput>(), 60),
        (size_of::<MagicShieldStepOutput>(), 40),
        (size_of::<DoubleSwingConfig>(), 32),
        (size_of::<DoubleSwingStepInput>(), 60),
        (size_of::<DoubleSwingStepOutput>(), 40),
        (size_of::<FreezeBladeStepInput>(), 24),
        (size_of::<FreezeBladeStepOutput>(), 28),
        (size_of::<IceSpearStepInput>(), 52),
        (size_of::<IceSpearStepOutput>(), 36),
        (size_of::<SlowSlashStepInput>(), 72),
        (size_of::<SlowSlashStepOutput>(), 28),
        (size_of::<Explosion2FireSpec>(), 16),
        (size_of::<Explosion2RingInput>(), 32),
        (size_of::<Explosion2StepOutput>(), 72),
        (size_of::<SkillFireStepInput>(), 24),
        (size_of::<SkillFireStepOutput>(), 40),
        (size_of::<SpChangeStepInput>(), 24),
        (size_of::<SpChangeStepOutput>(), 20),
        (size_of::<TownPortalStepInput>(), 32),
        (size_of::<TownPortalStepOutput>(), 24),
        (size_of::<HolyTouchConfig>(), 16),
        (size_of::<HasteConfig>(), 12),
    ];
    for (actual, expected) in sizes {
        assert_eq!(actual, expected);
    }
}

macro_rules! check_step {
    ($fn_name:ident, $inp:ty, $out:ty) => {{
        let mut out = <$out>::default();
        assert_eq!(unsafe { $fn_name(&<$inp>::default(), &mut out) }, 1);
    }};
}

#[test]
fn effects13_ffi_null_guards_and_charge_alpha_regression() {
    assert_eq!(unsafe { tmclient_vfx13_eval_frustum_visible(null()) }, 0);
    let fr = EffectFrustumInput {
        scene_is_field: 1,
        show: 1,
        cam_method: 1,
        ..Default::default()
    };
    assert_eq!(unsafe { tmclient_vfx13_eval_frustum_visible(&fr) }, 1);
    assert_eq!(tmclient_vfx13_is_lifetime_expired(2100, 1000, 1000), 1);
    assert_eq!(tmclient_vfx13_resolve_skin_mantua(20, 7), 4);
    assert_eq!(tmclient_vfx13_clamp_spark_count(15), 5);
    assert_eq!(tmclient_vfx13_safe_spark_lifetime(50), 0);
    assert_ne!(tmclient_vfx13_resolve_particle_palette(3), 0);
    assert_eq!(tmclient_vfx13_resolve_fps_particle_count(18.0, 12, 8, 5, 2), 5);
    assert!(tmclient_vfx13_resolve_poison_scale(0, 2) > 0.0);

    let (s3, t3) = ([0.0_f32, 0.0, 0.0], [3.0_f32, 4.0, 0.0]);
    assert_eq!(
        unsafe { tmclient_vfx13_calc_distance_lifetime(null(), null(), 200, 5000) },
        1
    );
    assert_eq!(
        unsafe { tmclient_vfx13_calc_distance_lifetime(s3.as_ptr(), t3.as_ptr(), 200, 5000) },
        1000
    );

    let mut prog = 0.0_f32;
    assert_eq!(
        unsafe { tmclient_vfx13_step_effect_mesh(1500, 1000, 1000, 2000, null_mut()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx13_step_effect_mesh(1500, 1000, 1000, 2000, &mut prog) },
        0
    );
    assert!((prog - 0.5).abs() < 1e-6);

    let mut m_out = EffectMeshRenderParams::default();
    assert_eq!(unsafe { tmclient_vfx13_eval_effect_mesh_render(null(), &mut m_out) }, 0);
    check_step!(
        tmclient_vfx13_eval_effect_mesh_render,
        EffectMeshRenderInput,
        EffectMeshRenderParams
    );
    check_step!(
        tmclient_vfx13_step_mesh_rotate,
        MeshRotateStepInput,
        MeshRotateStepOutput
    );
    check_step!(tmclient_vfx13_step_skin_mesh, SkinMeshStepInput, SkinMeshStepOutput);

    // Mandatory Bug #3 FFI regression: TMEffectCharge preserves scaled alpha byte in diffuse!
    assert_eq!(unsafe { tmclient_vfx13_step_charge(null(), null_mut()) }, 0);
    let chg_in = ChargeStepInput {
        server_time: 1500,
        start_time: 1000,
        life_time: 1000,
        rgba: [220, 110, 55, 25],
        ..Default::default()
    };
    let mut chg_out = ChargeStepOutput::default();
    assert_eq!(unsafe { tmclient_vfx13_step_charge(&chg_in, &mut chg_out) }, 1);
    assert_eq!((chg_out.diffuse >> 24) & 0xFF, 220);

    check_step!(tmclient_vfx13_step_start, StartStepInput, StartStepOutput);
    let mut lv_cfg = LevelUpConfig::default();
    assert_eq!(unsafe { tmclient_vfx13_resolve_levelup(-1, null_mut()) }, 0);
    assert_eq!(unsafe { tmclient_vfx13_resolve_levelup(-1, &mut lv_cfg) }, 1);
    assert_eq!(lv_cfg.spawn_burst, 1);

    check_step!(tmclient_vfx13_step_dust_stones, DustStepInput, DustStepOutput);
    let mut cone = [0.0_f32; 3];
    assert_eq!(
        unsafe { tmclient_vfx13_eval_particle_cone_dir(null(), 0.5, 0.5, cone.as_mut_ptr()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx13_eval_particle_cone_dir([0.0_f32, 0.0, 1.0].as_ptr(), 0.5, 0.5, cone.as_mut_ptr()) },
        1
    );

    let jit = [4_i32; 15];
    let mut sp_out = SparkChainOutput::default();
    assert_eq!(
        unsafe { tmclient_vfx13_step_spark_chain(null(), t3.as_ptr(), 5, 1.0, jit.as_ptr(), &mut sp_out) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx13_step_spark_chain(s3.as_ptr(), t3.as_ptr(), 8, 1.0, jit.as_ptr(), &mut sp_out) },
        1
    );
    assert_eq!(sp_out.count, 5);
    assert_eq!(
        unsafe {
            tmclient_vfx13_step_spark2_bone_chain(
                s3.as_ptr(),
                t3.as_ptr(),
                mat4_identity().as_ptr(),
                1.0,
                jit.as_ptr(),
                &mut sp_out,
            )
        },
        1
    );

    assert_eq!(
        unsafe { tmclient_vfx13_init_fire_effect(s3.as_ptr(), t3.as_ptr(), &mut FireEffectConfig::default()) },
        1
    );
    check_step!(
        tmclient_vfx13_step_fire_effect,
        FireEffectStepInput,
        FireEffectStepOutput
    );

    let (mut fw_p, mut fw_m) = ([0.0_f32; 3], 0.0_f32);
    assert_eq!(
        unsafe {
            tmclient_vfx13_step_firework_particle(s3.as_ptr(), t3.as_ptr(), 0.5, 2.0, fw_p.as_mut_ptr(), &mut fw_m)
        },
        1
    );
    assert_eq!(
        unsafe { tmclient_vfx13_step_gold_arc(s3.as_ptr(), t3.as_ptr(), 2.0, 0.5, fw_p.as_mut_ptr()) },
        1
    );

    let mut xz = [0.0_f32; 2];
    assert_eq!(unsafe { tmclient_vfx13_get_quad_pillar_offset(0, xz.as_mut_ptr()) }, 1);
    assert_eq!(xz, [-1.0, 0.0]);
    check_step!(
        tmclient_vfx13_step_billboard2,
        Billboard2StepInput,
        Billboard2StepOutput
    );
    check_step!(
        tmclient_vfx13_step_billboard3,
        Billboard3StepInput,
        Billboard3StepOutput
    );
    check_step!(
        tmclient_vfx13_step_billboard4,
        Billboard4StepInput,
        Billboard4StepOutput
    );
}

#[test]
fn skills13_ffi_null_guards_and_mandatory_bug_regressions() {
    let mut sh_pos = [0.0_f32; 3];
    assert_eq!(
        unsafe { tmclient_vfx13_resolve_magic_shield_spawn_pos(1, 55.0, 144.0, 2.5, null_mut()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx13_resolve_magic_shield_spawn_pos(1, 55.0, 144.0, 2.5, sh_pos.as_mut_ptr()) },
        1
    );
    assert_eq!(sh_pos, [55.0, 2.5, 144.0]);
    assert_eq!(
        unsafe {
            tmclient_vfx13_step_magic_shield(&MagicShieldStepInput::default(), &mut MagicShieldStepOutput::default())
        },
        1
    );

    let (s3, t3) = ([0.0_f32; 3], [6.0_f32, 0.0, 8.0]);
    let mut ds_cfg = DoubleSwingConfig::default();
    assert_eq!(
        unsafe { tmclient_vfx13_init_double_swing(s3.as_ptr(), t3.as_ptr(), 9, &mut ds_cfg) },
        1
    );
    assert_eq!(ds_cfg.has_lightmap, 0);
    assert_eq!(
        unsafe { tmclient_vfx13_init_double_swing(s3.as_ptr(), t3.as_ptr(), 2, &mut ds_cfg) },
        1
    );
    assert_eq!(ds_cfg.has_lightmap, 1);
    assert_eq!(
        unsafe {
            tmclient_vfx13_step_double_swing(&DoubleSwingStepInput::default(), &mut DoubleSwingStepOutput::default())
        },
        1
    );

    let mut ex_spec = Explosion2FireSpec::default();
    assert_eq!(
        unsafe { tmclient_vfx13_resolve_explosion2_fire_spec(7, 0x1122, &mut ex_spec) },
        1
    );
    assert_eq!(ex_spec.valid, 0);
    assert_eq!(
        unsafe { tmclient_vfx13_resolve_explosion2_fire_spec(1, 0x1122, &mut ex_spec) },
        1
    );
    assert_eq!(ex_spec.valid, 1);
    assert_eq!(
        unsafe {
            tmclient_vfx13_step_explosion2_ring(&Explosion2RingInput::default(), &mut Explosion2StepOutput::default())
        },
        1
    );

    assert_eq!(tmclient_vfx13_step_judgement_expired(2000, 1000, 300), 1);
    assert_eq!(tmclient_vfx13_step_skill_snow(1000), 0);
    assert_eq!(tmclient_vfx13_resolve_town_portal_color(2), 0x0000_55FF);
    check_step!(
        tmclient_vfx13_step_freeze_blade,
        FreezeBladeStepInput,
        FreezeBladeStepOutput
    );
    check_step!(tmclient_vfx13_step_ice_spear, IceSpearStepInput, IceSpearStepOutput);
    check_step!(tmclient_vfx13_step_slow_slash, SlowSlashStepInput, SlowSlashStepOutput);
    check_step!(tmclient_vfx13_step_skill_fire, SkillFireStepInput, SkillFireStepOutput);
    check_step!(tmclient_vfx13_step_sp_change, SpChangeStepInput, SpChangeStepOutput);
    check_step!(
        tmclient_vfx13_step_town_portal,
        TownPortalStepInput,
        TownPortalStepOutput
    );

    let mut tb_cols = [0_u32; 3];
    assert_eq!(
        unsafe { tmclient_vfx13_resolve_thunder_bolt_colors(99, tb_cols.as_mut_ptr()) },
        1
    );
    assert_eq!(tb_cols[0], 0xFF00_FF77);

    let (mut bpos, mut bemit) = ([0.0_f32; 3], 0_u8);
    assert_eq!(
        unsafe {
            tmclient_vfx13_step_skill_bash(1300, 1000, 700, 1000, s3.as_ptr(), 1, 2, bpos.as_mut_ptr(), &mut bemit)
        },
        0
    );
    assert_eq!(bemit, 1);
    assert_eq!(
        unsafe { tmclient_vfx13_step_luster_furnish(1500, 1000, 1000, s3.as_ptr(), t3.as_ptr(), bpos.as_mut_ptr()) },
        0
    );

    let (mut flife, mut fsh) = (0_u32, 0_i32);
    assert_eq!(
        unsafe { tmclient_vfx13_resolve_skill_fire_init(2, &mut flife, &mut fsh) },
        1
    );
    assert_eq!(flife, 800);

    let mut ht = HolyTouchConfig::default();
    assert_eq!(unsafe { tmclient_vfx13_resolve_holy_touch(1, &mut ht) }, 1);
    assert_eq!(ht.sound_index, 158);
    let mut hs = HasteConfig::default();
    assert_eq!(unsafe { tmclient_vfx13_resolve_haste(99, &mut hs) }, 1);
    assert_eq!(hs.particle_color, 0xFFFF_AA00);

    let (mut rs, mut fs) = (0.0_f32, 0.0_f32);
    assert_eq!(unsafe { tmclient_vfx13_resolve_speed_up(1, &mut rs, &mut fs) }, 154);
    let (mut cp, mut cb) = (0_i32, 0_i32);
    assert_eq!(unsafe { tmclient_vfx13_resolve_cure_counts(15.0, &mut cp, &mut cb) }, 1);
    assert_eq!((cp, cb), (8, 4));
}
