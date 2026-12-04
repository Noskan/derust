//! QoL Hub Drop Filter & NPC Auto-Sell (`MSG_QolLootFilter` / opcode `0x03F1`).
//!
//! Lets players toggle drop categories and equipment quality thresholds inside the QoL Hub.
//! Blocked drops from normal mob kills (`process_common_drop_slot`) are automatically converted
//! into Gold using the canonical NPC sell formula (`item_sell.rs`) without taking inventory space,
//! while quest items, global event drops, boss/castle keys, and gold bars remain hard-protected.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::items::ability::get_item_ability;
use crate::items::sanc::get_item_sanc;
use crate::items::stack::is_quest_stack_item;
use crate::packets::write_header;
use crate::systems::world_quest_state::{WorldQuestContext, WorldQuestSink};
use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};
use crate::tables::effects::{
    EF_AMOUNT, EF_HOUR, EF_HWORDINDEX, EF_ITEMLEVEL, EF_KEYID, EF_LWORDINDEX, EF_MIN, EF_QUEST, EF_SANC, EF_UNIQUE,
    EF_VOLATILE, EF_WDAY, EF_WMONTH, EF_YEAR,
};
use crate::tables::item_list::{ItemList, ItemListEntry};
use crate::tables::{MAX_ITEMLIST, MAX_USER, USER_PLAY};

/// Bidirectional wire opcode `_MSG_QolLootFilter = 241 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME` (`0x03F1`).
pub const MSG_QOL_LOOT_FILTER_OPCODE: i16 = 241 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;

/// Fixed wire size of `MSG_QolLootFilter` (`28` bytes, verified in `ProtocolLayoutCheck.cpp`).
pub const MSG_QOL_LOOT_FILTER_SIZE: usize = 28;

/// Bitmask bit for Weapons & Shields (`pos & 0x00C0`).
pub const LOOT_CAT_WEAPONS: u16 = 1 << 0;
/// Bitmask bit for Armor pieces (`pos & 0x003E`).
pub const LOOT_CAT_ARMOR: u16 = 1 << 1;
/// Bitmask bit for Accessories, Orbs, Rings, Amulets, Capes (`pos & 0xBF00`).
pub const LOOT_CAT_ACCESSORIES: u16 = 1 << 2;
/// Bitmask bit for Potions & Mount Feed (`EF_VOLATILE` in `1, 6, 15`).
pub const LOOT_CAT_POTIONS: u16 = 1 << 3;
/// Bitmask bit for Refine Powders, Scraps, Gems & Ores.
pub const LOOT_CAT_REFINE: u16 = 1 << 4;
/// Bitmask bit for Mounts, Eggs, Amagos & Mount Potions.
pub const LOOT_CAT_MOUNTS: u16 = 1 << 5;
/// Bitmask bit for Skill Books, Scrolls & Misc non-protected drops.
pub const LOOT_CAT_MISC: u16 = 1 << 6;
/// Valid 7-bit mask with all categories enabled (collect everything).
pub const LOOT_CAT_ALL: u16 = 0x007F;

/// Equipment quality rule: collect all enabled equipment.
pub const EQUIP_QUALITY_ALL: u8 = 0;
/// Equipment quality rule: keep equipment only when it has a real drop bonus or refinement `+1+` (or is rare).
pub const EQUIP_QUALITY_WITH_BONUS: u8 = 1;
/// Equipment quality rule: keep equipment only when it qualifies as rare (`EF_ITEMLEVEL >= 5`, `grade >= 4`, or `+7+`).
pub const EQUIP_QUALITY_RARE_ONLY: u8 = 2;

/// Packet flag bit requesting session counter reset (`sold_count = 0`, `gold_earned = 0`).
pub const LOOT_FLAG_RESET_STATS: u8 = 1 << 0;

/// Maximum player inventory gold cap (`2,000,000,000`, matching `item_sell.rs`).
pub const LOOT_MAX_COIN_CAP: i64 = 2_000_000_000;

/// Per-player QoL Drop Filter & Auto-Sell runtime state stored on `UserSessionView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QolLootFilterState {
    pub enabled: bool,
    pub category_mask: u16,
    pub equip_quality: u8,
    pub protect_rare: bool,
    pub sold_count: u32,
    pub gold_earned: u32,
}

impl Default for QolLootFilterState {
    fn default() -> Self {
        Self {
            enabled: false,
            category_mask: LOOT_CAT_ALL,
            equip_quality: EQUIP_QUALITY_ALL,
            protect_rare: true,
            sold_count: 0,
            gold_earned: 0,
        }
    }
}

