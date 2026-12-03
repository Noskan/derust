//! Comprehensive integration tests for Slice 13 (`ProcessClientMessage`, account & combat/movement handlers).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_MORTAL;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::dispatch::DispatchSink;
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::TmMetricId;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::client_packets::{
    MSG_APPLY_BONUS_SIZE, MSG_CREATE_CHARACTER_SIZE, MSG_DELETE_CHARACTER_SIZE, MSG_MESSAGE_LOG_SIZE, MSG_MOTION_SIZE,
    MSG_REQ_TRANSPER_SIZE, MSG_SET_SHORT_SKILL_SIZE, MsgAccountLogin,
};
use tmsrv_core::packets::{MSG_ACTION_SIZE, write_header};
use tmsrv_core::systems::client_account::{exec_msg_account_secure, exec_msg_req_transper, exec_msg_restart};
use tmsrv_core::systems::client_action::exec_msg_action;
use tmsrv_core::systems::client_combat_misc::{
    exec_msg_apply_bonus, exec_msg_motion, exec_msg_pk_mode, exec_msg_set_short_skill,
};
use tmsrv_core::systems::client_message::process_client_message;
use tmsrv_core::systems::client_state::{ClientMessageContext, ClientMessageSink, ClientRuntimeState};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::client_message_tables::*;
use tmsrv_core::tables::db_message_tables::{SKIPCHECKTICK, USER_SELCHAR};
use tmsrv_core::tables::item_tables::CLASS_MASTER_CELESTIAL;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::sec_timer_tables::USER_ACCEPT;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    MAX_GUILDZONE, MAX_LEVEL, MAX_MOB, MAX_SERVER, MAX_USER, MOB_USER, MSG_ACTION_OPCODE, MSG_MOTION_OPCODE,
    MSG_UPDATE_SCORE_OPCODE, USER_PLAY, VIEWGRIDX,
};
use tmsrv_core::workload_slice13::{Slice13GameData, run_workload_slice13};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[inline]
fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[derive(Default)]
struct TestClientSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    logs: Vec<String>,
    crack_logs: Vec<String>,
    delegated: Vec<u16>,
    billing_calls: usize,
    flushed: usize,
}

impl DispatchSink for TestClientSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _conn: usize) {}
    fn on_do_teleport(&mut self, _mob: usize, _x: i32, _y: i32) {}
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, _: usize, _: i32) {}
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestClientSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        1
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        1
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_packets.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, _tag: &str, _ip: u32) {
        self.logs.push(msg.to_owned());
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestClientSink {
    fn on_crack_log(&mut self, _conn: usize, msg: &str) {
        self.crack_logs.push(msg.to_owned());
    }
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        self.billing_calls += 1;
        1
    }
    fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {
        self.flushed += 1;
    }
}

impl ClientMessageSink for TestClientSink {
    fn on_delegate_opcode(&mut self, opcode: u16, _conn: usize, _raw: &[u8]) {
        self.delegated.push(opcode);
    }
}

fn make_lang() -> LanguageTable {
    LanguageTable::from_txt_bytes(
        b"34 _NN_SelectCharacter\tSelect char\n\
36 _NN_Version_Not_Match_Rerun\tVersion %d mismatch\n\
37 _NN_3_Tims_Wrong_Pass\tWrong 3x\n\
38 _NN_Wait_Checking_Billing\tWait bill\n\
39 _DN_Not_Allowed_Account\tBlocked %d\n\
40 _NN_Using_Other_Server_Group\tOther group\n\
46 _NN_Newbie_zone\tNewbie\n\
47 _NN_Only_Guild_Members\tGuild only\n\
105 _NN_Maximum_Point_Now\tMax now\n\
106 _NN_Maximum_Point_200_Now\tMax 200\n\
107 _NN_Cant_Learn_Other_Class_Skill\tOther class\n\
108 _NN_Not_Enough_Skill_Point\tNo pts\n\
109 _NN_Already_Learned_It\tAlready\n\
110 _NN_Need_More_Level_To_Learn\tNeed lv\n\
111 _NN_Need_More_Mastery_To_Learn\tNeed mast\n\
172 _NN_OnlyVillage\tOnly village\n\
191 _NN_Reconnect\tReconnect\n\
204 _DN_D_Cost\tCost %d\n\
206 _NN_Child_Pay\tChild pay\n\
331 _NN_Cant_trade_pkmode\tCant trade pk\n\
402 _NN_Only_OneSkillLearn\tOnly one 8th\n\
403 _NN_Befor_LearnSkill\tBefore learn\n",
    )
}

