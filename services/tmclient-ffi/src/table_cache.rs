//! Zero-allocation thread-local cache for static client tables (`g_pItemList`, `ItemTableSoA`,
//! `g_pSpell`) and reusable `CombatArenaSoA` scratch buffers across hot-path C ABI calls.

use std::cell::RefCell;
use std::slice;
use std::sync::atomic::{AtomicU64, Ordering};

use tmclient_combat::arena_soa::{CombatArenaSoA, CombatEntity};
use tmclient_common::codecs::{ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, decode_item_list_entry, decode_spell_entry};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, MAX_SPELL_LIST, SpellEntry};
use tmclient_scene::auto_hunt_soa::VisibleArenaSoA;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};

static TABLE_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Bumps the table cache epoch whenever an FFI loader mutates `g_pItemList` or `g_pSpell`.
#[inline]
pub fn invalidate_table_cache() {
    TABLE_EPOCH.fetch_add(1, Ordering::Relaxed);
}

#[inline]
fn fast_sig(raw: &[u8]) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut h = FNV_OFFSET ^ (raw.len() as u64);
    if raw.len() < 8 {
        for &b in raw {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        return h;
    }
    let samples = 32usize;
    let max_off = raw.len() - 8;
    for i in 0..samples {
        let off = (i * max_off) / (samples - 1);
        let mut w = [0u8; 8];
        w.copy_from_slice(&raw[off..off + 8]);
        h ^= u64::from_le_bytes(w);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

#[inline]
fn read_raw_item_price(raw: &[u8], idx: usize) -> i32 {
    let off = idx * ITEMLIST_ENTRY_BYTES + 128;
    i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]])
}

struct CachedItems {
    ptr: usize,
    epoch: u64,
    sig: u64,
    items: Vec<ItemListEntry>,
    soa: ItemTableSoA,
    look_soa: SceneItemLookSoA,
}

struct CachedSpells {
    ptr: usize,
    epoch: u64,
    sig: u64,
    spells: Vec<SpellEntry>,
}

struct CombatScratch {
    arena: CombatArenaSoA,
    ents: Vec<CombatEntity>,
}

thread_local! {
    static ITEM_CACHE: RefCell<Option<CachedItems>> = const { RefCell::new(None) };
    static SPELL_CACHE: RefCell<Option<CachedSpells>> = const { RefCell::new(None) };
    static COMBAT_SCRATCH: RefCell<CombatScratch> = RefCell::new(CombatScratch {
        arena: CombatArenaSoA::default(),
        ents: Vec::with_capacity(128),
    });
    static VISIBLE_ARENA_SCRATCH: RefCell<VisibleArenaSoA> = RefCell::new(VisibleArenaSoA::default());
}

/// Runs `f` against a cached decoded `(&[ItemListEntry], &ItemTableSoA)` view of `raw_item_list`,
/// refreshing dynamic Oriharukon/Lactolerium prices (`412`, `413`) in `O(1)` without heap allocation.
///
/// # Safety
/// `raw_item_list` must point to `MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES` readable bytes.
pub unsafe fn with_cached_items<R>(
    raw_item_list: *const u8,
    f: impl FnOnce(&[ItemListEntry], &ItemTableSoA) -> R,
) -> R {
    let raw = unsafe { slice::from_raw_parts(raw_item_list, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    let ptr = raw_item_list as usize;
    let epoch = TABLE_EPOCH.load(Ordering::Relaxed);
    let sig = fast_sig(raw);

    ITEM_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let needs_rebuild = match guard.as_ref() {
            Some(c) => c.ptr != ptr || c.epoch != epoch || c.sig != sig,
            None => true,
        };
        if needs_rebuild {
            let mut items = Vec::with_capacity(MAX_ITEMLIST);
            for ch in raw.as_chunks::<ITEMLIST_ENTRY_BYTES>().0 {
                items.push(decode_item_list_entry(ch));
            }
            let soa = ItemTableSoA::from_aos(&items);
            let look_soa = SceneItemLookSoA::from_aos(&items);
            *guard = Some(CachedItems {
                ptr,
                epoch,
                sig,
                items,
                soa,
                look_soa,
            });
        }
        let cached = guard.as_mut().expect("item cache initialized");
        let p412 = read_raw_item_price(raw, 412);
        let p413 = read_raw_item_price(raw, 413);
        cached.items[412].price = p412;
        cached.items[413].price = p413;
        cached.look_soa.cold[412].price = p412;
        cached.look_soa.cold[413].price = p413;
        f(&cached.items, &cached.soa)
    })
}

