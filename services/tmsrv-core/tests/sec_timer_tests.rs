//! Comprehensive integration tests for Slice 11 `ScheduledEventSystem` & `ProcessSecMinTimer`.

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{
    CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::npc_gen::NpcGenEntry;
use tmsrv_core::loaders::world_tables::InitItemEntry;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::systems::min_timer::process_min_timer;
use tmsrv_core::systems::scheduled_events::{process_rune_quest_portals, process_scheduled_world_events};
use tmsrv_core::systems::sec_timer::process_sec_timer;
use tmsrv_core::systems::sec_timer_helpers::{apply_hp, apply_mp, check_idle};
use tmsrv_core::systems::sec_timer_state::{SecTimerContext, SecTimerSink, SecTimerSoA, SecTimerState, SecTimerTime};
use tmsrv_core::systems::world_event_state::{
    WorldEventContext, WorldEventSink, WorldEventSoA, WorldEventState, WorldEventTime,
};
use tmsrv_core::tables::effects::{EF_KEYID, EffectTable};
use tmsrv_core::tables::item_list::{ItemList, ItemListEntry};
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::sec_timer_tables::{BALROG_PORTALS, PISTA4_HAZARD_RECTS, USER_ACCEPT, USER_EMPTY, USER_LOGIN};
use tmsrv_core::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use tmsrv_core::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_INITITEM, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER,
    STATE_OPEN, USER_PLAY,
};
use tmsrv_core::workload_slice11::{Slice11GameData, run_workload_slice11};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::HeightMap;

#[derive(Default)]
struct TickSink {
    packets: Vec<(usize, Vec<u8>)>,
    teleports: Vec<(usize, i32, i32)>,
    gen_mobs: Vec<i32>,
    put_items: Vec<(usize, i16)>,
    created_items: Vec<(i32, i32, i16)>,
    logs: Vec<String>,
    closed: Vec<usize>,
    logged_out: Vec<usize>,
    saved: Vec<usize>,
    removed_trade: Vec<usize>,
    loop_quits: usize,
    timers_set: Vec<(i32, u32)>,
    bill_ret: i32,
    flush_fail_conn: Option<usize>,
    imposto_ok: bool,
    decay_calls: usize,
    zakum_sec: usize,
    zakum_min: usize,
    tick_now: u32,
}

impl TickSink {
    fn new() -> Self {
        Self {
            bill_ret: 1,
            imposto_ok: true,
            tick_now: 123_456,
            ..Self::default()
        }
    }
}

impl DispatchSink for TickSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, conn: usize) {
        self.closed.push(conn);
    }
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn < users.len() {
            users[conn].req_hp = mobs[conn].mob.current_score.hp;
        }
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn < users.len() {
            users[conn].req_mp = mobs[conn].mob.current_score.mp;
        }
    }
    fn on_set_circlet_sub_god(&mut self, _conn: usize) {}
    fn on_do_item_level(&mut self, _conn: usize) {}
    fn on_delete_mob(&mut self, _mob: usize, _reason: i32) {}
    fn on_generate_summon(&mut self, _conn: usize, _summon_id: i32, _item: &Item, _num: i32) {}
}

impl WorldEventSink for TickSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_generate_mob(&mut self, gen_idx: i32, _px: i32, _py: i32) {
        self.gen_mobs.push(gen_idx);
    }
    fn on_create_mob(&mut self, _n: &[u8], _x: i32, _y: i32, _d: &[u8], _k: i32) {}
    fn on_update_world_item(&mut self, gi: &mut [GroundItem], gate: usize, state: i32, out_h: &mut i32) -> i32 {
        gi[gate].state = state;
        *out_h = 2;
        1
    }
    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, _rot: i32, _c: i32) -> i32 {
        self.created_items.push((x, y, item.index));
        1
    }
    fn on_db_send_packet(&mut self, _pkt: &[u8]) {}
    fn on_user_log(&mut self, msg: &str, _tag: &str, _ip: u32) {
        self.logs.push(msg.to_owned());
    }
    fn on_process_client_message(&mut self, _conn: usize, _msg: &[u8], _is_srv: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _gn: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _time: WorldEventTime) {}
}

