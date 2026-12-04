//! Player session lifecycle, server-side mutation helpers, and raw dispatch on [`ScenarioEnv`].

use std::net::Ipv4Addr;

use dbsrv_core::protocol::types::Item;
use tmsrv::world::actions::drain_actions;
use tmsrv::world::dispatch::dispatch_client_packet;
use tmsrv_core::dispatch::unicast::{send_client_lang, send_client_message};
use tmsrv_core::entities::progression::compute_mob_current_score;
use tmsrv_core::systems::item_spawn::{create_item, put_item};
use tmsrv_core::systems::session_lifecycle::do_teleport;
use tmsrv_core::tables::db_message_tables::USER_SELCHAR;
use tmsrv_core::tables::sec_timer_tables::USER_EMPTY;
use tmsrv_core::tables::world_tables::NEXT_LEVEL;
use tmsrv_core::tables::{MAX_CARRY, MAX_LEVEL, USER_PLAY};

use crate::harness::{CharSpec, PlayerInbox, PlayerRef, ScenarioEnv};
use crate::packet::{encode_account_login, encode_char_login, encode_standard};

impl ScenarioEnv {
    /// Allocates a unique synthetic account name (`CENARIO01`, ...).
    pub fn next_account(&mut self) -> String {
        self.account_serial += 1;
        format!("CENARIO{:02}", self.account_serial)
    }

    /// Registers an empty account in [`FakeDb`](crate::fake_db::FakeDb) and returns its name.
    pub fn new_account(&mut self) -> String {
        let name = self.next_account();
        self.db.accounts.entry(name.clone()).or_default();
        name
    }

    /// Accepts a simulated TCP connection without logging in yet.
    pub fn connect(&mut self, account: Option<&str>) -> Result<PlayerRef, String> {
        let acc = match account {
            Some(a) => a.to_owned(),
            None => self.next_account(),
        };
        self.next_ip = self.next_ip.wrapping_add(1);
        self.next_gen = self.next_gen.wrapping_add(1);
        let ip = Ipv4Addr::new(
            10,
            ((self.next_ip >> 16) & 0xFF) as u8,
            ((self.next_ip >> 8) & 0xFF) as u8,
            (self.next_ip & 0xFF) as u8,
        );
        let id = self
            .world
            .on_client_accept(&mut self.sink, ip, self.next_gen)
            .map_err(|e| format!("on_client_accept refused: {}", String::from_utf8_lossy(&e)))?;
        self.inboxes.insert(
            id,
            PlayerInbox {
                account: acc.clone(),
                packets: Vec::new(),
            },
        );
        Ok(PlayerRef { id, account: acc })
    }

    /// Sends `_MSG_AccountLogin` with deterministic per-account MAC hash.
    pub fn send_account_login(&mut self, p: &PlayerRef, pass: &str) {
        let mut h = 2_166_136_261u32;
        for &b in p.account.as_bytes() {
            h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
        }
        let pkt = encode_account_login(p.id as i16, self.sink.tick_ms(), &p.account, pass, h);
        self.send_raw(p.id, pkt);
    }

    /// Sends `_MSG_CharacterLogin` for `slot`.
    pub fn send_character_login(&mut self, p: &PlayerRef, slot: i32) {
        let pkt = encode_char_login(p.id as i16, self.sink.tick_ms(), slot);
        self.send_raw(p.id, pkt);
    }

    /// Creates a synthetic character in `FakeDb`, logs in account + character, and optionally teleports.
    pub fn login(&mut self, spec: CharSpec) -> Result<PlayerRef, String> {
        if spec.cls >= 4 {
            return Err(format!("invalid class {}", spec.cls));
        }
        let account = self.next_account();
        let char_name = if spec.name.is_empty() {
            format!("Cen{:02}", self.account_serial)
        } else {
            spec.name
        };
        let mut ch = self.db.new_char(spec.cls, &char_name);
        if spec.gm {
            ch.mob.base_score.level = 1000;
        } else {
            if spec.level < 1 || spec.level > MAX_LEVEL + 1 {
                return Err(format!("invalid level {}", spec.level));
            }
            ch.mob.base_score.level = (spec.level - 1) as i16;
            ch.mob.exp = NEXT_LEVEL[(spec.level - 1) as usize];
        }
        ch.mob.current_score.level = ch.mob.base_score.level;
        if spec.coin >= 0 {
            ch.mob.coin = spec.coin;
        }
        if spec.empty_carry {
            ch.mob.carry = [Item::empty(); MAX_CARRY];
        }
        for (slot, item) in spec.equip {
            ch.mob.equip[slot] = item;
        }
        for (slot, item) in spec.carry {
            ch.mob.carry[slot] = item;
        }
        if let Some(edit) = spec.edit {
            edit(&mut ch.mob, &mut ch.extra);
        }
        let pass = {
            let acc = self.db.accounts.entry(account.clone()).or_default();
            acc.chars[0] = ch;
            acc.pass.clone()
        };

        let p = self.connect(Some(&account))?;
        self.send_account_login(&p, &pass);
        if self.world.users[p.id].mode != USER_SELCHAR {
            return Err(format!(
                "{account}: account login did not reach USER_SELCHAR (mode={})",
                self.world.users[p.id].mode
            ));
        }
        self.send_character_login(&p, 0);
        if self.world.users[p.id].mode != USER_PLAY {
            return Err(format!(
                "{account}: character login did not reach USER_PLAY (mode={})",
                self.world.users[p.id].mode
            ));
        }
        if spec.x >= 0 && spec.y >= 0 {
            self.teleport(p.id, spec.x, spec.y)?;
        }
        Ok(p)
    }

