//! Comprehensive integration tests for Slice 12 (`ProcessDBMessage` + `CUser` + `Server` session core/lifecycle).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::account_types::{Mob, MobExtra, SelChar};
use dbsrv_core::protocol::mob_codec::{encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, ItemHandoff};
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, CLASS_MASTER_ARCH, CLASS_MASTER_SCELESTIAL, MAX_AFFECT, MAX_CARGO, MOB_SIZE, MOBEXTRA_SIZE,
    NAME_LENGTH, SCORE_SIZE,
};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::db_login_packets::{
    DbCnfAccountLogin, DbCnfCharacterLogin, MSG_CNF_CHARACTER_LOGIN_SIZE, MSG_CNF_CLIENT_CHARACTER_LOGIN_SIZE,
    MSG_CNF_DELETE_CHARACTER_SIZE, MSG_CNF_NEW_CHARACTER_SIZE, MSG_DB_CNF_ACCOUNT_LOGIN_SIZE, decode_sel_char,
    encode_cnf_client_character_login, encode_sel_char,
};
use tmsrv_core::packets::db_packets::{
    MSG_CNF_CAPSULE_INFO_SIZE, MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE, MSG_DB_CLIENT_MESSAGE_SIZE,
    MSG_DB_CNF_SERVER_CHANGE_SIZE, MSG_DB_NOTICE_SIZE, MSG_DB_SAVING_QUIT_SIZE, MSG_DB_SEND_DONATE_SIZE,
    MSG_DB_SEND_ITEM_SIZE, MSG_GUILD_REPORT_SIZE, MSG_MAGIC_TRUMPET_SIZE, MSG_NP_NOTICE_SIZE, MSG_REQ_TRANSPER_SIZE,
    MSG_SAVE_MOB_SIZE, MSG_SEND_EXP_RANKING_SIZE, SaveMobPayload, decode_affects_wire, decode_check_primary_account,
    decode_db_send_donate, decode_db_send_item, decode_guild_report, decode_header, encode_affects_wire,
    encode_save_mob, encode_standard_parm3, patch_i32_field, rewrite_packet_header,
};
use tmsrv_core::packets::send_packets::MSG_MESSAGE_BOX_OK_SIZE;
use tmsrv_core::packets::write_header;
use tmsrv_core::systems::db_message::process_db_message;
use tmsrv_core::systems::session_core::{
    add_crack_error, add_fail_account, add_item_handoff, check_fail_account, clear_crown, do_remove_hide,
    do_remove_samaritano, get_angle, get_empty_user, get_length, get_user_by_name, get_user_from_socket, is_free,
    is_imple, set_req_hp, set_req_mp, take_handoffs,
};
use tmsrv_core::systems::session_lifecycle::{
    char_logout, close_user, cuser_close_user, do_great_teleport, do_summon, do_teleport, remove_trade, save_user,
};
use tmsrv_core::systems::session_state::{
    SessionContext, SessionRuntimeState, SessionSink, SessionSoA, UserSessionExt,
};
use tmsrv_core::systems::world_event_state::{
    WorldEventContext, WorldEventSink, WorldEventSoA, WorldEventState, WorldEventTime,
};
use tmsrv_core::tables::db_message_tables::*;
use tmsrv_core::tables::effects::{EF_DAMAGE, EF_DAMAGEADD, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::sec_timer_tables::{USER_ACCEPT, USER_EMPTY, USER_LOGIN, USER_SAVING4QUIT};
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use tmsrv_core::tables::{MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_SERVER, MAX_USER, MOB_USER, USER_PLAY};
use tmsrv_core::workload_slice12::{Slice12GameData, run_workload_slice12};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[derive(Default)]
struct SessSink {
    pkts: Vec<(usize, Vec<u8>)>,
    db_pkts: Vec<Vec<u8>>,
    logs: Vec<(String, String)>,
    cracks: Vec<(usize, String)>,
    billing: Vec<(usize, i32, i32)>,
    put_items: Vec<(usize, i16, bool)>,
    imples: Vec<(usize, i32, String)>,
    closed_socks: Vec<usize>,
    flushed_socks: Vec<usize>,
    deleted_mobs: Vec<(usize, i32)>,
}

impl DispatchSink for SessSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        self.pkts.push((conn, msg.to_vec()));
        if flush {
            self.flushed_socks.push(conn);
        }
        true
    }
    fn on_close_user(&mut self, _conn: usize) {}
    fn on_do_teleport(&mut self, _mob: usize, _x: i32, _y: i32) {}
    fn on_set_req_hp(&mut self, _users: &mut [UserSessionView], _mobs: &[ServerMob], _conn: usize) {}
    fn on_set_req_mp(&mut self, _users: &mut [UserSessionView], _mobs: &[ServerMob], _conn: usize) {}
    fn on_set_circlet_sub_god(&mut self, _conn: usize) {}
    fn on_do_item_level(&mut self, _conn: usize) {}
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deleted_mobs.push((mob, reason));
    }
    fn on_generate_summon(&mut self, _conn: usize, _summon_id: i32, _item: &Item, _num: i32) {}
}

impl WorldEventSink for SessSink {
    fn on_do_great_teleport(&mut self, _mob: usize, _x: i32, _y: i32) {}
    fn on_generate_mob(&mut self, _gen_idx: i32, _pos_x: i32, _pos_y: i32) {}
    fn on_create_mob(&mut self, _name: &[u8], _pos_x: i32, _pos_y: i32, _dir: &[u8], _kind: i32) {}
    fn on_update_world_item(&mut self, _gi: &mut [GroundItem], _gate: usize, _state: i32, _oh: &mut i32) -> i32 {
        1
    }
    fn on_create_ground_item(&mut self, _x: i32, _y: i32, _item: &Item, _rot: i32, _cr: i32) -> i32 {
        1
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_pkts.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, _ip: u32) {
        self.logs.push((msg.to_owned(), tag.to_owned()));
    }
    fn on_process_client_message(&mut self, _conn: usize, _msg: &[u8], _is_srv: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _gn: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _time: WorldEventTime) {}
}

