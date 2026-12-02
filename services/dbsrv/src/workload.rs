//! Deterministic 100-seed Slice 2 workload matching `scratch/slice2_cpp_bench/bench.cpp`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::{Fnv1a64, W2Rng};
use dbsrv_core::protocol::account_codec::encode_account_file;
use dbsrv_core::protocol::account_types::{AccountFile, build_sel_char};
use dbsrv_core::protocol::cipher::{decrypt_packet, encrypt_packet};
use dbsrv_core::protocol::types::ItemHandoff;
use dbsrv_core::protocol::{ACCOUNT_FILE_SIZE, ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, NAME_LENGTH};
use dbsrv_core::ranking::RankEntry;
use dbsrv_core::serials::SerialSlots;
use prost::Message;

use crate::pb;
use crate::storage::w2db_from_proto::proto_to_account_into;
use crate::storage::w2db_to_proto::account_to_proto_into;
use crate::wire::account_packets::{MsgSaveMob, SZ_SAVE_MOB};
use crate::wire::login_packets::{
    MsgAccountLogin, MsgCnfCharacterLogin, MsgDbCnfAccountLogin, SZ_ACCOUNT_LOGIN, SZ_CNF_ACCOUNT_LOGIN,
    SZ_CNF_CHARACTER_LOGIN,
};
use crate::wire::world_packets::{
    MsgDbBugReport, MsgGuildInfo, MsgUpdateExpRanking, SZ_DB_BUG_REPORT, SZ_GUILD_INFO, SZ_UPDATE_EXP_RANKING,
};
use crate::wire::{MAX_ITEM_HANDOFF, MsgHeader, opcodes, write_cstr};

/// Reusable scratch buffers eliminating per-iteration heap allocations in `soa_simd` mode.
pub struct WorkloadScratch {
    acc: Box<AccountFile>,
    acc_out: Box<AccountFile>,
    serials: Box<SerialSlots>,
    ser_out: Box<SerialSlots>,
    acc_raw: Box<[u8; ACCOUNT_FILE_SIZE]>,
    proto_acc: pb::Account,
    proto_in: pb::Account,
    wire_pb: Vec<u8>,
    plain: Vec<u8>,
    wire: Vec<u8>,
    dec: Vec<u8>,
}

impl Default for WorkloadScratch {
    fn default() -> Self {
        Self {
            acc: Box::default(),
            acc_out: Box::default(),
            serials: Box::default(),
            ser_out: Box::default(),
            acc_raw: Box::new([0u8; ACCOUNT_FILE_SIZE]),
            proto_acc: pb::Account::default(),
            proto_in: pb::Account::default(),
            wire_pb: Vec::with_capacity(8192),
            plain: Vec::with_capacity(SZ_SAVE_MOB),
            wire: Vec::with_capacity(SZ_SAVE_MOB),
            dec: Vec::with_capacity(SZ_SAVE_MOB),
        }
    }
}

fn fill_bot_name(idx: usize) -> [u8; ACCOUNTNAME_LENGTH] {
    let mut out = [0u8; ACCOUNTNAME_LENGTH];
    out[0] = b'B';
    out[1] = b'O';
    out[2] = b'T';
    out[3] = b'0' + ((idx / 1000) % 10) as u8;
    out[4] = b'0' + ((idx / 100) % 10) as u8;
    out[5] = b'0' + ((idx / 10) % 10) as u8;
    out[6] = b'0' + (idx % 10) as u8;
    out
}

fn fill_hero_name(seed_mod: u32, slot: usize) -> [u8; NAME_LENGTH] {
    let mut out = [0u8; NAME_LENGTH];
    out[..5].copy_from_slice(b"Hero_");
    let mut p = 5;
    if seed_mod >= 10 {
        out[p] = b'0' + ((seed_mod / 10) as u8);
        p += 1;
    }
    out[p] = b'0' + ((seed_mod % 10) as u8);
    p += 1;
    out[p] = b'_';
    out[p + 1] = b'0' + (slot as u8);
    out
}

fn next_u32(rng: &mut W2Rng) -> u32 {
    (u32::from(rng.next_u16()) << 16) | u32::from(rng.next_u16())
}

fn roundtrip_pkt(scratch: &mut WorkloadScratch, size: usize, h: &mut Fnv1a64) {
    scratch.wire.resize(size, 0);
    scratch.dec.resize(size, 0);
    let _ = encrypt_packet(&mut scratch.plain[..size], &mut scratch.wire[..size], 0, 0);
    let _ = decrypt_packet(&scratch.wire[..size], &mut scratch.dec[..size]);
    h.write_bytes(&scratch.dec[..2]);
    h.write_bytes(&scratch.dec[4..size]);
}

