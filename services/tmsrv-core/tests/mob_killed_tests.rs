//! Unit, branch-coverage, safety-guard, and Scalar==SoA parity tests for Slice 8 (`MobKilled*`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};
use tmsrv_core::dispatch::{DispatchSink, DispatchWorld};
use tmsrv_core::entities::{
    GroundItem, ServerMob, UserSessionView, get_cur_kill, get_pk_point, get_tot_kill, set_pk_point,
};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::npc_gen::NpcGenEntry;
use tmsrv_core::loaders::runtime_files::MobMercEntry;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::send_packets::{MSG_UPDATE_EXP_RANKING_SIZE, RankingWire, encode_update_exp_ranking};
use tmsrv_core::systems::mob_killed::mob_killed;
use tmsrv_core::systems::mob_killed_drops::process_mob_killed_drops;
use tmsrv_core::systems::mob_killed_exp::process_mob_killed_exp;
use tmsrv_core::systems::mob_killed_pvp::process_mob_killed_pvp;
use tmsrv_core::systems::mob_killed_state::{
    EventDropConfig, MobKilledContext, MobKilledSink, MobKilledWorldState, decrement_fairy_sanc,
};
use tmsrv_core::systems::spawn_soa::{
    CastleZakumState, NpcGenRuntime, SpawnContext, SpawnSink, SpawnSoA, WarTowerState,
};
use tmsrv_core::tables::effects::{EF_KEYID, EF_SANC, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::*;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    KEFRA_BOSS, MAX_GUILDZONE, MAX_ITEM, MAX_LEVEL, MAX_MOB, MAX_SERVER, MAX_SUMMONLIST, MAX_USER, MOB_COMBAT,
    MOB_EMPTY, MOB_USER, RUNEQUEST_LV6_MOB_BOSS, RUNEQUEST_LV6_MOB_INITIAL, STATE_CLOSED, USER_PLAY,
};
use tmsrv_core::workload_slice8::{Slice8GameData, run_workload_slice8};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct RecordingMobKilledSink {
    pkts: Vec<(usize, Vec<u8>)>,
    db_pkts: Vec<Vec<u8>>,
    teleports: Vec<(usize, i32, i32)>,
    clear_area: Vec<(i32, i32, i32, i32)>,
    clear_teleport: Vec<(i32, i32, i32, i32, i32, i32)>,
    recalls: Vec<usize>,
    write_cfg: usize,
    put_items: Vec<(usize, i16, u8, u8)>,
    create_items: Vec<(i32, i32, i16)>,
    logs: Vec<String>,
    user_logs: Vec<(String, String, u32)>,
}