impl SessionSink for SessSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.cracks.push((conn, msg.to_owned()));
    }
    fn on_send_billing(&mut self, conn: usize, _account: &[u8], code: i32, flag: i32) -> i32 {
        self.billing.push((conn, code, flag));
        1
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool {
        self.put_items.push((conn, item.index, b_stack));
        true
    }
    fn on_process_imple(&mut self, conn: usize, level: i32, cmd: &str) {
        self.imples.push((conn, level, cmd.to_owned()));
    }
    fn on_close_socket(&mut self, conn: usize) {
        self.closed_socks.push(conn);
    }
    fn on_flush_socket(&mut self, conn: usize) {
        self.flushed_socks.push(conn);
    }
}

fn cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}

fn lang_table() -> LanguageTable {
    LanguageTable::from_txt_bytes(
        b"23 _NN_Bad_Network_Packets\tBad packets\n\
130 _NN_Try_Reconnect\tTry reconnect\n\
131 _NN_No_Account_With_That_Name\tNo account\n\
132 _SN_Blocked_Account\tBlocked %s\n\
133 _NN_Wrong_Password\tWrong password\n\
134 _NN_Your_Account_From_Others\tFrom others\n\
161 _NN_Disabled_Account\tDisabled\n\
172 _NN_OnlyVillage\tOnly village\n\
174 _NN_Only_Once_Per_Day\tOnce per day\n\
178 _NN_My_King_Bless1\tKing bless\n\
272 _NN_Item_Arrived\tArrived\n\
307 _NN_NoEmptySlot\tNo slot\n\
378 _SN_End_Khepra\tKefra %s\n\
404 _NN_Cash_ChargeOk\tCash ok\n\
430 _NN_CANT_USE_ID\tCant use id\n\
455 _NN_KINGDOM_BLUE\tBlue\n\
456 _NN_KINGDOM_RED\tRed\n\
506 _SN_KINGDOMWAR_DROP_\tRvR %s\n\
522 _NN_MAC_Block\tMAC block\n",
    )
}

struct Env {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground: Vec<GroundItem>,
    mg: MobGrid,
    ig: ItemGrid,
    hm: HeightMap,
    il: ItemList,
    lang: LanguageTable,
    gn: GuildNameTable,
    rj: TmRejects,
    gi: Vec<GuildInfo>,
    gw: Vec<u16>,
    ga: Vec<u16>,
    pista: [PistaRoom; 7],
    charged: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    ss: SessionRuntimeState,
    bsoa: BroadcastSoA,
    esoa: WorldEventSoA,
    ssoa: SessionSoA,
    attr: AttributeMap,
    spells: SpellTable,
    rng: W2Rng,
}

impl Env {
    fn new() -> Self {
        let mut hm = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        hm.cells_mut().fill(2);
        let mut il = ItemList::new();
        let mut eff = EffectTable::parse_header("");
        let _ = &mut eff;
        il.entries_mut()[801].pos = 64;
        il.entries_mut()[802].pos = 192;
        Self {
            mobs: vec![ServerMob::default(); MAX_USER + 16],
            users: vec![UserSessionView::default(); MAX_USER],
            ground: vec![GroundItem::default(); 8],
            mg: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            ig: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            hm,
            il,
            lang: lang_table(),
            gn: GuildNameTable::new(),
            rj: TmRejects::default(),
            gi: vec![GuildInfo::default(); 64],
            gw: vec![0; 64],
            ga: vec![0; 64],
            pista: [PistaRoom::default(); 7],
            charged: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            ss: SessionRuntimeState::default(),
            bsoa: BroadcastSoA::with_capacity(MAX_USER),
            esoa: WorldEventSoA::with_capacity(16),
            ssoa: SessionSoA::default(),
            attr: AttributeMap::default(),
            spells: SpellTable::default(),
            rng: W2Rng::new(7),
        }
    }

    fn run<R>(&mut self, use_soa: bool, f: impl FnOnce(&mut SessionContext<'_, '_>) -> R) -> R {
        self.ws.guild_zones = DEFAULT_GUILD_ZONES;
        if use_soa {
            self.bsoa.sync_from_world(&self.users, &self.mobs[..MAX_USER]);
            self.ssoa.sync_from_world(&self.users, &self.mobs, &self.ss.ext);
        }
        let mut wctx = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground,
            mob_grid: &mut self.mg,
            item_grid: &mut self.ig,
            heights: &self.hm,
            item_list: &self.il,
            lang: &self.lang,
            guild_names: &mut self.gn,
            rejects: &mut self.rj,
            guild_info: &mut self.gi,
            guild_war: &mut self.gw,
            guild_ally: &mut self.ga,
            pista: &mut self.pista,
            charged_guild_list: &self.charged,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.ws,
            broadcast_soa: use_soa.then_some(&mut self.bsoa),
            event_soa: use_soa.then_some(&mut self.esoa),
            rng: &mut self.rng,
            use_soa,
        };
        let mut ctx = SessionContext {
            world: &mut wctx,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.ss,
            soa: use_soa.then_some(&mut self.ssoa),
        };
        f(&mut ctx)
    }
}

