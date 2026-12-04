//! Core in-process `ScenarioEnv` wrapping `TmWorld`, `LiveSink`, `FakeDb`, and deterministic virtual timers.

mod player;
mod queries;
mod session;

pub use queries::{Click, clean_ident, distance, mob_key};

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::MOB_SIZE;
use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::mob_codec::decode_mob;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use tmsrv::sink::LiveSink;
use tmsrv::world::TmWorld;
use tmsrv::world::dispatch::{dispatch_db_packet, tick_min, tick_sec};
use tmsrv::world::loader::boot_from_dir_opts;
use tmsrv_core::tables::db_message_tables::MSG_DB_SET_INDEX_OPCODE;

use crate::fake_db::FakeDb;
use crate::packet::{Packet, encode_standard_parm3, latin1_cstr};

/// Starting virtual tick (`300_000_000` ms, safely above `SKIPCHECKTICK` and `-120_000` guards).
pub const START_TICK_MS: u32 = 300_000_000;
/// Monday 2026-11-30 10:00:00 UTC (outside Sunday castle war / weekend events).
pub const START_WALL_SECS: i64 = 1_796_032_800;
const SEC_TIMER_MS: u64 = 500;
const MIN_TIMER_MS: u64 = 12_000;
const CLASS_FILES: [&str; 4] = ["TK", "FM", "BM", "HT"];

/// Helper creating a `STRUCT_ITEM` with up to 3 `(effect, value)` pairs (`sc::Item`).
#[must_use]
pub const fn make_item(index: i16, ef1: u8, ev1: u8, ef2: u8, ev2: u8, ef3: u8, ev3: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect {
                effect: ef1,
                value: ev1,
            },
            ItemEffect {
                effect: ef2,
                value: ev2,
            },
            ItemEffect {
                effect: ef3,
                value: ev3,
            },
        ],
    }
}

/// Optional character mutator applied right after base creation and before `USER_PLAY`.
pub type CharEditFn = Box<dyn FnOnce(&mut Mob, &mut MobExtra)>;

/// Specification for creating and logging in a synthetic character (`sc::Char`).
pub struct CharSpec {
    pub cls: usize,
    pub level: i32,
    pub x: i32,
    pub y: i32,
    pub coin: i32,
    pub gm: bool,
    pub empty_carry: bool,
    pub name: String,
    pub equip: Vec<(usize, Item)>,
    pub carry: Vec<(usize, Item)>,
    pub edit: Option<CharEditFn>,
}

impl Default for CharSpec {
    fn default() -> Self {
        Self {
            cls: 0,
            level: 1,
            x: -1,
            y: -1,
            coin: -1,
            gm: false,
            empty_carry: false,
            name: String::new(),
            equip: Vec::new(),
            carry: Vec::new(),
            edit: None,
        }
    }
}

/// Accumulated pass/fail diagnostics for one scenario or sweep execution.
#[derive(Debug, Default, Clone)]
pub struct RunReport {
    pub cases_ran: u64,
    pub case_failures: BTreeMap<String, String>,
    pub failures: Vec<String>,
    pub notes: Vec<String>,
}

/// Handle identifying a connected simulated player inside [`ScenarioEnv`].
#[derive(Debug, Clone)]
pub struct PlayerRef {
    pub id: usize,
    pub account: String,
}

/// Per-player inbound packet queue.
#[derive(Debug, Default, Clone)]
pub struct PlayerInbox {
    pub account: String,
    pub packets: Vec<Packet>,
}

/// Complete isolated world + fake `DBSrv` + virtual clock environment for a scenario or sweep.
#[derive(Clone)]
pub struct ScenarioEnv {
    pub tree: PathBuf,
    pub mixlist_path: Option<PathBuf>,
    pub world: TmWorld,
    pub sink: LiveSink,
    pub db: FakeDb,
    pub inboxes: BTreeMap<usize, PlayerInbox>,
    pub db_requests: Vec<Packet>,
    pub report: RunReport,
    pub now_ms: u64,
    wall_rem_ms: u64,
    next_sec: u64,
    next_min: u64,
    pub(super) next_ip: u32,
    pub(super) next_gen: u64,
    pub(super) account_serial: u32,
}