impl DispatchSink for RecordingMobKilledSink {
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

impl SpawnSink for RecordingMobKilledSink {
    fn on_remove_party(&mut self, _conn: usize) {}
    fn on_clear_area(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        self.clear_area.push((x1, y1, x2, y2));
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, _stack: bool) -> bool {
        self.put_items
            .push((conn, item.index, item.effects[0].effect, item.effects[0].value));
        true
    }
    fn on_update_item(&mut self, _gate_id: usize, _state: i32, height: &mut i32) -> i32 {
        *height = 1;
        1
    }
    fn on_mob_killed(&mut self, _target: usize, _attacker: usize, _px: i32, _py: i32) {}
    fn on_tm_reject(&mut self, _reason: &str) {}
    fn on_db_send_guild_info(&mut self, pkt: &[u8]) {
        self.db_pkts.push(pkt.to_vec());
    }
    fn on_log(&mut self, msg: &str) {
        self.logs.push(msg.to_owned());
    }
    fn on_read_mob_template(&mut self, _mob_name: &[u8], _dir: &[u8]) -> Option<Mob> {
        None
    }
}

impl MobKilledSink for RecordingMobKilledSink {
    fn on_set_item_bonus(&mut self, item: &mut Item, level: i32, a3: i32, drop_bonus: i32) {
        item.effects[0].effect = 1;
        item.effects[0].value = ((level + drop_bonus + a3) & 0x7F) as u8;
    }
    fn on_create_item(&mut self, x: i32, y: i32, item: &Item, _rotate: i32, _create: i32) -> i32 {
        self.create_items.push((x, y, item.index));
        1
    }
    fn on_do_recall(&mut self, conn: usize) {
        self.recalls.push(conn);
    }
    fn on_clear_area_teleport(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, tx: i32, ty: i32) {
        self.clear_teleport.push((x1, y1, x2, y2, tx, ty));
    }
    fn on_write_game_config(&mut self) {
        self.write_cfg += 1;
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_pkts.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        self.user_logs.push((msg.to_owned(), user_tag.to_owned(), ip));
    }
}

fn item(index: i16, e0: u8, v0: u8) -> Item {
    Item::new(
        index,
        [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    )
}

fn cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}

struct TestEnv {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    attr: AttributeMap,
    spells: SpellTable,
    items: ItemList,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_zones: [(i32, i32, i32); MAX_GUILDZONE],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    summon_table: Vec<Mob>,
    summon_max_hp: Vec<i32>,
    npc_gen: Vec<NpcGenRuntime>,
    mob_merc: Vec<MobMercEntry>,
    guild_info: Vec<GuildInfo>,
    imposto: [usize; MAX_GUILDZONE],
    cursor: usize,
    wt: WarTowerState,
    cz: CastleZakumState,
    state: MobKilledWorldState,
    rng: W2Rng,
    spawn_soa: Option<SpawnSoA>,
    br_state: i32,
    rvr_state: i32,
    castle_state: i32,
    newbie_event_server: i32,
}

impl TestEnv {
    fn new(use_soa: bool) -> Self {
        let effs = EffectTable::parse_header("#define EF_POS 17\n");
        let mut items = ItemList::new();
        items.apply_csv(
            "412,Item412,1.0,0.0.0.0.0,0,0,0,0,0\n\
             413,Item413,1.0,200.0.0.0.0,0,0,2,0,0,EF_POS,2\n\
             419,Item419,1.0,0.0.0.0.0,0,0,0,0,0\n\
             420,Item420,1.0,0.0.0.0.0,0,0,0,0,0\n\
             773,Item773,1.0,0.0.0.0.0,0,0,0,0,0\n",
            &effs,
        );
        let lang = LanguageTable::from_txt_bytes(
            b"4 NN_Watch\tTerra Ok\n\
            53 NN_Lvl\tLvl Up\n\
            141 NN_NoLoss20\tNo exp loss\n\
            142 DN_Lose\tLose %d exp\n\
            143 NN_Arena\tArena\n\
            175 SSD_D\t%s got %s %d\n\
            181 NN_K1\tKing1\n\
            182 NN_K2\tKing2\n\
            198 SSD\t%s got %s\n\
            207 DD_P\tPK %d +%d\n\
            208 DD_M\tPK %d -%d\n\
            263 NN_Mount\tMount!\n\
            273 NN_2G\t2G!\n\
            378 SN_Kef\t%s Kefra!\n\
            455 NN_Blue\tBlue\n\
            456 NN_Red\tRed\n\
            506 SN_RvR\tRvR %s!\n",
        );
        let mut heights = HeightMap::new(0, 0, 4096, 4096);
        heights.cells_mut().fill(2);

        let npc_gen = (0..6100)
            .map(|_| NpcGenRuntime {
                entry: NpcGenEntry {
                    max_num_mob: 20,
                    mode: 1,
                    segment_list_x: [2240, 0, 0, 0, 0],
                    segment_list_y: [2060, 0, 0, 0, 0],
                    ..Default::default()
                },
                leader: Mob::default(),
                follower: Mob::default(),
            })
            .collect();
        let mobs = vec![ServerMob::default(); MAX_MOB];
        let spawn_soa = use_soa.then(|| {
            let mut sp = SpawnSoA::with_capacity(MAX_MOB);
            sp.sync_from_world(&mobs);
            sp
        });
        Self {
            mobs,
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights,
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            items,
            lang,
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::new(),
            guild_zones: [(0, 0, 0); MAX_GUILDZONE],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            summon_table: vec![Mob::default(); MAX_SUMMONLIST],
            summon_max_hp: vec![500; MAX_SUMMONLIST],
            npc_gen,
            mob_merc: Vec::new(),
            guild_info: vec![GuildInfo::default(); 64],
            imposto: [0; MAX_GUILDZONE],
            cursor: MAX_USER + 100,
            wt: WarTowerState::default(),
            cz: CastleZakumState::default(),
            state: MobKilledWorldState::default(),
            rng: W2Rng::new(42),
            spawn_soa,
            br_state: 0,
            rvr_state: 0,
            castle_state: 0,
            newbie_event_server: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn setup_player(&mut self, id: usize, x: i32, y: i32, cm: i16, level: i16, clan: i8, guild: u16) {
        self.users[id].mode = USER_PLAY;
        self.users[id].sock_active = true;
        self.users[id].ip = 0x7F00_0001;
        cstr(&mut self.users[id].account_name, format!("acc{id}").as_bytes());
        self.mobs[id].mode = MOB_USER;
        cstr(&mut self.mobs[id].mob.mob_name, format!("Player{id}").as_bytes());
        self.mobs[id].mob.class = 0;
        self.mobs[id].mob.clan = clan;
        self.mobs[id].mob.guild = guild;
        self.mobs[id].mob.base_score.level = level;
        self.mobs[id].mob.base_score.max_hp = 20_000;
        self.mobs[id].mob.base_score.hp = 10_000;
        self.mobs[id].mob.current_score = self.mobs[id].mob.base_score;
        self.mobs[id].mob.exp = 1_000_000;
        self.mobs[id].mob.coin = 50_000;
        self.mobs[id].extra.class_master = cm;
        self.mobs[id].target_x = x;
        self.mobs[id].target_y = y;
        self.mob_grid.set(x, y, id as u16);
    }

    fn setup_mob(&mut self, id: usize, gen_idx: i32, x: i32, y: i32, level: i16, exp: i64) {
        self.mobs[id] = ServerMob::default();
        self.mobs[id].mode = MOB_COMBAT;
        self.mobs[id].generate_index = gen_idx;
        cstr(&mut self.mobs[id].mob.mob_name, format!("Mob{id}").as_bytes());
        self.mobs[id].mob.clan = 1;
        self.mobs[id].mob.base_score.level = level;
        self.mobs[id].mob.base_score.max_hp = 5000;
        self.mobs[id].mob.base_score.hp = 5000;
        self.mobs[id].mob.current_score = self.mobs[id].mob.base_score;
        self.mobs[id].mob.exp = exp;
        self.mobs[id].target_x = x;
        self.mobs[id].target_y = y;
        self.mob_grid.set(x, y, id as u16);
        if let Some(sp) = self.spawn_soa.as_mut() {
            sp.mark_spawned(id, gen_idx);
        }
        if gen_idx >= 0 && (gen_idx as usize) < self.npc_gen.len() {
            self.npc_gen[gen_idx as usize].entry.current_num_mob += 1;
            if let Some(sp) = self.spawn_soa.as_mut() {
                sp.set_gen_count(gen_idx as usize, self.npc_gen[gen_idx as usize].entry.current_num_mob);
            }
        }
    }

    fn run_with<F, R>(&mut self, f: F) -> R
    where
        F: FnOnce(&mut MobKilledContext<'_, '_, '_>) -> R,
    {
        let mut world = DispatchWorld {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            soa: None,
            item_list: &self.items,
            lang: &self.lang,
            guild_names: &self.guild_names,
            rejects: &mut self.rejects,
            guild_zones_tax_charge: &self.guild_zones,
            charged_guild_list: &self.charged_guild_list,
            guild_war: &self.guild_war,
            guild_ally: &self.guild_ally,
            pista4_leaders: [0; 3],
            summon_max_hp: &self.summon_max_hp,
            npc_gen_resists: &[],
            current_time: 10_000,
            now_secs: 1_735_689_600,
            server_index: 0,
            server_group: 0,
            br_state: self.br_state,
            rvr_state: self.rvr_state,
            castle_state: self.castle_state,
            g_torre_state: self.wt.gtorre_state,
            current_weather: 0,
            newbie_event_server: self.newbie_event_server,
        };
        let mut spawn = SpawnContext {
            world: &mut world,
            attr: &self.attr,
            spells: &self.spells,
            summon_table: &self.summon_table,
            npc_gen: &mut self.npc_gen,
            mob_merc: &self.mob_merc,
            guild_info: &mut self.guild_info,
            guild_imposto_id: &mut self.imposto,
            empty_mob_cursor: &mut self.cursor,
            war_tower: &mut self.wt,
            castle_zakum: &mut self.cz,
            sec_counter: 1000,
            br_state: self.br_state,
            rvr_state: self.rvr_state,
            mob_pos_soa: None,
            sim_soa: None,
            spawn_soa: self.spawn_soa.as_mut(),
            rng: &mut self.rng,
        };
        let mut mk = MobKilledContext {
            spawn: &mut spawn,
            state: &mut self.state,
        };
        let r = f(&mut mk);
        self.rvr_state = mk.spawn.rvr_state;
        r
    }
}

#[test]
fn test_mob_killed_guards_revive_nyerds_castle_crias_and_level_cap() {
    let mut env = TestEnv::new(false);
    let mut sink = RecordingMobKilledSink::default();

    // Invalid conn/target/empty guards
    env.run_with(|ctx| {
        mob_killed(ctx, &mut sink, 0, 1, 0, 0);
        mob_killed(ctx, &mut sink, 1, 0, 0, 0);
        mob_killed(ctx, &mut sink, MAX_MOB, 1, 0, 0);
        mob_killed(ctx, &mut sink, 5, 1, 0, 0);
    });
    assert!(sink.pkts.is_empty());

    // Target >= 1000 revive & Nyerds save on target == MAX_USER (safe off-by-one fix)
    env.setup_player(1, 2200, 1800, CLASS_MASTER_MORTAL, 100, 7, 10);
    env.setup_player(2, 2201, 1800, CLASS_MASTER_MORTAL, 1000, 7, 10);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, 2, 1, 2201, 1800));
    assert_eq!(env.mobs[2].mob.current_score.hp, 20_000);

    // Nyerds at MAX_USER (safe guard skips SendItem/SendEmotion on MAX_USER) & on player 3
    env.setup_mob(MAX_USER, 0, 2202, 1800, 100, 1000);
    env.mobs[MAX_USER].mob.equip[13] = item(769, EF_SANC, 1);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, MAX_USER, 1, 2202, 1800));
    assert_eq!(env.mobs[MAX_USER].mob.equip[13].effects[0].value, 0);

