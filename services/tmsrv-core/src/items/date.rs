//! Deterministic Gregorian item expiration dates and fairy timer updates (`BaseItem.cpp:1855-1941`).

use dbsrv_core::protocol::types::Item;

use crate::tables::effects::{EF_WDAY, EF_WMONTH, EF_YEAR};

use super::clear_item;

/// Calendar date corresponding to `struct tm` `(tm_year + 1900, tm_mon + 1, tm_mday)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemDate {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

impl ItemDate {
    /// Converts `struct tm` fields `(tm_year, tm_mon_zero_based, tm_mday)` into [`ItemDate`].
    #[must_use]
    pub const fn from_tm_parts(tm_year: i32, tm_mon: i32, tm_mday: i32) -> Self {
        Self {
            year: tm_year + 1900,
            month: tm_mon + 1,
            day: tm_mday,
        }
    }
}

/// Howard Hinnant civil-to-days algorithm (days since 1970-01-01).
const fn days_from_civil(y: i32, m: i32, d: i32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m as i64 + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant days-to-civil algorithm.
const fn civil_from_days(z: i64) -> ItemDate {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    ItemDate {
        year: (y + if m <= 2 { 1 } else { 0 }) as i32,
        month: m as i32,
        day: d as i32,
    }
}

/// Stores expiration date `now + days` onto `item` (`BaseItem.cpp::BASE_SetItemDateAt`).
pub fn set_item_date_at(item: &mut Item, days: i32, now: ItemDate) {
    let target = civil_from_days(days_from_civil(now.year, now.month, now.day) + i64::from(days));
    item.effects[0].effect = EF_WDAY;
    item.effects[0].value = target.day as u8;
    item.effects[1].effect = EF_WMONTH;
    item.effects[1].value = target.month as u8;
    item.effects[2].effect = EF_YEAR;
    item.effects[2].value = (target.year - 2000) as u8;
}

/// Returns `true` if `item` has reached or passed its expiration date at `now` (`BaseItem.cpp:1890`).
///
/// ```rust
/// use dbsrv_core::protocol::types::Item;
/// use tmsrv_core::items::date::{ItemDate, check_item_date_at, set_item_date_at};
/// let mut it = Item::empty();
/// let today = ItemDate { year: 2026, month: 2, day: 28 };
/// set_item_date_at(&mut it, 2, today);
/// assert!(!check_item_date_at(&it, ItemDate { year: 2026, month: 3, day: 1 }));
/// assert!(check_item_date_at(&it, ItemDate { year: 2026, month: 3, day: 2 }));
/// ```
#[must_use]
pub fn check_item_date_at(item: &Item, now: ItemDate) -> bool {
    let today = (now.year - 2000) * 10_000 + now.month * 100 + now.day;
    let end = i32::from(item.effects[2].value) * 10_000
        + i32::from(item.effects[1].value) * 100
        + i32::from(item.effects[0].value);
    today >= end
}

/// Decrements a fairy duration by one minute, clearing expired fairies (`3900..=3913`) (`BaseItem.cpp:1909`).
pub fn check_fairy_date(item: &mut Item) {
    if !(3900..=3913).contains(&item.index) {
        return;
    }
    let mut day = item.effects[0].value;
    let mut hour = item.effects[1].value;
    let mut min = item.effects[2].value;

    if day == 0 && hour == 0 && min <= 1 {
        clear_item(item);
        return;
    } else if day >= 1 && hour == 0 && min == 1 {
        day -= 1;
        hour = 23;
        min = 59;
    } else if hour >= 1 && min == 1 {
        hour -= 1;
        min = 59;
    } else if min >= 2 {
        min -= 1;
    }

    item.effects[0].value = day;
    item.effects[1].value = hour;
    item.effects[2].value = min;
}
