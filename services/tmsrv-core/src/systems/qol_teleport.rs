//! QoL Hub teleportation router (`MSG_QolTeleport` / opcode `0x02F0`).
//!
//! Validates player state (alive, not trading/vending, outside active war/arena, out of
//! recent combat, cooldown, and Mortal minimum level) before issuing `on_do_teleport`.
//! Quest entries land in front of the original NPC so tickets and quest rules stay intact.

use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::unicast::send_client_message;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{WorldQuestContext, WorldQuestSink, emit_wq_log};
use crate::tables::db_message_tables::FLAG_CLIENT2GAME;
use crate::tables::{MAX_GUILDZONE, MAX_USER, MOB_EMPTY, USER_PLAY};
use crate::world::get_arena;

/// Client -> Game opcode for QoL Hub teleport requests (`shared/protocol/Opcodes.h`).
pub const MSG_QOL_TELEPORT_OPCODE: i16 = 240 | FLAG_CLIENT2GAME; // 0x02F0

/// Wire packet size in bytes (`MSG_STANDARD` 12 + `dest_id: u16` + `reserved: u16`).
pub const MSG_QOL_TELEPORT_SIZE: usize = 16;

/// Cooldown between QoL teleports in milliseconds.
pub const QOL_TELEPORT_COOLDOWN_MS: u32 = 5_000;

/// Minimum quiet window after attacking before using QoL teleport (ms).
pub const QOL_TELEPORT_COMBAT_LOCK_MS: u32 = 5_000;

/// Special destination ID resolved dynamically by player kingdom clan (Red/Blue/Neutral).
pub const DEST_ID_KINGDOM: u16 = 30;

/// Category grouping mirrored by the client QoL Hub UI tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QolCategory {
    City,
    Quest,
    Farm,
    BossEvent,
}

/// Authoritative server-side destination definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QolDestination {
    pub id: u16,
    pub category: QolCategory,
    pub name: &'static str,
    pub x: i32,
    pub y: i32,
    /// Minimum display level (`1..=400`) required for Mortal characters (`Arch`/`Celestial` bypass).
    pub min_level: i16,
}