/// Logical drop category mapped to `QolLootFilterState::category_mask`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootCategory {
    Weapons,
    Armor,
    Accessories,
    Potions,
    Refine,
    Mounts,
    Misc,
}

impl LootCategory {
    /// Returns the bitmask bit for this category.
    #[must_use]
    pub const fn bit(self) -> u16 {
        match self {
            Self::Weapons => LOOT_CAT_WEAPONS,
            Self::Armor => LOOT_CAT_ARMOR,
            Self::Accessories => LOOT_CAT_ACCESSORIES,
            Self::Potions => LOOT_CAT_POTIONS,
            Self::Refine => LOOT_CAT_REFINE,
            Self::Mounts => LOOT_CAT_MOUNTS,
            Self::Misc => LOOT_CAT_MISC,
        }
    }

    /// Returns `true` for equipment categories governed by `equip_quality` and `protect_rare`.
    #[must_use]
    pub const fn is_equipment(self) -> bool {
        matches!(self, Self::Weapons | Self::Armor | Self::Accessories)
    }
}

/// Classification result for a mob drop candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropClass {
    /// Hard-protected item (quests, keys, gold bars, event/entrance scrolls) — never filtered.
    Protected,
    /// Filterable category governed by player toggles.
    Category(LootCategory),
}

/// Authoritative server decision for a normal mob drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropDecision {
    /// Deliver item normally into player carry inventory.
    Keep,
    /// Skip inventory insertion and award `gold` (canonical NPC sell value, `0` for unsellable items).
    AutoSell { gold: i32 },
}

/// Decoded `MSG_QolLootFilter` (`28` bytes) wire payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgQolLootFilterWire {
    pub enabled: u8,
    pub equip_quality: u8,
    pub protect_rare: u8,
    pub flags: u8,
    pub category_mask: u16,
    pub sold_count: u32,
    pub gold_earned: u32,
}

impl MsgQolLootFilterWire {
    /// Decodes a `28`-byte `MSG_QolLootFilter` packet.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_QOL_LOOT_FILTER_SIZE {
            return None;
        }
        Some(Self {
            enabled: raw[12],
            equip_quality: raw[13],
            protect_rare: raw[14],
            flags: raw[15],
            category_mask: u16::from_le_bytes([raw[16], raw[17]]),
            sold_count: u32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]),
            gold_earned: u32::from_le_bytes([raw[24], raw[25], raw[26], raw[27]]),
        })
    }
}

/// Encodes `state` as a `28`-byte `MSG_QolLootFilter` wire packet for `conn`.
#[must_use]
pub fn encode_qol_loot_filter(conn: usize, tick: u32, state: &QolLootFilterState) -> [u8; MSG_QOL_LOOT_FILTER_SIZE] {
    let mut buf = [0u8; MSG_QOL_LOOT_FILTER_SIZE];
    write_header(
        &mut buf,
        MSG_QOL_LOOT_FILTER_SIZE as u16,
        MSG_QOL_LOOT_FILTER_OPCODE,
        conn as i16,
        tick,
    );
    buf[12] = u8::from(state.enabled);
    buf[13] = state.equip_quality.min(EQUIP_QUALITY_RARE_ONLY);
    buf[14] = u8::from(state.protect_rare);
    buf[15] = 0;
    buf[16..18].copy_from_slice(&(state.category_mask & LOOT_CAT_ALL).to_le_bytes());
    buf[18..20].copy_from_slice(&0u16.to_le_bytes());
    buf[20..24].copy_from_slice(&state.sold_count.to_le_bytes());
    buf[24..28].copy_from_slice(&state.gold_earned.to_le_bytes());
    buf
}

/// Returns `true` if `item` carries a real rolled drop bonus or refinement `+1+`.
///
/// Ignores dummy `EF_UNIQUE (59)` random seeds written by `set_item_bonus`, stack counts,
/// quest markers, index bytes, and expiration timestamps.
#[must_use]
pub fn has_real_bonus(item: &Item) -> bool {
    if get_item_sanc(item) > 0 {
        return true;
    }
    for ef in &item.effects {
        let code = ef.effect;
        if code == 0
            || code == EF_UNIQUE
            || code == EF_AMOUNT
            || code == EF_QUEST
            || code == EF_HWORDINDEX
            || code == EF_LWORDINDEX
            || code == EF_SANC
            || matches!(code, EF_WDAY | EF_HOUR | EF_MIN | EF_YEAR | EF_WMONTH)
        {
            continue;
        }
        if ef.value > 0 {
            return true;
        }
    }
    false
}

