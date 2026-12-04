//! In-memory fake `DBSrv` answering `TmWorld` DB outbox packets (`Harness.cpp::AnswerDB`).

use std::collections::BTreeMap;

use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::account_types::{Mob, MobExtra, SelChar};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra, encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item};
use dbsrv_core::protocol::{
    CLASS_MASTER_MORTAL, MAX_AFFECT, MAX_CARGO, MOB_PER_ACCOUNT, MOB_SIZE, MOBEXTRA_SIZE, NAME_LENGTH,
};
use tmsrv_core::packets::db_login_packets::{
    MSG_CNF_CHARACTER_LOGIN_SIZE, MSG_CNF_DELETE_CHARACTER_SIZE, MSG_CNF_NEW_CHARACTER_SIZE,
    MSG_DB_CNF_ACCOUNT_LOGIN_SIZE, encode_sel_char,
};
use tmsrv_core::packets::db_packets::{
    MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE, MSG_REQ_TRANSPER_SIZE, decode_affects_wire, encode_affects_wire,
};
use tmsrv_core::packets::write_header;
use tmsrv_core::tables::client_message_tables::{
    MSG_DB_ACCOUNT_LOGIN_OPCODE, MSG_DB_CHARACTER_LOGIN_OPCODE, MSG_DB_CREATE_CHARACTER_OPCODE,
    MSG_DB_DELETE_CHARACTER_OPCODE,
};
use tmsrv_core::tables::db_message_tables::{
    MSG_ACCOUNT_SECURE_FAIL_OPCODE, MSG_ACCOUNT_SECURE_OPCODE, MSG_DB_ACCOUNT_LOGIN_FAIL_ACCOUNT_OPCODE,
    MSG_DB_ACCOUNT_LOGIN_FAIL_PASS_OPCODE, MSG_DB_ALREADY_PLAYING_OPCODE, MSG_DB_CHARACTER_LOGIN_FAIL_OPCODE,
    MSG_DB_CHECK_PRIMARY_ACCOUNT_OPCODE, MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE, MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE,
    MSG_DB_CNF_CHARACTER_LOGIN_OPCODE, MSG_DB_CNF_DELETE_CHARACTER_OPCODE, MSG_DB_CNF_NEW_CHARACTER_OPCODE,
    MSG_DB_DELETE_CHARACTER_FAIL_OPCODE, MSG_DB_NEW_CHARACTER_FAIL_OPCODE, MSG_DB_NO_NEED_SAVE_OPCODE,
    MSG_DB_SAVE_MOB_OPCODE, MSG_REQ_TRANSPER_OPCODE, MSG_SAVING_QUIT_OPCODE,
};

use crate::packet::{Packet, encode_standard, latin1_cstr, write_cstr};

/// Character record stored inside [`FakeDb`].
#[derive(Debug, Clone)]
pub struct StoredChar {
    pub used: bool,
    pub mob: Mob,
    pub extra: MobExtra,
    pub affect: [Affect; MAX_AFFECT],
    pub short_skill: [u8; 16],
}

impl Default for StoredChar {
    fn default() -> Self {
        Self {
            used: false,
            mob: Mob::default(),
            extra: MobExtra::default(),
            affect: [Affect::default(); MAX_AFFECT],
            short_skill: [0xFF; 16],
        }
    }
}

/// Account record stored inside [`FakeDb`].
#[derive(Debug, Clone)]
pub struct StoredAccount {
    pub pass: String,
    pub numeric: String,
    pub numeric_ok: bool,
    pub chars: [StoredChar; MOB_PER_ACCOUNT],
    pub cargo: [Item; MAX_CARGO],
    pub cargo_coin: i32,
    pub playing: bool,
    pub mac: [u32; 4],
}

impl Default for StoredAccount {
    fn default() -> Self {
        Self {
            pass: "senha".to_owned(),
            numeric: String::new(),
            numeric_ok: false,
            chars: std::array::from_fn(|_| StoredChar::default()),
            cargo: [Item::empty(); MAX_CARGO],
            cargo_coin: 0,
            playing: false,
            mac: [0; 4],
        }
    }
}

/// In-memory `CFileDB` substitute preserving characters across logout/relogin.
#[derive(Debug, Clone)]
pub struct FakeDb {
    pub accounts: BTreeMap<String, StoredAccount>,
    pub base_mobs: [Mob; 4],
}

