//! Global 500-entry SoA experience grind ranking engine (`CRanking.cpp`).
//!
//! Replaces 500 heap-allocated pointers and `strcmp` scans with L1-resident
//! Struct-of-Arrays (SoA) parallel arrays (`[u8; 32]` fixed-width 32B equality, `4 KiB`
//! values, `2 KiB` class_masters) with zero `HashMap`/heap allocations on insert/swap,
//! while fixing 64-bit `Exp` truncation, broken neighbor `ClassMaster` comparisons, and
//! `tmsrv_id <= MAX_SERVER` bounds bugs.

use crate::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, MAX_RANK_INDEX, MAX_SERVER, MAX_USER};

/// Sentinel index returned when a character is absent from the top-500 table (`OUT_OF_RANK`).
pub const OUT_OF_RANK: i32 = -1;
/// Lowest occupied slot index in the top-500 ranking (`LAST`).
pub const RANK_LAST: usize = 0;
/// Highest rank slot index (`#1` place in the top-500 table, `FIRST`).
pub const RANK_FIRST: usize = MAX_RANK_INDEX - 1;

/// Validated `(TMSrvId, PlayerId)` locator associated with a ranked player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RankConnId {
    /// Connected game server slot (`0..MAX_SERVER`, or `-1` if offline/unknown).
    pub tmsrv_id: i32,
    /// Player slot on that TMSrv (`1..MAX_USER`, or `-1` if offline/unknown).
    pub player_id: i32,
}

impl Default for RankConnId {
    fn default() -> Self {
        Self::offline()
    }
}

impl RankConnId {
    /// Constructs an offline/unassigned connection locator.
    #[must_use]
    pub const fn offline() -> Self {
        Self {
            tmsrv_id: -1,
            player_id: -1,
        }
    }

    /// Constructs a validated connection locator when within `0..MAX_SERVER` and `1..MAX_USER`.
    #[must_use]
    pub const fn validated(tmsrv_id: i32, player_id: i32) -> Self {
        if tmsrv_id >= 0 && tmsrv_id < MAX_SERVER as i32 && player_id >= 1 && player_id < MAX_USER as i32 {
            Self { tmsrv_id, player_id }
        } else {
            Self::offline()
        }
    }

    /// Returns `true` if this connection refers to a valid online player slot.
    #[must_use]
    pub const fn is_online(self) -> bool {
        self.tmsrv_id >= 0
            && self.tmsrv_id < MAX_SERVER as i32
            && self.player_id >= 1
            && self.player_id < MAX_USER as i32
    }
}

/// Single materialized entry in the experience ranking table (`STRUCT_RANKING`, 52 bytes on wire).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RankEntry {
    /// Character name buffer (`char Name[32]`).
    pub name: [u8; 32],
    /// Experience score value (`long long Value`).
    pub value: i64,
    /// Normalized class-master ordering tier.
    pub class_master: i32,
    /// Character level.
    pub level: i32,
    /// Character class index.
    pub class: i32,
}

impl RankEntry {
    /// Builds a [`RankEntry`] from raw name bytes and stats (`strncpy` semantics up to `32` bytes).
    #[must_use]
    pub fn from_parts(name: &[u8], value: i64, class_master: i32, level: i32, class: i32) -> Self {
        Self {
            name: canonical_rank_name(name),
            value,
            class_master,
            level,
            class,
        }
    }
}

#[inline]
fn canonical_rank_name(name: &[u8]) -> [u8; 32] {
    let mut buf = [0u8; 32];
    for (i, &b) in name.iter().take(32).enumerate() {
        if b == 0 {
            break;
        }
        buf[i] = b;
    }
    buf
}

/// Result returned when inserting a player who wasn't previously in the top-500 list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RankInsertResult {
    /// New index in `0..500`, or `None` if the player did not qualify above slot `0`.
    pub new_rank: Option<usize>,
    /// Previous lowest-ranked entry displaced from slot `0`, if insertion succeeded.
    pub displaced: Option<(RankEntry, RankConnId)>,
}

/// Swaps legacy `MORTAL (2)` -> `1` and `ARCH (1)` -> `2` so `ARCH > MORTAL` numerically.
#[inline]
#[must_use]
pub const fn normalize_class_master(raw: i32) -> i32 {
    if raw == CLASS_MASTER_MORTAL as i32 {
        raw - 1
    } else if raw == CLASS_MASTER_ARCH as i32 {
        raw + 1
    } else {
        raw
    }
}

#[inline]
const fn outranks(cand_val: i64, cand_cm: i32, other_val: i64, other_cm: i32) -> bool {
    (cand_val > other_val && cand_cm >= other_cm) || (cand_cm > other_cm)
}

/// Top-500 ascending SoA grind ranking (`0` = lowest ranked, `499` = #1 player).
#[derive(Debug, Clone)]
pub struct GrindRanking {
    names: Vec<[u8; 32]>,
    values: Vec<i64>,
    class_masters: Vec<i32>,
    levels: Vec<i32>,
    classes: Vec<i32>,
    conns: Vec<RankConnId>,
}

impl Default for GrindRanking {
    fn default() -> Self {
        Self::new()
    }
}

