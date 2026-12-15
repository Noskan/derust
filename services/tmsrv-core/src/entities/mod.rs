//! TMSrv live runtime entities (`CItem`, `CMob`, `CUser` view) and SoA position/status table.

pub mod ai;
pub mod movement;
pub mod processors;
pub mod progression;
pub mod soa;

pub use soa::{
    MobPosSoA, add_enemy_list, get_cur_kill, get_empty_affect, get_guilty, get_hide, get_pk_point, get_tot_kill,
    remove_enemy_list, set_cur_kill, set_guilty, set_pk_point, set_tot_kill,
};

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::{Affect, Item};

use crate::systems::qol_loot_filter::QolLootFilterState;
use crate::tables::{
    ACCOUNTNAME_LENGTH, MAX_AFFECT, MAX_AUTOTRADE, MAX_AUTOTRADETITLE, MAX_CARGO, MAX_ENEMY, MAX_MOB, MAX_PARTY,
    MAX_ROUTE, MAX_SEGMENT, MOB_EMPTY,
};

/// Active world ground item (`server/tmsrv/entities/CItem.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroundItem {
    pub item: Item,
    pub mode: i32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub grid_charge: i32,
    pub state: i32,
    pub rotate: i32,
    pub delay: i32,
    pub decay: i32,
    pub height: i32,
    pub money: i32,
    pub open: i32,
    pub item_quest: i32,
}

/// Minimal session view corresponding to `CUser` fields read/written by `CMob`, `GetFunc`, and `SendFunc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSessionView {
    pub mode: i32,
    pub range: i32,
    pub sock_active: bool,
    pub coin: i32,
    pub king_chat: i32,
    pub party_chat: i32,
    pub trade_mode: i32,
    pub pk_mode: i32,
    pub req_hp: i32,
    pub req_mp: i32,
    pub unk_2736: i32,
    pub castle_status: i32,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub ip: u32,
    pub auto_trade_title: [u8; MAX_AUTOTRADETITLE],
    pub auto_trade_items: [Item; MAX_AUTOTRADE],
    pub auto_trade_carry_pos: [i8; MAX_AUTOTRADE],
    pub auto_trade_coin: [i32; MAX_AUTOTRADE],
    pub auto_trade_tax: i16,
    pub auto_trade_index: i16,
    pub cargo: [Item; MAX_CARGO],
    pub only_trade: i32,
    pub num_error: i32,
    pub last_receive_time: i32,
    pub accept_sec: u32,
    pub unk_2688: i32,
    pub unk_2728: i32,
    pub pending_send: bool,
    pub sock_fd: i32,
    pub send_pos: i32,
    pub sent_pos: i32,
    pub loot_filter: QolLootFilterState,
    pub market_op_inflight: bool,
    pub market_op_since_sec: u32,
}

impl Default for UserSessionView {
    fn default() -> Self {
        Self {
            mode: 0,
            range: 0,
            sock_active: false,
            coin: 0,
            king_chat: 0,
            party_chat: 0,
            trade_mode: 0,
            pk_mode: 0,
            req_hp: 0,
            req_mp: 0,
            unk_2736: 0,
            castle_status: 0,
            account_name: [0; ACCOUNTNAME_LENGTH],
            ip: 0,
            auto_trade_title: [0; MAX_AUTOTRADETITLE],
            auto_trade_items: [Item::empty(); MAX_AUTOTRADE],
            auto_trade_carry_pos: [0; MAX_AUTOTRADE],
            auto_trade_coin: [0; MAX_AUTOTRADE],
            auto_trade_tax: 0,
            auto_trade_index: 0,
            cargo: [Item::empty(); MAX_CARGO],
            only_trade: 0,
            num_error: 0,
            last_receive_time: 0,
            accept_sec: 0,
            unk_2688: 0,
            unk_2728: 0,
            pending_send: false,
            sock_fd: 0,
            send_pos: 0,
            sent_pos: 0,
            loot_filter: QolLootFilterState::default(),
            market_op_inflight: false,
            market_op_since_sec: 0,
        }
    }
}