impl SecTimerSink for TickSink {
    fn on_send_billing2(&mut self, _hostlong: i32, _auth_len: i32) -> i32 {
        1
    }
    fn on_connect_bill_server(&mut self, _addr: &str, _port: i32, _local_ip: u32, _channel: i32) -> i32 {
        self.bill_ret
    }
    fn on_loop_quit(&mut self, _code: i32) {
        self.loop_quits += 1;
    }
    fn on_loop_set_timer(&mut self, timer_id: i32, interval_ms: u32) {
        self.timers_set.push((timer_id, interval_ms));
    }
    fn on_read_macblock(&mut self) {}
    fn on_char_logout(&mut self, users: &mut [UserSessionView], conn: usize) {
        self.logged_out.push(conn);
        users[conn].mode = USER_EMPTY;
    }
    fn on_save_user(&mut self, conn: usize, _export: i32) {
        self.saved.push(conn);
    }
    fn on_remove_trade(&mut self, users: &mut [UserSessionView], conn: usize) {
        self.removed_trade.push(conn);
        users[conn].trade_mode = 0;
    }
    fn on_flush_socket(&mut self, users: &mut [UserSessionView], conn: usize) -> bool {
        if self.flush_fail_conn == Some(conn) {
            return false;
        }
        users[conn].send_pos = 0;
        users[conn].sent_pos = 0;
        true
    }
    fn on_flush_db_socket(&mut self) {}
    fn on_start_log(&mut self, last_day: &mut i32) {
        *last_day = 99;
    }
    fn on_start_chat_log(&mut self, last_day: &mut i32) {
        *last_day = 99;
    }
    fn on_start_item_log(&mut self, last_day: &mut i32) {
        *last_day = 99;
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, _b_stack: bool) -> bool {
        self.put_items.push((conn, item.index));
        true
    }
    fn on_set_item_bonus(&mut self, item: &mut Item, lv: i32, _a: i32, _b: i32) {
        item.effects[0].effect = 2;
        item.effects[0].value = (10 + lv) as u8;
    }
    fn on_process_decay_item(&mut self) {
        self.decay_calls += 1;
    }
    fn on_castle_zakum_sec_timer(&mut self) {
        self.zakum_sec += 1;
    }
    fn on_castle_zakum_min_timer(&mut self) {
        self.zakum_min += 1;
    }
    fn on_regen_mob(&mut self, _conn: usize) {}
    fn on_process_affect(&mut self, _conn: usize) {}
    fn on_npc_movement_tick(&mut self, _initial: i32) {}
    fn on_mob_combat_tick(&mut self, _sec4: i32, _sec16: i32) {}
    fn on_save_guild_imposto(&mut self, _mob: &ServerMob, _name: &[u8]) -> bool {
        self.imposto_ok
    }
    fn on_tick_count(&mut self) -> u32 {
        self.tick_now
    }
}

struct TickRig {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    item_list: ItemList,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    world_state: WorldEventState,
    timer_state: SecTimerState,
    b_soa: BroadcastSoA,
    e_soa: WorldEventSoA,
    t_soa: SecTimerSoA,
    rng: W2Rng,
}

