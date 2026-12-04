//! Fuzz target for `TmWorld` client message sequences (`fuzz_client_message.cpp` against production Rust `tmsrv`).

use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Instant;

use dbsrv_core::protocol::account_types::{Mob, SelChar};
use dbsrv_core::protocol::mob_codec::{decode_mob, encode_mob};
use dbsrv_core::protocol::{HEADER_SIZE, MAX_MESSAGE_SIZE, MOB_SIZE};
use tmsrv::sink::{BASE_TICK_OFFSET_MS, LiveSink};
use tmsrv::world::TmWorld;
use tmsrv::world::dispatch::{dispatch_client_packet, dispatch_db_packet};
use tmsrv::world::loader::boot_from_dir;
use tmsrv_core::netguard::packet_sizes::client_message_min_size;
use tmsrv_core::packets::db_login_packets::{
    MSG_CNF_CHARACTER_LOGIN_SIZE, MSG_DB_CNF_ACCOUNT_LOGIN_SIZE, encode_sel_char,
};
use tmsrv_core::packets::write_header;
use tmsrv_core::tables::USER_PLAY;
use tmsrv_core::tables::client_message_tables::APP_VERSION;
use tmsrv_core::tables::db_message_tables::{
    MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE, MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE, MSG_DB_CNF_CHARACTER_LOGIN_OPCODE, USER_SELCHAR,
};
use tmsrv_core::tables::sec_timer_tables::{USER_EMPTY, USER_SAVING4QUIT};

pub const K_CONN: usize = 1;
pub const K_MAX_PACKETS: usize = 16;

/// Exact 66 client opcodes in the same order as legacy `tests/fuzz/fuzz_client_message.cpp::kTypes`
/// so versioned regression files in `tests/fuzz/regress/client/` replay identically.
pub const K_TYPES: [u16; 66] = [
    0x020D, //  0: _MSG_AccountLogin
    0x0213, //  1: _MSG_CharacterLogin
    0x0215, //  2: _MSG_CharacterLogout
    0x0211, //  3: _MSG_DeleteCharacter
    0x0FAA, //  4: _MSG_ReqTransper
    0x02BC, //  5: _MSG_MessageLog
    0x020F, //  6: _MSG_CreateCharacter
    0x0FDE, //  7: _MSG_AccountSecure
    0x0333, //  8: _MSG_MessageChat
    0x036C, //  9: _MSG_Action
    0x0366, // 10: _MSG_Action2
    0x0368, // 11: _MSG_Action3
    0x036A, // 12: _MSG_Motion
    0x0336, // 13: _MSG_UpdateScore
    0x0369, // 14: _MSG_NoViewMob
    0x0289, // 15: _MSG_Restart
    0x028C, // 16: _MSG_Deprivate
    0x028E, // 17: _MSG_Challange
    0x028F, // 18: _MSG_ChallangeConfirm
    0x0290, // 19: _MSG_ReqTeleport
    0x027B, // 20: _MSG_REQShopList
    0x0388, // 21: _MSG_Deposit
    0x0387, // 22: _MSG_Withdraw
    0x037E, // 23: _MSG_RemoveParty
    0x037F, // 24: _MSG_SendReqParty
    0x03AB, // 25: _MSG_AcceptParty
    0x0376, // 26: _MSG_TradingItem
    0x0334, // 27: _MSG_MessageWhisper
    0x0291, // 28: _MSG_ChangeCity
    0x0399, // 29: _MSG_PKMode
    0x039A, // 30: _MSG_ReqTradeList
    0x0374, // 31: _MSG_UpdateItem
    0x028B, // 32: _MSG_Quest
    0x0378, // 33: _MSG_SetShortSkill
    0x0367, // 34: _MSG_Attack
    0x039D, // 35: _MSG_AttackOne
    0x039E, // 36: _MSG_AttackTwo
    0x0272, // 37: _MSG_DropItem
    0x0270, // 38: _MSG_GetItem
    0x0384, // 39: _MSG_QuitTrade
    0x0373, // 40: _MSG_UseItem
    0x0277, // 41: _MSG_ApplyBonus
    0x0397, // 42: _MSG_SendAutoTrade
    0x0398, // 43: _MSG_ReqBuy
    0x0379, // 44: _MSG_Buy
    0x037A, // 45: _MSG_Sell
    0x0383, // 46: _MSG_Trade
    0x03A6, // 47: _MSG_CombineItem
    0x039F, // 48: _MSG_ReqRanking
    0x02D3, // 49: _MSG_CombineItemEhre
    0x03C0, // 50: _MSG_CombineItemTiny
    0x02C4, // 51: _MSG_CombineItemShany
    0x03B5, // 52: _MSG_CombineItemAilyn
    0x03BA, // 53: _MSG_CombineItemAgatha
    0x02D2, // 54: _MSG_CombineItemOdin
    0x02E2, // 55: _MSG_CombineItemOdin2
    0x02E4, // 56: _MSG_DeleteItem
    0x03D5, // 57: _MSG_InviteGuild
    0x02E5, // 58: _MSG_SplitItem
    0x02C3, // 59: _MSG_CombineItemLindy
    0x02E1, // 60: _MSG_CombineItemAlquimia
    0x02D4, // 61: _MSG_CombineItemExtracao
    0x0E12, // 62: _MSG_GuildAlly
    0x0E0E, // 63: _MSG_War
    0x02CD, // 64: _MSG_CapsuleInfo
    0x03CC, // 65: _MSG_PutoutSeal
];

