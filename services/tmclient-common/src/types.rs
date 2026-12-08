//! Core WYD domain data structures and protocol constants.
//!
//! Every type in this module is a safe, plain-old-data Rust representation of the
//! shared game structures in `shared/protocol/GameStructs.h` and `client/src/common/Basedef.h`.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::{BonusEffect, Item};
//!
//! let mut item = Item::empty();
//! item.index = 2362;
//! item.effects[0] = BonusEffect::from_svalue(5000);
//! assert_eq!(item.effects[0].svalue(), 5000);
//! ```

/// Number of slots in the account cargo vault (`128`).
pub const MAX_CARGO: usize = 128;
/// Number of slots in character carry inventory (`64`).
pub const MAX_CARRY: usize = 64;
/// Number of visible carry slots excluding bag/gold slots (`60`).
pub const MAX_VISIBLE_CARRY: usize = MAX_CARRY - 4;
/// Number of slots in a player-to-player trade window (`15`).
pub const MAX_TRADE: usize = 15;
/// Number of equipped item slots on a character/mob (`16`).
pub const MAX_EQUIP: usize = 16;
/// Total entries in `ItemList.bin` (`6500`).
pub const MAX_ITEMLIST: usize = 6500;
/// Total entries in `SkillData.bin` (`248`).
pub const MAX_SPELL_LIST: usize = 248;
/// Number of guild-war zones (`5`).
pub const MAX_GUILDZONE: usize = 5;
/// Number of game servers per group (`10`).
pub const MAX_SERVER: usize = 10;
/// Number of server groups (`10`).
pub const MAX_SERVERGROUP: usize = 10;
/// Server list columns per group (`11`).
pub const MAX_SERVERNUMBER: usize = MAX_SERVER + 1;
/// Number of message strings in `strdef.bin` (`2000`).
pub const MAX_STRING: usize = 2000;
/// Byte length per message entry in `strdef.bin` (`128`).
pub const MAX_STRING_LENGTH: usize = 128;
/// Number of result recipes in `Mixlist.bin` (`200`).
pub const MAX_MIX_RESULT: usize = 200;
/// Number of ingredient grids in `Mixlist.bin` (`200`).
pub const MAX_MIX_NEED: usize = 200;
/// Byte size of one `STRUCT_RESULT_ITEMLIST` record (`2664`).
pub const MIX_RESULT_RECORD_BYTES: usize = 2664;
/// Byte size of one `STRUCT_NEED_ITEMLIST` record (`64`).
pub const MIX_NEED_RECORD_BYTES: usize = 64;
/// Exact byte size of a valid Global `Mixlist.bin` (`545,600` bytes).
pub const MIXLIST_EXPECTED_BYTES: usize =
    MAX_MIX_RESULT * MIX_RESULT_RECORD_BYTES + MAX_MIX_NEED * MIX_NEED_RECORD_BYTES;

/// Dynamic effect/value pair on an [`Item`] (`STRUCT_BONUSEFFECT`, 2 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BonusEffect {
    /// Effect opcode (`cEffect`).
    pub effect: u8,
    /// Effect magnitude (`cValue`).
    pub value: u8,
}

impl BonusEffect {
    /// Interprets `(effect, value)` as a little-endian signed 16-bit integer (`sValue`),
    /// matching the `union STRUCT_BONUSEFFECT` layout used by mount HP fields.
    #[inline]
    pub const fn svalue(self) -> i16 {
        i16::from_le_bytes([self.effect, self.value])
    }

    /// Constructs a [`BonusEffect`] from a little-endian signed 16-bit integer (`sValue`).
    #[inline]
    pub const fn from_svalue(v: i16) -> Self {
        let [effect, value] = v.to_le_bytes();
        Self { effect, value }
    }
}

/// 8-byte item instance (`STRUCT_ITEM`): item index plus 3 dynamic bonus effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// Index into `ItemList` (`sIndex`).
    pub index: i16,
    /// Dynamic item effect slots (`stEffect[3]`).
    pub effects: [BonusEffect; 3],
}

impl Item {
    /// Returns a zeroed empty [`Item`].
    #[inline]
    pub const fn empty() -> Self {
        Self {
            index: 0,
            effects: [BonusEffect { effect: 0, value: 0 }; 3],
        }
    }