impl TickRig {
    fn new() -> Self {
        let _ = EffectTable::default();
        let mut items = ItemList::new();
        let mut e359 = ItemListEntry::default();
        e359.effects[0].effect = EF_KEYID as i16;
        e359.effects[0].value = 5;
        items.entries_mut()[359] = e359;
        let lang = LanguageTable::from_txt_bytes(b"18 _SD\tSD\n206 _CP\tChild pay\n");
        let tstate = SecTimerState {
            init_items: vec![InitItemEntry::default(); MAX_INITITEM],
            npc_gen: vec![NpcGenEntry::default(); 32],
            ..SecTimerState::default()
        };
        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights: HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_list: items,
            lang,
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged: [[0; MAX_GUILDZONE]; MAX_SERVER],
            world_state: WorldEventState {
                guild_zones: DEFAULT_GUILD_ZONES,
                num_server_in_group: 2,
                free_exp: 35,
                ..WorldEventState::default()
            },
            timer_state: tstate,
            b_soa: BroadcastSoA::with_capacity(MAX_USER),
            e_soa: WorldEventSoA::with_capacity(64),
            t_soa: SecTimerSoA::with_capacity(64, 32),
            rng: W2Rng::new(42),
        }
    }

    fn set_name(dst: &mut [u8], s: &[u8]) {
        dst.fill(0);
        let n = s.len().min(dst.len().saturating_sub(1));
        dst[..n].copy_from_slice(&s[..n]);
    }

    fn spawn_player(&mut self, i: usize, x: i32, y: i32, level: i16) {
        self.users[i].mode = USER_PLAY;
        self.users[i].sock_active = true;
        self.mobs[i].mode = MOB_USER;
        self.mobs[i].target_x = x;
        self.mobs[i].target_y = y;
        self.mobs[i].mob.base_score.level = level;
        self.mobs[i].mob.current_score.level = level;
        self.mobs[i].mob.current_score.max_hp = 5000;
        self.mobs[i].mob.current_score.hp = 500;
        self.mobs[i].mob.current_score.max_mp = 5000;
        self.mobs[i].mob.current_score.mp = 500;
        self.mobs[i].extra.class_master = CLASS_MASTER_MORTAL;
        Self::set_name(&mut self.users[i].account_name, format!("acc{i}").as_bytes());
        Self::set_name(&mut self.mobs[i].mob.mob_name, format!("Hero{i}").as_bytes());
        self.mob_grid.set(x, y, i as u16);
    }

    fn run<R>(&mut self, use_soa: bool, f: impl FnOnce(&mut SecTimerContext<'_, '_>) -> R) -> R {
        if use_soa {
            self.b_soa.sync_from_world(&self.users, &self.mobs[..MAX_USER]);
            self.e_soa.sync_from_mobs(&self.mobs);
            self.t_soa.sync_from_world(
                &self.users,
                &self.mobs,
                &self.timer_state.mob_merc,
                &self.timer_state.npc_gen,
            );
        }
        let mut wctx = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            item_list: &self.item_list,
            lang: &self.lang,
            guild_names: &mut self.guild_names,
            rejects: &mut self.rejects,
            guild_info: &mut self.guild_info,
            guild_war: &mut self.guild_war,
            guild_ally: &mut self.guild_ally,
            pista: &mut self.pista,
            charged_guild_list: &self.charged,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.world_state,
            broadcast_soa: use_soa.then_some(&mut self.b_soa),
            event_soa: use_soa.then_some(&mut self.e_soa),
            rng: &mut self.rng,
            use_soa,
        };
        let mut ctx = SecTimerContext {
            world: &mut wctx,
            state: &mut self.timer_state,
            soa: use_soa.then_some(&mut self.t_soa),
        };
        f(&mut ctx)
    }
}

fn time_at(wday: i32, hour: i32, min: i32, sec: i32, mday: i32, epoch_secs: i64) -> SecTimerTime {
    SecTimerTime {
        year: 2025,
        month: 2,
        mday,
        wday,
        hour,
        min,
        sec,
        epoch_secs,
    }
}

#[test]
fn apply_hp_mp_and_check_idle_branches() {
    let mut rig = TickRig::new();
    let mut sink = TickSink::new();
    rig.spawn_player(1, 2100, 2100, 100);
    rig.users[1].req_hp = 99_999;
    rig.users[1].req_mp = 99_999;

    rig.spawn_player(2, 2100, 2100, 100);
    rig.users[2].mode = USER_ACCEPT;
    rig.users[2].accept_sec = 0;

    rig.spawn_player(3, 2100, 2100, 100);
    rig.users[3].last_receive_time = -800;

    rig.spawn_player(4, 2100, 2100, 100);
    rig.users[4].last_receive_time = -2000;

    rig.timer_state.sec_counter = 100;
    rig.run(false, |ctx| {
        assert!(!apply_hp(ctx, MAX_USER));
        assert!(!apply_mp(ctx, MAX_USER));
        assert!(apply_hp(ctx, 1));
        assert_eq!(ctx.world.mobs[1].mob.current_score.hp, 2500);
        assert!(apply_mp(ctx, 1));
        assert_eq!(ctx.world.mobs[1].mob.current_score.mp, 2500);
        assert!(apply_hp(ctx, 1));
        assert!(apply_hp(ctx, 1)); // hits 5000
        assert!(!apply_hp(ctx, 1)); // already at req

        check_idle(ctx, &mut sink, MAX_USER);
        check_idle(ctx, &mut sink, 2);
        assert_eq!(ctx.world.users[2].mode, USER_EMPTY);
        check_idle(ctx, &mut sink, 3);
        assert_eq!(ctx.world.users[3].mode, USER_EMPTY);
        check_idle(ctx, &mut sink, 4);
        assert_eq!(ctx.world.mobs[4].mob.current_score.level, 100);
        assert_eq!(ctx.world.users[4].last_receive_time, 100);
        assert_eq!(ctx.world.users[4].mode, USER_EMPTY);
    });
    assert!(sink.logs.iter().any(|l| l.contains("login timeout")));
    assert!(sink.logs.iter().any(|l| l.contains("disconnect last:")));

    // USER_LOGIN + active login not expired branch
    rig.spawn_player(5, 2100, 2100, 100);
    rig.users[5].mode = USER_LOGIN;
    rig.users[5].accept_sec = 90;
    rig.users[5].last_receive_time = 90;
    rig.run(false, |ctx| {
        check_idle(ctx, &mut sink, 5);
        assert_eq!(ctx.world.users[5].mode, USER_LOGIN);
    });
}

