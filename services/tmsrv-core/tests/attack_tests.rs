//! Comprehensive integration & parity tests for TMSrv Slice 14 (`_MSG_Attack.cpp` -> `attack*.rs`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView, set_pk_point};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::attack_wire::{MSG_ATTACK_TWO_OPCODE, MSG_ATTACK_TWO_SIZE, MsgAttackWire};
use tmsrv_core::packets::{DamageEntry, MSG_ATTACK_ONE_SIZE, MSG_ATTACK_SIZE, MsgAttack};
use tmsrv_core::systems::attack::exec_msg_attack;
use tmsrv_core::systems::attack_state::{
    AttackContext, AttackNpcSoA, AttackRuntimeState, AttackSink, tower_attack_allowed,
};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::db_message_tables::SKIPCHECKTICK;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::item_tables::{RSV_DRAIN, RSV_FROST};
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spawn_tables::GTORRE;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::world_tables::NEXT_LEVEL;
use tmsrv_core::tables::{
    HitRateTable, MAX_GUILDZONE, MAX_MOB, MAX_SERVER, MAX_TARGET, MAX_USER, MOB_COMBAT, MOB_EMPTY, MOB_USER,
    MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE, USER_PLAY,
};
use tmsrv_core::workload_slice14::{Slice14GameData, run_workload_slice14};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[derive(Default)]
struct TestAttackSink {
    packets: Vec<(usize, Vec<u8>)>,
    logs: Vec<String>,
    battles: Vec<(usize, usize)>,
    summons: Vec<(usize, i32, i32)>,
    summon_ret: i32,
    killed: Vec<(usize, usize)>,
    deleted: Vec<(usize, i32)>,
    item_levels: Vec<usize>,
    created_mobs: Vec<String>,
}