impl GrindRanking {
    /// Initializes an empty `500`-slot SoA ranking table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            names: vec![[0u8; 32]; MAX_RANK_INDEX],
            values: vec![0; MAX_RANK_INDEX],
            class_masters: vec![0; MAX_RANK_INDEX],
            levels: vec![0; MAX_RANK_INDEX],
            classes: vec![0; MAX_RANK_INDEX],
            conns: vec![RankConnId::offline(); MAX_RANK_INDEX],
        }
    }

    /// Returns the materialized [`RankEntry`] at slot `idx`.
    #[must_use]
    pub fn entry(&self, idx: usize) -> RankEntry {
        RankEntry {
            name: self.names[idx],
            value: self.values[idx],
            class_master: self.class_masters[idx],
            level: self.levels[idx],
            class: self.classes[idx],
        }
    }

    /// Returns the slice of all `500` connection locators.
    #[must_use]
    pub fn conns(&self) -> &[RankConnId] {
        &self.conns
    }

    /// Finds a character's index in `0..500` over contiguous 16 KiB SoA name array (`getElementIndex`).
    #[must_use]
    pub fn find_index(&self, name: &[u8]) -> Option<usize> {
        let key = canonical_rank_name(name);
        self.names.iter().position(|&entry| entry == key)
    }

    /// Updates the connection locator stored at `rank_id`.
    pub fn set_conn(&mut self, rank_id: usize, conn: RankConnId) {
        if rank_id < MAX_RANK_INDEX {
            self.conns[rank_id] = conn;
        }
    }

    /// Swaps `rank_id` with `rank_id + 1` (`riseRankingElement`).
    pub fn rise_element(&mut self, rank_id: usize) {
        if rank_id < RANK_FIRST {
            self.names.swap(rank_id, rank_id + 1);
            self.values.swap(rank_id, rank_id + 1);
            self.class_masters.swap(rank_id, rank_id + 1);
            self.levels.swap(rank_id, rank_id + 1);
            self.classes.swap(rank_id, rank_id + 1);
            self.conns.swap(rank_id, rank_id + 1);
        }
    }

    /// Attempts to insert a character into the ranking table and bubble upward (`tryInsertInRanking`).
    ///
    /// # Examples
    ///
    /// ```rust
    /// use dbsrv_core::ranking::{GrindRanking, RankConnId, RANK_LAST};
    ///
    /// let mut rank = GrindRanking::new();
    /// let res = rank.try_insert(b"Hero1", 5_000_000_000, 3, 250, 0, RankConnId::validated(0, 12));
    /// assert!(res.new_rank.is_some());
    /// assert_eq!(rank.find_index(b"Hero1"), Some(499));
    /// assert!(RANK_LAST < 499);
    /// ```
    pub fn try_insert(
        &mut self,
        name: &[u8],
        value: i64,
        raw_class_master: i32,
        level: i32,
        class: i32,
        conn: RankConnId,
    ) -> RankInsertResult {
        let cm = normalize_class_master(raw_class_master);
        let last_val = self.values[RANK_LAST];
        let last_cm = self.class_masters[RANK_LAST];
        if !((value > last_val && last_cm <= cm) || last_cm < cm) {
            return RankInsertResult {
                new_rank: None,
                displaced: None,
            };
        }

        let displaced = Some((self.entry(RANK_LAST), self.conns[RANK_LAST]));
        self.names[RANK_LAST] = canonical_rank_name(name);
        self.values[RANK_LAST] = value;
        self.class_masters[RANK_LAST] = cm;
        self.levels[RANK_LAST] = level;
        self.classes[RANK_LAST] = class;
        self.conns[RANK_LAST] = conn;

        let mut rank_id = RANK_LAST;
        for i in (rank_id + 1)..MAX_RANK_INDEX {
            if outranks(
                self.values[rank_id],
                self.class_masters[rank_id],
                self.values[i],
                self.class_masters[i],
            ) {
                self.rise_element(rank_id);
                rank_id = i;
            } else {
                break;
            }
        }

        RankInsertResult {
            new_rank: Some(rank_id),
            displaced,
        }
    }

    /// Updates an already-ranked player's full 64-bit EXP and class tier, bubbling upward (`increaseRankingElementValue`).
    pub fn increase_value(&mut self, rank_id: usize, new_value: i64, raw_class_master: i32) -> usize {
        if rank_id >= MAX_RANK_INDEX {
            return rank_id;
        }
        let cm = normalize_class_master(raw_class_master);
        if !outranks(new_value, cm, self.values[rank_id], self.class_masters[rank_id]) {
            return rank_id;
        }
        self.values[rank_id] = new_value;
        self.class_masters[rank_id] = cm;

        let mut new_rank_id = rank_id;
        for i in (new_rank_id + 1)..MAX_RANK_INDEX {
            if outranks(
                self.values[new_rank_id],
                self.class_masters[new_rank_id],
                self.values[i],
                self.class_masters[i],
            ) {
                self.rise_element(new_rank_id);
                new_rank_id = i;
            } else {
                break;
            }
        }
        new_rank_id
    }

    /// Returns the inclusive clamped range of affected online rank slots to notify (`sendUpdateRangeRank`).
    #[must_use]
    pub fn affected_notification_indices(&self, init_id: usize, end_id: usize) -> Vec<(usize, RankConnId)> {
        if init_id > end_id || end_id > RANK_FIRST {
            return Vec::new();
        }
        let lo = init_id.saturating_sub(1);
        let hi = (end_id + 1).min(RANK_FIRST);
        (lo..=hi)
            .filter_map(|i| {
                let conn = self.conns[i];
                conn.is_online().then_some((i, conn))
            })
            .collect()
    }
}