/// Returns `true` for high-tier / Arch / Ancient / Legend / `+7+` equipment.
#[must_use]
pub fn is_rare_equipment(item: &Item, entry: &ItemListEntry, item_list: &ItemList) -> bool {
    if entry.grade >= 4 || get_item_sanc(item) >= 7 {
        return true;
    }
    get_item_ability(item, EF_ITEMLEVEL, item_list) >= 5
}

/// Classifies a mob drop item into either hard-protected or a toggleable [`LootCategory`].
#[must_use]
pub fn classify_drop(item: &Item, item_list: &ItemList) -> DropClass {
    let idx = item.index;
    if idx <= 0 || (idx as usize) >= MAX_ITEMLIST {
        return DropClass::Protected;
    }
    let Some(entry) = item_list.get(i32::from(idx)) else {
        return DropClass::Protected;
    };

    // Hard protection for quest drops, keys, gold bars, Sephirot/Immortality, and entrance scrolls.
    if is_quest_stack_item(idx)
        || matches!(idx, 451..=479 | 490..=499 | 1760..=1774 | 4010 | 4011 | 4026..=4029)
        || item.effects.iter().any(|ef| ef.effect == EF_QUEST)
        || get_item_ability(item, EF_KEYID, item_list) != 0
    {
        return DropClass::Protected;
    }

    let vol = get_item_ability(item, EF_VOLATILE, item_list);
    if matches!(vol, 2 | 3 | 21 | 131..=139 | 185 | 191) {
        return DropClass::Protected;
    }

    let pos_u16 = entry.pos as u16;
    if (pos_u16 & (0x0040 | 0x0080)) != 0 {
        return DropClass::Category(LootCategory::Weapons);
    }
    if (pos_u16 & (0x0002 | 0x0004 | 0x0008 | 0x0010 | 0x0020)) != 0 {
        return DropClass::Category(LootCategory::Armor);
    }
    if (pos_u16 & 0x4000) != 0 {
        return DropClass::Category(LootCategory::Mounts);
    }
    if (pos_u16 & (0x0100 | 0x0200 | 0x0400 | 0x0800 | 0x1000 | 0x2000 | 0x8000)) != 0 {
        return DropClass::Category(LootCategory::Accessories);
    }

    // Non-equipment items (`pos == 0` or `pos == 1`).
    if matches!(idx, 2300..=2419) || matches!(vol, 93 | 94) {
        return DropClass::Category(LootCategory::Mounts);
    }
    if matches!(vol, 1 | 6 | 15) {
        return DropClass::Category(LootCategory::Potions);
    }
    if matches!(
        idx,
        412 | 413 | 419 | 420 | 697 | 2441..=2444 | 3318 | 3324..=3326 | 4131..=4141
    ) || matches!(vol, 4 | 5 | 9 | 186 | 190 | 235 | 242)
    {
        return DropClass::Category(LootCategory::Refine);
    }

    DropClass::Category(LootCategory::Misc)
}

/// Computes the canonical WYD NPC sell value for `item` (matching `item_sell.rs:159-177`).
///
/// Potions (`EF_VOLATILE == 1`) and zero-price items cannot be sold to NPCs and yield `0` gold.
#[must_use]
pub fn compute_auto_sell_price(item: &Item, item_list: &ItemList) -> i32 {
    if item.index <= 0 || (item.index as usize) >= MAX_ITEMLIST {
        return 0;
    }
    if get_item_ability(item, EF_VOLATILE, item_list) == 1 {
        return 0;
    }
    let base_price = item_list
        .get(i32::from(item.index))
        .map_or(0i64, |e| i64::from(e.price));
    if base_price <= 0 {
        return 0;
    }
    let mut s_price = base_price / 4;
    if s_price <= 10_000 {
        if s_price > 5_000 {
            s_price = (2 * s_price) / 3;
        }
    } else {
        s_price /= 2;
    }
    s_price.clamp(0, i64::from(i32::MAX)) as i32
}

