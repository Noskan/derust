//! Comprehensive integration & bug-fix parity tests for `tmsrv_core::systems::{affect, affect_tick, mob_ai, mob_combat, sim_soa}`.

use std::path::Path;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink, DispatchWorld};
use tmsrv_core::entities::{GroundItem, MobPosSoA, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::npc_gen::NpcGenEntry;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::MsgAttack;
use tmsrv_core::packets::send_packets::{encode_set_hp_dam, set_hp_dam_value};
use tmsrv_core::systems::affect::{regen_mob, set_affect, set_req_hp, set_req_mp, set_tick};
use tmsrv_core::systems::affect_tick::process_affect;
use tmsrv_core::systems::mob_ai::process_npc_movement_tick;
use tmsrv_core::systems::mob_combat::process_mob_combat_tick;
use tmsrv_core::systems::sim_soa::{SimContext, SimTickSink, SimTickSoA};
use tmsrv_core::tables::effects::{EF_INCUDELAY, EF_RANGE, EffectTable};
use tmsrv_core::tables::item_list::{ItemList, ItemListEntry, StaticEffect};
use tmsrv_core::tables::item_tables::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, RSV_BLOCK};
use tmsrv_core::tables::spell::{Spell, SpellTable};
use tmsrv_core::tables::{
    KILL_MARK, MAX_GUILDZONE, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_IDLE, MOB_PEACE, MOB_USER, MSG_SET_HP_DAM_OPCODE,
    RUNEQUEST_LV2_MOB_INITIAL, RUNEQUEST_LV6_MOB_INITIAL, RUNEQUEST_LV6_MOB_INITIAL2, USER_PLAY,
};
use tmsrv_core::workload_slice6::{Slice6GameData, run_workload_slice6};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestSimSink {
    sent: Vec<(usize, Vec<u8>)>,
    deleted: Vec<(usize, i32)>,
    teleports: Vec<(usize, i32, i32)>,
    battles: Vec<(usize, usize)>,
    kills: Vec<(usize, usize)>,
    mob_attacks: Vec<(usize, MsgAttack)>,
    client_msgs: Vec<(usize, Vec<u8>)>,
    logs: Vec<String>,
    village_hooks: Vec<(usize, usize)>,
    out_of_half_hooks: Vec<(usize, usize, usize)>,
    castle_finished: usize,
    crowns_cleared: usize,
    summons: usize,
}

impl DispatchSink for TestSimSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        self.sent.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _conn: usize) {}
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < MAX_USER && conn < users.len() && conn < mobs.len() {
            users[conn].req_hp = mobs[conn].mob.current_score.hp;
        }
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < MAX_USER && conn < users.len() && conn < mobs.len() {
            users[conn].req_mp = mobs[conn].mob.current_score.mp;
        }
    }
    fn on_set_circlet_sub_god(&mut self, _conn: usize) {}
    fn on_do_item_level(&mut self, _conn: usize) {}
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deleted.push((mob, reason));
    }
    fn on_generate_summon(&mut self, _conn: usize, _summon_id: i32, _item: &Item, _num: i32) {
        self.summons += 1;
    }
}

impl SimTickSink for TestSimSink {
    fn on_finish_castle_war(&mut self) {
        self.castle_finished += 1;
    }
    fn on_clear_crown(&mut self, conn: usize) {
        if conn > 0 && conn < MAX_USER {
            self.crowns_cleared += 1;
        }
    }
    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], _is_server: bool) {
        self.client_msgs.push((conn, msg.to_vec()));
    }
    fn on_set_battle(&mut self, mob: usize, target: usize) {
        self.battles.push((mob, target));
    }
    fn on_mob_killed(&mut self, target: usize, attacker: usize, _pos_x: i32, _pos_y: i32) {
        self.kills.push((target, attacker));
    }
    fn on_mob_attack(&mut self, attacker: usize, msg: &MsgAttack) {
        self.mob_attacks.push((attacker, msg.clone()));
    }
    fn on_log(&mut self, msg: &str) {
        self.logs.push(msg.to_string());
    }
    fn on_debug_attack_in_village(&mut self, attacker: usize, target: usize) {
        self.village_hooks.push((attacker, target));
    }
    fn on_debug_out_of_half(&mut self, attacker: usize, target_backup: usize, target: usize) {
        self.out_of_half_hooks.push((attacker, target_backup, target));
    }
}

struct Rig {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    soa: BroadcastSoA,
    mob_pos_soa: MobPosSoA,
    sim_soa: SimTickSoA,
    item_list: ItemList,
    spells: SpellTable,
    attr: AttributeMap,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    npc_gen: Vec<NpcGenEntry>,
    rejects: TmRejects,
    gz: [(i32, i32, i32); MAX_GUILDZONE],
    cg: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    summon_max_hp: Vec<i32>,
    gz4_guild: i32,
    gz4_clan: i32,
    pista6_count: i32,
    rng: W2Rng,
}

