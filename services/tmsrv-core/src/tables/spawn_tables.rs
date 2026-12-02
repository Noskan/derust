//! Static formation, summon bonus, castle Zakum room tables, and Slice 7 constants (`Basedef.cpp`, `CCastleZakum.cpp`).

/// Number of rectangular castle quest room zones (`MAX_CASTLE_POS`).
pub const MAX_CASTLE_POS: usize = 9;
/// Maximum number of castle quest level entries (`MAX_CASTLE_QUEST`).
pub const MAX_CASTLE_QUEST: usize = 64;
/// Generator ID reserved for the Guild War Tower (`GTORRE`).
pub const GTORRE: usize = 1078;
/// Inventory carry place identifier (`ITEM_PLACE_CARRY`).
pub const ITEM_PLACE_CARRY: i32 = 1;

/// Slice 7 outgoing packet opcodes (`Basedef.h`, `shared/protocol/Opcodes.h`).
pub const MSG_GUILD_INFO_OPCODE: i16 = 19 | 0x0E00; // 3603
pub const MSG_UPDATE_ITEM_OPCODE: i16 = 116 | 0x0300; // 884
pub const MSG_START_TIME_OPCODE: i16 = 161 | 0x0300; // 929

/// Slice 7 localization string IDs (`server/tmsrv/core/Language.h`).
pub const NN_CANT_CREATE_MORE_SUMMONS: i32 = 31;
pub const NN_PARTY_FULL_CANT_SUMMON: i32 = 33;
pub const NN_NO_KEY: i32 = 79;
pub const SN_CASTLE_QUEST_KILLED: i32 = 163;
pub const NN_CASTLE_QUEST_INITIALIZE: i32 = 164;
pub const SD_ZAKUM_QUEST_BY_S_N: i32 = 222;
pub const NN_CANT_GET_MORE_THAN_2G: i32 = 273;
pub const DN_RECEIVE_D_GOLD: i32 = 294;
pub const DN_BASE_WAR_START: i32 = 425;
pub const NS_GETEXP: i32 = 473;
pub const DN_CHANNELWAR_BEGIN: i32 = 501;
pub const SS_BASE_WAR_KILL_TOWER: i32 = 536;

/// Relative `(dx, dy)` follower spawn offsets (`Basedef.cpp::g_pFormation[5][12][2]`).
pub const FORMATION_OFFSETS: [[[i8; 2]; 12]; 5] = [
    [
        [1, 1],
        [-1, 1],
        [1, -1],
        [-1, -1],
        [1, 0],
        [-1, 0],
        [0, 1],
        [0, -1],
        [2, 0],
        [-2, 0],
        [0, 2],
        [0, -2],
    ],
    [
        [1, 0],
        [-1, 0],
        [2, 0],
        [-2, 0],
        [3, 0],
        [-3, 0],
        [4, 0],
        [-4, 0],
        [5, 0],
        [-5, 0],
        [0, 6],
        [0, -6],
    ],
    [
        [1, 1],
        [-1, 1],
        [1, -1],
        [-1, -1],
        [1, 0],
        [-1, 0],
        [0, 1],
        [0, -1],
        [2, 0],
        [-2, 0],
        [0, 2],
        [0, -2],
    ],
    [
        [1, 0],
        [-1, 0],
        [2, 0],
        [-2, 0],
        [3, 0],
        [-3, 0],
        [4, 0],
        [-4, 0],
        [5, 0],
        [-5, 0],
        [0, 6],
        [0, -6],
    ],
    [
        [2, 0],
        [0, 2],
        [1, 1],
        [0, 1],
        [1, 0],
        [-1, 3],
        [3, -1],
        [-1, 2],
        [2, -1],
        [-1, 1],
        [1, -1],
        [1, 2],
    ],
];

/// Summon attribute scaling entry (`STRUCT_BEASTBONUS` subset used in `GenerateSummon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SummonBonus {
    pub int_damage: i32,
    pub spe_damage: i32,
    pub int_ac: i32,
    pub spe_ac: i32,
    pub int_hp: i32,
    pub spe_hp: i32,
}

/// First 8 initialized entries of `Basedef.cpp::pSummonBonus[MAX_SUMMONLIST]`.
pub const SUMMON_BONUS: [SummonBonus; 8] = [
    SummonBonus {
        int_damage: 80,
        spe_damage: 300,
        int_ac: 50,
        spe_ac: 75,
        int_hp: 100,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 80,
        spe_damage: 250,
        int_ac: 50,
        spe_ac: 150,
        int_hp: 125,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 80,
        spe_damage: 400,
        int_ac: 50,
        spe_ac: 125,
        int_hp: 125,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 80,
        spe_damage: 350,
        int_ac: 50,
        spe_ac: 200,
        int_hp: 150,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 80,
        spe_damage: 500,
        int_ac: 50,
        spe_ac: 175,
        int_hp: 150,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 80,
        spe_damage: 450,
        int_ac: 50,
        spe_ac: 250,
        int_hp: 175,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 100,
        spe_damage: 500,
        int_ac: 50,
        spe_ac: 250,
        int_hp: 174,
        spe_hp: 400,
    },
    SummonBonus {
        int_damage: 130,
        spe_damage: 250,
        int_ac: 60,
        spe_ac: 200,
        int_hp: 180,
        spe_hp: 250,
    },
];

/// Returns the summon scaling record at `summon_id` (`0`s for uninitialized tail slots `8..50`).
#[must_use]
#[inline]
pub fn get_summon_bonus(summon_id: usize) -> SummonBonus {
    SUMMON_BONUS.get(summon_id).copied().unwrap_or_default()
}

/// Castle Zakum room rectangles (`CCastleZakum.cpp::CastleQuestPosition[MAX_CASTLE_POS][4]`).
/// Entry `0` preserves C++'s inverted Y `(1270..=1246)`.
pub const CASTLE_QUEST_POSITION: [[i32; 4]; MAX_CASTLE_POS] = [
    [2221, 1270, 2259, 1246],
    [2217, 1212, 2234, 1235],
    [2186, 1212, 2205, 1232],
    [2192, 1171, 2212, 1193],
    [2221, 1171, 2238, 1198],
    [2245, 1212, 2261, 1234],
    [2273, 1210, 2291, 1232],
    [2268, 1171, 2287, 1193],
    [2240, 1171, 2258, 1198],
];