    env.setup_player(3, 2203, 1800, CLASS_MASTER_MORTAL, 100, 7, 10);
    env.mobs[3].mob.equip[13] = item(769, EF_SANC, 0);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, 3, 1, 2203, 1800));
    assert_eq!(env.mobs[3].mob.equip[13].index, 0);

    // Castle throne teleport & Crias mount EXP across 2330..=2336 + offline summoner
    env.castle_state = 2;
    env.setup_player(4, 1046, 1690, CLASS_MASTER_MORTAL, 100, 7, 10);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, 4, 1, 1046, 1690));
    assert!(sink.teleports.contains(&(4, 1066, 1717)));
    env.castle_state = 0;

    let sum = MAX_USER + 5;
    env.setup_mob(sum, -1, 2200, 1800, 50, 0);
    env.mobs[sum].mob.clan = 4;
    env.mobs[sum].mob.equip[0] = item(320, 0, 0);
    env.mobs[sum].summoner = 1;
    env.mobs[sum].leader = 1;
    for (idx, growth) in [
        (2330, 0),
        (2331, 34),
        (2332, 0),
        (2333, 0),
        (2334, 0),
        (2335, 0),
        (2336, 99),
    ] {
        env.mobs[1].mob.equip[14] = Item::new(
            idx,
            [
                ItemEffect::default(),
                ItemEffect { effect: 0, value: 0 },
                ItemEffect {
                    effect: 0,
                    value: growth,
                },
            ],
        );
        env.setup_mob(MAX_USER + 6, 1, 2200, 1800, 120, 5000);
        env.run_with(|ctx| mob_killed(ctx, &mut sink, MAX_USER + 6, sum, 2200, 1800));
    }
    // Level > 99 skips crias exp; offline summoner early return deletes target
    env.mobs[1].mob.equip[14].effects[1].effect = 100;
    env.mobs[sum].summoner = 9;
    env.users[9].mode = MOB_EMPTY;
    env.setup_mob(MAX_USER + 7, 1, 2200, 1800, 50, 5000);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, MAX_USER + 7, sum, 2200, 1800));
    assert_eq!(env.mobs[MAX_USER + 7].mode, MOB_EMPTY);

    // Player level > MAX_LEVEL + 5 restores HP instead of PvP; killer clan != 0/4/7/8 skips drops
    env.setup_player(6, 2205, 1800, CLASS_MASTER_MORTAL, (MAX_LEVEL + 6) as i16, 7, 10);
    env.mobs[6].mob.current_score.hp = 10;
    env.run_with(|ctx| mob_killed(ctx, &mut sink, 6, 1, 2205, 1800));
    assert_eq!(env.mobs[6].mob.current_score.hp, 20_000);

    env.mobs[1].mob.clan = 2; // non-player clan skips drops
    env.setup_mob(MAX_USER + 8, 1, 2200, 1800, 100, 1000);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, MAX_USER + 8, 1, 2200, 1800));
    assert_eq!(env.mobs[MAX_USER + 8].mode, MOB_EMPTY);

    // Non-player killer kills mob -> else branch deletes mob
    env.setup_mob(MAX_USER + 9, 1, 2200, 1800, 100, 1000);
    env.mobs[MAX_USER + 10].mode = MOB_COMBAT;
    env.mobs[MAX_USER + 10].mob.clan = 2;
    env.run_with(|ctx| mob_killed(ctx, &mut sink, MAX_USER + 9, MAX_USER + 10, 2200, 1800));
    assert_eq!(env.mobs[MAX_USER + 9].mode, MOB_EMPTY);

    // Invalid class_master returns false in process_mob_killed_exp
    env.mobs[1].mob.clan = 7;
    env.mobs[1].extra.class_master = 0;
    env.setup_mob(MAX_USER + 11, 1, 2200, 1800, 100, 1000);
    env.run_with(|ctx| mob_killed(ctx, &mut sink, MAX_USER + 11, 1, 2200, 1800));
    assert_eq!(env.mobs[MAX_USER + 11].mode, MOB_EMPTY);
}

