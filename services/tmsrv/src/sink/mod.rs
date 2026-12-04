//! Live OS/runtime sink adapters bridging `tmsrv-core` trait callbacks to [`TmWorld`](crate::world::TmWorld).

mod impls;
mod impls_ext;
mod impls_sim;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::packets::MsgAttack;
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::systems::world_event_state::WorldEventTime;
use tmsrv_core::tables::MAX_USER;
use tmsrv_core::tables::item_list::ItemList;

/// Baseline server tick offset (`100s`) avoiding `0` wrap-around in client cooldown deltas at boot.
pub const BASE_TICK_OFFSET_MS: u32 = 100_000;

/// Formatted log line routed to daily general, chat, or item log files.
#[derive(Debug, Clone)]
pub struct LogRecord {
    pub channel: LogChannel,
    pub msg: String,
    pub tag: String,
    pub ip: u32,
}

/// Outbound encrypted frame targeted to an active client slot.
#[derive(Debug, Clone)]
pub struct ClientOutMsg {
    pub conn: usize,
    pub payload: Vec<u8>,
    pub flush: bool,
}

/// Re-entrant world/simulation mutations queued while a `tmsrv-core` sink trait holds mutable context borrows.
#[derive(Debug, Clone)]
pub enum DeferredAction {
    DelegateOpcode {
        opcode: u16,
        conn: usize,
        raw: Vec<u8>,
    },
    ProcessClientMessage {
        conn: usize,
        msg: Vec<u8>,
        is_server: i32,
    },
    DoTeleport {
        mob: usize,
        x: i32,
        y: i32,
    },
    DoGreatTeleport {
        mob: usize,
        x: i32,
        y: i32,
    },
    DoSummon {
        target: usize,
        x: i32,
        y: i32,
    },
    DoRecall {
        conn: usize,
    },
    DeleteMob {
        mob: usize,
        reason: i32,
    },
    CloseUser {
        conn: usize,
    },
    CharLogout {
        conn: usize,
    },
    SaveUser {
        conn: usize,
        export: i32,
    },
    RemoveTrade {
        conn: usize,
    },
    RemoveParty {
        conn: usize,
    },
    ClearArea {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
    },
    ClearAreaTeleport {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        tx: i32,
        ty: i32,
    },
    GenerateMob {
        gen_idx: i32,
        x: i32,
        y: i32,
    },
    CreateMob {
        name: Vec<u8>,
        x: i32,
        y: i32,
        dir: Vec<u8>,
        kind: i32,
    },
    GenerateSummon {
        conn: usize,
        summon_id: i32,
        item: Option<Item>,
        num: i32,
    },
    AttackGenerateSummon {
        conn: usize,
        face: i32,
        max_num: i32,
    },
    MobKilled {
        target: usize,
        killer: usize,
        pos_x: i32,
        pos_y: i32,
    },
    SetBattle {
        mob: usize,
        target: usize,
    },
    MobAttack {
        attacker: usize,
        msg: MsgAttack,
    },
    PutItem {
        conn: usize,
        item: Item,
        stack: bool,
    },
    CreateGroundItem {
        x: i32,
        y: i32,
        item: Item,
        rotate: i32,
        create: i32,
    },
    UpdateWorldItem {
        gate: usize,
        prev_state: Option<i32>,
        state: i32,
    },
    DoItemLevel {
        conn: usize,
    },
    SetCircletSubGod {
        conn: usize,
    },
    ProcessImple {
        conn: usize,
        level: i32,
        cmd: String,
    },
    NpcMovementTick {
        initial: i32,
    },
    MobCombatTick {
        sec4: i32,
        sec16: i32,
    },
    RegenMob {
        conn: usize,
    },
    ProcessAffect {
        conn: usize,
    },
    ProcessDecayItem,
    CastleZakumSecTimer,
    CastleZakumMinTimer,
    WarTowerGuildProcess {
        time: WorldEventTime,
    },
    FinishCastleWar,
    ClearCrown {
        conn: usize,
    },
    WriteGuild,
    WriteChallenger,
    WriteGameConfig,
    ReadMacblock,
    ReadGuild,
    ReadAdmin,
    ReadNpcGenerator,
    RebuildGenerator,
    ReloadFiles,
    RestartLogs,
    InitializeGuildNames,
    StartLog,
    StartChatLog,
    StartItemLog,
    CloseSocket {
        conn: usize,
    },
    FlushSocket {
        conn: usize,
    },
    FlushDbSocket,
    LoopQuit {
        code: i32,
    },
    CrackLog {
        conn: usize,
        msg: String,
    },
    AddCrackError {
        conn: usize,
        val: i32,
        kind: i32,
    },
    TmReject {
        motivo: String,
    },
}

