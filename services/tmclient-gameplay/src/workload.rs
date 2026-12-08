//! Deterministic A/B parity & 4-stage PGO benchmark workload (`CItemMix` sessions).
//!
//! Mirrors `bench_parity_legacy.cpp` seed-for-seed in both scalar AoS mode (`--scalar`)
//! and Struct-of-Arrays mode (default).

use tmclient_common::effects::{EF_AMOUNT, EF_CLASS, EF_SANC, EF_STARTCOL, EF_TRANS};
use tmclient_common::types::{BonusEffect, Item};

use crate::mix_inventory::InventoryGrid;
use crate::mix_predicates::{
    is_item_option_satisfaction_aos, is_item_option_satisfaction_soa, is_same_item, is_same_myitem, my_get_item_sanc,
};
use crate::mix_session::MixSession;
use crate::mix_types::{MIX_NEED_SLOTS, MIX_RESULT_SLOTS, MyBonusEffect, MyItem};
pub use crate::workload_assets::{Fnv1a64, GameplayAssets, Lcg};
use crate::workload_qol::run_qol_part;

const NPCS: [(u32, i32, i32); 10] = [
    (0, 0, 0),
    (1, 0, 0),
    (54, 19, 13),
    (55, 19, 13),
    (56, 19, 13),
    (67, 13, 13),
    (67, 25, 13),
    (67, 28, 24),
    (68, 19, 15),
    (68, 28, 24),
];

const SPECIAL_ITEMS: [i16; 89] = [
    412, 413, 421, 422, 423, 424, 425, 426, 427, 540, 541, 542, 601, 612, 613, 614, 615, 631, 633, 697, 772, 786, 804,
    1221, 1222, 1234, 1235, 1356, 1369, 1506, 1519, 1656, 1669, 1711, 1714, 1774, 1901, 1902, 1910, 1936, 1937, 2330,
    2360, 2395, 2441, 2442, 2443, 2444, 2491, 2492, 2551, 2611, 2935, 3028, 3140, 3200, 3338, 3448, 3461, 3464, 3507,
    3985, 4043, 4127, 4141, 4155, 4899, 5110, 5115, 5133, 5135, 5229, 5278, 5334, 5335, 5336, 5337, 5605, 5701, 5751,
    5902, 5906, 5907, 5909, 5910, 5911, 5912, 6416, 6470,
];

fn make_rand_item(rng: &mut Lcg) -> Item {
    const EFFS: [u8; 8] = [
        0,
        EF_SANC as u8,
        EF_AMOUNT as u8,
        EF_CLASS as u8,
        EF_TRANS as u8,
        EF_STARTCOL,
        112,
        87,
    ];
    const SANCS: [u8; 8] = [0, 1, 7, 9, 10, 230, 234, 250];

    let mut it = Item::empty();
    it.index = SPECIAL_ITEMS[rng.range(0, (SPECIAL_ITEMS.len() as i32) - 1) as usize];
    let mode = rng.range(0, 5);
    if mode == 0 {
        it.effects[0].effect = EF_AMOUNT as u8;
        it.effects[0].value = if rng.range(0, 2) == 0 {
            10
        } else if rng.range(0, 1) == 0 {
            1
        } else {
            5
        };
    } else if mode <= 3 {
        let slot = rng.range(0, 2) as usize;
        it.effects[slot].effect = if rng.range(0, 4) == 0 {
            EF_STARTCOL + (rng.range(0, 5) as u8)
        } else {
            EF_SANC as u8
        };
        it.effects[slot].value = SANCS[rng.range(0, 7) as usize];
        if rng.range(0, 2) == 0 {
            let slot2 = (slot + 1) % 3;
            it.effects[slot2].effect = EFFS[rng.range(0, 7) as usize];
            it.effects[slot2].value = rng.range(0, 4) as u8;
        }
    } else {
        for eff in &mut it.effects {
            *eff = BonusEffect {
                effect: EFFS[rng.range(0, 7) as usize],
                value: rng.range(0, 15) as u8,
            };
        }
    }
    it
}

fn make_rand_my_item(rng: &mut Lcg) -> MyItem {
    let base = make_rand_item(rng);
    let index = if rng.range(0, 2) == 0 { 0 } else { base.index };
    let mut effects = [MyBonusEffect::default(); 3];
    for (k, slot) in effects.iter_mut().enumerate() {
        *slot = MyBonusEffect {
            effect: base.effects[k].effect as i8,
            value: base.effects[k].value as i8,
            s_value: i16::from(base.effects[k].value),
        };
    }
    MyItem { index, effects }
}