impl FakeDb {
    #[must_use]
    pub fn new(base_mobs: [Mob; 4]) -> Self {
        Self {
            accounts: BTreeMap::new(),
            base_mobs,
        }
    }

    #[must_use]
    pub fn new_char(&self, cls: usize, name: &str) -> StoredChar {
        let mut mob = self.base_mobs[cls].clone();
        write_cstr(&mut mob.mob_name, name);
        let extra = MobExtra {
            class_master: CLASS_MASTER_MORTAL,
            mortal_face: mob.equip[0].index,
            ..MobExtra::default()
        };
        StoredChar {
            used: true,
            mob,
            extra,
            affect: [Affect::default(); MAX_AFFECT],
            short_skill: [0xFF; 16],
        }
    }

    /// Processes a single `TmWorld -> DBSrv` packet and returns zero or more `DBSrv -> TmWorld` replies.
    pub fn answer(&mut self, pkt: &Packet, user_account: &str, tick: u32) -> Vec<Vec<u8>> {
        let op = pkt.opcode();
        let id = pkt.id();
        let mut replies = Vec::new();

        match op {
            MSG_DB_ACCOUNT_LOGIN_OPCODE => self.handle_account_login(pkt, id, tick, &mut replies),
            MSG_DB_CHARACTER_LOGIN_OPCODE => self.handle_char_login(pkt, id, user_account, tick, &mut replies),
            MSG_DB_CREATE_CHARACTER_OPCODE => self.handle_create_char(pkt, id, user_account, tick, &mut replies),
            MSG_DB_DELETE_CHARACTER_OPCODE => self.handle_delete_char(pkt, id, user_account, tick, &mut replies),
            MSG_SAVING_QUIT_OPCODE | MSG_DB_SAVE_MOB_OPCODE => {
                self.handle_save_mob(pkt, op, id, tick, &mut replies);
            }
            MSG_ACCOUNT_SECURE_OPCODE => self.handle_account_secure(pkt, id, user_account, tick, &mut replies),
            MSG_REQ_TRANSPER_OPCODE => {
                let mut out = vec![0u8; MSG_REQ_TRANSPER_SIZE];
                let n = pkt.bytes.len().min(MSG_REQ_TRANSPER_SIZE);
                out[..n].copy_from_slice(&pkt.bytes[..n]);
                write_header(
                    &mut out,
                    MSG_REQ_TRANSPER_SIZE as u16,
                    MSG_REQ_TRANSPER_OPCODE,
                    id,
                    tick,
                );
                out[12..16].copy_from_slice(&4i32.to_le_bytes()); // Result = 4 (refused)
                replies.push(out);
            }
            MSG_DB_NO_NEED_SAVE_OPCODE => {
                if let Some(acc) = self.accounts.get_mut(user_account) {
                    acc.playing = false;
                }
            }
            _ => {}
        }

        replies
    }

    fn handle_account_login(&mut self, pkt: &Packet, id: i16, tick: u32, replies: &mut Vec<Vec<u8>>) {
        let pass = pkt.cstr_latin1(12, 12);
        let acc_name = pkt.cstr_latin1(28, 16);
        let mac = [
            pkt.rd_i32(104) as u32,
            pkt.rd_i32(108) as u32,
            pkt.rd_i32(112) as u32,
            pkt.rd_i32(116) as u32,
        ];
        let Some(acc) = self.accounts.get_mut(&acc_name) else {
            replies.push(encode_standard(MSG_DB_ACCOUNT_LOGIN_FAIL_ACCOUNT_OPCODE, id, tick));
            return;
        };
        if acc.pass != pass {
            replies.push(encode_standard(MSG_DB_ACCOUNT_LOGIN_FAIL_PASS_OPCODE, id, tick));
            return;
        }
        if acc.playing {
            replies.push(encode_standard(MSG_DB_ALREADY_PLAYING_OPCODE, id, tick));
            return;
        }
        acc.playing = true;
        acc.mac = mac;

        let mut cnf = vec![0u8; MSG_DB_CNF_ACCOUNT_LOGIN_SIZE];
        write_header(
            &mut cnf,
            MSG_DB_CNF_ACCOUNT_LOGIN_SIZE as u16,
            MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE,
            id,
            tick,
        );
        let sel = build_sel_char(acc);
        encode_sel_char(&sel, &mut cnf[32..872]);
        for (i, it) in acc.cargo.iter().enumerate() {
            encode_item(it, &mut cnf[872 + i * 8..872 + (i + 1) * 8]);
        }
        cnf[1896..1900].copy_from_slice(&acc.cargo_coin.to_le_bytes());
        write_cstr(&mut cnf[1900..1916], &acc_name);
        replies.push(cnf);

        let same_mac = self.accounts.values().filter(|o| o.playing && o.mac == mac).count();
        if same_mac <= 1 {
            let mut pa = vec![0u8; MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE];
            write_header(
                &mut pa,
                MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE as u16,
                MSG_DB_CHECK_PRIMARY_ACCOUNT_OPCODE,
                0,
                tick,
            );
            write_cstr(&mut pa[12..28], &acc_name);
            for (i, w) in mac.iter().enumerate() {
                pa[28 + i * 4..32 + i * 4].copy_from_slice(&w.to_le_bytes());
            }
            replies.push(pa);
        }
    }

