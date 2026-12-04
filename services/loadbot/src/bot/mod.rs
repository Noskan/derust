//! Per-bot session state, lifecycle control, and inventory query helpers.

pub mod actions;
mod activities;
pub mod joint;
mod recv;
mod send;
mod types;

pub use types::{Act, BotOptions, BotStats, BuddyInfo, FinalSnapshot, GroundItem, JointKind, Phase, SeenMob};

use std::collections::{HashMap, VecDeque};

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::get_item_ability;
use tmsrv_core::items::inventory::carry_usable;
use tmsrv_core::items::stack::get_item_amount;
use tmsrv_core::tables::effects::EF_VOLATILE;
use tmsrv_core::tables::{MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST};
use tokio::sync::mpsc;

use crate::net::{BotConn, NetEvent, spawn_connection};
use crate::plan::Plan;
use crate::protocol::{OP_LOGOUT, encode_signal};
use crate::rng::BotRng;
use crate::world::World;

pub const STEP_TILES: i32 = 5;
pub const MOVE_GAP_MS: i64 = 1_000;
pub const ATTACK_GAP_MS: i64 = 1_100;
pub const LOGIN_TIMEOUT_MS: i64 = 30_000;

/// Complete state of a single simulated player bot.
pub struct Bot {
    pub slot: usize,
    pub plan: Plan,
    pub stats: BotStats,
    pub final_snapshot: Option<FinalSnapshot>,

    pub(crate) rng: BotRng,
    pub(crate) conn: Option<BotConn>,
    pub(crate) phase: Phase,
    pub(crate) phase_deadline: i64,
    pub(crate) reconnect_at: i64,
    pub(crate) clock_delta: i64,
    pub(crate) clock_synced: bool,
    pub(crate) stopping: bool,
    pub(crate) last_sent: [u16; 4],

    pub(crate) id: i32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) hp: i32,
    pub(crate) max_hp: i32,
    pub(crate) level: i32,
    pub(crate) coin: i32,
    pub(crate) speed: i32,
    pub(crate) dead: bool,
    pub(crate) dead_at: i64,
    pub(crate) restart_at: i64,
    pub(crate) carry: [Item; MAX_CARRY],
    pub(crate) equip: [Item; MAX_EQUIP],
    pub(crate) mobs: HashMap<i32, SeenMob>,
    pub(crate) ground: HashMap<u16, GroundItem>,
    pub(crate) party_leader: i32,
    pub(crate) party_invite: i32,
    pub(crate) trade_from: i32,
    pub(crate) trade_check: bool,
    pub(crate) trade_closed: bool,
    pub(crate) combine_result: i32,
    pub(crate) shop_open: bool,
    pub(crate) drop_slot: Option<usize>,
    pub(crate) drop_item: i16,

    pub(crate) route: VecDeque<(i32, i32)>,
    pub(crate) next_move: i64,
    pub(crate) next_attack: i64,
    pub(crate) next_potion: i64,
    pub(crate) target: i32,
    pub(crate) target_since: i64,
    pub(crate) ignore: HashMap<i32, i64>,

    pub(crate) act: Act,
    pub(crate) step: i32,
    pub(crate) step_at: i64,
    pub(crate) act_until: i64,
    pub(crate) next_choice: i64,
    pub(crate) shop_idx: Option<usize>,
    pub(crate) shop_pos: usize,
    pub(crate) shop_npc: u16,
    pub(crate) buys_left: i32,
    pub(crate) sell_slot: Option<usize>,
    pub(crate) sold_this_visit: i32,
    pub(crate) ground_id: u16,
    pub(crate) ground_item: GroundItem,
    pub(crate) offer_money: i32,

    pub(crate) led: Option<usize>,
    pub(crate) joint: JointKind,
}

