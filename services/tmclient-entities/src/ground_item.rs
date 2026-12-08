//! `#![forbid(unsafe_code)]` dropped ground item (`TMItem.cpp`) safe `0..MAX_ITEMLIST`
//! (`< 6500`) grade/sanc/legend aura & billboard classifier, mesh orientation/texture/emissive
//! resolver, ray-pick bounds, and safe coin amount label formatter.
//!
//! ## Latent C++ Bugs Eliminated
//!
//! - **Off-by-one `g_pItemList[6500]` OOB read** (`TMItem.cpp:70, 77, 131, 178, 196, 477`):
//!   `m_stItem.sIndex <= 6500` indexed `g_pItemList[6500]` one element past
//!   `g_pItemList[MAX_ITEMLIST]` (`0..=6499`), and `InitObject`/`Render` lacked upper-bound
//!   guards altogether.
//! - **8-bit coin high-byte truncation & `sprintf` format-string hazard** (`TMItem.cpp:166-171`).

pub use crate::ground_item_render::{GroundItemRenderInput, GroundItemRenderOutput, resolve_ground_item_render};

/// Exclusive upper bound of `g_pItemList[MAX_ITEMLIST]` (`0..6500`).
pub const MAX_GROUND_ITEMLIST: i16 = 6500;

/// Default ground item name label color (`0xFFAAAAFF`).
pub const DEFAULT_ITEM_LABEL_ARGB: u32 = 0xFFAA_AAFF;

/// Highlighted rare/special ground item name label color (`0xFFFFFFAA`).
pub const HIGHLIGHT_ITEM_LABEL_ARGB: u32 = 0xFFFF_FFAA;

/// Input attributes for `TMItem::InitItem` and `TMItem::InitObject` classification.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroundItemClassifyInput {
    /// Tooltip/name color returned by `BASE_GetItemColor` (`0xFFAAAAFF` for plain items).
    pub base_text_color: u32,
    /// `m_stItem.sIndex` (`0..6500` valid; `6500` or `< 0` invalid!).
    pub item_index: i16,
    /// `BASE_GetItemSanc(&stItem)`.
    pub raw_sanc: i16,
    /// `g_pItemList[sIndex].nGrade`.
    pub item_grade: i16,
    /// `g_pItemList[sIndex].nUnique`.
    pub item_unique: i16,
    /// `BASE_GetItemColorEffect(&stItem)`.
    pub color_effect: i16,
    /// `BASE_GetItemAbility(&stItem, 38)` (`m_nItemType`).
    pub item_type: i16,
    /// `BASE_GetItemAbility(&stItem, 4)` (`> 0` marks HP potions).
    pub hp_ability: i16,
    /// `(u8)BASE_GetItemTenColor(&stItem)`.
    pub ten_color: u8,
    /// `(u8)BASE_GetItemAbility(&stItem, 36)` (coin high byte).
    pub ab_coin_hi: u8,
    /// `(u8)BASE_GetItemAbility(&stItem, 37)` (coin low byte).
    pub ab_coin_lo: u8,
    /// `(u8)BASE_GetItemAbility(&stItem, 56)` (guild high byte).
    pub ab_guild_hi: u8,
    /// `(u8)BASE_GetItemAbility(&stItem, 57)` (guild low byte).
    pub ab_guild_lo: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: u8,
}

