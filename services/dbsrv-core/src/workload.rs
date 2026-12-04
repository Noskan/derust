//! Deterministic 100-seed simulation workload across all 5 DBSrv subsystems.
//!
//! Mirrors `scratch/legacy_dbsrv_bench.cpp` instruction-for-instruction so both the legacy
//! C++17 baseline and the Safe Rust implementation execute identical workloads and produce
//! bit-exact FNV-1a 64-bit digests for A/B differential parity verification.

use crate::guild::{DbMetrics, GuildTransferTable};
use crate::prng::{Fnv1a64, W2Rng};
use crate::protocol::account_types::{AccountFile, build_sel_char};
use crate::protocol::framer::PacketFramer;
use crate::protocol::types::{Item, ItemEffect, ItemHandoff};
use crate::protocol::{
    ACCOUNTNAME_LENGTH, CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL,
    CLASS_MASTER_SCELESTIAL, EF_HWORDGUILD, EF_LWORDGUILD, MAX_CARRY, MAX_DBACCOUNT, MAX_RANK_INDEX, MAX_SERVER,
    MAX_SERVERGROUP, MOB_PER_ACCOUNT, NAME_LENGTH,
};
use crate::ranking::{GrindRanking, RankConnId, normalize_class_master};
use crate::serials::{AccountSerialState, SerialSlots, SerialTracker, flatten_account_items};
use crate::sessions::{AccountSession, CharacterSlot, SessionIdx, SessionRegistry};

/// Per-seed FNV-1a 64-bit digests across all 5 benchmarked DBSrv subsystems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedDigest {
    /// Wire cipher encryption, framing, and decryption digest.
    pub cipher: u64,
    /// Session registry lookup, MAC counting, and character-select digest.
    pub session: u64,
    /// Anti-dupe 4-pass serial inference and trade handoff resolution digest.
    pub serial: u64,
    /// Top-500 grind ranking insertion, promotion, and table digest.
    pub rank: u64,
    /// Guild transfer conversion and Prometheus metrics formatting digest.
    pub guild: u64,
}

impl SeedDigest {
    /// Combined XOR checksum of all 5 subsystem digests.
    #[must_use]
    pub const fn combined_xor(self) -> u64 {
        self.cipher ^ self.session ^ self.serial ^ self.rank ^ self.guild
    }
}

fn copy_name(dst: &mut [u8], s: &str) {
    dst.fill(0);
    let b = s.as_bytes();
    let n = b.len().min(dst.len());
    dst[..n].copy_from_slice(&b[..n]);
}

fn make_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8) -> Item {
    Item::new(
        index,
        [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect::default(),
        ],
    )
}

fn run_cipher_bench(seed: u32, ops: u32, rng: &mut W2Rng, h: &mut Fnv1a64) {
    let mut sock_out = PacketFramer::new();
    sock_out.set_max_send_buffer(16 * 1024 * 1024);
    sock_out.mark_initialized();
    let mut sock_in = PacketFramer::new();
    sock_in.mark_initialized();
    let mut msg_buf = [0u8; 2048];

    for op in 0..ops {
        let tick = seed.wrapping_mul(1000).wrapping_add(op);
        let sz = 12 + (rng.next_usize() % 1024);
        let msg = &mut msg_buf[..sz];
        msg.fill(0);
        msg[0..2].copy_from_slice(&(sz as u16).to_le_bytes());
        let msg_type = (0x0800 | (rng.next_u16() % 32)).to_le_bytes();
        let id = (rng.next_u16() % 1000).to_le_bytes();
        msg[4..6].copy_from_slice(&msg_type);
        msg[6..8].copy_from_slice(&id);
        for slot in &mut msg[12..] {
            *slot = (rng.next_u16() & 0xFF) as u8;
        }
        let keyword = (rng.next_u16() % 256) as u8;
        let _ = sock_out.queue_message(msg, keyword, tick);
        if ((op + 1) % 32 == 0) || (op + 1 == ops) {
            let pending = sock_out.pending_send();
            h.write_bytes(pending);
            let _ = sock_in.push_recv_bytes(pending);
            let pending_len = pending.len();
            sock_out.consume_send(pending_len);
            while let Ok(Some((frame, dec))) = sock_in.pop_message() {
                let err_code = i32::from(!frame.checksum_ok);
                h.write_i32(err_code);
                h.write_bytes(dec);
            }
        }
    }
}

