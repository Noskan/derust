//! Unit, branch-coverage, and Scalar==SoA parity tests for Slice 7 (`MobSpawnSystem`, `CWarTower`, `CCastleZakum`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use tmsrv_core::dispatch::{DispatchSink, DispatchWorld};
use tmsrv_core::entities::{GroundItem, MobPosSoA, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::npc_gen::NpcGenEntry;
use tmsrv_core::loaders::runtime_files::MobMercEntry;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::MsgAttack;
use tmsrv_core::packets::send_packets::{MSG_GUILD_INFO_SIZE, MSG_UPDATE_ITEM_SIZE, MsgUpdateItem, encode_guild_info};
use tmsrv_core::systems::affect_tick::{set_affect_world, set_tick_world};
use tmsrv_core::systems::castle_zakum::{
    castle_check_move, castle_in_room, castle_key_drop, castle_mob_killed, castle_open_gate, castle_process_min_timer,
    castle_process_sec_timer, parse_castle_quest_bytes, read_castle_quest_file,
};
use tmsrv_core::systems::sim_soa::SimTickSoA;
use tmsrv_core::systems::spawn::{
    create_mob, delete_generate_mob, delete_mob, get_empty_npc_mob, get_empty_npc_mob_scalar, rebuild_generator,
};
use tmsrv_core::systems::spawn_combat::{mob_attack, set_battle};
use tmsrv_core::systems::spawn_generate::generate_mob;
use tmsrv_core::systems::spawn_soa::{
    CastleZakumState, NpcGenRuntime, SpawnContext, SpawnSink, SpawnSoA, WarTowerState,
};
use tmsrv_core::systems::spawn_summon::generate_summon;
use tmsrv_core::systems::war_tower::{
    WarTowerTime, war_tower_generate_mob, war_tower_guild_process, war_tower_mob_killed, war_tower_tower_attack,
};
use tmsrv_core::tables::effects::{EF_KEYID, EF_MOUNTSANC, EF_QUEST};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::item_tables::RSV_BLOCK;
use tmsrv_core::tables::spawn_tables::{
    CASTLE_QUEST_POSITION, GTORRE, MAX_CASTLE_QUEST, MSG_GUILD_INFO_OPCODE, SUMMON_BONUS, get_summon_bonus,
};
use tmsrv_core::tables::spell::{Spell, SpellTable};
use tmsrv_core::tables::{
    MAX_GUILDZONE, MAX_NPCGENERATOR, MAX_SERVER, MAX_SUMMONLIST, MAX_USER, MOB_COMBAT, MOB_EMPTY, MOB_PEACE, MOB_USER,
    MSG_ATTACK_OPCODE, STATE_CLOSED, STATE_OPEN, USER_PLAY,
};
use tmsrv_core::workload_slice7::{Slice7GameData, run_workload_slice7};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct RecordingSpawnSink {
    pkts: Vec<(usize, Vec<u8>)>,
    db_pkts: Vec<Vec<u8>>,
    teleports: Vec<(usize, i32, i32)>,
    remove_party: Vec<usize>,
    clear_area: Vec<(i32, i32, i32, i32)>,
    put_items: Vec<(usize, i16, u8, u8)>,
    update_items: Vec<(usize, i32)>,
    mob_killed: Vec<(usize, usize)>,
    rejects: Vec<String>,
    logs: Vec<String>,
    templates: std::collections::HashMap<Vec<u8>, Mob>,
    fail_update: bool,
}

impl DispatchSink for RecordingSpawnSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        self.pkts.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _conn: usize) {}
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn < users.len() && conn < mobs.len() {
            users[conn].req_hp = users[conn].req_hp.max(0).max(mobs[conn].mob.current_score.hp);
        }
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn < users.len() && conn < mobs.len() {
            users[conn].req_mp = users[conn].req_mp.max(0).max(mobs[conn].mob.current_score.mp);
        }
    }
    fn on_set_circlet_sub_god(&mut self, _conn: usize) {}
    fn on_do_item_level(&mut self, _conn: usize) {}
    fn on_delete_mob(&mut self, _mob: usize, _reason: i32) {}
    fn on_generate_summon(&mut self, _conn: usize, _sid: i32, _it: &Item, _num: i32) {}
}

impl SpawnSink for RecordingSpawnSink {
    fn on_remove_party(&mut self, conn: usize) {
        self.remove_party.push(conn);
    }
    fn on_clear_area(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        self.clear_area.push((x1, y1, x2, y2));
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, _stack: bool) -> bool {
        self.put_items
            .push((conn, item.index, item.effects[0].effect, item.effects[0].value));
        true
    }
    fn on_update_item(&mut self, gate_id: usize, state: i32, height: &mut i32) -> i32 {
        self.update_items.push((gate_id, state));
        *height = 1;
        i32::from(!self.fail_update)
    }
    fn on_mob_killed(&mut self, target: usize, attacker: usize, _px: i32, _py: i32) {
        self.mob_killed.push((target, attacker));
    }
    fn on_tm_reject(&mut self, reason: &str) {
        self.rejects.push(reason.to_owned());
    }
    fn on_db_send_guild_info(&mut self, pkt: &[u8]) {
        self.db_pkts.push(pkt.to_vec());
    }
    fn on_log(&mut self, msg: &str) {
        self.logs.push(msg.to_owned());
    }
    fn on_read_mob_template(&mut self, mob_name: &[u8], _dir: &[u8]) -> Option<Mob> {
        let end = mob_name.iter().position(|&b| b == 0).unwrap_or(mob_name.len());
        self.templates.get(&mob_name[..end]).cloned()
    }
}

fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect::default(),
        ],
    }
}

fn set_cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}

struct TestEnv {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    items: ItemList,
    spells: SpellTable,
    attr: AttributeMap,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    gz: [(i32, i32, i32); MAX_GUILDZONE],
    cg: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    summons: [Mob; MAX_SUMMONLIST],
    npc_gen: Vec<NpcGenRuntime>,
    mob_merc: Vec<MobMercEntry>,
    guild_info: Vec<GuildInfo>,
    imposto: [usize; MAX_GUILDZONE],
    empty_cursor: usize,
    war_tower: WarTowerState,
    castle_zakum: CastleZakumState,
    mob_pos_soa: MobPosSoA,
    sim_soa: SimTickSoA,
    spawn_soa: SpawnSoA,
    rng: W2Rng,
}