impl Rig {
    fn new(use_soa: bool) -> Self {
        let mobs = vec![ServerMob::default(); 1200];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        users[1].mode = USER_PLAY;
        users[1].sock_active = true;
        let lang = LanguageTable::from_txt_bytes(
            b"207 _DD_PK\tPK %d +%d\n262 _NN_Incu\tIncu!\n264 _NN_Mount\tMountDied!\n280 _SN_Char\t%s charging\n281 _SN_Done\t%s took castle\n",
        );
        let mut spells = SpellTable::default();
        for id in 0..90 {
            spells.as_mut_slice()[id] = Spell {
                affect_type: ((id % 15) + 1) as i32,
                tick_type: if id == 10 { 1 } else { 20 },
                affect_value: 5,
                tick_value: 4,
                affect_time: 20,
                aggressive: i32::from(id % 2 == 0),
                instance_type: 2,
                ..Default::default()
            };
        }
        let mut npc_gen = vec![NpcGenEntry::default(); 4];
        npc_gen[0].segment_action[0][..3].copy_from_slice(b"Hi!");
        npc_gen[0].flee_action[0][..5].copy_from_slice(b"Flee!");
        let _ = EffectTable::parse_header("");
        let _ = use_soa;
        let mut mob_pos_soa = MobPosSoA::from_mobs(&mobs);
        mob_pos_soa.sync_all(&mobs);
        let mut sim_soa = SimTickSoA::with_capacity(mobs.len());
        sim_soa.sync_from_world(&mobs);
        let mut soa = BroadcastSoA::with_capacity(MAX_USER);
        soa.sync_from_world(&users, &mobs);
        Self {
            mobs,
            users,
            ground_items: Vec::new(),
            mob_grid: MobGrid::new(1024, 1664, 1280, 560),
            item_grid: ItemGrid::new(1024, 1664, 1280, 560),
            heights: HeightMap::new(1024, 1664, 1280, 560),
            soa,
            mob_pos_soa,
            sim_soa,
            item_list: ItemList::new(),
            spells,
            attr: AttributeMap::new(),
            lang,
            guild_names: GuildNameTable::new(),
            npc_gen,
            rejects: TmRejects::new(),
            gz: [(0, 0, 10), (0, 0, 11), (0, 0, 0), (0, 0, 0), (0, 0, 0)],
            cg: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_war: vec![0; 65_536],
            guild_ally: vec![0; 65_536],
            summon_max_hp: vec![500; 50],
            gz4_guild: 99,
            gz4_clan: 0,
            pista6_count: 5,
            rng: W2Rng::new(7),
        }
    }

    fn run<F: FnOnce(&mut SimContext<'_, '_>, &mut TestSimSink)>(&mut self, use_soa: bool, f: F) -> TestSimSink {
        if use_soa {
            self.soa.sync_from_world(&self.users, &self.mobs);
            self.mob_pos_soa.sync_all(&self.mobs);
            self.sim_soa.sync_from_world(&self.mobs);
        }
        let mut sink = TestSimSink::default();
        let mut world = DispatchWorld {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            soa: if use_soa { Some(&mut self.soa) } else { None },
            item_list: &self.item_list,
            lang: &self.lang,
            guild_names: &self.guild_names,
            rejects: &mut self.rejects,
            guild_zones_tax_charge: &self.gz,
            charged_guild_list: &self.cg,
            guild_war: &self.guild_war,
            guild_ally: &self.guild_ally,
            pista4_leaders: [0; 3],
            summon_max_hp: &self.summon_max_hp,
            npc_gen_resists: &[],
            current_time: 555,
            now_secs: 1000,
            server_index: 0,
            server_group: 0,
            br_state: 0,
            rvr_state: 0,
            castle_state: 2,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: 0,
        };
        let mut ctx = SimContext {
            world: &mut world,
            spells: &self.spells,
            attr: &self.attr,
            npc_gen: &self.npc_gen,
            valid_guild: 5,
            guild_zone4_charge_guild: &mut self.gz4_guild,
            guild_zone4_charge_clan: &mut self.gz4_clan,
            pista6_mob_count: &mut self.pista6_count,
            mob_pos_soa: if use_soa { Some(&mut self.mob_pos_soa) } else { None },
            sim_soa: if use_soa { Some(&mut self.sim_soa) } else { None },
            rng: &mut self.rng,
        };
        f(&mut ctx, &mut sink);
        sink
    }
}

fn mk_item(index: i16, e0: u8, v0: u8, e2: u8, v2: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect::default(),
            ItemEffect { effect: e2, value: v2 },
        ],
    }
}

#[test]
fn set_req_hp_mp_and_set_hp_dam_zero_padding() {
    assert_eq!(set_hp_dam_value(99_999), 32_767);
    assert_eq!(set_hp_dam_value(-99_999), -32_768);
    assert_eq!(set_hp_dam_value(-42), -42);

    let pkt = encode_set_hp_dam(MSG_SET_HP_DAM_OPCODE, 7, 123, 4500, 12_345);
    assert_eq!(pkt.len(), 20);
    assert_eq!(&pkt[18..20], &[0, 0]);
    assert_eq!(i16::from_le_bytes([pkt[16], pkt[17]]), 12_345);

    let mut users = vec![UserSessionView::default(); MAX_USER];
    let mut mobs = vec![ServerMob::default(); 5];
    set_req_hp(&mut users, &mut mobs, 0);
    set_req_mp(&mut users, &mut mobs, MAX_USER);

    users[1].req_hp = -10;
    users[1].req_mp = -5;
    mobs[1].mob.current_score.max_hp = 500;
    mobs[1].mob.current_score.hp = 999;
    mobs[1].mob.current_score.max_mp = 200;
    mobs[1].mob.current_score.mp = 400;
    set_req_hp(&mut users, &mut mobs, 1);
    set_req_mp(&mut users, &mut mobs, 1);
    assert_eq!(mobs[1].mob.current_score.hp, 500);
    assert_eq!(users[1].req_hp, 500);
    assert_eq!(mobs[1].mob.current_score.mp, 200);
    assert_eq!(users[1].req_mp, 200);
}

