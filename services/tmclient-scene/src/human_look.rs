//! Pure `STRUCT_MOB` appearance, refinement (`SancInfo`), familiar, and `m_cDamageRate`
//! resolver replacing `TMHuman::SetPacketMOBItem` (`TMHuman_Packets.cpp:2092-2525`).
//!
//! Wire `sEquip[16]` / `Equip2[16]` decoders (`SetPacketEquipItem`, `SetColorItem`) live in
//! [`crate::human_look_wire`].
//!
//! # Examples
//!
//! ```
//! use tmclient_scene::human_look::resolve_damage_rate;
//!
//! // +0 familiar 786 defaults to divisor 2 instead of 0 (preventing SIGFPE in ApplyDamageHp):
//! assert_eq!(resolve_damage_rate(786, 0, 0, 0, false), 2);
//! assert_eq!(resolve_damage_rate(786, 4, 786, 2, false), 36);
//! ```

use tmclient_common::item_sanc::{get_item_color_effect, get_item_sanc, get_item_ten_color};
use tmclient_common::types::{Item, MAX_EQUIP};

use crate::human_mount::{MountState, apply_mount_costume, mantua_faction_from_texture, resolve_mount_visuals};
use crate::item_look_soa::LookTableView;

/// Equipment-slot (`0..8`) to `SANC_INFO` array index (`0..8`) permutation.
pub const EQUIP_TO_SANC_SLOT: [usize; 8] = [0, 1, 2, 3, 4, 5, 7, 6];

/// 32-byte `HUMAN_LOOKINFO` layout matching `client/src/common/Structures.h:309`.
///
/// Note that `right_mesh` / `right_skin` precede `left_mesh` / `left_skin` in C++ memory layout!
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct HumanLookInfo {
    pub face_mesh: i16,
    pub face_skin: i16,
    pub helm_mesh: i16,
    pub helm_skin: i16,
    pub coat_mesh: i16,
    pub coat_skin: i16,
    pub pants_mesh: i16,
    pub pants_skin: i16,
    pub gloves_mesh: i16,
    pub gloves_skin: i16,
    pub boots_mesh: i16,
    pub boots_skin: i16,
    pub right_mesh: i16,
    pub right_skin: i16,
    pub left_mesh: i16,
    pub left_skin: i16,
}

/// 16-byte `SANC_INFO` layout matching `client/src/common/Structures.h:289`.
///
/// Slot `6` stores `Equip[7]` (right hand) and slot `7` stores `Equip[6]` (left hand).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct HumanSancInfo {
    pub sanc: [u8; 8],
    pub legend: [u8; 8],
}

/// Complete resolved equipment, refinement, mantle, familiar, and mount visual state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResolvedHumanEquip {
    pub head_index: i16,
    pub helm_index: i16,
    pub citizen: i16,
    pub legend: i8,
    pub look: HumanLookInfo,
    pub sanc_info: HumanSancInfo,
    pub color_info: HumanSancInfo,
    pub mantua_index: i16,
    pub mantua_skin: u16,
    pub mantua: i8,
    pub mantua_legend: i8,
    pub mantua_sanc: i8,
    pub familiar: i16,
    pub costume: i16,
    pub fam_count: i16,
    pub damage_rate: i8,
    pub mount: MountState,
    pub mount_dead: i32,
}

/// Computes `m_cDamageRate` (`TMHuman_Packets.cpp:2164-2175` & `2590-2600`).
///
/// When `legacy_compat` is `false`, a `+0` or `+1` item `786` in `Equip[13]` yields `2`
/// (the intended `else` branch) and never returns `0`.
#[inline]
#[must_use]
pub const fn resolve_damage_rate(
    equip13_idx: i16,
    equip13_sanc: u8,
    equip11_idx: i16,
    equip11_sanc: u8,
    legacy_compat: bool,
) -> i8 {
    let mut rate: u8 = 1;
    if equip13_idx == 786 {
        rate = if equip13_sanc >= 2 || legacy_compat {
            equip13_sanc
        } else {
            2
        };
    }
    if equip11_idx == 786 {
        rate = rate.wrapping_add(16u8.wrapping_mul(equip11_sanc));
    }
    if !legacy_compat && rate == 0 { 1 } else { rate as i8 }
}

/// Mirrors left-hand dual-wield weapon (`EF_WTYPE == 41`) onto right-hand visual fields
/// (`TMFieldScene_Packets.cpp:614-620`, `TMHuman_Packets.cpp:956-962, 1065-1072`).
#[inline]
pub fn mirror_dual_wield_if_wtype_41(
    table: LookTableView<'_>,
    equip6_idx: i16,
    look: &mut HumanLookInfo,
    sanc: &mut HumanSancInfo,
) {
    if table.weapon_type(i32::from(equip6_idx)) == 41 {
        look.right_mesh = look.left_mesh;
        look.right_skin = look.left_skin;
        sanc.sanc[6] = sanc.sanc[7];
        sanc.legend[6] = sanc.legend[7];
    }
}

