//! Slice 12 (`ProcessDBMessage` + `CUser` + `Server` session core/lifecycle) A/B parity & benchmark harness.

pub use crate::workload_slice12_data::Slice12GameData;

use dbsrv_core::protocol::account_codec::encode_score;
use dbsrv_core::protocol::account_types::{Mob, MobExtra, SelChar};
use dbsrv_core::protocol::mob_codec::{encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_CELESTIAL, MOB_SIZE, MOBEXTRA_SIZE};

use crate::packets::db_login_packets::{MSG_CNF_CHARACTER_LOGIN_SIZE, MSG_DB_CNF_ACCOUNT_LOGIN_SIZE, encode_sel_char};
use crate::packets::db_packets::{
    MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE, MSG_DB_SAVING_QUIT_SIZE, MSG_DB_SEND_DONATE_SIZE, MSG_DB_SEND_ITEM_SIZE,
    MSG_MESSAGE_DB_IMPLE_SIZE, MSG_NP_NOTICE_SIZE, MSG_SEND_EXP_RANKING_SIZE, encode_standard_parm3,
};
use crate::packets::{wr_i32, write_header};
use crate::systems::db_message::process_db_message;
use crate::systems::session_core::{
    add_crack_error, add_fail_account, add_item_handoff, check_fail_account, clear_crown, do_remove_hide,
    do_remove_samaritano, get_angle, get_empty_user, get_length, get_user_by_name, get_user_from_socket, set_req_hp,
    set_req_mp,
};
use crate::systems::session_lifecycle::{
    char_logout, close_user, do_great_teleport, do_summon, do_teleport, save_user,
};
use crate::systems::session_state::SessionContext;
use crate::tables::db_message_tables::*;
use crate::tables::effects::EF_DAMAGE2;
use crate::workload_slice10_data::set_cstr;
use crate::workload_slice12_setup::Slice12Workspace;
use crate::workload_slice12_sink::Slice12BenchSink;

const USER_LOGIN: i32 = 2;