/// Sink collecting outbox packets, logs, metrics, and deferred re-entrant actions during `tmsrv-core` calls.
#[derive(Clone)]
pub struct LiveSink {
    pub client_outbox: Vec<ClientOutMsg>,
    pub db_outbox: Vec<Vec<u8>>,
    pub logs: Vec<LogRecord>,
    pub metric_deltas: Vec<(usize, f64)>,
    pub actions: VecDeque<DeferredAction>,
    pub db_connected: bool,
    pub run_dir: PathBuf,
    pub start_instant: Instant,
    pub virtual_tick_ms: Option<u32>,
    pub virtual_wall_secs: Option<i64>,
    pub read_only: bool,
    pub quit_requested: Option<i32>,
    pub npc_template_cache: HashMap<String, Mob>,
    pub active_user_socks: [bool; MAX_USER],
    pub item_list: Arc<ItemList>,
    pub rng: W2Rng,
    pub billing_enabled: i32,
}

impl LiveSink {
    /// Creates a new live sink anchored at `run_dir` and `start_instant`.
    #[must_use]
    pub fn new(run_dir: PathBuf, start_instant: Instant) -> Self {
        Self {
            client_outbox: Vec::with_capacity(64),
            db_outbox: Vec::with_capacity(32),
            logs: Vec::with_capacity(32),
            metric_deltas: Vec::with_capacity(8),
            actions: VecDeque::with_capacity(32),
            db_connected: false,
            run_dir,
            start_instant,
            virtual_tick_ms: None,
            virtual_wall_secs: None,
            read_only: false,
            quit_requested: None,
            npc_template_cache: HashMap::with_capacity(256),
            active_user_socks: [false; MAX_USER],
            item_list: Arc::new(ItemList::new()),
            rng: W2Rng::new(0x5A17_2026),
            billing_enabled: 0,
        }
    }

    /// Monotonic server millisecond tick matching `GetTickCount()` semantics (`BASE_TICK_OFFSET_MS + elapsed`).
    #[must_use]
    pub fn tick_ms(&self) -> u32 {
        if let Some(v) = self.virtual_tick_ms {
            return v;
        }
        let elapsed = u32::try_from(self.start_instant.elapsed().as_millis()).unwrap_or(u32::MAX);
        BASE_TICK_OFFSET_MS.wrapping_add(elapsed)
    }

    /// Advances the virtual millisecond clock by `delta_ms` (initializing from `BASE_TICK_OFFSET_MS` if unset).
    pub fn advance_virtual_tick_ms(&mut self, delta_ms: u32) -> u32 {
        let next = self
            .virtual_tick_ms
            .unwrap_or(BASE_TICK_OFFSET_MS)
            .wrapping_add(delta_ms);
        self.virtual_tick_ms = Some(next);
        next
    }

    /// Current local wall-clock datetime, respecting `virtual_wall_secs` when deterministic mode is active.
    #[must_use]
    pub fn wall_clock_parts(&self) -> WallClockParts {
        if let Some(secs) = self.virtual_wall_secs
            && let Some(dt) = DateTime::<Utc>::from_timestamp(secs, 0)
        {
            return WallClockParts {
                year: dt.year(),
                month: dt.month() as i32,
                mday: dt.day() as i32,
                wday: dt.weekday().num_days_from_sunday() as i32,
                hour: dt.hour() as i32,
                min: dt.minute() as i32,
                sec: dt.second() as i32,
                epoch_secs: secs,
                tz_offset_secs: 0,
            };
        }
        let now = Local::now();
        WallClockParts {
            year: now.year(),
            month: now.month() as i32,
            mday: now.day() as i32,
            wday: now.weekday().num_days_from_sunday() as i32,
            hour: now.hour() as i32,
            min: now.minute() as i32,
            sec: now.second() as i32,
            epoch_secs: now.timestamp(),
            tz_offset_secs: i64::from(now.offset().local_minus_utc()),
        }
    }

    /// Advances the virtual wall clock by `delta_secs` seconds (no-op if not in virtual mode).
    pub fn advance_virtual_wall_secs(&mut self, delta_secs: i64) {
        if let Some(ref mut secs) = self.virtual_wall_secs {
            *secs += delta_secs;
        }
    }

    /// Queues a formatted log entry for flushing to disk by the runtime loop.
    pub fn push_log(&mut self, channel: LogChannel, msg: &str, tag: &str, ip: u32) {
        self.logs.push(LogRecord {
            channel,
            msg: msg.to_owned(),
            tag: tag.to_owned(),
            ip,
        });
    }
}

/// Broken-down wall-clock date/time used uniformly by `TmWorld` and simulation timers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallClockParts {
    pub year: i32,
    pub month: i32,
    pub mday: i32,
    pub wday: i32,
    pub hour: i32,
    pub min: i32,
    pub sec: i32,
    pub epoch_secs: i64,
    pub tz_offset_secs: i64,
}

/// Returns bytes before the first NUL byte (`0`).
#[must_use]
#[inline]
pub fn cstr_slice(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}
