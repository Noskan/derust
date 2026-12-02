//! Static drop tables, generator ID constants, Pista/Carta positions, and opcodes (`MobKilled*`).

use crate::tables::NAME_LENGTH;

pub const ORC_GUERREIRO: i32 = 3;
pub const REI_HARABARD: i32 = 8;
pub const REI_GLANTUAR: i32 = 9;
pub const TORRE_NOATUM1: i32 = 23;
pub const TORRE_NOATUM2: i32 = 24;
pub const TORRE_NOATUM3: i32 = 25;

pub const WATER_M_INITIAL: i32 = 10;
pub const WATER_N_INITIAL: i32 = 171;
pub const WATER_A_INITIAL: i32 = 183;

pub const SECRET_ROOM_N_SALA1_MOB_1: i32 = 2395;
pub const SECRET_ROOM_N_SALA1_MOB_2: i32 = 2396;
pub const SECRET_ROOM_N_SALA2_MOB_1: i32 = 2397;
pub const SECRET_ROOM_N_SALA2_MOB_2: i32 = 2398;
pub const SECRET_ROOM_N_SALA3_MOB_1: i32 = 2399;
pub const SECRET_ROOM_N_SALA3_MOB_2: i32 = 2400;
pub const SECRET_ROOM_N_SALA4_MOB_1: i32 = 2401;
pub const SECRET_ROOM_N_SALA4_MOB_4: i32 = 2404;

pub const SECRET_ROOM_M_SALA1_MOB_1: i32 = 2405;
pub const SECRET_ROOM_M_SALA1_MOB_2: i32 = 2406;
pub const SECRET_ROOM_M_SALA2_MOB_1: i32 = 2407;
pub const SECRET_ROOM_M_SALA2_MOB_2: i32 = 2408;
pub const SECRET_ROOM_M_SALA3_MOB_1: i32 = 2409;
pub const SECRET_ROOM_M_SALA3_MOB_2: i32 = 2410;
pub const SECRET_ROOM_M_SALA4_MOB_1: i32 = 2411;
pub const SECRET_ROOM_M_SALA4_MOB_4: i32 = 2414;

pub const SECRET_ROOM_A_SALA1_MOB_1: i32 = 2415;
pub const SECRET_ROOM_A_SALA1_MOB_2: i32 = 2416;
pub const SECRET_ROOM_A_SALA2_MOB_1: i32 = 2417;
pub const SECRET_ROOM_A_SALA2_MOB_2: i32 = 2418;
pub const SECRET_ROOM_A_SALA3_MOB_1: i32 = 2419;
pub const SECRET_ROOM_A_SALA3_MOB_2: i32 = 2420;
pub const SECRET_ROOM_A_SALA4_MOB_1: i32 = 2421;
pub const SECRET_ROOM_A_SALA4_MOB_4: i32 = 2424;

pub const NIGHTMARE_N_INITIAL: i32 = 2368;
pub const NIGHTMARE_N_END: i32 = 2375;
pub const NIGHTMARE_M_INITIAL: i32 = 2377;
pub const NIGHTMARE_M_END: i32 = 2384;
pub const NIGHTMARE_A_INITIAL: i32 = 2385;
pub const NIGHTMARE_A_END: i32 = 2394;

pub const RUNEQUEST_LV0_LICH1: i32 = 5653;
pub const RUNEQUEST_LV0_LICH2: i32 = 5654;
pub const RUNEQUEST_LV1_TORRE1: i32 = 5706;
pub const RUNEQUEST_LV1_TORRE2: i32 = 5707;
pub const RUNEQUEST_LV1_TORRE3: i32 = 5708;
pub const RUNEQUEST_LV1_MOB_INITIAL: i32 = 5709;
pub const RUNEQUEST_LV1_MOB_END: i32 = 5764;
pub const RUNEQUEST_LV2_MOB_BOSS: i32 = 5789;
pub const RUNEQUEST_LV3_MOB_SULRANG_INITIAL: i32 = 5972;
pub const RUNEQUEST_LV3_MOB_SULRANG_END: i32 = 5975;
pub const RUNEQUEST_LV3_MOB_BOSS_INITIAL: i32 = 5948;
pub const RUNEQUEST_LV3_MOB_BOSS_END: i32 = 5955;
pub const RUNEQUEST_LV4_MOB_INITIAL: i32 = 5854;
pub const RUNEQUEST_LV4_MOB_END: i32 = 5898;
pub const RUNEQUEST_LV4_MOB_BOSS: i32 = 5849;
pub const RUNEQUEST_LV5_MOB_BOSS: i32 = 5899;