impl TestEnv {
    fn new(mob_count: usize) -> Self {
        let lang = LanguageTable::from_txt_bytes(
            b"31 _NN_Cant_Create_More_Summons\tNo summons\n\
              33 _NN_Party_Full_Cant_Summon\tParty full\n\
              79 _NN_No_Key\tNo key\n\
              163 _SN_CastleQuest_Killed\t%s won\n\
              164 _NN_CastleQuest_Initialize\tReset\n\
              222 _SD_Zakum_Quest_by_S_N\tBy %s (%d)\n\
              273 _NN_Cant_get_more_than_2G\t2G cap\n\
              294 _DN_receive_D_gold\tGold %d\n\
              425 _DN_BASEWORSTART\tWar!\n\
              473 _NS_GETEXP\tExp %d\n\
              501 _DN_CHANNELWAR_BEGIN\tWar %d\n\
              536 _SS_BASEWORKILLTOWER\t%s (%s)\n",
        );
        let mobs = vec![ServerMob::default(); mob_count];
        let mut heights = HeightMap::new(2100, 1150, 560, 980);
        heights.cells_mut().fill(2);
        let mut spells = SpellTable::default();
        spells.as_mut_slice()[5] = Spell {
            affect_type: 5,
            tick_type: 20,
            aggressive: 1,
            affect_time: 10,
            affect_value: 2,
            tick_value: 3,
            ..Default::default()
        };
        let mut guild_names = GuildNameTable::new();
        guild_names.set_server_guild_name(0, 0, 12, b"Knights");
        let npc_gen = vec![
            NpcGenRuntime {
                entry: NpcGenEntry::default(),
                leader: Mob::default(),
                follower: Mob::default(),
            };
            MAX_NPCGENERATOR.min(1620)
        ];
        let mob_pos_soa = MobPosSoA::from_mobs(&mobs);
        let sim_soa = SimTickSoA::with_capacity(mob_count);
        let mut spawn_soa = SpawnSoA::with_capacity(mob_count);
        spawn_soa.sync_from_world(&mobs);
        Self {
            mobs,
            users: vec![UserSessionView::default(); MAX_USER],
            ground: vec![GroundItem::default(); 8],
            mob_grid: MobGrid::new(2100, 1150, 560, 980),
            item_grid: ItemGrid::new(2100, 1150, 560, 980),
            heights,
            items: ItemList::new(),
            spells,
            attr: AttributeMap::new(),
            lang,
            guild_names,
            rejects: TmRejects::new(),
            gz: std::array::from_fn(|z| (5, 0, 10 + z as i32)),
            cg: [[0; MAX_GUILDZONE]; MAX_SERVER],
            summons: std::array::from_fn(|_| Mob::default()),
            npc_gen,
            mob_merc: Vec::new(),
            guild_info: vec![GuildInfo::default(); 64],
            imposto: [0; MAX_GUILDZONE],
            empty_cursor: MAX_USER,
            war_tower: WarTowerState {
                newbie_event_server: 1,
                gtorre_hour: 20,
                ..WarTowerState::default()
            },
            castle_zakum: CastleZakumState::default(),
            mob_pos_soa,
            sim_soa,
            spawn_soa,
            rng: W2Rng::new(12345),
        }
    }

    fn run_ctx<F, R>(&mut self, use_soa: bool, f: F) -> R
    where
        F: FnOnce(&mut SpawnContext<'_, '_>) -> R,
    {
        let mut world = DispatchWorld {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            soa: None,
            item_list: &self.items,
            lang: &self.lang,
            guild_names: &self.guild_names,
            rejects: &mut self.rejects,
            guild_zones_tax_charge: &self.gz,
            charged_guild_list: &self.cg,
            guild_war: &[],
            guild_ally: &[],
            pista4_leaders: [0; 3],
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: 1000,
            now_secs: 2_000_000,
            server_index: 0,
            server_group: 0,
            br_state: 0,
            rvr_state: 0,
            castle_state: 0,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: 1,
        };
        let mut ctx = SpawnContext {
            world: &mut world,
            attr: &self.attr,
            spells: &self.spells,
            summon_table: &self.summons,
            npc_gen: &mut self.npc_gen,
            mob_merc: &self.mob_merc,
            guild_info: &mut self.guild_info,
            guild_imposto_id: &mut self.imposto,
            empty_mob_cursor: &mut self.empty_cursor,
            war_tower: &mut self.war_tower,
            castle_zakum: &mut self.castle_zakum,
            sec_counter: 2,
            br_state: 0,
            rvr_state: 0,
            mob_pos_soa: use_soa.then_some(&mut self.mob_pos_soa),
            sim_soa: use_soa.then_some(&mut self.sim_soa),
            spawn_soa: use_soa.then_some(&mut self.spawn_soa),
            rng: &mut self.rng,
        };
        f(&mut ctx)
    }
}

#[test]
fn test_wire_packets_zero_padding_and_tables() {
    let info = GuildInfo {
        fame: 320,
        clan: 7,
        citizen: 3,
        sub1: 11,
        sub2: 22,
        sub3: 33,
    };
    let gp = encode_guild_info(MSG_GUILD_INFO_OPCODE, 0, 999, 42, &info);
    assert_eq!(gp.len(), MSG_GUILD_INFO_SIZE);
    assert_eq!(gp[23], 0);
    assert_eq!(i16::from_le_bytes([gp[16], gp[17]]), 320);

    let up = MsgUpdateItem {
        opcode: 884,
        id: 2,
        tick: 777,
        item_id: 9,
        state: STATE_OPEN as i16,
        height: 4,
    };
    let raw = up.encode();
    assert_eq!(raw.len(), MSG_UPDATE_ITEM_SIZE);
    assert_eq!(raw[19], 0);
    assert_eq!(raw[18], 4);
    assert_eq!(get_summon_bonus(0).int_damage, SUMMON_BONUS[0].int_damage);
    assert_eq!(get_summon_bonus(99), Default::default());
    assert!(castle_in_room(CASTLE_QUEST_POSITION[1][0], CASTLE_QUEST_POSITION[1][1]));
    assert!(!castle_in_room(
        CASTLE_QUEST_POSITION[0][0],
        CASTLE_QUEST_POSITION[0][1]
    ));
}

