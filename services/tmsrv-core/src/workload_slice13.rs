//! Slice 13 (`ProcessClientMessage` + 9 Account Handlers + 5 Combat/Movement Handlers) parity & bench.

pub use crate::workload_slice13_data::Slice13GameData;

use dbsrv_core::protocol::CLASS_MASTER_CELESTIAL;

use crate::packets::write_header;
use crate::packets::{wr_i16, wr_i32, wr_u16};
use crate::systems::client_message::process_client_message;
use crate::tables::client_message_tables::*;
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::sec_timer_tables::USER_ACCEPT;
use crate::tables::{
    MAX_MOB, MAX_USER, MSG_ACTION_OPCODE, MSG_ATTACK_OPCODE, MSG_MOTION_OPCODE, MSG_UPDATE_SCORE_OPCODE, USER_PLAY,
};
use crate::workload_slice10_data::set_cstr;
use crate::workload_slice13_setup::{SLOTS_COUNT, Slice13Workspace};
use crate::workload_slice13_sink::Slice13BenchSink;

fn mk_std(size: usize, op: i16, id: i16, tick: u32) -> Vec<u8> {
    let mut b = vec![0u8; size];
    write_header(&mut b, size as u16, op, id, tick);
    b
}

fn dispatch(
    ws: &mut Slice13Workspace,
    data: &Slice13GameData,
    sink: &mut Slice13BenchSink,
    use_soa: bool,
    conn: usize,
    raw: &[u8],
) {
    ws.with_ctx(data, use_soa, |ctx| {
        sink.current_time = ctx.sess.world.state.current_time;
        process_client_message(ctx, sink, conn, raw, false);
    });
}