/// Runs one complete deterministic seed and returns its 64-bit FNV-1a parity digest.
pub fn run_seed(
    seed: u32,
    assets: &GameplayAssets,
    mix: &mut MixSession,
    inv: &mut InventoryGrid,
    sent_packets: &mut Vec<[u8; 84]>,
    use_soa: bool,
    test_config_disk: bool,
) -> u64 {
    let mut rng = Lcg(seed.wrapping_mul(2_654_435_761).wrapping_add(1));
    let mut h = Fnv1a64::new();

    mix.take_it_resource(1001);

    for _ in 0..64 {
        let my = make_rand_my_item(&mut rng);
        let a = make_rand_item(&mut rng);
        let b = if rng.range(0, 2) == 0 {
            a
        } else {
            make_rand_item(&mut rng)
        };
        let deep = rng.range(0, 5) as i16;
        let need_idx = rng.range(0, 98);
        h.i32(my_get_item_sanc(&my));
        h.i32(is_same_myitem(&my, &a, deep));
        h.i32(is_same_item(&a, &b, deep));
        let opt_sat = if use_soa {
            is_item_option_satisfaction_soa(need_idx, &a, &assets.mix_soa, &assets.item_soa)
        } else {
            is_item_option_satisfaction_aos(need_idx, &a, &assets.needs, &assets.item_list)
        };
        h.i32(opt_sat);
    }

    for _ in 0..12 {
        run_mix_session(&mut rng, &mut h, assets, mix, inv, sent_packets, use_soa);
    }

    run_qol_part(&mut rng, &mut h, assets, use_soa, test_config_disk);
    h.0
}

fn run_mix_session(
    rng: &mut Lcg,
    h: &mut Fnv1a64,
    assets: &GameplayAssets,
    mix: &mut MixSession,
    inv: &mut InventoryGrid,
    sent_packets: &mut Vec<[u8; 84]>,
    use_soa: bool,
) {
    sent_packets.clear();
    mix.msg_visible = 0;
    mix.msg_len = 0;
    mix.msg_time = 0;

    let has_skill_87 = rng.range(0, 1) == 1;
    let (nhead, nx, ny) = NPCS[rng.range(0, 9) as usize];
    if use_soa {
        mix.result_item_list_set_soa(nhead, nx, ny, has_skill_87, &assets.mix_soa);
    } else {
        mix.result_item_list_set_aos(nhead, nx, ny, has_skill_87, &assets.recipes);
    }

    let mut slot_count = 0i32;
    for k in 0..MIX_RESULT_SLOTS {
        h.u32(mix.result_index_list[k]);
        h.u32(mix.result_slot_recipe[k]);
        if let Some(it) = mix.result_slot_items[k] {
            h.u8(1);
            h.item(&it);
            slot_count += 1;
        } else {
            h.u8(0);
        }
    }
    if slot_count == 0 {
        return;
    }

    let chosen_slot = rng.range(0, slot_count - 1) as usize;
    if rng.range(0, 3) == 0 {
        let item_idx = mix.result_slot_items[chosen_slot]
            .map(|it| i32::from(it.index))
            .unwrap_or(0);
        if use_soa {
            mix.set_need_item_list_soa(item_idx, has_skill_87, &assets.mix_soa);
        } else {
            mix.set_need_item_list_aos(item_idx, has_skill_87, &assets.recipes, &assets.needs);
        }
    } else if use_soa {
        mix.select_result_soa(Some(chosen_slot), 0, has_skill_87, &assets.mix_soa);
    } else {
        mix.select_result_aos(Some(chosen_slot), 0, has_skill_87, &assets.recipes, &assets.needs);
    }

    if mix.npc_head == 1 && mix.result_index <= 0 {
        let sub_slots = mix.result_slot_recipe.iter().filter(|&&r| r != 0).count() as i32;
        if sub_slots > 0 {
            let sub_pick = rng.range(0, sub_slots - 1) as usize;
            if use_soa {
                mix.select_result_soa(Some(sub_pick), 0, has_skill_87, &assets.mix_soa);
            } else {
                mix.select_result_aos(Some(sub_pick), 0, has_skill_87, &assets.recipes, &assets.needs);
            }
        }
    }
    if mix.result_index <= 0 {
        return;
    }

    populate_session_inv(rng, assets, mix.result_index as usize, inv);

    if use_soa {
        mix.check_inv_soa(inv, &assets.mix_soa, &assets.item_list, &assets.messages);
    } else {
        mix.check_inv_aos(inv, &assets.recipes, &assets.needs, &assets.item_list, &assets.messages);
    }

    let clicks = rng.range(2, 16);
    for _ in 0..clicks {
        let page = rng.range(0, 3) as usize;
        let y = rng.range(0, 2) as usize;
        let x = rng.range(0, 4) as usize;
        if inv.cells[page * 15 + y * 5 + x].item.is_some() {
            if use_soa {
                mix.click_inv_item_soa(
                    inv,
                    page,
                    y,
                    x,
                    &assets.mix_soa,
                    &assets.item_soa,
                    &assets.item_list,
                    &assets.messages,
                );
            } else {
                mix.click_inv_item_aos(
                    inv,
                    page,
                    y,
                    x,
                    &assets.recipes,
                    &assets.needs,
                    &assets.item_list,
                    &assets.messages,
                );
            }
        }
    }

    let coin = if rng.range(0, 2) == 0 {
        rng.range(0, 500_000)
    } else {
        100_000_000
    };
    let maybe_pkt = if use_soa {
        mix.do_combine_soa(
            inv,
            coin,
            &assets.mix_soa,
            &assets.item_soa,
            &assets.item_list,
            &assets.messages,
        )
    } else {
        mix.do_combine_aos(
            inv,
            coin,
            &assets.recipes,
            &assets.needs,
            &assets.item_list,
            &assets.messages,
        )
    };
    if let Some(p) = maybe_pkt {
        sent_packets.push(p);
    }
    hash_mix_state(h, mix, inv, sent_packets);
}