#[test]
fn test_get_empty_npc_mob_scalar_and_soa_wrap_semantics() {
    let mut env = TestEnv::new(MAX_USER + 128);
    let small = vec![ServerMob::default(); 16];
    let mut c_small = 0usize;
    assert_eq!(get_empty_npc_mob_scalar(&small, &mut c_small), 0);

    env.mobs[MAX_USER..MAX_USER + 128]
        .iter_mut()
        .for_each(|m| m.mode = MOB_PEACE);
    env.mobs[MAX_USER].mode = MOB_EMPTY;
    env.mobs[MAX_USER + 5].mode = MOB_EMPTY;
    env.spawn_soa.sync_from_world(&env.mobs);

    let mut cur_scalar = MAX_USER + 20;
    let mut cur_soa = MAX_USER + 20;
    assert_eq!(get_empty_npc_mob_scalar(&env.mobs, &mut cur_scalar), MAX_USER + 5);
    assert_eq!(env.spawn_soa.find_empty_npc(env.mobs.len(), &mut cur_soa), MAX_USER + 5);
    assert_eq!(cur_scalar, cur_soa);

    // Exhausted pool returns 0 in both paths (note MAX_USER slot skipped on wrap matching C++ continue bug)
    env.mobs[MAX_USER + 5].mode = MOB_PEACE;
    env.spawn_soa.sync_from_world(&env.mobs);
    cur_scalar = MAX_USER + 120;
    cur_soa = MAX_USER + 120;
    assert_eq!(get_empty_npc_mob_scalar(&env.mobs, &mut cur_scalar), 0);
    assert_eq!(env.spawn_soa.find_empty_npc(env.mobs.len(), &mut cur_soa), 0);

    // reset_empty & set_gen_count coverage
    env.spawn_soa.reset_empty(MAX_USER + 128);
    env.spawn_soa.set_gen_count(10, 42);
    assert_eq!(env.spawn_soa.gen_current_num[10], 42);
}

#[test]
fn test_affect_tick_world_and_guards() {
    let mut env = TestEnv::new(MAX_USER + 10);
    env.mobs[MAX_USER + 1].mob.merchant = 1;
    env.mobs[2].mob.rsv = RSV_BLOCK;
    env.run_ctx(true, |ctx| {
        assert!(!set_affect_world(ctx.world, ctx.spells, None, None, 0, 5, 100, 10));
        assert!(!set_affect_world(
            ctx.world,
            ctx.spells,
            None,
            None,
            MAX_USER + 1,
            5,
            100,
            10
        ));
        assert!(!set_affect_world(ctx.world, ctx.spells, None, None, 2, 5, 100, 10));
        assert!(!set_tick_world(ctx.world, ctx.spells, None, None, 2, 5, 100, 10));
        assert!(set_affect_world(
            ctx.world,
            ctx.spells,
            ctx.mob_pos_soa.as_deref_mut(),
            ctx.sim_soa.as_deref_mut(),
            1,
            5,
            2_140_000_000,
            10,
        ));
        assert!(set_tick_world(
            ctx.world,
            ctx.spells,
            ctx.mob_pos_soa.as_deref_mut(),
            ctx.sim_soa.as_deref_mut(),
            1,
            5,
            600_000_000,
            10,
        ));
    });
}

#[test]
fn test_create_generate_delete_rebuild_and_summon() {
    let mut env = TestEnv::new(MAX_USER + 40);
    let mut sink = RecordingSpawnSink::default();

    let mut tpl = Mob::default();
    set_cstr(&mut tpl.mob_name, b"Boss_NPC@tag");
    tpl.base_score.level = 10;
    tpl.base_score.max_hp = 800;
    tpl.base_score.max_mp = 5;
    tpl.current_score = tpl.base_score;
    tpl.equip[0].index = 219;
    sink.templates.insert(b"Boss_NPC@tag".to_vec(), tpl.clone());

    env.npc_gen[0].entry.mode = MOB_PEACE;
    env.npc_gen[0].entry.min_group = 1;
    env.npc_gen[0].entry.max_group = 1;
    env.npc_gen[0].entry.max_num_mob = 10;
    env.npc_gen[0].entry.segment_list_x[0] = 2200;
    env.npc_gen[0].entry.segment_list_y[0] = 2000;
    env.npc_gen[0].entry.segment_range[0] = 1;
    env.npc_gen[0].leader = tpl.clone();
    env.npc_gen[0].follower = tpl.clone();
    env.npc_gen[0].entry.fight_action[0][..5].copy_from_slice(b"Roar!");

    env.users[1].mode = USER_PLAY;
    env.mobs[1].mode = MOB_USER;
    env.mobs[1].target_x = 2202;
    env.mobs[1].target_y = 2000;
    env.mobs[1].mob.equip[15] = mk_item(543, 0, 0, 0, 0);
    env.mobs[1].mob.current_score.hp = 1000;
    env.mobs[1].mob.current_score.max_hp = 1000;
    env.mobs[1].mob.current_score.level = 120;
    env.mob_grid.set(2202, 2000, 1);

    set_cstr(&mut env.summons[0].mob_name, b"Bear_1");
    env.summons[0].equip[0].index = 316;
    env.summons[0].base_score.max_hp = 300;
    env.summons[0].current_score.max_hp = 300;

    let mut sum_it = mk_item(2305, 80, 0, EF_MOUNTSANC, 50);
    env.run_ctx(true, |ctx| {
        assert_eq!(create_mob(ctx, &mut sink, b"Missing", 2200, 2000, b"npc", 0), 0);
        assert_eq!(create_mob(ctx, &mut sink, b"Boss_NPC@tag", 2204, 2000, b"npc", 1), 1);
        generate_mob(ctx, &mut sink, 0, 0, 0);
        assert_eq!(generate_summon(ctx, &mut sink, 1, 0, Some(&mut sum_it), 1), 1);
        assert_eq!(generate_summon(ctx, &mut sink, 1, 0, Some(&mut sum_it), 1), 0);
        rebuild_generator(ctx, &mut sink);
        delete_generate_mob(ctx, &mut sink, 0);
        delete_mob(ctx, &mut sink, 999_999, 1);
    });
    assert!(!sink.remove_party.is_empty());
}