/// Resolved ground item aura, special ground glow billboard, coin value, and guild mark IDs.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GroundItemClassifyOutput {
    /// Ground `TMEffectBillBoard2` ARGB color (`0` when no billboard attaches).
    pub special_color_argb: u32,
    /// Resolved `m_pNameLabel` ARGB text color.
    pub label_color_argb: u32,
    /// Uniform `TMEffectBillBoard2` scale (`0.8`, `1.0`, or `1.4`).
    pub special_scale: f32,
    /// `TMEffectBillBoard2::m_fLocalHeight` (`0.1`, `0.05`, or `-0.03`).
    pub special_local_height: f32,
    /// Combined 16-bit coin stack value (`(hi << 8) + lo`).
    pub coin_amount: u32,
    /// Clamped `m_sMultiTexture` (`0..=12`).
    pub multi_texture: i16,
    /// Resolved `m_sLegendType` (`0..=12` or `116..=125`).
    pub legend_type: i16,
    /// Decoded 12-bit guild ID (`0..=4095`), or `-1` when unguilded.
    pub guild_id: i16,
    /// `1` iff `0 <= item_index < 6500` (`MAX_ITEMLIST`).
    pub valid_index: u8,
    /// `m_bBonusEffect` (`0` or `1`).
    pub bonus_effect: u8,
    /// `m_bHPotion` (`0` or `1`).
    pub is_hp_potion: u8,
    /// `1` when `m_pEffectSpecial` stays alive in the scene effect container.
    pub has_special_billboard: u8,
    /// `1` when `5110..=5133` wide ground quad vertices (`[-0.5..0.9, -0.8..0.5]`) apply.
    pub use_wide_quad_5110: u8,
    /// Decoded 4-bit guild channel (`(usGuild >> 12) & 0xF`).
    pub guild_channel: u8,
}

/// Returns `true` iff `item_index` is strictly within `0..MAX_GROUND_ITEMLIST` (`0..6500`),
/// fixing the `m_stItem.sIndex <= 6500` off-by-one OOB read in `TMItem.cpp:70, 77`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::ground_item::is_valid_item_index;
/// assert!(is_valid_item_index(0));
/// assert!(is_valid_item_index(6499));
/// assert!(!is_valid_item_index(6500));
/// assert!(!is_valid_item_index(-1));
/// ```
#[must_use]
pub const fn is_valid_item_index(item_index: i16) -> bool {
    item_index >= 0 && item_index < MAX_GROUND_ITEMLIST
}