    /// Encodes this item into its 8-byte little-endian wire/memory representation.
    #[inline]
    pub const fn to_le_bytes(self) -> [u8; 8] {
        let [i0, i1] = self.index.to_le_bytes();
        [
            i0,
            i1,
            self.effects[0].effect,
            self.effects[0].value,
            self.effects[1].effect,
            self.effects[1].value,
            self.effects[2].effect,
            self.effects[2].value,
        ]
    }

    /// Decodes an 8-byte little-endian slice into an [`Item`].
    #[inline]
    pub const fn from_le_bytes(b: [u8; 8]) -> Self {
        Self {
            index: i16::from_le_bytes([b[0], b[1]]),
            effects: [
                BonusEffect {
                    effect: b[2],
                    value: b[3],
                },
                BonusEffect {
                    effect: b[4],
                    value: b[5],
                },
                BonusEffect {
                    effect: b[6],
                    value: b[7],
                },
            ],
        }
    }
}

/// Static effect pair inside an [`ItemListEntry`] (`STRUCT_STATICEFFECT`, 4 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaticEffect {
    /// Effect opcode (`sEffect`).
    pub effect: i16,
    /// Base effect value (`sValue`).
    pub value: i16,
}

/// Static item definition from `ItemList.bin` (`STRUCT_ITEMLIST`, 140 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemListEntry {
    /// Null-terminated CP1252 item name (`Name[64]`).
    pub name: [u8; 64],
    /// 3D mesh index (`nIndexMesh`).
    pub index_mesh: i16,
    /// Texture index (`nIndexTexture`).
    pub index_texture: i16,
    /// Visual effect index (`nIndexVisualEffect`).
    pub index_visual_effect: i16,
    /// Base level requirement (`nReqLvl`).
    pub req_lvl: i16,
    /// Base STR requirement (`nReqStr`).
    pub req_str: i16,
    /// Base INT requirement (`nReqInt`).
    pub req_int: i16,
    /// Base DEX requirement (`nReqDex`).
    pub req_dex: i16,
    /// Base CON requirement (`nReqCon`).
    pub req_con: i16,
    /// Up to 12 static item effects (`stEffect[12]`).
    pub effects: [StaticEffect; 12],
    /// Gold price (`nPrice`).
    pub price: i32,
    /// Unique tier / weapon subtype (`nUnique`).
    pub unique: i16,
    /// Equip position bitmask (`nPos`).
    pub pos: i16,
    /// Extra parameter (`nExtra`).
    pub extra: i16,
    /// Item grade (`nGrade`).
    pub grade: i16,
}

impl Default for ItemListEntry {
    fn default() -> Self {
        Self {
            name: [0u8; 64],
            index_mesh: 0,
            index_texture: 0,
            index_visual_effect: 0,
            req_lvl: 0,
            req_str: 0,
            req_int: 0,
            req_dex: 0,
            req_con: 0,
            effects: [StaticEffect::default(); 12],
            price: 0,
            unique: 0,
            pos: 0,
            extra: 0,
            grade: 0,
        }
    }
}

/// Spell / skill definition from `SkillData.bin` (`STRUCT_SPELL`, 96 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpellEntry {
    /// Skill points required (`SkillPoint`).
    pub skill_point: i32,
    /// Target selection mode (`TargetType`).
    pub target_type: i32,
    /// Base mana cost (`ManaSpent`).
    pub mana_spent: i32,
    /// Cooldown delay (`Delay`).
    pub delay: i32,
    /// Cast range (`Range`).
    pub range: i32,
    /// Direct effect instance category (`InstanceType`).
    pub instance_type: i32,
    /// Direct effect base value (`InstanceValue`).
    pub instance_value: i32,
    /// Periodic tick category (`TickType`).
    pub tick_type: i32,
    /// Periodic tick value (`TickValue`).
    pub tick_value: i32,
    /// Buff/debuff affect category (`AffectType`).
    pub affect_type: i32,
    /// Buff/debuff affect value (`AffectValue`).
    pub affect_value: i32,
    /// Buff/debuff duration (`AffectTime`).
    pub affect_time: i32,
    /// Primary animation bytes (`Act1[8]`).
    pub act1: [u8; 8],
    /// Secondary animation bytes (`Act2[8]`).
    pub act2: [u8; 8],
    /// Elemental instance attribute (`InstanceAttribute`).
    pub instance_attribute: i32,
    /// Periodic tick attribute (`TickAttribute`).
    pub tick_attribute: i32,
    /// Aggressive flag (`Aggressive`).
    pub aggressive: i32,
    /// Maximum targets hit (`MaxTarget`).
    pub max_target: i32,
    /// Party target flag (`bParty`).
    pub party: i32,
    /// Resistance index (`AffectResist`).
    pub affect_resist: i32,
    /// Passive skill flag (`Passive`).
    pub passive: i32,
    /// Force damage value (`ForceDamage`).
    pub force_damage: i32,
}