#[test]
fn shutdown_billing_autosave_and_flush_fail() {
    let mut rig = TickRig::new();
    let mut sink = TickSink::new();
    rig.spawn_player(1, 2100, 2100, 100);
    rig.users[1].send_pos = 32;
    rig.users[1].unk_2728 = 1;
    rig.spawn_player(2, 1180, 200, 190); // Pesa A celestial >= 180
    rig.mobs[2].extra.class_master = CLASS_MASTER_CELESTIAL;
    rig.spawn_player(3, 1050, 300, 190);
    rig.mobs[3].extra.class_master = CLASS_MASTER_CELESTIAL_CS;
    rig.spawn_player(4, 1300, 300, 190);
    rig.mobs[4].extra.class_master = CLASS_MASTER_SCELESTIAL;

    // 1. ServerDown negative -> notice -> 120 timer -> disconnect -> loop quit
    rig.timer_state.server_down = -1;
    let now = time_at(3, 12, 1, 1, 1, 1_735_732_800);
    rig.run(false, |ctx| {
        process_sec_timer(ctx, &mut sink, now); // -1 -> 0 -> +1 -> 1 notice!
        assert_eq!(ctx.state.server_down, 0);
        process_sec_timer(ctx, &mut sink, now); // 0 -> 1
        assert_eq!(ctx.state.server_down, 1);
        process_sec_timer(ctx, &mut sink, now); // 1 -> notice + 2
        ctx.state.server_down = 119;
        process_sec_timer(ctx, &mut sink, now); // -> 120 sets timer
        assert_eq!(sink.timers_set.len(), 1);
        ctx.state.billing = 1;
        ctx.state.user_count = 1;
        for _ in 0..8 {
            if sink.loop_quits > 0 {
                break;
            }
            ctx.state.user_count = ctx.state.user_count.max(MAX_USER - 1);
            process_sec_timer(ctx, &mut sink, now);
        }
        assert!(sink.loop_quits >= 1);
    });

    // 2. Billing reconnect success & failure + child-pay logout + socket flush fail
    let mut rig2 = TickRig::new();
    let mut sink2 = TickSink::new();
    rig2.spawn_player(8, 1180, 200, 190);
    rig2.mobs[8].extra.class_master = CLASS_MASTER_CELESTIAL;
    rig2.users[8].send_pos = 20;
    sink2.flush_fail_conn = Some(8);
    rig2.spawn_player(16, 2100, 2100, 50);
    rig2.users[16].unk_2728 = 1;
    rig2.timer_state.billing = 2;
    rig2.timer_state.bill_counter = 1;
    rig2.timer_state.g_hour = 10;
    rig2.timer_state.sec_counter = 7; // next tick is 8 (% 8 == 0)
    rig2.timer_state.save_count = 16; // child-pay logs out 16, leaving 8 active to hit socket flush fail
    rig2.timer_state.db_sock_active = true;
    rig2.timer_state.db_sock_pending_send = true;
    sink2.bill_ret = 1;
    rig2.run(false, |ctx| {
        process_sec_timer(ctx, &mut sink2, now);
        assert!(!ctx.state.db_sock_pending_send);
    });
    assert!(sink2.closed.contains(&8));
    assert!(sink2.logged_out.contains(&16));

    // Reconnect fail resets billing = 0
    sink2.bill_ret = 0;
    rig2.timer_state.billing = 1;
    rig2.timer_state.bill_counter = 1;
    rig2.run(false, |ctx| {
        process_sec_timer(ctx, &mut sink2, now);
        assert_eq!(ctx.state.billing, 0);
    });
    assert!(sink2.logs.iter().any(|l| l.contains("Reconnect BILL Server")));
}

