//! Deterministic Workload 5 (`ControlsDispatch`, `CcMacroState`, `PlayerMenu`, and `OnMsgBoxEvent`)
//! mirroring `bench_parity_legacy.cpp` 1:1.

use tmclient_inventory::grid_types::{GridItemType, GridKind, check_pos, check_type};

use crate::controls_dispatch::{
    eval_add_score, eval_add_special, eval_cargo_page, eval_guild_onoff, eval_help_tab, eval_inv_page, eval_quest_tab,
    eval_rps,
};
use crate::msgbox_dispatch::{MsgBoxContext, MsgBoxOutcome, SellItemSlot, dispatch_msgbox_event};
use crate::player_menu::{PeerSnapshot, PlayerMenuContext, eval_player_menu};
use crate::workload::{FnvHash, Lcg, Wave6Assets, Wave6Rig};

const MODALS: [u32; 18] = [
    601, 11, 4, 6193, 6195, 816, 817, 862, 16, 927, 13, 15, 646, 38, 99, 228, 50_001, 84,
];

/// Runs Workload 5 and hashes final C.C state, modal flags, and all emitted wire packets.
pub fn run_workload_5(
    rng: &mut Lcg,
    rig: &mut Wave6Rig,
    assets: &Wave6Assets,
    legacy_compat: bool,
    last_pos: (i32, i32),
    mut server_time: u32,
    h: &mut FnvHash,
) {
    rig.mob_state.mob.class = 3;
    rig.mob_state.special_bonus = 20;
    rig.mob_state.score_bonus = 250;
    rig.mob_state.mob.current_score.mp = 5000;

    for slot in 0..4 {
        let out = eval_add_special(
            slot,
            false,
            100,
            &rig.mob_state.mob,
            rig.mob_state.special_bonus,
            legacy_compat,
        );
        if let Some(pkt) = out.packet_20 {
            rig.push_packet(&pkt);
        }
    }
    let _ctrl_held = rng.range(0, 1);
    for slot in 0..4 {
        if let Some(pkt) = eval_add_score(slot, false, 100, rig.mob_state.score_bonus).packet_20 {
            rig.push_packet(&pkt);
        }
    }

    // C.C transitions (matching C++ per-iteration condition evaluation!)
    rig.cc.cycle_position_mode(last_pos);
    let mut k = 0;
    while k < rng.range(1, 3) {
        rig.cc.cycle_game_auto(Some(last_pos), false);
        k += 1;
    }
    let mut k_hp = 0;
    while k_hp < rng.range(1, 4) {
        rig.cc.cycle_hp_threshold(assets.msg(479), assets.msg(480));
        k_hp += 1;
    }
    let mut k_mt = 0;
    while k_mt < rng.range(1, 4) {
        rig.cc.cycle_mount_threshold(assets.msg(477), assets.msg(478));
        k_mt += 1;
    }
    rig.cc.cycle_potion_mode();
    if rng.range(0, 1) != 0 {
        rig.cc.cycle_game_auto(Some(last_pos), true);
    } else {
        rig.cc.cycle_position_mode(last_pos);
    }
    rig.cc.set_skill_belt_page(0);
    rig.cc.set_skill_belt_page(1);

    for p in 0..4 {
        let _ = eval_inv_page(p, rig.mob_state.mob.carry[60].index, rig.mob_state.mob.carry[61].index);
    }
    for p in 0..3 {
        let _ = eval_cargo_page(p);
    }
    let _ = eval_quest_tab(0);
    let _ = eval_quest_tab(1);
    let _ = eval_help_tab(0);
    let _ = eval_help_tab(1);

    let mut guild_on_off = 0_i8;
    let guild_pkt = eval_guild_onoff(100, Some(false), &mut guild_on_off);
    rig.push_packet(&guild_pkt);

    let rps = rng.range(0, 2) as u8;
    rig.push_packet(&eval_rps(100, rps));

    let peer = PeerSnapshot {
        id: 202,
        pos_x: 2100,
        pos_y: 2100,
        guild: 88,
        guild_level: 0,
        in_party: false,
    };
    for menu_code in [641_u32, 643, 642, 639] {
        let pm_out = eval_player_menu(
            menu_code,
            0,
            &mut rig.trade,
            &PlayerMenuContext {
                my_id: 100,
                my_pos_x: last_pos.0,
                my_pos_y: last_pos.1,
                my_dead: false,
                my_skin_mesh_type: 1,
                my_level: 0,
                my_hp: 0,
                my_max_hp: 0,
                my_name: b"Hero",
                my_guild: 77,
                my_guild_level: 9,
                my_coin: rig.mob_state.coin,
                op_id: 0,
                max_cam_len: 15.0,
                party_slot0_pending: false,
                trade_panel_visible: true,
                msgbox_visible: false,
                peer: Some(peer),
                op_human: None,
            },
        );
        if let Some(p44) = pm_out.packet_44 {
            rig.push_packet(&p44);
        }
        if let Some(p156) = pm_out.packet_156 {
            rig.push_packet(&p156);
        }
        if let Some(p20) = pm_out.packet_20 {
            rig.push_packet(&p20);
        }
    }

    let mut last_town = 0_i8;
    let mut last_relo = rig.chat_router.last_relo_state;
    let mut resurrect = 0_i8;
    let mut req_buy_calls = 0_i32;
    let mut use_ticket_calls = 0_i32;
    let mut old_attack_time = 0_u32;
    let mut dest_type = -1_i16;
    let mut dest_pos = -1_i16;

    let find_slot = |page: usize, gx: i32, gy: i32| -> Option<(i32, i32)> {
        if gx <= 5 && gy <= 3 && page < 4 {
            Some((0, 0))
        } else {
            None
        }
    };

    for m in 0..10_usize {
        let code = MODALS[(m + rng.range(0, 7) as usize) % 18];
        server_time += 2000;
        let mb_out = dispatch_msgbox_event(
            &mut rig.trade,
            &mut old_attack_time,
            &MsgBoxContext {
                message_code: code,
                arg: 202,
                event_server_time: server_time,
                timer_server_time: server_time,
                my_id: 100,
                char_id: 100,
                tid: 202,
                my_guild: 77,
                my_name: b"Hero",
                peer_name: Some(b"Rival"),
                trade_panel_visible: false,
                pos_x: last_pos.0,
                pos_y: last_pos.1,
                move_next_x: 0,
                move_next_y: 0,
                attr_map: &assets.attr_map,
                sell_item: None,
                has_inv_and_shop: true,
                merchant_id: 404,
                dest_type,
                dest_pos,
                mob: &rig.mob_state.mob,
                spells: &assets.spells,
                find_hell_buy_slot: &find_slot,
            },
        );
        push_msgbox_packets(rig, &mb_out);
        if mb_out.set_town_timer.is_some() {
            last_town = 1;
        }
        if mb_out.set_relo_timer.is_some() {
            last_relo = 1;
        }
        if mb_out.set_resurrect_timer.is_some() {
            resurrect = 1;
        }
        if mb_out.trigger_req_buy.is_some() {
            req_buy_calls += 1;
        }
        if mb_out.trigger_use_ticket.is_some() {
            use_ticket_calls += 1;
        }
        if mb_out.reset_dest_type_pos {
            dest_type = -1;
            dest_pos = -1;
        }
    }

    let sell_slot = SellItemSlot {
        item_s_index: 412,
        cell_x: 1,
        cell_y: 2,
        grid_control_id: 67_073,
        check_type: check_type(GridItemType::None, GridKind::Default),
        check_pos: check_pos(GridItemType::None),
    };
    for code in [890_u32, 740] {
        let mb_out = dispatch_msgbox_event(
            &mut rig.trade,
            &mut old_attack_time,
            &MsgBoxContext {
                message_code: code,
                arg: 202,
                event_server_time: server_time,
                timer_server_time: server_time,
                my_id: 100,
                char_id: 100,
                tid: 202,
                my_guild: 77,
                my_name: b"Hero",
                peer_name: Some(b"Rival"),
                trade_panel_visible: false,
                pos_x: last_pos.0,
                pos_y: last_pos.1,
                move_next_x: 0,
                move_next_y: 0,
                attr_map: &assets.attr_map,
                sell_item: Some(sell_slot),
                has_inv_and_shop: true,
                merchant_id: 404,
                dest_type,
                dest_pos,
                mob: &rig.mob_state.mob,
                spells: &assets.spells,
                find_hell_buy_slot: &find_slot,
            },
        );
        push_msgbox_packets(rig, &mb_out);
    }

    h.i32(rig.cc.game_auto);
    h.i32(rig.cc.hp_threshold);
    h.i32(rig.cc.mount_threshold);
    h.i32(rig.cc.position_mode);
    h.i32(rig.cc.anchor_x);
    h.i32(rig.cc.anchor_y);
    h.i32(rig.cc.potion_mode);
    h.i32(rig.cc.skill_belt_page);
    h.i8(guild_on_off);
    h.i8(last_town);
    h.i8(last_relo);
    h.i8(resurrect);
    h.i32(req_buy_calls);
    h.i32(use_ticket_calls);
    rig.hash_packets(h);
}

fn push_msgbox_packets(rig: &mut Wave6Rig, out: &MsgBoxOutcome) {
    if let Some(p156) = out.packet_156 {
        rig.push_packet(&p156);
    }
    if let Some(p16) = out.packet_16 {
        rig.push_packet(&p16);
    }
    if let Some(p20) = out.packet_20 {
        rig.push_packet(&p20);
    }
    if let Some(p24) = out.packet_24 {
        rig.push_packet(&p24);
    }
    if let Some(p72) = out.packet_72 {
        rig.push_packet(&p72);
    }
    if let Some(p20b) = out.packet_20_second {
        rig.push_packet(&p20b);
    }
}