fn with_harness(
    init: impl FnOnce(&mut ClientMessageContext<'_, '_, '_>),
    run: impl FnOnce(&mut ClientMessageContext<'_, '_, '_>, &mut TestClientSink),
) {
    with_harness_full(|_, _, _| {}, init, run);
}

fn with_harness_full(
    setup_tables: impl FnOnce(&mut AttributeMap, &mut tmsrv_core::tables::item_list::ItemList, &mut SpellTable),
    init: impl FnOnce(&mut ClientMessageContext<'_, '_, '_>),
    run: impl FnOnce(&mut ClientMessageContext<'_, '_, '_>, &mut TestClientSink),
) {
    let mut mobs = vec![ServerMob::default(); MAX_MOB];
    let mut users = vec![UserSessionView::default(); MAX_USER];
    let mut gi = vec![];
    let mut mg = MobGrid::new(0, 0, 4096, 4096);
    let mut ig = ItemGrid::new(0, 0, 4096, 4096);
    let mut hm = HeightMap::new(0, 0, 4096, 4096);
    hm.cells_mut().fill(2);
    let mut il = tmsrv_core::tables::item_list::ItemList::new();
    let lang = make_lang();
    let mut gn = GuildNameTable::new();
    let mut rj = TmRejects::default();
    let mut ginfo = vec![GuildInfo::default(); 64];
    let mut gw = vec![];
    let mut ga = vec![];
    let mut pista = [PistaRoom::default(); 7];
    let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
    let mut rng = W2Rng::new(7);
    let mut ws = WorldEventState::default();
    let mut attr = AttributeMap::default();
    let mut spells = SpellTable::default();
    spells.as_mut_slice()[73].mana_spent = 50;
    spells.as_mut_slice()[1].skill_point = 10;
    setup_tables(&mut attr, &mut il, &mut spells);
    let mut ss = SessionRuntimeState::default();
    let mut cs = ClientRuntimeState::default();

    let mut wctx = WorldEventContext {
        mobs: &mut mobs,
        users: &mut users,
        ground_items: &mut gi,
        mob_grid: &mut mg,
        item_grid: &mut ig,
        heights: &hm,
        item_list: &il,
        lang: &lang,
        guild_names: &mut gn,
        rejects: &mut rj,
        guild_info: &mut ginfo,
        guild_war: &mut gw,
        guild_ally: &mut ga,
        pista: &mut pista,
        charged_guild_list: &cg,
        tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
        state: &mut ws,
        broadcast_soa: None,
        event_soa: None,
        rng: &mut rng,
        use_soa: false,
    };
    let mut sctx = SessionContext {
        world: &mut wctx,
        attr: &attr,
        spells: &spells,
        session: &mut ss,
        soa: None,
    };
    let mut ctx = ClientMessageContext {
        sess: &mut sctx,
        client: &mut cs,
    };
    init(&mut ctx);
    let mut sink = TestClientSink::default();
    run(&mut ctx, &mut sink);
}

fn std_pkt(size: usize, op: i16, id: i16, tick: u32) -> Vec<u8> {
    let mut b = vec![0u8; size];
    write_header(&mut b, size as u16, op, id, tick);
    b
}

#[test]
fn dispatcher_guards_rejects_metrics_and_delegation() {
    with_harness(
        |ctx| {
            ctx.sess.world.users[1].mode = USER_PLAY;
            ctx.sess.world.users[1].sock_active = true;
            ctx.sess.world.users[1].account_name[..5].copy_from_slice(b"HERO1");
        },
        |ctx, sink| {
            // Short slice ignored safely
            process_client_message(ctx, sink, 1, &[0u8; 4], false);
            // Invalid header ID
            process_client_message(ctx, sink, 1, &std_pkt(12, MSG_PING_OPCODE, -1, 0), false);
            assert!(sink.logs.iter().any(|l| l.starts_with("err,packet Type:")));
            // Ping
            process_client_message(ctx, sink, 1, &std_pkt(12, MSG_PING_OPCODE, 1, 0), false);
            assert_eq!(ctx.sess.world.users[1].last_receive_time, 0);
            // Short packet metric & log for conn=0 vs conn=1
            let mut sh = std_pkt(52, MSG_ACTION_OPCODE, 1, 0);
            wr_u16(&mut sh, 0, 12);
            process_client_message(ctx, sink, 1, &sh, false);
            process_client_message(ctx, sink, 0, &sh, false);
            assert_eq!(ctx.client.metrics.values()[TmMetricId::RejectedShort as usize], 2.0);
            // SKIPCHECKTICK dropped for client, allowed for is_server=true
            process_client_message(
                ctx,
                sink,
                1,
                &std_pkt(12, MSG_UPDATE_SCORE_OPCODE, 1, SKIPCHECKTICK as u32),
                false,
            );
            assert_eq!(ctx.sess.world.users[1].num_error, 0);
            process_client_message(
                ctx,
                sink,
                1,
                &std_pkt(12, MSG_UPDATE_SCORE_OPCODE, 1, SKIPCHECKTICK as u32),
                true,
            );
            assert_eq!(ctx.sess.world.users[1].num_error, 2);
            // UpdateScore as client records reject
            process_client_message(ctx, sink, 1, &std_pkt(12, MSG_UPDATE_SCORE_OPCODE, 1, 100), false);
            assert_eq!(
                ctx.sess.world.rejects.count("UpdateScore", Some("pacote_do_servidor")),
                1
            );
            // Delegated opcode
            process_client_message(ctx, sink, 1, &std_pkt(168, 0x0367, 1, 100), false);
            assert_eq!(sink.delegated, vec![0x0367]);
            // Unknown opcode
            process_client_message(ctx, sink, 1, &std_pkt(12, 0x02E6, 1, 100), false);
            assert_eq!(ctx.sess.world.rejects.count("sem_handler", Some("tipo_0x2e6")), 1);
            // ServerDown >= 120 drops
            ctx.client.server_down = 120;
            process_client_message(ctx, sink, 1, &std_pkt(12, 0x02E6, 1, 100), false);
            assert_eq!(ctx.sess.world.rejects.count("sem_handler", Some("tipo_0x2e6")), 1);
            ctx.client.reset();
            assert_eq!(ctx.client.server_down, 0);
        },
    );
}

#[test]
fn account_handlers_cover_all_login_char_and_admin_branches() {
    with_harness(
        |ctx| {
            ctx.sess.world.users[5].mode = USER_ACCEPT;
            ctx.sess.world.users[5].ip = 0x7F00_0001;
            ctx.sess.world.users[6].mode = USER_SELCHAR;
            ctx.sess.session.billing = 2;
            ctx.sess.session.ext[6].sel_char.score[0].level = 50;
            ctx.sess.world.state.free_exp = 35;
        },
        |ctx, sink| {
            // Admin reserved conn safely rejected without OOB panic even for conn=0 or conn>=990
            let login_pkt = MsgAccountLogin {
                version: APP_VERSION,
                force: 0,
                mac: [1, 2, 3, 4],
                account_name: *b"  testAcc\0\0\0\0\0\0\0",
            }
            .encode(MSG_ACCOUNT_LOGIN_OPCODE, 995, 10);
            process_client_message(ctx, sink, 995, &login_pkt, false);
            assert!(sink.flushed >= 1);

            // Version mismatch -> CloseUser
            let mut bad_ver = login_pkt;
            wr_i16(&mut bad_ver, 6, 5);
            wr_i32(&mut bad_ver, 96, 123);
            process_client_message(ctx, sink, 5, &bad_ver, false);
            assert!(sink.flushed >= 2);

            // Valid AccountLogin uppercases token -> USER_LOGIN
            ctx.sess.world.users[5].mode = USER_ACCEPT;
            let mut ok_login = login_pkt;
            wr_i16(&mut ok_login, 6, 5);
            process_client_message(ctx, sink, 5, &ok_login, false);
            assert_eq!(ctx.sess.world.users[5].mode, USER_LOGIN);
            assert_eq!(&ctx.sess.world.users[5].account_name[..8], b"TESTACC\0");
            assert_eq!(sink.db_packets.len(), 1);

            // CharacterLogin: billing=2 Unk_1816 == 0 -> SendBilling, timeout sets Unk_1816=5, child pay denies
            let mut cl = std_pkt(36, MSG_CHARACTER_LOGIN_OPCODE, 6, 10);
            wr_i32(&mut cl, 12, 0);
            process_client_message(ctx, sink, 6, &cl, false);
            assert_eq!(sink.billing_calls, 1);

            ctx.sess.session.ext[6].unk_2732 = 10;
            ctx.sess.session.sec_counter = 50;
            process_client_message(ctx, sink, 6, &cl, false);
            assert_eq!(ctx.sess.session.ext[6].unk_1816, 5);

            ctx.sess.world.users[6].unk_2728 = 1;
            ctx.client.g_hour = 3;
            process_client_message(ctx, sink, 6, &cl, false);
            assert_eq!(ctx.sess.world.rejects.count("CharacterLogin", Some("Child_Pay")), 1);

            // Wrong mode logs charlogin not user_selchar
            ctx.client.g_hour = 12;
            ctx.sess.world.users[6].mode = USER_ACCEPT;
            process_client_message(ctx, sink, 6, &cl, false);
            assert!(
                sink.logs
                    .iter()
                    .any(|l| l.starts_with("err,charlogin not user_selchar"))
            );

            // CreateCharacter wrong mode & DeleteCharacter wrong mode
            let mut cc = std_pkt(MSG_CREATE_CHARACTER_SIZE, MSG_CREATE_CHARACTER_OPCODE, 6, 10);
            cc[16..20].copy_from_slice(b"Hero");
            process_client_message(ctx, sink, 6, &cc, false);
            let mut dc = std_pkt(MSG_DELETE_CHARACTER_SIZE, MSG_DELETE_CHARACTER_OPCODE, 6, 10);
            dc[16..20].copy_from_slice(b"Hero");
            process_client_message(ctx, sink, 6, &dc, false);
            assert!(sink.logs.iter().any(|l| l.starts_with("err,delchar not user_selchar")));

            // MessageLog control char cleaning
            let mut ml = std_pkt(MSG_MESSAGE_LOG_SIZE, MSG_MESSAGE_LOG_OPCODE, 6, 10);
            ml[12..18].copy_from_slice(b"hi\x01\n\x07!");
            process_client_message(ctx, sink, 6, &ml, false);
            assert!(sink.logs.iter().any(|l| l == "clienterr,hi   !"));

            // Restart non-play + clan 8 in RvR
            process_client_message(ctx, sink, 6, &std_pkt(12, MSG_RESTART_OPCODE, 6, 10), false);
            ctx.sess.world.users[6].mode = USER_PLAY;
            ctx.sess.world.mobs[6].mode = MOB_USER;
            ctx.sess.world.mobs[6].mob.clan = 8;
            ctx.sess.world.mobs[6].target_x = 1100;
            ctx.sess.world.mobs[6].target_y = 2000;
            process_client_message(ctx, sink, 6, &std_pkt(12, MSG_RESTART_OPCODE, 6, 10), false);
            assert!((1237..=1240).contains(&ctx.sess.world.mobs[6].target_x));

            // ReqTransper wrong mode
            ctx.sess.session.transper_character = 1;
            let rt = std_pkt(MSG_REQ_TRANSPER_SIZE, MSG_REQ_TRANSPER_CLIENT_OPCODE, 6, 10);
            process_client_message(ctx, sink, 6, &rt, false);
            assert!(sink.logs.iter().any(|l| l.starts_with("err,transper not user_selchar")));
        },
    );
}

#[test]
fn apply_bonus_action_pkmode_motion_and_short_skill_cover_branches() {
    with_harness(
        |ctx| {
            ctx.sess.world.users[1].mode = USER_PLAY;
            ctx.sess.world.mobs[1].mode = MOB_USER;
            ctx.sess.world.mobs[1].mob.base_score.hp = 100;
            ctx.sess.world.mobs[1].mob.base_score.max_hp = 100;
            ctx.sess.world.mobs[1].mob.base_score.mp = 200;
            ctx.sess.world.mobs[1].mob.base_score.max_mp = 200;
            ctx.sess.world.mobs[1].mob.current_score.hp = 100;
            ctx.sess.world.mobs[1].mob.current_score.mp = 200;
            ctx.sess.world.mobs[1].mob.current_score.attack_run = 0x06;
            ctx.sess.world.mobs[1].mob.base_score.level = 10;
            ctx.sess.world.mobs[1].mob.current_score.level = 10;
            ctx.sess.world.mobs[1].mob.score_bonus = 305;
            ctx.sess.world.mobs[1].mob.special_bonus = 5;
            ctx.sess.world.mobs[1].mob.skill_bonus = 100;
            ctx.sess.world.mobs[1].mob.coin = 10_000_000;
            ctx.sess.world.mobs[1].mob.learned_skill[0] = 0x7F;
            ctx.sess.world.mobs[1].target_x = 2100;
            ctx.sess.world.mobs[1].target_y = 2100;
            ctx.sess.world.mob_grid.set(2100, 2100, 1);

            ctx.sess.world.users[2].mode = USER_PLAY;
            ctx.sess.world.mobs[2].mode = MOB_USER;
            ctx.sess.world.mobs[2].mob.current_score.hp = 100;
            ctx.sess.world.mobs[2].target_x = 2101;
            ctx.sess.world.mobs[2].target_y = 2100;
            ctx.sess.world.mob_grid.set(2101, 2100, 2);
        },
        |ctx, sink| {
            // ApplyBonus ScoreBonus >= 300 adds 100 Int + 200 MaxMp
            let mut ab = std_pkt(MSG_APPLY_BONUS_SIZE, MSG_APPLY_BONUS_OPCODE, 1, 100);
            wr_i16(&mut ab, 12, 0);
            wr_i16(&mut ab, 14, 1);
            process_client_message(ctx, sink, 1, &ab, false);
            assert_eq!(ctx.sess.world.mobs[1].mob.score_bonus, 205);
            assert_eq!(ctx.sess.world.mobs[1].mob.base_score.int_stat, 100);

            // BonusType 1 out of bound + max_special_level cap
            wr_i16(&mut ab, 12, 1);
            wr_i16(&mut ab, 14, 9);
            process_client_message(ctx, sink, 1, &ab, false);
            assert!(sink.logs.iter().any(|l| l.contains("Special, out of boundary")));

            // BonusType 2 8th skill coin check -> _DN_D_Cost
            wr_i16(&mut ab, 12, 2);
            wr_i16(&mut ab, 14, 5007);
            wr_u16(&mut ab, 16, MAX_USER as u16);
            process_client_message(ctx, sink, 1, &ab, false);
            assert!(sink.packets.iter().any(|(_, p)| p.len() > 20));

            // 8th skill learn succeeds when gold >= 50M
            ctx.sess.world.mobs[1].mob.coin = 60_000_000;
            ctx.sess.world.mobs[1].mob.current_score.level = 100;
            process_client_message(ctx, sink, 1, &ab, false);
            assert_ne!(ctx.sess.world.mobs[1].mob.learned_skill[0] & (1 << 7), 0);

            // Second 8th skill rejected -> Only_OneSkillLearn
            wr_i16(&mut ab, 14, 5015);
            process_client_message(ctx, sink, 1, &ab, false);
            assert_eq!(
                ctx.sess.world.rejects.count("ApplyBonus", Some("Only_OneSkillLearn")),
                1
            );

            // Motion dead crack + valid broadcast
            let mut mt = std_pkt(MSG_MOTION_SIZE, MSG_MOTION_OPCODE, 1, 100);
            wr_i16(&mut mt, 12, 3);
            process_client_message(ctx, sink, 1, &mt, false);
            assert!(sink.logs.iter().any(|l| l.starts_with("etc,motion motion:3")));

            // SetShortSkill
            let mut ss = std_pkt(MSG_SET_SHORT_SKILL_SIZE, MSG_SET_SHORT_SKILL_OPCODE, 1, 100);
            ss[12..16].copy_from_slice(&[1, 2, 3, 4]);
            ss[16..32].fill(9);
            process_client_message(ctx, sink, 1, &ss, false);
            assert_eq!(ctx.sess.world.mobs[1].mob.short_skill, [1, 2, 3, 4]);
            assert_eq!(ctx.sess.session.ext[1].short_skill, [9; 16]);

            // Action blocked cell completely surrounded -> snapback
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx != 0 || dy != 0 {
                        ctx.sess.world.mob_grid.set(2101 + dx, 2100 + dy, 3);
                    }
                }
            }
            ctx.sess.world.state.current_time = 200_000;
            ctx.sess.session.ext[1].last_action_tick = 0;
            let mut act = std_pkt(MSG_ACTION_SIZE, MSG_ACTION3_OPCODE, 1, 200_000);
            wr_i16(&mut act, 48, 2101);
            wr_i16(&mut act, 50, 2100);
            process_client_message(ctx, sink, 1, &act, false);
            // Illusion timing check < 900ms
            act[8..12].copy_from_slice(&200_100u32.to_le_bytes());
            process_client_message(ctx, sink, 1, &act, false);
            assert!(sink.logs.iter().any(|l| l.contains("900ms limit")));

            // NewbieEventServer PKMode sets parm = 1
            ctx.sess.world.state.newbie_event_server = 1;
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
            let _ = CLASS_MASTER_MORTAL;
            process_client_message(ctx, sink, 1, &std_pkt(16, MSG_PK_MODE_OPCODE, 1, 200_000), false);
            assert!(sink.logs.iter().any(|l| l.starts_with("etc,pkmode")));
        },
    );
}

#[test]
fn real_game_tree_workload_slice13_scalar_equals_soa() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tree = manifest_dir.join("../../build/linux/game-tree");
    let data = Slice13GameData::load_game_tree(&tree).expect("load Slice 13 game-tree");
    let (d_scalar, c_scalar) = run_workload_slice13(&data, 3, 1, false);
    let (d_soa, c_soa) = run_workload_slice13(&data, 3, 1, true);
    assert_eq!(d_scalar, d_soa);
    assert_eq!(c_scalar, c_soa);
}

#[test]
fn client_action_combat_and_account_remaining_branches() {
    with_harness_full(
        |attr, il, spells| {
            // Attr 0x80 at (3500, 3500) -> cell (875, 875)
            attr.set_cell(3500 >> 2, 3500 >> 2, 0x80);
            // Attr 0x20 at Arzan guild zone area (get_guild_zone(2500, 1700) >= 0) or just set around 2600, 1700?
            // Let's set 0x20 across a few tiles in guild zone 0 (2096, 2100 -> wait get_guild_zone checks guildzone coords, let's check world/mod.rs or test city coord 2500, 1700? Better: fill zone 2048..2176? No! 2100,2100 is village; let's check both 3504 and guildzone)
            attr.set_cell(2560 >> 2, 1700 >> 2, 0x20);
            attr.set_cell(3360 >> 2, 1080 >> 2, 0x20);
            il.entries_mut()[5001].req_lvl = 50;
            il.entries_mut()[5002].req_int = 100;
            spells.as_mut_slice()[2].skill_point = 500;
        },
        |ctx| {
            ctx.sess.world.users[1].mode = USER_PLAY;
            ctx.sess.world.users[1].account_name[..4].copy_from_slice(b"COV1");
            ctx.sess.world.mobs[1].mode = MOB_USER;
            ctx.sess.world.mobs[1].mob.mob_name[..4].copy_from_slice(b"CovM");
            ctx.sess.world.mobs[1].mob.base_score.hp = 200;
            ctx.sess.world.mobs[1].mob.base_score.max_hp = 200;
            ctx.sess.world.mobs[1].mob.base_score.mp = 200;
            ctx.sess.world.mobs[1].mob.base_score.max_mp = 200;
            ctx.sess.world.mobs[1].mob.current_score.hp = 200;
            ctx.sess.world.mobs[1].mob.current_score.mp = 200;
            ctx.sess.world.mobs[1].mob.current_score.level = 10;
            ctx.sess.world.mobs[1].mob.base_score.level = 10;
            ctx.sess.world.mobs[1].mob.current_score.attack_run = 6;
            ctx.sess.world.mobs[1].target_x = 2100;
            ctx.sess.world.mobs[1].target_y = 2100;
            ctx.sess.world.mob_grid.set(2100, 2100, 1);
            ctx.sess.world.state.free_exp = 5;
            ctx.sess.session.ext[1].last_action_tick = 0;

            ctx.sess.world.users[2].mode = USER_PLAY;
            ctx.sess.world.mobs[2].mode = MOB_USER;
        },
        |ctx, sink| {
            // 1. Direct OOB & short-slice guards for account / combat / action
            exec_msg_account_secure(sink, 0, &[0u8; 32]);
            exec_msg_account_secure(sink, MAX_USER, &[0u8; 32]);
            exec_msg_restart(ctx, sink, MAX_USER);
            exec_msg_req_transper(ctx, sink, MAX_USER, &[0u8; 52]);
            exec_msg_req_transper(ctx, sink, 1, &[0u8; 8]);
            exec_msg_apply_bonus(ctx, sink, MAX_USER, &[0u8; 20]);
            exec_msg_apply_bonus(ctx, sink, 1, &[0u8; 4]);
            exec_msg_pk_mode(ctx, sink, MAX_USER, &[0u8; 16]);
            exec_msg_motion(ctx, sink, MAX_USER, &[0u8; 20]);
            exec_msg_motion(ctx, sink, 1, &[0u8; 4]);
            exec_msg_set_short_skill(ctx, MAX_USER, &[0u8; 32]);
            exec_msg_action(ctx, sink, MAX_USER, &[0u8; 52]);
            exec_msg_action(ctx, sink, 1, &[0u8; 8]);

            // Restart RvR clan 7
            ctx.sess.world.mobs[1].mob.clan = 7;
            ctx.sess.world.mobs[1].target_x = 1100;
            ctx.sess.world.mobs[1].target_y = 2000;
            exec_msg_restart(ctx, sink, 1);
            assert!((1061..=1063).contains(&ctx.sess.world.mobs[1].target_x));

            // Move player back to 2100, 2100
            ctx.sess
                .world
                .mob_grid
                .set(ctx.sess.world.mobs[1].target_x, ctx.sess.world.mobs[1].target_y, 0);
            ctx.sess.world.mobs[1].target_x = 2100;
            ctx.sess.world.mobs[1].target_y = 2100;
            ctx.sess.world.mob_grid.set(2100, 2100, 1);

            // 2. ApplyBonus remaining branches: zero bonus early returns
            let mut ab = std_pkt(MSG_APPLY_BONUS_SIZE, MSG_APPLY_BONUS_OPCODE, 1, 100);
            wr_i16(&mut ab, 12, 0);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);
            wr_i16(&mut ab, 12, 1);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);

            // SpecialBonus: learned_skill bit 7 allows 255, celestial += 1200, max_point_now, max_point_200_now
            ctx.sess.world.mobs[1].mob.special_bonus = 10;
            ctx.sess.world.mobs[1].mob.learned_skill[0] = 1 << 7;
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
            ctx.sess.world.mobs[1].mob.base_score.special[1] = 255;
            wr_i16(&mut ab, 12, 1);
            wr_i16(&mut ab, 14, 1);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);
            // Lower special_level cap (mortal lv 10 -> cap 33 >> 1 = 16) -> NN_MAXIMUM_POINT_NOW
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
            exec_msg_apply_bonus(ctx, sink, 1, &ab);

            // ApplySkillLearn branches
            wr_i16(&mut ab, 12, 2);
            wr_i16(&mut ab, 14, 5001);
            wr_u16(&mut ab, 16, 1); // target_id < MAX_USER -> invalid target
            exec_msg_apply_bonus(ctx, sink, 1, &ab);
            wr_u16(&mut ab, 16, MAX_USER as u16);

            // Wrong class
            ctx.sess.world.mobs[1].mob.class = 1;
            exec_msg_apply_bonus(ctx, sink, 1, &ab);
            ctx.sess.world.mobs[1].mob.class = 0;

            // Not enough skill point (normal & celestial override)
            wr_i16(&mut ab, 14, 5002);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
            exec_msg_apply_bonus(ctx, sink, 1, &ab);
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;

            // 8th skill without prerequisite 7 skills -> NN_BEFOR_LEARN_SKILL
            ctx.sess.world.mobs[1].mob.learned_skill[0] = 0;
            ctx.sess.world.mobs[1].mob.skill_bonus = 100;
            wr_i16(&mut ab, 14, 5007);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);

            // Low level -> NN_NEED_MORE_LEVEL_TO_LEARN
            wr_i16(&mut ab, 14, 5001);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);

            // Motion when dead -> add_crack_error + send_hp_mode
            ctx.sess.world.mobs[1].mob.current_score.hp = 0;
            let mt = std_pkt(MSG_MOTION_SIZE, MSG_MOTION_OPCODE, 1, 100);
            exec_msg_motion(ctx, sink, 1, &mt);
            exec_msg_apply_bonus(ctx, sink, 1, &ab);

            // 3. Action guards: mode != USER_PLAY, hp == 0, trade_opponent_id, trade_mode
            let mut act = std_pkt(MSG_ACTION_SIZE, MSG_ACTION_OPCODE, 1, 200_000);
            ctx.sess.world.users[1].mode = USER_ACCEPT;
            exec_msg_action(ctx, sink, 1, &act);
            ctx.sess.world.users[1].mode = USER_PLAY;
            exec_msg_action(ctx, sink, 1, &act); // hp == 0
            ctx.sess.world.mobs[1].mob.current_score.hp = 200;

            ctx.sess.session.ext[1].trade_opponent_id = 2;
            exec_msg_action(ctx, sink, 1, &act);
            ctx.sess.session.ext[1].trade_opponent_id = 0;
            ctx.sess.world.users[1].trade_mode = 1;
            exec_msg_action(ctx, sink, 1, &act);
            ctx.sess.world.users[1].trade_mode = 0;

            // Celestial area recall (cx=9, cy=1 -> 1200, 200)
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
            ctx.sess.world.mobs[1].mob.current_score.level = 190;
            ctx.sess.world.mobs[1].target_x = 1200;
            ctx.sess.world.mobs[1].target_y = 200;
            exec_msg_action(ctx, sink, 1, &act);
            ctx.sess.world.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
            ctx.sess.world.mobs[1].mob.current_score.level = 10;

            // Check illusion/timing: MSG_ACTION3 crack abort, low mp, 15000ms limit; MSG_ACTION 900ms & 15000ms; MSG_ACTION2 double stop
            ctx.sess.world.mobs[1].target_x = 2100;
            ctx.sess.world.mobs[1].target_y = 2100;
            ctx.sess.world.state.current_time = 200_000;
            ctx.sess.session.ext[1].last_action_tick = 0;
            ctx.sess.session.ext[1].last_illusion_tick = 0;
            let mut ill = std_pkt(MSG_ACTION_SIZE, MSG_ACTION3_OPCODE, 1, 200_000);
            ctx.sess.world.mobs[1].mob.current_score.mp = 0;
            exec_msg_action(ctx, sink, 1, &ill); // insufficient mp
            ctx.sess.world.mobs[1].mob.current_score.mp = 200;
            ill[8..12].copy_from_slice(&500_000u32.to_le_bytes());
            exec_msg_action(ctx, sink, 1, &ill); // 15000ms limit on ACTION3
            ctx.sess.world.mobs[1].mob.class = 3;
            ctx.sess.world.mobs[1].mob.learned_skill[0] = 2;
            ctx.sess.world.users[1].num_error = 2_000_000_000;
            ctx.sess.world.mobs[1].mob.class = 0;
            exec_msg_action(ctx, sink, 1, &ill); // crack abort on ACTION3

            // MSG_ACTION 900ms & 15000ms limit (restore USER_PLAY after char_logout)
            ctx.sess.world.users[1].num_error = 0;
            ctx.sess.world.users[1].mode = USER_PLAY;
            ctx.sess.world.mobs[1].mode = MOB_USER;
            ctx.sess.session.ext[1].last_illusion_tick = 200_000;
            act[8..12].copy_from_slice(&200_100u32.to_le_bytes());
            exec_msg_action(ctx, sink, 1, &act); // 900ms on ACTION1
            act[8..12].copy_from_slice(&500_000u32.to_le_bytes());
            exec_msg_action(ctx, sink, 1, &act); // 15000ms on ACTION1

            // MSG_ACTION2 double stop
            ctx.sess.session.ext[1].last_move = i32::from(MSG_ACTION2_OPCODE);
            let stop = std_pkt(MSG_ACTION_SIZE, MSG_ACTION2_OPCODE, 1, 205_000);
            exec_msg_action(ctx, sink, 1, &stop);
            ctx.sess.session.ext[1].last_move = 0;

            // Zone / grid checks: reset timing
            ctx.sess.session.ext[1].last_action_tick = SKIPCHECKTICK;
            // 2x VIEWGRID snapback
            wr_i16(&mut act, 48, 2100 + (VIEWGRIDX as i16) * 2 + 5);
            wr_i16(&mut act, 50, 2100);
            exec_msg_action(ctx, sink, 1, &act);

            // Pista 2 teleport
            ctx.sess.world.mobs[1].target_x = 3380;
            ctx.sess.world.mobs[1].target_y = 1430;
            wr_i16(&mut act, 48, 3385);
            wr_i16(&mut act, 50, 1435);
            exec_msg_action(ctx, sink, 1, &act);

            // Out-of-4096 grid check (set target near 0)
            ctx.sess.world.mobs[1].target_x = 2;
            ctx.sess.world.mobs[1].target_y = 2;
            wr_i16(&mut act, 48, 0);
            wr_i16(&mut act, 50, 2);
            exec_msg_action(ctx, sink, 1, &act);

            // only_trade outside village -> NN_ONLY_VILLAGE
            ctx.sess.world.mobs[1].target_x = 1800;
            ctx.sess.world.mobs[1].target_y = 1800;
            ctx.sess.world.users[1].only_trade = 1;
            wr_i16(&mut act, 48, 1802);
            wr_i16(&mut act, 50, 1802);
            exec_msg_action(ctx, sink, 1, &act);
            ctx.sess.world.users[1].only_trade = 0;

            // Newbie zone (attr & 0x80 at 3500, 3500)
            ctx.sess.world.mobs[1].target_x = 3498;
            ctx.sess.world.mobs[1].target_y = 3500;
            wr_i16(&mut act, 48, 3500);
            wr_i16(&mut act, 50, 3500);
            exec_msg_action(ctx, sink, 1, &act);

            // Guild zone (attr & 0x20 at 2560, 1700)
            ctx.sess.world.mobs[1].target_x = 2558;
            ctx.sess.world.mobs[1].target_y = 1700;
            ctx.sess.world.mobs[1].mob.guild = 9;
            wr_i16(&mut act, 48, 2560);
            wr_i16(&mut act, 50, 1700);
            exec_msg_action(ctx, sink, 1, &act);

            // Route merchant bits (`raw_ch` 1..=9) + blocked illusion send_set_hp_mp
            ctx.sess.world.mobs[1].target_x = 2100;
            ctx.sess.world.mobs[1].target_y = 2100;
            wr_i16(&mut act, 48, 2105);
            wr_i16(&mut act, 50, 2100);
            act[24] = b'1';
            act[25] = 0;
            act[26] = b'1'; // len=1, route[1]==0, route[2] unused? wait route[len].wrapping_add(3).wrapping_sub(48): if route[0]=b'1', len=1, route[1] is 0 -> Wait: route[len] would be 0! Wait: len == MAX_ROUTE (24) vs route[len]: let's check line 334!
            exec_msg_action(ctx, sink, 1, &act);

            // Blocked cell on MSG_ACTION3 -> send_set_hp_mp
            ctx.sess.world.mobs[1].mob.current_score.level = MAX_LEVEL as i16;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    ctx.sess.world.mob_grid.set(2106 + dx, 2100 + dy, 3);
                }
            }
            ctx.sess.world.mob_grid.set(2105, 2100, 1);
            wr_i16(&mut ill, 48, 2106);
            wr_i16(&mut ill, 50, 2100);
            exec_msg_action(ctx, sink, 1, &ill);
        },
    );
}
