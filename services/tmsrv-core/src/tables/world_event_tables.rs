//! Constants, full guild-zone table (`g_pGuildZone`), and message IDs for Slice 10 (`WorldEventSystem.cpp`).

use crate::tables::MAX_GUILDZONE;

/// Locked gate/object ground state (`Basedef.h::STATE_LOCKED`).
pub const STATE_LOCKED: i32 = 3;

/// Wire opcode `_MSG_GuildZoneReport = 13 | FLAG_GAME2DB`.
pub const MSG_GUILD_ZONE_REPORT_OPCODE: i16 = 13 | 0x0800;

/// Wire opcode `_MSG_AcceptParty = 171 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME`.
pub const MSG_ACCEPT_PARTY_OPCODE: i16 = 171 | 0x0300;

/// Wire opcode `_MSG_SendCastleState = 172 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME`.
pub const MSG_SEND_CASTLE_STATE_OPCODE: i16 = 172 | 0x0300;

/// Ranking and waiting arena bounding boxes (`Server.cpp`).
pub const RANKING_1X: i32 = 147;
pub const RANKING_1Y: i32 = 4044;
pub const RANKING_2X: i32 = 189;
pub const RANKING_2Y: i32 = 4044;
pub const C_RANKING_1X: i32 = 2564;
pub const C_RANKING_1Y: i32 = 1688;
pub const C_RANKING_2X: i32 = 2579;
pub const C_RANKING_2Y: i32 = 1714;
pub const K_RANKING_1X: i32 = 142;
pub const K_RANKING_1Y: i32 = 4007;
pub const K_RANKING_2X: i32 = 195;
pub const K_RANKING_2Y: i32 = 4082;

/// `Language.h` localization message IDs used by `WorldEventSystem.cpp`.
pub const NN_ONLY_GUILD_MASTER_CAN: i32 = 24;
pub const NN_CHAMPIONS_CANT_CHALLANGE: i32 = 25;
pub const NN_CHALLANGED: i32 = 30;
pub const NN_NOT_CONNECTED: i32 = 91;
pub const NN_GUILD_BATTLE_NOTICE1: i32 = 135;
pub const NN_GUILD_BATTLE_NOTICE2: i32 = 136;
pub const NN_GUILD_BATTLE_NOTICE3: i32 = 137;
pub const NN_GUILD_BATTLE_NOTICE4: i32 = 138;
pub const NN_GUILD_BATTLE_NOTICE5: i32 = 139;
pub const NN_GUILD_BATTLE_NOTICE6: i32 = 140;
pub const NN_ONLY_GUILD_MASTER_CAN_DEPR: i32 = 144;
pub const NN_DISQUALIFIED_BY_GUILD_MASTER: i32 = 145;
pub const NN_DISQUALIFY: i32 = 146;
pub const NN_DEPRIVATE: i32 = 148;
pub const NN_ONLY_NAMED_GUILD: i32 = 173;
pub const DN_NEED_1000000_FOR_CHALLANGE: i32 = 192;
pub const NN_BATTLE_STARTED: i32 = 194;
pub const SS_S_WIN_BY_S: i32 = 196;
pub const SS_S_S_DRAW: i32 = 197;
pub const SS_WAR_DECLARED: i32 = 210;
pub const SS_WAR_STARTED: i32 = 211;
pub const SS_WAR_CANCELED: i32 = 212;
pub const SS_WAR_DECLARE_CANCELED: i32 = 221;
pub const NN_BR_START1: i32 = 246;
pub const NN_BR_START2: i32 = 247;
pub const NN_BR_START3: i32 = 248;
pub const NN_BR_REWARDED: i32 = 249;
pub const NN_BR_READY1: i32 = 250;
pub const NN_BR_READY2: i32 = 251;
pub const NN_BR_READY3: i32 = 252;
pub const NN_3RD_VILLAGE_LIMIT: i32 = 265;
pub const DN_CASTLE_WILL_BE_OPEN: i32 = 275;
pub const DN_CASTLE_OPENED: i32 = 276;
pub const DN_CASTLE_WILL_BE_CLOSED: i32 = 277;
pub const DN_CASTLE_CLOSED: i32 = 278;
pub const SS_ALLY_CANCELED: i32 = 286;
pub const SS_ALLY_DECLARED: i32 = 287;
pub const SSNN_GUILD_WAR_RESULT: i32 = 290;
pub const DD_KINGDOMWAR_START: i32 = 433;
pub const DD_KINGDOMWAR_END: i32 = 434;
pub const DD_KINGDOMWAR_BEGIN: i32 = 500;
pub const DN_ANOTHER_TOWNSPEOPLE: i32 = 514;

