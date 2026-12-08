//! Workload 1 (`SetPacketMOBItem` / `SetPacketEquipItem` / `SetColorItem` / `BigHp` / `Sell`)
//! for [`crate::workload::run_seed`].

use tmclient_common::types::{Item, MAX_EQUIP};

use crate::human_look::{ResolvedHumanEquip, mirror_dual_wield_if_wtype_41, resolve_packet_mob_item};
use crate::human_look_wire::{apply_color_item, resolve_packet_equip_item};
use crate::human_mount::{apply_mount_costume, compute_char_height_and_race};
use crate::item_look_soa::LookTableView;
use crate::pkt_items::compute_resale_price;
use crate::pkt_wire::compute_boss_big_hp;
use crate::workload::{FnvHash, Lcg, Wave5Assets};

const FACES: [i16; 17] = [1, 2, 3, 4, 11, 12, 13, 14, 21, 22, 23, 24, 25, 31, 32, 219, 230];
const SPECIAL_HELMS: [i16; 5] = [0, 3500, 3501, 3502, 3507];
const FAMILIARS: [i16; 5] = [0, 769, 786, 1936, 1937];
const MOB_MOUNTS: [i16; 20] = [
    0, 2360, 2365, 2370, 2378, 2379, 2380, 2381, 2382, 2383, 2387, 2388, 2389, 3980, 3983, 3986, 3990, 3992, 3993, 3994,
];
const EQUIP_MOUNTS: [i16; 23] = [
    0, 2360, 2365, 2370, 2378, 2379, 2380, 2381, 2382, 2383, 2387, 2388, 2389, 2960, 2961, 3980, 3983, 3986, 3989,
    3990, 3992, 3993, 3994,
];
const MANTUAS: [i16; 8] = [0, 543, 544, 545, 546, 3197, 3198, 3199];

fn hash_human_look(
    h: &mut FnvHash,
    eq: &ResolvedHumanEquip,
    class_id: i32,
    skin_type: i32,
    char_scale: f32,
    fsum: &mut f64,
) {
    for v in [eq.head_index, eq.helm_index, eq.citizen] {
        h.i16(v);
    }
    h.i8(eq.legend);
    for v in [
        eq.look.face_mesh,
        eq.look.face_skin,
        eq.look.helm_mesh,
        eq.look.helm_skin,
        eq.look.coat_mesh,
        eq.look.coat_skin,
        eq.look.pants_mesh,
        eq.look.pants_skin,
        eq.look.gloves_mesh,
        eq.look.gloves_skin,
        eq.look.boots_mesh,
        eq.look.boots_skin,
        eq.look.left_mesh,
        eq.look.left_skin,
        eq.look.right_mesh,
        eq.look.right_skin,
    ] {
        h.i16(v);
    }
    h.bytes(&eq.sanc_info.sanc);
    h.bytes(&eq.sanc_info.legend);
    h.bytes(&eq.color_info.sanc);
    h.bytes(&eq.color_info.legend);
    h.i16(eq.mantua_index);
    h.u16(eq.mantua_skin);
    h.i8(eq.mantua);
    h.i8(eq.mantua_legend);
    h.i8(eq.mantua_sanc);
    h.i16(eq.familiar);
    h.i16(eq.costume);
    h.i16(eq.fam_count);
    h.i8(eq.damage_rate);
    h.i8(eq.mount.mounted);
    h.i32(eq.mount.skin_mesh_type);
    h.i16(eq.mount.mount_index);
    for v in [
        eq.mount.look.mesh0,
        eq.mount.look.mesh1,
        eq.mount.look.mesh2,
        eq.mount.look.skin0,
        eq.mount.look.skin1,
        eq.mount.look.skin2,
    ] {
        h.i16(v);
    }
    h.u8(eq.mount.sanc.sanc0);
    h.u8(eq.mount.sanc.sanc1);
    h.u8(eq.mount.sanc.sanc2);
    h.i32(class_id);
    h.i32(skin_type);
    *fsum += f64::from(eq.mount.scale) + f64::from(char_scale);
}