fn run_account_and_guard_cases(
    ws: &mut Slice13Workspace,
    data: &Slice13GameData,
    sink: &mut Slice13BenchSink,
    use_soa: bool,
) {
    let slots = ws.slots;
    let now = ws.world_state.current_time;

    let mut bad = mk_std(12, MSG_PING_OPCODE, -1, 0);
    bad[2] = 7;
    dispatch(ws, data, sink, use_soa, slots[0], &bad);
    wr_i16(&mut bad, 6, MAX_USER as i16);
    dispatch(ws, data, sink, use_soa, slots[0], &bad);

    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[0],
        &mk_std(12, MSG_PING_OPCODE, slots[0] as i16, 0),
    );
    let mut short_act = vec![0u8; 52];
    write_header(&mut short_act, 20, MSG_ACTION_OPCODE, slots[1] as i16, 0);
    dispatch(ws, data, sink, use_soa, slots[1], &short_act);
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[1],
        &mk_std(20, MSG_MOTION_OPCODE, slots[1] as i16, SKIPCHECKTICK as u32),
    );
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[2],
        &mk_std(12, MSG_UPDATE_SCORE_OPCODE, slots[2] as i16, now),
    );
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[2],
        &mk_std(12, 0x02E6, slots[2] as i16, now),
    );
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[2],
        &mk_std(168, MSG_ATTACK_OPCODE, slots[2] as i16, now),
    );

    ws.client_state.server_down = 120;
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[2],
        &mk_std(12, MSG_UPDATE_SCORE_OPCODE, slots[2] as i16, now),
    );
    ws.client_state.server_down = 0;

    // AccountLogin error & burst paths
    let mut m_ver = mk_std(120, MSG_ACCOUNT_LOGIN_OPCODE, slots[64] as i16, 0);
    wr_i32(&mut m_ver, 96, 999);
    set_cstr(&mut m_ver[28..44], b"player1");
    dispatch(ws, data, sink, use_soa, slots[64], &m_ver);

    let admin_c = MAX_USER - ADMIN_RESERV;
    ws.users[admin_c].mode = USER_ACCEPT;
    ws.users[admin_c].sock_fd = 9999;
    ws.sock_active[admin_c] = true;
    sink.sock_active[admin_c] = true;
    ws.tracked.push(admin_c);
    let mut m_adm = mk_std(120, MSG_ACCOUNT_LOGIN_OPCODE, admin_c as i16, 0);
    wr_i32(&mut m_adm, 96, APP_VERSION);
    dispatch(ws, data, sink, use_soa, admin_c, &m_adm);

    let mut m_wm = mk_std(120, MSG_ACCOUNT_LOGIN_OPCODE, slots[72] as i16, 0);
    wr_i32(&mut m_wm, 96, APP_VERSION);
    dispatch(ws, data, sink, use_soa, slots[72], &m_wm);

    let mut m_fail = mk_std(120, MSG_ACCOUNT_LOGIN_OPCODE, slots[65] as i16, 0);
    wr_i32(&mut m_fail, 96, APP_VERSION);
    set_cstr(&mut m_fail[28..44], b" bannedacc");
    dispatch(ws, data, sink, use_soa, slots[65], &m_fail);

    for b in 0..6 {
        let c = slots[66 + b];
        ws.users[c].mode = USER_ACCEPT;
        ws.users[c].ip = 0x7F00_0011u32;
        let mut m_ok = mk_std(120, MSG_ACCOUNT_LOGIN_OPCODE, c as i16, 0);
        wr_i32(&mut m_ok, 96, APP_VERSION);
        wr_i32(&mut m_ok, 104, 11 + b as i32);
        wr_i32(&mut m_ok, 108, 22);
        let nm = format!("  myuser{b}  ");
        set_cstr(&mut m_ok[28..44], nm.as_bytes());
        dispatch(ws, data, sink, use_soa, c, &m_ok);
    }

    // CharacterLogin
    let mut cl = mk_std(36, MSG_CHARACTER_LOGIN_OPCODE, slots[72] as i16, 0);
    wr_i32(&mut cl, 12, 5);
    dispatch(ws, data, sink, use_soa, slots[72], &cl);

    ws.session_state.billing = 2;
    ws.client_state.g_hour = 2;
    ws.session_state.ext[slots[73]].unk_1816 = 3;
    wr_i16(&mut cl, 6, slots[73] as i16);
    wr_i32(&mut cl, 12, 0);
    dispatch(ws, data, sink, use_soa, slots[73], &cl);
    ws.session_state.ext[slots[73]].unk_1816 = 4;
    dispatch(ws, data, sink, use_soa, slots[73], &cl);
    ws.session_state.ext[slots[73]].unk_1816 = 0;
    ws.session_state.ext[slots[73]].unk_2732 = ws.session_state.sec_counter;
    dispatch(ws, data, sink, use_soa, slots[73], &cl);
    ws.session_state.ext[slots[73]].unk_2732 = ws.session_state.sec_counter - 20;
    ws.users[slots[73]].unk_2728 = 1;
    dispatch(ws, data, sink, use_soa, slots[73], &cl);
    ws.session_state.billing = 0;
    dispatch(ws, data, sink, use_soa, slots[73], &cl);

    // Create / Delete / Secure / Transper / MessageLog / Restart / Logout
    let mut cc = mk_std(36, MSG_CREATE_CHARACTER_OPCODE, slots[74] as i16, 0);
    wr_i32(&mut cc, 12, 1);
    wr_i32(&mut cc, 32, 2);
    set_cstr(&mut cc[16..32], b"NewHero");
    dispatch(ws, data, sink, use_soa, slots[74], &cc);
    wr_i16(&mut cc, 6, slots[75] as i16);
    set_cstr(&mut cc[16..32], b"Bad!Name");
    dispatch(ws, data, sink, use_soa, slots[75], &cc);

    let mut dc = mk_std(48, MSG_DELETE_CHARACTER_OPCODE, slots[75] as i16, 0);
    set_cstr(&mut dc[16..32], b"SelMob");
    dispatch(ws, data, sink, use_soa, slots[75], &dc);

    let mut asec = mk_std(32, MSG_ACCOUNT_SECURE_CLIENT_OPCODE, slots[76] as i16, 0);
    set_cstr(&mut asec[12..28], b"123456");
    asec[28] = 1;
    dispatch(ws, data, sink, use_soa, slots[76], &asec);

    let mut rt = mk_std(52, MSG_REQ_TRANSPER_CLIENT_OPCODE, slots[77] as i16, 0);
    set_cstr(&mut rt[20..36], b"OldGuy");
    set_cstr(&mut rt[36..52], b"NewGuy");
    ws.session_state.transper_character = 0;
    dispatch(ws, data, sink, use_soa, slots[77], &rt);
    ws.session_state.transper_character = 1;
    dispatch(ws, data, sink, use_soa, slots[77], &rt);
    dispatch(ws, data, sink, use_soa, slots[77], &rt);

    let mut ml = mk_std(140, MSG_MESSAGE_LOG_OPCODE, slots[0] as i16, 0);
    set_cstr(&mut ml[12..140], b"map\nfail\tX=2100\x07");
    dispatch(ws, data, sink, use_soa, slots[0], &ml);

    ws.relocate_mob(slots[50], 1100, 2000);
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[50],
        &mk_std(12, MSG_RESTART_OPCODE, slots[50] as i16, 0),
    );
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[51],
        &mk_std(12, MSG_RESTART_OPCODE, slots[51] as i16, 0),
    );

    ws.session_state.ext[slots[52]].trade_opponent_id = slots[53] as i32;
    ws.session_state.ext[slots[53]].trade_opponent_id = slots[52] as i32;
    dispatch(
        ws,
        data,
        sink,
        use_soa,
        slots[52],
        &mk_std(12, MSG_CHARACTER_LOGOUT_OPCODE, slots[52] as i16, 0),
    );
}