/// Full runtime entity state corresponding to `CMob` (`server/tmsrv/entities/CMob.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerMob {
    pub mob: Mob,
    pub affect: [Affect; MAX_AFFECT],
    pub extra: MobExtra,
    pub mode: i32,
    pub leader: i32,
    pub formation: i32,
    pub route_type: i32,
    pub last_x: i32,
    pub last_y: i32,
    pub last_time: i32,
    pub last_speed: i32,
    pub target_x: i32,
    pub target_y: i32,
    pub next_x: i32,
    pub next_y: i32,
    pub next_action: i32,
    pub route: [u8; MAX_ROUTE],
    pub wait_sec: i32,
    pub segment: i32,
    pub segment_x: i32,
    pub segment_y: i32,
    pub segment_list_x: [i32; MAX_SEGMENT],
    pub segment_list_y: [i32; MAX_SEGMENT],
    pub segment_wait: [i32; MAX_SEGMENT],
    pub segment_range: [i32; MAX_SEGMENT],
    pub segment_direction: i32,
    pub segment_progress: i32,
    pub generate_index: i32,
    pub current_target: i16,
    pub enemy_list: [i16; MAX_ENEMY],
    pub party_list: [i16; MAX_PARTY],
    pub weapon_damage: i32,
    pub summoner: i32,
    pub potion_count: i32,
    pub parry: i32,
    pub guild_disable: i32,
    pub drop_bonus: i32,
    pub exp_bonus: i32,
    pub force_damage: i32,
    pub reflect_damage: i32,
    pub tab: [u8; 36],
    pub snd: [u8; 96],
    pub force_mob_damage: i32,
    pub accuracy: i32,
    pub hp_abs: i32,
    pub pvp_damage: i32,
    pub reflect_pvp: i32,
    pub quest_flag: i32,
    pub last_req_party: i32,
    pub processor_counter: u32,
}

impl Default for ServerMob {
    fn default() -> Self {
        Self {
            mob: Mob::default(),
            affect: [Affect::default(); MAX_AFFECT],
            extra: MobExtra::default(),
            mode: MOB_EMPTY,
            leader: 0,
            formation: 0,
            route_type: 0,
            last_x: -1,
            last_y: -1,
            last_time: 0,
            last_speed: 0,
            target_x: 0,
            target_y: 0,
            next_x: 0,
            next_y: 0,
            next_action: 0,
            route: [0; MAX_ROUTE],
            wait_sec: 0,
            segment: 0,
            segment_x: 0,
            segment_y: 0,
            segment_list_x: [0; MAX_SEGMENT],
            segment_list_y: [0; MAX_SEGMENT],
            segment_wait: [0; MAX_SEGMENT],
            segment_range: [0; MAX_SEGMENT],
            segment_direction: 0,
            segment_progress: 0,
            generate_index: 0,
            current_target: 0,
            enemy_list: [0; MAX_ENEMY],
            party_list: [0; MAX_PARTY],
            weapon_damage: 0,
            summoner: 0,
            potion_count: 0,
            parry: 0,
            guild_disable: 0,
            drop_bonus: 0,
            exp_bonus: 0,
            force_damage: 0,
            reflect_damage: 0,
            tab: [0; 36],
            snd: [0; 96],
            force_mob_damage: 0,
            accuracy: 0,
            hp_abs: 0,
            pvp_damage: 0,
            reflect_pvp: 0,
            quest_flag: 0,
            last_req_party: 0,
            processor_counter: 0,
        }
    }
}

/// Bounds-checked `MAX_MOB` sanity helper (`> 0`).
#[inline]
pub const fn is_valid_mob_id(id: i32) -> bool {
    id > 0 && (id as usize) < MAX_MOB
}
