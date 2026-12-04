//! Cache-dense Structure-of-Arrays index (`RuntimeSoA`), SIMD-friendly socket/empty
//! slot lookups, and 1-second UTC timestamp formatting cache for Slice 26.

use crate::systems::runtime_state::{RuntimeUserSlot, epoch_to_utc_tm};
use crate::tables::MAX_USER;
use crate::tables::sec_timer_tables::USER_EMPTY;

/// Two-digit ASCII decimal lookup table (`00`..`99`) eliminating `fmt::Write` loops in logs/config.
pub(crate) const DIGITS2: &[u8; 200] = b"\
00010203040506070809\
10111213141516171819\
20212223242526272829\
30313233343536373839\
40414243444546474849\
50515253545556575859\
60616263646566676869\
70717273747576777879\
80818283848586878889\
90919293949596979899";

/// Writes two zero-padded ASCII digits from `v % 100` using [`DIGITS2`].
#[inline]
pub(crate) fn push_2d(dst: &mut [u8], v: u8) {
    let idx = (usize::from(v) % 100) * 2;
    dst[0] = DIGITS2[idx];
    dst[1] = DIGITS2[idx + 1];
}

/// Writes four zero-padded ASCII digits (`0000..=9999`) using [`DIGITS2`].
#[inline]
pub(crate) fn push_4d(dst: &mut [u8], v: u16) {
    let hi = (usize::from(v) / 100) % 100;
    let lo = usize::from(v) % 100;
    let hi_idx = hi * 2;
    let lo_idx = lo * 2;
    dst[0] = DIGITS2[hi_idx];
    dst[1] = DIGITS2[hi_idx + 1];
    dst[2] = DIGITS2[lo_idx];
    dst[3] = DIGITS2[lo_idx + 1];
}

/// Dense SoA projection of `pUser[0..MAX_USER]` + 1-second timestamp string cache.
#[derive(Debug, Clone)]
pub struct RuntimeSoA {
    pub sock_fd: Vec<u32>,
    pub user_mode: Vec<i32>,
    pub mob_mode: Vec<i32>,
    pub user_ip: Vec<u32>,
    pub account_name: Vec<[u8; 16]>,
    pub cached_epoch_sec: i64,
    pub cached_bracket_ts: [u8; 22],
    pub cached_dot_ts: [u8; 19],
}

impl Default for RuntimeSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl RuntimeSoA {
    /// Allocates fixed `MAX_USER` dense arrays and invalidates timestamp cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            sock_fd: vec![0; MAX_USER],
            user_mode: vec![USER_EMPTY; MAX_USER],
            mob_mode: vec![0; MAX_USER],
            user_ip: vec![0; MAX_USER],
            account_name: vec![[0u8; 16]; MAX_USER],
            cached_epoch_sec: i64::MIN,
            cached_bracket_ts: [0u8; 22],
            cached_dot_ts: [0u8; 19],
        }
    }

    /// Populates all `MAX_USER` slots from AoS runtime slices.
    pub fn sync_from(&mut self, users: &[RuntimeUserSlot], mob_modes: &[i32]) {
        let len = users.len().min(MAX_USER);
        for (i, u) in users[..len].iter().enumerate() {
            self.sock_fd[i] = u.sock_fd;
            self.user_mode[i] = u.mode;
            self.user_ip[i] = u.ip;
            self.account_name[i] = u.account_name;
            self.mob_mode[i] = mob_modes.get(i).copied().unwrap_or(0);
        }
        for i in len..MAX_USER {
            self.sock_fd[i] = 0;
            self.user_mode[i] = USER_EMPTY;
            self.user_ip[i] = 0;
            self.account_name[i] = [0u8; 16];
            self.mob_mode[i] = 0;
        }
    }

    /// Synchronizes an accepted or mutated socket/user slot into SoA arrays.
    #[inline]
    pub fn set_user_slot(&mut self, idx: usize, mode: i32, sock_fd: u32, ip: u32, acct: [u8; 16]) {
        if idx < MAX_USER {
            self.user_mode[idx] = mode;
            self.sock_fd[idx] = sock_fd;
            self.user_ip[idx] = ip;
            self.account_name[idx] = acct;
        }
    }

    /// Synchronizes `CloseUser` into SoA arrays.
    #[inline]
    pub fn clear_user_slot(&mut self, idx: usize) {
        if idx > 0 && idx < MAX_USER {
            self.user_mode[idx] = USER_EMPTY;
            self.sock_fd[idx] = 0;
        }
    }

    /// Refreshes both formatted UTC timestamps only when `epoch_sec` advances.
    #[inline]
    pub fn ensure_ts_cache(&mut self, epoch_sec: i64) {
        if self.cached_epoch_sec == epoch_sec {
            return;
        }
        self.cached_epoch_sec = epoch_sec;
        let tm = epoch_to_utc_tm(epoch_sec);
        let y = tm.year.clamp(0, 9999) as u16;
        // `[DD/MM/YYYY][HH:MM:SS]` -> 22 bytes
        let b = &mut self.cached_bracket_ts;
        b[0] = b'[';
        push_2d(&mut b[1..3], tm.day);
        b[3] = b'/';
        push_2d(&mut b[4..6], tm.month);
        b[6] = b'/';
        push_4d(&mut b[7..11], y);
        b[11] = b']';
        b[12] = b'[';
        push_2d(&mut b[13..15], tm.hour);
        b[15] = b':';
        push_2d(&mut b[16..18], tm.min);
        b[18] = b':';
        push_2d(&mut b[19..21], tm.sec);
        b[21] = b']';
        // `DD.MM.YYYY.HH.MM.SS` -> 19 bytes
        let d = &mut self.cached_dot_ts;
        d[..2].copy_from_slice(&b[1..3]);
        d[2] = b'.';
        d[3..5].copy_from_slice(&b[4..6]);
        d[5] = b'.';
        d[6..10].copy_from_slice(&b[7..11]);
        d[10] = b'.';
        d[11..13].copy_from_slice(&b[13..15]);
        d[13] = b'.';
        d[14..16].copy_from_slice(&b[16..18]);
        d[16] = b'.';
        d[17..19].copy_from_slice(&b[19..21]);
    }
}

