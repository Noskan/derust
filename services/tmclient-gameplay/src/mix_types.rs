//! Domain types and safe binary codecs for `Mixlist.bin` and `CItemMix` sessions.
//!
//! Mirrors the Win32 layout verified by `ProtocolLayoutCheck.cpp`:
//! - `200` [`MixResultRecipe`] records of `2,664` bytes (`0..532,800`).
//! - `200` [`MixNeedRule`] records of `64` bytes (`532,800..545,600`).
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::MIXLIST_EXPECTED_BYTES;
//! use tmclient_gameplay::mix_types::{CombinePacket, decode_mixlist_bytes};
//!
//! let raw = vec![0u8; MIXLIST_EXPECTED_BYTES];
//! let (recipes, needs) = decode_mixlist_bytes(&raw).expect("valid Mixlist size");
//! assert_eq!(recipes.len(), 200);
//! assert_eq!(needs.len(), 200);
//!
//! let pkt = CombinePacket::new(777);
//! assert_eq!(pkt.carry_pos, [-1; 8]);
//! assert_eq!(pkt.to_le_bytes().len(), 84);
//! ```

use tmclient_common::types::{
    Item, MAX_MIX_NEED, MAX_MIX_RESULT, MIX_NEED_RECORD_BYTES, MIX_RESULT_RECORD_BYTES, MIXLIST_EXPECTED_BYTES,
};

/// Number of result slots displayed on the item composition panel (`24`).
pub const MIX_RESULT_SLOTS: usize = 24;
/// Number of ingredient slots in a composition recipe (`8`).
pub const MIX_NEED_SLOTS: usize = 8;
/// Number of carry inventory pages (`4`).
pub const INV_PAGES: usize = 4;
/// Number of rows per inventory page (`3`).
pub const INV_ROWS: usize = 3;
/// Number of columns per inventory page (`5`).
pub const INV_COLS: usize = 5;
/// Total visible carry cells (`4 * 3 * 5 = 60`).
pub const INV_TOTAL_CELLS: usize = INV_PAGES * INV_ROWS * INV_COLS;
/// Byte size of serialized `MSG_CombineItem` (`84` bytes).
pub const MSG_COMBINE_ITEM_BYTES: usize = 84;

/// Default ARGB color of unselected inventory items (`0xFFFF_FFFF`).
pub const COLOR_INV_NORMAL: u32 = 0xFFFF_FFFF;
/// Highlight ARGB color applied to inventory items bound into `CItemMix` (`0xFFFF_0000`).
pub const COLOR_INV_SELECTED: u32 = 0xFFFF_0000;
/// Unsatisfied ingredient label ARGB color (`0xFFAA_0000`).
pub const COLOR_TEXT_MISSING: u32 = 0xFFAA_0000;
/// Satisfied ingredient label ARGB color (`0xFFFF_FFFF`).
pub const COLOR_TEXT_READY: u32 = 0xFFFF_FFFF;

/// Legacy 4-byte bonus effect inside `STRUCT_MYITEM` (`STRUCT_MYBONUSEFFECT`).
///
/// Unlike `STRUCT_BONUSEFFECT` (`u8` fields), `STRUCT_MYBONUSEFFECT` uses signed
/// `char` (`i8`) for `effect` and `value` plus a separate `i16` `s_value`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MyBonusEffect {
    /// Signed effect code (`cEffect`).
    pub effect: i8,
    /// Signed effect value (`cValue`).
    pub value: i8,
    /// Auxiliary 16-bit value (`sValue`).
    pub s_value: i16,
}

/// Legacy 14-byte recipe result item descriptor (`STRUCT_MYITEM`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MyItem {
    /// Item index (`sIndex`).
    pub index: i16,
    /// Three signed bonus effect descriptors (`stEffect[3]`).
    pub effects: [MyBonusEffect; 3],
}

impl MyItem {
    /// Converts the recipe's result item into an 8-byte runtime [`Item`], copying only
    /// `(cEffect, cValue)` so `s_value` never clobbers the 2-byte union (`MrItemMix.cpp:135-141`).
    #[inline]
    pub const fn to_runtime_item(self) -> Item {
        use tmclient_common::types::BonusEffect;
        Item {
            index: self.index,
            effects: [
                BonusEffect {
                    effect: self.effects[0].effect as u8,
                    value: self.effects[0].value as u8,
                },
                BonusEffect {
                    effect: self.effects[1].effect as u8,
                    value: self.effects[1].value as u8,
                },
                BonusEffect {
                    effect: self.effects[2].effect as u8,
                    value: self.effects[2].value as u8,
                },
            ],
        }
    }
}