#[test]
fn wire_codecs_roundtrip_and_short_packet_guards() {
    assert!(decode_header(&[0; 11]).is_none());
    let std3 = encode_standard_parm3(MSG_DB_SET_INDEX_OPCODE, 0, 77, 10, 20, 30);
    assert_eq!(decode_header(&std3), Some((24, MSG_DB_SET_INDEX_OPCODE, 0, 77)));

    let mut affs = [Affect::default(); MAX_AFFECT];
    affs[0] = Affect {
        kind: 28,
        level: 3,
        value: 42,
        time: 99,
    };
    let mut abuf = [0u8; MAX_AFFECT * 8];
    encode_affects_wire(&affs, &mut abuf);
    assert_eq!(decode_affects_wire(&abuf)[0], affs[0]);

    let mob = Mob::default();
    let cargo = [Item::empty(); MAX_CARGO];
    let extra = MobExtra::default();
    let mut ho = [ItemHandoff {
        from_account: [0; ACCOUNTNAME_LENGTH],
        from_char: 0,
        from_carry: 0,
        item: Item::empty(),
    }; MAX_ITEM_HANDOFF];
    ho[0].from_account[..3].copy_from_slice(b"SRC");
    ho[0].from_carry = 5;
    ho[0].item = Item::new(412, [ItemEffect::default(); 3]);
    let pkt = encode_save_mob(&SaveMobPayload {
        opcode: MSG_DB_SAVE_MOB_OPCODE,
        conn: 4,
        client_tick: 123,
        slot: 2,
        mob: &mob,
        cargo: &cargo,
        coin: 9000,
        short_skill: &[7; 16],
        account_name: b"ACC01\0\0\0\0\0\0\0\0\0\0\0",
        export: 1,
        extra: &extra,
        affect: &affs,
        donate: 55,
        handoff_count: 25,
        handoffs: &ho,
    });
    assert_eq!(pkt.len(), MSG_SAVE_MOB_SIZE);
    assert_eq!(i32::from_le_bytes(pkt[2900..2904].try_into().unwrap()), 16);

    assert!(decode_guild_report(&[0; MSG_GUILD_REPORT_SIZE - 1]).is_none());
    let mut grp = vec![0u8; MSG_GUILD_REPORT_SIZE];
    wr_i32(&mut grp, 12 + 4 * 4, 42);
    assert_eq!(decode_guild_report(&grp).unwrap()[0][4], 42);

    assert!(decode_check_primary_account(&[0; 43]).is_none());
    let mut pri = vec![0u8; MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE];
    pri[12..17].copy_from_slice(b"ALPHA");
    wr_i32(&mut pri, 28, 11);
    assert_eq!(decode_check_primary_account(&pri).unwrap().1[0], 11);

    assert!(decode_db_send_item(&[0; 39]).is_none());
    let mut si = vec![0u8; MSG_DB_SEND_ITEM_SIZE];
    wr_i32(&mut si, 12, 3);
    encode_item(&Item::new(747, [ItemEffect::default(); 3]), &mut si[32..40]);
    assert_eq!(decode_db_send_item(&si).unwrap().2.index, 747);

    assert!(decode_db_send_donate(&[0; 35]).is_none());
    let mut dn = vec![0u8; MSG_DB_SEND_DONATE_SIZE];
    wr_i32(&mut dn, 32, 777);
    assert_eq!(decode_db_send_donate(&dn).unwrap().2, 777);

    assert_eq!(patch_i32_field(&[1, 2], 4, 9), vec![1, 2]);
    assert_eq!(&patch_i32_field(&std3, 12, 99)[12..16], &99i32.to_le_bytes());
    let rw_short = rewrite_packet_header(&[1, 2], 16, None, None, 55);
    assert_eq!(rw_short.len(), 16);

    assert_eq!(decode_sel_char(&[0; 10]).coin, [0; 4]);
    let mut sel = SelChar::default();
    sel.coin[1] = 888;
    sel.guild[2] = 17;
    sel.exp[3] = 123456;
    sel.home_town_x[0] = 2100;
    let mut sb = [0u8; 840];
    encode_sel_char(&sel, &mut sb);
    let sel2 = decode_sel_char(&sb);
    assert_eq!(
        (sel2.coin[1], sel2.guild[2], sel2.exp[3], sel2.home_town_x[0]),
        (888, 17, 123456, 2100)
    );

    assert!(DbCnfAccountLogin::decode(&[0; 100]).is_none());
    let mut al = vec![0u8; MSG_DB_CNF_ACCOUNT_LOGIN_SIZE];
    wr_i32(&mut al, 1896, 5432);
    let al_dec = DbCnfAccountLogin::decode(&al).unwrap();
    assert_eq!(al_dec.coin, 5432);
    let al_fwd = al_dec.encode_forward(&al, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 3, 99);
    assert_eq!(al_fwd.len(), MSG_DB_CNF_ACCOUNT_LOGIN_SIZE);

    assert!(DbCnfCharacterLogin::decode(&[0; 100]).is_none());
    let mut cl = vec![0u8; MSG_CNF_CHARACTER_LOGIN_SIZE];
    write_header(
        &mut cl,
        MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
        MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
        1,
        0,
    );
    wr_i32(&mut cl, 2624, 321);
    let cl_dec = DbCnfCharacterLogin::decode(&cl).unwrap();
    assert_eq!(cl_dec.donate, 321);
    let cli = encode_cnf_client_character_login(1, 50, 2100, 2100, &mob, 0, 1, 2, &[1; 16]);
    assert_eq!(cli.len(), MSG_CNF_CLIENT_CHARACTER_LOGIN_SIZE);
    let _ = (
        encode_score,
        encode_mob,
        encode_mob_extra,
        NAME_LENGTH,
        SCORE_SIZE,
        MOB_SIZE,
        MOBEXTRA_SIZE,
    );
}

