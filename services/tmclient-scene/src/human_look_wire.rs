//! Wire `sEquip[16]` / `Equip2[16]` appearance & dye decoders replacing
//! `TMHuman::SetPacketEquipItem` (`TMHuman_Packets.cpp:2526-2776`) and
//! `TMHuman::SetColorItem` (`TMHuman_Packets.cpp:2777-2962`).
//!
//! Fixes corrupted `Legend6` (`+=` instead of `=`) and signed `char` arithmetic right shift
//! (`sEquip2[k] >> 4`) when `legacy_compat` is `false`.
//!
//! # Examples
//!
//! ```
//! use tmclient_scene::human_look::HumanSancInfo;
//! use tmclient_scene::human_look_wire::apply_color_item;
//!
//! let mut sanc = HumanSancInfo::default();
//! sanc.sanc[6] = 11; // Right-hand weapon > +9
//! sanc.legend[6] = 4; // Celestial / grade 4
//! let mut color = HumanSancInfo::default();
//! let mut equip2 = [0u8; 16];
//! equip2[7] = 0x23;
//! apply_color_item(&mut sanc, &mut color, &equip2, false);
//! assert_eq!(color.sanc[6], 118); // 3 + 115
//! assert_eq!(sanc.legend[6], 6); // 2 + 4
//! ```

use tmclient_common::types::MAX_EQUIP;

use crate::human_look::{EQUIP_TO_SANC_SLOT, HumanLookInfo, HumanSancInfo, ResolvedHumanEquip, resolve_damage_rate};
use crate::human_mount::{MountState, mantua_faction_from_texture, resolve_mount_visuals};
use crate::item_look_soa::LookTableView;

/// Pure port of `TMHuman::SetPacketEquipItem` (`TMHuman_Packets.cpp:2526-2776`).
#[must_use]
pub fn resolve_packet_equip_item(
    table: LookTableView<'_>,
    s_equip: &[u16; MAX_EQUIP],
    total_kill: u16,
    prev: &ResolvedHumanEquip,
    legacy_compat: bool,
) -> ResolvedHumanEquip {
    let head_index = (s_equip[0] & 0xFFF) as i16;
    let helm_index = (s_equip[1] & 0xFFF) as i16;
    let (face_mesh, face_skin, face_grade) = table.mesh_skin_grade(i32::from(head_index));
    let (helm_mesh, helm_skin) = if matches!(helm_index, 3500..=3502 | 3507) {
        (prev.look.helm_mesh, prev.look.helm_skin)
    } else {
        let (m, s, _) = table.mesh_skin_grade(i32::from(helm_index));
        (m, s)
    };
    let (coat_mesh, coat_skin, _) = table.mesh_skin_grade(i32::from(s_equip[2] & 0xFFF));
    let (pants_mesh, pants_skin, _) = table.mesh_skin_grade(i32::from(s_equip[3] & 0xFFF));
    let (gloves_mesh, gloves_skin, _) = table.mesh_skin_grade(i32::from(s_equip[4] & 0xFFF));
    let (boots_mesh, boots_skin, _) = table.mesh_skin_grade(i32::from(s_equip[5] & 0xFFF));
    let (left_mesh, left_skin, _) = table.mesh_skin_grade(i32::from(s_equip[6] & 0xFFF));
    let (right_mesh, right_skin, _) = table.mesh_skin_grade(i32::from(s_equip[7] & 0xFFF));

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

    let man_raw = (s_equip[15] & 0xFFF) as i16;
    let (mantua_index, mantua_skin, mantua, mantua_legend, mantua_sanc) = if man_raw > 0 {
        let (_, tex, gr) = table.mesh_skin_grade(i32::from(man_raw));
        let skin = tex as u16;
        let fac = mantua_faction_from_texture(i32::from(skin));
        let ms = (total_kill / 1000).min(12) as i8;
        (man_raw, skin, fac, gr as i8, ms)
    } else {
        (
            prev.mantua_index,
            prev.mantua_skin,
            0,
            prev.mantua_legend,
            prev.mantua_sanc,
        )
    };

    let costume = if (4150..=4200).contains(&s_equip[12]) || (6301..=6400).contains(&s_equip[12]) {
        s_equip[12] as i16
    } else {
        0
    };
    let familiar = (s_equip[13] & 0xFFF) as i16;

    let mut sanc_info = HumanSancInfo::default();
    for (eq_slot, &sanc_slot) in EQUIP_TO_SANC_SLOT.iter().enumerate() {
        let (_, _, gr) = table.mesh_skin_grade(i32::from(s_equip[eq_slot] & 0xFFF));
        sanc_info.sanc[sanc_slot] = (s_equip[eq_slot] >> 12) as u8;
        sanc_info.legend[sanc_slot] = gr as u8;
    }

    let fam_count = if familiar == 769 {
        ((s_equip[13] >> 12) + 1) as i16
    } else {
        0
    };
    let damage_rate = resolve_damage_rate(
        familiar,
        (s_equip[13] >> 12) as u8,
        (s_equip[11] & 0xFFF) as i16,
        (s_equip[11] >> 12) as u8,
        legacy_compat,
    );

    let mut mount_idx = i32::from(s_equip[14] & 0xFFF);
    let mut svadilfari = false;
    if mount_idx == 2383 || mount_idx == 2382 {
        mount_idx = 2387;
    } else if mount_idx == 2387 {
        svadilfari = true;
    }

    let mount = if (2360..2390).contains(&mount_idx)
        || (3980..3999).contains(&mount_idx)
        || (2960..3000).contains(&mount_idx)
    {
        resolve_mount_visuals(
            table,
            mount_idx,
            svadilfari,
            i32::from(s_equip[14] >> 12),
            0,
            prev.mount.mounted,
            false,
            legacy_compat,
        )
    } else {
        MountState {
            mounted: 0,
            last_mount: prev.mount.last_mount,
            skin_mesh_type: prev.mount.skin_mesh_type,
            mount_index: prev.mount.mount_index,
            scale: prev.mount.scale,
            look: prev.mount.look,
            sanc: prev.mount.sanc,
            old_sanc: prev.mount.sanc,
            mount_hp: prev.mount.mount_hp,
            mount_max_hp: prev.mount.mount_max_hp,
            play_sound_276: false,
        }
    };

    ResolvedHumanEquip {
        head_index,
        helm_index,
        citizen: prev.citizen,
        legend: face_grade as i8,
        look,
        sanc_info,
        color_info: prev.color_info,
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
        mount_dead: prev.mount_dead,
    }
}

