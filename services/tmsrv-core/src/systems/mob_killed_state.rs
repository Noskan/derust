//! Mutable world state, sink trait, and shared helpers for `MobKilled*` (`MobKilledInternal.h`).

use dbsrv_core::protocol::types::Item;

use crate::entities::ServerMob;
use crate::items::clear_item;
use crate::items::sanc::get_item_sanc;
use crate::systems::spawn_soa::{SpawnContext, SpawnSink};
use crate::tables::effects::EF_SANC;
use crate::tables::mob_killed_tables::{DEFAULT_DROP_BONUS, DEFAULT_DROP_RATE, PistaRoom};
use crate::tables::{MAX_USER, USER_PLAY};

/// Simulation boundary sink extending [`SpawnSink`] for Slice 8 `MobKilled*` side effects.
pub trait MobKilledSink: SpawnSink {
    fn on_set_item_bonus(&mut self, item: &mut Item, level: i32, a3: i32, drop_bonus: i32);
    fn on_create_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32;
    fn on_do_recall(&mut self, conn: usize);
    fn on_clear_area_teleport(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, tx: i32, ty: i32);
    fn on_write_game_config(&mut self);
    fn on_db_send_packet(&mut self, pkt: &[u8]);
    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32);
}

/// Global event-drop configuration (`Server.cpp::ev*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventDropConfig {
    pub notice: i32,
    pub start_index: i32,
    pub end_index: i32,
    pub current_index: i32,
    pub rate: i32,
    pub item: i32,
    pub indexed: i32,
    pub enabled: i32,
}

/// World-level mutable event/quest counters mutated by `MobKilled*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobKilledWorldState {
    pub kefra_live: i32,
    pub rvr_bonus: i32,
    pub rvr_blue_point: i32,
    pub rvr_red_point: i32,
    pub live_tower: [i32; 3],
    pub kingdom1_clear: i32,
    pub kingdom2_clear: i32,
    pub water_clear1: [[i32; 10]; 3],
    pub carta_time: i32,
    pub carta_sala: i32,
    pub pista: [PistaRoom; 7],
    pub ev: EventDropConfig,
    pub empty_mob: i32,
    pub current_yday: i32,
    pub dead_point: i32,
    pub double_mode: i32,
    pub free_exp: i32,
    pub test_server: i32,
    pub local_server: i32,
    pub d_level: i32,
    pub d_level1: i32,
    pub d_level2: i32,
    pub drop_rate: [i32; 64],
    pub drop_bonus: [i32; 64],
}

impl Default for MobKilledWorldState {
    fn default() -> Self {
        Self {
            kefra_live: 1,
            rvr_bonus: 0,
            rvr_blue_point: 0,
            rvr_red_point: 0,
            live_tower: [1; 3],
            kingdom1_clear: 0,
            kingdom2_clear: 0,
            water_clear1: [[0; 10]; 3],
            carta_time: 0,
            carta_sala: 0,
            pista: [PistaRoom::default(); 7],
            ev: EventDropConfig::default(),
            empty_mob: MAX_USER as i32,
            current_yday: 0,
            dead_point: 1,
            double_mode: 0,
            free_exp: 35,
            test_server: 0,
            local_server: 0,
            d_level: 0,
            d_level1: 0,
            d_level2: 0,
            drop_rate: DEFAULT_DROP_RATE,
            drop_bonus: DEFAULT_DROP_BONUS,
        }
    }
}

/// Combined mutable world context for [`super::mob_killed::mob_killed`].
pub struct MobKilledContext<'a, 's, 'w> {
    pub spawn: &'a mut SpawnContext<'s, 'w>,
    pub state: &'a mut MobKilledWorldState,
}

#[inline]
pub(crate) fn cstr_slice(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

#[inline]
pub(crate) fn cstr_string(bytes: &[u8]) -> String {
    String::from_utf8_lossy(cstr_slice(bytes)).into_owned()
}

/// Decrements fairy `EF_SANC` (43) or clears the item when `sanc == 0`.
pub fn decrement_fairy_sanc(item: &mut Item) {
    let sanc = get_item_sanc(item);
    if sanc > 0 {
        let next = (sanc - 1) as u8;
        for ef in &mut item.effects {
            if ef.effect == EF_SANC {
                ef.value = next;
                break;
            }
        }
    } else {
        clear_item(item);
    }
}

#[inline]
pub(crate) fn party_leader_or_self(mobs: &[ServerMob], conn: usize) -> usize {
    let leader = mobs.get(conn).map_or(0, |m| m.leader);
    if leader <= 0 { conn } else { leader as usize }
}

#[inline]
pub(crate) fn user_in_play(ctx: &MobKilledContext<'_, '_, '_>, id: i32) -> bool {
    id > 0
        && (id as usize) < MAX_USER
        && ctx
            .spawn
            .world
            .users
            .get(id as usize)
            .is_some_and(|u| u.mode == USER_PLAY)
}
