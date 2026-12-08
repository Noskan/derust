//! Equipment slot (`GridItemType`), container role (`GridKind`), and footprint (`ITEM_GRID_XY`) types.

/// Footprint `(width, height)` table indexed by `EF_GRID` (`g_pItemGridXY[8][2]`).
pub const ITEM_GRID_XY: [[i32; 2]; 8] = [[1, 1], [1, 2], [1, 3], [1, 4], [2, 1], [2, 2], [2, 3], [2, 4]];

/// Safely resolves `(width, height)` for an `EF_GRID` ability value (`0..=7`), clamping OOB to `(1, 1)`.
///
/// # Examples
/// ```
/// use tmclient_inventory::grid_types::item_grid_dimensions;
///
/// assert_eq!(item_grid_dimensions(0), (1, 1));
/// assert_eq!(item_grid_dimensions(7), (2, 4));
/// assert_eq!(item_grid_dimensions(-5), (1, 1));
/// ```
#[inline]
#[must_use]
pub const fn item_grid_dimensions(size_index: i32) -> (i32, i32) {
    let idx = if size_index >= 0 && size_index <= 7 {
        size_index as usize
    } else {
        0
    };
    (ITEM_GRID_XY[idx][0], ITEM_GRID_XY[idx][1])
}

/// Equipment slot bitmask enum (`TMEITEMTYPE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum GridItemType {
    #[default]
    None = 0,
    Helm = 2,
    Coat = 4,
    Pants = 8,
    Gloves = 16,
    Boots = 32,
    Left = 64,
    Right = 128,
    Ring = 256,
    Necklace = 512,
    Orb = 1024,
    Cabuncle = 2048,
    Guild = 4096,
    Event = 8192,
    Mount = 16384,
    Mantua = 32768,
}

impl GridItemType {
    /// Converts a raw `TMEITEMTYPE` integer discriminant into [`GridItemType`].
    #[must_use]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            2 => Self::Helm,
            4 => Self::Coat,
            8 => Self::Pants,
            16 => Self::Gloves,
            32 => Self::Boots,
            64 => Self::Left,
            128 => Self::Right,
            256 => Self::Ring,
            512 => Self::Necklace,
            1024 => Self::Orb,
            2048 => Self::Cabuncle,
            4096 => Self::Guild,
            8192 => Self::Event,
            16384 => Self::Mount,
            32768 => Self::Mantua,
            _ => Self::None,
        }
    }
}

/// Logical UI container role (`TMEGRIDTYPE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum GridKind {
    #[default]
    Default = 0,
    Shop = 1,
    Cargo = 2,
    Sell = 3,
    SkillMaster = 4,
    SkillBelt = 5,
    TradeMy = 6,
    TradeInv = 7,
    TradeNone = 8,
    TradeOp = 9,
    TradeInv2 = 10,
    TradeMy2 = 11,
    ItemMix = 12,
    TradeInv3 = 13,
    ItemMix4 = 14,
    TradeInv6 = 15,
    TradeInv8 = 16,
    CubeBox = 17,
    QuickSlot1 = 18,
    QuickSlot2 = 19,
    QuickSlot3 = 20,
    QuickSlot4 = 21,
    QuickSlot5 = 22,
    Delete = 23,
    ItemMixResult = 24,
    ItemMixNeed = 25,
    MissionResult = 26,
    MissionNeed = 27,
    MissionNeedList = 28,
}

impl GridKind {
    /// Converts a raw `TMEGRIDTYPE` integer discriminant into [`GridKind`].
    #[must_use]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Shop,
            2 => Self::Cargo,
            3 => Self::Sell,
            4 => Self::SkillMaster,
            5 => Self::SkillBelt,
            6 => Self::TradeMy,
            7 => Self::TradeInv,
            8 => Self::TradeNone,
            9 => Self::TradeOp,
            10 => Self::TradeInv2,
            11 => Self::TradeMy2,
            12 => Self::ItemMix,
            13 => Self::TradeInv3,
            14 => Self::ItemMix4,
            15 => Self::TradeInv6,
            16 => Self::TradeInv8,
            17 => Self::CubeBox,
            18 => Self::QuickSlot1,
            19 => Self::QuickSlot2,
            20 => Self::QuickSlot3,
            21 => Self::QuickSlot4,
            22 => Self::QuickSlot5,
            23 => Self::Delete,
            24 => Self::ItemMixResult,
            25 => Self::ItemMixNeed,
            26 => Self::MissionResult,
            27 => Self::MissionNeed,
            28 => Self::MissionNeedList,
            _ => Self::Default,
        }
    }

    /// Returns `true` when `GetItem` / `SelectItem` always resolves slot `0` directly (`SGrid.cpp:600-611`).
    #[must_use]
    pub const fn is_single_slot_container(self, item_type: GridItemType) -> bool {
        !matches!(item_type, GridItemType::None)
            || matches!(
                self,
                Self::TradeNone
                    | Self::TradeOp
                    | Self::TradeMy
                    | Self::TradeMy2
                    | Self::ItemMix
                    | Self::ItemMix4
                    | Self::ItemMixResult
                    | Self::ItemMixNeed
                    | Self::MissionResult
                    | Self::MissionNeed
                    | Self::MissionNeedList
            )
    }
}

/// Maps `(item_type, grid_kind)` to protocol container place (`0=Equip, 1=Carry, 2=Cargo`, `SGridControl::CheckType`).
///
/// # Examples
/// ```
/// use tmclient_inventory::grid_types::{GridItemType, GridKind, check_pos, check_type};
///
/// assert_eq!(check_type(GridItemType::Coat, GridKind::Default), 0);
/// assert_eq!(check_type(GridItemType::None, GridKind::Cargo), 2);
/// assert_eq!(check_type(GridItemType::None, GridKind::Default), 1);
/// assert_eq!(check_pos(GridItemType::Left), 6);
/// assert_eq!(check_pos(GridItemType::Right), 7);
/// assert_eq!(check_pos(GridItemType::None), -1);
/// ```
#[inline]
#[must_use]
pub const fn check_type(item_type: GridItemType, grid_kind: GridKind) -> i16 {
    if !matches!(item_type, GridItemType::None) {
        0
    } else if matches!(grid_kind, GridKind::Cargo) {
        2
    } else {
        1
    }
}

/// Maps equipment [`GridItemType`] to `STRUCT_MOB::Equip[1..=15]` index, or `-1` (`SGridControl::CheckPos`).
#[inline]
#[must_use]
pub const fn check_pos(item_type: GridItemType) -> i16 {
    match item_type {
        GridItemType::Helm => 1,
        GridItemType::Coat => 2,
        GridItemType::Pants => 3,
        GridItemType::Gloves => 4,
        GridItemType::Boots => 5,
        GridItemType::Left => 6,
        GridItemType::Right => 7,
        GridItemType::Ring => 8,
        GridItemType::Necklace => 9,
        GridItemType::Orb => 10,
        GridItemType::Cabuncle => 11,
        GridItemType::Guild => 12,
        GridItemType::Event => 13,
        GridItemType::Mount => 14,
        GridItemType::Mantua => 15,
        GridItemType::None => -1,
    }
}