/// Evaluates whether a mob drop should enter `conn`'s carry inventory or be auto-sold.
#[must_use]
pub fn evaluate_drop(filter: &QolLootFilterState, item: &Item, item_list: &ItemList) -> DropDecision {
    if !filter.enabled {
        return DropDecision::Keep;
    }
    let DropClass::Category(cat) = classify_drop(item, item_list) else {
        return DropDecision::Keep;
    };

    if cat.is_equipment() {
        let Some(entry) = item_list.get(i32::from(item.index)) else {
            return DropDecision::Keep;
        };
        let rare = is_rare_equipment(item, entry, item_list);
        if filter.protect_rare && rare {
            return DropDecision::Keep;
        }
        if (filter.category_mask & cat.bit()) == 0 {
            return DropDecision::AutoSell {
                gold: compute_auto_sell_price(item, item_list),
            };
        }
        let keep = match filter.equip_quality {
            EQUIP_QUALITY_WITH_BONUS => rare || has_real_bonus(item),
            EQUIP_QUALITY_RARE_ONLY => rare,
            _ => true,
        };
        if keep {
            DropDecision::Keep
        } else {
            DropDecision::AutoSell {
                gold: compute_auto_sell_price(item, item_list),
            }
        }
    } else if (filter.category_mask & cat.bit()) != 0 {
        DropDecision::Keep
    } else {
        DropDecision::AutoSell {
            gold: compute_auto_sell_price(item, item_list),
        }
    }
}