impl Bot {
    /// Creates a new offline bot at fleet index `slot`.
    #[must_use]
    pub fn new(slot: usize, plan: Plan, seed: u64) -> Self {
        let rng_seed = seed
            .wrapping_mul(1_000_003)
            .wrapping_add((plan.index as u64).wrapping_mul(7_919))
            .wrapping_add(1);
        Self {
            slot,
            plan,
            stats: BotStats::default(),
            final_snapshot: None,
            rng: BotRng::new(rng_seed),
            conn: None,
            phase: Phase::Offline,
            phase_deadline: 0,
            reconnect_at: 0,
            clock_delta: 0,
            clock_synced: false,
            stopping: false,
            last_sent: [0; 4],
            id: 0,
            x: 0,
            y: 0,
            hp: 1,
            max_hp: 1,
            level: 1,
            coin: 0,
            speed: 1,
            dead: false,
            dead_at: 0,
            restart_at: 0,
            carry: [Item::empty(); MAX_CARRY],
            equip: [Item::empty(); MAX_EQUIP],
            mobs: HashMap::new(),
            ground: HashMap::new(),
            party_leader: 0,
            party_invite: 0,
            trade_from: 0,
            trade_check: false,
            trade_closed: false,
            combine_result: -1,
            shop_open: false,
            drop_slot: None,
            drop_item: 0,
            route: VecDeque::new(),
            next_move: 0,
            next_attack: 0,
            next_potion: 0,
            target: 0,
            target_since: 0,
            ignore: HashMap::new(),
            act: Act::None,
            step: 0,
            step_at: 0,
            act_until: 0,
            next_choice: 0,
            shop_idx: None,
            shop_pos: 0,
            shop_npc: 0,
            buys_left: 0,
            sell_slot: None,
            sold_this_visit: 0,
            ground_id: 0,
            ground_item: GroundItem::default(),
            offer_money: 0,
            led: None,
            joint: JointKind::Trade,
        }
    }

    pub fn start_at(&mut self, t: i64) {
        self.reconnect_at = t;
    }

    #[must_use]
    pub fn playing(&self) -> bool {
        self.phase == Phase::Playing
    }

    #[must_use]
    pub fn done(&self) -> bool {
        self.phase == Phase::Done
    }

    #[must_use]
    pub fn buddy_info(&self) -> BuddyInfo {
        BuddyInfo {
            slot: self.slot,
            playing: self.playing(),
            dead: self.dead,
            stopping: self.stopping,
            is_led: self.act == Act::Led,
            free_carry: self.free_carry_count(),
            name: self.plan.name.clone(),
        }
    }

    pub(crate) fn server_tick(&self, now: i64) -> u32 {
        let v = if self.clock_synced { now + self.clock_delta } else { now };
        v as u32
    }

    pub(crate) fn rand(&mut self, n: i32) -> i32 {
        self.rng.range_i32(n)
    }

    pub(crate) fn connect(
        &mut self,
        now: i64,
        conn_id: u64,
        opt: &BotOptions,
        event_tx: &mpsc::UnboundedSender<NetEvent>,
    ) {
        let handle = spawn_connection(
            self.slot,
            self.plan.index,
            conn_id,
            opt.host,
            opt.port,
            opt.source_net,
            event_tx.clone(),
        );
        self.conn = Some(handle);
        self.phase = Phase::Connecting;
        self.phase_deadline = now + 10_000;
        self.clock_synced = false;
    }

    /// Closes the current connection and resets session state. Returns any released partner slot.
    pub fn close(&mut self, now: i64, reconnect_in: i64, deliberate: bool) -> Option<usize> {
        if !deliberate && self.phase == Phase::Playing {
            self.stats.inc("dropped");
        }
        if let Some(c) = self.conn.take() {
            c.close();
        }
        let released = self.led.take();
        self.phase = if self.stopping { Phase::Done } else { Phase::Offline };
        self.reconnect_at = now + reconnect_in;
        self.id = 0;
        self.mobs.clear();
        self.ground.clear();
        self.route.clear();
        self.target = 0;
        self.act = Act::None;
        self.party_leader = 0;
        self.party_invite = 0;
        self.trade_from = 0;
        self.trade_check = false;
        self.trade_closed = false;
        self.shop_open = false;
        self.dead = false;
        released
    }