fn run_session_bench(seed: u32, ops: u32, rng: &mut W2Rng, h: &mut Fnv1a64, reg: &mut SessionRegistry) {
    reg.clear();
    let mut active_idx = Vec::with_capacity(512);
    let mut names = [[0u8; ACCOUNTNAME_LENGTH]; 512];
    let mut macs = [[0i32; 4]; 512];
    let mut used_slots = vec![false; MAX_DBACCOUNT];
    let faces = [21i16, 22, 23, 24, 25, 32];

    for a in 0..512usize {
        let mut idx = (a * 19 + seed as usize) % MAX_DBACCOUNT;
        while used_slots[idx] {
            idx = (idx + 1) % MAX_DBACCOUNT;
        }
        used_slots[idx] = true;
        let sidx = SessionIdx::from_raw(idx).expect("idx < MAX_DBACCOUNT");
        active_idx.push(sidx);

        let slot = CharacterSlot::new((rng.next_usize() % MOB_PER_ACCOUNT) as i32).ok();
        let mut file = AccountFile::default();
        copy_name(&mut file.info.account_name, &format!("ACC{:03}_{:02X}", a, seed & 0xFF));
        names[a] = file.info.account_name;
        for (m, mac_slot) in macs[a].iter_mut().enumerate() {
            *mac_slot = ((a % 64) * 100 + m) as i32;
        }
        for c in 0..MOB_PER_ACCOUNT {
            copy_name(&mut file.chars[c].mob_name, &format!("Hero_{a:03}_{c}"));
            file.chars[c].equip[0].index = faces[(a + c) % 6];
            file.chars[c].guild = ((a * 3 + c) % 500) as u16;
            file.chars[c].home_town_x = (2100 + c) as i16;
            file.chars[c].home_town_y = (2100 + (a % 20)) as i16;
            file.chars[c].current_score.level = (1 + ((a + c) % 400)) as i16;
            file.chars[c].coin = ((a + 1) * 1000) as i32;
            file.chars[c].exp = ((a + 1) as i64) * 123_456 + c as i64;
            file.mob_extra[c].class_master = ((a + c) % 3 + 1) as i16;
            file.mob_extra[c].mortal_face = (1 + (c % 5)) as i16;
        }
        let account_key = AccountSession::normalize_name(&file.info.account_name);
        reg.insert(AccountSession {
            idx: sidx,
            account_key,
            slot,
            secure_pass: false,
            mac: macs[a],
            file,
        });
    }

    for op in 0..ops {
        let q = rng.next_usize() % 512;
        let found = if op % 10 == 0 {
            reg.find_by_account(b"NOTFOUND_ACC")
        } else {
            reg.find_by_account(&names[q])
        };
        let mac_cnt = reg.count_by_mac(macs[q]) as i32;
        h.write_i32(found.map_or(0, |id| id.get() as i32));
        h.write_i32(mac_cnt);
        if let Some(sess) = reg.get(active_idx[q]) {
            let sel = build_sel_char(&sess.file);
            for c in 0..MOB_PER_ACCOUNT {
                h.write_u16(sel.home_town_x[c] as u16);
                h.write_u16(sel.home_town_y[c] as u16);
                h.write_u16(sel.guild[c]);
                h.write_u16(sel.equip[c][0].index as u16);
                h.write_i32(sel.coin[c]);
                h.write_i64(sel.exp[c]);
            }
        }
    }
    reg.clear();
}

