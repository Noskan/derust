//! SoA view-scan buffers, enemy-list helpers, affect lookup, and PK/kill-mark accessors.

use crate::tables::item_tables::RSV_HIDE;
use crate::tables::{KEFRA_BOSS, KILL_MARK, MAX_USER, MOB_EMPTY, USER_PLAY};

use super::{ServerMob, UserSessionView};

/// Tight Structure-of-Arrays mirror of hot fields used in view and enemy-list scans.
#[derive(Debug, Clone, Default)]
pub struct MobPosSoA {
    pub pos_x: Vec<i32>,
    pub pos_y: Vec<i32>,
    pub hp: Vec<i32>,
    pub mode: Vec<i32>,
    pub clan: Vec<i8>,
    pub rsv: Vec<u8>,
    pub level: Vec<i16>,
    pub merchant: Vec<u8>,
}

impl MobPosSoA {
    /// Builds a [`MobPosSoA`] snapshot over `mobs`.
    #[must_use]
    pub fn from_mobs(mobs: &[ServerMob]) -> Self {
        let len = mobs.len();
        let mut out = Self {
            pos_x: vec![0; len],
            pos_y: vec![0; len],
            hp: vec![0; len],
            mode: vec![0; len],
            clan: vec![0; len],
            rsv: vec![0; len],
            level: vec![0; len],
            merchant: vec![0; len],
        };
        out.sync_all(mobs);
        out
    }

    /// Refreshes all active slots from `mobs`.
    pub fn sync_all(&mut self, mobs: &[ServerMob]) {
        if self.pos_x.len() != mobs.len() {
            let n = mobs.len();
            self.pos_x.resize(n, 0);
            self.pos_y.resize(n, 0);
            self.hp.resize(n, 0);
            self.mode.resize(n, 0);
            self.clan.resize(n, 0);
            self.rsv.resize(n, 0);
            self.level.resize(n, 0);
            self.merchant.resize(n, 0);
        }
        for (i, m) in mobs.iter().enumerate() {
            self.sync_slot(i, m);
        }
    }

    /// Refreshes an inclusive slot range in place.
    #[inline]
    pub fn sync_range(&mut self, mobs: &[ServerMob], range: std::ops::RangeInclusive<usize>) {
        let start = *range.start();
        let end = (*range.end())
            .min(mobs.len().saturating_sub(1))
            .min(self.pos_x.len().saturating_sub(1));
        if start > end || mobs.is_empty() {
            return;
        }
        for (off, m) in mobs[start..=end].iter().enumerate() {
            self.sync_slot(start + off, m);
        }
    }

    /// Refreshes a single entity slot in place.
    #[inline]
    pub fn sync_slot(&mut self, idx: usize, m: &ServerMob) {
        if idx < self.pos_x.len() {
            self.pos_x[idx] = m.target_x;
            self.pos_y[idx] = m.target_y;
            self.hp[idx] = m.mob.current_score.hp;
            self.mode[idx] = m.mode;
            self.clan[idx] = m.mob.clan;
            self.rsv[idx] = m.mob.rsv;
            self.level[idx] = m.mob.base_score.level;
            self.merchant[idx] = m.mob.merchant;
        }
    }
}

/// Finds an existing slot for `affect_type` or the first empty affect slot (`GetEmptyAffect`).
#[must_use]
pub fn get_empty_affect(mob: &ServerMob, affect_type: u8) -> i32 {
    for (i, aff) in mob.affect.iter().enumerate() {
        if aff.kind == affect_type {
            return i as i32;
        }
    }
    for (i, aff) in mob.affect.iter().enumerate() {
        if aff.kind == 0 {
            return i as i32;
        }
    }
    -1
}

/// Returns `true` if `conn` is a valid player holding affect type `28` (`GetHide`).
#[must_use]
pub fn get_hide(mobs: &[ServerMob], conn: usize) -> bool {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return false;
    }
    mobs[conn].affect.iter().any(|a| a.kind == 28)
}