/// In-process `TmWorld` harness matching `fuzz_client_message.cpp`.
pub struct ClientFuzzer {
    world: TmWorld,
    sink: LiveSink,
    base_mob: Mob,
    ip_seq: u32,
    gen_seq: u64,
    db_acc_cnf: Vec<u8>,
    db_char_cnf: Vec<u8>,
}

impl ClientFuzzer {
    /// Boots the real game-tree (`<tree>/TMSRV/Run`) and verifies the login/logout roundtrip once.
    pub fn boot(tree: &Path) -> Result<Self, String> {
        let run_dir = tree.join("TMSRV").join("Run");
        let (world, mut sink) = boot_from_dir(run_dir, Instant::now())?;
        sink.db_connected = true;
        sink.virtual_tick_ms = Some(BASE_TICK_OFFSET_MS);
        sink.client_outbox.clear();
        sink.db_outbox.clear();
        sink.logs.clear();
        sink.metric_deltas.clear();

        let tk_path = tree.join("DBSRV").join("Run").join("BaseMob").join("TK");
        let tk_bytes = fs::read(&tk_path).map_err(|e| format!("read {}: {e}", tk_path.display()))?;
        if tk_bytes.len() < MOB_SIZE {
            return Err(format!("BaseMob/TK too small ({} B)", tk_bytes.len()));
        }
        let mut base_mob = decode_mob(&tk_bytes[..MOB_SIZE]);
        base_mob.mob_name.fill(0);
        base_mob.mob_name[..6].copy_from_slice(b"Fuzzer");

        let mut db_acc_cnf = vec![0u8; MSG_DB_CNF_ACCOUNT_LOGIN_SIZE];
        write_header(
            &mut db_acc_cnf,
            MSG_DB_CNF_ACCOUNT_LOGIN_SIZE as u16,
            MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE,
            K_CONN as i16,
            0,
        );
        let mut sel = SelChar::default();
        sel.mob_name[0] = base_mob.mob_name;
        sel.score[0] = base_mob.current_score;
        encode_sel_char(&sel, &mut db_acc_cnf[32..872]);
        db_acc_cnf[1900..1904].copy_from_slice(b"FUZZ");

        let mut db_char_cnf = vec![0u8; MSG_CNF_CHARACTER_LOGIN_SIZE];
        write_header(
            &mut db_char_cnf,
            MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
            MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
            K_CONN as i16,
            0,
        );
        db_char_cnf[12..14].copy_from_slice(&2100i16.to_le_bytes());
        db_char_cnf[14..16].copy_from_slice(&2100i16.to_le_bytes());
        encode_mob(&base_mob, &mut db_char_cnf[16..16 + MOB_SIZE]);

        let mut fuzzer = Self {
            world,
            sink,
            base_mob,
            ip_seq: 0,
            gen_seq: 0,
            db_acc_cnf,
            db_char_cnf,
        };

        // Sanity-check full login path once before fuzzing so fuzz inputs actually reach handlers.
        fuzzer.reset_user()?;
        fuzzer.accept()?;
        fuzzer.login_account()?;
        fuzzer.login_character()?;
        fuzzer.reset_user()?;
        Ok(fuzzer)
    }