impl DispatchSink for TestAttackSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < users.len() && conn < mobs.len() {
            users[conn].req_hp = users[conn].req_hp.max(0).max(mobs[conn].mob.current_score.hp);
        }
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < users.len() && conn < mobs.len() {
            users[conn].req_mp = users[conn].req_mp.max(0).max(mobs[conn].mob.current_score.mp);
        }
    }
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, conn: usize) {
        self.item_levels.push(conn);
    }
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deleted.push((mob, reason));
    }
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestAttackSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, name: &[u8], _: i32, _: i32, _: &[u8], _: i32) {
        self.created_mobs.push(String::from_utf8_lossy(name).into_owned());
    }
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        0
    }
    fn on_db_send_packet(&mut self, _: &[u8]) {}
    fn on_user_log(&mut self, msg: &str, _: &str, _: u32) {
        self.logs.push(msg.to_owned());
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestAttackSink {
    fn on_crack_log(&mut self, _: usize, msg: &str) {
        self.logs.push(msg.to_owned());
    }
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl AttackSink for TestAttackSink {
    fn on_set_battle(&mut self, mob: usize, target: usize) {
        self.battles.push((mob, target));
    }
    fn on_attack_generate_summon(&mut self, conn: usize, face: i32, max_num: i32) -> i32 {
        self.summons.push((conn, face, max_num));
        self.summon_ret
    }
    fn on_mob_killed(&mut self, target: usize, conn: usize, _: i32, _: i32) {
        self.killed.push((target, conn));
    }
}

struct Harness {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    items: ItemList,
    spells: SpellTable,
    attr: AttributeMap,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    ss: SessionRuntimeState,
    atk: AttackRuntimeState,
    npc_soa: AttackNpcSoA,
    b_soa: BroadcastSoA,
    rng: W2Rng,
    hit_rates: HitRateTable,
}

impl Harness {
    fn new() -> Self {
        let mut heights = HeightMap::new(0, 0, 4096, 4096);
        heights.cells_mut().fill(2);
        let lang = LanguageTable::from_txt_bytes(
            b"48\tCant summon dead\n49\tNo summon here\n50\tToo high level\n52\tSummon %s\n53\tLevel up\n54\t3q\n55\t2q\n56\t1q\n96\tCant use\n170\tAutoTrade\n209\tCantKill %d\n526\tOnlyTrade\n",
        );
        let mut h = Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); 8],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights,
            items: ItemList::default(),
            spells: SpellTable::default(),
            attr: AttributeMap::new(),
            lang,
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0u16; 65536],
            guild_ally: vec![0u16; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            ss: SessionRuntimeState::default(),
            atk: AttackRuntimeState::default(),
            npc_soa: AttackNpcSoA::new(),
            b_soa: BroadcastSoA::with_capacity(MAX_USER),
            rng: W2Rng::new(42),
            hit_rates: HitRateTable::new(),
        };
        h.ws.current_time = 200_000;
        h.setup_player(1, 2100, 2100, 10, 7);
        h.setup_player(2, 2102, 2102, 11, 8);
        h.npc_soa.rebuild(&h.mobs);
        h.b_soa.sync_from_world(&h.users, &h.mobs);
        h
    }

    fn setup_player(&mut self, c: usize, x: i32, y: i32, guild: u16, clan: i8) {
        self.users[c].mode = USER_PLAY;
        self.users[c].sock_active = true;
        self.users[c].range = 12;
        self.users[c].req_hp = 4000;
        self.users[c].req_mp = 3500;
        self.users[c].account_name[..4].copy_from_slice(b"TEST");
        self.ss.ext[c].last_attack_tick = SKIPCHECKTICK;
        let m = &mut self.mobs[c];
        m.mode = MOB_USER;
        m.mob.mob_name[..4].copy_from_slice(b"Hero");
        m.mob.base_score.level = 150;
        m.mob.current_score.level = 150;
        m.mob.base_score.damage = 800;
        m.mob.current_score.damage = 800;
        m.mob.base_score.ac = 100;
        m.mob.current_score.ac = 100;
        m.mob.base_score.max_hp = 5000;
        m.mob.current_score.max_hp = 5000;
        m.mob.base_score.hp = 4000;
        m.mob.current_score.hp = 4000;
        m.mob.base_score.max_mp = 4000;
        m.mob.current_score.max_mp = 4000;
        m.mob.base_score.mp = 3500;
        m.mob.current_score.mp = 3500;
        m.mob.base_score.special = [100; 4];
        m.mob.current_score.special = [100; 4];
        m.mob.learned_skill[0] = u32::MAX;
        m.mob.guild = guild;
        m.mob.clan = clan;
        m.extra.class_master = CLASS_MASTER_MORTAL;
        m.target_x = x;
        m.target_y = y;
        self.mob_grid.set(x, y, c as u16);
    }

    fn setup_npc(&mut self, npc: usize, x: i32, y: i32) {
        let m = &mut self.mobs[npc];
        m.mode = MOB_COMBAT;
        m.mob.mob_name[..3].copy_from_slice(b"Mob");
        m.mob.current_score.level = 100;
        m.mob.current_score.max_hp = 5000;
        m.mob.current_score.hp = 5000;
        m.mob.current_score.ac = 50;
        m.target_x = x;
        m.target_y = y;
        self.mob_grid.set(x, y, npc as u16);
        self.npc_soa.sync_slot(&self.mobs, npc);
    }

    fn exec(&mut self, sink: &mut TestAttackSink, conn: usize, raw: &[u8], use_soa: bool) {
        let mut wctx = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            item_list: &self.items,
            lang: &self.lang,
            guild_names: &mut self.guild_names,
            rejects: &mut self.rejects,
            guild_info: &mut self.guild_info,
            guild_war: &mut self.guild_war,
            guild_ally: &mut self.guild_ally,
            pista: &mut self.pista,
            charged_guild_list: &self.charged_guild_list,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.ws,
            broadcast_soa: if use_soa { Some(&mut self.b_soa) } else { None },
            event_soa: None,
            rng: &mut self.rng,
            use_soa,
        };
        let mut sctx = SessionContext {
            world: &mut wctx,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.ss,
            soa: None,
        };
        let mut actx = AttackContext {
            sess: &mut sctx,
            state: &mut self.atk,
            npc_soa: if use_soa { Some(&mut self.npc_soa) } else { None },
        };
        exec_msg_attack(&mut actx, sink, &self.hit_rates, conn, raw);
    }

    fn pkt(&self, conn: usize, skill: i16, targets: &[(usize, i32)], size: usize, tick: u32) -> Vec<u8> {
        let mut m = MsgAttack {
            id: conn as i16,
            client_tick: tick,
            pos_x: self.mobs[conn].target_x as u16,
            pos_y: self.mobs[conn].target_y as u16,
            target_x: self.mobs[conn].target_x as u16,
            target_y: self.mobs[conn].target_y as u16,
            attacker_id: conn as u16,
            skill_index: skill,
            ..MsgAttack::default()
        };
        for (i, &(t, d)) in targets.iter().enumerate().take(MAX_TARGET) {
            m.dam[i] = DamageEntry {
                target_id: t as u16,
                damage: d,
            };
        }
        if size == MSG_ATTACK_ONE_SIZE {
            m.encode_one(MSG_ATTACK_ONE_OPCODE).to_vec()
        } else if size == MSG_ATTACK_TWO_SIZE {
            let mut a = m.encode_area(MSG_ATTACK_TWO_OPCODE);
            wr_u16(&mut a, 0, MSG_ATTACK_TWO_SIZE as u16);
            a[..MSG_ATTACK_TWO_SIZE].to_vec()
        } else {
            m.encode_area(MSG_ATTACK_OPCODE).to_vec()
        }
    }
}