/// Pure port of `TMHuman::SetPacketMOBItem` (`TMHuman_Packets.cpp:2092-2525`).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn resolve_packet_mob_item(
    table: LookTableView<'_>,
    equip: &[Item; MAX_EQUIP],
    total_kill: u16,
    prev_mounted: i8,
    prev_mantua_index: i16,
    prev_mantua_skin: u16,
    prev_mantua_legend: i8,
    prev_mantua_sanc: i8,
    is_my_human: bool,
    legacy_compat: bool,
) -> ResolvedHumanEquip {
    let head_index = equip[0].index;
    let helm_index = equip[1].index;
    let citizen = i16::from(equip[0].effects[2].value);
    let (face_mesh, face_skin, face_grade) = table.mesh_skin_grade(i32::from(head_index));
    let (helm_mesh, helm_skin) = if matches!(helm_index, 3500..=3502 | 3507) {
        (0, 0)
    } else {
        let (m, s, _) = table.mesh_skin_grade(i32::from(helm_index));
        (m, s)
    };
    let (coat_mesh, coat_skin, _) = table.mesh_skin_grade(i32::from(equip[2].index));
    let (pants_mesh, pants_skin, _) = table.mesh_skin_grade(i32::from(equip[3].index));
    let (gloves_mesh, gloves_skin, _) = table.mesh_skin_grade(i32::from(equip[4].index));
    let (boots_mesh, boots_skin, _) = table.mesh_skin_grade(i32::from(equip[5].index));
    let (left_mesh, left_skin, _) = table.mesh_skin_grade(i32::from(equip[6].index));
    let (right_mesh, right_skin, _) = table.mesh_skin_grade(i32::from(equip[7].index));

    let look = HumanLookInfo {
        face_mesh,
        face_skin,
        helm_mesh,
        helm_skin,
        coat_mesh,
        coat_skin,
        pants_mesh,
        pants_skin,
        gloves_mesh,
        gloves_skin,
        boots_mesh,
        boots_skin,
        right_mesh,
        right_skin,
        left_mesh,
        left_skin,
    };

    let (mantua_index, mantua_skin, mantua, mantua_legend, mantua_sanc) = if equip[15].index > 0 {
        let (_, tex, gr) = table.mesh_skin_grade(i32::from(equip[15].index));
        let skin = tex as u16;
        let fac = mantua_faction_from_texture(i32::from(skin));
        let ms = (total_kill / 1000).min(9) as i8;
        (equip[15].index, skin, fac, gr as i8, ms)
    } else {
        (
            prev_mantua_index,
            prev_mantua_skin,
            0,
            prev_mantua_legend,
            prev_mantua_sanc,
        )
    };

    let mut sanc_info = HumanSancInfo::default();
    let mut color_info = HumanSancInfo::default();
    for (eq_slot, &sanc_slot) in EQUIP_TO_SANC_SLOT.iter().enumerate() {
        let s = get_item_sanc(&equip[eq_slot]) as u8;
        let c = get_item_color_effect(&equip[eq_slot]) as u8;
        let (_, _, gr) = table.mesh_skin_grade(i32::from(equip[eq_slot].index));
        let mut leg = gr as u8;
        if leg <= 4 && s > 9 {
            leg = (get_item_ten_color(&equip[eq_slot]) + 4) as u8;
        }
        sanc_info.sanc[sanc_slot] = s;
        sanc_info.legend[sanc_slot] = leg;
        color_info.sanc[sanc_slot] = c;
    }

    let familiar = equip[13].index;
    let costume = equip[12].index;
    let fam_count = if familiar == 769 {
        (get_item_sanc(&equip[13]) + 1) as i16
    } else {
        0
    };
    let eq13_sanc = if familiar == 786 {
        get_item_sanc(&equip[13]) as u8
    } else {
        0
    };
    let eq11_sanc = if equip[11].index == 786 {
        get_item_sanc(&equip[11]) as u8
    } else {
        0
    };
    let damage_rate = resolve_damage_rate(familiar, eq13_sanc, equip[11].index, eq11_sanc, legacy_compat);

    let temp_index = i32::from(equip[14].index);
    let mut eff_mount_item = equip[14];
    let mut svadilfari = false;
    if temp_index == 2383 || temp_index == 2382 {
        eff_mount_item.index = 2387;
    } else if temp_index == 2387 {
        svadilfari = true;
    }
    let eff_idx = i32::from(eff_mount_item.index);

    let mut mount = MountState {
        last_mount: prev_mounted,
        ..MountState::default()
    };
    if (2360..2390).contains(&temp_index) || (3980..3999).contains(&temp_index) || (2960..3000).contains(&temp_index) {
        let mount_hp = table.item_ability(&eff_mount_item, 80);
        if mount_hp > 0 || (2960..2999).contains(&eff_idx) || (3980..3999).contains(&eff_idx) {
            let mount_sanc = table.item_ability(&eff_mount_item, 81) / 10;
            mount = resolve_mount_visuals(
                table,
                eff_idx,
                svadilfari,
                mount_sanc,
                mount_hp,
                prev_mounted,
                true,
                legacy_compat,
            );
            if eff_idx != 0 && !(3980..3999).contains(&temp_index) {
                apply_mount_costume(
                    u32::from(eff_mount_item.effects[2].value),
                    &mut mount.look,
                    &mut mount.sanc,
                    &mut mount.old_sanc,
                    &mut mount.skin_mesh_type,
                    &mut mount.scale,
                );
            }
        }
    }

    let mount_dead = if is_my_human {
        let val = table.static_item_ability(&equip[14], 80);
        if !(3980..3999).contains(&temp_index) {
            i32::from(val <= 0)
        } else {
            0
        }
    } else {
        0
    };

    ResolvedHumanEquip {
        head_index,
        helm_index,
        citizen,
        legend: face_grade as i8,
        look,
        sanc_info,
        color_info,
        mantua_index,
        mantua_skin,
        mantua,
        mantua_legend,
        mantua_sanc,
        familiar,
        costume,
        fam_count,
        damage_rate,
        mount,
        mount_dead,
    }
}