/// Curated destinations verified against `AttributeMap.dat` (all walkable, non-wall tiles).
pub const QOL_DESTINATIONS: &[QolDestination] = &[
    // --- Cidades (1..=6) ---
    QolDestination {
        id: 1,
        category: QolCategory::City,
        name: "Armia",
        x: 2100,
        y: 2100,
        min_level: 1,
    },
    QolDestination {
        id: 2,
        category: QolCategory::City,
        name: "Azran",
        x: 2480,
        y: 1716,
        min_level: 1,
    },
    QolDestination {
        id: 3,
        category: QolCategory::City,
        name: "Erion",
        x: 2456,
        y: 2016,
        min_level: 1,
    },
    QolDestination {
        id: 4,
        category: QolCategory::City,
        name: "Noatun",
        x: 1052,
        y: 1726,
        min_level: 1,
    },
    QolDestination {
        id: 5,
        category: QolCategory::City,
        name: "Nippleheim (Gelo)",
        x: 3650,
        y: 3110,
        min_level: 1,
    },
    QolDestination {
        id: 6,
        category: QolCategory::City,
        name: "Vila Kefra (Odin)",
        x: 3258,
        y: 1700,
        min_level: 1,
    },
    // --- Quests: Entrada / NPC (10..=16) ---
    QolDestination {
        id: 10,
        category: QolCategory::Quest,
        name: "Quest Coveiro (NPC)",
        x: 2371,
        y: 2099,
        min_level: 1,
    },
    QolDestination {
        id: 11,
        category: QolCategory::Quest,
        name: "Quest Jardim (NPC)",
        x: 2221,
        y: 1714,
        min_level: 1,
    },
    QolDestination {
        id: 12,
        category: QolCategory::Quest,
        name: "Quest Kaizen (NPC)",
        x: 454,
        y: 3908,
        min_level: 1,
    },
    QolDestination {
        id: 13,
        category: QolCategory::Quest,
        name: "Quest Hidra (NPC)",
        x: 668,
        y: 3766,
        min_level: 1,
    },
    QolDestination {
        id: 14,
        category: QolCategory::Quest,
        name: "Quest Elfos (NPC)",
        x: 1305,
        y: 4036,
        min_level: 1,
    },
    QolDestination {
        id: 15,
        category: QolCategory::Quest,
        name: "Lider Aprendiz",
        x: 1705,
        y: 1726,
        min_level: 1,
    },
    QolDestination {
        id: 16,
        category: QolCategory::Quest,
        name: "Mestre Haby (Armia)",
        x: 2148,
        y: 2070,
        min_level: 1,
    },
    // --- Farm (20..=29) ---
    QolDestination {
        id: 20,
        category: QolCategory::Farm,
        name: "Cemiterio de Armia",
        x: 2370,
        y: 2106,
        min_level: 1,
    },
    QolDestination {
        id: 21,
        category: QolCategory::Farm,
        name: "Meio-Orc (Armia)",
        x: 2508,
        y: 2101,
        min_level: 30,
    },
    QolDestination {
        id: 22,
        category: QolCategory::Farm,
        name: "Ciclopes (Azran)",
        x: 2241,
        y: 1474,
        min_level: 60,
    },
    QolDestination {
        id: 23,
        category: QolCategory::Farm,
        name: "Dungeon 1 (Caveiras)",
        x: 724,
        y: 3781,
        min_level: 100,
    },
    QolDestination {
        id: 24,
        category: QolCategory::Farm,
        name: "Dungeon 2 (Golem Fogo)",
        x: 959,
        y: 3813,
        min_level: 150,
    },
    QolDestination {
        id: 25,
        category: QolCategory::Farm,
        name: "Submundo 1 (Aquagolem)",
        x: 1333,
        y: 3994,
        min_level: 200,
    },
    QolDestination {
        id: 26,
        category: QolCategory::Farm,
        name: "Submundo 2 (Morlock)",
        x: 1437,
        y: 3741,
        min_level: 250,
    },
    QolDestination {
        id: 27,
        category: QolCategory::Farm,
        name: "Deserto Kult (Tauron)",
        x: 1543,
        y: 1726,
        min_level: 280,
    },
    QolDestination {
        id: 28,
        category: QolCategory::Farm,
        name: "Kefra (Cropper/Lich)",
        x: 2367,
        y: 4024,
        min_level: 320,
    },
    QolDestination {
        id: 29,
        category: QolCategory::Farm,
        name: "Gelo (Kalintz/Valq.)",
        x: 3639,
        y: 2877,
        min_level: 350,
    },
    // --- Bosses & Eventos (30..=34) ---
    QolDestination {
        id: DEST_ID_KINGDOM,
        category: QolCategory::BossEvent,
        name: "Reino (Cla)",
        x: 1702,
        y: 1726,
        min_level: 1,
    },
    QolDestination {
        id: 31,
        category: QolCategory::BossEvent,
        name: "Hall do Kefra (NPC)",
        x: 2370,
        y: 3890,
        min_level: 300,
    },
    QolDestination {
        id: 32,
        category: QolCategory::BossEvent,
        name: "Pista de Runas (Uxmal)",
        x: 3293,
        y: 1695,
        min_level: 200,
    },
    QolDestination {
        id: 33,
        category: QolCategory::BossEvent,
        name: "Altar de Odin",
        x: 3237,
        y: 1693,
        min_level: 200,
    },
    QolDestination {
        id: 34,
        category: QolCategory::BossEvent,
        name: "Castelo Zakum (Entrada)",
        x: 2244,
        y: 1276,
        min_level: 100,
    },
];

/// Decoded `MSG_QolTeleport` wire payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgQolTeleportWire {
    pub dest_id: u16,
}

impl MsgQolTeleportWire {
    /// Decodes a 16-byte `MSG_QolTeleport` packet.
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_QOL_TELEPORT_SIZE {
            return None;
        }
        let dest_id = u16::from_le_bytes([raw[12], raw[13]]);
        Some(Self { dest_id })
    }
}

/// Looks up a curated QoL destination by ID.
#[must_use]
#[inline]
pub fn find_qol_destination(dest_id: u16) -> Option<&'static QolDestination> {
    QOL_DESTINATIONS.iter().find(|d| d.id == dest_id)
}