/// Scalar AoS lookup matching `Server.cpp::GetUserFromSocket`.
#[must_use]
pub fn find_user_from_socket_scalar(users: &[RuntimeUserSlot], sock: i32) -> usize {
    if sock == 0 {
        return 0;
    }
    let target = sock as u32;
    let limit = users.len().min(MAX_USER);
    for (i, u) in users[..limit].iter().enumerate().skip(1) {
        if u.sock_fd == target {
            return i;
        }
    }
    0
}

/// Scalar AoS lookup matching `Server.cpp::GetEmptyUser`.
#[must_use]
pub fn find_empty_user_scalar(users: &[RuntimeUserSlot]) -> usize {
    let limit = users.len().min(MAX_USER);
    for (i, u) in users[..limit].iter().enumerate().skip(1) {
        if u.mode == USER_EMPTY {
            return i;
        }
    }
    0
}

/// Auto-vectorized 8-wide SoA lookup over dense `sock_fd[1..MAX_USER]`.
#[must_use]
#[inline]
pub fn find_user_from_socket_simd(sock_fd: &[u32], sock: i32) -> usize {
    if sock == 0 || sock_fd.len() <= 1 {
        return 0;
    }
    let target = sock as u32;
    let limit = sock_fd.len().min(MAX_USER);
    let hay = &sock_fd[1..limit];
    let (chunks, rem) = hay.as_chunks::<8>();
    for (ci, c) in chunks.iter().enumerate() {
        let hit = (c[0] == target)
            | (c[1] == target)
            | (c[2] == target)
            | (c[3] == target)
            | (c[4] == target)
            | (c[5] == target)
            | (c[6] == target)
            | (c[7] == target);
        if hit {
            let base = 1 + ci * 8;
            for (k, &v) in c.iter().enumerate() {
                if v == target {
                    return base + k;
                }
            }
        }
    }
    let rem_base = 1 + chunks.len() * 8;
    for (k, &v) in rem.iter().enumerate() {
        if v == target {
            return rem_base + k;
        }
    }
    0
}

/// Auto-vectorized 8-wide SoA lookup over dense `user_mode[1..MAX_USER]`.
#[must_use]
#[inline]
pub fn find_empty_user_simd(user_mode: &[i32]) -> usize {
    if user_mode.len() <= 1 {
        return 0;
    }
    let limit = user_mode.len().min(MAX_USER);
    let hay = &user_mode[1..limit];
    let (chunks, rem) = hay.as_chunks::<8>();
    for (ci, c) in chunks.iter().enumerate() {
        let hit = (c[0] == USER_EMPTY)
            | (c[1] == USER_EMPTY)
            | (c[2] == USER_EMPTY)
            | (c[3] == USER_EMPTY)
            | (c[4] == USER_EMPTY)
            | (c[5] == USER_EMPTY)
            | (c[6] == USER_EMPTY)
            | (c[7] == USER_EMPTY);
        if hit {
            let base = 1 + ci * 8;
            for (k, &v) in c.iter().enumerate() {
                if v == USER_EMPTY {
                    return base + k;
                }
            }
        }
    }
    let rem_base = 1 + chunks.len() * 8;
    for (k, &v) in rem.iter().enumerate() {
        if v == USER_EMPTY {
            return rem_base + k;
        }
    }
    0
}
