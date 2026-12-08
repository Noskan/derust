//! Cache-aligned Struct-of-Arrays (`SceneItemLookSoA`) visual & ability columns and
//! bounds-checked static tables (`MOUNT_HP_TABLE`, `AFFECT_SKILL_TYPE`).
//!
//! Projects hot fields out of the `910 KB` AoS `g_pItemList[6500]` table into compact
//! L1/L2-resident arrays (`~84 KB` total) paired with [`ItemTableSoA`] so Stage 3 (`soa_simd`)
//! never touches the `910 KB` AoS table.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::{EF_CLASS, EF_WTYPE};
//! use tmclient_common::item_soa::ItemTableSoA;
//! use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, StaticEffect};
//! use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA, mount_max_hp_at};
//!
//! let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! items[850].index_mesh = 873;
//! items[850].index_texture = 4;
//! items[850].grade = 3;
//! items[850].price = 120_000;
//! items[850].effects[0] = StaticEffect { effect: EF_WTYPE as i16, value: 103 };
//! items[21].effects[0] = StaticEffect { effect: EF_CLASS as i16, value: 2 };
//!
//! let soa = SceneItemLookSoA::from_aos(&items);
//! let item_soa = ItemTableSoA::from_aos(&items);
//! let view = LookTableView::Soa(&soa, &item_soa);
//! assert_eq!(view.mesh_skin_grade(850), (873, 4, 3));
//! assert_eq!(view.weapon_type(850), 103);
//! assert_eq!(view.item_class(21), 2);
//! assert_eq!(mount_max_hp_at(19, false), 23_000);
//! ```

use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::effects::{EF_CLASS, EF_WTYPE};
use tmclient_common::item_ability::{get_item_ability, get_static_item_ability};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, Mob};

/// Mount maximum HP table (`g_nMountHPTable[28]` in `client/src/common/Basedef.h:1307`).
pub const MOUNT_HP_TABLE: [i32; 28] = [
    7_000, 8_000, 8_000, 7_500, 9_000, 9_000, 10_000, 10_000, 11_000, 11_000, 12_000, 10_000, 10_000, 11_000, 11_000,
    12_000, 12_000, 15_000, 12_000, 23_000, 15_000, 25_000, 10_000, 15_000, 20_000, 20_000, 20_000, 0,
];