    /// Executes one fuzz input blob and returns a behavioral signature hash for corpus feedback.
    pub fn run_one(&mut self, data: &[u8]) -> Result<u64, String> {
        if data.is_empty() {
            return Ok(0);
        }
        self.reset_user()?;
        self.accept()?;
        let stage = data[0] % 4;
        if stage >= 1 {
            self.login_account()?;
        }
        if stage >= 2 {
            self.login_character()?;
        }

        let mut sig = u64::from(stage) | 0x9E37_79B9_7F4A_7C15;
        let mut pos = 1usize;
        let mut msg = Vec::with_capacity(256);

        for _ in 0..K_MAX_PACKETS {
            if pos + 4 > data.len() {
                break;
            }
            let pick = data[pos];
            pos += 1;
            let opcode = if pick == 255 {
                if pos + 5 > data.len() {
                    break;
                }
                let raw = u16::from_le_bytes([data[pos], data[pos + 1]]);
                pos += 2;
                raw
            } else {
                K_TYPES[usize::from(pick) % K_TYPES.len()]
            };

            let clock_step = u32::from(data[pos]) * 50;
            pos += 1;
            let tick = self.sink.advance_virtual_tick_ms(clock_step);

            let raw_body_len = usize::from(u16::from_le_bytes([data[pos], data[pos + 1]]));
            pos += 2;
            let max_body = MAX_MESSAGE_SIZE - HEADER_SIZE;
            let body_len = (raw_body_len % (max_body + 1)).min(data.len().saturating_sub(pos));

            let msg_size = HEADER_SIZE + body_len;
            msg.clear();
            msg.resize(msg_size, 0);
            write_header(&mut msg, msg_size as u16, opcode as i16, K_CONN as i16, tick);
            msg[HEADER_SIZE..msg_size].copy_from_slice(&data[pos..pos + body_len]);
            pos += body_len;

            dispatch_client_packet(&mut self.world, &mut self.sink, K_CONN, &msg, false);
            sig = self.mix_step_signature(sig, opcode);
            self.drain_outboxes();
        }

        self.reset_user()?;
        Ok(sig)
    }

    fn mix_step_signature(&self, mut sig: u64, opcode: u16) -> u64 {
        let mode = self.world.users[K_CONN].mode as u64;
        let out_n = self.sink.client_outbox.len().min(15) as u64;
        let db_n = self.sink.db_outbox.len().min(7) as u64;
        let first_out = self
            .sink
            .client_outbox
            .first()
            .filter(|m| m.payload.len() >= 6)
            .map_or(0u64, |m| u64::from(u16::from_le_bytes([m.payload[4], m.payload[5]])));
        sig = sig.wrapping_mul(0x0100_0000_01b3) ^ u64::from(opcode);
        sig = sig.wrapping_mul(0x0100_0000_01b3) ^ (mode << 24) ^ (out_n << 20) ^ (db_n << 16) ^ first_out;
        sig
    }

    fn drain_outboxes(&mut self) {
        self.sink.client_outbox.clear();
        self.sink.db_outbox.clear();
        self.sink.logs.clear();
        self.sink.metric_deltas.clear();
    }

    fn reset_user(&mut self) -> Result<(), String> {
        if self.world.users[K_CONN].mode != USER_EMPTY || self.world.users[K_CONN].sock_active {
            self.world.on_client_disconnect(&mut self.sink, K_CONN);
        }
        if self.world.users[K_CONN].mode == USER_SAVING4QUIT {
            let mut logout = [0u8; HEADER_SIZE];
            let tick = self.sink.tick_ms();
            write_header(
                &mut logout,
                HEADER_SIZE as u16,
                MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE,
                K_CONN as i16,
                tick,
            );
            dispatch_db_packet(&mut self.world, &mut self.sink, &logout);
        }
        if self.world.users[K_CONN].mode != USER_EMPTY || self.world.users[K_CONN].sock_active {
            self.world.on_client_disconnect(&mut self.sink, K_CONN);
        }
        self.world.runtime.server_down = -1000;
        self.world.client.server_down = -1000;
        self.world.imple.server_down = -1000;
        self.world.sec_timer.server_down = -1000;
        self.sink.quit_requested = None;
        self.drain_outboxes();
        if self.world.users[K_CONN].mode != USER_EMPTY {
            return Err(format!(
                "slot {K_CONN} failed to return to USER_EMPTY (mode={})",
                self.world.users[K_CONN].mode
            ));
        }
        Ok(())
    }