pub const RVRTORRE_1: i32 = 4236;
pub const RVRTORRE_2: i32 = 4237;
pub const KEFRA_MOB_INITIAL: i32 = 397;
pub const KEFRA_MOB_END: i32 = 400;

/// Slice 8 packet opcodes (`Basedef.h`).
pub const MSG_UPDATE_EXP_RANKING_OPCODE: i16 = 2 | 0x4000 | 0x0400 | 0x0800 | 0x0100; // 0x4D02
pub const MSG_DB_ITEM_DAY_LOG_OPCODE: i16 = 21 | 0x0800; // 0x0815

/// Slice 8 language string IDs (`server/tmsrv/core/Language.h`).
pub const NN_WATCHING_TOWN_SUCCESS: i32 = 4;
pub const NN_BELOW_LV20_NO_EXP_LOSS: i32 = 141;
pub const DN_LOSE_D_EXP: i32 = 142;
pub const NN_IN_ARENA_NO_EXP_LOSS: i32 = 143;
pub const SSD_S_GET_S_D: i32 = 175;
pub const NN_KING1_KILLED: i32 = 181;
pub const NN_KING2_KILLED: i32 = 182;
pub const SSD_S_GET_S: i32 = 198;
pub const DD_PK_POINT_MINUS: i32 = 208;
pub const NN_MOUNT_LEVEL: i32 = 263;
pub const SN_END_KHEPRA: i32 = 378;
pub const NN_KINGDOM_BLUE: i32 = 455;
pub const NN_KINGDOM_RED: i32 = 456;
pub const SN_KINGDOMWAR_DROP: i32 = 506;

/// Duel Letter (`Carta`) room teleport positions (`Server.cpp::CartaPos`).
pub const CARTA_POS: [[i32; 2]; 4] = [[786, 3688], [843, 3688], [843, 3632], [786, 3640]];

/// Rune reward item IDs per Pista level `0..=6` (`Server.cpp::PistaRune`).
pub const PISTA_RUNE: [[i16; 10]; 7] = [
    [5110, 5112, 5115, 5113, 5111, 0, 0, 0, 0, 0],
    [5114, 5113, 5117, 5111, 5115, 5112, 0, 0, 0, 0],
    [5118, 5121, 5122, 5116, 5130, 5119, 0, 0, 0, 0],
    [5122, 5126, 5121, 5116, 5119, 0, 0, 0, 0, 0],
    [5125, 5126, 5124, 5127, 0, 0, 0, 0, 0, 0],
    [5120, 5131, 5118, 5119, 5123, 5132, 5121, 0, 0, 0],
    [5130, 5131, 5119, 5133, 5120, 5123, 5132, 5129, 5128, 0],
];

/// Default carry-slot drop rate divisors (`Basedef.cpp::g_pDropRate`).
#[rustfmt::skip]
pub const DEFAULT_DROP_RATE: [i32; 64] = [
    900, 900, 900, 900, 900, 900, 900, 900, 4, 4, 4, 4, 900, 900, 900, 900,
    20000, 20000, 20000, 20000, 20000, 20000, 20000, 20000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000,
    2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000, 2000,
    3000, 3000, 3000, 3000, 3000, 3000, 3000, 3000, 1, 35, 500, 2500, 5000, 5000, 10000, 20000,
];

/// Default carry-slot drop bonus multipliers (`Basedef.cpp::g_pDropBonus`).
pub const DEFAULT_DROP_BONUS: [i32; 64] = [100; 64];

/// Participating party slot in a Pista quest room (`STRUCT_PISTA::Party`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PistaParty {
    pub leader_id: i16,
    pub leader_name: [u8; NAME_LENGTH],
    pub sala: i32,
    pub mob_count: i32,
}

/// Quest room tracking up to 3 party slots (`STRUCT_PISTA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PistaRoom {
    pub party: [PistaParty; 3],
}