/// Runs Workload 1 for 24 entities in a single seed.
pub fn run_workload_1(
    rng: &mut Lcg,
    h: &mut FnvHash,
    fsum: &mut f64,
    assets: &Wave5Assets,
    table: LookTableView<'_>,
    legacy_compat: bool,
) {
    let max_arm = (assets.armor_items.len() - 1) as i32;
    let max_wpn = (assets.weapon_items.len() - 1) as i32;
    for ent in 0..24u32 {
        let is_self = ent == 0;
        let ent_id = if is_self { 100 } else { 1000 + ent };
        let total_kill = rng.range(0, 15_000) as u16;
        let level = rng.range(1, 600) as i16;
        let con = rng.range(50, 1200) as i16;

        let mut equip = [Item::empty(); MAX_EQUIP];
        equip[0].index = FACES[rng.range(0, 16) as usize];
        equip[0].effects[0].effect = 43;
        equip[0].effects[0].value = rng.range(0, 12) as u8;
        equip[0].effects[2].value = rng.range(0, 10) as u8;

        equip[1].index = if rng.range(0, 3) == 0 {
            SPECIAL_HELMS[rng.range(0, 4) as usize]
        } else {
            assets.armor_items[rng.range(0, max_arm) as usize]
        };
        for (sl, eq_slot) in equip.iter_mut().enumerate().take(6).skip(1) {
            if sl >= 2 {
                eq_slot.index = assets.armor_items[rng.range(0, max_arm) as usize];
            }
            eq_slot.effects[0].effect = 43;
            eq_slot.effects[0].value = if rng.range(0, 3) == 3 {
                rng.range(230, 253) as u8
            } else {
                rng.range(0, 9) as u8
            };
            if rng.range(0, 2) == 1 {
                eq_slot.effects[1].effect = rng.range(116, 125) as u8;
                eq_slot.effects[1].value = rng.range(1, 9) as u8;
            }
        }
        let wl = rng.range(0, max_wpn) as usize;
        let wr = rng.range(0, max_wpn) as usize;
        equip[6].index = assets.weapon_items[wl];
        equip[6].effects[0].effect = 43;
        equip[6].effects[0].value = rng.range(0, 245) as u8;
        equip[7].index = assets.weapon_items[wr];
        equip[7].effects[0].effect = 43;
        equip[7].effects[0].value = rng.range(0, 245) as u8;

        if rng.range(0, 3) == 0 {
            equip[11].index = 786;
            equip[11].effects[0].effect = 43;
            equip[11].effects[0].value = rng.range(1, 5) as u8;
        }
        equip[12].index = if rng.range(0, 2) == 1 {
            rng.range(4150, 4200) as i16
        } else {
            0
        };
        equip[13].index = FAMILIARS[rng.range(0, 4) as usize];
        equip[13].effects[0].effect = 43;
        equip[13].effects[0].value = rng.range(2, 9) as u8;

        equip[14].index = MOB_MOUNTS[rng.range(0, 19) as usize];
        equip[14].effects[0].value = rng.range(0, 120) as u8;
        equip[14].effects[1].effect = rng.range(0, 110) as u8;
        equip[14].effects[1].value = rng.range(0, 20) as u8;
        equip[14].effects[2].value = if rng.range(0, 2) == 1 {
            rng.range(11, 21) as u8
        } else {
            0
        };
        equip[15].index = MANTUAS[rng.range(0, 7) as usize];

        let mut res = resolve_packet_mob_item(table, &equip, total_kill, 0, 0, 0, 0, 0, is_self, legacy_compat);
        if res.mount.mounted == 0 {
            res.mount.scale = 1.0;
        }
        let (sc1, cl1, sk1) = compute_char_height_and_race(table, ent_id, false, level, con, equip[0].index, 0, false);
        hash_human_look(h, &res, cl1, sk1, sc1, fsum);
        if is_self {
            h.i32(res.mount_dead);
        }

        let mut s_equip = [0u16; MAX_EQUIP];
        let mut equip2 = [0u8; MAX_EQUIP];
        for sl in 0..MAX_EQUIP {
            let sanc_nib = rng.range(0, 14) as u16;
            let base_idx = if sl == 14 {
                EQUIP_MOUNTS[rng.range(0, 22) as usize]
            } else {
                equip[sl].index
            };
            s_equip[sl] = if sl == 12 {
                base_idx as u16
            } else {
                (sanc_nib << 12) | ((base_idx as u16) & 0xFFF)
            };
            equip2[sl] = rng.range(0, 127) as u8;
        }
        let mut res2 = resolve_packet_equip_item(table, &s_equip, total_kill, &res, legacy_compat);
        let m14 = s_equip[14] & 0xFFF;
        if m14 != 0 && equip2[14] != 0 && !(3980..3999).contains(&m14) {
            apply_mount_costume(
                u32::from(equip2[14]),
                &mut res2.mount.look,
                &mut res2.mount.sanc,
                &mut res2.mount.old_sanc,
                &mut res2.mount.skin_mesh_type,
                &mut res2.mount.scale,
            );
        }
        apply_color_item(&mut res2.sanc_info, &mut res2.color_info, &equip2, legacy_compat);
        let (sc2, cl2, sk2) =
            compute_char_height_and_race(table, ent_id, false, level, con, (s_equip[0] & 0xFFF) as i16, 0, false);
        mirror_dual_wield_if_wtype_41(table, (s_equip[6] & 0xFFF) as i16, &mut res2.look, &mut res2.sanc_info);
        hash_human_look(h, &res2, cl2, sk2, sc2, fsum);

        let raw_hp = rng.range(100, 25_000) as i16;
        let raw_max_hp = i32::from(raw_hp).max(rng.range(500, 30_000)) as i16;
        let (big_hp, max_big_hp) = compute_boss_big_hp(s_equip[13], raw_hp, raw_max_hp, legacy_compat);
        h.u32(big_hp);
        h.u32(max_big_hp);
        h.i32(compute_resale_price(table.price(i32::from(s_equip[6] & 0xFFF))));
    }
}
