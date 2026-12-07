//! Pure mount, mantle (`SetMantua`), mount costume (`SetMountCostume`), and character scale
//! (`SetCharHeight` + `SetRace`) resolvers for `TMHuman`.
//!
//! Eliminates out-of-bounds reads past `g_nMountHPTable[28]` on newer costume/event mounts
//! (`2960..=2999`, `3989..=3998`) in both `TMHuman::SetPacketMOBItem` and `TMFieldScene::GameAuto`.
//!
//! # Examples
//!
//! ```
//! use tmclient_scene::human_mount::{
//!     MountLook, MountSanc, apply_mount_costume, mantua_faction_from_texture, resolve_gameauto_mount_max_hp,
//! };
//!
//! assert_eq!(mantua_faction_from_texture(2), 1);
//! assert_eq!(mantua_faction_from_texture(12), 2);
//! assert_eq!(mantua_faction_from_texture(19), 3);
//! assert_eq!(mantua_faction_from_texture(99), 4);
//! assert_eq!(resolve_gameauto_mount_max_hp(2975, false), 0);
//!
//! let (mut look, mut sanc, mut old_sanc, mut skin_type, mut scale) =
//!     (MountLook::default(), MountSanc::default(), MountSanc::default(), 0, 1.0f32);
//! apply_mount_costume(18, &mut look, &mut sanc, &mut old_sanc, &mut skin_type, &mut scale);
//! assert_eq!((skin_type, look.mesh0, look.skin0, sanc.sanc0), (31, 14, 1, 13));
//! ```

use tmclient_common::world::{define_skin_mesh_type, get_mount_scale};

use crate::item_look_soa::{LookTableView, mount_max_hp_at};

/// 3D mesh and texture triplet for a mounted entity (`LOOK_INFO` subset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MountLook {
    pub mesh0: i16,
    pub skin0: i16,
    pub mesh1: i16,
    pub skin1: i16,
    pub mesh2: i16,
    pub skin2: i16,
}

/// Refinement glow values for a mount (`SANC_INFO` mount subset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct MountSanc {
    pub sanc0: u8,
    pub sanc1: u8,
    pub sanc2: u8,
}

impl MountSanc {
    #[inline]
    pub const fn splat(v: u8) -> Self {
        Self {
            sanc0: v,
            sanc1: v,
            sanc2: v,
        }
    }
}

/// Complete resolved mount visual and HUD HP-bar state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MountState {
    pub mounted: i8,
    pub last_mount: i8,
    pub play_sound_276: bool,
    pub skin_mesh_type: i32,
    pub mount_index: i16,
    pub scale: f32,
    pub look: MountLook,
    pub sanc: MountSanc,
    pub old_sanc: MountSanc,
    pub mount_hp: i32,
    pub mount_max_hp: i32,
}

/// Maps a mantle texture index to kingdom faction code `1..=4` (`TMHuman::SetMantua`).
#[inline]
#[must_use]
pub const fn mantua_faction_from_texture(n_texture: i32) -> i8 {
    match n_texture {
        0 | 2 | 8 | 9 | 11 | 24 | 27 | 31 | 34 => 1,
        1 | 3 | 12..=14 | 25 | 28 | 30 | 32 | 35 => 2,
        6 | 7 | 15..=17 | 19 | 26 | 29 | 33 | 36 => 3,
        _ => 4,
    }
}

/// Maps a mount item ID (`Equip[14]`) to its base monster-look item index `sIndex`
/// (`TMHuman_Packets.cpp:2196-2222` & `2618-2642`).
#[inline]
#[must_use]
pub const fn resolve_mount_base_item_index(equip_idx: i32) -> i32 {
    match equip_idx {
        2389 => 346,
        2378 => 333,
        2387..=2388 => 336,
        3980..=3982 => equip_idx - 3638,
        3983..=3985 => equip_idx - 3641,
        3986..=3988 => equip_idx - 3644,
        3989 => 345,
        3990 => 334,
        3991 => 335,
        3992 => 318,
        3993 | 3994 => 200,
        2960..=2961 => equip_idx - 2616,
        _ => equip_idx - 2045,
    }
}