/// Registers `target_id` in `mobs[mob_idx].enemy_list` safely (`CMob::AddEnemyList`).
pub fn add_enemy_list(mobs: &mut [ServerMob], users: &[UserSessionView], mob_idx: usize, target_id: i16) {
    if target_id <= 0 || mob_idx >= mobs.len() {
        return;
    }
    let tid = target_id as usize;
    if tid >= mobs.len() {
        return;
    }
    if tid <= MAX_USER && ((mobs[tid].mob.rsv & RSV_HIDE) != 0 || (mobs[tid].mob.merchant & 1) != 0) {
        return;
    }
    if mobs[mob_idx].enemy_list.contains(&target_id) {
        return;
    }
    let Some(slot) = mobs[mob_idx].enemy_list.iter_mut().find(|s| **s == 0) else {
        return;
    };
    *slot = target_id;

    if mobs[mob_idx].generate_index == KEFRA_BOSS {
        let tx = mobs[mob_idx].target_x;
        let ty = mobs[mob_idx].target_y;
        let user_limit = MAX_USER.min(users.len()).min(mobs.len());
        for i in 1..user_limit {
            if users[i].mode != USER_PLAY || mobs[i].mode == MOB_EMPTY {
                continue;
            }
            if mobs[i].target_x < tx - 30
                || mobs[i].target_x > tx + 30
                || mobs[i].target_y < ty - 30
                || mobs[i].target_y > ty + 30
            {
                continue;
            }
            let uid = i as i16;
            if !mobs[mob_idx].enemy_list.contains(&uid)
                && let Some(free) = mobs[mob_idx].enemy_list.iter_mut().find(|s| **s == 0)
            {
                *free = uid;
            }
        }
    }
}

/// Removes `target_id` from `mob.enemy_list` (`CMob::RemoveEnemyList`).
pub fn remove_enemy_list(mob: &mut ServerMob, target_id: i16) {
    if target_id <= 0 {
        return;
    }
    if let Some(slot) = mob.enemy_list.iter_mut().find(|s| **s == target_id) {
        *slot = 0;
    }
}

/// Reads current PvP kill streak safely (`GetFunc.cpp::GetCurKill`).
#[must_use]
#[inline]
pub fn get_cur_kill(mobs: &[ServerMob], conn: usize) -> i32 {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return 0;
    }
    i32::from(mobs[conn].mob.carry[KILL_MARK].effects[0].value)
}

/// Writes clamped current PvP kill streak `0..=200` (`GetFunc.cpp::SetCurKill`).
#[inline]
pub fn set_cur_kill(mobs: &mut [ServerMob], conn: usize, value: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return;
    }
    mobs[conn].mob.carry[KILL_MARK].effects[0].value = value.clamp(0, 200) as u8;
}

/// Reads total PvP kill count safely (`GetFunc.cpp::GetTotKill`).
#[must_use]
#[inline]
pub fn get_tot_kill(mobs: &[ServerMob], conn: usize) -> i32 {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return 0;
    }
    let e1 = i32::from(mobs[conn].mob.carry[KILL_MARK].effects[1].value);
    let e2 = i32::from(mobs[conn].mob.carry[KILL_MARK].effects[2].value);
    e1 + e2 * 256
}

/// Writes clamped total PvP kill count `0..=32767` (`GetFunc.cpp::SetTotKill`).
#[inline]
pub fn set_tot_kill(mobs: &mut [ServerMob], conn: usize, value: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return;
    }
    let v = value.clamp(0, 32_767);
    mobs[conn].mob.carry[KILL_MARK].effects[1].value = (v % 256) as u8;
    mobs[conn].mob.carry[KILL_MARK].effects[2].value = (v / 256) as u8;
}

/// Reads player PK points safely (`GetFunc.cpp::GetPKPoint`).
#[must_use]
#[inline]
pub fn get_pk_point(mobs: &[ServerMob], conn: usize) -> i32 {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return 0;
    }
    i32::from(mobs[conn].mob.carry[KILL_MARK].effects[0].effect)
}

/// Writes clamped player PK points `1..=150` (`GetFunc.cpp::SetPKPoint`).
#[inline]
pub fn set_pk_point(mobs: &mut [ServerMob], conn: usize, value: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return;
    }
    mobs[conn].mob.carry[KILL_MARK].effects[0].effect = value.clamp(1, 150) as u8;
}

/// Reads player guilty counter safely, resetting values `> 50` to `0` (`GetFunc.cpp::GetGuilty`).
#[must_use]
#[inline]
pub fn get_guilty(mobs: &mut [ServerMob], conn: usize) -> i32 {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return 0;
    }
    let cur = i32::from(mobs[conn].mob.carry[KILL_MARK].effects[1].effect);
    if cur > 50 {
        mobs[conn].mob.carry[KILL_MARK].effects[1].effect = 0;
        0
    } else {
        cur
    }
}

/// Writes clamped player guilty counter `0..=50` (`GetFunc.cpp::SetGuilty`).
#[inline]
pub fn set_guilty(mobs: &mut [ServerMob], conn: usize, value: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= mobs.len() {
        return;
    }
    mobs[conn].mob.carry[KILL_MARK].effects[1].effect = value.clamp(0, 50) as u8;
}