#[test]
fn session_core_lookups_math_crown_and_lifecycle_all_branches() {
    let mut env = Env::new();
    let mut sink = SessSink::default();
    env.charged[0][4] = 10;
    env.gi[10].clan = 7;
    env.gi[11].clan = 8;

    // Pure math + is_free + SoA capacity
    assert!(!is_imple(1));
    assert_eq!(get_angle(0, 5), 0);
    assert_eq!(get_angle(5, 0), 0);
    assert!((0..=3600).contains(&get_angle(5, -5)));
    assert!((0..=3600).contains(&get_angle(-5, -5)));
    assert_eq!(get_length(0, 0), 0);
    assert_eq!(get_length(3, 4), 5);
    assert_eq!(get_length(20, 20), 100);

    let mut sel = SelChar::default();
    assert_eq!(is_free(&sel, 0), 1);
    assert_eq!(is_free(&sel, 35), 0);
    sel.mob_name[0][0] = b'A';
    sel.score[0].level = 50;
    assert_eq!(is_free(&sel, 35), 1);

    // Setup 2 active users: slot 5 (crown holder) and slot 6 (non-crown holder, trade partner)
    for (slot, guild, glev, clan, idx15) in [(5usize, 10u16, 9u8, 7i8, 3993i16), (6usize, 11u16, 1u8, 8i8, 3994i16)] {
        env.users[slot].mode = USER_PLAY;
        env.users[slot].sock_active = true;
        env.users[slot].sock_fd = (500 + slot) as i32;
        env.users[slot].trade_mode = 1;
        env.users[slot].req_hp = -10;
        env.users[slot].req_mp = -10;
        cstr(&mut env.users[slot].account_name, format!("U{slot}").as_bytes());
        env.users[slot].cargo[0] = Item::new(idx15, [ItemEffect::default(); 3]);
        env.ss.ext[slot].slot = 0;
        env.ss.ext[slot].is_bill_connect = 1;
        env.ss.ext[slot].mac = [1, 2, 3, slot as i32];
        env.mobs[slot].mode = MOB_USER;
        env.mobs[slot].target_x = 2100 + slot as i32;
        env.mobs[slot].target_y = 2100 + slot as i32;
        env.mobs[slot].mob.home_town_x = 2100;
        env.mobs[slot].mob.home_town_y = 2100;
        env.mobs[slot].mob.guild = guild;
        env.mobs[slot].mob.guild_level = glev;
        env.mobs[slot].mob.clan = clan;
        env.mobs[slot].mob.current_score.max_hp = 500;
        env.mobs[slot].mob.current_score.hp = 600;
        env.mobs[slot].mob.current_score.max_mp = 300;
        env.mobs[slot].mob.current_score.mp = 400;
        env.mobs[slot].mob.equip[15] = Item::new(idx15, [ItemEffect::default(); 3]);
        env.mobs[slot].mob.carry[0] = Item::new(747, [ItemEffect::default(); 3]);
        env.mobs[slot].affect[0].kind = 28;
        env.mobs[slot].affect[1].kind = 24;
        env.mg.set(2100 + slot as i32, 2100 + slot as i32, slot as u16);
    }
    env.ss.ext[5].trade_opponent_id = 6;
    env.ss.ext[6].trade_opponent_id = 5;

    env.run(true, |ctx| {
        // SoA + world event default sink method
        WorldEventSink::on_user_log_bytes(&mut sink, b"hi", "tag", 1);
        assert_eq!(get_user_from_socket(ctx, 0), 0);
        assert_eq!(get_user_from_socket(ctx, 505), 5);
        assert_eq!(get_user_from_socket(ctx, 99999), 0);
        assert_eq!(get_empty_user(ctx), 1);
        cstr(&mut ctx.world.mobs[5].mob.mob_name, b"Hero5");
        ctx.soa
            .as_deref_mut()
            .unwrap()
            .sync_from_world(ctx.world.users, ctx.world.mobs, &ctx.session.ext);
        assert_eq!(get_user_by_name(ctx, &mut b"+u5\0".to_vec()), 5);
        assert_eq!(get_user_by_name(ctx, &mut b"Hero5\0".to_vec()), 5);
        assert_eq!(get_user_by_name(ctx, &mut b"Nobody\0".to_vec()), 0);

        // Handoffs overflow + drain
        for k in 0..18 {
            add_item_handoff(ctx, &mut sink, 5, 6, k, &Item::new(412, [ItemEffect::default(); 3]));
        }
        add_item_handoff(ctx, &mut sink, MAX_USER + 1, 6, 0, &Item::empty());
        let (hc, _) = take_handoffs(ctx, 5);
        assert_eq!(hc, 16);

        // Fail account cap
        for _ in 0..17 {
            add_fail_account(ctx, b"FAILACC");
        }
        assert_eq!(check_fail_account(ctx, b"FAILACC"), 16);

        // Req hp/mp + remove hide/samaritano + teleports (open & blocked)
        set_req_hp(ctx, 5);
        set_req_mp(ctx, 5);
        assert_eq!(ctx.world.mobs[5].mob.current_score.hp, 500);
        assert_eq!(ctx.world.users[5].req_hp, 500);
        do_remove_hide(ctx, &mut sink, 5);
        do_remove_samaritano(ctx, &mut sink, 5);
        do_remove_hide(ctx, &mut sink, 0);
        do_teleport(ctx, &mut sink, 5, 2120, 2120);
        do_summon(ctx, &mut sink, 5, 2122, 2122);
        do_great_teleport(ctx, &mut sink, 5, 2124, 2124);
        do_teleport(ctx, &mut sink, 99999, 0, 0);
        do_summon(ctx, &mut sink, 99999, 0, 0);
        do_great_teleport(ctx, &mut sink, 99999, 0, 0);

        // Crown sync: holder swaps 3993->3994; missing crown/drag also exercised; non-holder strips all
        ctx.world.mobs[5].mob.clan = 7;
        clear_crown(ctx, &mut sink, 5);
        assert_eq!(ctx.world.mobs[5].mob.equip[15].index, 3994);
        ctx.world.mobs[5].mob.carry[0] = Item::empty();
        ctx.world.mobs[5].mob.equip[15] = Item::empty();
        ctx.world.users[5].cargo[0] = Item::empty();
        clear_crown(ctx, &mut sink, 5);
        assert!(sink.put_items.iter().any(|&(_, id, _)| id == 747));
        assert!(sink.put_items.iter().any(|&(_, id, _)| id == 3994));

        // Holder with clan 8 swaps 3994 -> 3993
        ctx.world.mobs[5].mob.clan = 8;
        ctx.world.mobs[5].mob.carry[0] = Item::new(3994, [ItemEffect::default(); 3]);
        clear_crown(ctx, &mut sink, 5);
        assert_eq!(ctx.world.mobs[5].mob.carry[0].index, 3993);

        // Non-holder strips 747, 3993, 3994 across equip/carry/cargo
        clear_crown(ctx, &mut sink, 6);
        assert_eq!(ctx.world.mobs[6].mob.equip[15].index, 0);
        assert_eq!(ctx.world.mobs[6].mob.carry[0].index, 0);
        assert_eq!(ctx.world.users[6].cargo[0].index, 0);
        clear_crown(ctx, &mut sink, MAX_USER + 1);

        // Crack error logout threshold + type 3 skip
        assert!(!add_crack_error(ctx, &mut sink, MAX_USER + 1, 1, 1));
        assert!(!add_crack_error(ctx, &mut sink, 5, 10, 3));
        assert!(add_crack_error(ctx, &mut sink, 5, 2_000_000_000, 9));
        // Non-USER_PLAY char_logout + OOB save/char_logout/remove_trade
        char_logout(ctx, &mut sink, 5);
        char_logout(ctx, &mut sink, MAX_USER + 1);
        save_user(ctx, &mut sink, MAX_USER + 1, 0);
        remove_trade(ctx, &mut sink, 0);
        remove_trade(ctx, &mut sink, 5);

        // CloseUser paths: OOB, bad slot, USER_SELCHAR (no need save), USER_ACCEPT
        close_user(ctx, &mut sink, MAX_USER + 1);
        close_user(ctx, &mut sink, 6); // closes USER_PLAY cleanly -> USER_SAVING4QUIT
        ctx.world.users[7].mode = USER_PLAY;
        ctx.session.ext[7].slot = 99;
        close_user(ctx, &mut sink, 7);
        assert!(sink.cracks.iter().any(|(_, m)| m.contains("SaveAndQuitWrongSlot")));
        ctx.world.users[8].mode = USER_SELCHAR;
        close_user(ctx, &mut sink, 8);
        ctx.world.users[9].mode = USER_ACCEPT;
        close_user(ctx, &mut sink, 9);
        cuser_close_user(ctx, &mut sink, MAX_USER + 1);
    });

    // Scalar fallback check for lookups & teleports
    env.users[10].mode = USER_PLAY;
    env.users[10].sock_fd = 910;
    env.mobs[10].mode = MOB_USER;
    cstr(&mut env.mobs[10].mob.mob_name, b"ScalarMob");
    env.run(false, |ctx| {
        assert_eq!(get_user_from_socket(ctx, 910), 10);
        assert_eq!(get_empty_user(ctx), 1);
        assert_eq!(get_user_by_name(ctx, &mut b"ScalarMob\0".to_vec()), 10);
        do_teleport(ctx, &mut sink, 10, 2105, 2105);
        do_great_teleport(ctx, &mut sink, 10, 2106, 2106);
        assert!(ctx.soa.is_none());
    });

    // SessionSoA update_slot_from_world edge branches: OOB, insert, remove, hint fallback
    let mut small_resize = SessionSoA::with_capacity(4);
    small_resize.sync_from_world(&env.users, &env.mobs, &env.ss.ext);
    let mut small = SessionSoA::with_capacity(4);
    let mut u4 = vec![UserSessionView::default(); 4];
    let mut m4 = vec![ServerMob::default(); 4];
    let mut e4 = vec![UserSessionExt::default(); 4];
    for idx in 1..4 {
        u4[idx].mode = USER_PLAY;
        m4[idx].mode = MOB_USER;
    }
    small.sync_from_world(&u4, &m4, &e4);
    assert_eq!(small.first_empty_hint, 0);
    small.update_slot_from_world(0, &u4, &m4, &e4);
    u4[2].mode = USER_EMPTY;
    small.update_slot_from_world(2, &u4, &m4, &e4);
    assert_eq!(small.first_empty_hint, 2);
    u4[2].mode = USER_SELCHAR;
    small.update_slot_from_world(2, &u4, &m4, &e4);
    assert_eq!(small.first_empty_hint, 0);
    u4[2].mode = USER_PLAY;
    small.update_slot_from_world(2, &u4, &m4, &e4);
    u4[2].mode = USER_PLAY;
    e4[2].mac[0] = 77;
    small.update_slot_from_world(2, &u4, &m4, &e4);
}