#[test]
fn regen_mob_castle_mount_egg_and_guilty_scalar_soa_parity() {
    for use_soa in [false, true] {
        let mut rig = Rig::new(use_soa);
        rig.mobs[1].mode = MOB_USER;
        rig.mobs[1].mob.mob_name[..4].copy_from_slice(b"Hero");
        rig.mobs[1].mob.guild = 10;
        rig.mobs[1].mob.guild_level = 9;
        rig.mobs[1].mob.clan = 7;
        rig.mobs[1].target_x = 1046;
        rig.mobs[1].target_y = 1690;
        rig.users[1].castle_status = 22;
        rig.users[1].unk_2736 = 449;
        rig.mobs[1].mob.carry[KILL_MARK].effects[0].effect = 70;
        rig.mobs[1].mob.carry[KILL_MARK].effects[1].effect = 1;
        rig.mobs[1].mob.equip[14] = mk_item(2305, 0, 0, EF_INCUDELAY, 2);

        rig.mobs[1010].mode = MOB_COMBAT;
        rig.mobs[1010].mob.clan = 4;
        rig.mobs[1010].current_target = 1;
        rig.mobs[1010].enemy_list[0] = 1;

        let sink = rig.run(use_soa, |ctx, s| regen_mob(ctx, s, 1));
        assert_eq!(sink.castle_finished, 1);
        assert!(sink.crowns_cleared >= 1);
        assert_eq!(rig.gz4_guild, 10);
        assert_eq!(rig.gz4_clan, 7);
        assert_eq!(rig.mobs[1010].mode, MOB_PEACE);
        assert_eq!(rig.mobs[1].mob.equip[14].effects[2].value, 1);
        assert_eq!(rig.mobs[1].mob.carry[KILL_MARK].effects[0].effect, 71);

        // Now test adult mount death + baby mount death + no-city castle reset.
        rig.mobs[1].target_x = 2000;
        rig.users[1].unk_2736 = 899;
        rig.mobs[1].mob.equip[14] = mk_item(2365, 50, 0, 2, 0);
        let _ = rig.run(use_soa, |ctx, s| regen_mob(ctx, s, 1));
        assert_eq!(rig.users[1].castle_status, 0);
        assert_eq!(rig.mobs[1].mob.equip[14].effects[0].effect, 0);

        rig.users[1].unk_2736 = 1349;
        rig.mobs[1].mob.equip[14] = mk_item(2331, 10, 0, 1, 0);
        let _ = rig.run(use_soa, |ctx, s| regen_mob(ctx, s, 1));
        assert_eq!(rig.mobs[1].mob.equip[14].effects[0].effect, 0);

        // Guilty = 0 + empty player bounds guard
        rig.run(use_soa, |ctx, s| regen_mob(ctx, s, 0));
    }
}

#[test]
fn set_affect_and_set_tick_guards_and_caps() {
    let mut rig = Rig::new(true);
    rig.mobs[1].mob.rsv = RSV_BLOCK;
    let mut denied = false;
    rig.run(true, |ctx, _| {
        denied = !set_affect(ctx, 1, 2, 100, 10) && !set_tick(ctx, 1, 2, 100, 10);
    });
    assert!(denied);

    rig.mobs[1].mob.rsv = 0;
    rig.mobs[1].affect[0].kind = 1;
    let mut capped = false;
    rig.run(true, |ctx, _| {
        let a = set_affect(ctx, 1, 1, 2_139_062_143, 55);
        let b = set_tick(ctx, 1, 10, 500_000_000, 33);
        let oob = set_affect(ctx, 0, 1, 100, 1) || set_tick(ctx, 999_999, 1, 100, 1);
        capped = a && b && !oob;
    });
    assert!(capped);
    assert_eq!(rig.mobs[1].affect[1].time, 2_139_062_143);
    assert_eq!(rig.mobs[1].affect[0].time, 2); // type 1 capped to 2
}

#[test]
fn process_affect_fada_poison_aura_face_and_summon_expiry() {
    for use_soa in [false, true] {
        let mut rig = Rig::new(use_soa);
        rig.attr.set_cell(2200 >> 2, 2100 >> 2, 0x40);
        rig.attr.set_cell(2204 >> 2, 2100 >> 2, 0x40);
        rig.users[1].pk_mode = 1;
        rig.mobs[1].mode = MOB_USER;
        rig.mobs[1].mob.guild = 10;
        rig.mobs[1].mob.equip[0] = mk_item(219, 0, 0, 0, 0);
        rig.mobs[1].mob.equip[13] = mk_item(1726, 0, 0, 0, 0);
        rig.mobs[1].mob.current_score.max_hp = 5000;
        rig.mobs[1].mob.current_score.hp = 4000;
        rig.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
        rig.mobs[1].target_x = 2200;
        rig.mobs[1].target_y = 2100;
        rig.mobs[1].current_target = 1005;
        rig.mobs[1].affect[0] = Affect {
            kind: 17,
            level: 10,
            value: 20,
            time: 5,
        };
        rig.mobs[1].affect[1] = Affect {
            kind: 20,
            level: 10,
            value: 0,
            time: 5,
        };
        rig.mobs[1].affect[2] = Affect {
            kind: 22,
            level: 5,
            value: 120,
            time: 1,
        };
        rig.mobs[1].affect[3] = Affect {
            kind: 23,
            level: 5,
            value: 120,
            time: 5,
        };
        rig.mobs[1].affect[4] = Affect {
            kind: 16,
            level: 0,
            value: 0,
            time: 1,
        };

        rig.mobs[1005].mode = MOB_PEACE;
        rig.mobs[1005].mob.clan = 2;
        rig.mobs[1005].mob.current_score.hp = 1000;
        rig.mobs[1005].target_x = 2200;
        rig.mobs[1005].target_y = 2100;
        rig.mob_grid.set(2200, 2100, 1);

        rig.mobs[1006].mode = MOB_PEACE;
        rig.mobs[1006].mob.clan = 2;
        rig.mobs[1006].mob.current_score.hp = 1000;
        rig.mobs[1006].target_x = 2199;
        rig.mobs[1006].target_y = 2099;
        rig.mob_grid.set(2199, 2099, 1006);

        rig.mobs[1007].mode = MOB_PEACE;
        rig.mobs[1007].mob.clan = 4;
        rig.mobs[1007].mob.current_score.max_hp = 500;
        rig.mobs[1007].mob.current_score.hp = 300;
        rig.mobs[1007].affect[0] = Affect {
            kind: 24,
            level: 0,
            value: 0,
            time: 1,
        };
        rig.mobs[1007].affect[1] = Affect {
            kind: 20,
            level: 5,
            value: 0,
            time: 2,
        };

        let sink = rig.run(use_soa, |ctx, s| {
            assert!(process_affect(ctx, s, 1));
            assert!(process_affect(ctx, s, 1007));
        });
        assert!(!sink.client_msgs.is_empty());
        assert!(sink.deleted.contains(&(1007, 3)));
        assert_eq!(rig.mobs[1].affect[4].kind, 0);
    }
}