    /// Cleanly disconnects `p` (`CloseUser` -> `_MSG_SavingQuit` -> `_MSG_DBCNFAccountLogOut`).
    pub fn logout(&mut self, p: &PlayerRef) -> Result<(), String> {
        if self.world.users[p.id].mode != USER_EMPTY || self.world.users[p.id].sock_active {
            self.world.on_client_disconnect(&mut self.sink, p.id);
        }
        self.pump();
        self.inboxes.remove(&p.id);
        if self.world.users[p.id].mode != USER_EMPTY {
            return Err(format!(
                "{}: logout did not return to USER_EMPTY (mode={})",
                p.account, self.world.users[p.id].mode
            ));
        }
        Ok(())
    }

    /// Logs out `p`, steps 1 second, reconnects to the same account, and re-enters slot `0`.
    pub fn relogin(&mut self, p: &PlayerRef) -> Result<PlayerRef, String> {
        let account = p.account.clone();
        self.logout(p)?;
        self.step(1_000);
        let pass = self
            .db
            .accounts
            .get(&account)
            .ok_or_else(|| format!("relogin: account {account} missing"))?
            .pass
            .clone();
        let q = self.connect(Some(&account))?;
        self.send_account_login(&q, &pass);
        if self.world.users[q.id].mode != USER_SELCHAR {
            return Err(format!(
                "{account}: relogin did not reach USER_SELCHAR (mode={})",
                self.world.users[q.id].mode
            ));
        }
        self.send_character_login(&q, 0);
        if self.world.users[q.id].mode != USER_PLAY {
            return Err(format!(
                "{account}: relogin did not reach USER_PLAY (mode={})",
                self.world.users[q.id].mode
            ));
        }
        Ok(q)
    }

    /// Sends a 12-byte signal packet (`MSG_STANDARD`).
    pub fn send_signal(&mut self, id: usize, opcode: i16) {
        let pkt = encode_standard(opcode, id as i16, self.sink.tick_ms());
        self.send_raw(id, pkt);
    }

    /// Direct server-side `CreateItem(x, y, item, rotate, create)` + pump.
    pub fn create_ground_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> bool {
        let sink = &mut self.sink;
        let ok = self
            .world
            .with_item_spawn_ctx(|ctx| create_item(ctx, sink, x, y, item, rotate, create));
        drain_actions(&mut self.world, &mut self.sink);
        self.pump();
        ok
    }

    /// Direct server-side `SendClientMessage(conn, msg)` (used by `sc_rejects` scope tests).
    pub fn send_client_message_direct(&mut self, conn: usize, msg: &[u8]) {
        let sink = &mut self.sink;
        self.world
            .with_world_ctx(|w| w.with_dispatch(|dw| send_client_message(dw, sink, conn, msg)));
        self.pump();
    }

    /// Direct server-side `SendClientMessage(conn, g_pMessageStringTable[id])` preserving exact ID.
    pub fn send_client_lang_direct(&mut self, conn: usize, id: i32) {
        let sink = &mut self.sink;
        self.world
            .with_world_ctx(|w| w.with_dispatch(|dw| send_client_lang(dw, sink, conn, id)));
        self.pump();
    }

    /// Direct server-side `DoTeleport(mob, x, y)` + pump.
    pub fn do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        let sink = &mut self.sink;
        self.world.with_session_ctx(|ctx| do_teleport(ctx, sink, mob, x, y));
        drain_actions(&mut self.world, &mut self.sink);
        self.world.sync_user_slot(mob);
        self.pump();
    }

    /// Direct server-side `PutItem(conn, item)` + pump.
    pub fn put_item(&mut self, conn: usize, item: &Item) -> bool {
        let sink = &mut self.sink;
        let res = self
            .world
            .with_item_spawn_ctx(|ctx| put_item(ctx, sink, conn, item, false));
        drain_actions(&mut self.world, &mut self.sink);
        self.pump();
        res
    }

    /// Recomputes `CurrentScore` for `conn` (`pMob[conn].GetCurrentScore(conn)`).
    pub fn refresh_score(&mut self, conn: usize) {
        let item_list = self.world.item_list.clone();
        compute_mob_current_score(
            &mut self.world.mobs[conn],
            conn,
            &mut self.world.users,
            &self.world.npc_gen_resists,
            &item_list,
            false,
        );
    }

    /// Dispatches a raw client packet from `conn` and pumps all replies.
    pub fn send_raw(&mut self, conn: usize, mut raw: Vec<u8>) {
        if raw.len() >= 12 {
            let sz = raw.len() as u16;
            raw[0..2].copy_from_slice(&sz.to_le_bytes());
            raw[6..8].copy_from_slice(&(conn as i16).to_le_bytes());
            raw[8..12].copy_from_slice(&self.sink.tick_ms().to_le_bytes());
        }
        dispatch_client_packet(&mut self.world, &mut self.sink, conn, &raw, false);
        self.pump();
    }
}