    fn handle_char_login(&mut self, pkt: &Packet, id: i16, user_account: &str, tick: u32, replies: &mut Vec<Vec<u8>>) {
        let slot = pkt.rd_i32(12);
        let Some(acc) = self.accounts.get(user_account) else {
            replies.push(encode_standard(MSG_DB_CHARACTER_LOGIN_FAIL_OPCODE, id, tick));
            return;
        };
        if !(0..MOB_PER_ACCOUNT as i32).contains(&slot) || !acc.chars[slot as usize].used {
            replies.push(encode_standard(MSG_DB_CHARACTER_LOGIN_FAIL_OPCODE, id, tick));
            return;
        }
        let ch = &acc.chars[slot as usize];
        let mut cnf = vec![0u8; MSG_CNF_CHARACTER_LOGIN_SIZE];
        write_header(
            &mut cnf,
            MSG_CNF_CHARACTER_LOGIN_SIZE as u16,
            MSG_DB_CNF_CHARACTER_LOGIN_OPCODE,
            id,
            tick,
        );
        encode_mob(&ch.mob, &mut cnf[16..16 + MOB_SIZE]);
        cnf[1040..1042].copy_from_slice(&(slot as u16).to_le_bytes());
        cnf[1046..1062].copy_from_slice(&ch.short_skill);
        encode_affects_wire(&ch.affect, &mut cnf[1832..2088]);
        encode_mob_extra(&ch.extra, &mut cnf[2088..2088 + MOBEXTRA_SIZE]);
        replies.push(cnf);
    }

    fn handle_create_char(&mut self, pkt: &Packet, id: i16, user_account: &str, tick: u32, replies: &mut Vec<Vec<u8>>) {
        let slot = pkt.rd_i32(12);
        let name = pkt.cstr_latin1(16, NAME_LENGTH);
        let cls = pkt.rd_i32(32);
        let taken = self.accounts.values().any(|other| {
            other
                .chars
                .iter()
                .any(|c| c.used && latin1_cstr(&c.mob.mob_name).eq_ignore_ascii_case(&name))
        });
        let valid = self.accounts.get(user_account).is_some_and(|acc| {
            (0..MOB_PER_ACCOUNT as i32).contains(&slot)
                && !acc.chars[slot as usize].used
                && !taken
                && (0..4).contains(&cls)
        });
        if !valid {
            replies.push(encode_standard(MSG_DB_NEW_CHARACTER_FAIL_OPCODE, id, tick));
            return;
        }
        let new_ch = self.new_char(cls as usize, &name);
        let acc = self.accounts.get_mut(user_account).expect("checked");
        acc.chars[slot as usize] = new_ch;
        let sel = build_sel_char(acc);

        let mut cnf = vec![0u8; MSG_CNF_NEW_CHARACTER_SIZE];
        write_header(
            &mut cnf,
            MSG_CNF_NEW_CHARACTER_SIZE as u16,
            MSG_DB_CNF_NEW_CHARACTER_OPCODE,
            id,
            tick,
        );
        encode_sel_char(&sel, &mut cnf[16..856]);
        replies.push(cnf);
    }