    /// Initiates graceful character logout and shutdown. Returns any released partner slot.
    pub fn begin_stop(&mut self, now: i64) -> Option<usize> {
        self.stopping = true;
        let released = self.led.take();
        if self.act == Act::Led {
            self.act = Act::None;
        }
        if self.phase == Phase::Playing {
            self.halt();
            self.act = Act::None;
            let tick = self.server_tick(now);
            self.send_raw(encode_signal(OP_LOGOUT, self.id as i16, tick));
            self.phase = Phase::WaitLogout;
            self.phase_deadline = now + 30_000;
        } else if self.phase != Phase::WaitLogout {
            let _ = self.close(now, 0, true);
            self.phase = Phase::Done;
        }
        released
    }

    pub(crate) fn go_to(&mut self, world: &World, x: i32, y: i32) {
        self.route.clear();
        for p in world.route(self.x, self.y, x, y, self.level, STEP_TILES) {
            self.route.push_back(p);
        }
    }

    pub(crate) fn halt(&mut self) {
        self.route.clear();
    }

    pub(crate) fn walking(&self) -> bool {
        !self.route.is_empty()
    }

    pub(crate) fn dist(&self, x: i32, y: i32) -> i32 {
        (x - self.x).abs().max((y - self.y).abs())
    }

    pub(crate) fn finish(&mut self, now: i64) {
        self.act = Act::None;
        self.next_choice = now + 300 + i64::from(self.rand(700));
    }

    pub(crate) fn find_carry(&self, index: i16) -> Option<usize> {
        self.carry[..MAX_CARRY - 4].iter().position(|it| it.index == index)
    }

    pub(crate) fn find_carry_all(&self, index: i16) -> Vec<usize> {
        self.carry[..MAX_CARRY - 4]
            .iter()
            .enumerate()
            .filter_map(|(i, it)| (it.index == index).then_some(i))
            .collect()
    }

    pub(crate) fn free_carry(&self) -> Option<usize> {
        (0..MAX_CARRY - 4).find(|&i| self.carry[i].index == 0 && carry_usable(&self.carry, i as i32))
    }

    pub(crate) fn free_carry_count(&self) -> usize {
        (0..MAX_CARRY - 4)
            .filter(|&i| self.carry[i].index == 0 && carry_usable(&self.carry, i as i32))
            .count()
    }

    pub(crate) fn count_carry(&self, index: i16) -> i32 {
        self.carry[..MAX_CARRY - 4]
            .iter()
            .filter(|it| it.index == index)
            .map(|it| get_item_amount(it).max(1))
            .sum()
    }

    pub(crate) fn pick_loot(&self, world: &World, want_sellable: bool) -> Option<usize> {
        let mut junk_seen = 0;
        for i in 0..MAX_CARRY - 4 {
            if !carry_usable(&self.carry, i as i32) {
                continue;
            }
            let idx = self.carry[i].index;
            if idx <= 0 || idx as usize >= MAX_ITEMLIST {
                continue;
            }
            if idx == world.potion || idx == world.return_scroll || matches!(idx, 412 | 413 | 2441) {
                continue;
            }
            if idx == world.junk {
                junk_seen += 1;
                if junk_seen <= 4 {
                    continue;
                }
            }
            let price_ok = world.item_list.get(i32::from(idx)).is_some_and(|e| e.price >= 0);
            let sellable = !matches!(idx, 3193 | 3194 | 747)
                && price_ok
                && get_item_ability(&self.carry[i], EF_VOLATILE, &world.item_list) != 1;
            if sellable == want_sellable {
                return Some(i);
            }
        }
        None
    }
}
