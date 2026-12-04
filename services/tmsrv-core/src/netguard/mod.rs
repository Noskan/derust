//! Network edge rate limiter (`RateLimit.cpp`), IP guard (`NetGuard.cpp`), and minimum packet sizes.

pub mod packet_sizes;

/// Maximum simultaneous active connections allowed from one IPv4 address.
pub const NETGUARD_MAX_CONN_PER_IP: usize = 5;
/// Maximum new TCP accepts per IP within [`NETGUARD_ACCEPT_WINDOW_MS`].
pub const NETGUARD_ACCEPTS: i32 = 10;
/// Accept rate-limit window in milliseconds.
pub const NETGUARD_ACCEPT_WINDOW_MS: u32 = 10_000;
/// Maximum account login packets (`0x20D`) per IP within [`NETGUARD_LOGIN_WINDOW_MS`].
pub const NETGUARD_LOGINS: i32 = 5;
/// Login rate-limit window in milliseconds.
pub const NETGUARD_LOGIN_WINDOW_MS: u32 = 60_000;
/// Unauthenticated login timeout measured in half-second ticks (`SecCounter` = 30 s).
pub const NETGUARD_LOGIN_TIMEOUT_SEC: u32 = 60;

const RATE_SLOTS: usize = 1024;
const KNUTH_HASH: u32 = 2_654_435_761;

#[derive(Debug, Clone, Copy, Default)]
struct RateSlot {
    key: u32,
    start: u32,
    count: i32,
}

/// Fixed-slot hash-table rate limiter matching `server/common/RateLimit.cpp::W2RateLimit`.
///
/// Uses unsigned wrapping subtraction (`now_ms.wrapping_sub(start)`) to survive 32-bit tick
/// rollovers safely, with zero heap allocations after construction.
///
/// ```rust
/// use tmsrv_core::netguard::RateLimit;
/// let mut rl = RateLimit::new(2, 1000);
/// assert!(rl.allow(0x7F000001, 100));
/// assert!(rl.allow(0x7F000001, 200));
/// assert!(!rl.allow(0x7F000001, 300));
/// assert!(rl.allow(0x7F000001, 1100));
/// ```
#[derive(Debug, Clone)]
pub struct RateLimit {
    limit: i32,
    window_ms: u32,
    slots: Box<[RateSlot; RATE_SLOTS]>,
}

impl RateLimit {
    /// Creates a new fixed-capacity 1024-slot rate limiter.
    #[must_use]
    pub fn new(limit: i32, window_ms: u32) -> Self {
        Self {
            limit,
            window_ms,
            slots: Box::new([RateSlot::default(); RATE_SLOTS]),
        }
    }

    /// Resets all rate-limit buckets.
    pub fn clear(&mut self) {
        self.slots.fill(RateSlot::default());
    }

    /// Records one event for `key` at `now_ms` and returns `true` if within `limit`.
    #[inline]
    pub fn allow(&mut self, key: u32, now_ms: u32) -> bool {
        let idx = ((key.wrapping_mul(KNUTH_HASH)) >> 22) as usize % RATE_SLOTS;
        let slot = &mut self.slots[idx];
        if slot.count == 0 || slot.key != key || now_ms.wrapping_sub(slot.start) >= self.window_ms {
            slot.key = key;
            slot.start = now_ms;
            slot.count = 0;
        }
        slot.count = slot.count.saturating_add(1);
        slot.count <= self.limit
    }
}

/// Reason a connection or login request was refused by [`NetGuard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardReject {
    TooManyConnections,
    AcceptRateExceeded,
    LoginRateExceeded,
}

/// Connection/login edge rate guard combining [`NETGUARD_*`] policies (`NetGuard.cpp`).
#[derive(Debug, Clone)]
pub struct NetGuard {
    accept_limit: RateLimit,
    login_limit: RateLimit,
}

impl Default for NetGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl NetGuard {
    /// Creates a [`NetGuard`] configured with production `NETGUARD_*` thresholds.
    #[must_use]
    pub fn new() -> Self {
        Self {
            accept_limit: RateLimit::new(NETGUARD_ACCEPTS, NETGUARD_ACCEPT_WINDOW_MS),
            login_limit: RateLimit::new(NETGUARD_LOGINS, NETGUARD_LOGIN_WINDOW_MS),
        }
    }

    /// Resets accept and login rate-limit tables while keeping backing allocations.
    pub fn clear(&mut self) {
        self.accept_limit.clear();
        self.login_limit.clear();
    }

    /// Checks whether a newly accepted socket from `ip` should stay open (`NetGuardAccept`).
    pub fn check_accept(&mut self, ip: u32, active_same_ip: usize, now_ms: u32) -> Result<(), GuardReject> {
        if active_same_ip >= NETGUARD_MAX_CONN_PER_IP {
            return Err(GuardReject::TooManyConnections);
        }
        if !self.accept_limit.allow(ip, now_ms) {
            return Err(GuardReject::AcceptRateExceeded);
        }
        Ok(())
    }

    /// Checks whether an account login packet (`0x20D`) from `ip` is within rate limits (`NetGuardLogin`).
    pub fn check_login(&mut self, ip: u32, now_ms: u32) -> Result<(), GuardReject> {
        if !self.login_limit.allow(ip, now_ms) {
            return Err(GuardReject::LoginRateExceeded);
        }
        Ok(())
    }

    /// Returns `true` if a pre-game connection (`is_accept_or_login`) exceeded 30 s (`NetGuardLoginExpired`).
    #[must_use]
    #[inline]
    pub const fn is_login_expired(is_accept_or_login: bool, sec_counter: u32, accept_sec: u32) -> bool {
        is_accept_or_login && sec_counter.saturating_sub(accept_sec) > NETGUARD_LOGIN_TIMEOUT_SEC
    }
}