/// Executes `num_seeds` deterministic workload seeds of `ops_per_seed` cycles each,
/// returning `(per_seed_hashes, combined_xor)`.
#[must_use]
pub fn run_workload(num_seeds: u32, ops_per_seed: usize) -> (Vec<u64>, u64) {
    let mut scratch = WorkloadScratch::default();
    let mut digests = Vec::with_capacity(num_seeds as usize);
    let mut combined = 0u64;

    for seed in 0..num_seeds {
        let mut rng = W2Rng::new(seed.wrapping_mul(0x9E37_79B1).wrapping_add(1));
        let mut h = Fnv1a64::new();

        for op in 0..ops_per_seed {
            *scratch.acc = AccountFile::default();
            scratch.serials.serials.fill(0);

            let aname_buf = fill_bot_name((seed as usize * 31 + op) % 10_000);
            scratch.acc.info.account_name = aname_buf;
            if op.is_multiple_of(2) {
                scratch.acc.info.numeric_token[0] = (-1i8) as u8;
            } else {
                scratch.acc.info.numeric_token = write_cstr::<6>(b"1234");
            }
            scratch.acc.info.year = 126 + (op as i32 % 3);
            scratch.acc.info.year_day = (op as i32 * 7) % 365;
            scratch.acc.coin = (next_u32(&mut rng) & 0x0FFF_FFFF) as i32;
            scratch.acc.donate = i32::from(rng.next_u16());

            let mut next_ser = 1000u64 + (op as u64) * 100u64;
            for c in 0..2usize {
                {
                    let ch = &mut scratch.acc.chars[c];
                    ch.mob_name = fill_hero_name(seed % 100, c);
                    ch.class = ((seed as usize + c + op) % 4) as u8;
                    ch.home_town_x = (2100 + (rng.next_u16() % 30)) as i16;
                    ch.home_town_y = (2100 + (rng.next_u16() % 30)) as i16;
                    ch.exp = i64::from(next_u32(&mut rng)) * 17;
                    ch.coin = i32::from(rng.next_u16()) * 10;
                    ch.base_score.level = ((rng.next_u16() % 400) + 1) as i16;
                    ch.base_score.hp = 1000;
                    ch.base_score.max_hp = 1000;
                    ch.current_score = ch.base_score;
                    for e in 0..3usize {
                        ch.equip[e].index = (500 + ((op + e) % 40)) as i16;
                        ch.equip[e].effects[0].effect = 43;
                        ch.equip[e].effects[0].value = (e + (op % 9)) as u8;
                        scratch.serials.serials[SerialSlots::equip_offset(c, e)] = next_ser;
                        next_ser += 1;
                    }
                    for k in 0..10usize {
                        ch.carry[k].index = (400 + ((op + k) % 20)) as i16;
                        ch.carry[k].effects[0].effect = 61;
                        ch.carry[k].effects[0].value = (k + 1) as u8;
                        scratch.serials.serials[SerialSlots::carry_offset(c, k)] = next_ser;
                        next_ser += 1;
                    }
                }
                scratch.acc.mob_extra[c].class_master = ((op + c) % 4 + 1) as i16;
                scratch.acc.mob_extra[c].fame = i32::from(rng.next_u16());
                scratch.acc.mob_extra[c].mortal_quests[1] = 1;
                scratch.acc.affects[c][0].kind = 1;
                scratch.acc.affects[c][0].value = 10;
                scratch.acc.affects[c][0].time = 300;
                scratch.acc.short_skill[c][0] = (op & 0xFF) as u8;
            }
            for i in 0..8usize {
                scratch.acc.cargo[i].index = (700 + ((seed as usize + i) % 50)) as i16;
                scratch.acc.cargo[i].effects[0].effect = 2;
                scratch.acc.cargo[i].effects[0].value = 5;
                scratch.serials.serials[SerialSlots::cargo_offset(i)] = next_ser;
                next_ser += 1;
            }

            account_to_proto_into(&scratch.acc, &scratch.serials, 77 + op as u64, &mut scratch.proto_acc);
            scratch.wire_pb.clear();
            let _ = scratch.proto_acc.encode(&mut scratch.wire_pb);
            scratch.proto_in.clear();
            let _ = scratch.proto_in.merge(scratch.wire_pb.as_slice());
            let _ = proto_to_account_into(&scratch.proto_in, &mut scratch.acc_out, &mut scratch.ser_out);

            let _ = encode_account_file(&scratch.acc_out, &mut *scratch.acc_raw);
            h.write_bytes(&*scratch.acc_raw);
            for c in 0..4usize {
                for e in 0..16usize {
                    h.write_u64(scratch.ser_out.serials[SerialSlots::equip_offset(c, e)]);
                }
            }
            for c in 0..4usize {
                for k in 0..64usize {
                    h.write_u64(scratch.ser_out.serials[SerialSlots::carry_offset(c, k)]);
                }
            }
            for i in 0..128usize {
                h.write_u64(scratch.ser_out.serials[SerialSlots::cargo_offset(i)]);
            }
            h.write_u64(scratch.proto_in.version);

            scratch.plain.resize(SZ_ACCOUNT_LOGIN, 0);
            let m_login = MsgAccountLogin {
                header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, (op % 100) as u16),
                account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(b"S3CRET"),
                account_name: aname_buf,
                tid: [0; 52],
                version: 7556,
                force: 1,
                mac: [0; 4],
            };
            let _ = m_login.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_ACCOUNT_LOGIN, &mut h);

            scratch.plain.resize(SZ_CNF_ACCOUNT_LOGIN, 0);
            let m_cnf = MsgDbCnfAccountLogin {
                header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, (op % 100) as u16),
                hash_key_table: [0; 16],
                unknow_28: 0,
                sel: build_sel_char(&scratch.acc_out),
                cargo: scratch.acc_out.cargo,
                coin: scratch.acc_out.coin,
                account_name: aname_buf,
                keys: [0; 12],
            };
            let _ = m_cnf.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_CNF_ACCOUNT_LOGIN, &mut h);

            scratch.plain.resize(SZ_CNF_CHARACTER_LOGIN, 0);
            let m_cl = MsgCnfCharacterLogin {
                header: MsgHeader::new(
                    SZ_CNF_CHARACTER_LOGIN,
                    opcodes::DB_CNF_CHARACTER_LOGIN,
                    (op % 100) as u16,
                ),
                pos_x: scratch.acc_out.chars[0].home_town_x,
                pos_y: scratch.acc_out.chars[0].home_town_y,
                mob: scratch.acc_out.chars[0].clone(),
                slot: 0,
                client_id: 42,
                weather: 0,
                short_skill: scratch.acc_out.short_skill[0],
                unk: [0; 2],
                unk2: [0; 765],
                affect: scratch.acc_out.affects[0],
                mob_extra: scratch.acc_out.mob_extra[0],
                donate: scratch.acc_out.donate,
            };
            let _ = m_cl.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_CNF_CHARACTER_LOGIN, &mut h);

            scratch.plain.resize(SZ_SAVE_MOB, 0);
            let mut handoff = [ItemHandoff {
                from_account: [0; 16],
                from_char: 0,
                from_carry: 0,
                item: Default::default(),
            }; MAX_ITEM_HANDOFF];
            handoff[0].from_account = write_cstr::<ACCOUNTNAME_LENGTH>(b"PARTNER01");
            handoff[0].item = scratch.acc_out.chars[0].carry[0];
            let m_save = MsgSaveMob {
                header: MsgHeader::new(SZ_SAVE_MOB, opcodes::DB_SAVE_MOB, (op % 100) as u16),
                slot: 0,
                mob: scratch.acc_out.chars[0].clone(),
                cargo: scratch.acc_out.cargo,
                coin: scratch.acc_out.coin,
                short_skill: scratch.acc_out.short_skill[0],
                account_name: aname_buf,
                export: 0,
                extra: scratch.acc_out.mob_extra[0],
                affect: scratch.acc_out.affects[0],
                donate: scratch.acc_out.donate,
                handoff_count: 1,
                handoff,
            };
            let _ = m_save.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_SAVE_MOB, &mut h);

            scratch.plain.resize(SZ_DB_BUG_REPORT, 0);
            let m_bug = MsgDbBugReport {
                header: MsgHeader::new(SZ_DB_BUG_REPORT, opcodes::DB_BUG_REPORT, 1),
                account_name: aname_buf,
                mob_name: scratch.acc_out.chars[0].mob_name,
                server: 0,
                pos_x: 2100,
                pos_y: 2100,
                text: write_cstr::<128>(b"ping @everyone smoke test"),
            };
            let _ = m_bug.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_DB_BUG_REPORT, &mut h);

            scratch.plain.resize(SZ_UPDATE_EXP_RANKING, 0);
            let m_rk = MsgUpdateExpRanking {
                header: MsgHeader::new(SZ_UPDATE_EXP_RANKING, opcodes::UPDATE_EXP_RANKING, 1),
                rank_info: RankEntry::from_parts(
                    &scratch.acc_out.chars[0].mob_name,
                    scratch.acc_out.chars[0].exp,
                    i32::from(scratch.acc_out.mob_extra[0].class_master),
                    i32::from(scratch.acc_out.chars[0].base_score.level),
                    i32::from(scratch.acc_out.chars[0].class),
                ),
            };
            let _ = m_rk.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_UPDATE_EXP_RANKING, &mut h);

            scratch.plain.resize(SZ_GUILD_INFO, 0);
            let m_gi = MsgGuildInfo {
                header: MsgHeader::new(SZ_GUILD_INFO, opcodes::GUILD_INFO, 0),
                guild: 100 + (op as i32 % 50),
                info: GuildInfo {
                    fame: 42,
                    clan: 7,
                    citizen: 1,
                    sub1: 0,
                    sub2: 0,
                    sub3: 0,
                },
            };
            let _ = m_gi.encode(&mut scratch.plain);
            roundtrip_pkt(&mut scratch, SZ_GUILD_INFO, &mut h);
        }

        let digest = h.finish();
        combined ^= digest;
        digests.push(digest);
    }

    (digests, combined)
}