/// Ingredient slot reference in a [`MixResultRecipe`] (`STRUCT_NEEDITEM`, 8 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NeedItemRef {
    /// `0` = direct `ItemList` ID, `1` = `MixNeedRule` index, `2` = submenu NPC head.
    pub access: i32,
    /// Target item ID, need-rule index, or submenu head (`dINDEX`).
    pub d_index: i32,
}

/// Recipe definition from `Mixlist.bin` (`STRUCT_RESULT_ITEMLIST`, 2,664 bytes on disk).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixResultRecipe {
    /// File slot index (`dIndex`, `+0`).
    pub d_index: i32,
    /// Crafting NPC head ID (`dNPCHead`, `+4`).
    pub npc_head: u32,
    /// Crafting NPC X coordinate (`pxy.X`, `+8`).
    pub npc_x: i32,
    /// Crafting NPC Y coordinate (`pxy.Y`, `+12`).
    pub npc_y: i32,
    /// Displayed result item (`stItemInfor`, `+16`).
    pub item_info: MyItem,
    /// Unused WYD Global header shorts (`sGlobal[2]`, `+30`).
    pub global_flags: [u16; 2],
    /// Outgoing combine packet opcode (`sMSG`, `+34`).
    pub msg_opcode: u16,
    /// Up to 8 ingredient references (`dNeedItemList[8]`, `+36`).
    pub need_list: [NeedItemRef; MIX_NEED_SLOTS],
    /// Gold cost required to combine (`dCost`, `+100`).
    pub cost: u32,
}

/// Class (`EF_TRANS = 112`) and equip-position (`nPos`) bounds on a [`MixNeedRule`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixOption {
    /// Accepted `[min, max]` values of `BASE_GetItemAbility(item, 112)` (`dClass[2]`).
    pub d_class: [u32; 2],
    /// Accepted `[min, max]` values of `g_pItemList[idx].nPos` (`dPOS[2]`).
    pub d_pos: [u32; 2],
}

/// Ingredient rule from `Mixlist.bin` (`STRUCT_NEED_ITEMLIST`, 64 bytes on disk).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixNeedRule {
    /// Unused index field (`dIndex`, `+0`).
    pub d_index: i32,
    /// Index into `g_pMessageStringTable` (`Textnum`, `+4`).
    pub text_num: i32,
    /// Required item count (`dVolume`, `+8`).
    pub volume: u32,
    /// Template item carrying required `sIndex` / `EF_SANC` / `EF_AMOUNT` (`stGridItem`, `+12`).
    pub grid_item: Item,
    /// Reserved 32-bit word (`dReserved`, `+20`).
    pub reserved: i32,
    /// Three `[low, high]` accepted item-ID intervals (`dListIndexArry[6]`, `+24`).
    pub list_index_arr: [u32; 6],
    /// Additional class/position constraints (`stOption`, `+48`).
    pub option: MixOption,
}

/// Active ingredient tracking entry (`STRUCT_REFER`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NeedRefer {
    /// Active item index or `MixNeedRule` index (`dindex`).
    pub d_index: u32,
    /// Matched item count currently bound from inventory (`dHavevolume`).
    pub have_volume: u32,
    /// `1` when `d_index` refers directly to `g_pItemList`, `0` when referring to `MixNeedRule`.
    pub item_list_refer: i32,
}

/// Safe representation of `MSG_CombineItem` (`84` bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombinePacket {
    /// Packet byte size (`Header.Size`).
    pub size: u16,
    /// Packet keyword (`Header.KeyWord`).
    pub keyword: u8,
    /// Packet checksum (`Header.CheckSum`).
    pub checksum: u8,
    /// Combine opcode (`Header.Type = sMSG`).
    pub msg_type: u16,
    /// Sender character ID (`Header.ID`).
    pub char_id: u16,
    /// Client timestamp (`Header.ClientTick`).
    pub client_tick: u32,
    /// Bound ingredient items (`Item[8]`).
    pub items: [Item; MIX_NEED_SLOTS],
    /// Carry slot indices `0..59`, or `-1` when unbound (`CarryPos[8]`).
    pub carry_pos: [i8; MIX_NEED_SLOTS],
}

impl Default for CombinePacket {
    fn default() -> Self {
        Self::new(0)
    }
}

