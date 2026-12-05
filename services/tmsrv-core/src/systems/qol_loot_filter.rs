//! QoL Hub Drop Filter & NPC Auto-Sell (`MSG_QolLootFilter` / opcode `0x03F1`).
//!
//! Lets players filter mob drops by item category, equipment grade (`A`, `B`, `C`, `D`, `E`, `F`
//! from `EF_ITEMLEVEL = 1..=6`), and armor quality (`Normal`, `Místico`, `Arcano`, `Lendário`
//! from `entry.grade = 1..=4`). Blocked drops from normal mob kills (`process_common_drop_slot`)
//! are automatically converted into Gold using the canonical NPC sell formula (`item_sell.rs`),
//! while quest items, global event drops, boss/castle keys, and gold bars remain hard-protected.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::items::ability::get_item_ability;
use crate::items::stack::is_quest_stack_item;
use crate::packets::write_header;
use crate::systems::world_quest_state::{WorldQuestContext, WorldQuestSink};
use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};
use crate::tables::effects::{EF_ITEMLEVEL, EF_KEYID, EF_QUEST, EF_VOLATILE};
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

/// Equipment Grade bitmask (`EF_ITEMLEVEL`: `1=A .. 6=F`).
pub const LOOT_GRADE_A: u8 = 1 << 0;
pub const LOOT_GRADE_B: u8 = 1 << 1;
pub const LOOT_GRADE_C: u8 = 1 << 2;
pub const LOOT_GRADE_D: u8 = 1 << 3;
pub const LOOT_GRADE_E: u8 = 1 << 4;
pub const LOOT_GRADE_F: u8 = 1 << 5;
/// All 6 equipment grades (`A` through `F`) enabled.
pub const LOOT_GRADE_ALL: u8 = 0x3F;

/// Armor Quality bitmask (`entry.grade`: `1=Normal, 2=Mystic, 3=Arcane, 4=Legend`).
pub const LOOT_QUALITY_NORMAL: u8 = 1 << 0;
pub const LOOT_QUALITY_MYSTIC: u8 = 1 << 1;
pub const LOOT_QUALITY_ARCANE: u8 = 1 << 2;
pub const LOOT_QUALITY_LEGEND: u8 = 1 << 3;
/// All 4 quality variants enabled.
pub const LOOT_QUALITY_ALL: u8 = 0x0F;

/// Packet flag bit requesting session counter reset (`sold_count = 0`, `gold_earned = 0`).
pub const LOOT_FLAG_RESET_STATS: u8 = 1 << 0;

/// Maximum player inventory gold cap (`2,000,000,000`, matching `item_sell.rs`).
pub const LOOT_MAX_COIN_CAP: i64 = 2_000_000_000;

/// Per-player QoL Drop Filter & Auto-Sell runtime state stored on `UserSessionView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QolLootFilterState {
    pub enabled: bool,
    pub category_mask: u16,
    /// 6-bit bitmask for equipment grades `A..F` (`bit = 1` keeps, `bit = 0` auto-sells).
    pub grade_mask: u8,
    /// 4-bit bitmask for quality variants `Normal / Místico / Arcano / Lendário`.
    pub quality_mask: u8,
    pub sold_count: u32,
    pub gold_earned: u32,
}