/// Resolves the `g_nMountHPTable` index for `(s_index, equip_idx)` (`TMHuman_Packets.cpp:2349-2381`).
#[inline]
#[must_use]
pub const fn resolve_mount_max_hp_index(s_index: i32, equip_idx: i32) -> isize {
    let base = if s_index - 315 < 0 { 0 } else { s_index - 315 };
    let idx = match equip_idx {
        2378 => 18,
        2379 => 19,
        2380 => 21,
        2381 | 2387 => 20,
        2388 => 21,
        2389 => 22,
        _ => base,
    };
    idx as isize
}

/// Computes `nMountMaxHp` in `TMFieldScene::GameAuto` (`TMFieldScene.cpp:792-838`), safely
/// returning `0` instead of reading out-of-bounds when `nMountMaxHPIndex >= 28`.
#[inline]
#[must_use]
pub const fn resolve_gameauto_mount_max_hp(equip14_idx: i16, legacy_compat: bool) -> i32 {
    let eq = equip14_idx as i32;
    let s_index = match eq {
        2387..=2388 => 336,
        3980..=3982 => eq - 3638,
        3983..=3985 => eq - 3641,
        3986..=3988 => eq - 3644,
        _ => eq - 2045,
    };
    mount_max_hp_at(resolve_mount_max_hp_index(s_index, eq), legacy_compat)
}

/// Pure port of `TMHuman::SetMountCostume` (`TMHuman_Animation.cpp:2832-2927`).
pub fn apply_mount_costume(
    index: u32,
    look: &mut MountLook,
    sanc: &mut MountSanc,
    old_sanc: &mut MountSanc,
    skin_mesh_type: &mut i32,
    scale: &mut f32,
) {
    if index < 11 {
        return;
    }
    *look = MountLook::default();
    *sanc = MountSanc::default();
    *old_sanc = MountSanc::default();

    match index {
        11 => {
            *skin_mesh_type = 29;
            look.mesh0 = 5;
            look.mesh1 = 5;
            *scale = 1.25;
        }
        12 | 13 => {
            *skin_mesh_type = 31;
            look.mesh0 = 8;
            look.mesh1 = 8;
            if index == 12 {
                look.skin0 = 1;
                look.skin1 = 1;
            } else {
                *sanc = MountSanc::splat(12);
                *old_sanc = *sanc;
            }
            *scale = 1.0;
        }
        14 => {
            *skin_mesh_type = 48;
            *scale = 0.80;
        }
        15 | 16 => {
            look.skin0 = 1;
            *skin_mesh_type = 49;
            *scale = 0.69;
        }
        17 | 18 => {
            *skin_mesh_type = 31;
            look.mesh0 = 14;
            look.mesh1 = 14;
            if index == 18 {
                look.skin0 = 1;
                look.skin1 = 1;
            }
            *scale = 0.89;
            *sanc = MountSanc::splat(13);
            *old_sanc = *sanc;
        }
        19 => {
            *skin_mesh_type = 50;
            *sanc = MountSanc::splat(13);
            *old_sanc = *sanc;
        }
        20 => {
            look.skin0 = 1;
            look.skin1 = 1;
            look.mesh0 = 1;
            look.mesh1 = 1;
            *skin_mesh_type = 49;
            *scale = 0.69;
        }
        21 => {
            *skin_mesh_type = 51;
            *scale = 1.0;
        }
        _ => {}
    }
}