fn run_serial_bench(ops: u32, rng: &mut W2Rng, h: &mut Fnv1a64) {
    const NUM_ACCS: usize = 32;
    let mut tracker = SerialTracker::new();
    let mut files = vec![AccountFile::default(); NUM_ACCS];

    for (a, file) in files.iter_mut().enumerate() {
        copy_name(&mut file.info.account_name, &format!("SER{a:02}"));
        let mut st = AccountSerialState {
            version: 1,
            ..Default::default()
        };
        for (e, slot) in file.chars[0].equip.iter_mut().enumerate().take(4) {
            let it = make_item((700 + e) as i16, 43, (e + 1) as u8, 0, 0);
            *slot = it;
            let idx = SerialSlots::equip_offset(0, e);
            st.items[idx] = it.to_bits();
            st.serials[idx] = tracker.alloc_serial();
        }
        for (c, slot) in file.chars[0].carry.iter_mut().enumerate().take(20) {
            let it = make_item((400 + ((a + c) % 40)) as i16, 61, (1 + (c % 5)) as u8, 0, 0);
            *slot = it;
            let idx = SerialSlots::carry_offset(0, c);
            st.items[idx] = it.to_bits();
            st.serials[idx] = tracker.alloc_serial();
        }
        for (b, slot) in file.cargo.iter_mut().enumerate().take(8) {
            let it = make_item((900 + b) as i16, 0, 0, 0, 0);
            *slot = it;
            let idx = SerialSlots::cargo_offset(b);
            st.items[idx] = it.to_bits();
            st.serials[idx] = tracker.alloc_serial();
        }
        tracker.insert_state(&file.info.account_name, st);
    }

    for op in 0..ops {
        let a = rng.next_usize() % NUM_ACCS;
        let mod_slot = rng.next_usize() % 20;
        if !files[a].chars[0].carry[mod_slot].is_empty() {
            files[a].chars[0].carry[mod_slot].effects[0].value ^= 1;
        }
        let mv_from = rng.next_usize() % 20;
        let mv_to = 20 + (rng.next_usize() % 10);
        if !files[a].chars[0].carry[mv_from].is_empty() && files[a].chars[0].carry[mv_to].is_empty() {
            files[a].chars[0].carry[mv_to] = files[a].chars[0].carry[mv_from];
            files[a].chars[0].carry[mv_from] = Item::empty();
        }
        if op % 5 == 0 {
            let del_slot = 20 + (rng.next_usize() % 10);
            files[a].chars[0].carry[del_slot] = Item::empty();
        }
        let new_slot = 30 + (rng.next_usize() % 10);
        if files[a].chars[0].carry[new_slot].is_empty() {
            files[a].chars[0].carry[new_slot] = make_item((412 + (rng.next_usize() % 30)) as i16, 43, 7, 0, 0);
        }

        let b = (a + 1 + (rng.next_usize() % (NUM_ACCS - 1))) % NUM_ACCS;
        let src_carry = rng.next_usize() % 20;
        let dst_carry = 40 + (rng.next_usize() % 10);
        let mut handoffs = [ItemHandoff::default(); 1];
        let mut h_len = 0usize;
        if !files[b].chars[0].carry[src_carry].is_empty() && files[a].chars[0].carry[dst_carry].is_empty() {
            let traded = files[b].chars[0].carry[src_carry];
            files[b].chars[0].carry[src_carry] = Item::empty();
            files[a].chars[0].carry[dst_carry] = traded;
            handoffs[0] = ItemHandoff {
                from_account: files[b].info.account_name,
                from_char: 0,
                from_carry: src_carry as i32,
                item: traded,
            };
            h_len = 1;
            if op % 2 == 1 {
                let b_items = flatten_account_items(&files[b]);
                if let Some((vb, _)) = tracker.save_and_assign(&files[b].info.account_name, &b_items, &[]) {
                    h.write_u64(vb);
                }
            }
        }

        let a_items = flatten_account_items(&files[a]);
        if let Some((ver, resolved_mask)) =
            tracker.save_and_assign(&files[a].info.account_name, &a_items, &handoffs[..h_len])
        {
            h.write_u64(ver);
            h.write_u64(resolved_mask);
            if let Some(st) = tracker.state(&files[a].info.account_name) {
                for c in 0..MAX_CARRY {
                    h.write_u64(st.serials[SerialSlots::carry_offset(0, c)]);
                }
                h.write_u64(st.gone.len() as u64);
            }
        }
    }
}