#[test]
fn process_db_message_all_system_and_player_opcodes_covered() {
    let mut env = Env::new();
    let mut sink = SessSink::default();

    // Pre-seed two users for CheckPrimaryAccount (>64 overflow & primary/secondary recall)
    env.users[1].mode = USER_PLAY;
    env.users[1].sock_active = true;
    env.users[1].sock_fd = 101;
    cstr(&mut env.users[1].account_name, b"MAINACC");
    env.ss.ext[1].mac = [10, 20, 30, 40];
    env.mobs[1].mode = MOB_USER;

    env.users[2].mode = USER_PLAY;
    env.users[2].sock_active = true;
    env.users[2].sock_fd = 102;
    cstr(&mut env.users[2].account_name, b"ALTACC");
    env.ss.ext[2].mac = [10, 20, 30, 40];
    env.mobs[2].mode = MOB_USER;
    env.mobs[2].target_x = 1200; // non-village -> triggers recall + NN_ONLY_VILLAGE
    env.mobs[2].target_y = 1200;

    // Also fill blocked MAC slot
    env.ss.blocked_macs[1] = [55, 66, 77, 88];
    env.ss.ev_delete = 1;
    env.ss.billing = 1;
    env.ss.transper_character = 1;

    env.run(true, |ctx| {
        // Guard checks: <12 bytes, missing FLAG_DB2GAME, negative id, USER_EMPTY
        process_db_message(ctx, &mut sink, &[0; 4]);
        let bad = encode_standard_parm3(0x0001, -1, 0, 0, 0, 0);
        process_db_message(ctx, &mut sink, &bad);
        assert!(sink.logs.iter().any(|(m, _)| m.contains("err,packet")));

        let emp = encode_standard_parm3(MSG_DB_ACCOUNT_LOGIN_FAIL_ACCOUNT_OPCODE, 99, 0, 0, 0, 0);
        process_db_message(ctx, &mut sink, &emp);
        assert!(!sink.db_pkts.is_empty());

        // conn == 0 system opcodes
        let tc = encode_standard_parm3(MSG_TRANSPER_CHARACTER_OPCODE, 0, 0, 0, 0, 0);
        process_db_message(ctx, &mut sink, &tc[..12]);
        assert_eq!(ctx.session.transper_character, 1);

        let idx_no = encode_standard_parm3(MSG_DB_SET_INDEX_OPCODE, 0, 0, -1, 12, 5);
        process_db_message(ctx, &mut sink, &idx_no);
        let idx_yes = encode_standard_parm3(MSG_DB_SET_INDEX_OPCODE, 0, 0, 2, 14, 3);
        process_db_message(ctx, &mut sink, &idx_yes);
        assert_eq!(
            (
                ctx.world.state.server_group,
                ctx.world.state.server_index,
                ctx.session.sapphire
            ),
            (2, 3, 14)
        );

        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_WAR_OPCODE, 0, 0, 10, 11, 0)[..20],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_GUILD_ALLY_OPCODE, 0, 0, 10, 11, 0)[..20],
        );

        let mut gi_pkt = vec![0u8; 24];
        write_header(&mut gi_pkt, 24, MSG_GUILD_INFO_OPCODE, 0, 0);
        wr_i32(&mut gi_pkt, 12, 15);
        gi_pkt[18] = 8;
        gi_pkt[19] = 2;
        process_db_message(ctx, &mut sink, &gi_pkt);
        assert_eq!(ctx.world.guild_info[15].clan, 8);

        let mut gr = vec![0u8; MSG_GUILD_REPORT_SIZE];
        write_header(&mut gr, MSG_GUILD_REPORT_SIZE as u16, MSG_GUILD_REPORT_OPCODE, 0, 0);
        wr_i32(&mut gr, 12 + 4 * 4, 33);
        process_db_message(ctx, &mut sink, &gr);
        assert!(ctx.session.has_charged_override);
        assert_eq!(ctx.session.charged_guild_list[0][4], 33);

        let mut np = vec![0u8; MSG_NP_NOTICE_SIZE];
        write_header(&mut np, MSG_NP_NOTICE_SIZE as u16, MSG_NP_NOTICE_OPCODE, 0, 0);
        wr_i32(&mut np, 12, 1);
        cstr(&mut np[36..132], b"SysNotice");
        process_db_message(ctx, &mut sink, &np);

        let mut tr = vec![0u8; MSG_MAGIC_TRUMPET_SIZE];
        write_header(&mut tr, MSG_MAGIC_TRUMPET_SIZE as u16, MSG_MAGIC_TRUMPET_OPCODE, 0, 0);
        process_db_message(ctx, &mut sink, &tr);

        let mut dbn = vec![0u8; MSG_DB_NOTICE_SIZE];
        write_header(&mut dbn, MSG_DB_NOTICE_SIZE as u16, MSG_DB_NOTICE_OPCODE, 0, 0);
        cstr(&mut dbn[12..MSG_DB_NOTICE_SIZE], b"DBWide");
        process_db_message(ctx, &mut sink, &dbn);

        let mut pri = vec![0u8; MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE];
        write_header(
            &mut pri,
            MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE as u16,
            MSG_DB_CHECK_PRIMARY_ACCOUNT_OPCODE,
            0,
            0,
        );
        cstr(&mut pri[12..28], b"MAINACC");
        for (i, v) in [10i32, 20, 30, 40].iter().enumerate() {
            wr_i32(&mut pri, 28 + i * 4, *v);
        }
        process_db_message(ctx, &mut sink, &pri);
        assert_eq!((ctx.world.users[1].only_trade, ctx.world.users[2].only_trade), (0, 1));

        // Player opcodes on active slots
        let req_tr = vec![0u8; MSG_REQ_TRANSPER_SIZE];
        let mut rtp = req_tr;
        write_header(&mut rtp, MSG_REQ_TRANSPER_SIZE as u16, MSG_REQ_TRANSPER_OPCODE, 1, 0);
        process_db_message(ctx, &mut sink, &rtp);

        // DBSendItem branches: < SELCHAR, name mismatch, cargo ok, reverse fallback, full cargo
        ctx.world.users[3].mode = USER_LOGIN;
        cstr(&mut ctx.world.users[3].account_name, b"ITEMU");
        let mut si = vec![0u8; MSG_DB_SEND_ITEM_SIZE];
        write_header(&mut si, MSG_DB_SEND_ITEM_SIZE as u16, MSG_DB_SEND_ITEM_OPCODE, 3, 0);
        cstr(&mut si[16..32], b"ITEMU");
        encode_item(&Item::new(412, [ItemEffect::default(); 3]), &mut si[32..40]);
        process_db_message(ctx, &mut sink, &si); // < USER_SELCHAR
        ctx.world.users[3].mode = USER_SELCHAR;
        cstr(&mut si[16..32], b"WRONG");
        process_db_message(ctx, &mut sink, &si); // _fail_name_
        cstr(&mut si[16..32], b"ITEMU");
        process_db_message(ctx, &mut sink, &si); // _web1_ + save_user
        ctx.world.users[3]
            .cargo
            .fill(Item::new(412, [ItemEffect::default(); 3]));
        ctx.world.users[3].cargo[MAX_CARGO - 1] = Item::empty();
        process_db_message(ctx, &mut sink, &si); // _web2_ reverse fallback
        process_db_message(ctx, &mut sink, &si); // _fail_empty_

        // NP_NOTICE for player (Parm1 == 0)
        ctx.world.users[1].mode = USER_PLAY;
        let mut np_p = vec![0u8; MSG_NP_NOTICE_SIZE];
        write_header(&mut np_p, MSG_NP_NOTICE_SIZE as u16, MSG_NP_NOTICE_OPCODE, 1, 0);
        process_db_message(ctx, &mut sink, &np_p);

        // Donate branches
        let mut dn = vec![0u8; MSG_DB_SEND_DONATE_SIZE];
        write_header(&mut dn, MSG_DB_SEND_DONATE_SIZE as u16, MSG_DB_SEND_DONATE_OPCODE, 3, 0);
        wr_i32(&mut dn, 32, 250);
        cstr(&mut dn[16..32], b"NOPE");
        process_db_message(ctx, &mut sink, &dn);
        cstr(&mut dn[16..32], b"ITEMU");
        process_db_message(ctx, &mut sink, &dn);
        assert_eq!(ctx.session.ext[3].donate, 250);
        ctx.world.users[1].mode = USER_LOGIN;
        process_db_message(ctx, &mut sink, &dn); // < SELCHAR via ID=1? send ID=1
        wr_u16(&mut dn, 6, 1);
        process_db_message(ctx, &mut sink, &dn);

        // Simple signal/message/capsule/arch/fail/server change opcodes on slot 4
        for idx in 4usize..26 {
            ctx.world.users[idx].mode = USER_PLAY;
            ctx.world.users[idx].sock_active = true;
            ctx.world.mobs[idx].mode = MOB_USER;
            cstr(&mut ctx.world.users[idx].account_name, format!("P{idx}").as_bytes());
        }
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_ACCOUNT_SECURE_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_ACCOUNT_SECURE_FAIL_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_ONLY_ONCE_PER_DAY_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        let mut newc = vec![0u8; MSG_CNF_NEW_CHARACTER_SIZE];
        write_header(
            &mut newc,
            MSG_CNF_NEW_CHARACTER_SIZE as u16,
            MSG_DB_CNF_NEW_CHARACTER_OPCODE,
            4,
            0,
        );
        process_db_message(ctx, &mut sink, &newc);
        let mut delc = vec![0u8; MSG_CNF_DELETE_CHARACTER_SIZE];
        write_header(
            &mut delc,
            MSG_CNF_DELETE_CHARACTER_SIZE as u16,
            MSG_DB_CNF_DELETE_CHARACTER_OPCODE,
            4,
            0,
        );
        process_db_message(ctx, &mut sink, &delc);
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_DELETE_CHARACTER_FAIL_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_NEW_CHARACTER_FAIL_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CHARACTER_LOGIN_FAIL_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        let mut mbox = vec![0u8; MSG_MESSAGE_BOX_OK_SIZE];
        write_header(
            &mut mbox,
            MSG_MESSAGE_BOX_OK_SIZE as u16,
            MSG_DB_MESSAGE_BOX_OK_OPCODE,
            4,
            0,
        );
        process_db_message(ctx, &mut sink, &mbox);

        let mut cap = vec![0u8; MSG_CNF_CAPSULE_INFO_SIZE];
        write_header(
            &mut cap,
            MSG_CNF_CAPSULE_INFO_SIZE as u16,
            MSG_CNF_CAPSULE_INFO_OPCODE,
            4,
            0,
        );
        process_db_message(ctx, &mut sink, &cap);
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CNF_CAPSULE_FAIL_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CNF_CAPSULE_FAIL2_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CNF_CAPSULE_SUCESS_OPCODE, 4, 0, 0, 0, 0)[..12],
        );
        ctx.world.users[4].mode = USER_PLAY;
        let mut cm = vec![0u8; MSG_DB_CLIENT_MESSAGE_SIZE];
        write_header(
            &mut cm,
            MSG_DB_CLIENT_MESSAGE_SIZE as u16,
            MSG_DB_CLIENT_MESSAGE_OPCODE,
            4,
            0,
        );
        cstr(&mut cm[12..], b"HiClient");
        process_db_message(ctx, &mut sink, &cm);
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_SERVER_SEND1_OPCODE, 4, 0, 0, 0, 0)[..16],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CNF_ARCH_CHARACTER_SUCESS_OPCODE, 5, 0, 1, 0, 0)[..16],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CNF_ARCH_CHARACTER_FAIL_OPCODE, 5, 0, 0, 0, 0)[..12],
        );
        let mut sch = vec![0u8; MSG_DB_CNF_SERVER_CHANGE_SIZE];
        write_header(
            &mut sch,
            MSG_DB_CNF_SERVER_CHANGE_SIZE as u16,
            MSG_DB_CNF_SERVER_CHANGE_OPCODE,
            6,
            0,
        );
        process_db_message(ctx, &mut sink, &sch);

        // Close/Fail handlers across slots 7..16
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_NEW_ACCOUNT_FAIL_OPCODE, 7, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_ACCOUNT_LOGIN_FAIL_ACCOUNT_OPCODE, 8, 0, 0, 0, 0)[..12],
        );
        for (cidx, bcode) in [(9usize, 0), (10, 1), (11, 2), (12, 3)] {
            process_db_message(
                ctx,
                &mut sink,
                &encode_standard_parm3(MSG_DB_ACCOUNT_LOGIN_FAIL_BLOCK_OPCODE, cidx as i16, 0, bcode, 0, 0)[..16],
            );
        }
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_ACCOUNT_LOGIN_FAIL_DISABLE_OPCODE, 13, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_ACCOUNT_LOGIN_FAIL_PASS_OPCODE, 14, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_ALREADY_PLAYING_OPCODE, 15, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_STILL_PLAYING_OPCODE, 16, 0, 0, 0, 0)[..12],
        );
        process_db_message(
            ctx,
            &mut sink,
            &encode_standard_parm3(MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE, 17, 0, 0, 0, 0)[..12],
        );

        let mut sq = vec![0u8; MSG_DB_SAVING_QUIT_SIZE];
        write_header(
            &mut sq,
            MSG_DB_SAVING_QUIT_SIZE as u16,
            MSG_DB_SAVING_QUIT_OPCODE,
            18,
            0,
        );
        wr_i32(&mut sq, 28, 1);
        ctx.world.users[18].mode = USER_SELCHAR;
        process_db_message(ctx, &mut sink, &sq);
        ctx.world.users[19].mode = USER_SAVING4QUIT;
        wr_u16(&mut sq, 6, 19);
        process_db_message(ctx, &mut sink, &sq);

        // Login flow edge cases: account mismatch, blocked MAC, ev_delete, arch mortal_slot, mantle variants, undefined class
        ctx.world.users[20].mode = USER_LOGIN;
        cstr(&mut ctx.world.users[20].account_name, b"L20");
        ctx.session.ext[20].mac = [55, 66, 77, 88]; // matches blocked_macs[1]
        let mut al = vec![0u8; MSG_DB_CNF_ACCOUNT_LOGIN_SIZE];
        write_header(
            &mut al,
            MSG_DB_CNF_ACCOUNT_LOGIN_SIZE as u16,
            MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE,
            20,
            0,
        );
        cstr(&mut al[1900..1916], b"MISMATCH");
        process_db_message(ctx, &mut sink, &al); // mismatch -> closes slot 20

        ctx.world.users[21].mode = USER_LOGIN;
        cstr(&mut ctx.world.users[21].account_name, b"L21");
        ctx.session.ext[21].mac = [55, 66, 77, 88]; // hits break;
        write_header(
            &mut al,
            MSG_DB_CNF_ACCOUNT_LOGIN_SIZE as u16,
            MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE,
            21,
            0,
        );
        cstr(&mut al[1900..1916], b"L21");
        let mut sel = SelChar::default();
        cstr(&mut sel.mob_name[0], b"High");
        sel.score[0].level = 350;
        encode_sel_char(&sel, &mut al[32..872]);
        encode_item(&Item::new(480, [ItemEffect::default(); 3]), &mut al[872..880]);
        let mut wpn = Item::new(802, [ItemEffect::default(); 3]);
        wpn.effects[0].effect = EF_DAMAGEADD;
        encode_item(&wpn, &mut al[880..888]);
        ctx.session.charsel_bill = 1;
        process_db_message(ctx, &mut sink, &al);
        assert_eq!(ctx.world.users[21].cargo[0].index, 0); // ev_delete wiped 480
        assert_eq!(ctx.world.users[21].cargo[1].effects[0].effect, EF_DAMAGE);

        // Character login: undefined class, valid Arch/Celestial/Mortal + clan 7/8 mantles + level >= 999
        let mut cl = vec![0u8; MSG_CNF_CHARACTER_LOGIN_SIZE];
        write_header(
            &mut cl,
            MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
            MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
            22,
            0,
        );
        let mbad = Mob {
            class: 99,
            ..Default::default()
        };
        encode_mob(&mbad, &mut cl[16..16 + MOB_SIZE]);
        process_db_message(ctx, &mut sink, &cl); // Undefined class closes 22

        ctx.world.users[23].mode = USER_SELCHAR;
        ctx.session.ext[23].sel_char.score[0].level = 320;
        ctx.world.guild_info[10].clan = 7;
        ctx.world.guild_info[11].clan = 8;
        ctx.world.state.newbie_event_server = 1;
        ctx.world.state.guild_zones[0].charge_guild = 10;
        ctx.world.state.free_exp = 200;
        ctx.session.rvr_bonus = 8;
        write_header(
            &mut cl,
            MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
            MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
            23,
            0,
        );
        let mut m_arch = Mob::default();
        cstr(&mut m_arch.mob_name, b"ArchHero");
        m_arch.guild = 11;
        m_arch.clan = 7;
        m_arch.base_score.level = 1000;
        m_arch.current_score.level = 1000;
        m_arch.equip[15].index = 548;
        encode_mob(&m_arch, &mut cl[16..16 + MOB_SIZE]);
        let ex_arch = MobExtra {
            class_master: CLASS_MASTER_ARCH,
            ..Default::default()
        };
        encode_mob_extra(&ex_arch, &mut cl[2088..2088 + MOBEXTRA_SIZE]);
        process_db_message(ctx, &mut sink, &cl);
        assert_eq!(ctx.session.ext[23].admin, 1);
        assert_eq!(ctx.world.mobs[23].mob.equip[15].index, 544);

        // Also test SCELESTIAL + clan 7 + mantle 3196
        ctx.world.users[24].mode = USER_SELCHAR;
        write_header(
            &mut cl,
            MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
            MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
            24,
            0,
        );
        let mut m_cel = Mob::default();
        cstr(&mut m_cel.mob_name, b"CelHero");
        m_cel.guild = 10;
        m_cel.clan = 8;
        m_cel.base_score.level = 50;
        m_cel.exp = 9_999_999_999;
        m_cel.equip[15].index = 3196;
        encode_mob(&m_cel, &mut cl[16..16 + MOB_SIZE]);
        let ex_cel = MobExtra {
            class_master: CLASS_MASTER_SCELESTIAL,
            ..Default::default()
        };
        encode_mob_extra(&ex_cel, &mut cl[2088..2088 + MOBEXTRA_SIZE]);
        process_db_message(ctx, &mut sink, &cl);
        assert_eq!(ctx.world.mobs[24].mob.equip[15].index, 3197);

        // Ranking match & mismatch
        let mut rnk = vec![0u8; MSG_SEND_EXP_RANKING_SIZE];
        write_header(
            &mut rnk,
            MSG_SEND_EXP_RANKING_SIZE as u16,
            MSG_GRIND_RANKING_DATA_OPCODE,
            24,
            0,
        );
        cstr(&mut rnk[68..100], b"CelHero");
        let before = sink.pkts.len();
        process_db_message(ctx, &mut sink, &rnk);
        assert_eq!(sink.pkts.len(), before + 1);
        cstr(&mut rnk[68..100], b"OtherMob");
        process_db_message(ctx, &mut sink, &rnk);
        assert_eq!(sink.pkts.len(), before + 1);

        // DBCheckPrimaryAccount fallback (>64 MAC matches -> scalar scan)
        for idx in 30..100 {
            ctx.world.users[idx].mode = USER_PLAY;
            ctx.world.users[idx].sock_active = true;
            cstr(&mut ctx.world.users[idx].account_name, format!("BULK{idx}").as_bytes());
            ctx.session.ext[idx].mac = [10, 20, 30, 40];
        }
        ctx.soa
            .as_deref_mut()
            .unwrap()
            .sync_from_world(ctx.world.users, ctx.world.mobs, &ctx.session.ext);
        process_db_message(ctx, &mut sink, &pri);
        assert_eq!(ctx.world.users[30].only_trade, 1);
    });
}

#[test]
fn real_game_tree_workload_slice12_scalar_equals_soa() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tree = manifest_dir.join("../../build/linux/game-tree");
    let data = Slice12GameData::load_game_tree(&tree).expect("load game-tree");
    let (d_scalar, c_scalar) = run_workload_slice12(&data, 3, 1, false);
    let (d_soa, c_soa) = run_workload_slice12(&data, 3, 1, true);
    assert_eq!(d_scalar, d_soa);
    assert_eq!(c_scalar, c_soa);
}