/// Core shared mount mesh/skin/sanc kernel used by both `SetPacketMOBItem` (`is_mob_packet = true`)
/// and `SetPacketEquipItem` (`is_mob_packet = false`).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn resolve_mount_visuals(
    table: LookTableView<'_>,
    eff_equip_idx: i32,
    svadilfari: bool,
    mount_sanc: i32,
    mount_hp: i32,
    prev_mounted: i8,
    is_mob_packet: bool,
    legacy_compat: bool,
) -> MountState {
    let s_index = resolve_mount_base_item_index(eff_equip_idx);
    let skin_mesh_type = define_skin_mesh_type(table.item_class(s_index));
    let (base_mesh, base_skin, _) = table.mesh_skin_grade(s_index);

    let mut look = MountLook {
        mesh0: base_mesh,
        skin0: base_skin,
        mesh1: base_mesh,
        skin1: base_skin,
        mesh2: 0,
        skin2: 0,
    };
    let ms = mount_sanc as u8;
    let mut sanc = MountSanc::default();

    if eff_equip_idx == 3993 {
        sanc.sanc0 = 12;
        sanc.sanc1 = 12;
    } else if eff_equip_idx == 3994 {
        sanc.sanc0 = 12;
        sanc.sanc1 = 12;
        look.skin0 = 8;
        look.skin1 = 8;
    } else if (321..=325).contains(&s_index) {
        look.mesh2 = (s_index - 320) as i16;
        sanc.sanc2 = ms;
    } else if (326..=330).contains(&s_index) {
        look.mesh2 = (s_index - 325) as i16;
        sanc.sanc2 = ms;
    } else if s_index == 334 || s_index == 335 {
        look.mesh2 = look.mesh0;
        sanc = MountSanc::splat(ms);
    } else if (336..=338).contains(&s_index) {
        if svadilfari {
            look.mesh0 = 10;
            look.mesh1 = 10;
            look.mesh2 = 11;
            sanc.sanc2 = ms;
        } else {
            look.mesh2 = look.mesh0;
            sanc = MountSanc::splat(ms);
        }
    } else if (339..=341).contains(&s_index) {
        look.mesh2 = (s_index + i32::from(look.mesh0) - 339) as i16;
        sanc = MountSanc::splat(ms);
    } else if (342..=345).contains(&s_index) {
        look.mesh2 = match s_index {
            344 => 10,
            343 | 345 => 11,
            _ => look.mesh0,
        };
        if s_index == 345 {
            sanc.sanc2 = 7;
        }
    } else {
        sanc.sanc0 = ms;
        sanc.sanc1 = ms;
    }

    if (2387..=2388).contains(&eff_equip_idx) && !svadilfari {
        look.mesh2 = (eff_equip_idx - 2379) as i16;
    }

    let mut scale = get_mount_scale(skin_mesh_type, i32::from(look.mesh0));
    if s_index == 333 {
        scale = if is_mob_packet { 1.1 } else { 1.0 };
    }

    let mut last_mount = prev_mounted;
    let mut play_sound_276 = false;
    if is_mob_packet && last_mount == 0 && skin_mesh_type == 31 {
        play_sound_276 = true;
        last_mount = 1;
    }

    let mount_max_hp = if is_mob_packet {
        mount_max_hp_at(resolve_mount_max_hp_index(s_index, eff_equip_idx), legacy_compat)
    } else {
        0
    };

    MountState {
        mounted: 1,
        last_mount,
        play_sound_276,
        skin_mesh_type,
        mount_index: (s_index - 315) as i16,
        scale,
        look,
        sanc,
        old_sanc: sanc,
        mount_hp,
        mount_max_hp,
    }
}

/// Pure port of `TMHuman::SetCharHeight` + `TMHuman::SetRace` (`TMHuman.cpp:2070`, `TMHuman_Animation.cpp:60`).
#[allow(clippy::too_many_arguments)]
#[inline]
#[must_use]
pub fn compute_char_height_and_race(
    table: LookTableView<'_>,
    entity_id: u32,
    is_selchar: bool,
    level: i16,
    con: i16,
    face_index: i16,
    special3: i16,
    apply_create_mob_face40_shrink: bool,
) -> (f32, i32, i32) {
    let mut f_con = f32::from(con);
    let ratio = if entity_id < 1000 || is_selchar {
        if f_con > 500.0 && level < 500 {
            f_con = 500.0;
        }
        4000.0f32
    } else {
        2000.0f32
    };
    let mut scale = ((f_con / ratio) + 1.0) * 0.9;
    if apply_create_mob_face40_shrink && (0..40).contains(&face_index) {
        scale *= 0.9;
    }
    let class_id = table.item_class(i32::from(face_index));
    let skin_mesh_type = define_skin_mesh_type(class_id);
    if face_index == 25 {
        scale *= (f32::from(special3) * 0.003) + 1.0;
    }
    (scale, class_id, skin_mesh_type)
}