#[test]
fn test_exp_all_tiers_hold_daylog_and_ranking_packet() {
    let mut env = TestEnv::new(false);
    let mut sink = RecordingMobKilledSink::default();

    // Party of 5 covering all Celestial level tiers + Mortal + Arch + OOB party member MAX_USER+150
    let members = [
        (10, CLASS_MASTER_MORTAL, 50i16, 100i32, 0i32),
        (11, CLASS_MASTER_CELESTIAL, 100, 0, 5), // my_level=500 -> >=190 (/=320)
        (12, CLASS_MASTER_CELESTIAL_CS, 130, 500_000, 0), // hold_u > exp_u partial drain
        (13, CLASS_MASTER_SCELESTIAL, 175, 0, 0),
        (14, CLASS_MASTER_ARCH, 200, 1, 0), // full hold drain
    ];
    for &(id, cm, lv, hold, yday) in &members {
        env.setup_player(id, 9 * 128 + 10, 128 + 10, cm, lv, 7, 10);
        env.mobs[id].extra.hold = hold;
        env.mobs[id].extra.day_log_year_day = yday;
        env.mobs[id].extra.day_log_exp = 999;
        env.mobs[id].extra.celestial_quests[0] = 1;
        env.mobs[id].extra.celestial_quests[1] = 1;
        env.mobs[id].exp_bonus = 50;
        env.mobs[id].leader = 10;
    }
    env.mobs[10].party_list = [11, 12, 13, 14, (MAX_USER + 150) as i16, 0, 0, 0, 0, 0, 0, 0];
    env.state.rvr_bonus = 7;
    env.state.double_mode = 1;
    env.state.kefra_live = 0;
    env.newbie_event_server = 1;
    env.setup_mob(MAX_USER + 20, 1, 9 * 128 + 11, 128 + 10, 350, 50_000);

    let ok = env.run_with(|ctx| process_mob_killed_exp(ctx, &mut sink, MAX_USER + 20, 10, 10));
    assert!(ok);
    assert_eq!(env.mobs[11].extra.day_log_year_day, 0);
    assert!(env.mobs[12].extra.hold < 500_000);
    assert_eq!(env.mobs[14].extra.hold, 0);
    assert!(!sink.db_pkts.is_empty());

    // Wire ranking check
    let wire = RankingWire {
        name: b"HeroName",
        value: 0x0102_0304_0506_0708,
        class_master: 3,
        level: 199,
        class: 2,
    };
    let pkt = encode_update_exp_ranking(MSG_UPDATE_EXP_RANKING_OPCODE, 7, 999, &wire);
    assert_eq!(pkt.len(), MSG_UPDATE_EXP_RANKING_SIZE);
    assert_eq!(&pkt[12..20], b"HeroName");
    assert!(pkt[20..44].iter().all(|&b| b == 0));

    // Pesa M & Pesa N & Open AOI capping
    for &(tx, ty) in &[
        (8 * 128 + 10, 2 * 128 + 10),
        (10 * 128 + 10, 2 * 128 + 10),
        (2210, 1800),
    ] {
        for &(id, _, _, _, _) in &members {
            env.mobs[id].target_x = tx;
            env.mobs[id].target_y = ty;
        }
        assert!(env.run_with(|ctx| process_mob_killed_exp(ctx, &mut sink, MAX_USER + 20, 10, 10)));
    }
}