/// Runs `f` against a cached `LookTableView::Soa(&SceneItemLookSoA, &ItemTableSoA)` view of `raw_item_list`.
///
/// # Safety
/// `raw_item_list` must point to `MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES` readable bytes.
pub unsafe fn with_cached_look_view<R>(raw_item_list: *const u8, f: impl FnOnce(LookTableView<'_>) -> R) -> R {
    let raw = unsafe { slice::from_raw_parts(raw_item_list, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    let ptr = raw_item_list as usize;
    let epoch = TABLE_EPOCH.load(Ordering::Relaxed);
    let sig = fast_sig(raw);

    ITEM_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let needs_rebuild = match guard.as_ref() {
            Some(c) => c.ptr != ptr || c.epoch != epoch || c.sig != sig,
            None => true,
        };
        if needs_rebuild {
            let mut items = Vec::with_capacity(MAX_ITEMLIST);
            for ch in raw.as_chunks::<ITEMLIST_ENTRY_BYTES>().0 {
                items.push(decode_item_list_entry(ch));
            }
            let soa = ItemTableSoA::from_aos(&items);
            let look_soa = SceneItemLookSoA::from_aos(&items);
            *guard = Some(CachedItems {
                ptr,
                epoch,
                sig,
                items,
                soa,
                look_soa,
            });
        }
        let cached = guard.as_mut().expect("item cache initialized");
        let p412 = read_raw_item_price(raw, 412);
        let p413 = read_raw_item_price(raw, 413);
        cached.items[412].price = p412;
        cached.items[413].price = p413;
        cached.look_soa.cold[412].price = p412;
        cached.look_soa.cold[413].price = p413;
        f(LookTableView::Soa(&cached.look_soa, &cached.soa))
    })
}

/// Runs `f` against a cached decoded `&[SpellEntry]` view of `raw_spells` (`248 * 92` bytes).
///
/// # Safety
/// `raw_spells` must point to `MAX_SPELL_LIST * SPELL_ENTRY_BYTES` readable bytes.
pub unsafe fn with_cached_spells<R>(raw_spells: *const u8, f: impl FnOnce(&[SpellEntry]) -> R) -> R {
    let raw = unsafe { slice::from_raw_parts(raw_spells, MAX_SPELL_LIST * SPELL_ENTRY_BYTES) };
    let ptr = raw_spells as usize;
    let epoch = TABLE_EPOCH.load(Ordering::Relaxed);
    let sig = fast_sig(raw);

    SPELL_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let needs_rebuild = match guard.as_ref() {
            Some(c) => c.ptr != ptr || c.epoch != epoch || c.sig != sig,
            None => true,
        };
        if needs_rebuild {
            let mut spells = Vec::with_capacity(MAX_SPELL_LIST);
            for ch in raw.as_chunks::<SPELL_ENTRY_BYTES>().0 {
                spells.push(decode_spell_entry(ch));
            }
            *guard = Some(CachedSpells {
                ptr,
                epoch,
                sig,
                spells,
            });
        }
        let cached = guard.as_ref().expect("spell cache initialized");
        f(&cached.spells)
    })
}

/// Reuses pre-allocated `CombatArenaSoA` and `Vec<CombatEntity>` buffers without per-tick heap churn.
pub fn with_combat_scratch<R>(f: impl FnOnce(&mut CombatArenaSoA, &mut Vec<CombatEntity>) -> R) -> R {
    COMBAT_SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        let CombatScratch { arena, ents } = &mut *s;
        f(arena, ents)
    })
}

/// Reuses a pre-allocated `VisibleArenaSoA` buffer across `GameAuto` / `MAutoAttack` FFI ticks.
pub fn with_visible_arena_scratch<R>(f: impl FnOnce(&mut VisibleArenaSoA) -> R) -> R {
    VISIBLE_ARENA_SCRATCH.with(|cell| {
        let mut arena = cell.borrow_mut();
        f(&mut arena)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_cache_hits_and_syncs_dynamic_ori_lac_prices_and_invalidates() {
        let mut raw = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
        raw[100 * ITEMLIST_ENTRY_BYTES + 134..100 * ITEMLIST_ENTRY_BYTES + 136].copy_from_slice(&64i16.to_le_bytes());
        raw[412 * ITEMLIST_ENTRY_BYTES + 128..412 * ITEMLIST_ENTRY_BYTES + 132]
            .copy_from_slice(&1_500_000i32.to_le_bytes());

        let (pos1, p412_a) = unsafe { with_cached_items(raw.as_ptr(), |it, soa| (soa.meta[100].pos, it[412].price)) };
        assert_eq!(pos1, 64);
        assert_eq!(p412_a, 1_500_000);

        // Live `OnPacketItemPrice` update on index 412 without epoch bump must be reflected immediately.
        raw[412 * ITEMLIST_ENTRY_BYTES + 128..412 * ITEMLIST_ENTRY_BYTES + 132]
            .copy_from_slice(&2_750_000i32.to_le_bytes());
        let p412_b = unsafe { with_cached_items(raw.as_ptr(), |it, _| it[412].price) };
        assert_eq!(p412_b, 2_750_000);

        // Loader mutation + `invalidate_table_cache()` rebuilds non-412/413 entries too.
        raw[100 * ITEMLIST_ENTRY_BYTES + 134..100 * ITEMLIST_ENTRY_BYTES + 136].copy_from_slice(&192i16.to_le_bytes());
        invalidate_table_cache();
        let pos2 = unsafe { with_cached_items(raw.as_ptr(), |_, soa| soa.meta[100].pos) };
        assert_eq!(pos2, 192);
    }
}