#[test]
fn wire_codec_and_soa_unit_contracts() {
    assert!(MsgAttackWire::decode(&[0u8; 71]).is_none());
    let mut b1 = [0u8; MSG_ATTACK_ONE_SIZE];
    wr_u16(&mut b1, 0, MSG_ATTACK_ONE_SIZE as u16);
    wr_i16(&mut b1, 56, -1);
    wr_u16(&mut b1, 60, 123);
    wr_i32(&mut b1, 64, -2);
    let mut w1 = MsgAttackWire::decode(&b1).expect("72B valid");
    assert_eq!(w1.max_iter_slots(), 1);
    w1.dam[0].damage = 42;
    let mut out = [0u8; MSG_ATTACK_SIZE];
    assert_eq!(w1.write_back(&b1, &mut out), MSG_ATTACK_ONE_SIZE);
    assert_eq!(
        MsgAttackWire::decode(&out[..MSG_ATTACK_ONE_SIZE]).unwrap().dam[0].damage,
        42
    );

    let mut b2 = [0u8; MSG_ATTACK_TWO_SIZE];
    wr_u16(&mut b2, 0, MSG_ATTACK_TWO_SIZE as u16);
    assert_eq!(MsgAttackWire::decode(&b2).unwrap().max_iter_slots(), 2);

    let mut b0 = [0u8; MSG_ATTACK_SIZE];
    wr_u16(&mut b0, 0, 16);
    assert_eq!(MsgAttackWire::decode(&b0).unwrap().max_iter_slots(), MAX_TARGET);

    let mut mobs = vec![ServerMob::default(); MAX_MOB];
    mobs[1].mob.guild = 5;
    mobs[2000].generate_index = GTORRE as i32;
    mobs[2000].mob.guild = 5;
    assert!(!tower_attack_allowed(&mobs, 1, 2000));
    mobs[1].mob.guild = 7;
    assert!(tower_attack_allowed(&mobs, 1, 2000));
    assert!(!tower_attack_allowed(&mobs, MAX_MOB + 1, 2000));

    mobs[MAX_USER + 1].mode = MOB_COMBAT;
    mobs[MAX_USER + 1].current_target = 9;
    mobs[MAX_MOB - 1].mode = MOB_COMBAT;
    mobs[MAX_MOB - 1].current_target = 9;
    let mut soa = AttackNpcSoA::default();
    soa.rebuild(&mobs);
    let mut hits = Vec::new();
    soa.scan_combat_target_soa(9, &mut hits);
    assert_eq!(hits, vec![MAX_USER + 1, MAX_MOB - 1]);
}