fn populate_session_inv(rng: &mut Lcg, assets: &GameplayAssets, rec_idx: usize, inv: &mut InventoryGrid) {
    inv.clear();
    let rec_need_list = assets.mix_soa.need_list[rec_idx];
    for page in 0..4 {
        for y in 0..3 {
            for x in 0..5 {
                if rng.range(0, 2) == 0 {
                    continue;
                }
                let slot_hint = rng.range(0, 9) as usize;
                let mut it = Item::empty();
                if slot_hint < 8 && rec_need_list[slot_hint].d_index > 0 {
                    let acc = rec_need_list[slot_hint].access;
                    let d_idx = rec_need_list[slot_hint].d_index;
                    if acc == 0 {
                        it.index = d_idx as i16;
                        if (d_idx == 412 || d_idx == 413) && rng.range(0, 2) == 0 {
                            it.effects[0].effect = EF_AMOUNT as u8;
                            it.effects[0].value = if rng.range(0, 1) != 0 { 1 } else { 5 };
                        }
                    } else if acc == 1 && d_idx > 0 && d_idx < 200 {
                        let nd = &assets.needs[d_idx as usize];
                        if nd.grid_item.index > 0 {
                            it = nd.grid_item;
                        } else if nd.list_index_arr[0] > 0 {
                            let lo = nd.list_index_arr[0] as i32;
                            let hi = if nd.list_index_arr[1] >= nd.list_index_arr[0] {
                                nd.list_index_arr[1] as i32
                            } else {
                                lo
                            };
                            it.index = rng.range(lo, hi) as i16;
                            it.effects[2] = BonusEffect {
                                effect: EF_SANC as u8,
                                value: if rng.range(0, 1) != 0 { 9 } else { 250 },
                            };
                        } else {
                            it = make_rand_item(rng);
                        }
                        if d_idx == 27 {
                            it.index = 413;
                            it.effects[0] = BonusEffect {
                                effect: EF_AMOUNT as u8,
                                value: if rng.range(0, 1) != 0 { 10 } else { 5 },
                            };
                        }
                    } else {
                        it = make_rand_item(rng);
                    }
                } else {
                    it = make_rand_item(rng);
                }
                inv.set_cell(page, y, x, Some(it));
            }
        }
    }
}

fn hash_mix_state(h: &mut Fnv1a64, mix: &MixSession, inv: &InventoryGrid, sent_packets: &[[u8; 84]]) {
    h.i32(i32::from(mix.result_index));
    for i in 0..MIX_NEED_SLOTS {
        h.u32(mix.need_refer[i].d_index);
        h.u32(mix.need_refer[i].have_volume);
        h.i32(mix.need_refer[i].item_list_refer);
        if let Some(nit) = mix.need_slot_items[i] {
            h.u8(1);
            h.item(&nit);
        } else {
            h.u8(0);
        }
        h.byte_str(mix.name_slice(i));
        h.u32(mix.rows[i].name_color);
        h.byte_str(mix.vol_slice(i));
        h.u32(mix.rows[i].vol_color);
    }
    h.byte_str(mix.cost_slice());
    h.u8(mix.cost_comma);
    for cell in &inv.cells {
        h.u32(if cell.item.is_some() { cell.color } else { 0 });
    }
    h.u32(u32::from(mix.combine_pkt.msg_type));
    h.u32(u32::from(mix.combine_pkt.char_id));
    for i in 0..MIX_NEED_SLOTS {
        h.item(&mix.combine_pkt.items[i]);
        h.i32(i32::from(mix.combine_pkt.carry_pos[i]));
    }
    h.i32(mix.msg_visible);
    h.byte_str(mix.msg_slice());
    h.u32(mix.msg_time);
    h.u32(sent_packets.len() as u32);
    for pkt in sent_packets {
        h.u32(pkt.len() as u32);
        h.bytes(pkt);
    }
}