#[test]
fn process_npc_movement_and_combat_cover_all_branches() {
    for use_soa in [false, true] {
        let mut rig = Rig::new(use_soa);
        // Idle HP <= 0 -> Log + DeleteMob(1)
        rig.mobs[1000].mode = MOB_IDLE;
        rig.mobs[1000].mob.current_score.hp = 0;
        // Idle healthy -> ProcessAffect + restore MobGrid
        rig.mobs[1006].mode = MOB_IDLE;
        rig.mobs[1006].mob.current_score.hp = 50;
        rig.mobs[1006].target_x = 2190;
        rig.mobs[1006].target_y = 2090;
        // Peace RuneQuest Lv6 rect -> Pista increment + DeleteMob(3)
        rig.mobs[1012].mode = MOB_PEACE;
        rig.mobs[1012].mob.current_score.hp = 50;
        rig.mobs[1012].generate_index = RUNEQUEST_LV6_MOB_INITIAL2;
        rig.mobs[1012].target_x = 3430;
        rig.mobs[1012].target_y = 1500;
        // Peace summon expiring/route_type 5 delete 0x100
        rig.mobs[1018].mode = MOB_PEACE;
        rig.mobs[1018].mob.current_score.hp = 50;
        rig.mobs[1018].route_type = 5;
        rig.mobs[1018].mob.equip[0] = mk_item(320, 0, 0, 0, 0);
        // Peace FleeAction at Progress == 4 must NOT panic/OOB!
        rig.mobs[1024].mode = MOB_PEACE;
        rig.mobs[1024].mob.current_score.hp = 50;
        rig.mobs[1024].route_type = 1;
        rig.mobs[1024].segment_progress = 4;
        rig.mobs[1024].wait_sec = 6;
        rig.mobs[1024].mob.base_score.attack_run = 1;
        rig.mobs[1024].target_x = 2200;
        rig.mobs[1024].target_y = 2100;
        rig.mobs[1024].segment_x = 2200;
        rig.mobs[1024].segment_y = 2100;
        // Peace RuneQuest Lv6 wait end 0x1_0000
        rig.mobs[1030].mode = MOB_PEACE;
        rig.mobs[1030].mob.current_score.hp = 50;
        rig.mobs[1030].route_type = 3;
        rig.mobs[1030].segment_progress = 4;
        rig.mobs[1030].wait_sec = 0;
        rig.mobs[1030].generate_index = RUNEQUEST_LV6_MOB_INITIAL;
        rig.mobs[1030].target_x = 2205;
        rig.mobs[1030].target_y = 2105;
        rig.mobs[1030].segment_x = 2205;
        rig.mobs[1030].segment_y = 2105;

        // Combat setup: Armia town attacker triggers village hook, mana shield & equip13[1937], kill!
        rig.mobs[1].mode = MOB_USER;
        rig.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        rig.mobs[1].mob.current_score.max_hp = 500;
        rig.mobs[1].mob.current_score.hp = 100;
        rig.mobs[1].mob.current_score.max_mp = 500;
        rig.mobs[1].mob.current_score.mp = 400;
        rig.mobs[1].affect[0] = Affect {
            kind: 18,
            level: 0,
            value: 0,
            time: 10,
        };
        rig.mobs[1].mob.equip[13] = mk_item(1937, 0, 5, 0, 0);
        rig.mobs[1].target_x = 2100;
        rig.mobs[1].target_y = 2100;

        rig.item_list.entries_mut()[900] = ItemListEntry {
            pos: 64,
            effects: {
                let mut a = [StaticEffect::default(); 12];
                a[0] = StaticEffect {
                    effect: i16::from(EF_RANGE),
                    value: 3,
                };
                a
            },
            compact_len: 1,
            compact_effects: {
                let mut a = [StaticEffect::default(); 12];
                a[0] = StaticEffect {
                    effect: i16::from(EF_RANGE),
                    value: 3,
                };
                a
            },
            ..ItemListEntry::default()
        };
        rig.mobs[1004].mode = MOB_COMBAT;
        rig.mobs[1004].mob.clan = 2;
        rig.mobs[1004].mob.current_score.max_hp = 500;
        rig.mobs[1004].mob.current_score.hp = 500;
        rig.mobs[1004].mob.current_score.damage = 600;
        rig.mobs[1004].mob.base_score.int_stat = 100;
        rig.mobs[1004].mob.base_score.dex_stat = 200;
        rig.mobs[1004].mob.equip[6] = mk_item(900, 0, 0, 0, 0);
        rig.mobs[1004].mob.short_skill = [255, 255, 255, 255];
        rig.mobs[1004].target_x = 2102;
        rig.mobs[1004].target_y = 2100;
        rig.mobs[1004].segment_x = 2102;
        rig.mobs[1004].segment_y = 2100;
        rig.mobs[1004].current_target = 1;
        rig.mobs[1004].enemy_list[0] = 1;

        // Combat Kefra boss (skill 109) + HP0 NPC
        rig.mobs[1008].mode = MOB_COMBAT;
        rig.mobs[1008].mob.current_score.hp = 0;
        rig.mobs[1016].mode = MOB_COMBAT;
        rig.mobs[1016].mob.clan = 2;
        rig.mobs[1016].mob.current_score.hp = 500;
        rig.mobs[1016].mob.base_score.int_stat = 100;
        rig.mobs[1016].mob.base_score.dex_stat = 200;
        rig.mobs[1016].mob.equip[6] = mk_item(900, 0, 0, 0, 0);
        rig.mobs[1016].mob.short_skill = [109, 109, 109, 255];
        rig.mobs[1016].target_x = 2104;
        rig.mobs[1016].target_y = 2100;
        rig.mobs[1016].segment_x = 2104;
        rig.mobs[1016].segment_y = 2100;
        rig.mobs[1016].current_target = 2;
        rig.mobs[1016].enemy_list[0] = 2;
        rig.mobs[2].mode = MOB_USER;
        rig.mobs[2].mob.current_score.hp = 500;
        rig.mobs[2].target_x = 2104;
        rig.mobs[2].target_y = 2100;

        let sink = rig.run(use_soa, |ctx, s| {
            process_npc_movement_tick(ctx, s, MAX_USER);
            process_npc_movement_tick(ctx, s, MAX_USER + 100_000);
            process_mob_combat_tick(ctx, s, 0, 0);
        });
        assert!(sink.deleted.contains(&(1000, 1)));
        assert!(sink.deleted.contains(&(1012, 3)));
        assert!(sink.deleted.contains(&(1018, 3)));
        assert!(sink.deleted.contains(&(1030, 3)));
        assert!(sink.deleted.contains(&(1008, 1)));
        assert_eq!(rig.mob_grid.get(2190, 2090), 1006);
        assert!(sink.village_hooks.contains(&(1004, 1)));
        assert_eq!(sink.mob_attacks.len(), 1);
        let _ = RUNEQUEST_LV2_MOB_INITIAL;
    }
}