/// Pure port of `TMHuman::SetColorItem` (`TMHuman_Packets.cpp:2777-2962`).
///
/// In production mode (`legacy_compat = false`), uses logical unsigned nibble shift (`b >> 4`)
/// and consistent `= eq_type + 4` assignment on slot `7` (`Legend6`).
pub fn apply_color_item(
    sanc_info: &mut HumanSancInfo,
    color_info: &mut HumanSancInfo,
    equip2: &[u8; MAX_EQUIP],
    legacy_compat: bool,
) {
    for (eq_slot, &sanc_slot) in EQUIP_TO_SANC_SLOT.iter().enumerate() {
        let raw_byte = equip2[eq_slot];
        if sanc_info.sanc[sanc_slot] > 9 {
            let low = raw_byte & 0x0F;
            color_info.sanc[sanc_slot] = if low != 0 { low.wrapping_add(115) } else { 0 };
        } else {
            color_info.sanc[sanc_slot] = raw_byte;
        }
    }

    for (eq_slot, &sanc_slot) in EQUIP_TO_SANC_SLOT.iter().enumerate() {
        let raw_byte = equip2[eq_slot];
        let eq_type: i32 = if legacy_compat {
            i32::from((raw_byte as i8) >> 4)
        } else {
            i32::from(raw_byte >> 4)
        };
        let cur_leg = sanc_info.legend[sanc_slot];
        let cur_sanc = sanc_info.sanc[sanc_slot];

        if legacy_compat && eq_slot >= 6 {
            if cur_leg > 4 || cur_sanc <= 9 {
                if eq_type != 0 && cur_leg == 4 && cur_sanc > 9 {
                    if eq_slot == 7 {
                        sanc_info.legend[sanc_slot] = cur_leg.wrapping_add((eq_type + 4) as u8);
                    } else {
                        sanc_info.legend[sanc_slot] = (eq_type + 4) as u8;
                    }
                }
            } else {
                sanc_info.legend[sanc_slot] = (eq_type + 8) as u8;
            }
        } else if eq_type == 0 || cur_leg > 4 || cur_sanc <= 9 {
            if eq_type != 0 && cur_leg == 4 && cur_sanc > 9 {
                sanc_info.legend[sanc_slot] = (eq_type + 4) as u8;
            }
        } else if !legacy_compat && cur_leg == 4 {
            sanc_info.legend[sanc_slot] = (eq_type + 4) as u8;
        } else {
            sanc_info.legend[sanc_slot] = (eq_type + 8) as u8;
        }
    }
}