#[test]
fn rune_quest_portals_kefra_pesa_and_pista_events() {
    let mut rig = TickRig::new();
    let mut sink = TickSink::new();
    rig.spawn_player(1, 3428, 1196, 150);
    rig.spawn_player(2, 3380, 1176, 150);
    rig.mobs[1].party_list[0] = 2;
    rig.pista[5].party[0].leader_id = 1;
    rig.pista[5].party[0].leader_name = rig.mobs[1].mob.mob_name;
    rig.pista[5].party[0].mob_count = 0;

    // Without ticket 4032 -> no teleport even on every portal rule
    for rule in &BALROG_PORTALS {
        rig.mobs[1].target_x = rule.px;
        rig.mobs[1].target_y = rule.py;
        rig.run(false, |ctx| {
            process_rune_quest_portals(ctx, &mut sink, 1);
            process_rune_quest_portals(ctx, &mut sink, MAX_USER);
        });
        assert!(sink.teleports.is_empty());
    }

    // With ticket 4032 across all 10 portal rules + multiple rng outcomes
    for rule in &BALROG_PORTALS {
        rig.mobs[1].target_x = rule.px;
        rig.mobs[1].target_y = rule.py;
        for step in 0..4 {
            rig.mobs[1].mob.carry[step].index = 4032;
            rig.run(false, |ctx| process_rune_quest_portals(ctx, &mut sink, 1));
        }
    }
    assert!(sink.teleports.len() >= 10);
    assert!(sink.gen_mobs.contains(&5899));

    // Pista entry (min=0,20,40) + Kefra Tue 12:00 + Pesa Reset/Start + Pista exit + OOB partymember
    rig.spawn_player(3, 25 * 128 + 10, 13 * 128 + 10, 100);
    rig.spawn_player(4, 25 * 128 + 12, 13 * 128 + 12, 100);
    rig.spawn_player(5, 1180, 180, 100); // Pesa A
    rig.spawn_player(6, 1060, 290, 100); // Pesa M
    rig.spawn_player(7, 1300, 290, 100); // Pesa N
    rig.mobs[3].party_list[0] = 4;
    rig.mobs[3].party_list[1] = 2000; // OOB safe!
    for s in [0usize, 1, 2, 4] {
        rig.pista[s].party[0].leader_id = 3;
        rig.pista[s].party[0].leader_name = rig.mobs[3].mob.mob_name;
    }
    rig.pista[0].party[1].leader_id = 4;
    rig.pista[0].party[1].leader_name = rig.mobs[4].mob.mob_name;

    rig.run(false, |ctx| {
        // Tue 12:00:00 -> Kefra + Pista Entry
        process_scheduled_world_events(ctx, &mut sink, time_at(2, 12, 0, 0, 1, 1_735_646_400));
        assert_eq!(ctx.state.kefra_live, 0);
        // Pesa resets & starts
        for m in [4, 9, 14, 19, 24, 29, 34, 39, 44, 49, 54, 59] {
            process_scheduled_world_events(ctx, &mut sink, time_at(3, 12, m, 0, 1, 1_735_732_800));
        }
    });
    assert!(sink.gen_mobs.contains(&tmsrv_core::tables::KEFRA_BOSS));
    assert!(sink.logs.iter().any(|l| l.contains("nightmare_arcan clear")));
    assert!(sink.logs.iter().any(|l| l.contains("nigthmare_normal started")));

    // Pista exit for party[2] on room 1 (C++ Party[0] initial rune quirk) and room 3 party[0] + dead player
    rig.spawn_player(9, 3350, 1500, 100);
    rig.mobs[9].mob.current_score.hp = 0;
    rig.spawn_player(10, 3352, 1500, 100);
    rig.pista[1].party[0].leader_id = 3;
    rig.pista[1].party[2].leader_id = 9;
    rig.pista[1].party[2].leader_name = rig.mobs[9].mob.mob_name;
    rig.pista[1].party[2].mob_count = 50;
    rig.pista[3].party[0].leader_id = 10;
    rig.pista[3].party[0].leader_name = rig.mobs[10].mob.mob_name;
    rig.pista[3].party[0].mob_count = 20;
    let npc_idx = MAX_USER + 2;
    rig.mobs[npc_idx].mode = MOB_COMBAT;
    rig.mobs[npc_idx].target_x = 3400;
    rig.mobs[npc_idx].target_y = 1400;
    rig.mob_grid.set(3400, 1400, npc_idx as u16);

    rig.run(true, |ctx| {
        process_scheduled_world_events(ctx, &mut sink, time_at(3, 12, 15, 0, 1, 1_735_733_700));
        assert_eq!(ctx.world.mobs[9].mob.current_score.hp, 1);
    });
    assert!(sink.logs.iter().any(|l| l.contains("questRune complete +1 party3")));
    assert!(sink.logs.iter().any(|l| l.contains("questRune complete +3 party1")));
}