/// Character or monster combat score block (`STRUCT_SCORE`, 48 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    /// Character level (`Level`).
    pub level: i16,
    /// Defense / Armor Class (`Ac`).
    pub ac: i32,
    /// Physical attack damage (`Damage`).
    pub damage: i32,
    /// Merchant / NPC flags (`Merchant`).
    pub merchant: u8,
    /// Packed attack speed (high nibble) and run speed (low nibble) (`AttackRun`).
    pub attack_run: u8,
    /// Server facing direction (`Direction`).
    pub direction: u8,
    /// Server chaos points (`ChaosRate`).
    pub chaos_rate: u8,
    /// Maximum HP (`MaxHp`).
    pub max_hp: i32,
    /// Maximum MP (`MaxMp`).
    pub max_mp: i32,
    /// Current HP (`Hp`).
    pub hp: i32,
    /// Current MP (`Mp`).
    pub mp: i32,
    /// Strength (`Str`).
    pub str_stat: i16,
    /// Intelligence (`Int`).
    pub int_stat: i16,
    /// Dexterity (`Dex`).
    pub dex_stat: i16,
    /// Constitution (`Con`).
    pub con_stat: i16,
    /// Four lineage masteries (`Special[4]`).
    pub special: [i16; 4],
}

/// Essential combat/equipment view of `STRUCT_MOB` needed by client `BASE_*` rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mob {
    /// Character class (`0 = TK`, `1 = FM`, `2 = BM`, `3 = HT`).
    pub class: u8,
    /// Current effective combat score (`CurrentScore`).
    pub current_score: Score,
    /// Equipped items (`Equip[16]`).
    pub equip: [Item; MAX_EQUIP],
    /// Carry inventory (`Carry[64]`).
    pub carry: [Item; MAX_CARRY],
    /// Learned skill bitmasks (`LearnedSkill[2]`).
    pub learned_skill: [u32; 2],
    /// Critical rating byte (`Critical`).
    pub critical: u8,
    /// Save-mana percentage (`SaveMana`).
    pub save_mana: u8,
    /// Magic power bonus byte (`Magic`).
    pub magic: u8,
}

impl Default for Mob {
    fn default() -> Self {
        Self {
            class: 0,
            current_score: Score::default(),
            equip: [Item::empty(); MAX_EQUIP],
            carry: [Item::empty(); MAX_CARRY],
            learned_skill: [0, 0],
            critical: 0,
            save_mana: 0,
            magic: 0,
        }
    }
}

/// Per-requirement satisfaction flags returned by `BASE_CanEquip_RecvRes` (`STRUCT_REQ`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EquipReq {
    /// Class / trans requirement satisfied.
    pub class_ok: bool,
    /// Level requirement satisfied.
    pub level_ok: bool,
    /// Strength requirement satisfied.
    pub str_ok: bool,
    /// Dexterity requirement satisfied.
    pub dex_ok: bool,
    /// Intelligence requirement satisfied.
    pub int_ok: bool,
    /// Constitution requirement satisfied.
    pub con_ok: bool,
}

/// Guild city / village bounding box entry (`STRUCT_GUILDZONE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuildZone {
    /// Village minimum X (`vx1`).
    pub vx1: i32,
    /// Village minimum Y (`vy1`).
    pub vy1: i32,
    /// Village maximum X (`vx2`).
    pub vx2: i32,
    /// Village maximum Y (`vy2`).
    pub vy2: i32,
}

/// Local heightmap window descriptor (`g_HeightPosX/Y`, `g_HeightWidth/Height`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeightGridInfo {
    /// World X origin of the loaded height window (`g_HeightPosX`).
    pub pos_x: i32,
    /// World Y origin of the loaded height window (`g_HeightPosY`).
    pub pos_y: i32,
    /// Width of the height window in tiles (`g_HeightWidth`).
    pub width: i32,
    /// Height of the height window in tiles (`g_HeightHeight`).
    pub height: i32,
}

/// Chat curse replacement pair (`stCurse`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurseRule {
    /// Original prohibited byte sequence (`szOriginal`, up to 16 bytes).
    pub original: [u8; 16],
    /// Replacement byte sequence (`szTrans`, up to 16 bytes).
    pub replacement: [u8; 16],
}