#[test]
fn guards_and_precheck_branches() {
    let mut h = Harness::new();
    let mut sink = TestAttackSink::default();
    let skip = SKIPCHECKTICK as u32;

    // Out-of-bounds conn / short frame / trade_mode / mode / hp==0 / only_trade
    h.exec(&mut sink, MAX_USER, &[], false);
    h.exec(&mut sink, 1, &[0u8; 10], false);
    let p = h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_ONE_SIZE, skip);
    h.users[1].trade_mode = 1;
    h.exec(&mut sink, 1, &p, false);
    h.users[1].trade_mode = 0;

    h.users[1].mode = 0;
    h.exec(&mut sink, 1, &p, false);
    h.users[1].mode = USER_PLAY;

    h.mobs[1].mob.current_score.hp = 0;
    h.exec(&mut sink, 1, &p, false);
    h.mobs[1].mob.current_score.hp = 4000;

    h.users[1].only_trade = 1;
    h.exec(&mut sink, 1, &p, false);
    h.users[1].only_trade = 0;

    // Timing guards: 800ms limit, < last - 100, +15s / -120s, passive, <700ms skill delay, wrong class
    h.ss.ext[1].last_attack_tick = 200_000;
    let pt = h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_ONE_SIZE, 200_100);
    h.exec(&mut sink, 1, &pt, false);

    h.ss.ext[1].last_attack_tick = 198_500;
    let pt_late = h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_ONE_SIZE, 220_000);
    h.exec(&mut sink, 1, &pt_late, false);

    h.spells.as_mut_slice()[0].passive = 1;
    h.ss.ext[1].last_attack_tick = 198_000;
    let p_pass = h.pkt(1, 0, &[(2, -1)], MSG_ATTACK_SIZE, 199_500);
    h.exec(&mut sink, 1, &p_pass, false);
    h.spells.as_mut_slice()[0].passive = 0;

    h.ws.current_time = 500;
    h.ss.ext[1].last_attack_tick = SKIPCHECKTICK;
    let p_delay = h.pkt(1, 0, &[(2, -1)], MSG_ATTACK_SIZE, 500);
    h.exec(&mut sink, 1, &p_delay, false);
    h.ws.current_time = 200_000;

    h.mobs[1].mob.class = 0;
    h.ss.ext[1].last_attack_tick = 190_000;
    let p_cls = h.pkt(1, 25, &[(2, -1)], MSG_ATTACK_SIZE, 199_500);
    h.exec(&mut sink, 1, &p_cls, false);

    // Unlearned 103 (== MAX_SKILLINDEX) + mortar check (97)
    h.ss.ext[1].last_attack_tick = 190_000;
    h.mobs[1].mob.learned_skill[0] = 0;
    let p_103 = h.pkt(1, 103, &[(2, -1)], MSG_ATTACK_SIZE, 199_500);
    h.exec(&mut sink, 1, &p_103, false);
    h.mobs[1].mob.learned_skill[0] = u32::MAX;
    h.ss.ext[1].last_attack_tick = SKIPCHECKTICK;
    let p_m = h.pkt(1, 97, &[(2, -1)], MSG_ATTACK_SIZE, skip);
    h.exec(&mut sink, 1, &p_m, false);
    h.ground_items[1].item.index = 746;
    h.item_grid.set(2100, 2100, 1);
    h.exec(&mut sink, 1, &p_m, false);

    // Skill 85 insufficient coin + skill MP insufficient + unlearned check
    h.mobs[1].mob.coin = 10;
    let p85 = h.pkt(1, 85, &[(2, -1)], MSG_ATTACK_SIZE, skip);
    h.exec(&mut sink, 1, &p85, false);
    h.spells.as_mut_slice()[1].mana_spent = 9999;
    let p1 = h.pkt(1, 1, &[(2, -1)], MSG_ATTACK_SIZE, skip);
    h.exec(&mut sink, 1, &p1, false);
    h.spells.as_mut_slice()[1].mana_spent = 0;

    // Invalid dam (999) + target out of view + dead target + merchant + tower block + PK safe zone
    h.setup_npc(2005, 2101, 2101);
    h.mobs[2005].mob.merchant = 4;
    let p_merch = h.pkt(1, -1, &[(2005, -2)], MSG_ATTACK_SIZE, skip);
    h.exec(&mut sink, 1, &p_merch, false);
    h.mobs[2005].mob.merchant = 0;
    h.mobs[2005].target_x = 3000;
    h.exec(&mut sink, 1, &p_merch, false); // out of view
    h.mobs[2005].target_x = 2101;
    h.mobs[2005].mob.current_score.hp = 0;
    h.exec(&mut sink, 1, &p_merch, false); // dead target -> SendRemoveMob
    h.mobs[2005].mode = MOB_EMPTY;
    h.exec(&mut sink, 1, &p_merch, false); // empty target

    let p_bad_dam = h.pkt(1, -1, &[(2, 999)], MSG_ATTACK_SIZE, skip);
    h.exec(&mut sink, 1, &p_bad_dam, false);
    let p_bad_ret = h.pkt(1, -1, &[(2, 0)], MSG_ATTACK_SIZE, skip);
    h.exec(&mut sink, 1, &p_bad_ret, false);

    assert!(sink.logs.iter().any(|l| l.contains("800ms limit")));
    assert!(sink.logs.iter().any(|l| l.contains("skill delay skillnum")));
    assert!(sink.logs.iter().any(|l| l.contains("other class skill")));
    assert!(sink.logs.iter().any(|l| l.contains("dam not -2 -1")));
}