#[test]
fn test_war_tower_and_castle_zakum_branches() {
    let parsed = parse_castle_quest_bytes(
        b"// comment\nfoo bar\n#0\nMOB_INITIAL: 10\nMOB_END: 11\nBOSS1: 12\nBOSS2: 13\n\
          COINPRIZE: 500\nEXPPRIZE_ARCH: 100\nEXPPRIZE_CELESTIAL: 200\nPARTYPRIZE: ON\n\
          QUESTTIME: 5\nPRIZE_0: 753 43 6 0 0 0 0\nBADKEY: 1\n",
    );
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].boss, [12, 13]);
    assert!(read_castle_quest_file(Path::new("/nonexistent/CastleQuest.txt")).is_empty());
    let overflow_txt = "#0\n".repeat(MAX_CASTLE_QUEST + 10);
    assert_eq!(
        parse_castle_quest_bytes(overflow_txt.as_bytes()).len(),
        MAX_CASTLE_QUEST
    );

    let mut env = TestEnv::new(MAX_USER + 40);
    let mut sink = RecordingSpawnSink::default();
    env.castle_zakum.quests = parsed;
    env.users[1].mode = USER_PLAY;
    env.users[2].mode = USER_PLAY;
    env.mobs[1].mode = MOB_USER;
    env.mobs[1].mob.guild = 12;
    env.mobs[1].party_list[0] = 2;
    env.mobs[1].mob.carry[0] = mk_item(773, EF_KEYID, 10, EF_QUEST, 0);
    env.mobs[2].mode = MOB_USER;
    env.mobs[2].extra.class_master = 3;
    env.mobs[2].mob.coin = 1_999_999_900; // hits > 2G cap branch on 500 prize

    env.ground[1].item = mk_item(772, EF_KEYID, 10, 0, 0);
    (env.ground[1].pos_x, env.ground[1].pos_y, env.ground[1].state) = (2225, 1210, STATE_CLOSED);
    env.npc_gen[GTORRE].entry.mode = MOB_PEACE;
    env.npc_gen[GTORRE].entry.segment_list_x[0] = 2490;
    env.npc_gen[GTORRE].entry.segment_list_y[0] = 1885;
    env.npc_gen[GTORRE].entry.max_num_mob = 4;
    env.npc_gen[GTORRE].leader.equip[0].index = 219;
    env.npc_gen[GTORRE].leader.base_score.max_hp = 5000;
    env.npc_gen[GTORRE].leader.current_score = env.npc_gen[GTORRE].leader.base_score;

    env.run_ctx(true, |ctx| {
        war_tower_guild_process(
            ctx,
            &mut sink,
            WarTowerTime {
                wday: 2,
                hour: 20,
                min: 3,
            },
        );
        war_tower_guild_process(
            ctx,
            &mut sink,
            WarTowerTime {
                wday: 2,
                hour: 20,
                min: 7,
            },
        );
        let tid = ctx
            .spawn_soa
            .as_deref()
            .and_then(|sp| sp.gtorre_slots.first().copied())
            .map(usize::from)
            .unwrap();
        assert!(war_tower_tower_attack(ctx, 1, tid));
        war_tower_mob_killed(ctx, &mut sink, tid, 1, 2490, 1885);
        assert!(!war_tower_tower_attack(ctx, 1, tid + 1));
        war_tower_generate_mob(ctx, 0, 0, 0, tid);
        war_tower_guild_process(
            ctx,
            &mut sink,
            WarTowerTime {
                wday: 2,
                hour: 20,
                min: 59,
            },
        );

        assert!(castle_open_gate(ctx, &mut sink, 1, 1, &MsgUpdateItem::default()));
        // Re-opening gate while active hits Quest_by_S_N branch
        ctx.world.mobs[1].mob.carry[0] = mk_item(773, EF_KEYID, 10, EF_QUEST, 0);
        assert!(castle_open_gate(ctx, &mut sink, 1, 1, &MsgUpdateItem::default()));
        // Missing key branch
        assert!(castle_open_gate(ctx, &mut sink, 2, 1, &MsgUpdateItem::default()));
        assert!(castle_check_move(ctx, &mut sink, 3, 2225, 1220));
        assert!(!castle_check_move(ctx, &mut sink, 1, 2225, 1220));

        let mut drop_key = mk_item(773, EF_KEYID, 12, 0, 0);
        assert!(!castle_key_drop(ctx, &mut sink, MAX_USER, 1, 2225, 1220, &mut drop_key));
        assert!(castle_key_drop(
            ctx,
            &mut sink,
            MAX_USER,
            1,
            2225,
            1220,
            &mut mk_item(1, 0, 0, 0, 0)
        ));

        let boss = get_empty_npc_mob(ctx);
        ctx.world.mobs[boss].mode = MOB_COMBAT;
        ctx.world.mobs[boss].generate_index = 12;
        ctx.sync_mob_slot(boss);
        castle_mob_killed(ctx, &mut sink, boss, 1, 2225, 1220);
        castle_process_min_timer(ctx, &mut sink);
        castle_process_min_timer(ctx, &mut sink);
        ctx.castle_zakum.time = 1;
        castle_process_sec_timer(ctx, &mut sink);
        castle_process_sec_timer(ctx, &mut sink);

        // Exercise MobAttack / SetBattle on dead/empty edges
        set_battle(ctx, &mut sink, 0, 1);
        let mut atk = MsgAttack {
            skill_index: 109,
            ..MsgAttack::default()
        };
        atk.dam[0].target_id = 1;
        mob_attack(ctx, &mut sink, MAX_USER + 1, &mut atk, MSG_ATTACK_OPCODE);
    });
    assert!(!sink.db_pkts.is_empty());
}