/// Handles a client `MSG_QolLootFilter` (`0x03F1`) update request and echoes back authoritative state.
pub fn exec_msg_qol_loot_filter(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        return;
    }
    let Some(pkt) = MsgQolLootFilterWire::decode(raw) else {
        return;
    };

    let state = &mut ctx.sess.world.users[conn].loot_filter;
    state.enabled = pkt.enabled != 0;
    state.category_mask = pkt.category_mask & LOOT_CAT_ALL;
    state.equip_quality = pkt.equip_quality.min(EQUIP_QUALITY_RARE_ONLY);
    state.protect_rare = pkt.protect_rare != 0;
    if (pkt.flags & LOOT_FLAG_RESET_STATS) != 0 {
        state.sold_count = 0;
        state.gold_earned = 0;
    }

    let snapshot = *state;
    let tick = ctx.sess.world.state.current_time;
    let reply = encode_qol_loot_filter(conn, tick, &snapshot);
    let _ = DispatchSink::send_message(sink, conn, &reply, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::effects::{EF_AC, EF_DAMAGE};
    use dbsrv_core::protocol::types::ItemEffect;

    fn build_test_item_list() -> ItemList {
        let mut csv = String::new();
        // 400: Healing Potion (pos=0, price=150, EF_VOLATILE=1)
        csv.push_str("400,Healing_Potion(S),53.0,0.0.0.0.0,0,150,0,0,0,EF_VOLATILE,1\n");
        // 412: Oriharukon Powder (pos=0, price=1000000, EF_VOLATILE=4)
        csv.push_str("412,Oriharukon_Powder,61.0,0.0.0.0.0,0,1000000,0,0,0,EF_VOLATILE,4\n");
        // 451: First Gate Key (pos=0, price=0, EF_VOLATILE=3)
        csv.push_str("451,First_Gate_Key,0.0,0.0.0.0.0,0,0,0,0,0,EF_VOLATILE,3\n");
        // 501: Power Ring (pos=256, price=40000, grade=0, EF_ITEMLEVEL=1)
        csv.push_str("501,Power_Ring,0.0,0.0.0.0.0,0,40000,256,0,0,EF_ITEMLEVEL,1\n");
        // 701: Normal Sword (pos=64, price=10000, grade=0, EF_ITEMLEVEL=2)
        csv.push_str("701,Normal_Sword,0.0,0.0.0.0.0,0,10000,64,0,0,EF_ITEMLEVEL,2\n");
        // 777: Water Scroll (pos=0, price=300, EF_VOLATILE=21)
        csv.push_str("777,Water_Scroll,0.0,0.0.0.0.0,0,300,0,0,0,EF_VOLATILE,21\n");
        // 997: Arch Sword (pos=64, price=100000, grade=0, EF_ITEMLEVEL=6)
        csv.push_str("997,Heaven_Of_Shard,0.0,0.0.0.0.0,0,100000,64,0,0,EF_ITEMLEVEL,6\n");
        // 1101: Leather Armor (pos=4, price=32000, grade=1, EF_ITEMLEVEL=1)
        csv.push_str("1101,Leather_Armor,0.0,0.0.0.0.0,0,32000,4,0,1,EF_ITEMLEVEL,1\n");
        // 2360: Pig Mount (pos=16384, price=30000)
        csv.push_str("2360,Pig,0.0,0.0.0.0.0,0,30000,16384,0,0\n");
        // 2451: Ancient Weapon (pos=192, price=80000, grade=5)
        csv.push_str("2451,Club_(Ancient),0.0,0.0.0.0.0,0,80000,192,0,5\n");
        // 4010: Gold Bar 100M (pos=0, price=5000, EF_VOLATILE=185)
        csv.push_str("4010,Silver_Wyden,0.0,0.0.0.0.0,0,5000,0,0,0,EF_VOLATILE,185\n");
        // 4127: Locked Seal (quest stack item)
        csv.push_str("4127,Locked_Seal,0.0,0.0.0.0.0,0,7000,0,0,0\n");
        // 5502: Skill Book (pos=0, price=10000, EF_VOLATILE=32)
        csv.push_str("5502,Blaze_Book,0.0,0.0.0.0.0,0,10000,0,0,0,EF_VOLATILE,32\n");

        let mut list = ItemList::new();
        let eff_tbl = crate::tables::effects::EffectTable::parse_header(
            "#define EF_VOLATILE 38\n#define EF_ITEMLEVEL 87\n#define EF_KEYID 39\n",
        );
        list.apply_csv(&csv, &eff_tbl);
        list
    }

    fn mk(idx: i16, e0: (u8, u8), e1: (u8, u8), e2: (u8, u8)) -> Item {
        Item {
            index: idx,
            effects: [
                ItemEffect {
                    effect: e0.0,
                    value: e0.1,
                },
                ItemEffect {
                    effect: e1.0,
                    value: e1.1,
                },
                ItemEffect {
                    effect: e2.0,
                    value: e2.1,
                },
            ],
        }
    }

    #[test]
    fn wire_roundtrip_matches_28_byte_layout() {
        let state = QolLootFilterState {
            enabled: true,
            category_mask: LOOT_CAT_REFINE | LOOT_CAT_MOUNTS,
            equip_quality: EQUIP_QUALITY_WITH_BONUS,
            protect_rare: true,
            sold_count: 123,
            gold_earned: 456_789,
        };
        let buf = encode_qol_loot_filter(7, 9999, &state);
        assert_eq!(buf.len(), 28);
        assert_eq!(u16::from_le_bytes([buf[0], buf[1]]), 28);
        assert_eq!(i16::from_le_bytes([buf[4], buf[5]]), MSG_QOL_LOOT_FILTER_OPCODE);
        let dec = MsgQolLootFilterWire::decode(&buf).expect("decode");
        assert_eq!(dec.enabled, 1);
        assert_eq!(dec.equip_quality, EQUIP_QUALITY_WITH_BONUS);
        assert_eq!(dec.protect_rare, 1);
        assert_eq!(dec.category_mask, LOOT_CAT_REFINE | LOOT_CAT_MOUNTS);
        assert_eq!(dec.sold_count, 123);
        assert_eq!(dec.gold_earned, 456_789);
    }

    #[test]
    fn classification_and_hard_protection() {
        let list = build_test_item_list();
        assert_eq!(
            classify_drop(&mk(701, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Weapons)
        );
        assert_eq!(
            classify_drop(&mk(1101, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Armor)
        );
        assert_eq!(
            classify_drop(&mk(501, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Accessories)
        );
        assert_eq!(
            classify_drop(&mk(400, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Potions)
        );
        assert_eq!(
            classify_drop(&mk(412, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Refine)
        );
        assert_eq!(
            classify_drop(&mk(2360, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Mounts)
        );
        assert_eq!(
            classify_drop(&mk(5502, (0, 0), (0, 0), (0, 0)), &list),
            DropClass::Category(LootCategory::Misc)
        );

        // Quests, keys, water scroll, gold bars must ALWAYS be hard-protected.
        for &protected_idx in &[451i16, 777, 4010, 4127] {
            assert_eq!(
                classify_drop(&mk(protected_idx, (0, 0), (0, 0), (0, 0)), &list),
                DropClass::Protected,
                "item {protected_idx} must be protected"
            );
        }
        // Any item tagged with EF_QUEST is also protected.
        assert_eq!(
            classify_drop(&mk(701, (EF_QUEST, 1), (0, 0), (0, 0)), &list),
            DropClass::Protected
        );
    }

    #[test]
    fn bonus_detection_ignores_dummy_unique_seed() {
        let dummy = mk(701, (EF_SANC, 0), (EF_UNIQUE, 42), (EF_UNIQUE, 77));
        assert!(!has_real_bonus(&dummy));

        let with_dmg = mk(701, (EF_SANC, 0), (EF_DAMAGE, 24), (EF_UNIQUE, 12));
        assert!(has_real_bonus(&with_dmg));

        let refined = mk(701, (EF_SANC, 3), (EF_UNIQUE, 1), (EF_UNIQUE, 2));
        assert!(has_real_bonus(&refined));
    }

    #[test]
    fn canonical_npc_sell_price_matches_item_sell() {
        let list = build_test_item_list();
        // Potion (EF_VOLATILE=1) -> 0 gold
        assert_eq!(compute_auto_sell_price(&mk(400, (0, 0), (0, 0), (0, 0)), &list), 0);
        // base 10_000 -> /4 = 2_500 (<= 5_000 -> unchanged)
        assert_eq!(compute_auto_sell_price(&mk(701, (0, 0), (0, 0), (0, 0)), &list), 2_500);
        // base 32_000 -> /4 = 8_000 (in 5001..=10000 -> 2/3 = 5_333)
        assert_eq!(compute_auto_sell_price(&mk(1101, (0, 0), (0, 0), (0, 0)), &list), 5_333);
        // base 100_000 -> /4 = 25_000 (> 10_000 -> /2 = 12_500)
        assert_eq!(compute_auto_sell_price(&mk(997, (0, 0), (0, 0), (0, 0)), &list), 12_500);
    }

    #[test]
    fn evaluate_drop_quality_and_rare_protection() {
        let list = build_test_item_list();
        let plain_sword = mk(701, (EF_SANC, 0), (EF_UNIQUE, 9), (EF_UNIQUE, 4));
        let bonus_sword = mk(701, (EF_SANC, 0), (EF_DAMAGE, 30), (EF_UNIQUE, 4));
        let arch_sword = mk(997, (EF_SANC, 0), (EF_UNIQUE, 1), (EF_UNIQUE, 2));
        let anct_club = mk(2451, (EF_SANC, 0), (EF_UNIQUE, 1), (EF_UNIQUE, 2));
        let plus7_armor = mk(1101, (EF_SANC, 7), (EF_AC, 20), (0, 0));

        // Filter disabled -> everything kept.
        let disabled = QolLootFilterState::default();
        assert_eq!(evaluate_drop(&disabled, &plain_sword, &list), DropDecision::Keep);

        // WithBonus keeps bonus_sword and auto-sells plain_sword.
        let with_bonus = QolLootFilterState {
            enabled: true,
            category_mask: LOOT_CAT_ALL,
            equip_quality: EQUIP_QUALITY_WITH_BONUS,
            protect_rare: true,
            ..Default::default()
        };
        assert_eq!(
            evaluate_drop(&with_bonus, &plain_sword, &list),
            DropDecision::AutoSell { gold: 2_500 }
        );
        assert_eq!(evaluate_drop(&with_bonus, &bonus_sword, &list), DropDecision::Keep);

        // Weapons & Armor disabled, but protect_rare=true saves Arch/Ancient/+7 items!
        let farm_clean = QolLootFilterState {
            enabled: true,
            category_mask: LOOT_CAT_REFINE | LOOT_CAT_MOUNTS,
            equip_quality: EQUIP_QUALITY_RARE_ONLY,
            protect_rare: true,
            ..Default::default()
        };
        assert_eq!(
            evaluate_drop(&farm_clean, &bonus_sword, &list),
            DropDecision::AutoSell { gold: 2_500 }
        );
        assert_eq!(evaluate_drop(&farm_clean, &arch_sword, &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&farm_clean, &anct_club, &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&farm_clean, &plus7_armor, &list), DropDecision::Keep);

        // With protect_rare=false and Weapons off, even Arch sword is auto-sold.
        let no_protect = QolLootFilterState {
            protect_rare: false,
            ..farm_clean
        };
        assert_eq!(
            evaluate_drop(&no_protect, &arch_sword, &list),
            DropDecision::AutoSell { gold: 12_500 }
        );

        // Protected quest/gold items are NEVER filtered even when category_mask=0 and protect_rare=false.
        let block_all = QolLootFilterState {
            enabled: true,
            category_mask: 0,
            equip_quality: EQUIP_QUALITY_RARE_ONLY,
            protect_rare: false,
            ..Default::default()
        };
        assert_eq!(
            evaluate_drop(&block_all, &mk(4010, (0, 0), (0, 0), (0, 0)), &list),
            DropDecision::Keep
        );
        assert_eq!(
            evaluate_drop(&block_all, &mk(4127, (0, 0), (0, 0), (0, 0)), &list),
            DropDecision::Keep
        );
    }
}