#[test]
fn skills_specials_damage_and_self_res_branches() {
    let mut h = Harness::new();
    let mut sink = TestAttackSink {
        summon_ret: 0,
        ..Default::default()
    };
    let skip = SKIPCHECKTICK as u32;

    // Physical: distance reject, AttackOne multi-target crack, HT 0x200000 double on AttackTwo
    let mut p_far = h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_ONE_SIZE, skip);
    wr_u16(&mut p_far, 38, 2200);
    h.exec(&mut sink, 1, &p_far, false);

    h.mobs[1].mob.learned_skill[0] &= !0x40;
    h.mobs[1].mob.class = 0;
    let p_multi_one = h.pkt(1, -1, &[(2, -2), (2, -2)], MSG_ATTACK_ONE_SIZE, skip);
    h.exec(&mut sink, 1, &p_multi_one, false);

    h.mobs[1].mob.class = 3;
    h.mobs[1].mob.learned_skill[0] = u32::MAX;
    h.setup_npc(2010, 2101, 2101);
    for _ in 0..8 {
        let p_ht = h.pkt(1, -1, &[(2010, -2), (2, -2)], MSG_ATTACK_TWO_SIZE, skip);
        h.exec(&mut sink, 1, &p_ht, true);
    }

    // Skills: Healing (6, item 786/1936/1937, clan4 skip), Flash (7), Detox (8), Summon (9), Invis (10 scalar & SoA), Evock (11), Flames (12)
    h.spells.as_mut_slice()[27].instance_type = 6;
    h.spells.as_mut_slice()[27].instance_value = 40;
    h.mobs[2].mob.current_score.hp = 100;
    for eq13 in [786i16, 1936, 1937, 0] {
        h.mobs[2].mob.equip[13].index = eq13;
        h.mobs[2].mob.equip[13].effects[0].value = 3;
        let p27 = h.pkt(1, 27, &[(2, -1)], MSG_ATTACK_SIZE, skip);
        h.exec(&mut sink, 1, &p27, false);
    }

    h.spells.as_mut_slice()[76].instance_type = 7;
    h.exec(&mut sink, 1, &h.pkt(1, 76, &[(2010, -1)], MSG_ATTACK_SIZE, skip), false);

    h.spells.as_mut_slice()[29].instance_type = 8;
    h.mobs[2].affect[2].kind = 32;
    h.exec(&mut sink, 1, &h.pkt(1, 29, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);

    h.spells.as_mut_slice()[42].instance_type = 9;
    h.mobs[2].mob.current_score.hp = 0;
    h.exec(&mut sink, 1, &h.pkt(1, 42, &[(2, -1)], MSG_ATTACK_SIZE, skip), false); // dead target
    h.mobs[2].mob.current_score.hp = 4000;
    h.exec(&mut sink, 1, &h.pkt(1, 42, &[(2, -1)], MSG_ATTACK_SIZE, skip), false); // ok summon

    h.spells.as_mut_slice()[75].instance_type = 10;
    h.mobs[2010].mode = MOB_COMBAT;
    h.mobs[2010].current_target = 2;
    h.mobs[2010].enemy_list[0] = 2;
    h.npc_soa.sync_slot(&h.mobs, 2010);
    h.exec(&mut sink, 1, &h.pkt(1, 75, &[(2, -1)], MSG_ATTACK_SIZE, skip), true);
    h.mobs[2010].current_target = 2;
    h.mobs[2010].enemy_list[0] = 2;
    h.exec(&mut sink, 1, &h.pkt(1, 75, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);

    h.spells.as_mut_slice()[56].instance_type = 11;
    h.spells.as_mut_slice()[56].instance_value = 3;
    h.exec(&mut sink, 1, &h.pkt(1, 56, &[(2010, -1)], MSG_ATTACK_SIZE, skip), false);

    h.spells.as_mut_slice()[49].instance_type = 12;
    h.mobs[1].mob.base_score.special[1] = 700;
    h.mobs[2].affect[0].kind = 18;
    h.exec(&mut sink, 1, &h.pkt(1, 49, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);

    // Specials: 6, 22, 30, 31, 41, 44, 47, 64, 98, 99, 102
    h.mobs[2].mob.guild = 11;
    h.mob_grid.set(2102, 2102, 2);
    for sk in [6i16, 22, 30, 31, 41, 44, 47, 64, 98, 102] {
        let p = h.pkt(1, sk, &[(2, -1), (2010, -1)], MSG_ATTACK_SIZE, skip);
        h.exec(&mut sink, 1, &p, false);
    }
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    for lv in [20i16, 150, 220] {
        h.mobs[1].mob.current_score.level = lv;
        h.exec(&mut sink, 1, &h.pkt(1, 102, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);
    }
    h.mobs[1].extra.class_master = CLASS_MASTER_ARCH;
    h.mobs[1].mob.current_score.level = 150;

    // Self-resurrection 99 (multiple RNG draws hit rev >= 40 and rev < 40)
    for _ in 0..8 {
        h.mobs[1].mob.current_score.hp = 0;
        h.exec(&mut sink, 1, &h.pkt(1, 99, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);
    }

    // Damage: PvP, GuildWar, FROST/DRAIN, Mount Split, Mana Shield, Eq13, LocalServer, Joia Abs, Party Summon cleanup, LevelUp
    h.atk.cfg.local_server = 1;
    h.mobs[1].mob.rsv = RSV_FROST | RSV_DRAIN | 0x40;
    h.mobs[1].force_damage = 50;
    h.mobs[1].pvp_damage = 10;
    h.mobs[1].hp_abs = 15;
    h.mobs[2].reflect_damage = 5;
    h.mobs[2].reflect_pvp = 5;
    h.mobs[2].mob.equip[14].index = 2365;
    h.mobs[2].mob.equip[14].effects[0].value = 1;
    h.mobs[2].affect[0].kind = 18;
    h.mobs[2].mob.current_score.mp = 2000;
    h.mobs[1].party_list[0] = 2020;
    h.mobs[2020].mode = MOB_COMBAT;
    h.mobs[2020].mob.current_score.hp = 0;
    h.mobs[1].mob.exp = 4_000_000_000;
    for _ in 0..4 {
        h.exec(
            &mut sink,
            1,
            &h.pkt(1, -1, &[(2010, -2), (2, -2)], MSG_ATTACK_TWO_SIZE, skip),
            false,
        );
    }
    assert!(!sink.created_mobs.is_empty());
    assert!(!sink.logs.is_empty());
}

#[test]
fn pvp_damage_mitigation_and_remaining_branches() {
    let mut h = Harness::new();
    let mut sink = TestAttackSink {
        summon_ret: 0,
        ..Default::default()
    };
    let skip = SKIPCHECKTICK as u32;

    // 1. Enable PvP attr (0x41) on players[1..3] so PvP hits enter apply_final_damage_and_aggro
    for (x, y) in [
        (2100i32, 2100i32),
        (2102, 2102),
        (1026, 1666),
        (130, 3970),
        (1100, 2000),
    ] {
        h.attr.set_cell((x >> 2) as usize, (y >> 2) as usize, 0x41);
    }
    h.users[2].pk_mode = 1;
    h.mobs[1].mob.learned_skill[0] = u32::MAX;
    h.mobs[1].mob.rsv = RSV_FROST | RSV_DRAIN | 0x40;
    h.mobs[1].force_damage = 80;
    h.mobs[1].pvp_damage = 25;
    h.mobs[1].hp_abs = 20;
    h.mobs[1].mob.base_score.damage = 2000;
    h.mobs[1].mob.current_score.damage = 2000;

    // DN_CantKillUser when attacker PK <= 10 and target PK > 10 outside arena/village/war
    set_pk_point(&mut h.mobs, 1, 5);
    set_pk_point(&mut h.mobs, 2, 20);
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );

    // Guilty flag broadcast when both > 10
    set_pk_point(&mut h.mobs, 1, 20);
    h.mobs[2].mob.base_score.hp = 4500;
    h.mobs[2].mob.current_score.hp = 4500;
    h.mobs[2].reflect_damage = 10;
    h.mobs[2].reflect_pvp = 10;
    h.mobs[2].mob.equip[14].index = 2365;
    let hp_b = 500i16.to_le_bytes();
    h.mobs[2].mob.equip[14].effects[0].effect = hp_b[0];
    h.mobs[2].mob.equip[14].effects[0].value = hp_b[1];
    h.mobs[2].affect[0].kind = 18;
    h.mobs[2].mob.current_score.mp = 4000;
    h.mobs[2].mob.current_score.max_mp = 4000;
    h.mobs[1].party_list[0] = 2020;
    h.mobs[2020].mode = MOB_COMBAT;
    h.mobs[2020].mob.current_score.hp = 0; // dead party summon -> clear_dead_party_summon
    h.mobs[1].party_list[1] = 2021;
    h.mobs[2021].mode = MOB_COMBAT;
    h.mobs[2021].mob.current_score.hp = 500; // alive party summon -> on_set_battle
    h.atk.cfg.local_server = 1;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );

    // Guild war, Castle war, MapPK, Parry -3 / -4, Eq13 786/1936/1937, non-UTF8 lossy log, Mana Shield depletion
    h.guild_war[10] = 11;
    h.guild_war[11] = 10;
    h.mobs[2].parry = 999;
    for eq in [786i16, 1936, 1937, 0] {
        h.mobs[2].mob.equip[13].index = eq;
        h.mobs[2].mob.equip[13].effects[0].value = 2;
        h.mobs[2].mob.current_score.mp = 1500;
        h.mobs[2].mob.current_score.hp = 4000;
        h.exec(
            &mut sink,
            1,
            &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
            false,
        );
    }
    h.mobs[2].parry = 0;

    // Non-UTF8 mob name -> emit_attack_log_lossy cold path + Mana Shield mana < 0 + kill target
    h.mobs[1].mob.mob_name[..2].copy_from_slice(&[0xFF, 0xFE]);
    h.mobs[2].mob.mob_name[..2].copy_from_slice(&[0xFF, 0x80]);
    h.mobs[2].mob.current_score.mp = 450;
    h.mobs[2].mob.current_score.max_mp = 500;
    h.mobs[2].mob.current_score.hp = 50;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );
    h.mobs[1].mob.mob_name[..4].copy_from_slice(b"Hero");
    h.mobs[2].mob.mob_name[..4].copy_from_slice(b"Foe2");

    // Castle war zone & MapPK zone & RvR same-clan skip
    h.ws.castle_state = 1;
    h.mobs[1].target_x = 8 * 128 + 2;
    h.mobs[1].target_y = 13 * 128 + 2;
    h.mobs[2].target_x = 8 * 128 + 3;
    h.mobs[2].target_y = 13 * 128 + 3;
    h.mobs[2].mob.current_score.hp = 4000;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );
    h.ws.castle_state = 0;

    h.mobs[1].target_x = 130;
    h.mobs[1].target_y = 31 * 128 + 2;
    h.mobs[2].target_x = 131;
    h.mobs[2].target_y = 31 * 128 + 3;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );

    h.mobs[1].target_x = 1100;
    h.mobs[1].target_y = 2000;
    h.mobs[2].target_x = 1102;
    h.mobs[2].target_y = 2002;
    h.mobs[2].mob.clan = h.mobs[1].mob.clan;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );

    // Mount summoner NPC clan=4 link_mount_hp
    h.mobs[1].target_x = 2100;
    h.mobs[1].target_y = 2100;
    h.setup_npc(2030, 2101, 2101);
    h.mobs[2030].mob.clan = 4;
    h.mobs[2030].summoner = 2;
    h.mobs[2030].mob.current_score.hp = 2000;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2030, -2)], MSG_ATTACK_TWO_SIZE, skip),
        false,
    );

    // Attack.rs guards: max_target & b_party crack errors (tick != skip), NPC equip 219 at zone (26,12), skill 79 One/Two/Full
    h.spells.as_mut_slice()[1].instance_type = 2;
    h.spells.as_mut_slice()[1].max_target = 0;
    h.spells.as_mut_slice()[1].b_party = 1;
    h.mobs[1].mob.class = 0;
    h.ss.ext[1].last_attack_tick = SKIPCHECKTICK;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, 1, &[(2, -1), (2030, -1)], MSG_ATTACK_SIZE, 200_000),
        false,
    );
    h.ss.ext[1].last_attack_tick = SKIPCHECKTICK;

    h.setup_npc(2031, 26 * 128 + 1, 12 * 128 + 1);
    h.mobs[2031].mob.equip[0].index = 219;
    h.mobs[1].target_x = 26 * 128;
    h.mobs[1].target_y = 12 * 128;
    h.exec(&mut sink, 1, &h.pkt(1, -1, &[(2031, -2)], MSG_ATTACK_SIZE, skip), false);

    // Skill 79 across One/Two/Full & Fairy 32/34/36 with motion=254
    for sz in [MSG_ATTACK_ONE_SIZE, MSG_ATTACK_TWO_SIZE, MSG_ATTACK_SIZE] {
        h.exec(&mut sink, 1, &h.pkt(1, 79, &[(2030, -1)], sz, skip), false);
    }
    h.mobs[1].target_x = 1000;
    h.mobs[1].target_y = 3500; // weather = 0 branch
    for &fsk in &[32i16, 34, 36] {
        h.spells.as_mut_slice()[fsk as usize].instance_type = 1;
        let mut fp = h.pkt(1, fsk, &[(2030, -1)], MSG_ATTACK_SIZE, skip);
        fp[46] = 254;
        h.exec(&mut sink, 1, &fp, false);
    }

    // Skill InstType 6 clan==4 skip, t_att!=0 skip, Celestial cap; InstType 9 att&0x4, high HP, 0xFF00 town; InstType 11 variants
    h.spells.as_mut_slice()[27].instance_type = 6;
    h.exec(&mut sink, 1, &h.pkt(1, 27, &[(2030, -1)], MSG_ATTACK_SIZE, skip), false); // clan 4 skip
    h.mobs[2].target_x = 2102;
    h.mobs[2].target_y = 2102;
    h.mobs[1].target_x = 100;
    h.mobs[1].target_y = 100;
    h.exec(&mut sink, 1, &h.pkt(1, 27, &[(2, -1)], MSG_ATTACK_SIZE, skip), false); // map_att==0 && t_att!=0
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    h.mobs[1].mob.current_score.special = [900; 4];
    h.mobs[1].target_x = 2100;
    h.mobs[1].target_y = 2100;
    h.mobs[2].mob.clan = 8;
    h.exec(&mut sink, 1, &h.pkt(1, 27, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);

    h.spells.as_mut_slice()[42].instance_type = 9;
    h.attr.set_cell((2100 >> 2) as usize, (2100 >> 2) as usize, 0x45); // bit 0x4 set
    h.exec(&mut sink, 1, &h.pkt(1, 42, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);
    h.attr.set_cell((2100 >> 2) as usize, (2100 >> 2) as usize, 0x41);
    h.mobs[2].mob.current_score.hp = 4999;
    h.mobs[1].mob.current_score.hp = 100;
    h.exec(&mut sink, 1, &h.pkt(1, 42, &[(2, -1)], MSG_ATTACK_SIZE, skip), false); // too high level
    h.mobs[1].mob.current_score.hp = 5000;
    h.mobs[2].target_x = 10;
    h.mobs[2].target_y = 10;
    h.exec(&mut sink, 1, &h.pkt(1, 42, &[(2, -1)], MSG_ATTACK_SIZE, skip), false); // cant use here

    for iv in [1i32, 3, 6, 8] {
        h.spells.as_mut_slice()[56].instance_type = 11;
        h.spells.as_mut_slice()[56].instance_value = iv;
        h.exec(&mut sink, 1, &h.pkt(1, 56, &[(2030, -1)], MSG_ATTACK_SIZE, skip), false);
    }

    // Specials: Furia Divina immune guards & overlap, Vinha OOB & att, Aggressive resist (rsv 0x80 & clan 6), Transforms
    h.mobs[2].target_x = 2100;
    h.mobs[2].target_y = 2100; // overlap with conn
    h.mob_grid.set(2100, 2100, 1);
    h.exec(&mut sink, 1, &h.pkt(1, 6, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);
    h.mobs[2030].generate_index = 8;
    h.exec(&mut sink, 1, &h.pkt(1, 6, &[(2030, -1)], MSG_ATTACK_SIZE, skip), false);
    let mut oob_v = h.pkt(1, 98, &[(2, -1)], MSG_ATTACK_SIZE, skip);
    wr_u16(&mut oob_v, 38, 5000);
    h.exec(&mut sink, 1, &oob_v, false);
    h.mobs[2].mob.rsv |= 0x80;
    h.spells.as_mut_slice()[2].aggressive = 1;
    h.spells.as_mut_slice()[2].affect_type = 1;
    h.spells.as_mut_slice()[2].affect_resist = 2;
    h.exec(&mut sink, 1, &h.pkt(1, 2, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);
    h.exec(&mut sink, 1, &h.pkt(1, 71, &[(2, -1)], MSG_ATTACK_SIZE, skip), false);

    // check_level_up_post_attack quarters 1, 2, 3, 4 (Mortal + Celestial)
    h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    h.mobs[1].mob.current_score.level = 150;
    h.mobs[1].mob.base_score.level = 150;
    let base_xp = NEXT_LEVEL[150];
    let step = (NEXT_LEVEL[151] - base_xp) / 4;
    for q in [1i64, 2, 3] {
        h.mobs[1].mob.exp = base_xp + step * q + 50;
        h.exec(
            &mut sink,
            1,
            &h.pkt(1, -1, &[(2030, -2)], MSG_ATTACK_ONE_SIZE, skip),
            false,
        );
    }
    h.mobs[1].mob.exp = NEXT_LEVEL[151] + 50;
    h.exec(
        &mut sink,
        1,
        &h.pkt(1, -1, &[(2030, -2)], MSG_ATTACK_ONE_SIZE, skip),
        false,
    );
    assert!(!sink.item_levels.is_empty());
}

#[test]
fn real_game_tree_workload_slice14_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice14GameData::load_game_tree(&tree).expect("game-tree Slice14 load");
    let (d_sc, c_sc) = run_workload_slice14(&data, 3, 1, false);
    let (d_so, c_so) = run_workload_slice14(&data, 3, 1, true);
    assert_eq!(d_sc, d_so, "Scalar vs SoA Slice14 per-seed digests must match");
    assert_eq!(c_sc, c_so, "Scalar vs SoA Slice14 combined digest must match");
}