fn run_seed(ws: &mut Slice13Workspace, data: &Slice13GameData, seed: u32, use_soa: bool) -> u64 {
    ws.setup_seed(seed, use_soa, data);
    let slots = ws.slots;
    let mut sink = Slice13BenchSink::new(ws.sock_active, ws.world_state.current_time);

    run_account_and_guard_cases(ws, data, &mut sink, use_soa);

    for step in 0..24usize {
        for k in 0..24usize {
            let c = slots[k];
            if ws.users[c].mode != USER_PLAY {
                continue;
            }
            ws.world_state.current_time += 1000;
            let tick = ws.world_state.current_time;
            let act_op = if step.is_multiple_of(6) && k % 4 == 3 {
                MSG_ACTION3_OPCODE
            } else if step.is_multiple_of(5) {
                MSG_ACTION2_OPCODE
            } else {
                MSG_ACTION_OPCODE
            };
            let px = ws.mobs[c].target_x;
            let py = ws.mobs[c].target_y;
            let (mut tx, mut ty) = if step.is_multiple_of(4) && k == 0 {
                (2115, 2115)
            } else {
                (px + ((step + k) % 3) as i32 - 1, py + ((step * 2 + k) % 3) as i32 - 1)
            };
            if step % 7 == 1 && k + 1 < 24 {
                tx = ws.mobs[slots[k + 1]].target_x;
                ty = ws.mobs[slots[k + 1]].target_y;
            }
            let mut act = [0u8; 52];
            write_header(&mut act, 52, act_op, c as i16, tick);
            wr_i16(&mut act, 12, px as i16);
            wr_i16(&mut act, 14, py as i16);
            wr_i32(&mut act, 20, if k == 5 && step == 0 { 9 } else { 4 });
            act[24] = b'6';
            act[25] = b'8';
            wr_i16(&mut act, 48, tx as i16);
            wr_i16(&mut act, 50, ty as i16);
            dispatch(ws, data, &mut sink, use_soa, c, &act);

            if (step + k).is_multiple_of(2) {
                let btype = ((step + k) % 3) as i16;
                let mut ab = [0u8; 20];
                write_header(&mut ab, 20, MSG_APPLY_BONUS_OPCODE, c as i16, tick);
                wr_i16(&mut ab, 12, btype);
                if btype == 2 {
                    let cls = ws.mobs[c].mob.class as i32;
                    wr_i16(&mut ab, 14, (5000 + 24 * cls + ((step + k) as i32 % 8)) as i16);
                    wr_u16(&mut ab, 16, MAX_USER as u16);
                } else {
                    wr_i16(&mut ab, 14, ((step + k) % 4) as i16);
                }
                dispatch(ws, data, &mut sink, use_soa, c, &ab);
            }
            if (step + k).is_multiple_of(4) {
                let mut pk = [0u8; 16];
                write_header(&mut pk, 16, MSG_PK_MODE_OPCODE, c as i16, tick);
                wr_i32(&mut pk, 12, (step % 2) as i32);
                dispatch(ws, data, &mut sink, use_soa, c, &pk);
            }
            if (step + k) % 4 == 1 {
                let mut mt = [0u8; 20];
                write_header(&mut mt, 20, MSG_MOTION_OPCODE, c as i16, tick);
                wr_i16(&mut mt, 12, (1 + (step % 5)) as i16);
                wr_i16(&mut mt, 14, 2);
                wr_i32(&mut mt, 16, (k % 8) as i32);
                dispatch(ws, data, &mut sink, use_soa, c, &mt);
            }
        }
    }

    // Edge cases
    let c = slots[10];
    let mut ss = mk_std(32, MSG_SET_SHORT_SKILL_OPCODE, c as i16, 0);
    for (i, dst) in ss[12..32].iter_mut().enumerate() {
        *dst = (10 + i) as u8;
    }
    dispatch(ws, data, &mut sink, use_soa, c, &ss);

    ws.session_state.ext[c].trade_opponent_id = slots[11] as i32;
    ws.session_state.ext[slots[11]].trade_opponent_id = c as i32;
    let mut pk = mk_std(16, MSG_PK_MODE_OPCODE, c as i16, 0);
    wr_i32(&mut pk, 12, 1);
    dispatch(ws, data, &mut sink, use_soa, c, &pk);

    let tick = ws.world_state.current_time;
    let mut far = mk_std(52, MSG_ACTION_OPCODE, c as i16, tick);
    wr_i16(&mut far, 48, (ws.mobs[c].target_x + 100) as i16);
    wr_i16(&mut far, 50, (ws.mobs[c].target_y + 100) as i16);
    dispatch(ws, data, &mut sink, use_soa, c, &far);

    let act_move =
        |ws: &mut Slice13Workspace, sink: &mut Slice13BenchSink, idx: usize, ox: i32, oy: i32, tx: i32, ty: i32| {
            ws.relocate_mob(idx, ox, oy);
            let mut p = mk_std(52, MSG_ACTION_OPCODE, idx as i16, ws.world_state.current_time);
            wr_i16(&mut p, 48, tx as i16);
            wr_i16(&mut p, 50, ty as i16);
            dispatch(ws, data, sink, use_soa, idx, &p);
        };
    ws.users[slots[12]].only_trade = 1;
    act_move(ws, &mut sink, slots[12], 2050, 2050, 2045, 2045);
    act_move(ws, &mut sink, slots[13], 2195, 1180, 2200, 1180);
    act_move(ws, &mut sink, slots[14], 3375, 1435, 3385, 1435);
    act_move(ws, &mut sink, slots[15], 2606, 1710, 2610, 1712);
    ws.mobs[slots[16]].extra.class_master = CLASS_MASTER_CELESTIAL;
    ws.mobs[slots[16]].mob.current_score.level = 190;
    act_move(ws, &mut sink, slots[16], 1160, 150, 1161, 151);

    let mut rej_str = String::new();
    ws.rejects.render_into(&mut rej_str);
    if !rej_str.is_empty() {
        sink.hash.write_bytes(rej_str.as_bytes());
    }
    for v in ws.client_state.metrics.values() {
        sink.hash.write_i32(v as i32);
    }
    for &c in &slots[..SLOTS_COUNT] {
        sink.hash.write_i32(ws.users[c].mode);
        sink.hash.write_i32(ws.users[c].pk_mode);
        sink.hash.write_i32(ws.users[c].num_error);
        sink.hash.write_i32(ws.session_state.ext[c].unk_1816);
        sink.hash.write_i32(ws.mobs[c].target_x);
        sink.hash.write_i32(ws.mobs[c].target_y);
        sink.hash.write_i32(i32::from(ws.mobs[c].mob.base_score.str_stat));
        sink.hash.write_i32(ws.mobs[c].mob.current_score.hp);
        sink.hash.write_i32(ws.mobs[c].mob.learned_skill[0] as i32);
        sink.hash.write_bytes(&ws.users[c].account_name);
        sink.hash.write_bytes(&ws.session_state.ext[c].short_skill);
    }
    let _ = MAX_MOB;
    sink.hash.finish()
}

/// Runs Slice 13 benchmark/parity workload (`100` seeds × `reps`) with scalar or SoA acceleration.
pub fn run_workload_slice13(data: &Slice13GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice13Workspace::new(use_soa, &data.guild_names);
    let mut digests = Vec::new();
    let mut combined = 0xcbf2_9ce4_8422_2325u64;
    for r in 0..reps {
        combined = 0xcbf2_9ce4_8422_2325u64;
        for s in 0..seeds {
            let d = run_seed(&mut ws, data, s, use_soa);
            if r == 0 {
                digests.push(d);
            }
            combined ^= d;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