    fn accept(&mut self) -> Result<(), String> {
        self.ip_seq = self.ip_seq.wrapping_add(1);
        self.gen_seq = self.gen_seq.wrapping_add(1);
        let ip = Ipv4Addr::new(
            10,
            ((self.ip_seq >> 16) & 0xFF) as u8,
            ((self.ip_seq >> 8) & 0xFF) as u8,
            (self.ip_seq & 0xFF) as u8,
        );
        let slot = self
            .world
            .on_client_accept(&mut self.sink, ip, self.gen_seq)
            .map_err(|e| format!("on_client_accept failed: {}", String::from_utf8_lossy(&e)))?;
        if slot != K_CONN {
            return Err(format!("expected accepted slot {K_CONN}, got {slot}"));
        }
        Ok(())
    }

    fn login_account(&mut self) -> Result<(), String> {
        let tick = self.sink.tick_ms();
        let mut req = [0u8; 120];
        write_header(&mut req, 120, 0x020D, K_CONN as i16, tick);
        req[12..17].copy_from_slice(b"senha");
        req[28..32].copy_from_slice(b"FUZZ");
        req[96..100].copy_from_slice(&APP_VERSION.to_le_bytes());
        dispatch_client_packet(&mut self.world, &mut self.sink, K_CONN, &req, false);

        let cnf = self.db_acc_cnf.clone();
        dispatch_db_packet(&mut self.world, &mut self.sink, &cnf);
        self.drain_outboxes();

        if self.world.users[K_CONN].mode != USER_SELCHAR {
            return Err(format!(
                "account login did not reach USER_SELCHAR (mode={})",
                self.world.users[K_CONN].mode
            ));
        }
        Ok(())
    }

    fn login_character(&mut self) -> Result<(), String> {
        let tick = self.sink.tick_ms();
        let mut req = [0u8; 36];
        write_header(&mut req, 36, 0x0213, K_CONN as i16, tick);
        req[12..16].copy_from_slice(&0i32.to_le_bytes());
        dispatch_client_packet(&mut self.world, &mut self.sink, K_CONN, &req, false);

        let mut cnf = self.db_char_cnf.clone();
        encode_mob(&self.base_mob, &mut cnf[16..16 + MOB_SIZE]);
        dispatch_db_packet(&mut self.world, &mut self.sink, &cnf);
        self.drain_outboxes();

        if self.world.users[K_CONN].mode != USER_PLAY {
            return Err(format!(
                "character login did not reach USER_PLAY (mode={})",
                self.world.users[K_CONN].mode
            ));
        }
        Ok(())
    }
}

/// Builds deterministic initial seeds (`stage0..3` × every opcode in `K_TYPES`), mirroring `WriteSeeds`.
#[must_use]
pub fn default_client_seeds() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::with_capacity(4 * K_TYPES.len());
    for stage in 0u8..4 {
        for (i, &opcode) in K_TYPES.iter().enumerate() {
            let body = client_message_min_size(opcode).saturating_sub(HEADER_SIZE);
            let mut seed = Vec::with_capacity(5 + body);
            seed.push(stage);
            seed.push(i as u8);
            seed.push(20);
            seed.extend_from_slice(&(body as u16).to_le_bytes());
            seed.resize(5 + body, 0);
            out.push((format!("stage{stage}-type{opcode:04x}"), seed));
        }
    }
    out
}

/// Writes `default_client_seeds()` into `dir`.
pub fn write_client_seeds(dir: &Path) -> Result<usize, String> {
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let seeds = default_client_seeds();
    for (name, bytes) in &seeds {
        fs::write(dir.join(name), bytes).map_err(|e| format!("write {name}: {e}"))?;
    }
    Ok(seeds.len())
}
