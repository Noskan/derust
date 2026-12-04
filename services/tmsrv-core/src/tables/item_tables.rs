//! Item enhancement, mount, transformation, and base stat tables (`Basedef.cpp`).

/// Evolution master stage constants (`Basedef.h`).
pub const CLASS_MASTER_ARCH: i16 = 1;
pub const CLASS_MASTER_MORTAL: i16 = 2;
pub const CLASS_MASTER_CELESTIAL: i16 = 3;
pub const CLASS_MASTER_CELESTIAL_CS: i16 = 4;
pub const CLASS_MASTER_SCELESTIAL: i16 = 5;

/// Soul alignment identifiers (`Basedef.h::SOUL_*`).
pub const SOUL_NULL: i8 = 0;
pub const SOUL_KIBITA: i8 = 1;
pub const SOUL_F: i8 = 2;
pub const SOUL_I: i8 = 3;
pub const SOUL_D: i8 = 4;
pub const SOUL_C: i8 = 5;
pub const SOUL_FI: i8 = 6;
pub const SOUL_FD: i8 = 7;
pub const SOUL_FC: i8 = 8;
pub const SOUL_IF: i8 = 9;
pub const SOUL_ID: i8 = 10;
pub const SOUL_IC: i8 = 11;
pub const SOUL_DF: i8 = 12;
pub const SOUL_DI: i8 = 13;
pub const SOUL_DC: i8 = 14;
pub const SOUL_CF: i8 = 15;
pub const SOUL_CI: i8 = 16;
pub const SOUL_CD: i8 = 17;

/// Server reservation bitflags (`Basedef.h::RSV_*`).
pub const RSV_FROST: u8 = 0x01;
pub const RSV_DRAIN: u8 = 0x02;
pub const RSV_VISION: u8 = 0x04;
pub const RSV_PARRY: u8 = 0x08;
pub const RSV_HIDE: u8 = 0x10;
pub const RSV_HASTE: u8 = 0x20;
pub const RSV_CAST: u8 = 0x40;
pub const RSV_BLOCK: u8 = 0x80;

/// Base `(Str, Int, Dex, Con, Hp, Mp)` per class (`BaseSIDCHM[4][6]`).
pub const BASE_SIDCHM: [[i32; 6]; 4] = [
    [8, 4, 7, 6, 80, 45],  // TK
    [5, 8, 5, 5, 60, 65],  // FM
    [6, 6, 9, 5, 70, 55],  // BM
    [8, 9, 13, 6, 75, 60], // HT
];

/// HP gained per level per class (`g_pIncrementHp`).
pub const INCREMENT_HP: [i32; 4] = [3, 1, 1, 2];
/// MP gained per level per class (`g_pIncrementMp`).
pub const INCREMENT_MP: [i32; 4] = [1, 3, 2, 1];

/// Refinement success rate table (`g_pSancRate[3][12]`).
pub const SANC_RATE: [[i32; 12]; 3] = [
    [100, 100, 100, 85, 70, 40, 10, 0, 0, 0, 0, 0],
    [100, 100, 100, 100, 100, 80, 70, 70, 50, 60, 0, 0],
    [100, 80, 60, 40, 20, 10, 10, 10, 5, 5, 5, 5],
];

/// Accumulated refinement retry bonus (`g_pSuccessRate[11]`).
pub const SUCCESS_RATE: [i32; 11] = [5, 5, 5, 5, 4, 4, 3, 3, 2, 1, 0];

/// Inventory/storage item shape footprints (`g_pItemGrid[8][4][2]`).
pub const ITEM_GRID: [[[u8; 2]; 4]; 8] = [
    [[1, 0], [0, 0], [0, 0], [0, 0]],
    [[1, 0], [1, 0], [0, 0], [0, 0]],
    [[1, 0], [1, 0], [1, 0], [0, 0]],
    [[1, 0], [1, 0], [1, 0], [1, 0]],
    [[1, 1], [0, 0], [0, 0], [0, 0]],
    [[1, 1], [1, 1], [0, 0], [0, 0]],
    [[1, 1], [1, 1], [1, 1], [0, 0]],
    [[1, 1], [1, 1], [1, 1], [1, 1]],
];