#[test]
fn test_pvp_brackets_war_arena_village_no_testedie_and_fairies() {
    let mut env = TestEnv::new(false);
    let mut sink = RecordingMobKilledSink::default();

    // Test every level divisor bracket + OOB tlevel + guild war + castle (8,13) + rvr + gtorre + cape + fairy
    let dummy_sm = [0u8; 32];
    env.setup_player(1, 2200, 1800, CLASS_MASTER_MORTAL, 400, 7, 10);
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 1, 2, &mut sm); // tlevel=400 > MAX_LEVEL -> early return
    });

    for &lv in &[10i16, 35, 45, 55, 65, 75, 85, 95, 110, 160, 210, 260] {
        env.setup_player(20, 2200, 1800, CLASS_MASTER_CELESTIAL, lv, 8, 11);
        env.setup_player(21, 2202, 1800, CLASS_MASTER_MORTAL, 200, 7, 10);
        set_pk_point(&mut env.mobs, 20, if lv == 35 { 20 } else { 70 });
        env.mobs[20].mob.equip[13] = item(if lv == 10 { 753 } else { 1726 }, EF_SANC, if lv == 10 { 2 } else { 0 });
        env.run_with(|ctx| {
            let mut sm = dummy_sm;
            process_mob_killed_pvp(ctx, &mut sink, 20, 21, &mut sm);
        });
    }
    assert!(get_cur_kill(&env.mobs, 21) >= 1);
    assert!(get_tot_kill(&env.mobs, 21) >= 1);

    // Arena death + village death (`arena == 5 && village != 5`) WITHOUT creating TesteDie.txt
    assert!(!Path::new("TesteDie.txt").exists());
    env.setup_player(22, 210, 220, CLASS_MASTER_MORTAL, 100, 7, 10); // arena
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 22, 21, &mut sm);
    });
    assert!(sink.create_items.iter().any(|&(_, _, idx)| idx == 431));

    // Armia city safe zone (2100, 2100): arena == 5, village != 5 -> safe structured log only
    env.setup_player(23, 2100, 2100, CLASS_MASTER_MORTAL, 100, 7, 10);
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 23, 21, &mut sm);
    });
    assert!(!Path::new("TesteDie.txt").exists());
    assert!(sink.logs.iter().any(|l| l.starts_with("etc,pvp_village_death ")));

    // Below FREEEXP mortal no loss + TESTSERVER + NPC killer (`conn >= MAX_USER`)
    env.setup_player(24, 2200, 1800, CLASS_MASTER_MORTAL, 15, 7, 0);
    env.setup_mob(MAX_USER + 30, 1, 2200, 1800, 100, 0);
    env.state.test_server = 1;
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 24, MAX_USER + 30, &mut sm);
    });
    env.state.test_server = 0;

    // RvR teleport both clans 7 and 8 + cape 548/549 PK penalty + guild war & zone_unk
    env.setup_player(25, 1100, 2000, CLASS_MASTER_MORTAL, 100, 7, 10);
    env.setup_player(26, 1100, 2000, CLASS_MASTER_MORTAL, 100, 8, 11);
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 25, 26, &mut sm);
        process_mob_killed_pvp(ctx, &mut sink, 26, 25, &mut sm);
    });
    assert!(env.state.rvr_red_point >= 1 && env.state.rvr_blue_point >= 1);

    env.mobs[25].target_x = 2200;
    env.mobs[25].target_y = 1800;
    env.mobs[25].mob.clan = 7;
    env.mobs[25].mob.guild = 0;
    env.mobs[26].mob.clan = 7;
    env.mobs[26].mob.guild = 0;
    env.mobs[25].mob.equip[15] = item(548, 0, 0);
    set_pk_point(&mut env.mobs, 25, 60);
    let pk_before = get_pk_point(&env.mobs, 26);
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 25, 26, &mut sm);
    });
    assert!(get_pk_point(&env.mobs, 26) < pk_before);

    // AtWar via guild war & zone_unk (x/128 == 1, y/128 == 31)
    env.mobs[25].mob.guild = 12;
    env.mobs[26].mob.guild = 13;
    env.guild_war[12] = 13;
    env.guild_war[13] = 12;
    env.mobs[25].target_x = 128 + 10;
    env.mobs[25].target_y = 31 * 128 + 10;
    env.run_with(|ctx| {
        let mut sm = dummy_sm;
        process_mob_killed_pvp(ctx, &mut sink, 25, 26, &mut sm);
    });
}