impl ScenarioEnv {
    /// Boots an isolated read-only `TmWorld` from `tree`, runs `_MSG_DBSetIndex` + 60s warmup,
    /// and seeds the PRNG deterministically from `seed_name`.
    pub fn boot(tree: &Path, mixlist_path: Option<PathBuf>, seed_name: &str) -> Result<Self, String> {
        let run_dir = tree.join("TMSRV").join("Run");
        let (world, mut sink) = boot_from_dir_opts(
            run_dir,
            Instant::now(),
            Some(START_TICK_MS),
            Some(START_WALL_SECS),
            true,
        )?;
        sink.db_connected = true;

        let base_mobs = load_base_mobs(tree)?;
        let mut env = Self {
            tree: tree.to_path_buf(),
            mixlist_path,
            world,
            sink,
            db: FakeDb::new(base_mobs),
            inboxes: BTreeMap::new(),
            db_requests: Vec::new(),
            report: RunReport::default(),
            now_ms: 0,
            wall_rem_ms: 0,
            next_sec: SEC_TIMER_MS,
            next_min: MIN_TIMER_MS,
            next_ip: 0,
            next_gen: 0,
            account_serial: 0,
        };

        let idx_pkt = encode_standard_parm3(MSG_DB_SET_INDEX_OPCODE, 0, START_TICK_MS, 0, 8, 0);
        dispatch_db_packet(&mut env.world, &mut env.sink, &idx_pkt);
        env.world.sync_shared_scalars();
        if env.world.world_state.server_index != 0 {
            return Err(format!(
                "_MSG_DBSetIndex did not set server_index=0 (got {})",
                env.world.world_state.server_index
            ));
        }

        env.step(60_000);
        env.db_requests.clear();
        env.sink.logs.clear();

        env.seed_from_name(seed_name);
        Ok(env)
    }

    /// Clones a pre-warmed base environment and seeds its PRNG deterministically from `seed_name`.
    #[must_use]
    pub fn clone_with_seed(&self, seed_name: &str) -> Self {
        let mut env = self.clone();
        env.seed_from_name(seed_name);
        env
    }

    /// Seeds both `TmWorld` and `LiveSink` using FNV-1a hash of `seed_name`.
    pub fn seed_from_name(&mut self, seed_name: &str) {
        let mut h = 2_166_136_261u32;
        for &b in seed_name.as_bytes() {
            h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
        }
        self.seed(h);
    }

    /// Sets deterministic PRNG seed on both `TmWorld` and `LiveSink`.
    pub fn seed(&mut self, seed: u32) {
        self.world.rng = W2Rng::new(seed);
        self.sink.rng = W2Rng::new(seed);
    }

    /// Fixes virtual wall clock (seconds since Unix epoch, UTC).
    pub fn set_wall_clock(&mut self, wall_secs: i64) {
        self.sink.virtual_wall_secs = Some(wall_secs);
        self.now_ms = 0;
        self.wall_rem_ms = 0;
        self.next_sec = SEC_TIMER_MS;
        self.next_min = MIN_TIMER_MS;
        self.world.refresh_clock(&self.sink);
    }

    pub fn case_ran(&mut self) {
        self.report.cases_ran += 1;
    }

    pub fn case_fail(&mut self, id: impl Into<String>, msg: impl Into<String>) {
        let key = id.into();
        let cleaned: String = msg
            .into()
            .chars()
            .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
            .collect();
        self.report.case_failures.entry(key).or_insert(cleaned);
    }

    pub fn case_check(&mut self, id: &str, cond: bool, msg: impl FnOnce() -> String) {
        if !cond {
            self.case_fail(id, msg());
        }
    }

    pub fn fail(&mut self, msg: impl Into<String>) {
        self.report.failures.push(msg.into());
    }

    pub fn check(&mut self, cond: bool, msg: impl FnOnce() -> String) {
        if !cond {
            self.fail(msg());
        }
    }

