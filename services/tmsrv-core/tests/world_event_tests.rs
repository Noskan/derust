//! Comprehensive integration tests for Slice 10 `WorldEventSystem` modules (`world_*`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::builders::build_create_item;
use tmsrv_core::packets::send_packets::{
    MSG_ACCEPT_PARTY_SIZE, MSG_GUILD_ZONE_REPORT_SIZE, encode_accept_party, encode_guild_zone_report,
};
use tmsrv_core::systems::world_area::{
    do_recall, get_user_in_area, send_damage, send_damage_kingdom, send_damage_leader, summon_guild, summon_guild2,
    summon_server,
};
use tmsrv_core::systems::world_clear::{
    clear_area, clear_area_guild, clear_area_level, clear_area_quest, clear_area_teleport, clear_guild_pk_zone,
    clear_mapa, delete_mob_mapa,
};
use tmsrv_core::systems::world_doors::{
    delete_coloseum, finish_castle_war, generate_coloseum, set_arena_door, set_castle_door, set_coloseum_door,
    set_coloseum_door2,
};
use tmsrv_core::systems::world_event_state::{
    WorldEventContext, WorldEventSink, WorldEventSoA, WorldEventState, WorldEventTime,
};
use tmsrv_core::systems::world_guild::{challange, clear_challanger, decide_winner, guild_zone_report};
use tmsrv_core::systems::world_guild_process::guild_process;
use tmsrv_core::systems::world_ranking::{do_ranking, process_ranking};
use tmsrv_core::systems::world_social::{do_ally, do_deprivate, do_war, remove_party};
use tmsrv_core::tables::effects::{EF_KEYID, EffectTable};
use tmsrv_core::tables::item_list::{ItemList, ItemListEntry};
use tmsrv_core::tables::mob_killed_tables::{PistaRoom, RVRTORRE_1, RVRTORRE_2};
use tmsrv_core::tables::world_event_tables::{
    DEFAULT_GUILD_ZONES, MSG_ACCEPT_PARTY_OPCODE, MSG_GUILD_ZONE_REPORT_OPCODE, STATE_LOCKED,
};
use tmsrv_core::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER, NAME_LENGTH,
    STATE_CLOSED, STATE_OPEN, USER_PLAY,
};
use tmsrv_core::workload_slice10::{Slice10GameData, run_workload_slice10};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::HeightMap;

#[derive(Default)]
struct RecordingSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    teleports: Vec<(usize, i32, i32)>,
    great_tps: Vec<(usize, i32, i32)>,
    deletes: Vec<(usize, i32)>,
    gen_mobs: Vec<(i32, i32, i32)>,
    created_mobs: Vec<(Vec<u8>, i32, i32)>,
    created_items: Vec<(i32, i32, i16)>,
    client_msgs: Vec<(usize, Vec<u8>, i32)>,
    logs: Vec<Vec<u8>>,
    writes_chall: usize,
    writes_guild: usize,
    init_gn: usize,
    war_tower_ticks: usize,
}

impl DispatchSink for RecordingSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _conn: usize) {}
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < users.len() {
            users[conn].req_hp = mobs[conn].mob.current_score.hp;
        }
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < users.len() {
            users[conn].req_mp = mobs[conn].mob.current_score.mp;
        }
    }
    fn on_set_circlet_sub_god(&mut self, _conn: usize) {}
    fn on_do_item_level(&mut self, _conn: usize) {}
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deletes.push((mob, reason));
    }
    fn on_generate_summon(&mut self, _conn: usize, _summon_id: i32, _item: &Item, _num: i32) {}
}

impl WorldEventSink for RecordingSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.great_tps.push((mob, x, y));
    }
    fn on_generate_mob(&mut self, gen_idx: i32, pos_x: i32, pos_y: i32) {
        self.gen_mobs.push((gen_idx, pos_x, pos_y));
    }
    fn on_create_mob(&mut self, name: &[u8], pos_x: i32, pos_y: i32, _dir: &[u8], _kind: i32) {
        self.created_mobs.push((name.to_vec(), pos_x, pos_y));
    }
    fn on_update_world_item(&mut self, gi: &mut [GroundItem], gate: usize, st: i32, out_h: &mut i32) -> i32 {
        gi[gate].state = st;
        *out_h = 2;
        1
    }
    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, _rot: i32, _c: i32) -> i32 {
        self.created_items.push((x, y, item.index));
        1
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_packets.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, _tag: &str, _ip: u32) {
        self.logs.push(msg.as_bytes().to_vec());
    }
    fn on_user_log_bytes(&mut self, msg: &[u8], _tag: &str, _ip: u32) {
        self.logs.push(msg.to_vec());
    }
    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_srv: i32) {
        self.client_msgs.push((conn, msg.to_vec(), is_srv));
    }
    fn on_write_challanger(&mut self) {
        self.writes_chall += 1;
    }
    fn on_write_guild(&mut self) {
        self.writes_guild += 1;
    }
    fn on_initialize_guild_names(&mut self, gn: &mut GuildNameTable) {
        *gn = GuildNameTable::new();
        self.init_gn += 1;
    }
    fn on_war_tower_guild_process(&mut self, _time: WorldEventTime) {
        self.war_tower_ticks += 1;
    }
}