#[inline]
fn is_in_restricted_war_or_arena(tx: i32, ty: i32, castle_state: i32, rvr_state: i32, g_torre_state: i32) -> bool {
    let in_castle = castle_state != 0 && (1024..=1153).contains(&tx) && (1664..=1793).contains(&ty);
    let in_rvr = rvr_state != 0 && (1023..=1280).contains(&tx) && (1919..=2179).contains(&ty);
    let in_torre = g_torre_state != 0 && (2430..=2560).contains(&tx) && (1825..=1925).contains(&ty);
    let in_arena = (get_arena(tx, ty) as usize) < MAX_GUILDZONE;
    in_castle || in_rvr || in_torre || in_arena
}

#[inline]
fn send_notice(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize, msg: &[u8]) {
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, msg));
}

/// Executes a validated `MSG_QolTeleport` (`0x02F0`) request from `conn`.
pub fn exec_msg_qol_teleport(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    raw: &[u8],
    g_torre_state: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_PLAY || ctx.sess.world.mobs[conn].mode == MOB_EMPTY {
        return;
    }
    let Some(pkt) = MsgQolTeleportWire::decode(raw) else {
        return;
    };
    let Some(dest) = find_qol_destination(pkt.dest_id) else {
        send_notice(ctx, sink, conn, b"Destino de teleporte invalido.");
        return;
    };

    let raw_level = ctx.sess.world.mobs[conn].mob.current_score.level;
    let is_gm = raw_level >= 1000;

    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 {
        send_notice(ctx, sink, conn, b"Voce precisa estar vivo para teleportar.");
        return;
    }

    if ctx.sess.world.users[conn].trade_mode != 0 || ctx.sess.session.ext[conn].trade_opponent_id != 0 {
        send_notice(ctx, sink, conn, b"Feche a troca ou loja antes de teleportar.");
        return;
    }

    let (cur_x, cur_y) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let castle_state = ctx.sess.world.state.castle_state;
    let rvr_state = ctx.sess.world.state.rvr_state;
    if !is_gm && is_in_restricted_war_or_arena(cur_x, cur_y, castle_state, rvr_state, g_torre_state) {
        send_notice(ctx, sink, conn, b"Teleporte bloqueado em area de guerra ou arena.");
        return;
    }

    let now = ctx.sess.world.state.current_time;
    if !is_gm {
        if let Some(last_combat) = ctx.sess.session.ext[conn].last_combat_time {
            let elapsed = now.wrapping_sub(last_combat);
            if elapsed < QOL_TELEPORT_COMBAT_LOCK_MS {
                send_notice(ctx, sink, conn, b"Aguarde sair de combate para teleportar.");
                return;
            }
        }
        if let Some(last_tp) = ctx.sess.session.ext[conn].last_qol_tp_tick {
            let elapsed = now.wrapping_sub(last_tp);
            if elapsed < QOL_TELEPORT_COOLDOWN_MS {
                let rem_secs = (QOL_TELEPORT_COOLDOWN_MS - elapsed).div_ceil(1000) as i32;
                let mut msg = [0u8; 96];
                let mut mp = 0usize;
                push_b(&mut msg, &mut mp, b"Aguarde ");
                push_i(&mut msg, &mut mp, rem_secs);
                push_b(&mut msg, &mut mp, b"s para teleportar novamente.");
                send_notice(ctx, sink, conn, &msg[..mp]);
                return;
            }
        }

        let class_master = ctx.sess.world.mobs[conn].extra.class_master;
        let display_level = i32::from(raw_level) + 1;
        if class_master == CLASS_MASTER_MORTAL && display_level < i32::from(dest.min_level) {
            let mut msg = [0u8; 96];
            let mut mp = 0usize;
            push_b(&mut msg, &mut mp, b"Nivel minimo necessario: ");
            push_i(&mut msg, &mut mp, i32::from(dest.min_level));
            push_b(&mut msg, &mut mp, b".");
            send_notice(ctx, sink, conn, &msg[..mp]);
            return;
        }
    }

    let (base_x, base_y) = if dest.id == DEST_ID_KINGDOM {
        match ctx.sess.world.mobs[conn].mob.clan {
            7 => (1690, 1618),
            8 => (1690, 1842),
            _ => (1702, 1726),
        }
    } else {
        (dest.x, dest.y)
    };

    let jitter_x = i32::from(ctx.sess.world.rng.next_u16() % 3) - 1;
    let jitter_y = i32::from(ctx.sess.world.rng.next_u16() % 3) - 1;
    let target_x = (base_x + jitter_x).clamp(1, 4094);
    let target_y = (base_y + jitter_y).clamp(1, 4094);

    ctx.sess.session.ext[conn].last_qol_tp_tick = Some(now);
    ctx.sess.world.mobs[conn].quest_flag = 0;
    sink.on_do_teleport(conn, target_x, target_y);

    let mut msg = [0u8; 128];
    let mut mp = 0usize;
    push_b(&mut msg, &mut mp, b"Teleportado para ");
    push_b(&mut msg, &mut mp, dest.name.as_bytes());
    push_b(&mut msg, &mut mp, b".");
    send_notice(ctx, sink, conn, &msg[..mp]);

    let cname = ctx.sess.world.mobs[conn].mob.mob_name;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,qolteleport char:");
    push_b(lbuf, &mut lp, cstr_bytes(&cname));
    push_b(lbuf, &mut lp, b" dest:");
    push_i(lbuf, &mut lp, i32::from(dest.id));
    push_b(lbuf, &mut lp, b" X:");
    push_i(lbuf, &mut lp, target_x);
    push_b(lbuf, &mut lp, b" Y:");
    push_i(lbuf, &mut lp, target_y);
    emit_wq_log(lbuf, lp, &acc, ip, sink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::DispatchSink;
    use crate::entities::{GroundItem, ServerMob, UserSessionView};
    use crate::loaders::guild_names::GuildNameTable;
    use crate::loaders::language::LanguageTable;
    use crate::metrics::rejects::TmRejects;
    use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
    use crate::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
    use crate::systems::world_quest_state::WorldQuestRuntimeState;
    use crate::tables::item_list::ItemList;
    use crate::tables::mob_killed_tables::PistaRoom;
    use crate::tables::spell::SpellTable;
    use crate::tables::{MAX_SERVER, MOB_USER};
    use crate::world::grid::MobGrid;
    use crate::world::item_grid::ItemGrid;
    use crate::world::terrain::{AttributeMap, HeightMap};
    use dbsrv_core::guild::GuildInfo;
    use dbsrv_core::prng::W2Rng;
    use dbsrv_core::protocol::CLASS_MASTER_ARCH;
    use dbsrv_core::protocol::types::Item;
    use std::collections::HashSet;

    #[derive(Default)]
    struct TestSink {
        teleports: Vec<(usize, i32, i32)>,
        messages: Vec<String>,
        logs: Vec<String>,
    }

    impl DispatchSink for TestSink {
        fn send_message(&mut self, _conn: usize, msg: &[u8], _flush: bool) -> bool {
            if msg.len() > 12 {
                let end = msg[12..].iter().position(|&b| b == 0).unwrap_or(msg.len() - 12);
                self.messages
                    .push(String::from_utf8_lossy(&msg[12..12 + end]).into_owned());
            }
            true
        }
        fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
            self.send_message(conn, msg, false)
        }
        fn on_close_user(&mut self, _: usize) {}
        fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
            self.teleports.push((mob, x, y));
        }
        fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
        fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
        fn on_set_circlet_sub_god(&mut self, _: usize) {}
        fn on_do_item_level(&mut self, _: usize) {}
        fn on_delete_mob(&mut self, _: usize, _: i32) {}
        fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
    }

    impl WorldEventSink for TestSink {
        fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
        fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
        fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
        fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
            0
        }
        fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
            1
        }
        fn on_db_send_packet(&mut self, _: &[u8]) {}
        fn on_user_log(&mut self, msg: &str, _tag: &str, _ip: u32) {
            self.logs.push(msg.to_string());
        }
        fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
        fn on_write_challanger(&mut self) {}
        fn on_write_guild(&mut self) {}
        fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
        fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
    }

    impl SessionSink for TestSink {
        fn on_crack_log(&mut self, _: usize, _: &str) {}
        fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
            1
        }
        fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
            true
        }
        fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
        fn on_close_socket(&mut self, _: usize) {}
        fn on_flush_socket(&mut self, _: usize) {}
    }

    impl WorldQuestSink for TestSink {
        fn on_remove_trade(&mut self, _: usize) {}
        fn on_quest_kingdom(&mut self, _: usize, _: usize, _: i32, _: i32, _: i32, _: i32) -> bool {
            false
        }
        fn on_quest_special(&mut self, _: usize, _: usize, _: i32, _: i32, _: i32, _: i32) -> bool {
            false
        }
    }

    fn encode_pkt(conn: u16, dest_id: u16) -> [u8; 16] {
        let mut buf = [0u8; 16];
        buf[0..2].copy_from_slice(&16u16.to_le_bytes());
        buf[4..6].copy_from_slice(&(MSG_QOL_TELEPORT_OPCODE as u16).to_le_bytes());
        buf[6..8].copy_from_slice(&conn.to_le_bytes());
        buf[12..14].copy_from_slice(&dest_id.to_le_bytes());
        buf
    }

    fn run_tp<F>(setup: F, dest_id: u16, g_torre_state: i32) -> (TestSink, Option<u32>, i32)
    where
        F: FnOnce(&mut [ServerMob], &mut [UserSessionView], &mut WorldEventState, &mut SessionRuntimeState),
    {
        let mut mobs = vec![ServerMob::default(); 4];
        let mut users = vec![UserSessionView::default(); 4];
        let mut ground_items = vec![];
        let mut mob_grid = MobGrid::new(0, 0, 16, 16);
        let mut item_grid = ItemGrid::new(0, 0, 16, 16);
        let heights = HeightMap::new(0, 0, 16, 16);
        let attr = AttributeMap::new();
        let item_list = ItemList::new();
        let lang = LanguageTable::default();
        let spells = SpellTable::default();
        let mut guild_names = GuildNameTable::new();
        let mut rejects = TmRejects::default();
        let mut guild_info: Vec<GuildInfo> = vec![];
        let mut guild_war: Vec<u16> = vec![];
        let mut guild_ally: Vec<u16> = vec![];
        let mut pista = [PistaRoom::default(); 7];
        let charged_guild_list = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        let mut world_state = WorldEventState {
            current_time: 20_000,
            ..Default::default()
        };
        let mut sess_state = SessionRuntimeState::default();
        let mut wq_state = WorldQuestRuntimeState::default();
        let mut rng = W2Rng::new(42);

        users[1].mode = USER_PLAY;
        mobs[1].mode = MOB_USER;
        mobs[1].mob.current_score.hp = 500;
        mobs[1].mob.current_score.level = 199; // display Lv 200
        mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        mobs[1].target_x = 2100;
        mobs[1].target_y = 2100;
        mobs[1].mob.mob_name[..4].copy_from_slice(b"Hero");
        setup(&mut mobs, &mut users, &mut world_state, &mut sess_state);

        let mut world_ctx = WorldEventContext {
            mobs: &mut mobs,
            users: &mut users,
            ground_items: &mut ground_items,
            mob_grid: &mut mob_grid,
            item_grid: &mut item_grid,
            heights: &heights,
            item_list: &item_list,
            lang: &lang,
            guild_names: &mut guild_names,
            rejects: &mut rejects,
            guild_info: &mut guild_info,
            guild_war: &mut guild_war,
            guild_ally: &mut guild_ally,
            pista: &mut pista,
            charged_guild_list: &charged_guild_list,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut world_state,
            broadcast_soa: None,
            event_soa: None,
            rng: &mut rng,
            use_soa: false,
        };
        let mut sess_ctx = SessionContext {
            world: &mut world_ctx,
            attr: &attr,
            spells: &spells,
            session: &mut sess_state,
            soa: None,
        };
        let mut wq_ctx = WorldQuestContext {
            sess: &mut sess_ctx,
            state: &mut wq_state,
            wq_soa: None,
        };
        let mut sink = TestSink::default();
        let raw = encode_pkt(1, dest_id);
        exec_msg_qol_teleport(&mut wq_ctx, &mut sink, 1, &raw, g_torre_state);
        let last_tp = wq_ctx.sess.session.ext[1].last_qol_tp_tick;
        let qflag = wq_ctx.sess.world.mobs[1].quest_flag;
        (sink, last_tp, qflag)
    }

    #[test]
    fn destinations_have_unique_ids_and_valid_bounds() {
        let mut seen = HashSet::new();
        for d in QOL_DESTINATIONS {
            assert!(seen.insert(d.id), "duplicate destination id {}", d.id);
            assert!((1..=4094).contains(&d.x), "x out of bounds for {}", d.name);
            assert!((1..=4094).contains(&d.y), "y out of bounds for {}", d.name);
            assert!((1..=400).contains(&d.min_level), "min_level invalid for {}", d.name);
        }
    }

    #[test]
    fn valid_city_teleport_succeeds_and_clears_quest_flag() {
        let (sink, last_tp, qflag) = run_tp(
            |mobs, _, _, _| {
                mobs[1].quest_flag = 3;
            },
            2, // Azran (2480, 1716)
            0,
        );
        assert_eq!(sink.teleports.len(), 1);
        let (conn, tx, ty) = sink.teleports[0];
        assert_eq!(conn, 1);
        assert!((2479..=2481).contains(&tx));
        assert!((1715..=1717).contains(&ty));
        assert_eq!(last_tp, Some(20_000));
        assert_eq!(qflag, 0);
        assert_eq!(sink.logs.len(), 1);
    }

    #[test]
    fn blocks_dead_trading_war_combat_cooldown_and_low_level() {
        // Dead
        let (sink, _, _) = run_tp(|mobs, _, _, _| mobs[1].mob.current_score.hp = 0, 1, 0);
        assert!(sink.teleports.is_empty());

        // Trading
        let (sink, _, _) = run_tp(|_, _, _, sess| sess.ext[1].trade_opponent_id = 2, 1, 0);
        assert!(sink.teleports.is_empty());

        // Auto-trade shop
        let (sink, _, _) = run_tp(|_, users, _, _| users[1].trade_mode = 1, 1, 0);
        assert!(sink.teleports.is_empty());

        // Active Castle war
        let (sink, _, _) = run_tp(
            |mobs, _, ws, _| {
                ws.castle_state = 1;
                mobs[1].target_x = 1100;
                mobs[1].target_y = 1720;
            },
            1,
            0,
        );
        assert!(sink.teleports.is_empty());

        // Active Tower war
        let (sink, _, _) = run_tp(
            |mobs, _, _, _| {
                mobs[1].target_x = 2500;
                mobs[1].target_y = 1870;
            },
            1,
            1,
        );
        assert!(sink.teleports.is_empty());

        // Combat lock (< 5s)
        let (sink, _, _) = run_tp(|_, _, _, sess| sess.ext[1].last_combat_time = Some(17_500), 1, 0);
        assert!(sink.teleports.is_empty());

        // Cooldown (< 5s)
        let (sink, _, _) = run_tp(|_, _, _, sess| sess.ext[1].last_qol_tp_tick = Some(18_000), 1, 0);
        assert!(sink.teleports.is_empty());

        // Mortal level too low for Kefra Farm (min_level 320, player Lv 200)
        let (sink, _, _) = run_tp(|_, _, _, _| {}, 28, 0);
        assert!(sink.teleports.is_empty());
    }

    #[test]
    fn arch_bypasses_mortal_min_level_and_kingdom_resolves_by_clan() {
        // Arch Lv 1 can enter Kefra Farm (min_level 320 for Mortals)
        let (sink, _, _) = run_tp(
            |mobs, _, _, _| {
                mobs[1].mob.current_score.level = 0; // display Lv 1
                mobs[1].extra.class_master = CLASS_MASTER_ARCH;
            },
            28,
            0,
        );
        assert_eq!(sink.teleports.len(), 1);

        // Kingdom dynamic clan 7 (Red) -> (1690, 1618)
        let (sink, _, _) = run_tp(|mobs, _, _, _| mobs[1].mob.clan = 7, DEST_ID_KINGDOM, 0);
        assert_eq!(sink.teleports.len(), 1);
        assert!((1689..=1691).contains(&sink.teleports[0].1));
        assert!((1617..=1619).contains(&sink.teleports[0].2));

        // Kingdom dynamic clan 8 (Blue) -> (1690, 1842)
        let (sink, _, _) = run_tp(|mobs, _, _, _| mobs[1].mob.clan = 8, DEST_ID_KINGDOM, 0);
        assert_eq!(sink.teleports.len(), 1);
        assert!((1689..=1691).contains(&sink.teleports[0].1));
        assert!((1841..=1843).contains(&sink.teleports[0].2));
    }
}