impl Default for QolLootFilterState {
    fn default() -> Self {
        Self {
            enabled: false,
            category_mask: LOOT_CAT_ALL,
            grade_mask: LOOT_GRADE_ALL,
            quality_mask: LOOT_QUALITY_ALL,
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

    /// Returns `true` for equipment categories governed by `grade_mask` and `quality_mask`.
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
    pub grade_mask: u8,
    pub quality_mask: u8,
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
            grade_mask: raw[13],
            quality_mask: raw[14],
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
    buf[13] = state.grade_mask & LOOT_GRADE_ALL;
    buf[14] = state.quality_mask & LOOT_QUALITY_ALL;
    buf[15] = 0;
    buf[16..18].copy_from_slice(&(state.category_mask & LOOT_CAT_ALL).to_le_bytes());
    buf[18..20].copy_from_slice(&0u16.to_le_bytes());
    buf[20..24].copy_from_slice(&state.sold_count.to_le_bytes());
    buf[24..28].copy_from_slice(&state.gold_earned.to_le_bytes());
    buf
}

/// Maps `EF_ITEMLEVEL` (`1..=6` = `A..F`) to its `LOOT_GRADE_*` bit, or `None` if ungraded.
#[must_use]
pub fn equipment_grade_bit(item: &Item, item_list: &ItemList) -> Option<u8> {
    let il = get_item_ability(item, EF_ITEMLEVEL, item_list);
    if (1..=6).contains(&il) {
        Some(1u8 << (il - 1))
    } else {
        None
    }
}

/// Maps an item's quality variant (`Normal`, `Místico`, `Arcano`, `Lendário`) to its
/// `LOOT_QUALITY_*` bit, or `None` if the item does not belong to the Normal/Mystic/Arcane/Legend
/// variant family (weapons, accessories, Grade E standard sets, and Grade F/Ancient items).
#[must_use]
pub fn equipment_quality_bit(item: &Item, entry: &ItemListEntry, item_list: &ItemList) -> Option<u8> {
    let il = get_item_ability(item, EF_ITEMLEVEL, item_list);
    // Only armors of Grades A..D (EF_ITEMLEVEL 1..=4) have the Normal/Mystic/Arcane/Legend variants;
    // Grade E (EF_ITEMLEVEL 5) has no Mystic/Arcane variants (standard E sets carry grade=1, Legend E carries grade=4).
    if (1..=4).contains(&il) {
        match entry.grade {
            1 => Some(LOOT_QUALITY_NORMAL),
            2 => Some(LOOT_QUALITY_MYSTIC),
            3 => Some(LOOT_QUALITY_ARCANE),
            4 => Some(LOOT_QUALITY_LEGEND),
            _ => None,
        }
    } else if il == 5 && entry.grade == 4 {
        Some(LOOT_QUALITY_LEGEND)
    } else {
        None
    }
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

    // Hard protection for quest drops, keys, Divine Circle pieces, quest ores, Apprentice Emblem,
    // Sephirot/Immortality, global notice items, gold bars, and entrance scrolls.
    if is_quest_stack_item(idx)
        || matches!(
            idx,
            447..=479 | 490..=499 | 1753..=1774 | 4010 | 4011 | 4026..=4029 | 4080
        )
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

    if (filter.category_mask & cat.bit()) == 0 {
        return DropDecision::AutoSell {
            gold: compute_auto_sell_price(item, item_list),
        };
    }

    if cat.is_equipment() {
        if let Some(gbit) = equipment_grade_bit(item, item_list)
            && (filter.grade_mask & gbit) == 0
        {
            return DropDecision::AutoSell {
                gold: compute_auto_sell_price(item, item_list),
            };
        }
        if let Some(entry) = item_list.get(i32::from(item.index))
            && let Some(qbit) = equipment_quality_bit(item, entry, item_list)
            && (filter.quality_mask & qbit) == 0
        {
            return DropDecision::AutoSell {
                gold: compute_auto_sell_price(item, item_list),
            };
        }
    }

    DropDecision::Keep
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
    state.grade_mask = pkt.grade_mask & LOOT_GRADE_ALL;
    state.quality_mask = pkt.quality_mask & LOOT_QUALITY_ALL;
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
    use dbsrv_core::protocol::types::ItemEffect;

    fn build_test_item_list() -> ItemList {
        let mut csv = String::new();
        // 400: Healing Potion (pos=0, price=150, EF_VOLATILE=1)
        csv.push_str("400,Healing_Potion(S),53.0,0.0.0.0.0,0,150,0,0,0,EF_VOLATILE,1\n");
        // 412: Oriharukon Powder (pos=0, price=1000000, EF_VOLATILE=4)
        csv.push_str("412,Oriharukon_Powder,61.0,0.0.0.0.0,0,1000000,0,0,0,EF_VOLATILE,4\n");
        // 447: Divine Circle Piece (protected quest/craft item)
        csv.push_str("447,Divine_Circle_Piece,0.0,0.0.0.0.0,0,0,8192,0,0\n");
        // 451: First Gate Key (pos=0, price=0, EF_VOLATILE=3)
        csv.push_str("451,First_Gate_Key,0.0,0.0.0.0.0,0,0,0,0,0,EF_VOLATILE,3\n");
        // 501: Power Ring [A] (pos=256, price=40000, grade=0, EF_ITEMLEVEL=1)
        csv.push_str("501,Power_Ring,0.0,0.0.0.0.0,0,40000,256,0,0,EF_ITEMLEVEL,1\n");
        // 595: Power Earring [D] (pos=2048, price=60000, grade=0, EF_ITEMLEVEL=4)
        csv.push_str("595,Power_Earring,0.0,0.0.0.0.0,0,60000,2048,0,0,EF_ITEMLEVEL,4\n");
        // 777: Water Scroll (pos=0, price=300, EF_VOLATILE=21)
        csv.push_str("777,Water_Scroll,0.0,0.0.0.0.0,0,300,0,0,0,EF_VOLATILE,21\n");
        // 801: Club [A] (pos=64, price=10000, grade=0, EF_ITEMLEVEL=1)
        csv.push_str("801,Club,0.0,0.0.0.0.0,0,10000,64,0,0,EF_ITEMLEVEL,1\n");
        // 809: Dragon Hammer [D] (pos=64, price=40000, grade=0, EF_ITEMLEVEL=4)
        csv.push_str("809,Dragon_Hammer,0.0,0.0.0.0.0,0,40000,64,0,0,EF_ITEMLEVEL,4\n");
        // 811: Balmung Axe [E] (pos=64, price=80000, grade=0, EF_ITEMLEVEL=5)
        csv.push_str("811,Balmung_Axe,0.0,0.0.0.0.0,0,80000,64,0,0,EF_ITEMLEVEL,5\n");
        // 997: Heaven Of Shard [F] (pos=64, price=100000, grade=0, EF_ITEMLEVEL=6)
        csv.push_str("997,Heaven_Of_Shard,0.0,0.0.0.0.0,0,100000,64,0,0,EF_ITEMLEVEL,6\n");
        // 1191..1193 + 2183: Dwarfen Plate [D] Normal / Mystic / Arcane / Legend
        csv.push_str("1191,Dwarfen_Plate(Normal),0.0,0.0.0.0.0,0,32000,4,0,1,EF_ITEMLEVEL,4\n");
        csv.push_str("1192,Dwarfen_Plate(Mystic),0.0,0.0.0.0.0,0,32000,4,0,2,EF_ITEMLEVEL,4\n");
        csv.push_str("1193,Dwarfen_Plate(Arcane),0.0,0.0.0.0.0,0,32000,4,0,3,EF_ITEMLEVEL,4\n");
        csv.push_str("2183,Dwarfen_Plate(Legend),0.0,0.0.0.0.0,0,40000,4,0,4,EF_ITEMLEVEL,4\n");
        // 1510: Raven Helmet [E] (standard Grade E armor has grade=1 and no Mystic/Arcane variants)
        csv.push_str("1510,Raven_Helmet,0.0,0.0.0.0.0,0,60000,2,0,1,EF_ITEMLEVEL,5\n");
        // 2360: Pig Mount (pos=16384, price=30000)
        csv.push_str("2360,Pig,0.0,0.0.0.0.0,0,30000,16384,0,0\n");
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

    fn mk(idx: i16) -> Item {
        Item {
            index: idx,
            effects: [ItemEffect::default(); 3],
        }
    }

    #[test]
    fn wire_roundtrip_matches_28_byte_layout() {
        let state = QolLootFilterState {
            enabled: true,
            category_mask: LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_REFINE,
            grade_mask: LOOT_GRADE_D | LOOT_GRADE_E | LOOT_GRADE_F,
            quality_mask: LOOT_QUALITY_ARCANE | LOOT_QUALITY_LEGEND,
            sold_count: 123,
            gold_earned: 456_789,
        };
        let buf = encode_qol_loot_filter(7, 9999, &state);
        assert_eq!(buf.len(), 28);
        assert_eq!(u16::from_le_bytes([buf[0], buf[1]]), 28);
        assert_eq!(i16::from_le_bytes([buf[4], buf[5]]), MSG_QOL_LOOT_FILTER_OPCODE);
        let dec = MsgQolLootFilterWire::decode(&buf).expect("decode");
        assert_eq!(dec.enabled, 1);
        assert_eq!(dec.grade_mask, LOOT_GRADE_D | LOOT_GRADE_E | LOOT_GRADE_F);
        assert_eq!(dec.quality_mask, LOOT_QUALITY_ARCANE | LOOT_QUALITY_LEGEND);
        assert_eq!(dec.category_mask, LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_REFINE);
        assert_eq!(dec.sold_count, 123);
        assert_eq!(dec.gold_earned, 456_789);
    }

    #[test]
    fn classification_and_hard_protection() {
        let list = build_test_item_list();
        assert_eq!(
            classify_drop(&mk(801), &list),
            DropClass::Category(LootCategory::Weapons)
        );
        assert_eq!(
            classify_drop(&mk(1191), &list),
            DropClass::Category(LootCategory::Armor)
        );
        assert_eq!(
            classify_drop(&mk(501), &list),
            DropClass::Category(LootCategory::Accessories)
        );
        assert_eq!(
            classify_drop(&mk(400), &list),
            DropClass::Category(LootCategory::Potions)
        );
        assert_eq!(
            classify_drop(&mk(412), &list),
            DropClass::Category(LootCategory::Refine)
        );
        assert_eq!(
            classify_drop(&mk(2360), &list),
            DropClass::Category(LootCategory::Mounts)
        );
        assert_eq!(classify_drop(&mk(5502), &list), DropClass::Category(LootCategory::Misc));

        for &protected_idx in &[447i16, 451, 777, 4010, 4127] {
            assert_eq!(
                classify_drop(&mk(protected_idx), &list),
                DropClass::Protected,
                "item {protected_idx} must be protected"
            );
        }
        let mut quest_tagged = mk(801);
        quest_tagged.effects[0] = ItemEffect {
            effect: EF_QUEST,
            value: 1,
        };
        assert_eq!(classify_drop(&quest_tagged, &list), DropClass::Protected);
    }

    #[test]
    fn canonical_npc_sell_price_matches_item_sell() {
        let list = build_test_item_list();
        assert_eq!(compute_auto_sell_price(&mk(400), &list), 0);
        assert_eq!(compute_auto_sell_price(&mk(801), &list), 2_500);
        assert_eq!(compute_auto_sell_price(&mk(1191), &list), 5_333);
        assert_eq!(compute_auto_sell_price(&mk(997), &list), 12_500);
    }

    #[test]
    fn grade_and_quality_filtering_matches_wyd_tiers() {
        let list = build_test_item_list();

        // Filter disabled -> everything kept.
        assert_eq!(
            evaluate_drop(&QolLootFilterState::default(), &mk(801), &list),
            DropDecision::Keep
        );

        // Keep Grades D, E, F and only Arcane + Legend qualities for A..D armors.
        let filter = QolLootFilterState {
            enabled: true,
            category_mask: LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_ACCESSORIES | LOOT_CAT_REFINE,
            grade_mask: LOOT_GRADE_D | LOOT_GRADE_E | LOOT_GRADE_F,
            quality_mask: LOOT_QUALITY_ARCANE | LOOT_QUALITY_LEGEND,
            ..Default::default()
        };

        // Grade A weapon and Grade A ring -> AutoSell!
        assert_eq!(
            evaluate_drop(&filter, &mk(801), &list),
            DropDecision::AutoSell { gold: 2_500 }
        );
        assert_eq!(
            evaluate_drop(&filter, &mk(501), &list),
            DropDecision::AutoSell { gold: 6_666 }
        );

        // Grade D/E/F weapons and Grade D earring -> Keep (weapons/accessories have no Mystic/Arcane tier).
        assert_eq!(evaluate_drop(&filter, &mk(809), &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&filter, &mk(811), &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&filter, &mk(997), &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&filter, &mk(595), &list), DropDecision::Keep);

        // Grade D Armor: Normal & Mystic -> AutoSell; Arcane & Legend -> Keep!
        assert_eq!(
            evaluate_drop(&filter, &mk(1191), &list),
            DropDecision::AutoSell { gold: 5_333 }
        );
        assert_eq!(
            evaluate_drop(&filter, &mk(1192), &list),
            DropDecision::AutoSell { gold: 5_333 }
        );
        assert_eq!(evaluate_drop(&filter, &mk(1193), &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&filter, &mk(2183), &list), DropDecision::Keep);

        // Grade E standard armor (Raven_Helmet, grade=1, no Mystic/Arcane variants) -> Keep because Grade E is enabled!
        assert_eq!(evaluate_drop(&filter, &mk(1510), &list), DropDecision::Keep);

        // Turning off Grade E sells Grade E armor and Grade E weapon cleanly.
        let only_f = QolLootFilterState {
            grade_mask: LOOT_GRADE_F,
            ..filter
        };
        assert_eq!(
            evaluate_drop(&only_f, &mk(1510), &list),
            DropDecision::AutoSell { gold: 7_500 }
        );
        assert_eq!(
            evaluate_drop(&only_f, &mk(811), &list),
            DropDecision::AutoSell { gold: 10_000 }
        );
        assert_eq!(evaluate_drop(&only_f, &mk(997), &list), DropDecision::Keep);

        // Protected quest / gold bar items are never filtered even if all masks are 0.
        let block_all = QolLootFilterState {
            enabled: true,
            category_mask: 0,
            grade_mask: 0,
            quality_mask: 0,
            ..Default::default()
        };
        assert_eq!(evaluate_drop(&block_all, &mk(447), &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&block_all, &mk(4010), &list), DropDecision::Keep);
        assert_eq!(evaluate_drop(&block_all, &mk(4127), &list), DropDecision::Keep);
    }
}