    fn handle_delete_char(&mut self, pkt: &Packet, id: i16, user_account: &str, tick: u32, replies: &mut Vec<Vec<u8>>) {
        let slot = pkt.rd_i32(12);
        let name = pkt.cstr_latin1(16, NAME_LENGTH);
        let valid = self.accounts.get(user_account).is_some_and(|acc| {
            (0..MOB_PER_ACCOUNT as i32).contains(&slot)
                && acc.chars[slot as usize].used
                && latin1_cstr(&acc.chars[slot as usize].mob.mob_name) == name
        });
        if !valid {
            replies.push(encode_standard(MSG_DB_DELETE_CHARACTER_FAIL_OPCODE, id, tick));
            return;
        }
        let acc = self.accounts.get_mut(user_account).expect("checked");
        acc.chars[slot as usize] = StoredChar::default();
        let sel = build_sel_char(acc);

        let mut cnf = vec![0u8; MSG_CNF_DELETE_CHARACTER_SIZE];
        write_header(
            &mut cnf,
            MSG_CNF_DELETE_CHARACTER_SIZE as u16,
            MSG_DB_CNF_DELETE_CHARACTER_OPCODE,
            id,
            tick,
        );
        encode_sel_char(&sel, &mut cnf[16..856]);
        replies.push(cnf);
    }

    fn handle_save_mob(&mut self, pkt: &Packet, op: i16, id: i16, tick: u32, replies: &mut Vec<Vec<u8>>) {
        if pkt.len() < 2896 {
            return;
        }
        let slot = pkt.rd_i32(12);
        let acc_name = pkt.cstr_latin1(2084, 16);
        if let Some(acc) = self.accounts.get_mut(&acc_name) {
            if (0..MOB_PER_ACCOUNT as i32).contains(&slot) && acc.chars[slot as usize].used {
                let ch = &mut acc.chars[slot as usize];
                ch.mob = decode_mob(&pkt.bytes[16..16 + MOB_SIZE]);
                for (i, dst) in acc.cargo.iter_mut().enumerate() {
                    *dst = decode_item(&pkt.bytes[1040 + i * 8..1040 + (i + 1) * 8]);
                }
                acc.cargo_coin = pkt.rd_i32(2064);
                ch.short_skill.copy_from_slice(&pkt.bytes[2068..2084]);
                ch.extra = decode_mob_extra(&pkt.bytes[2104..2104 + MOBEXTRA_SIZE]);
                ch.affect = decode_affects_wire(&pkt.bytes[2640..2896]);
            }
            if op == MSG_SAVING_QUIT_OPCODE {
                acc.playing = false;
            }
        }
        if op == MSG_SAVING_QUIT_OPCODE {
            replies.push(encode_standard(MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE, id, tick));
        }
    }

    fn handle_account_secure(
        &mut self,
        pkt: &Packet,
        id: i16,
        user_account: &str,
        tick: u32,
        replies: &mut Vec<Vec<u8>>,
    ) {
        let token = pkt.cstr_latin1(12, 6);
        let change = pkt.rd_i32(28) != 0;
        let mut ok = false;
        if let Some(acc) = self.accounts.get_mut(user_account) {
            if acc.numeric.is_empty() && !change {
                acc.numeric = token;
                ok = true;
            } else if !change {
                ok = acc.numeric == token;
            } else if acc.numeric_ok {
                acc.numeric = token;
                ok = true;
            }
            acc.numeric_ok = ok;
        }
        let reply_op = if ok {
            MSG_ACCOUNT_SECURE_OPCODE
        } else {
            MSG_ACCOUNT_SECURE_FAIL_OPCODE
        };
        replies.push(encode_standard(reply_op, id, tick));
    }
}

fn build_sel_char(acc: &StoredAccount) -> SelChar {
    let mut sel = SelChar::default();
    for (i, ch) in acc.chars.iter().enumerate() {
        if !ch.used {
            continue;
        }
        sel.mob_name[i] = ch.mob.mob_name;
        sel.equip[i] = ch.mob.equip;
        sel.guild[i] = ch.mob.guild;
        sel.home_town_x[i] = ch.mob.home_town_x;
        sel.home_town_y[i] = ch.mob.home_town_y;
        sel.score[i] = ch.mob.current_score;
        sel.coin[i] = ch.mob.coin;
        sel.exp[i] = ch.mob.exp;
    }
    sel
}