fn build_db_packets(slots: &[usize; 48]) -> Vec<Vec<u8>> {
    let mut pkts = Vec::with_capacity(10);
    pkts.push(encode_standard_parm3(MSG_DB_SET_INDEX_OPCODE, 0, 0, 1, 16, 2).to_vec());

    let mut pri = vec![0u8; MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE];
    write_header(
        &mut pri,
        MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE as u16,
        MSG_DB_CHECK_PRIMARY_ACCOUNT_OPCODE,
        0,
        0,
    );
    set_cstr(&mut pri[12..28], b"ACC02");
    for (idx, &m) in [3i32, 2, 3, 4].iter().enumerate() {
        wr_i32(&mut pri, 28 + idx * 4, m);
    }
    pkts.push(pri);

    let mut imp = vec![0u8; MSG_MESSAGE_DB_IMPLE_SIZE];
    write_header(
        &mut imp,
        MSG_MESSAGE_DB_IMPLE_SIZE as u16,
        MSG_MESSAGE_DB_IMPLE_OPCODE,
        0,
        0,
    );
    wr_i32(&mut imp, 12, 1000);
    set_cstr(&mut imp[16..112], b"/reload");
    pkts.push(imp);

    let mut np = vec![0u8; MSG_NP_NOTICE_SIZE];
    write_header(&mut np, MSG_NP_NOTICE_SIZE as u16, MSG_NP_NOTICE_OPCODE, 0, 0);
    wr_i32(&mut np, 12, 1);
    set_cstr(&mut np[36..132], b"HelloWorld");
    pkts.push(np);

    let mut si = vec![0u8; MSG_DB_SEND_ITEM_SIZE];
    write_header(
        &mut si,
        MSG_DB_SEND_ITEM_SIZE as u16,
        MSG_DB_SEND_ITEM_OPCODE,
        slots[4] as i16,
        0,
    );
    set_cstr(&mut si[16..32], b"ACC04");
    dbsrv_core::protocol::account_codec::encode_item(&Item::new(412, [ItemEffect::default(); 3]), &mut si[32..40]);
    pkts.push(si);

    let mut don = vec![0u8; MSG_DB_SEND_DONATE_SIZE];
    write_header(
        &mut don,
        MSG_DB_SEND_DONATE_SIZE as u16,
        MSG_DB_SEND_DONATE_OPCODE,
        slots[4] as i16,
        0,
    );
    set_cstr(&mut don[16..32], b"ACC04");
    wr_i32(&mut don, 32, 500);
    pkts.push(don);

    let lc = slots[10];
    let mut al = vec![0u8; MSG_DB_CNF_ACCOUNT_LOGIN_SIZE];
    write_header(
        &mut al,
        MSG_DB_CNF_ACCOUNT_LOGIN_SIZE as u16,
        MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE,
        lc as i16,
        0,
    );
    let mut sel = SelChar::default();
    sel.score[0].level = 100;
    encode_sel_char(&sel, &mut al[32..872]);
    dbsrv_core::protocol::account_codec::encode_item(&Item::new(480, [ItemEffect::default(); 3]), &mut al[872..880]);
    let wpn = Item::new(
        801,
        [
            ItemEffect {
                effect: EF_DAMAGE2,
                value: 21,
            },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    );
    dbsrv_core::protocol::account_codec::encode_item(&wpn, &mut al[880..888]);
    set_cstr(&mut al[1900..1916], b"ACC10");
    pkts.push(al);

    let mut cl = vec![0u8; MSG_CNF_CHARACTER_LOGIN_SIZE];
    write_header(
        &mut cl,
        MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
        MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
        lc as i16,
        0,
    );
    let mut mob = Mob::default();
    set_cstr(&mut mob.mob_name, b"LoggedChar");
    mob.base_score.level = 120;
    mob.home_town_x = 2100;
    mob.home_town_y = 2100;
    mob.guild = 11;
    mob.clan = 7;
    mob.equip[0].index = 1;
    mob.equip[15].index = 543;
    encode_mob(&mob, &mut cl[16..16 + MOB_SIZE]);
    let extra = MobExtra {
        class_master: CLASS_MASTER_CELESTIAL,
        ..Default::default()
    };
    encode_mob_extra(&extra, &mut cl[2088..2088 + MOBEXTRA_SIZE]);
    let _ = encode_score;
    pkts.push(cl);

    let mut rnk = vec![0u8; MSG_SEND_EXP_RANKING_SIZE];
    write_header(
        &mut rnk,
        MSG_SEND_EXP_RANKING_SIZE as u16,
        MSG_GRIND_RANKING_DATA_OPCODE,
        lc as i16,
        0,
    );
    set_cstr(&mut rnk[68..100], b"LoggedChar");
    pkts.push(rnk);

    let mut sq = vec![0u8; MSG_DB_SAVING_QUIT_SIZE];
    write_header(
        &mut sq,
        MSG_DB_SAVING_QUIT_SIZE as u16,
        MSG_DB_SAVING_QUIT_OPCODE,
        slots[12] as i16,
        0,
    );
    wr_i32(&mut sq, 28, 0);
    pkts.push(sq);

    pkts
}

fn run_seed(ws: &mut Slice12Workspace, data: &Slice12GameData, pkts: &[Vec<u8>], seed: u32, use_soa: bool) -> u64 {
    ws.setup_seed(seed, use_soa, &data.guild_names);
    let slots = ws.slots;
    let mut sink = Slice12BenchSink::new(ws.sock_active, ws.world_state.current_time);

    ws.with_ctx(data, use_soa, |ctx: &mut SessionContext<'_, '_>| {
        for iter in 0..650usize {
            let idx = iter % 48;
            let slot = slots[idx];
            let sock = ctx.world.users[slot].sock_fd;
            sink.hash.write_i32(get_user_from_socket(ctx, sock) as i32);
            sink.hash.write_i32(get_empty_user(ctx) as i32);
            let d0 = b'0' + (idx / 10) as u8;
            let d1 = b'0' + (idx % 10) as u8;
            let mut nm = [0u8; 10];
            if iter.is_multiple_of(3) {
                nm[..6].copy_from_slice(&[b'+', b'a', b'c', b'c', d0, d1]);
            } else {
                nm[..8].copy_from_slice(&[b'P', b'l', b'a', b'y', b'e', b'r', d0, d1]);
            }
            sink.hash.write_i32(get_user_by_name(ctx, &mut nm) as i32);
            let ax = (iter % 17) as i32 - 8;
            let ay = ((iter * 3) % 17) as i32 - 8;
            sink.hash.write_i32(get_angle(ax, ay));
            sink.hash
                .write_i32(get_length((iter % 15) as i32, ((iter * 2) % 15) as i32));
        }

        for (k, &c) in slots.iter().enumerate().take(24) {
            clear_crown(ctx, &mut sink, c);
            do_remove_hide(ctx, &mut sink, c);
            do_remove_samaritano(ctx, &mut sink, c);
            ctx.world.users[c].req_hp = 500;
            ctx.world.users[c].req_mp = 300;
            set_req_hp(ctx, c);
            set_req_mp(ctx, c);
            do_teleport(ctx, &mut sink, c, 2110, 2110);
            do_summon(ctx, &mut sink, c, 2112, 2112);
            do_great_teleport(ctx, &mut sink, c, 2114, 2114);
            let hitem = Item::new(412, [ItemEffect::default(); 3]);
            add_item_handoff(ctx, &mut sink, c, slots[(k + 1) % 48], 0, &hitem);
            let facc = [b'B', b'A', b'D', b'0', b'0' + (k % 4) as u8];
            add_fail_account(ctx, &facc);
            sink.hash.write_i32(check_fail_account(ctx, &facc));
        }

        process_db_message(ctx, &mut sink, &pkts[0]);
        for _ in 0..60 {
            process_db_message(ctx, &mut sink, &pkts[1]);
        }
        process_db_message(ctx, &mut sink, &pkts[2]);
        process_db_message(ctx, &mut sink, &pkts[3]);
        process_db_message(ctx, &mut sink, &pkts[4]);
        process_db_message(ctx, &mut sink, &pkts[5]);

        let lc = slots[10];
        ctx.world.users[lc].mode = USER_LOGIN;
        if let Some(soa) = ctx.soa.as_deref_mut() {
            soa.update_slot_from_world(lc, ctx.world.users, ctx.world.mobs, &ctx.session.ext);
        }
        process_db_message(ctx, &mut sink, &pkts[6]);
        process_db_message(ctx, &mut sink, &pkts[7]);
        process_db_message(ctx, &mut sink, &pkts[8]);
        process_db_message(ctx, &mut sink, &pkts[9]);

        save_user(ctx, &mut sink, slots[0], 1);
        char_logout(ctx, &mut sink, slots[0]);
        close_user(ctx, &mut sink, slots[1]);
        let cracked = add_crack_error(ctx, &mut sink, slots[3], 1000, 4);
        sink.hash.write_i32(i32::from(cracked));
    });

    for &c in &slots {
        sink.hash.write_i32(ws.users[c].mode);
        sink.hash.write_i32(ws.users[c].req_hp);
        sink.hash.write_i32(ws.users[c].only_trade);
        sink.hash.write_i32(i32::from(ws.mobs[c].mob.equip[15].index));
    }
    sink.hash.write_i32(ws.world_state.server_group);
    sink.hash.write_i32(ws.world_state.server_index);
    sink.hash.write_i32(ws.session_state.sapphire);
    sink.hash.finish()
}

/// Runs Slice 12 workload across `seeds` x `reps`, returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice12(data: &Slice12GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice12Workspace::new(use_soa, &data.guild_names);
    let pkts = build_db_packets(&ws.slots);
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = 0xcbf2_9ce4_8422_2325u64;
    for r in 0..reps {
        combined = 0xcbf2_9ce4_8422_2325u64;
        for s in 0..seeds {
            let d = run_seed(&mut ws, data, &pkts, s, use_soa);
            if r == 0 {
                digests.push(d);
            }
            combined ^= d;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