struct TestRig {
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
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    state: WorldEventState,
    broadcast_soa: BroadcastSoA,
    event_soa: WorldEventSoA,
    rng: W2Rng,
}

impl TestRig {
    fn new() -> Self {
        let mut items = ItemList::new();
        let mut e359 = ItemListEntry::default();
        e359.effects[0].effect = EF_KEYID as i16;
        e359.effects[0].value = 15;
        items.entries_mut()[359] = e359.clone();
        items.entries_mut()[420] = e359;
        items.entries_mut()[3145] = ItemListEntry::default();

        let lang_txt = b"\
24 _NN_gm\tOnly GM\n\
25 _NN_champ\tChamp\n\
30 _NN_chal\tChallenged\n\
91 _NN_nocon\tNot connected\n\
135 _N1\tN1\n136 _N2\tN2\n137 _N3\tN3\n138 _N4\tN4\n139 _N5\tN5\n140 _N6\tN6\n\
144 _NN_dgm\tGM only\n145 _NN_dk\tBy GM\n146 _NN_dq\tDisq\n148 _NN_dp\tDepriv\n\
173 _NN_ng\tNamed\n192 _DN_fame\tNeed %d\n194 _NN_bat\tDuel %s %s\n\
196 _SS_win\tWin %s %s\n197 _SS_drw\tDraw %s %s\n\
210 _SS_wd\tWD %s %s\n211 _SS_ws\tWS %s %s\n212 _SS_wc\tWC %s %s\n221 _SS_wdc\tWDC %s %s\n\
246 _BR1\tB1\n247 _BR2\tB2\n248 _BR3\tB3\n249 _BRR\tBR\n\
250 _BRR1\tR1\n251 _BRR2\tR2\n252 _BRR3\tR3\n265 _3V\t3V\n\
275 _C1\tC1 %d\n276 _C2\tC2 %d\n277 _C3\tC3 %d\n278 _C4\tC4 %d\n\
286 _AC\tAC %s %s\n287 _AD\tAD %s %s\n290 _GWR\t%s %s %d %d\n\
433 _KS\tKS\n434 _KE\tKE\n500 _KB\tKB %d %d\n514 _TW\tTown\n";

        let mut gn = GuildNameTable::new();
        for g in 1..=8usize {
            gn.set_server_guild_name(0, 0, g, format!("Guild{g}").as_bytes());
        }

        let st = WorldEventState {
            castle_server: 1,
            br_item: 412,
            guild_day: 3,
            week_mode: 0,
            colo_state: 0,
            guild_zones: DEFAULT_GUILD_ZONES,
            ..Default::default()
        };

        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights: HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_list: items,
            lang: LanguageTable::from_txt_bytes(lang_txt),
            guild_names: gn,
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            state: st,
            broadcast_soa: BroadcastSoA::with_capacity(MAX_USER),
            event_soa: WorldEventSoA::with_capacity(64),
            rng: W2Rng::new(99),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_player(&mut self, idx: usize, x: i32, y: i32, guild: u16, glv: u8, hp: i32, lvl: i16) {
        self.users[idx].mode = USER_PLAY;
        self.users[idx].sock_active = true;
        self.mobs[idx].mode = MOB_USER;
        self.mobs[idx].target_x = x;
        self.mobs[idx].target_y = y;
        self.mobs[idx].mob.guild = guild;
        self.mobs[idx].mob.guild_level = glv;
        self.mobs[idx].mob.current_score.hp = hp;
        self.mobs[idx].mob.current_score.max_hp = 2000;
        self.mobs[idx].mob.current_score.level = lvl;
        self.mobs[idx].extra.citizen = 1;
        self.mobs[idx].extra.class_master = CLASS_MASTER_MORTAL;
        self.mob_grid.set(x, y, idx as u16);
    }

    fn run<R>(&mut self, use_soa: bool, f: impl FnOnce(&mut WorldEventContext<'_>) -> R) -> R {
        if use_soa {
            self.broadcast_soa.sync_from_world(&self.users, &self.mobs[..MAX_USER]);
            self.event_soa.sync_from_mobs(&self.mobs);
        }
        let mut ctx = WorldEventContext {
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
            charged_guild_list: &self.charged_guild_list,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.state,
            broadcast_soa: use_soa.then_some(&mut self.broadcast_soa),
            event_soa: use_soa.then_some(&mut self.event_soa),
            rng: &mut self.rng,
            use_soa,
        };
        f(&mut ctx)
    }
}

#[test]
fn wire_packets_and_item_banner_layout() {
    let rep = encode_guild_zone_report(MSG_GUILD_ZONE_REPORT_OPCODE, 2, 999, &[1, 2, 3, 4, 5]);
    assert_eq!(rep.len(), MSG_GUILD_ZONE_REPORT_SIZE);
    assert_eq!(i32::from_le_bytes(rep[12..16].try_into().unwrap()), 1);
    assert_eq!(i32::from_le_bytes(rep[28..32].try_into().unwrap()), 5);

    let ap = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 777, 15, b"HeroLeader\0");
    assert_eq!(ap.len(), MSG_ACCEPT_PARTY_SIZE);
    assert_eq!(i16::from_le_bytes(ap[12..14].try_into().unwrap()), 15);
    assert_eq!(&ap[14..24], b"HeroLeader");

    let mut gi = vec![GroundItem::default(); 2];
    gi[1].item.index = 3145;
    gi[1].pos_x = 2100;
    gi[1].pos_y = 2100;
    gi[1].state = STATE_OPEN;
    let built = build_create_item(&gi, 1, &[(2, 55); MAX_GUILDZONE], 1);
    assert_eq!(built.item.index, 3147);
    assert_eq!(built.state, STATE_CLOSED as u8);
}

#[test]
fn challange_guards_and_decide_winner_transitions() {
    let mut rig = TestRig::new();
    let mut sink = RecordingSink::default();
    let npc = MAX_USER + 5;
    rig.mobs[npc].mode = MOB_COMBAT;
    rig.mobs[npc].mob.base_score.level = 0;

    // OOB guards & invalid zone
    rig.run(false, |ctx| {
        assert_eq!(challange(ctx, &mut sink, MAX_USER, npc, 0), 0);
        ctx.mobs[npc].mob.base_score.level = 4;
        assert_eq!(challange(ctx, &mut sink, 1, npc, 0), 0);
        ctx.mobs[npc].mob.base_score.level = 0;
        ctx.mobs[1].mob.guild_level = 1;
        assert_eq!(challange(ctx, &mut sink, 1, npc, 0), 0);
    });

    rig.spawn_player(1, 200, 220, 1, 9, 1000, 200);
    rig.spawn_player(2, 210, 220, 2, 9, 1000, 200);
    rig.mobs[2].extra.class_master = CLASS_MASTER_ARCH;
    rig.state.guild_zones[0].charge_guild = 1;

    rig.run(true, |ctx| {
        assert_eq!(challange(ctx, &mut sink, 1, npc, 0), 0); // champion cannot challenge
        ctx.mobs[2].extra.citizen = 2;
        assert_eq!(challange(ctx, &mut sink, 2, npc, 0), 0); // another townspeople
        ctx.mobs[2].extra.citizen = 1;
        ctx.mobs[2].mob.guild = 9; // unnamed
        assert_eq!(challange(ctx, &mut sink, 2, npc, 0), 0);
        ctx.mobs[2].mob.guild = 2;
        assert_eq!(challange(ctx, &mut sink, 2, npc, 0), 0); // fame < 100
        ctx.guild_info[2].fame = 250;
        assert_eq!(challange(ctx, &mut sink, 2, npc, 0), 1);
        assert_eq!(ctx.state.guild_zones[0].challange_guild, 2);
        // Zone 0..3 unified takeover
        for z in 0..=3 {
            ctx.state.guild_zones[z].charge_guild = 1;
            ctx.state.guild_zones[z].challange_guild = 2;
        }
        ctx.mobs[2].target_x = 10; // move challenger outside arena so champion wins zones 0..2
        decide_winner(ctx, &mut sink);
        assert_eq!(ctx.state.guild_zones[4].charge_guild, 1);
        clear_challanger(ctx);
        assert_eq!(ctx.state.guild_zones[0].challange_guild, 0);
        guild_zone_report(ctx, &mut sink);
    });
    assert!(!sink.db_packets.is_empty());
}

#[test]
fn social_remove_party_war_ally_and_deprivate() {
    let mut rig = TestRig::new();
    let mut sink = RecordingSink::default();
    rig.spawn_player(1, 2100, 2100, 1, 9, 1000, 100);
    rig.spawn_player(2, 2101, 2100, 1, 6, 1000, 100);
    rig.spawn_player(3, 2102, 2100, 1, 1, 1000, 100);
    rig.spawn_player(4, 2103, 2100, 2, 9, 1000, 100);
    let summon = MAX_USER + 1;
    rig.mobs[summon].mode = MOB_COMBAT;
    rig.mobs[summon].summoner = 2;
    rig.mobs[summon].target_x = 2105;
    rig.mobs[summon].target_y = 2105;

    rig.mobs[1].party_list[0] = 2;
    rig.mobs[1].party_list[1] = 3;
    rig.mobs[1].party_list[2] = summon as i16;
    rig.mobs[2].leader = 1;
    rig.mobs[3].leader = 1;
    rig.mobs[summon].leader = 1;
    rig.pista[4].party[0].leader_id = 1;

    rig.guild_info[1].sub2 = 7;

    rig.run(false, |ctx| {
        remove_party(ctx, &mut sink, MAX_MOB); // OOB
        ctx.mobs[1].leader = -1;
        remove_party(ctx, &mut sink, 1); // bad leader
        ctx.mobs[1].leader = 0;
        remove_party(ctx, &mut sink, 2); // member leaves + summon delete
        remove_party(ctx, &mut sink, 1); // leader dissolves/transfers
        assert_eq!(ctx.pista[4].party[0].leader_id, 3);

        // Wrong leader mode
        ctx.mobs[3].leader = 99;
        ctx.users[99].mode = 0;
        remove_party(ctx, &mut sink, 3);
        assert_eq!(ctx.mobs[3].leader, 0);

        // DoWar + DoAlly guards & full declare/start/cancel
        do_war(ctx, &mut sink, 0, 1);
        do_war(ctx, &mut sink, 1, 2);
        do_war(ctx, &mut sink, 1, 3); // already in war err
        do_war(ctx, &mut sink, 2, 1); // start
        do_war(ctx, &mut sink, 1, 0); // cancel mutual
        do_war(ctx, &mut sink, 2, 3);
        do_war(ctx, &mut sink, 2, 0); // cancel one-sided

        do_ally(ctx, &mut sink, 0, 1);
        do_ally(ctx, &mut sink, 1, 2);
        do_ally(ctx, &mut sink, 1, 0); // cancels existing ally

        // DoDeprivate guards & sub2 demotion
        do_deprivate(ctx, &mut sink, 0, 2);
        do_deprivate(ctx, &mut sink, 1, MAX_USER);
        do_deprivate(ctx, &mut sink, 2, 1); // lower rank
        do_deprivate(ctx, &mut sink, 1, 4); // diff guild
        ctx.mobs[2].mob.guild_level = 6;
        ctx.mobs[3].mob.guild_level = 6;
        ctx.mobs[1].mob.guild_level = 7;
        do_deprivate(ctx, &mut sink, 1, 2); // subleader cannot deprivate rank >= 6
        ctx.mobs[1].mob.guild_level = 9;
        do_deprivate(ctx, &mut sink, 1, 2);
        assert_eq!(ctx.guild_info[1].sub2, 0);
        assert_eq!(ctx.mobs[2].mob.guild, 0);
    });
}

#[test]
fn area_clear_doors_guild_process_and_ranking_full_coverage() {
    let mut rig = TestRig::new();
    let mut sink = RecordingSink::default();
    for k in 1..=32usize {
        rig.spawn_player(k, 2100 + (k as i32 % 4), 2100, 1, 1, 500, 30);
    }
    rig.mobs[20].mob.current_score.hp = 0;
    rig.mobs[20].target_x = 2060;
    rig.mobs[20].target_y = 2060;
    rig.spawn_player(35, 160, 4030, 2, 1, 1000, 150);
    rig.spawn_player(36, 162, 4032, 3, 1, 1000, 150);
    rig.spawn_player(37, 2620, 1720, 2, 1, 1000, 150);
    rig.mobs[37].leader = 35;

    for g in 12..=39usize {
        rig.ground_items[g].mode = 2;
        rig.ground_items[g].item.index = 359;
        rig.ground_items[g].state = STATE_OPEN;
        rig.ground_items[g].pos_x = 2100 + g as i32;
        rig.ground_items[g].pos_y = 2100;
    }

    let twr = MAX_USER + 10;
    rig.mobs[twr].mode = MOB_COMBAT;
    rig.mobs[twr].generate_index = RVRTORRE_1;
    let guard = MAX_USER + 11;
    rig.mobs[guard].mode = MOB_COMBAT;
    rig.mobs[guard].mob.equip[0].index = 219;

    rig.run(true, |ctx| {
        let mut out_name = [0u8; NAME_LENGTH];
        assert!(get_user_in_area(ctx, 2095, 2095, 2110, 2110, &mut out_name) > 0);
        summon_guild(ctx, &mut sink, 1, 2200, 2200, 46, 0);
        summon_guild2(ctx, &mut sink, 0, 2200, 2200, 10, 0);
        summon_server(ctx, &mut sink, 2100, 2100);
        do_recall(ctx, &mut sink, MAX_USER);

        clear_area_quest(ctx, &mut sink, 2095, 2095, 2105, 2105);
        clear_area(ctx, &mut sink, 2095, 2095, 2105, 2105);
        clear_area_level(ctx, &mut sink, (2095, 2095, 2105, 2105), (1, 100));
        clear_area_guild(ctx, &mut sink, 2095, 2095, 2105, 2105, 99);
        clear_area_teleport(ctx, &mut sink, (2095, 2095, 2105, 2105), (2500, 1700));
        clear_guild_pk_zone(ctx, &mut sink);
        clear_mapa(ctx, &mut sink, 16, 16);
        delete_mob_mapa(ctx, &mut sink, 16, 16);

        set_coloseum_door(ctx, &mut sink, STATE_LOCKED);
        set_coloseum_door2(ctx, &mut sink, STATE_LOCKED);
        set_arena_door(ctx, &mut sink, STATE_OPEN);
        set_castle_door(ctx, &mut sink, STATE_LOCKED); // triggers GATE create_mob for EF_KEYID=15
        finish_castle_war(ctx, &mut sink);
        generate_coloseum(ctx, &mut sink, 1);
        delete_coloseum(ctx, &mut sink);

        // Exercise full GuildProcess state machines including RvR and WeekMode 0..5
        ctx.state.rvr_on = true;
        ctx.state.newbie_event_server = 1;
        for t in [
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 3,
                min: 0,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 3,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 4,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 5,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 7,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 9,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 11,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 13,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 15,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 25,
            },
            WorldEventTime {
                mday: 1,
                wday: 2,
                hour: 20,
                min: 54,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 20,
                min: 55,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 19,
                min: 20,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 19,
                min: 25,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 19,
                min: 33,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 19,
                min: 45,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 22,
                min: 2,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 22,
                min: 5,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 22,
                min: 29,
            },
            WorldEventTime {
                mday: 1,
                wday: 3,
                hour: 22,
                min: 34,
            },
        ] {
            guild_process(ctx, &mut sink, t);
        }
        assert_eq!(ctx.state.rvr_state, 0);

        send_damage(ctx, &mut sink, 130, 4000, 196, 4085);
        send_damage_kingdom(ctx, &mut sink, 130, 4000, 196, 4085, 7);
        send_damage_leader(ctx, &mut sink, 130, 4000, 196, 4085);

        // Ranking paths: 1v1 + guild draw & win
        do_ranking(ctx, &mut sink, 0, 35, 36);
        ctx.state.ranking_time = 2;
        process_ranking(ctx, &mut sink);
        ctx.state.ranking_time = 1;
        process_ranking(ctx, &mut sink); // 35 vs 36 -> draw/win

        do_ranking(ctx, &mut sink, 1, 35, 36);
        do_ranking(ctx, &mut sink, 2, 35, 36);
        do_ranking(ctx, &mut sink, 3, 35, 36);
    });
    assert!(sink.created_mobs.iter().any(|(n, _, _)| n == b"GATE"));
    assert!(sink.gen_mobs.iter().any(|&(g, _, _)| g == RVRTORRE_2));
    assert!(sink.war_tower_ticks > 0);
}

#[test]
fn real_game_tree_slice10_smoke_scalar_eq_soa() {
    let tree = Path::new("../../build/linux/game-tree");
    let data = Slice10GameData::load_game_tree(tree).expect("load Slice 10 game-tree");
    let (d_sc, c_sc) = run_workload_slice10(&data, 3, 1, false);
    let (d_so, c_so) = run_workload_slice10(&data, 3, 1, true);
    assert_eq!(d_sc.len(), 3);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
    assert_ne!(c_sc, 0);
    let _ = EffectTable::default();
}
