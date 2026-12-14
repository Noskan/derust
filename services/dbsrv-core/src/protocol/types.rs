//! Primitive item, affect, score, and trade handoff wire types (`GameStructs.h`).

use super::{ACCOUNTNAME_LENGTH, EF_HWORDGUILD, EF_LWORDGUILD};

/// Single item effect slot (`STRUCT_ITEM::stEffect[i]`: 2 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct ItemEffect {
    /// Effect identifier (`cEffect`, e.g., `EF_SANC = 43`, `EF_HWORDGUILD = 56`).
    pub effect: u8,
    /// Effect magnitude or packed high/low byte (`cValue`).
    pub value: u8,
}

/// Compact 8-byte wire/storage item representation (`STRUCT_ITEM`).
///
/// Stored internally with `[i16 sIndex, (u8, u8) x 3]` semantics and convertible to/from a
/// single `u64` little-endian bit representation for cache-dense SoA serial comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Item {
    /// Item catalog index (`0` denotes an empty slot).
    pub index: i16,
    /// Up to three `(effect, value)` modifiers.
    pub effects: [ItemEffect; 3],
}

impl Item {
    /// Creates an empty zero-initialized item slot.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            index: 0,
            effects: [ItemEffect { effect: 0, value: 0 }; 3],
        }
    }

    /// Creates an item with an explicit index and three effect slots.
    #[must_use]
    pub const fn new(index: i16, effects: [ItemEffect; 3]) -> Self {
        Self { index, effects }
    }

    /// Returns `true` if every byte of the 8-byte item encoding is zero (`memcmp(&it, 0, 8) == 0`).
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.to_bits() == 0
    }

    /// Packs the 8-byte item into a canonical little-endian `u64` bit pattern.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use dbsrv_core::protocol::types::{Item, ItemEffect};
    ///
    /// let item = Item::new(412, [ItemEffect { effect: 61, value: 9 }, Default::default(), Default::default()]);
    /// assert_eq!(Item::from_bits(item.to_bits()), item);
    /// ```
    #[inline]
    #[must_use]
    pub const fn to_bits(&self) -> u64 {
        let [b0, b1] = self.index.to_le_bytes();
        u64::from_le_bytes([
            b0,
            b1,
            self.effects[0].effect,
            self.effects[0].value,
            self.effects[1].effect,
            self.effects[1].value,
            self.effects[2].effect,
            self.effects[2].value,
        ])
    }

    /// Unpacks a canonical little-endian `u64` bit pattern into an [`Item`].
    #[inline]
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        let b = bits.to_le_bytes();
        Self {
            index: i16::from_le_bytes([b[0], b[1]]),
            effects: [
                ItemEffect {
                    effect: b[2],
                    value: b[3],
                },
                ItemEffect {
                    effect: b[4],
                    value: b[5],
                },
                ItemEffect {
                    effect: b[6],
                    value: b[7],
                },
            ],
        }
    }

    /// Extracts the 16-bit guild ID encoded across `EF_HWORDGUILD` / `EF_LWORDGUILD` (`BASE_GetGuild`).
    #[must_use]
    pub fn guild_id(&self) -> u16 {
        let mut hword = 0u16;
        let mut lword = 0u16;
        for ef in &self.effects {
            if ef.effect == EF_HWORDGUILD {
                hword = u16::from(ef.value);
            } else if ef.effect == EF_LWORDGUILD {
                lword = u16::from(ef.value);
            }
        }
        (hword << 8) | lword
    }

    /// Rewrites `stEffect[0]` and `stEffect[1]` with the transferred guild ID (`ConvertGuildNumber`).
    pub fn set_transferred_guild_id(&mut self, target_guild: u16) {
        self.effects[0] = ItemEffect {
            effect: EF_HWORDGUILD,
            value: (target_guild >> 8) as u8,
        };
        self.effects[1] = ItemEffect {
            effect: EF_LWORDGUILD,
            value: (target_guild & 0xFF) as u8,
        };
    }
}

/// Active buff/debuff record (`STRUCT_AFFECT`, 8 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Affect {
    /// Affect opcode.
    pub kind: u8,
    /// Affect level or tier.
    pub level: u8,
    /// Strength/attribute parameter.
    pub value: u16,
    /// Remaining duration in ticks/seconds.
    pub time: u32,
}

/// Character/mob base or computed combat statistics (`STRUCT_SCORE`, 48 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Score {
    /// Character level (`0..=400+` or GM `>= 1000`).
    pub level: i16,
    /// Physical armor class.
    pub ac: i32,
    /// Base attack damage.
    pub damage: i32,
    /// NPC merchant identifier byte.
    pub merchant: u8,
    /// Attack & movement speed nibble-packed byte.
    pub attack_run: u8,
    /// Facing direction.
    pub direction: u8,
    /// Chaos/drop rate modifier.
    pub chaos_rate: u8,
    /// Maximum hit points.
    pub max_hp: i32,
    /// Maximum mana points.
    pub max_mp: i32,
    /// Current hit points.
    pub hp: i32,
    /// Current mana points.
    pub mp: i32,
    /// Strength attribute.
    pub str_stat: i16,
    /// Intelligence attribute.
    pub int_stat: i16,
    /// Dexterity attribute.
    pub dex_stat: i16,
    /// Constitution attribute.
    pub con_stat: i16,
    /// Four skill-mastery points (`Special[0..4]`).
    pub special: [i16; 4],
}

/// Cross-account item trade provenance descriptor (`W2Handoff` / `STRUCT_ITEMHANDOFF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ItemHandoff {
    /// Account name of the player who gave the item.
    pub from_account: [u8; ACCOUNTNAME_LENGTH],
    /// Character slot on the giving account (`0..4`).
    pub from_char: i32,
    /// Inventory carry slot on the giving character (`0..64`).
    pub from_carry: i32,
    /// Exact 8-byte item transferred.
    pub item: Item,
}