#[test]
fn test_workload_slice7_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    if !tree.exists() {
        return;
    }
    let data = Slice7GameData::load_game_tree(&tree).expect("load slice7 game tree");
    let (ds, cs) = run_workload_slice7(2, 1, &data, false);
    let (da, ca) = run_workload_slice7(2, 1, &data, true);
    assert_eq!(ds, da);
    assert_eq!(cs, ca);
}

#[test]
fn test_slice7_coverage_boost_all_edges() {
    use std::process::Command;

    // 1. CLI --slice7 happy & failure paths
    let bin = env!("CARGO_BIN_EXE_tmsrv-core-cli");
    let bad_missing = Command::new(bin).arg("--slice7").output().expect("cli");
    assert!(!bad_missing.status.success());
    let bad_path = Command::new(bin)
        .args(["--slice7", "/nonexistent_tree"])
        .output()
        .expect("cli");
    assert!(!bad_path.status.success());
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    if tree.exists() {
        let tree_s = tree.to_string_lossy();
        let ok = Command::new(bin)
            .args(["--slice7", "--soa", "--parity", &tree_s, "1", "1"])
            .output()
            .expect("cli ok");
        assert!(ok.status.success());
        assert!(String::from_utf8_lossy(&ok.stdout).contains("COMBINED "));
    }

    // 2. SpawnSoA::scan_rect_npcs (chunks + rem tail) + scalar clear_castle_npcs + scan fallback
    let mut env = TestEnv::new(MAX_USER + 1200);
    let mut sink = RecordingSpawnSink::default();
    for i in 0..9 {
        let m = MAX_USER + i;
        let x = 2180 + i as i32;
        let y = 1160 + (i as i32 % 3);
        env.mobs[m].mode = MOB_PEACE;
        env.mobs[m].generate_index = -1;
        (env.mobs[m].target_x, env.mobs[m].target_y) = (x, y);
        env.mob_grid.set(x, y, m as u16);
    }
    let mut found = Vec::new();
    SpawnSoA::scan_rect_npcs(&env.mob_grid, env.mobs.len(), 2180, 1160, 2190, 1165, &mut found);
    assert_eq!(found.len(), 9);
    // Scalar clear_castle_npcs
    env.run_ctx(false, |ctx| {
        ctx.sec_counter = 2;
        ctx.castle_zakum.time = 0;
        castle_process_sec_timer(ctx, &mut sink);
    });
    assert!(found.iter().all(|&(_, _, m)| env.mobs[m].mode == MOB_EMPTY));
    // Re-seed >= 1024 active_npcs to hit scan_rect_npcs fallback inside clear_castle_npcs
    for k in 0..1030 {
        let m = MAX_USER + k;
        env.mobs[m].mode = MOB_PEACE;
        env.mobs[m].generate_index = 2;
        if k < 3 {
            let (x, y) = (2181 + k as i32, 1161);
            (env.mobs[m].target_x, env.mobs[m].target_y) = (x, y);
            env.mob_grid.set(x, y, m as u16);
        }
    }
    env.spawn_soa.sync_from_world(&env.mobs);
    env.run_ctx(true, |ctx| {
        ctx.castle_zakum.clear = 2;
        castle_process_min_timer(ctx, &mut sink);
    });

    // 3. spawn_summon: full NPC / full party / out-of-view teleport / diff face / equip[15] variants / ID=28
    let mut env2 = TestEnv::new(MAX_USER + 32);
    let mut sink2 = RecordingSpawnSink::default();
    env2.users[1].mode = USER_PLAY;
    env2.mobs[1].mode = MOB_USER;
    env2.mobs[1].target_x = 2200;
    env2.mobs[1].target_y = 2000;
    env2.mobs[1].mob.current_score.level = 200;
    env2.mobs[1].mob.current_score.hp = 1000;
    env2.mobs[1].mob.current_score.max_hp = 1000;
    env2.mobs[1].mob.equip[15] = mk_item(544, 0, 0, 0, 0);
    set_cstr(&mut env2.summons[0].mob_name, b"Wolf");
    env2.summons[0].equip[0].index = 317;
    env2.summons[0].base_score.max_hp = 100;
    env2.summons[0].current_score.max_hp = 100;
    set_cstr(&mut env2.summons[1].mob_name, b"Tiger");
    env2.summons[1].equip[0].index = 318;
    env2.summons[1].base_score.max_hp = 100;
    env2.summons[1].current_score.max_hp = 100;
    set_cstr(&mut env2.summons[28].mob_name, b"Phenix");
    env2.summons[28].equip[0].index = 325;
    env2.summons[28].base_score.max_hp = 100;
    env2.summons[28].current_score.max_hp = 100;

    let mut huge_it = mk_item(2305, 255, 127, EF_MOUNTSANC, 120);
    env2.run_ctx(false, |ctx| {
        assert_eq!(generate_summon(ctx, &mut sink2, 999_999, 0, None, 1), 0);
        assert_eq!(generate_summon(ctx, &mut sink2, 1, -1, None, 1), 0);
        assert_eq!(generate_summon(ctx, &mut sink2, 1, 0, Some(&mut huge_it), 1), 1);
        // Different summon face already in party -> returns 0
        assert_eq!(generate_summon(ctx, &mut sink2, 1, 1, None, 1), 0);
        // Move existing summon out of view -> triggers teleport Action packet + sync
        let existing = ctx.world.mobs[1].party_list[0] as usize;
        ctx.world.mobs[existing].target_x = 2250;
        ctx.world.mobs[existing].target_y = 2050;
        assert_eq!(generate_summon(ctx, &mut sink2, 1, 0, Some(&mut huge_it), 1), 0);
    });
    // Full party branch + summon_id=28 + equip[15]=548
    let mut env3 = TestEnv::new(MAX_USER + 32);
    env3.users[1].mode = USER_PLAY;
    env3.mobs[1].mode = MOB_USER;
    env3.mobs[1].target_x = 2200;
    env3.mobs[1].target_y = 2000;
    env3.mobs[1].mob.equip[15] = mk_item(548, 0, 0, 0, 0);
    env3.summons[28].equip[0].index = 325;
    env3.summons[28].base_score.max_hp = 200;
    env3.summons[28].current_score.max_hp = 200;
    env3.mobs[1].party_list = [2; 12];
    env3.run_ctx(false, |ctx| {
        assert_eq!(generate_summon(ctx, &mut sink2, 1, 28, None, 1), 0);
        ctx.world.mobs[1].party_list = [0; 12];
        assert_eq!(generate_summon(ctx, &mut sink2, 1, 28, None, 1), 1);
        // Fill remaining NPC slots so get_empty_npc_mob returns 0
        for slot in &mut ctx.world.mobs[MAX_USER..] {
            slot.mode = MOB_PEACE;
        }
        assert_eq!(generate_summon(ctx, &mut sink2, 1, 28, None, 1), 0);
        assert_eq!(create_mob(ctx, &mut sink2, b"None", 2200, 2000, b"npc", 0), -1);
    });

    // 4. spawn_generate error branches + arena guard + br_state 220 + blocked grid + scalar rebuild
    let mut env4 = TestEnv::new(MAX_USER + 16);
    env4.users[1].mode = USER_PLAY;
    env4.mobs[1].mode = MOB_USER;
    env4.mobs[1].mob.equip[15] = mk_item(734, 0, 0, 0, 0);
    env4.mob_merc.push(MobMercEntry {
        generate_index: 5,
        ..MobMercEntry::default()
    });
    let mut t220 = Mob::default();
    t220.equip[0].index = 220;
    t220.mob_name[..3].copy_from_slice(b"M22");
    t220.base_score.max_hp = 100;
    t220.current_score = t220.base_score;
    env4.npc_gen[2].entry.minute_generate = 500;
    env4.npc_gen[2].entry.segment_list_x[0] = 5;
    env4.npc_gen[2].entry.segment_list_y[0] = 5; // segx - segy <= 0
    env4.npc_gen[3].entry.minute_generate = 500;
    env4.npc_gen[3].entry.segment_list_x[0] = 2000;
    env4.npc_gen[3].entry.segment_list_y[0] = 1900; // OOB reloc
    env4.npc_gen[4].entry.min_group = 3;
    env4.npc_gen[4].entry.max_group = 1; // qmob <= 0
    env4.npc_gen[4].entry.max_num_mob = 10;
    env4.npc_gen[4].entry.segment_list_x[0] = 2490;
    env4.npc_gen[4].entry.segment_list_y[0] = 1885; // non-219 arena block
    env4.npc_gen[5].entry.min_group = 1;
    env4.npc_gen[5].entry.max_group = 1;
    env4.npc_gen[5].entry.max_num_mob = 10;
    env4.npc_gen[5].entry.segment_list_x[0] = 2210;
    env4.npc_gen[5].entry.segment_list_y[0] = 2010;
    env4.npc_gen[5].leader = t220.clone();
    env4.npc_gen[5].follower = t220;
    env4.heights.cells_mut().fill(127); // block grid to trigger No empty mobgrid in create_mob / generate_mob
    sink2
        .templates
        .insert(b"GridBlk".to_vec(), env4.npc_gen[5].leader.clone());
    env4.run_ctx(false, |ctx| {
        ctx.br_state = 1;
        assert_eq!(create_mob(ctx, &mut sink2, b"GridBlk", 2210, 2010, b"npc", 0), -2);
        generate_mob(ctx, &mut sink2, 99_999, 0, 0);
        generate_mob(ctx, &mut sink2, 2, 0, 0);
        generate_mob(ctx, &mut sink2, 3, 0, 0);
        generate_mob(ctx, &mut sink2, 4, 0, 0);
        generate_mob(ctx, &mut sink2, 5, 2210, 2010);
        rebuild_generator(ctx, &mut sink2);
        delete_generate_mob(ctx, &mut sink2, 5);
    });

    // 5. castle_zakum + spawn_combat + war_tower extra error/edge branches
    assert_eq!(parse_castle_quest_bytes(b"preheader\n#1\nPRIZE_0: 1\n").len(), 1);
    env4.heights.cells_mut().fill(2);
    env4.castle_zakum.time = 10;
    env4.castle_zakum.level = 3;
    env4.mobs[1].mob.carry[0] = mk_item(773, EF_KEYID, 11, EF_QUEST, 1);
    env4.ground[2].item = mk_item(772, EF_KEYID, 11, 0, 0);
    env4.mobs[2].mode = MOB_USER;
    env4.mobs[2].mob.current_score.hp = 10;
    env4.mobs[2].mob.current_score.max_hp = 100;
    env4.mobs[2].mob.current_score.mp = 5;
    env4.mobs[2].mob.current_score.max_mp = 10;
    env4.mobs[2].affect[0] = Affect {
        kind: 18,
        level: 1,
        value: 0,
        time: 10,
    };
    env4.run_ctx(false, |ctx| {
        assert!(!castle_open_gate(ctx, &mut sink2, 1, 999, &MsgUpdateItem::default()));
        assert!(castle_open_gate(ctx, &mut sink2, 1, 2, &MsgUpdateItem::default()));
        castle_mob_killed(ctx, &mut sink2, 999_999, 1, 0, 0);
        war_tower_guild_process(
            ctx,
            &mut sink2,
            WarTowerTime {
                wday: 0,
                hour: 20,
                min: 3,
            },
        );
        mob_attack(ctx, &mut sink2, 999_999, &mut MsgAttack::default(), MSG_ATTACK_OPCODE);
        let mut atk = MsgAttack {
            skill_index: 33,
            ..MsgAttack::default()
        };
        atk.dam[0].target_id = 2;
        ctx.world.mobs[MAX_USER].mode = MOB_COMBAT;
        ctx.world.mobs[MAX_USER].mob.clan = 4;
        ctx.world.mobs[MAX_USER].mob.current_score.dex_stat = 50;
        mob_attack(ctx, &mut sink2, MAX_USER, &mut atk, MSG_ATTACK_OPCODE);
    });
}