#[test]
fn sec_timer_water_carta_premium_br_kingdom_pista4_and_merc() {
    let mut rig = TickRig::new();
    let mut sink = TickSink::new();
    rig.spawn_player(1, 2400, 2100, 100); // Coveiro without QuestFlag=1 -> recall!
    rig.mobs[1].quest_flag = 0;
    rig.mobs[1].mob.equip[14].index = 3981; // expired costume (year 0)
    rig.mobs[1].mob.equip[12].index = 4155;
    rig.mobs[1].mob.equip[13].index = 3901;
    rig.mobs[1].mob.equip[13].effects[2].value = 1; // fairy
    rig.mobs[1].mob.carry[60].index = 3467; // expired XP stone

    // Player in Pista+4 hazard rect #0
    let hx = PISTA4_HAZARD_RECTS[0][0] + 2;
    let hy = PISTA4_HAZARD_RECTS[0][1] + 2;
    rig.spawn_player(2, hx, hy, 200);
    rig.mobs[2].leader = 0;

    rig.world_state.br_state = 2;
    rig.world_state.br_item = 1;
    rig.world_state.br_mod = 9;
    rig.timer_state.sec_counter = 1199; // tick -> 1200 (% 120, % 1200, % 12, % 6, % 5, % 4, % 20, % 2, 1200 % 16 == 0, MAX_USER % 8 == 0)
    rig.timer_state.water_clear1[0][1] = 1;
    rig.timer_state.water_clear1[0][8] = 1;
    rig.timer_state.mob_merc[0].generate_index = 610;
    rig.timer_state.mob_merc[0].renew_time = 10;
    rig.timer_state.mob_merc[0].reborn_time = 10;
    rig.timer_state.mob_merc[0].max_stock[0] = 7;

    let now = time_at(3, 12, 0, 0, 2, 1_735_819_200);
    for carta_s in 1..=4 {
        rig.timer_state.sec_counter = 1199;
        rig.timer_state.carta_time = 2;
        rig.timer_state.carta_sala = carta_s;
        rig.run(false, |ctx| process_sec_timer(ctx, &mut sink, now));
    }
    assert!(sink.logs.iter().any(|l| l.contains("premium item end")));
    assert!(sink.logs.iter().any(|l| l.contains("clear secretroom")));
    assert_eq!(rig.timer_state.mob_merc[0].stock, rig.timer_state.mob_merc[0].max_stock);
}