/// Full mutable `STRUCT_GUILDZONE` state (`Basedef.cpp::g_pGuildZone[5]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildZoneFull {
    pub charge_guild: i32,
    pub challange_guild: i32,
    pub guild_start_x: i32,
    pub guild_start_y: i32,
    pub start_x: i32,
    pub start_y: i32,
    pub vx1: i32,
    pub vy1: i32,
    pub vx2: i32,
    pub vy2: i32,
    pub ax1: i32,
    pub ay1: i32,
    pub ax2: i32,
    pub ay2: i32,
    pub hx: i32,
    pub hy: i32,
    pub gx: i32,
    pub gy: i32,
    pub tax: i32,
    pub charge_clan: i32,
    pub charge_count: i32,
}

/// Default guild zone table (`Basedef.cpp::g_pGuildZone`).
pub const DEFAULT_GUILD_ZONES: [GuildZoneFull; MAX_GUILDZONE] = [
    GuildZoneFull {
        charge_guild: 0,
        challange_guild: 0,
        guild_start_x: 2088,
        guild_start_y: 2148,
        start_x: 2086,
        start_y: 2093,
        vx1: 2052,
        vy1: 2052,
        vx2: 2171,
        vy2: 2163,
        ax1: 197,
        ay1: 213,
        ax2: 238,
        ay2: 230,
        hx: 205,
        hy: 220,
        gx: 228,
        gy: 220,
        tax: 5,
        charge_clan: 0,
        charge_count: 0,
    },
    GuildZoneFull {
        charge_guild: 0,
        challange_guild: 0,
        guild_start_x: 2531,
        guild_start_y: 1700,
        start_x: 2494,
        start_y: 1707,
        vx1: 2432,
        vy1: 1672,
        vx2: 2675,
        vy2: 1767,
        ax1: 197,
        ay1: 149,
        ax2: 238,
        ay2: 166,
        hx: 205,
        hy: 157,
        gx: 228,
        gy: 157,
        tax: 5,
        charge_clan: 0,
        charge_count: 0,
    },
    GuildZoneFull {
        charge_guild: 0,
        challange_guild: 0,
        guild_start_x: 2460,
        guild_start_y: 1976,
        start_x: 2453,
        start_y: 2000,
        vx1: 2448,
        vy1: 1966,
        vx2: 2476,
        vy2: 2024,
        ax1: 141,
        ay1: 213,
        ax2: 182,
        ay2: 230,
        hx: 146,
        hy: 220,
        gx: 173,
        gy: 220,
        tax: 5,
        charge_clan: 0,
        charge_count: 0,
    },
    GuildZoneFull {
        charge_guild: 0,
        challange_guild: 0,
        guild_start_x: 3614,
        guild_start_y: 3124,
        start_x: 3652,
        start_y: 3122,
        vx1: 3605,
        vy1: 3090,
        vx2: 3690,
        vy2: 3260,
        ax1: 141,
        ay1: 149,
        ax2: 182,
        ay2: 166,
        hx: 146,
        hy: 157,
        gx: 173,
        gy: 157,
        tax: 5,
        charge_clan: 0,
        charge_count: 0,
    },
    GuildZoneFull {
        charge_guild: 0,
        challange_guild: 0,
        guild_start_x: 1066,
        guild_start_y: 1760,
        start_x: 1050,
        start_y: 1706,
        vx1: 1036,
        vy1: 1700,
        vx2: 1072,
        vy2: 1760,
        ax1: 4000,
        ay1: 4000,
        ax2: 4010,
        ay2: 4010,
        hx: 4005,
        hy: 4005,
        gx: 4005,
        gy: 4005,
        tax: 5,
        charge_clan: 0,
        charge_count: 0,
    },
];