#[test]
fn coverage_boost_slice6_branches() {
    for use_soa in [false, true] {
        let mut rig = Rig::new(use_soa);
        rig.attr.set_cell(2200 >> 2, 2100 >> 2, 0x40);
        // Fada edge guards: self-target, dead target, non-PK vs user, same-leader/guild, out-of-range
        rig.mobs[1].mode = MOB_USER;
        rig.mobs[1].mob.equip[13] = mk_item(753, 0, 0, 0, 0);
        rig.mobs[1].target_x = 2200;
        rig.mobs[1].target_y = 2100;
        rig.mobs[1].current_target = 1;
        rig.mobs[2].mode = MOB_USER;
        rig.mobs[2].mob.guild = 10;
        rig.mobs[1].mob.guild = 10;
        rig.mobs[2].target_x = 2250;
        rig.mobs[2].target_y = 2100;
        rig.run(use_soa, |ctx, s| {
            process_affect(ctx, s, 1);
            ctx.world.mobs[1].current_target = 9999;
            process_affect(ctx, s, 1);
            ctx.world.mobs[1].current_target = 2;
            ctx.world.users[1].pk_mode = 0;
            process_affect(ctx, s, 1);
            ctx.world.users[1].pk_mode = 1;
            process_affect(ctx, s, 1);
            ctx.world.mobs[1].mob.guild = 20;
            process_affect(ctx, s, 1);
            ctx.world.mobs[2].mob.guild = 21;
            process_affect(ctx, s, 1); // out-of-range resets current_target
            ctx.world.mobs[1].affect[0] = Affect {
                kind: 22,
                level: 5,
                value: 999,
                time: 5,
            };
            ctx.world.mobs[1].target_x = 2;
            ctx.world.mobs[1].target_y = 2;
            process_affect(ctx, s, 1);
        });

        // MobAI wake_party_on_aggro (0x1000_0000), 0x1 move, 0x10 FleeAction (progress=0), 0x2 summon teleport
        rig.mobs[1].mode = MOB_USER;
        rig.mobs[1].mob.clan = 7;
        rig.mobs[1].mob.guild = 55;
        rig.mobs[1].mob.current_score.hp = 5000;
        rig.mobs[1].target_x = 2200;
        rig.mobs[1].target_y = 2100;
        rig.mobs[1].party_list[0] = 1050;
        rig.mobs[1].party_list[1] = 1051;
        rig.mob_grid.set(2200, 2100, 1);
        rig.mobs[1050].mode = MOB_PEACE;
        rig.mobs[1050].mob.current_score.hp = 100;
        rig.mobs[1051].mode = MOB_PEACE;
        rig.mobs[1051].mob.current_score.hp = 0; // dead party follower cleanup!

        rig.mobs[1000].mode = MOB_PEACE;
        rig.mobs[1000].mob.clan = 8;
        rig.mobs[1000].mob.current_score.hp = 500;
        rig.mobs[1000].target_x = 2201;
        rig.mobs[1000].target_y = 2100;
        rig.mobs[1000].segment_x = 2201;
        rig.mobs[1000].segment_y = 2100;
        rig.mobs[1000].party_list[0] = 1060;
        rig.mobs[1000].party_list[1] = 1061;
        rig.mobs[1060].mode = MOB_PEACE;
        rig.mobs[1060].mob.current_score.hp = 100;
        rig.mobs[1061].mode = MOB_PEACE;
        rig.mobs[1061].mob.current_score.hp = 0;

        // 0x10 FleeAction progress=0
        rig.mobs[1006].mode = MOB_PEACE;
        rig.mobs[1006].mob.current_score.hp = 100;
        rig.mobs[1006].route_type = 1;
        rig.mobs[1006].segment_progress = 0;
        rig.mobs[1006].wait_sec = 6;
        rig.mobs[1006].mob.base_score.attack_run = 1;
        rig.mobs[1006].target_x = 2210;
        rig.mobs[1006].target_y = 2100;
        rig.mobs[1006].segment_x = 2210;
        rig.mobs[1006].segment_y = 2100;

        // 0x2 summon teleport (route_type = 5, dis >= 13)
        rig.mobs[1012].mode = MOB_PEACE;
        rig.mobs[1012].mob.current_score.hp = 100;
        rig.mobs[1012].route_type = 5;
        rig.mobs[1012].leader = 1;
        rig.mobs[1012].summoner = 1;
        rig.mobs[1012].mob.equip[0] = mk_item(320, 0, 0, 0, 0);
        rig.mobs[1012].target_x = 2225;
        rig.mobs[1012].target_y = 2100;

        // 0x1 move patrol
        rig.mobs[1018].mode = MOB_PEACE;
        rig.mobs[1018].mob.current_score.hp = 100;
        rig.mobs[1018].route_type = 1;
        rig.mobs[1018].target_x = 2212;
        rig.mobs[1018].target_y = 2112;
        rig.mobs[1018].segment_x = 2216;
        rig.mobs[1018].segment_y = 2112;
        rig.mobs[1018].segment_list_x[0] = 2216;
        rig.mobs[1018].segment_list_y[0] = 2112;

        // Combat: 0x20 delete (route_type 5 leader 0), friendly prune, leash (0x10), chase (0x1), step-back (0x100), teleport (0x2)
        rig.mobs[1004].mode = MOB_COMBAT;
        rig.mobs[1004].mob.current_score.hp = 100;
        rig.mobs[1004].route_type = 5;
        rig.mobs[1004].leader = 0;
        rig.mobs[1004].current_target = 1;
        rig.mobs[1004].enemy_list[0] = 1;

        // Clan 4 combat hitting adult-mount player + Equip[13]=786 + skill 33 + Mana Shield
        rig.item_list.entries_mut()[900] = ItemListEntry {
            pos: 64,
            effects: {
                let mut a = [StaticEffect::default(); 12];
                a[0] = StaticEffect {
                    effect: i16::from(EF_RANGE),
                    value: 3,
                };
                a
            },
            compact_len: 1,
            compact_effects: {
                let mut a = [StaticEffect::default(); 12];
                a[0] = StaticEffect {
                    effect: i16::from(EF_RANGE),
                    value: 3,
                };
                a
            },
            ..ItemListEntry::default()
        };
        rig.mobs[3].mode = MOB_USER;
        rig.users[3].mode = USER_PLAY;
        rig.mobs[3].mob.clan = 7;
        rig.mobs[3].mob.guild = 77;
        rig.mobs[3].mob.current_score.max_hp = 5000;
        rig.mobs[3].mob.current_score.hp = 5000;
        rig.mobs[3].mob.current_score.max_mp = 500;
        rig.mobs[3].mob.current_score.mp = 400;
        rig.mobs[3].mob.equip[13] = mk_item(786, 0, 4, 0, 0);
        rig.mobs[3].mob.equip[14] = mk_item(2365, 50, 0, 20, 0);
        rig.mobs[3].target_x = 2202;
        rig.mobs[3].target_y = 2102;
        rig.mobs[3].party_list[0] = 1070;
        rig.mobs[1070].mode = MOB_PEACE;
        rig.mobs[1070].mob.current_score.hp = 0;

        rig.mobs[1008].mode = MOB_COMBAT;
        rig.mobs[1008].mob.clan = 4;
        rig.mobs[1008].mob.current_score.hp = 500;
        rig.mobs[1008].mob.current_score.damage = 400;
        rig.mobs[1008].mob.base_score.int_stat = 100;
        rig.mobs[1008].mob.base_score.dex_stat = 200;
        rig.mobs[1008].mob.equip[6] = mk_item(900, 0, 0, 0, 0);
        rig.mobs[1008].mob.short_skill = [33, 33, 33, 255];
        rig.mobs[1008].target_x = 2203;
        rig.mobs[1008].target_y = 2102;
        rig.mobs[1008].segment_x = 2203;
        rig.mobs[1008].segment_y = 2102;
        rig.mobs[1008].current_target = 3;
        rig.mobs[1008].enemy_list[0] = 3;

        // Combat step-back (0x100) + chase (0x1) + leash (0x10)
        rig.item_list.entries_mut()[901] = ItemListEntry {
            pos: 64,
            effects: {
                let mut a = [StaticEffect::default(); 12];
                a[0] = StaticEffect {
                    effect: i16::from(EF_RANGE),
                    value: 10,
                };
                a
            },
            compact_len: 1,
            compact_effects: {
                let mut a = [StaticEffect::default(); 12];
                a[0] = StaticEffect {
                    effect: i16::from(EF_RANGE),
                    value: 10,
                };
                a
            },
            ..ItemListEntry::default()
        };
        rig.mobs[1016].mode = MOB_COMBAT;
        rig.mobs[1016].mob.clan = 2;
        rig.mobs[1016].mob.current_score.hp = 500;
        rig.mobs[1016].mob.base_score.int_stat = 100;
        rig.mobs[1016].mob.base_score.dex_stat = 0; // force step-back 0x100!
        rig.mobs[1016].mob.equip[6] = mk_item(901, 0, 0, 0, 0);
        rig.mobs[1016].target_x = 2204;
        rig.mobs[1016].target_y = 2102;
        rig.mobs[1016].segment_x = 2204;
        rig.mobs[1016].segment_y = 2102;
        rig.mobs[1016].current_target = 3;
        rig.mobs[1016].enemy_list[0] = 3;

        rig.mobs[1020].mode = MOB_COMBAT;
        rig.mobs[1020].mob.clan = 2;
        rig.mobs[1020].mob.current_score.hp = 500;
        rig.mobs[1020].mob.base_score.int_stat = 100;
        rig.mobs[1020].target_x = 2230; // outside leash -> 0x10!
        rig.mobs[1020].target_y = 2102;
        rig.mobs[1020].segment_x = 2200;
        rig.mobs[1020].segment_y = 2102;
        rig.mobs[1020].current_target = 3;
        rig.mobs[1020].enemy_list[0] = 3;

        // Out-of-half combat hook + NPC->NPC clan4 mount kill
        rig.mobs[1024].mode = MOB_COMBAT;
        rig.mobs[1024].mob.clan = 2;
        rig.mobs[1024].mob.current_score.hp = 500;
        rig.mobs[1024].mob.base_score.int_stat = 100;
        rig.mobs[1024].mob.base_score.dex_stat = 200;
        rig.mobs[1024].mob.equip[6] = mk_item(901, 0, 0, 0, 0);
        rig.mobs[1024].mob.equip[6] = mk_item(900, 0, 0, 0, 0);
        rig.mobs[1024].target_x = 2215;
        rig.mobs[1024].target_y = 2115;
        rig.mobs[1024].segment_x = 2215;
        rig.mobs[1024].segment_y = 2115;
        rig.mobs[1024].current_target = 1080;
        rig.mobs[1024].enemy_list[0] = 1080;
        rig.mobs[1080].mode = MOB_PEACE;
        rig.mobs[1080].mob.clan = 4;
        rig.mobs[1080].mob.current_score.hp = 10;
        rig.mobs[1080].target_x = 2238;
        rig.mobs[1080].target_y = 2115;

        let sink = rig.run(use_soa, |ctx, s| {
            process_npc_movement_tick(ctx, s, MAX_USER);
            process_mob_combat_tick(ctx, s, 0, 0);
        });
        assert!(!sink.deleted.is_empty());
        assert!(!sink.battles.is_empty());
        assert!(!sink.teleports.is_empty());
    }
}