fn run_rank_bench(ops: u32, rng: &mut W2Rng, h: &mut Fnv1a64) {
    let mut rs = GrindRanking::new();
    let cls_masters = [
        i32::from(CLASS_MASTER_MORTAL),
        i32::from(CLASS_MASTER_ARCH),
        i32::from(CLASS_MASTER_CELESTIAL),
        i32::from(CLASS_MASTER_CELESTIAL_CS),
        i32::from(CLASS_MASTER_SCELESTIAL),
    ];

    for op in 0..ops {
        let player_num = rng.next_usize() % 600;
        let name = format!("RankP_{player_num:03}");
        let exp = 1000 + i64::from(rng.next_u16()) * 50_000;
        let cm = cls_masters[rng.next_usize() % 5];
        let level = 1 + (rng.next_i32() % 400);
        let cls = rng.next_i32() % 4;

        if let Some(idx) = rs.find_index(name.as_bytes()) {
            let norm_cm = normalize_class_master(cm);
            let cur = rs.entry(idx);
            if (exp > cur.value && cur.class_master <= norm_cm) || cur.class_master < norm_cm {
                let new_idx = rs.increase_value(idx, exp, cm);
                h.write_i32(new_idx as i32);
            } else {
                h.write_i32(idx as i32);
            }
        } else {
            let conn = RankConnId::validated((op % MAX_SERVER as u32) as i32, (1 + (player_num % 990)) as i32);
            let res = rs.try_insert(name.as_bytes(), exp, cm, level, cls, conn);
            let (new_idx, old_tmsrv, old_pid) = match (res.new_rank, res.displaced) {
                (Some(r), Some((_, oc))) => (r as i32, oc.tmsrv_id, oc.player_id),
                _ => (-1, -1, -1),
            };
            h.write_i32(new_idx);
            h.write_i32(old_tmsrv);
            h.write_i32(old_pid);
        }
    }

    for i in 0..MAX_RANK_INDEX {
        let e = rs.entry(i);
        let c = rs.conns()[i];
        h.write_bytes(&e.name);
        h.write_i64(e.value);
        h.write_i32(e.class_master);
        h.write_i32(e.level);
        h.write_i32(e.class);
        h.write_i32(c.tmsrv_id);
        h.write_i32(c.player_id);
    }
}

fn run_guild_bench(seed: u32, ops: u32, rng: &mut W2Rng, h: &mut Fnv1a64) {
    let mut table = GuildTransferTable::new();
    let mut metrics = DbMetrics::benchmark_table();
    let mut prom_out = String::with_capacity(2048);

    for op in 0..ops {
        let group = (rng.next_usize() % MAX_SERVERGROUP) as i32;
        let gid = (1 + (rng.next_usize() % 250)) as u16;
        let mut it = make_item(508, EF_HWORDGUILD, (gid >> 8) as u8, EF_LWORDGUILD, (gid & 0xFF) as u8);
        let _ = table.convert_guild_item(group, &mut it);
        h.write_u8(it.effects[0].value);
        h.write_u8(it.effects[1].value);
        metrics.add((op as usize) % 12, 1.0);
        if (op + 1) % 20 == 0 {
            let now = 1_700_000_000i64 + i64::from(seed) + i64::from(op);
            metrics.render_into(&mut prom_out, Some(0), now);
            let bytes = prom_out.as_bytes();
            if let Some(pos) = prom_out.find("\nw2_dbsrv_start_time_seconds ") {
                h.write_bytes(&bytes[..pos + 1]);
                if let Some(nl) = prom_out[pos + 1..].find('\n') {
                    h.write_bytes(&bytes[pos + 1 + nl..]);
                }
            } else {
                h.write_bytes(bytes);
            }
        }
    }
    h.write_i32(table.len() as i32);
}

/// Runs one deterministic simulation seed across all 5 DBSrv subsystems and returns its digest.
#[must_use]
pub fn run_seed(seed: u32, ops: u32, reg: &mut SessionRegistry) -> SeedDigest {
    let mut rng = W2Rng::new(seed.wrapping_mul(2_654_435_761) | 1);
    let mut cipher = Fnv1a64::new();
    let mut session = Fnv1a64::new();
    let mut serial = Fnv1a64::new();
    let mut rank = Fnv1a64::new();
    let mut guild = Fnv1a64::new();

    run_cipher_bench(seed, ops, &mut rng, &mut cipher);
    run_session_bench(seed, ops, &mut rng, &mut session, reg);
    run_serial_bench(ops, &mut rng, &mut serial);
    run_rank_bench(ops, &mut rng, &mut rank);
    run_guild_bench(seed, ops, &mut rng, &mut guild);

    let _ = NAME_LENGTH;
    SeedDigest {
        cipher: cipher.finish(),
        session: session.finish(),
        serial: serial.finish(),
        rank: rank.finish(),
        guild: guild.finish(),
    }
}