#[test]
fn test_slice7_deep_simulation_branches() {
    use tmsrv_core::dispatch::BroadcastSoA;
    use tmsrv_core::tables::item_tables::RSV_CAST;

    let mut env = TestEnv::new(MAX_USER + 20);
    let mut sink = RecordingSpawnSink::default();

    // 1. spawn_generate: BR guild/equip copy (eq0=219, guild_level=9), merchant==6 impost, follower failures
    env.users[1].mode = USER_PLAY;
    env.mobs[1].mode = MOB_USER;
    env.mobs[1].mob.guild = 12;
    env.mobs[1].mob.guild_level = 9;
    env.mobs[1].mob.equip[15] = mk_item(543, 0, 0, 0, 0);

    let mut ldr = Mob::default();
    set_cstr(&mut ldr.mob_name, b"L219");
    ldr.equip[0].index = 219;
    ldr.base_score.level = 1;
    ldr.base_score.merchant = 6;
    ldr.base_score.max_hp = 500;
    ldr.current_score = ldr.base_score;
    env.npc_gen[0].entry.min_group = 1;
    env.npc_gen[0].entry.max_group = 1;
    env.npc_gen[0].entry.max_num_mob = 10;
    env.npc_gen[0].entry.segment_list_x[0] = 2230;
    env.npc_gen[0].entry.segment_list_y[0] = 2030;
    env.npc_gen[0].leader = ldr.clone();
    env.npc_gen[0].follower = ldr.clone();
    // Block all 3x3 around follower target while leaving leader cell (2230,2030) free?
    // Even simpler: prefill NPC pool except 1 slot so leader spawns and follower hits `err,no empty mob`!
    for m in &mut env.mobs[MAX_USER + 1..] {
        m.mode = MOB_PEACE;
    }
    let mut soa_b = BroadcastSoA::with_capacity(MAX_USER);
    {
        let mut world = DispatchWorld {
            mobs: &mut env.mobs,
            users: &mut env.users,
            ground_items: &mut env.ground,
            mob_grid: &mut env.mob_grid,
            item_grid: &mut env.item_grid,
            heights: &env.heights,
            soa: Some(&mut soa_b),
            item_list: &env.items,
            lang: &env.lang,
            guild_names: &env.guild_names,
            rejects: &mut env.rejects,
            guild_zones_tax_charge: &env.gz,
            charged_guild_list: &env.cg,
            guild_war: &[],
            guild_ally: &[],
            pista4_leaders: [0; 3],
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: 1000,
            now_secs: 2_000_000,
            server_index: 0,
            server_group: 0,
            br_state: 1,
            rvr_state: 0,
            castle_state: 0,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: 1,
        };
        let mut ctx = SpawnContext {
            world: &mut world,
            attr: &env.attr,
            spells: &env.spells,
            summon_table: &env.summons,
            npc_gen: &mut env.npc_gen,
            mob_merc: &env.mob_merc,
            guild_info: &mut env.guild_info,
            guild_imposto_id: &mut env.imposto,
            empty_mob_cursor: &mut env.empty_cursor,
            war_tower: &mut env.war_tower,
            castle_zakum: &mut env.castle_zakum,
            sec_counter: 2,
            br_state: 1,
            rvr_state: 0,
            mob_pos_soa: Some(&mut env.mob_pos_soa),
            sim_soa: Some(&mut env.sim_soa),
            spawn_soa: Some(&mut env.spawn_soa),
            rng: &mut env.rng,
        };
        generate_mob(&mut ctx, &mut sink, 0, 0, 0);
        // Also run clear_castle_npcs with spawn_soa=Some & mob_pos_soa=None
        ctx.mob_pos_soa = None;
        ctx.world.mobs[MAX_USER].target_x = 2185;
        ctx.world.mobs[MAX_USER].target_y = 1165;
        ctx.world.mob_grid.set(2185, 1165, MAX_USER as u16);
        ctx.castle_zakum.clear = 2;
        castle_process_min_timer(&mut ctx, &mut sink);
    }

    // 2. Follower grid failure: leave leader (2230,2030) free, block 3x3 ring around (2230,2030) for follower
    let mut env2 = TestEnv::new(MAX_USER + 10);
    env2.npc_gen[0].entry.min_group = 1;
    env2.npc_gen[0].entry.max_group = 1;
    env2.npc_gen[0].entry.max_num_mob = 10;
    env2.npc_gen[0].entry.segment_list_x[0] = 2230;
    env2.npc_gen[0].entry.segment_list_y[0] = 2030;
    env2.npc_gen[0].leader = ldr.clone();
    env2.npc_gen[0].follower = ldr;
    for y in 2027..=2035 {
        for x in 2227..=2235 {
            if (x, y) != (2230, 2030) {
                let (ox, oy, w) = (env2.heights.pos_x, env2.heights.pos_y, env2.heights.width);
                env2.heights.cells_mut()[((y - oy) * w + (x - ox)) as usize] = 127;
            }
        }
    }
    env2.run_ctx(false, |ctx| {
        generate_mob(ctx, &mut sink, 0, 0, 0);
    });

    // 3. spawn_summon: loop num=2 where 2nd iter fails empty NPC & grid fail + party leader forwarding
    let mut env3 = TestEnv::new(MAX_USER + 6);
    env3.users[1].mode = USER_PLAY;
    env3.mobs[1].mode = MOB_USER;
    (env3.mobs[1].target_x, env3.mobs[1].target_y) = (2200, 2000);
    env3.users[2].mode = USER_PLAY;
    env3.mobs[2].mode = MOB_USER;
    env3.mobs[2].leader = 1;
    (env3.mobs[2].target_x, env3.mobs[2].target_y) = (2200, 2000);
    env3.summons[0].base_score.max_hp = 100;
    env3.summons[0].current_score.max_hp = 100;
    // Leave only 1 NPC slot free (MAX_USER + 0) and block everything else -> 2nd iteration of num=2 hits NN_CANT_CREATE_MORE_SUMMONS!
    for m in &mut env3.mobs[MAX_USER + 1..] {
        m.mode = MOB_PEACE;
    }
    env3.run_ctx(false, |ctx| {
        assert_eq!(generate_summon(ctx, &mut sink, 2, 0, None, 2), 0);
        // Now free one slot and block height around (2200, 2000) -> hits line 219 find_empty_grid == false
        ctx.world.mobs[MAX_USER + 2].mode = MOB_EMPTY;
        ctx.world.mobs[2].leader = 1;
    });
    env3.heights.cells_mut().fill(127);
    env3.run_ctx(false, |ctx| {
        assert_eq!(generate_summon(ctx, &mut sink, 2, 0, None, 1), 0);
    });

    // 4. spawn_combat: eq13=1937 (sanc*=1000), link_mount_hp on target, affect_tick on target, party cleanup, skill 109 kill, RSV_CAST, learned_skill
    let mut env4 = TestEnv::new(MAX_USER + 10);
    env4.users[1].mode = USER_PLAY;
    env4.mobs[1].mode = MOB_USER;
    env4.mobs[1].target_x = 2200;
    env4.mobs[1].target_y = 2000;
    env4.mobs[1].mob.current_score.hp = 500;
    env4.mobs[1].mob.current_score.max_hp = 500;
    env4.mobs[1].mob.equip[13] = mk_item(1937, 0, 2, 0, 0);
    env4.mobs[1].mob.equip[14] = mk_item(2360, 1, 0, 0, 0); // mount absorb -> damage_now = 1
    env4.mobs[1].party_list[0] = (MAX_USER + 2) as i16; // dead party NPC slot cleaned by mob_attack
    env4.mobs[MAX_USER + 2].mode = MOB_PEACE;
    env4.mobs[MAX_USER + 2].mob.current_score.hp = 0;

    env4.mobs[MAX_USER].mode = MOB_COMBAT;
    env4.mobs[MAX_USER].target_x = 2201;
    env4.mobs[MAX_USER].target_y = 2000;
    env4.mobs[MAX_USER].mob.rsv = RSV_CAST;
    env4.mobs[MAX_USER].mob.learned_skill[0] = 0x0100_0000;
    env4.mobs[MAX_USER].mob.current_score.hp = 100;
    env4.mobs[MAX_USER].mob.current_score.max_hp = 100;
    env4.mobs[MAX_USER].mob.current_score.special[2] = 10;

    env4.mobs[MAX_USER + 1].mode = MOB_COMBAT;
    env4.mobs[MAX_USER + 1].mob.clan = 4; // summon target triggers link_mount_hp + exp = 0
    env4.mobs[MAX_USER + 1].mob.current_score.hp = 50;
    env4.mobs[MAX_USER + 1].mob.current_score.max_hp = 100;

    env4.mobs[MAX_USER + 3].mode = MOB_PEACE;
    env4.mobs[MAX_USER + 3].summoner = 1;
    env4.mobs[MAX_USER + 3].mob.clan = 4;
    (env4.mobs[MAX_USER + 3].target_x, env4.mobs[MAX_USER + 3].target_y) = (2200, 2000);
    env4.mobs[MAX_USER + 3].mob.current_score.level = 100;
    env4.mobs[1].mob.current_score.level = 100;

    env4.run_ctx(false, |ctx| {
        set_battle(ctx, &mut sink, MAX_USER, 1);
        set_battle(ctx, &mut sink, 100_000, 1);
        let mut atk = MsgAttack {
            skill_index: 5,
            ..MsgAttack::default()
        }; // triggers SetAffect/SetTick kind=1..3 & send_score!
        atk.dam[0].target_id = 1;
        atk.dam[0].damage = 2; // damage_now clamps to 1
        atk.dam[1].target_id = (MAX_USER + 1) as u16;
        mob_attack(ctx, &mut sink, MAX_USER, &mut atk, MSG_ATTACK_OPCODE);
        // Summon attacking another summon (target.clan == 4 -> exp=0)
        let mut atk_sum = MsgAttack {
            skill_index: 22,
            ..MsgAttack::default()
        };
        atk_sum.dam[0].target_id = (MAX_USER + 1) as u16;
        mob_attack(ctx, &mut sink, MAX_USER + 3, &mut atk_sum, MSG_ATTACK_OPCODE);
        // Skill 109 lethal hit (stay on 109 by rolling a fixed seed or testing direct damage<=0 after affect)
        let mut atk109 = MsgAttack {
            skill_index: 109,
            ..MsgAttack::default()
        };
        atk109.dam[0].target_id = 1;
        ctx.world.mobs[1].mob.current_score.hp = 1;
        mob_attack(ctx, &mut sink, MAX_USER, &mut atk109, MSG_ATTACK_OPCODE);

        // 5. WarTower & CastleZakum scalar + error branches
        assert!(!war_tower_tower_attack(ctx, 100_000, MAX_USER));
        assert!(war_tower_tower_attack(ctx, 1, MAX_USER));
        war_tower_mob_killed(ctx, &mut sink, 100_000, 1, 0, 0);
        war_tower_mob_killed(ctx, &mut sink, MAX_USER, 1, 0, 0);
        ctx.npc_gen[GTORRE].entry.mode = MOB_PEACE;
        ctx.npc_gen[GTORRE].entry.max_num_mob = 2;
        ctx.world.mobs[MAX_USER].generate_index = GTORRE as i32;
        ctx.world.mobs[MAX_USER].mob.guild = 12;
        ctx.war_tower.gtorre_state = 2;
        war_tower_guild_process(
            ctx,
            &mut sink,
            WarTowerTime {
                wday: 2,
                hour: 20,
                min: 59,
            },
        );

        // CastleZakum mob_killed with leader OOB -> fallback to conn, and party reward
        ctx.castle_zakum.quests = vec![tmsrv_core::systems::spawn_soa::CastleQuestEntry {
            boss: [99, 0],
            party_prize: true,
            ..Default::default()
        }];
        ctx.world.mobs[MAX_USER + 4].generate_index = 99;
        ctx.world.mobs[1].leader = 99_999;
        castle_mob_killed(ctx, &mut sink, MAX_USER + 4, 1, 0, 0);
        // Open gate mismatch quest_idx != level
        ctx.castle_zakum.level = 5;
        ctx.world.ground_items[1].item = mk_item(772, EF_KEYID, 11, 0, 0);
        ctx.world.mobs[1].mob.carry[0] = mk_item(773, EF_KEYID, 11, EF_QUEST, 2);
        assert!(castle_open_gate(ctx, &mut sink, 1, 1, &MsgUpdateItem::default()));
    });
}