#[test]
fn coverage_boost_slice6_remaining() {
    let mut rig = Rig::new(true);
    // Affect slots in remainder chunk [24..32] + default debug hooks on SimTickSink + SimTickSoA::remove_from_combat(<MAX_USER)
    rig.mobs[1].affect[25] = Affect {
        kind: 17,
        level: 5,
        value: 10,
        time: 5,
    };
    assert_ne!(SimTickSoA::compute_affect_mask(&rig.mobs[1]), 0);
    rig.sim_soa.remove_from_combat(1);
    let mut bare_sink = TestSimSink::default();
    SimTickSink::on_debug_attack_in_village(&mut bare_sink, 1000, 1);
    SimTickSink::on_debug_out_of_half(&mut bare_sink, 1000, 1, 1);

    // MobAI 0x1000 random walk (route_type = 4 finishes wait and returns 0x1000? Or wait: route_type=0 with Wait==0 returns 0x1000!)
    rig.mobs[1000].mode = MOB_PEACE;
    rig.mobs[1000].mob.current_score.hp = 100;
    rig.mobs[1000].route_type = 0;
    rig.mobs[1000].segment_progress = 4;
    rig.mobs[1000].target_x = 2205;
    rig.mobs[1000].target_y = 2105;
    rig.mobs[1000].segment_x = 2205;
    rig.mobs[1000].segment_y = 2105;

    // MobCombat: RuneQuest Lv6 delete, Sec16 affect, 0x1 chase, 0x2 summon teleport, Parry -3, Equip[13]=1936, dead target, NPC->NPC send_score
    rig.mobs[1016].mode = MOB_COMBAT;
    rig.mobs[1016].mob.current_score.hp = 100;
    rig.mobs[1016].generate_index = RUNEQUEST_LV6_MOB_INITIAL2;
    rig.mobs[1016].target_x = 3430;
    rig.mobs[1016].target_y = 1500;

    rig.mobs[2].mode = MOB_USER;
    rig.mobs[2].mob.clan = 7;
    rig.mobs[2].mob.guild = 88;
    rig.mobs[2].mob.current_score.max_hp = 5000;
    rig.mobs[2].mob.current_score.hp = 5000;
    rig.mobs[2].mob.equip[13] = mk_item(1936, 0, 5, 0, 0);
    rig.mobs[2].parry = 1000;
    rig.mobs[2].target_x = 2220;
    rig.mobs[2].target_y = 2110;

    // 0x1 chase (dis > range)
    rig.mobs[1004].mode = MOB_COMBAT;
    rig.mobs[1004].mob.clan = 2;
    rig.mobs[1004].mob.current_score.hp = 500;
    rig.mobs[1004].mob.base_score.int_stat = 100;
    rig.mobs[1004].target_x = 2210;
    rig.mobs[1004].target_y = 2110;
    rig.mobs[1004].segment_x = 2210;
    rig.mobs[1004].segment_y = 2110;
    rig.mobs[1004].current_target = 2;
    rig.mobs[1004].enemy_list[0] = 2;

    // 0x2 combat summon teleport (route_type = 5, dis >= 20)
    rig.mobs[1008].mode = MOB_COMBAT;
    rig.mobs[1008].mob.clan = 2;
    rig.mobs[1008].mob.current_score.hp = 500;
    rig.mobs[1008].route_type = 5;
    rig.mobs[1008].leader = 2;
    rig.mobs[1008].summoner = 2;
    rig.mobs[1008].target_x = 2190;
    rig.mobs[1008].target_y = 2110;
    rig.mobs[1008].current_target = 1055;
    rig.mobs[1008].enemy_list[0] = 1055;
    rig.mobs[1055].mode = MOB_PEACE;
    rig.mobs[1055].mob.clan = 5;
    rig.mobs[1055].mob.current_score.hp = 500;
    rig.mobs[1055].target_x = 2190;
    rig.mobs[1055].target_y = 2110;

    // 1012 hits high-parry player 2 + learned_skill/rsv attack_dex bonuses + Equip[13]=1936
    rig.item_list.entries_mut()[900] = ItemListEntry {
        pos: 64,
        effects: {
            let mut a = [StaticEffect::default(); 12];
            a[0] = StaticEffect {
                effect: i16::from(EF_RANGE),
                value: 3,
            };
            a
        },
        compact_len: 1,
        compact_effects: {
            let mut a = [StaticEffect::default(); 12];
            a[0] = StaticEffect {
                effect: i16::from(EF_RANGE),
                value: 3,
            };
            a
        },
        ..ItemListEntry::default()
    };
    rig.mobs[1012].mode = MOB_COMBAT;
    rig.mobs[1012].mob.clan = 2;
    rig.mobs[1012].mob.current_score.hp = 500;
    rig.mobs[1012].mob.current_score.damage = 500;
    rig.mobs[1012].mob.learned_skill[0] = 0x0100_0000;
    rig.mobs[1012].mob.rsv = 0x40;
    rig.mobs[1012].mob.base_score.int_stat = 100;
    rig.mobs[1012].mob.base_score.dex_stat = 200;
    rig.mobs[1012].mob.equip[6] = mk_item(900, 0, 0, 0, 0);
    rig.mobs[1012].target_x = 2221;
    rig.mobs[1012].target_y = 2110;
    rig.mobs[1012].segment_x = 2221;
    rig.mobs[1012].segment_y = 2110;
    rig.mobs[1012].current_target = 2;
    rig.mobs[1012].enemy_list[0] = 2;

    // 1020 friendly prune (same guild)
    rig.mobs[1020].mode = MOB_COMBAT;
    rig.mobs[1020].mob.guild = 88;
    rig.mobs[1020].mob.current_score.hp = 100;
    rig.mobs[1020].current_target = 2;
    rig.mobs[1020].enemy_list[0] = 2;

    // 1024 NPC->NPC combat (hits target >= MAX_USER -> send_score)
    rig.mobs[1024].mode = MOB_COMBAT;
    rig.mobs[1024].mob.clan = 2;
    rig.mobs[1024].mob.current_score.hp = 500;
    rig.mobs[1024].mob.current_score.damage = 200;
    rig.mobs[1024].mob.base_score.int_stat = 100;
    rig.mobs[1024].mob.base_score.dex_stat = 200;
    rig.mobs[1024].mob.equip[6] = mk_item(900, 0, 0, 0, 0);
    rig.mobs[1024].target_x = 2225;
    rig.mobs[1024].target_y = 2125;
    rig.mobs[1024].segment_x = 2225;
    rig.mobs[1024].segment_y = 2125;
    rig.mobs[1024].current_target = 1066;
    rig.mobs[1024].enemy_list[0] = 1066;
    rig.mobs[1066].mode = MOB_PEACE;
    rig.mobs[1066].mob.clan = 4;
    rig.mobs[1066].mob.current_score.hp = 500;
    rig.mobs[1066].target_x = 2226;
    rig.mobs[1066].target_y = 2125;

    let sink = rig.run(true, |ctx, s| {
        process_npc_movement_tick(ctx, s, MAX_USER);
        process_mob_combat_tick(ctx, s, 0, 0);
        // Trigger high-parry miss vs 2 AND equip13=1936 damage branch with parry=0
        ctx.world.mobs[2].parry = 0;
        process_mob_combat_tick(ctx, s, 0, 0);
    });
    assert!(sink.deleted.contains(&(1016, 3)));
    assert!(!sink.teleports.is_empty());
}

#[test]
fn slice6_workload_and_cli_smoke() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    if tree.exists() {
        let data = Slice6GameData::load_game_tree(&tree).expect("game-tree");
        let (ds, cs) = run_workload_slice6(3, 1, &data, false);
        let (da, ca) = run_workload_slice6(3, 1, &data, true);
        assert_eq!(ds, da);
        assert_eq!(cs, ca);
    }
    let bin = env!("CARGO_BIN_EXE_tmsrv-core-cli");
    let err = std::process::Command::new(bin).arg("--slice6").output().expect("cli");
    assert!(!err.status.success());
    if tree.exists() {
        let ok = std::process::Command::new(bin)
            .args(["--slice6", "--soa", tree.to_str().unwrap(), "2", "1"])
            .output()
            .expect("cli");
        assert!(ok.status.success());
    }
}