#[test]
fn min_timer_logs_newbie_castle_imposto_gates_mobs_and_weather() {
    let mut rig = TickRig::new();
    let mut sink = TickSink::new();
    rig.spawn_player(1, 2100, 2100, 100);
    rig.users[1].trade_mode = 1;
    rig.spawn_player(2, 2105, 2105, 100);
    rig.mobs[2].mob.mob_name[..4].copy_from_slice(b"Tax ");
    rig.timer_state.guild_imposto_id[0] = 2;

    rig.timer_state.dw_init_item = 18;
    rig.timer_state.init_items[17].pos_x = 2117;
    rig.timer_state.init_items[17].pos_y = 2100;
    rig.item_grid.set(2117, 2100, 17);
    rig.ground_items[17].item.index = 359;
    rig.ground_items[17].state = STATE_OPEN;
    rig.ground_items[17].delay = 0;

    rig.timer_state.npc_gen[10].minute_generate = 500;
    rig.timer_state.npc_gen[11].minute_generate = 1000;
    rig.timer_state.npc_gen[12].minute_generate = 2000;
    rig.timer_state.npc_gen[13].minute_generate = 3800;
    rig.timer_state.dungeon_event = 1;
    rig.timer_state.min_counter = 10;
    rig.timer_state.last_log_day = 99;
    rig.world_state.newbie_event_server = 1;
    rig.world_state.force_week_mode = 0;
    rig.timer_state.kingdom1_clear = 1;
    rig.timer_state.kingdom2_clear = 2;
    rig.timer_state.force_weather = 2;

    let now = time_at(3, 12, 0, 0, 2, 1_735_819_200);
    rig.run(true, |ctx| {
        process_min_timer(ctx, &mut sink, now);
        assert_eq!(ctx.world.ground_items[17].delay, 1);
        assert_eq!(ctx.state.kingdom1_clear, 2);
        assert_eq!(ctx.state.kingdom2_clear, 0);
        assert_eq!(ctx.state.current_weather, 2);
        ctx.state.force_weather = -1;
        // Ticks min_counter 11, 12, 13 -> closes gate 17, clears kingdom1, hits all 4 npc_gen brackets + DUNGEONEVENT
        for _ in 0..3 {
            process_min_timer(ctx, &mut sink, now);
        }
        assert_eq!(ctx.state.kingdom1_clear, 0);
    });
    assert!(sink.removed_trade.contains(&1));
    assert!(!sink.created_items.is_empty());

    // Imposto save failure triggers early return + fail log
    sink.imposto_ok = false;
    rig.run(false, |ctx| process_min_timer(ctx, &mut sink, now));
    assert!(sink.logs.iter().any(|l| l == "-system"));
}

#[test]
fn sec_timer_soa_merc_mp_only_and_short_npc_gen_edges() {
    let mut rig = TickRig::new();
    let mut sink = TickSink::new();
    rig.timer_state.npc_gen.clear(); // forces sum_gen_range end >= npc_gen.len()
    rig.spawn_player(1, 2100, 2100, 100);
    rig.mobs[1].mob.current_score.hp = 5000; // apply_hp = false
    rig.users[1].req_hp = 5000;
    rig.mobs[1].mob.current_score.mp = 100; // apply_mp = true -> send_set_hp_mp branch!
    rig.users[1].req_mp = 2000;
    rig.world_state.br_state = 2;
    rig.world_state.br_item = 1;
    rig.world_state.br_mod = 7; // < 9 branch
    rig.timer_state.sec_counter = 119; // -> 120 (% 12 == 0, % 20 == 0, % 2 == 0)
    rig.timer_state.mob_merc[0].generate_index = 610;
    rig.timer_state.mob_merc[0].renew_time = 10;
    rig.timer_state.mob_merc[0].reborn_time = 10;
    rig.timer_state.mob_merc[0].max_stock[0] = 9;
    let now = time_at(3, 12, 0, 0, 1, 1_735_732_800);
    rig.run(true, |ctx| process_sec_timer(ctx, &mut sink, now));
    assert_eq!(rig.timer_state.mob_merc[0].stock, rig.timer_state.mob_merc[0].max_stock);
    assert!(rig.mobs[1].mob.current_score.mp > 100);
}

#[test]
fn real_game_tree_slice11_smoke_parity() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice11GameData::load_game_tree(&tree).expect("load Slice 11 game tree");
    let (d_sc, c_sc) = run_workload_slice11(&data, 3, 1, false);
    let (d_soa, c_soa) = run_workload_slice11(&data, 3, 1, true);
    assert_eq!(d_sc, d_soa);
    assert_eq!(c_sc, c_soa);
    assert_eq!(d_sc[0], 0x0dd3_88c1_9175_520b);
}