#[test]
fn test_drops_kefra_water_carta_pista_rvr_and_soa_parity() {
    for use_soa in [false, true] {
        let mut env = TestEnv::new(use_soa);
        let mut sink = RecordingMobKilledSink::default();
        env.setup_player(1, 2220, 1800, CLASS_MASTER_MORTAL, 150, 7, 10);
        env.setup_player(2, 2222, 1800, CLASS_MASTER_MORTAL, 150, 7, 10);
        env.mobs[1].party_list[0] = 2;
        env.mobs[1].party_list[1] = (MAX_USER + 150) as i16;
        env.mobs[2].leader = 1;
        env.mobs[1].mob.rsv = 4;
        env.mobs[1].mob.current_score.special[2] = 100;
        env.mobs[1].extra.mortal_quests[1] = 1;
        env.state.local_server = 1;
        env.state.ev = EventDropConfig {
            notice: 1,
            start_index: 1,
            end_index: 100,
            current_index: 1,
            rate: 1,
            item: 419,
            indexed: 1,
            enabled: 1,
        };

        // Out-of-height early delete
        let idx = env.heights.width as usize * 1800 + 2250;
        env.heights.cells_mut()[idx] = 120;
        env.setup_mob(MAX_USER + 1, 0, 2250, 1800, 100, 1000);
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 1, 1, 2250, 1800, 0));
        assert_eq!(env.mobs[MAX_USER + 1].mode, MOB_EMPTY);

        // Noatum gate OOB + valid + missing gate
        env.castle_state = 1;
        env.setup_mob(MAX_USER + 2, 0, -5, 1800, 100, 1000);
        env.mobs[MAX_USER + 2].mob.equip[0] = item(220, 0, 0);
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 2, 1, 2220, 1800, 0));
        assert!(sink.user_logs.iter().any(|l| l.0.contains("pos")));

        env.ground_items[10].mode = 1;
        env.ground_items[10].pos_x = 2220;
        env.ground_items[10].pos_y = 1800;
        env.ground_items[10].state = STATE_CLOSED;
        env.item_grid.set(2220, 1800, 10);
        env.setup_mob(MAX_USER + 3, 0, 2220, 1800, 100, 1000);
        env.mobs[MAX_USER + 3].mob.equip[0] = item(220, 0, 0);
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 3, 1, 2220, 1800, 0));
        assert_eq!(env.ground_items[10].state, 1);

        env.item_grid.set(2221, 1800, 0);
        env.setup_mob(MAX_USER + 4, 0, 2221, 1800, 100, 1000);
        env.mobs[MAX_USER + 4].mob.equip[0] = item(220, 0, 0);
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 4, 1, 2221, 1800, 0));
        assert!(sink.user_logs.iter().any(|l| l.0.contains("gato")));

        // Kefra with guild, Kefra guildless, Water M/N/A, Carta N/M/A, Pista 0..6, RvR towers
        env.setup_mob(MAX_USER + 5, 397, 2340, 3900, 200, 1000);
        env.setup_mob(MAX_USER + 6, KEFRA_BOSS, 2220, 1800, 300, 5000);
        env.mobs[MAX_USER + 6].mob.carry[0] = item(412, 0, 0);
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 6, 1, 2220, 1800, KEFRA_BOSS));
        assert_eq!(env.state.kefra_live, 10);
        env.mobs[1].mob.guild = 0;
        env.setup_mob(MAX_USER + 6, KEFRA_BOSS, 2220, 1800, 300, 5000);
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 6, 1, 2220, 1800, KEFRA_BOSS));
        assert_eq!(env.state.kefra_live, 1);
        env.mobs[1].mob.guild = 10;

        env.state.water_clear1[1][0] = 20;
        env.state.water_clear1[1][9] = 10;
        for g in [
            WATER_M_INITIAL,
            WATER_M_INITIAL + 8,
            WATER_N_INITIAL,
            WATER_A_INITIAL,
            ORC_GUERREIRO,
            TORRE_NOATUM1,
            REI_HARABARD,
            REI_GLANTUAR,
            5,
            SECRET_ROOM_N_SALA1_MOB_1,
            SECRET_ROOM_N_SALA2_MOB_1,
            SECRET_ROOM_N_SALA3_MOB_1,
            SECRET_ROOM_N_SALA4_MOB_1,
            RUNEQUEST_LV1_TORRE1,
            RUNEQUEST_LV1_MOB_INITIAL,
            RUNEQUEST_LV2_MOB_BOSS,
            RUNEQUEST_LV3_MOB_SULRANG_INITIAL,
            RUNEQUEST_LV3_MOB_BOSS_INITIAL,
            RUNEQUEST_LV4_MOB_BOSS,
            RUNEQUEST_LV5_MOB_BOSS,
            RUNEQUEST_LV6_MOB_INITIAL,
            RUNEQUEST_LV6_MOB_BOSS,
        ] {
            env.npc_gen[g as usize].entry.current_num_mob = 0;
            env.state.pista[1].party[0].leader_id = 1;
            env.npc_gen[RUNEQUEST_LV1_TORRE1 as usize].entry.current_num_mob = 1;
            env.state.pista[3].party[0].leader_id = 1;
            env.state.pista[6].party[0].mob_count = 2;
            env.setup_mob(MAX_USER + 10, g, 2220, 1800, 150, 2000);
            env.mobs[MAX_USER + 10].mob.equip[0] = item(239, 0, 0);
            env.mobs[MAX_USER + 10].mob.coin = 100;
            env.mobs[MAX_USER + 10].mob.carry[8] = item(419, 0, 0);
            env.mobs[MAX_USER + 10].mob.carry[9] = item(773, EF_KEYID, 12);
            env.mobs[MAX_USER + 10].mob.carry[11] = item(420, 0, 0);
            env.mobs[MAX_USER + 10].mob.carry[60] = item(413, 0, 0);
            env.state.drop_rate[8] = 1;
            env.state.drop_rate[60] = 1;
            env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 10, 1, 2220, 1800, g));
        }

        // Pista Lv4 slots 0, 1, 2 & Pista Lv0 <20 and >=20 & RvR towers
        for slot_i in 0..3 {
            env.state.pista[4].party[slot_i].leader_id = 1;
            env.state.pista[4].party[(slot_i + 1) % 3].leader_id = 2;
            env.state.pista[4].party[0].mob_count = 1;
            env.state.pista[4].party[1].mob_count = 1;
            env.state.pista[4].party[2].mob_count = 1;
            env.npc_gen[RUNEQUEST_LV4_MOB_INITIAL as usize].entry.current_num_mob = 0;
            env.setup_mob(MAX_USER + 11, RUNEQUEST_LV4_MOB_INITIAL, 2220, 1800, 150, 2000);
            env.run_with(|ctx| {
                process_mob_killed_drops(ctx, &mut sink, MAX_USER + 11, 1, 2220, 1800, RUNEQUEST_LV4_MOB_INITIAL);
            });
        }

        for r in 0..4 {
            env.setup_mob(MAX_USER + 12 + r, RUNEQUEST_LV0_LICH1, 2220 + r as i32, 1800, 150, 1000);
        }
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 12, 1, 2220, 1800, RUNEQUEST_LV0_LICH1));

        env.setup_mob(MAX_USER + 20, RVRTORRE_1, 2220, 1800, 200, 1000);
        env.setup_mob(MAX_USER + 21, RVRTORRE_2, 2221, 1800, 200, 1000);
        env.mobs[1].mob.clan = 8;
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 20, 1, 2220, 1800, RVRTORRE_1));
        assert_eq!(env.state.rvr_bonus, 8);
    }

    // Also test decrement_fairy_sanc directly on effect slot 1 and 2
    let mut f = Item::new(
        769,
        [
            ItemEffect::default(),
            ItemEffect {
                effect: EF_SANC,
                value: 3,
            },
            ItemEffect::default(),
        ],
    );
    decrement_fairy_sanc(&mut f);
    assert_eq!(f.effects[1].value, 2);

    // Full game-tree workload parity check across Scalar and SoA on 2 seeds if present
    let tree = Path::new("../../build/linux/game-tree");
    if tree.join("Common/itemlist.csv").exists() {
        let data = Slice8GameData::load_game_tree(tree).expect("load slice8 game tree");
        let (d_sc, c_sc) = run_workload_slice8(2, 1, &data, false);
        let (d_soa, c_soa) = run_workload_slice8(2, 1, &data, true);
        assert_eq!(d_sc, d_soa);
        assert_eq!(c_sc, c_soa);
    }
}