    pub fn check_eq<T: PartialEq + std::fmt::Debug>(&mut self, got: T, want: T, label: &str) {
        if got != want {
            self.fail(format!("{label}: got {got:?}, expected {want:?}"));
        }
    }

    #[must_use]
    pub fn count_db(&self, opcode: i16) -> usize {
        self.db_requests.iter().filter(|r| r.opcode() == opcode).count()
    }

    /// Steps in 1-second increments up to `max_ms` until `done(self)` returns `true`.
    pub fn step_until<F: Fn(&Self) -> bool>(&mut self, max_ms: u64, done: F) -> bool {
        let mut t = 0u64;
        while t < max_ms {
            if done(self) {
                return true;
            }
            self.step(1_000);
            t += 1_000;
        }
        done(self)
    }

    pub fn note(&mut self, msg: impl Into<String>) {
        self.report.notes.push(msg.into());
    }

    /// Advances virtual time by `ms` milliseconds, firing `tick_sec` (500ms) and `tick_min` (12s) in order.
    pub fn step(&mut self, ms: u64) {
        let target = self.now_ms + ms;
        loop {
            let next = self.next_sec.min(self.next_min);
            if next > target {
                break;
            }
            self.advance_clock(next - self.now_ms);
            self.now_ms = next;
            if next == self.next_sec {
                tick_sec(&mut self.world, &mut self.sink);
                self.next_sec += SEC_TIMER_MS;
            }
            if next == self.next_min {
                tick_min(&mut self.world, &mut self.sink);
                self.next_min += MIN_TIMER_MS;
            }
            self.pump();
        }
        self.advance_clock(target - self.now_ms);
        self.now_ms = target;
        self.pump();
    }

    fn advance_clock(&mut self, delta_ms: u64) {
        if delta_ms == 0 {
            return;
        }
        let _ = self.sink.advance_virtual_tick_ms(delta_ms as u32);
        self.wall_rem_ms += delta_ms;
        let secs = (self.wall_rem_ms / 1000) as i64;
        if secs > 0 {
            self.wall_rem_ms %= 1000;
            self.sink.advance_virtual_wall_secs(secs);
        }
        self.world.refresh_clock(&self.sink);
    }

    /// Drains all client outbox frames into player inboxes and answers all `DBSrv` outbox requests.
    pub fn pump(&mut self) {
        for _ in 0..16 {
            self.drain_client_outbox();
            let reqs = std::mem::take(&mut self.sink.db_outbox);
            if reqs.is_empty() {
                break;
            }
            let tick = self.sink.tick_ms();
            for raw in reqs {
                let pkt = Packet::new(raw);
                let conn = usize::try_from(pkt.id()).unwrap_or(0);
                let user_acc = if conn > 0 && conn < self.world.users.len() {
                    latin1_cstr(&self.world.users[conn].account_name)
                } else {
                    String::new()
                };
                self.db_requests.push(pkt.clone());
                let replies = self.db.answer(&pkt, &user_acc, tick);
                for rep in replies {
                    dispatch_db_packet(&mut self.world, &mut self.sink, &rep);
                }
            }
        }
        self.drain_client_outbox();
        self.sink.logs.clear();
        self.sink.metric_deltas.clear();
    }

    fn drain_client_outbox(&mut self) {
        for msg in self.sink.client_outbox.drain(..) {
            if let Some(inbox) = self.inboxes.get_mut(&msg.conn) {
                inbox.packets.push(Packet::new(msg.payload));
            }
        }
    }
}

fn load_base_mobs(tree: &Path) -> Result<[Mob; 4], String> {
    let dir = tree.join("DBSRV").join("Run").join("BaseMob");
    let mut out = [Mob::default(), Mob::default(), Mob::default(), Mob::default()];
    for (cls, name) in CLASS_FILES.iter().enumerate() {
        let path = dir.join(name);
        let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if bytes.len() < MOB_SIZE {
            return Err(format!("{} too short ({} B)", path.display(), bytes.len()));
        }
        let mut mob = decode_mob(&bytes[..MOB_SIZE]);
        mob.base_score = mob.current_score;
        out[cls] = mob;
    }
    Ok(out)
}