/// Permanent mount bonus table (`g_pMountBonus[30][6]` for items `2360..=2389`).
pub const MOUNT_BONUS: [[i32; 6]; 30] = [
    [10, 1, 0, 0, 4, 75],
    [10, 1, 0, 0, 4, 75],
    [50, 10, 0, 0, 5, 75],
    [80, 15, 0, 0, 5, 75],
    [100, 20, 0, 0, 4, 75],
    [150, 25, 0, 0, 5, 75],
    [250, 50, 40, 0, 6, 75],
    [300, 60, 50, 0, 6, 75],
    [350, 65, 60, 0, 6, 75],
    [400, 70, 70, 0, 6, 75],
    [500, 85, 80, 0, 6, 73],
    [250, 50, 0, 16, 6, 75],
    [300, 60, 0, 20, 6, 75],
    [350, 65, 0, 24, 6, 75],
    [400, 70, 0, 28, 6, 75],
    [500, 85, 0, 32, 6, 73],
    [550, 90, 0, 0, 6, 73],
    [600, 90, 0, 0, 6, 66],
    [550, 90, 0, 20, 6, 73],
    [650, 100, 60, 28, 6, 65],
    [700, 110, 80, 32, 6, 65],
    [570, 90, 20, 16, 6, 71],
    [570, 90, 30, 8, 6, 71],
    [570, 90, 40, 12, 6, 69],
    [590, 95, 30, 20, 6, 69],
    [600, 95, 40, 16, 6, 65],
    [600, 95, 50, 16, 6, 65],
    [600, 40, 60, 28, 6, 65],
    [300, 95, 60, 28, 6, 65],
    [150, 25, 0, 20, 5, 75],
];

/// Temporary mount bonus table (`g_pMountBonus2[20][6]` for items `3980..=3999`).
pub const MOUNT_BONUS2: [[i32; 6]; 20] = [
    [35, 7, 0, 0, 6, 75],
    [350, 55, 10, 28, 6, 74],
    [450, 55, 0, 0, 6, 74],
    [35, 7, 0, 0, 6, 75],
    [450, 72, 10, 28, 6, 74],
    [450, 72, 0, 0, 6, 74],
    [120, 45, 0, 0, 6, 75],
    [450, 72, 10, 28, 6, 74],
    [450, 72, 0, 0, 6, 74],
    [325, 35, 16, 28, 6, 65],
    [350, 45, 10, 4, 6, 65],
    [250, 25, 0, 31, 6, 65],
    [80, 15, 0, 31, 6, 75],
    [950, 145, 60, 20, 6, 75],
    [950, 145, 60, 20, 6, 75],
    [300, 60, 50, 0, 6, 75],
    [350, 65, 60, 0, 6, 75],
    [400, 70, 70, 0, 6, 75],
    [500, 85, 80, 0, 6, 73],
    [0, 0, 0, 0, 0, 0],
];

/// Beastmaster transformation stat scaling (`Basedef.cpp::pTransBonus[5]`).
#[derive(Debug, Clone, Copy)]
pub struct BeastBonus {
    pub int_damage: i32,
    pub spe_damage: i32,
    pub int_ac: i32,
    pub spe_ac: i32,
    pub int_hp: i32,
    pub spe_hp: i32,
    pub int_run: i32,
    pub int_attack: i32,
    pub sanc_level: i32,
}

pub const TRANS_BONUS: [BeastBonus; 5] = [
    BeastBonus {
        int_damage: 110,
        spe_damage: 130,
        int_ac: 95,
        spe_ac: 105,
        int_hp: 95,
        spe_hp: 105,
        int_run: 1,
        int_attack: 20,
        sanc_level: 15,
    },
    BeastBonus {
        int_damage: 80,
        spe_damage: 100,
        int_ac: 100,
        spe_ac: 110,
        int_hp: 110,
        spe_hp: 140,
        int_run: 0,
        int_attack: 0,
        sanc_level: 60,
    },
    BeastBonus {
        int_damage: 100,
        spe_damage: 120,
        int_ac: 105,
        spe_ac: 115,
        int_hp: 100,
        spe_hp: 120,
        int_run: 1,
        int_attack: 20,
        sanc_level: 115,
    },
    BeastBonus {
        int_damage: 90,
        spe_damage: 110,
        int_ac: 110,
        spe_ac: 125,
        int_hp: 105,
        spe_hp: 110,
        int_run: 0,
        int_attack: 20,
        sanc_level: 155,
    },
    BeastBonus {
        int_damage: 105,
        spe_damage: 120,
        int_ac: 110,
        spe_ac: 120,
        int_hp: 105,
        spe_hp: 115,
        int_run: 3,
        int_attack: 20,
        sanc_level: 155,
    },
];