/// Classifies a dropped ground item (`TMItem::InitItem` + `TMItem::InitObject`) safely.
#[must_use]
pub fn classify_ground_item(inp: &GroundItemClassifyInput) -> GroundItemClassifyOutput {
    if !is_valid_item_index(inp.item_index) {
        return GroundItemClassifyOutput {
            label_color_argb: DEFAULT_ITEM_LABEL_ARGB,
            guild_id: -1,
            ..GroundItemClassifyOutput::default()
        };
    }

    let idx = inp.item_index;
    let multi = inp.raw_sanc.clamp(0, 12);
    let mut legend = if (116..=125).contains(&inp.color_effect) {
        inp.color_effect
    } else {
        inp.item_grade
    };
    if (inp.item_unique == 51 || legend != 0) && legend <= 4 && multi > 9 {
        legend = i16::from(inp.ten_color) + 4;
    } else if legend == 4 && multi > 9 {
        legend = i16::from(inp.ten_color);
    }

    let mut bonus = matches!(idx, 412 | 413 | 419 | 420 | 753 | 769 | 1726 | 4141 | 5110..=5133)
        || inp.item_type == 10
        || inp.base_text_color != DEFAULT_ITEM_LABEL_ARGB;

    let raw_guild = (u16::from(inp.ab_guild_hi) << 8) | u16::from(inp.ab_guild_lo);
    let (guild_id, guild_ch, mut label_col) = if inp.item_type == 2 || raw_guild == 0 {
        (-1_i16, 0_u8, DEFAULT_ITEM_LABEL_ARGB)
    } else {
        let col = if (3145..=3149).contains(&idx) {
            HIGHLIGHT_ITEM_LABEL_ARGB
        } else {
            0xFFAA_AAAA
        };
        ((raw_guild & 0x0FFF) as i16, ((raw_guild >> 12) & 0x0F) as u8, col)
    };
    let coin_amount = (u32::from(inp.ab_coin_hi) << 8) + u32::from(inp.ab_coin_lo);

    let mut hp_pot = 0_u8;
    let mut has_bill = true;
    let mut wide_5110 = false;
    let mut scale = 0.8_f32;
    let mut local_h = 0.1_f32;
    let mut spec_col = 0_u32;

    if (1..=5).contains(&inp.item_type) {
        match inp.item_type {
            1 => {
                if inp.hp_ability <= 0 {
                    spec_col = 0xFF00_0066;
                } else {
                    hp_pot = 1;
                    spec_col = if idx == 1739 { 0xFFAA_8888 } else { 0xFF66_0000 };
                }
            }
            2 | 3 => spec_col = 0xFF66_6600,
            4 => {
                label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
                spec_col = 0xFF77_4400;
            }
            _ => {
                label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
                spec_col = 0xFF44_0077;
            }
        }
    } else if inp.item_type == 10 {
        spec_col = 0xFF00_6600;
    } else if idx == 747 {
        label_col = 0xFFFF_AA00;
        spec_col = 0xFF88_4400;
    } else if (777..=784).contains(&idx) || (3170..=3199).contains(&idx) {
        spec_col = 0xFF66_0000;
        label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
    } else if idx == 3914 || idx == 3915 || (1744..=1751).contains(&idx) {
        has_bill = false;
    } else if (3310..=3550).contains(&idx) || idx == 5135 {
        spec_col = 0xFF66_4466;
        label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
    } else if (4012..=4050).contains(&idx) {
        spec_col = 0xFF66_6644;
        label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
    } else if idx == 5316 || ((4101..4150).contains(&idx) && idx != 4143) {
        spec_col = 0xFF44_4488;
        label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
    } else if (4010..=4011).contains(&idx) || (4026..=4029).contains(&idx) {
        spec_col = 0xFF66_6666;
        label_col = HIGHLIGHT_ITEM_LABEL_ARGB;
    } else if idx == 785 || (788..=794).contains(&idx) {
        spec_col = 0xFF55_5533;
    } else if (661..=663).contains(&idx) {
        spec_col = [0xFF66_0000, 0xFF00_0066, 0xFF00_6600][(idx - 661) as usize];
    } else if idx == 667 || (436..=441).contains(&idx) {
        scale = 1.4;
        spec_col = if idx != 667 && idx >= 439 {
            0xFF66_0000
        } else {
            0xFF00_0066
        };
    } else if (5110..=5133).contains(&idx) {
        wide_5110 = true;
        scale = 1.0;
        local_h = -0.03;
        spec_col = 0xFF77_4400;
        bonus = true;
    } else if bonus {
        label_col = inp.base_text_color;
        spec_col = match idx {
            419 => 0xFF77_4400,
            420 => 0xFF44_0077,
            753 => 0xFF66_0000,
            _ => {
                local_h = 0.05;
                if inp.base_text_color == HIGHLIGHT_ITEM_LABEL_ARGB {
                    0xFF55_5533
                } else if inp.base_text_color == 0xFFFF_AA00 {
                    0xFF88_4400
                } else {
                    0xFF00_3300
                }
            }
        };
    } else {
        label_col = inp.base_text_color;
        has_bill = false;
    }

    GroundItemClassifyOutput {
        special_color_argb: spec_col,
        label_color_argb: label_col,
        special_scale: scale,
        special_local_height: local_h,
        coin_amount,
        multi_texture: multi,
        legend_type: legend,
        guild_id,
        valid_index: 1,
        bonus_effect: u8::from(bonus),
        is_hp_potion: hp_pot,
        has_special_billboard: u8::from(has_bill),
        use_wide_quad_5110: u8::from(wide_5110),
        guild_channel: guild_ch,
    }
}

/// Safely formats a dropped gold coin label (`g_pMessageStringTable[65]`) without passing
/// untrusted localization strings to `sprintf`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::ground_item::format_ground_coin_label;
/// assert_eq!(format_ground_coin_label(1250, "%d Gold"), "1250 Gold");
/// assert_eq!(format_ground_coin_label(500, "Ouro"), "500 Ouro");
/// ```
#[must_use]
pub fn format_ground_coin_label(coin_amount: u32, template: &str) -> String {
    let trimmed = template.trim();
    if let Some((before, after)) = trimmed.split_once("%d") {
        format!("{before}{coin_amount}{after}")
    } else if let Some((before, after)) = trimmed.split_once("%u") {
        format!("{before}{coin_amount}{after}")
    } else if trimmed.is_empty() {
        format!("{coin_amount} Gold")
    } else {
        format!("{coin_amount} {trimmed}")
    }
}