/// Affect-type (`0..122`) to skill-icon texture mapping (`g_AffectSkillType[122]` in `TMGlobal.h:247`).
pub const AFFECT_SKILL_TYPE: [i32; 122] = [
    -1, 1, 41, 16, 165, 119, 105, 19, 161, 44, 51, 43, 84, 11, 3, 45, 71, 5, 46, 76, 40, 77, 37, 54, 13, 53, 89, 75,
    95, 102, 163, 85, 47, 96, 164, 125, 92, 81, 87, 162, 96, 26, 121, 129, 99, 114, 130, 147, 140, 165, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// Safely resolves `g_nMountHPTable[idx]`, returning `0` instead of reading out-of-bounds
/// when `idx >= 28` (fixing `TMFieldScene.cpp:838` and `TMHuman_Packets.cpp:2382`).
#[inline]
#[must_use]
pub const fn mount_max_hp_at(idx: isize, _legacy_compat: bool) -> i32 {
    if idx < 0 || idx >= MOUNT_HP_TABLE.len() as isize {
        0
    } else {
        MOUNT_HP_TABLE[idx as usize]
    }
}

/// Safely resolves `g_AffectSkillType[affect_type]`, returning `0` when `affect_type >= 122`.
#[inline]
#[must_use]
pub const fn affect_skill_type_at(affect_type: usize) -> i32 {
    if affect_type < AFFECT_SKILL_TYPE.len() {
        AFFECT_SKILL_TYPE[affect_type]
    } else {
        0
    }
}

/// Packed 8-byte hot visual metadata (`nIndexMesh`, `nIndexTexture`, `nGrade`, `EF_WTYPE`),
/// allowing `mesh_skin_grade` + `weapon_type` to resolve in a single 64-bit L1/L2 cache load (`52 KB`).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(8))]
pub struct LookHotEntry {
    pub mesh: i16,
    pub texture: i16,
    pub grade: i16,
    pub wtype: i16,
}

/// Packed 4-byte secondary metadata (`EF_CLASS` + pad, `nPrice`).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(8))]
pub struct LookColdEntry {
    pub item_class: i16,
    pub _pad: i16,
    pub price: i32,
}

/// Cache-aligned Struct-of-Arrays (`Stage 3: soa_simd`) projection of visual and pricing
/// columns from `g_pItemList[6500]` (`104 KB` total vs `910 KB` AoS).
#[derive(Clone, Debug)]
pub struct SceneItemLookSoA {
    pub hot: Box<[LookHotEntry]>,
    pub cold: Box<[LookColdEntry]>,
}

impl SceneItemLookSoA {
    /// Builds a [`SceneItemLookSoA`] from an AoS `[ItemListEntry]` slice.
    #[must_use]
    pub fn from_aos(items: &[ItemListEntry]) -> Self {
        let len = items.len();
        let mut hot = Vec::with_capacity(len);
        let mut cold = Vec::with_capacity(len);

        for (i, entry) in items.iter().enumerate() {
            let (wt, cls) = if i < MAX_ITEMLIST {
                let mut probe = Item::empty();
                probe.index = i as i16;
                (
                    get_item_ability(items, &probe, EF_WTYPE) as i16,
                    get_item_ability(items, &probe, EF_CLASS) as i16,
                )
            } else {
                (0, 0)
            };
            hot.push(LookHotEntry {
                mesh: entry.index_mesh,
                texture: entry.index_texture,
                grade: entry.grade,
                wtype: wt,
            });
            cold.push(LookColdEntry {
                item_class: cls,
                _pad: 0,
                price: entry.price,
            });
        }

        Self {
            hot: hot.into_boxed_slice(),
            cold: cold.into_boxed_slice(),
        }
    }
}

/// Polymorphic item-table view isolating AoS (`Stage 2: safe_rust`) vs SoA (`Stage 3: soa_simd`).
#[derive(Clone, Copy, Debug)]
pub enum LookTableView<'a> {
    /// Stage 2 scalar AoS `[ItemListEntry]` table (`910 KB`).
    Aos(&'a [ItemListEntry]),
    /// Stage 3 cache-aligned [`SceneItemLookSoA`] + [`ItemTableSoA`] columns.
    Soa(&'a SceneItemLookSoA, &'a ItemTableSoA),
}

impl<'a> LookTableView<'a> {
    /// Bounds-checked `(nIndexMesh, nIndexTexture, nGrade)` lookup, returning `(0, 0, 0)` on OOB `idx`.
    #[inline]
    #[must_use]
    pub fn mesh_skin_grade(self, idx: i32) -> (i16, i16, i16) {
        if idx < 0 || idx >= MAX_ITEMLIST as i32 {
            return (0, 0, 0);
        }
        let u = idx as usize;
        match self {
            Self::Aos(items) => items
                .get(u)
                .map_or((0, 0, 0), |e| (e.index_mesh, e.index_texture, e.grade)),
            Self::Soa(soa, _) => soa.hot.get(u).map_or((0, 0, 0), |h| (h.mesh, h.texture, h.grade)),
        }
    }

    /// Bounds-checked base `EF_WTYPE` (`21`) lookup for an item index without bonus effects.
    #[inline]
    #[must_use]
    pub fn weapon_type(self, idx: i32) -> i32 {
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
            return 0;
        }
        let u = idx as usize;
        match self {
            Self::Aos(items) => {
                let mut probe = Item::empty();
                probe.index = idx as i16;
                get_item_ability(items, &probe, EF_WTYPE)
            }
            Self::Soa(soa, _) => soa.hot.get(u).map_or(0, |h| i32::from(h.wtype)),
        }
    }

    /// Bounds-checked base `EF_CLASS` (`18`) lookup for an item index (`SetRace` / mount class).
    #[inline]
    #[must_use]
    pub fn item_class(self, idx: i32) -> i32 {
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
            return 0;
        }
        let u = idx as usize;
        match self {
            Self::Aos(items) => {
                let mut probe = Item::empty();
                probe.index = idx as i16;
                get_item_ability(items, &probe, EF_CLASS)
            }
            Self::Soa(soa, _) => soa.cold.get(u).map_or(0, |c| i32::from(c.item_class)),
        }
    }

    /// Bounds-checked `nPrice` lookup (`0 < idx < MAX_ITEMLIST`).
    #[inline]
    #[must_use]
    pub fn price(self, idx: i32) -> i32 {
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
            return 0;
        }
        let u = idx as usize;
        match self {
            Self::Aos(items) => items.get(u).map_or(0, |e| e.price),
            Self::Soa(soa, _) => soa.cold.get(u).map_or(0, |c| c.price),
        }
    }

    /// Evaluates `BASE_GetItemAbility(item, ty)` via either AoS (`Stage 2`) or `u128` SoA (`Stage 3`).
    #[inline]
    #[must_use]
    pub fn item_ability(self, item: &Item, ty: i8) -> i32 {
        match self {
            Self::Aos(items) => get_item_ability(items, item, ty),
            Self::Soa(_, item_soa) => item_soa.get_item_ability(item, ty),
        }
    }

    /// Evaluates `BASE_GetStaticItemAbility(item, ty)` via AoS (`Stage 2`) or `u128` SoA (`Stage 3`).
    #[inline]
    #[must_use]
    pub fn static_item_ability(self, item: &Item, ty: i8) -> i32 {
        match self {
            Self::Aos(items) => get_static_item_ability(items, item, ty),
            Self::Soa(_, item_soa) => item_soa.get_static_item_ability(item, ty),
        }
    }

    /// Evaluates `BASE_GetMobAbility(mob, ty)` via either AoS (`Stage 2`) or SoA (`Stage 3`).
    #[inline]
    #[must_use]
    pub fn mob_ability(self, mob: &Mob, ty: i8) -> i32 {
        match self {
            Self::Aos(items) => get_mob_ability(items, mob, ty),
            Self::Soa(_, item_soa) => get_mob_ability_soa(item_soa, mob, ty),
        }
    }
}