#[test]
fn test_drop_level_tiers_coin_cap_and_filters() {
    let mut env = TestEnv::new(false);
    let mut sink = RecordingMobKilledSink::default();
    env.setup_player(1, 2220, 1800, CLASS_MASTER_MORTAL, 200, 7, 10);
    env.mobs[1].mob.coin = 1_999_999_990;
    env.mobs[1].drop_bonus = 200; // dropbonus != 100
    env.state.test_server = 1;
    env.state.ev = EventDropConfig {
        notice: 1,
        start_index: 1,
        end_index: 100,
        current_index: 1,
        rate: 1,
        item: 419,
        indexed: 0,
        enabled: 1,
    };
    for &lv in &[5i16, 15, 25, 35, 55, 180, 210, 240, 280, 350] {
        env.setup_mob(MAX_USER + 1, 0, 2220, 1800, lv, 1000);
        env.mobs[MAX_USER + 1].mob.coin = 1000;
        env.mobs[MAX_USER + 1].mob.carry[0] = item(390, 0, 0); // <= 390 ignored
        env.mobs[MAX_USER + 1].mob.carry[1] = item(454, 0, 0); // excluded 454
        env.mobs[MAX_USER + 1].mob.carry[11] = item(413, 0, 0); // i == 11 (droprate=1 -> %1==0), reqlv=200
        env.mobs[MAX_USER + 1].mob.carry[60] = item(413, 0, 0);
        env.state.drop_rate[60] = 2;
        env.run_with(|ctx| process_mob_killed_drops(ctx, &mut sink, MAX_USER + 1, 1, 2220, 1800, 0));
    }
}