impl CombinePacket {
    /// Creates a zeroed [`CombinePacket`] with `carry_pos = [-1; 8]` and `char_id`.
    #[inline]
    pub const fn new(char_id: u16) -> Self {
        Self {
            size: 0,
            keyword: 0,
            checksum: 0,
            msg_type: 0,
            char_id,
            client_tick: 0,
            items: [Item::empty(); MIX_NEED_SLOTS],
            carry_pos: [-1; MIX_NEED_SLOTS],
        }
    }

    /// Serializes this packet into its exact 84-byte little-endian wire layout.
    pub fn to_le_bytes(&self) -> [u8; MSG_COMBINE_ITEM_BYTES] {
        let mut out = [0u8; MSG_COMBINE_ITEM_BYTES];
        out[0..2].copy_from_slice(&self.size.to_le_bytes());
        out[2] = self.keyword;
        out[3] = self.checksum;
        out[4..6].copy_from_slice(&self.msg_type.to_le_bytes());
        out[6..8].copy_from_slice(&self.char_id.to_le_bytes());
        out[8..12].copy_from_slice(&self.client_tick.to_le_bytes());
        for (i, item) in self.items.iter().enumerate() {
            let base = 12 + i * 8;
            out[base..base + 8].copy_from_slice(&item.to_le_bytes());
        }
        for (i, &pos) in self.carry_pos.iter().enumerate() {
            out[76 + i] = pos as u8;
        }
        out
    }
}

#[inline]
fn read_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn read_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Decodes a WYD Global `Mixlist.bin` (`545,600` bytes) into `200` recipes and `200` need rules.
pub fn decode_mixlist_bytes(bytes: &[u8]) -> Option<(Vec<MixResultRecipe>, Vec<MixNeedRule>)> {
    if bytes.len() != MIXLIST_EXPECTED_BYTES {
        return None;
    }

    let mut recipes = Vec::with_capacity(MAX_MIX_RESULT);
    for i in 0..MAX_MIX_RESULT {
        let o = i * MIX_RESULT_RECORD_BYTES;
        let mut effects = [MyBonusEffect::default(); 3];
        for (k, slot) in effects.iter_mut().enumerate() {
            let eo = o + 18 + k * 4;
            *slot = MyBonusEffect {
                effect: bytes[eo] as i8,
                value: bytes[eo + 1] as i8,
                s_value: read_i16(bytes, eo + 2),
            };
        }
        let mut need_list = [NeedItemRef::default(); MIX_NEED_SLOTS];
        for (k, slot) in need_list.iter_mut().enumerate() {
            let no = o + 36 + k * 8;
            *slot = NeedItemRef {
                access: read_i32(bytes, no),
                d_index: read_i32(bytes, no + 4),
            };
        }
        recipes.push(MixResultRecipe {
            d_index: read_i32(bytes, o),
            npc_head: read_u32(bytes, o + 4),
            npc_x: read_i32(bytes, o + 8),
            npc_y: read_i32(bytes, o + 12),
            item_info: MyItem {
                index: read_i16(bytes, o + 16),
                effects,
            },
            global_flags: [read_u16(bytes, o + 30), read_u16(bytes, o + 32)],
            msg_opcode: read_u16(bytes, o + 34),
            need_list,
            cost: read_u32(bytes, o + 100),
        });
    }

    let need_base = MAX_MIX_RESULT * MIX_RESULT_RECORD_BYTES;
    let mut needs = Vec::with_capacity(MAX_MIX_NEED);
    for i in 0..MAX_MIX_NEED {
        let o = need_base + i * MIX_NEED_RECORD_BYTES;
        let mut raw_item = [0u8; 8];
        raw_item.copy_from_slice(&bytes[o + 12..o + 20]);
        let mut list_index_arr = [0u32; 6];
        for (k, slot) in list_index_arr.iter_mut().enumerate() {
            *slot = read_u32(bytes, o + 24 + k * 4);
        }
        needs.push(MixNeedRule {
            d_index: read_i32(bytes, o),
            text_num: read_i32(bytes, o + 4),
            volume: read_u32(bytes, o + 8),
            grid_item: Item::from_le_bytes(raw_item),
            reserved: read_i32(bytes, o + 20),
            list_index_arr,
            option: MixOption {
                d_class: [read_u32(bytes, o + 48), read_u32(bytes, o + 52)],
                d_pos: [read_u32(bytes, o + 56), read_u32(bytes, o + 60)],
            },
        });
    }

    Some((recipes, needs))
}
