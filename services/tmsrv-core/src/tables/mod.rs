//! Core static game tables and runtime lookup tables for `tmsrv-core`.
//!
//! Includes [`GuildZone`], [`GUILD_ZONES`], [`DISTANCE_TABLE`], and [`HitRateTable`]
//! ported from `server/common/Basedef.cpp` and `server/common/BaseLoaders.cpp`.

pub mod client_message_tables;
pub mod db_message_tables;
pub mod effects;
pub mod ground_mask;
pub mod item_list;
pub mod item_spawn_tables;
pub mod item_tables;
pub mod mob_killed_tables;
pub mod sec_timer_tables;
pub mod spawn_tables;
pub mod spell;
pub mod world_event_tables;
pub mod world_tables;

/// Number of skills accepted by combat handlers (`0..103`).
pub const MAX_SKILLINDEX: usize = 103;
/// Total skill entries loaded from `SkillData.csv` (`0..248`).
pub const MAX_SPELL_LIST: usize = 248;
/// Number of skills per class (`MAX_SKILL`).
pub const MAX_SKILL: usize = 24;
/// Number of base classes (`MAX_CLASS`).
pub const MAX_CLASS: usize = 4;
/// Maximum item catalog entries (`MAX_ITEMLIST`).
pub const MAX_ITEMLIST: usize = 6500;
/// Number of static effect slots per item list record (`MAX_STATICEFFECT`).
pub const MAX_STATICEFFECT: usize = 12;
/// Fixed length of an item name (`ITEMNAME_LENGTH`).
pub const ITEMNAME_LENGTH: usize = 64;
/// Inventory carry grid dimensions (`9 x 7`).
pub const CARRYGRIDX: usize = 9;
pub const CARRYGRIDY: usize = 7;
/// Storage cargo grid dimensions (`9 x 14`).
pub const CARGOGRIDX: usize = 9;
pub const CARGOGRIDY: usize = 14;
/// Maximum trade offer slots (`MAX_TRADE`).
pub const MAX_TRADE: usize = 15;
/// Maximum Mortal/Arch level (`MAX_LEVEL`).
pub const MAX_LEVEL: i32 = 399;
/// Maximum Celestial level (`MAX_CLEVEL`).
pub const MAX_CLEVEL: i32 = 199;
/// Maximum gate ground masks (`MAX_GROUNDMASK`).
pub const MAX_GROUNDMASK: usize = 10;
/// Maximum HP/MP/Damage caps (`Basedef.h`).
pub const MAX_HP: i32 = 2_000_000_000;
pub const MAX_MP: i32 = 2_000_000_000;
pub const MAX_DAMAGE: i32 = 1_000_000;
pub const MAX_DAMAGE_MG: i32 = 254;
pub const REF_10: i32 = 10;
pub const REF_11: i32 = 11;
pub const REF_12: i32 = 12;
pub const REF_13: i32 = 13;
pub const REF_14: i32 = 14;
pub const REF_15: i32 = 15;
pub const MAX_EQUIP: usize = dbsrv_core::protocol::MAX_EQUIP;
pub const MAX_CARRY: usize = dbsrv_core::protocol::MAX_CARRY;
pub const MAX_CARGO: usize = dbsrv_core::protocol::MAX_CARGO;
pub const MAX_AFFECT: usize = dbsrv_core::protocol::MAX_AFFECT;
/// Maximum step bytes in a movement route buffer (`MAX_ROUTE`).
pub const MAX_ROUTE: usize = 24;
/// Number of guild tax/city zones (`Armia`, `Azran`, `Erion`, `Nippleheim`, `Noatum`).
pub const MAX_GUILDZONE: usize = 5;
/// Maximum Korean->English creature name translation entries (`MAX_ENGLISH`).
pub const MAX_ENGLISH: usize = 600;
/// Maximum item effect index slots (`MAX_EFFECTINDEX`).
pub const MAX_EFFECTINDEX: usize = 128;
/// World grid X dimension (`MAX_GRIDX`).
pub const MAX_GRIDX: usize = 4096;
/// World grid Y dimension (`MAX_GRIDY`).
pub const MAX_GRIDY: usize = 4096;
/// Attribute map dimension (`1024 x 1024`, 4×4 tile resolution).
pub const ATTRIBUTE_MAP_DIM: usize = 1024;
/// Fixed length of a character or mob name buffer (`NAME_LENGTH`).
pub const NAME_LENGTH: usize = dbsrv_core::protocol::NAME_LENGTH;
/// Maximum server groups (`MAX_SERVERGROUP`).
pub const MAX_SERVERGROUP: usize = dbsrv_core::protocol::MAX_SERVERGROUP;
/// Maximum servers per group including DBSrv/BISrv (`MAX_SERVERNUMBER`).
pub const MAX_SERVERNUMBER: usize = dbsrv_core::protocol::MAX_SERVER + 1;
/// Maximum initial world items (`MAX_INITITEM`).
pub const MAX_INITITEM: usize = 256;
/// Maximum localization strings (`MAX_STRING`).
pub const MAX_STRING: usize = 2000;
/// Maximum guilds per server group (`MAX_GUILD`).
pub const MAX_GUILD: usize = 4096;
/// Fixed length of a guild name (`GUILDNAME_LENGTH`).
pub const GUILDNAME_LENGTH: usize = 12;
/// Maximum admin IP slots (`MAX_ADMIN`).
pub const MAX_ADMIN: usize = 10;
/// Maximum blocked MAC entries (`MAX_MAC`).
pub const MAX_MAC: usize = 200;
/// Maximum mercenary configs (`MAX_MOB_MERC`).
pub const MAX_MOB_MERC: usize = 128;
/// Maximum NPC generator slots (`MAX_NPCGENERATOR`).
pub const MAX_NPCGENERATOR: usize = 8192;
/// Maximum summon template slots (`MAX_SUMMONLIST`).
pub const MAX_SUMMONLIST: usize = 50;
/// Maximum active player slots (`MAX_USER`).
pub const MAX_USER: usize = 1000;
/// Total active entity slots (`MAX_MOB`).
pub const MAX_MOB: usize = 25_000;
/// Maximum ground item slots (`MAX_ITEM`).
pub const MAX_ITEM: usize = 5000;
/// Maximum combine window slots (`MAX_COMBINE`).
pub const MAX_COMBINE: usize = 8;
/// Maximum targets per AoE attack (`MAX_TARGET`).
pub const MAX_TARGET: usize = 13;
/// Maximum party slots (`MAX_PARTY`).
pub const MAX_PARTY: usize = 12;
/// Maximum AI enemy tracking slots (`MAX_ENEMY`).
pub const MAX_ENEMY: usize = 13;
/// Maximum patrol route segments (`MAX_SEGMENT`).
pub const MAX_SEGMENT: usize = 5;
/// Maximum shop banner length (`MAX_AUTOTRADETITLE`).
pub const MAX_AUTOTRADETITLE: usize = 24;
/// View window dimensions (`VIEWGRIDX` / `VIEWGRIDY` / `HALFGRIDX` / `HALFGRIDY`).
pub const VIEWGRIDX: i32 = 33;
pub const VIEWGRIDY: i32 = 33;
pub const HALFGRIDX: i32 = 16;
pub const HALFGRIDY: i32 = 16;
/// Carry slot index for kill-mark & PK counters (`KILL_MARK`).
pub const KILL_MARK: usize = 63;
/// Boss generator ID for Kefra (`KEFRA_BOSS`).
pub const KEFRA_BOSS: i32 = 396;
/// Battle step scale (`SECBATTLE`) and maximum step climb (`MH`).
pub const SECBATTLE: i32 = 8;
pub const MH: i32 = 8;
/// World packet source identifier (`ESCENE_FIELD`).
pub const ESCENE_FIELD: i16 = 30_000;
/// Ground item states (`STATE_OPEN`, `STATE_CLOSED`).
pub const STATE_OPEN: i32 = 1;
pub const STATE_CLOSED: i32 = 2;
/// `CUser` active in-game state (`USER_PLAY`).
pub const USER_PLAY: i32 = 22;
/// `CMob` AI mode constants (`CMob.h`).
pub const MOB_EMPTY: i32 = 0;
pub const MOB_USERDOCK: i32 = 1;
pub const MOB_USER: i32 = 2;
pub const MOB_IDLE: i32 = 3;
pub const MOB_PEACE: i32 = 4;
pub const MOB_COMBAT: i32 = 5;
pub const MOB_RETURN: i32 = 6;
pub const MOB_FLEE: i32 = 7;
pub const MOB_ROAM: i32 = 8;
pub const MOB_WAITDB: i32 = 9;
/// Client/server world wire opcodes (`Basedef.h`).
pub const MSG_CREATE_MOB_TRADE_OPCODE: i16 = 99 | 0x0300;
pub const MSG_CREATE_MOB_OPCODE: i16 = 100 | 0x0300;
pub const MSG_ACTION_OPCODE: i16 = 108 | 0x0300;
pub const MSG_CREATE_ITEM_OPCODE: i16 = 110 | 0x0200;
pub const MSG_ATTACK_OPCODE: i16 = 103 | 0x0300;
pub const MSG_ATTACK_ONE_OPCODE: i16 = 157 | 0x0300;
pub use world_tables::{
    ACCOUNTNAME_LENGTH, AFFECT_1D, CHAT_LENGTH, DD_PK_POINT_PLUS, ITEM_PLACE_EQUIP, MAX_AUTOTRADE, MAX_SERVER,
    MAX_SHOPLIST, MESSAGE_LENGTH, MSG_CNF_ADD_PARTY_OPCODE, MSG_CNF_MOB_KILL_OPCODE, MSG_DECAY_ITEM_OPCODE,
    MSG_ENV_EFFECT_OPCODE, MSG_MESSAGE_BOX_OK_OPCODE, MSG_MESSAGE_CHAT_OPCODE, MSG_MESSAGE_PANEL_OPCODE,
    MSG_MOTION_OPCODE, MSG_PK_INFO_OPCODE, MSG_REMOVE_MOB_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_SEND_AFFECT_OPCODE,
    MSG_SEND_AUTO_TRADE_OPCODE, MSG_SEND_CASTLE_STATE2_OPCODE, MSG_SEND_ITEM_OPCODE, MSG_SEND_REQ_PARTY_OPCODE,
    MSG_SEND_WAR_INFO_OPCODE, MSG_SET_HP_DAM_OPCODE, MSG_SET_HP_MODE_OPCODE, MSG_SET_HP_MP_OPCODE,
    MSG_SHOP_LIST_OPCODE, MSG_UPDATE_CARGO_COIN_OPCODE, MSG_UPDATE_CARRY_OPCODE, MSG_UPDATE_EQUIP_OPCODE,
    MSG_UPDATE_ETC_OPCODE, MSG_UPDATE_SCORE_OPCODE, MSG_UPDATE_WEATHER_OPCODE, NN_1_QUARTERS_BONUS,
    NN_2_QUARTERS_BONUS, NN_3_QUARTERS_BONUS, NN_INCU_PROCEED, NN_LEVEL_UP, NN_MOUNT_DIED, NN_NO_GUILD_MEMBERS,
    RUNEQUEST_LV2_MOB_END, RUNEQUEST_LV2_MOB_INITIAL, RUNEQUEST_LV6_MOB_BOSS, RUNEQUEST_LV6_MOB_END,
    RUNEQUEST_LV6_MOB_END2, RUNEQUEST_LV6_MOB_INITIAL, RUNEQUEST_LV6_MOB_INITIAL2, SN_ALLY_FROM_S, SN_ALLY_TO_S,
    SN_S_CHARGE_CASTLE, SN_S_IS_CHARGING_CASTLE, SN_WAR_FROM_S, SN_WAR_TO_S, SN_YOUR_ARE_AT_WAR,
};

/// Rectangular city and guild war coordinates for one of the 5 kingdoms/towns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuildZone {
    /// City bounding rectangle `(vx1, vy1) ..= (vx2, vy2)`.
    pub vx1: i32,
    pub vy1: i32,
    pub vx2: i32,
    pub vy2: i32,
    /// Arena/war bounding rectangle `(ax1, ay1) ..= (ax2, ay2)`.
    pub ax1: i32,
    pub ay1: i32,
    pub ax2: i32,
    pub ay2: i32,
}

/// Static city/arena zone rectangles (`Basedef.cpp::g_pGuildZone`).
pub const GUILD_ZONES: [GuildZone; MAX_GUILDZONE] = [
    GuildZone {
        vx1: 2052,
        vy1: 2052,
        vx2: 2171,
        vy2: 2163,
        ax1: 197,
        ay1: 213,
        ax2: 238,
        ay2: 230,
    },
    GuildZone {
        vx1: 2432,
        vy1: 1672,
        vx2: 2675,
        vy2: 1767,
        ax1: 197,
        ay1: 149,
        ax2: 238,
        ay2: 166,
    },
    GuildZone {
        vx1: 2448,
        vy1: 1966,
        vx2: 2476,
        vy2: 2024,
        ax1: 141,
        ay1: 213,
        ax2: 182,
        ay2: 230,
    },
    GuildZone {
        vx1: 3605,
        vy1: 3090,
        vx2: 3690,
        vy2: 3260,
        ax1: 141,
        ay1: 149,
        ax2: 182,
        ay2: 166,
    },
    GuildZone {
        vx1: 1036,
        vy1: 1700,
        vx2: 1072,
        vy2: 1760,
        ax1: 4000,
        ay1: 4000,
        ax2: 4010,
        ay2: 4010,
    },
];

/// Precomputed near-field Chebyshev distance table (`Basedef.cpp::g_pDistanceTable`).
pub const DISTANCE_TABLE: [[i32; 7]; 7] = [
    [0, 1, 2, 3, 4, 5, 6],
    [1, 1, 2, 3, 4, 5, 6],
    [2, 2, 3, 4, 4, 5, 6],
    [3, 3, 4, 4, 5, 5, 6],
    [4, 4, 4, 5, 5, 5, 6],
    [5, 5, 5, 5, 5, 6, 6],
    [6, 6, 6, 6, 6, 6, 6],
];

/// 1024-entry deterministic hit-rate permutation table (`BASE_InitializeHitRate`).
#[derive(Debug, Clone)]
pub struct HitRateTable {
    entries: [i32; 1024],
}

impl Default for HitRateTable {
    fn default() -> Self {
        Self::new()
    }
}

impl HitRateTable {
    /// Builds the 1024-entry permutation table matching `BaseLoaders.cpp::BASE_InitializeHitRate`.
    ///
    /// ```rust
    /// use tmsrv_core::tables::HitRateTable;
    /// let tbl = HitRateTable::new();
    /// assert_eq!(tbl.get(0), 512);
    /// assert_eq!(tbl.get(512), 512);
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        let mut entries = [0i32; 1024];
        let mut jump: usize = 512;
        let mut start: i32 = 0;
        let mut quad: usize = 0;
        while jump > 0 {
            let mut i = 0;
            while i < 1024 {
                if entries[i] == 0 {
                    entries[i] = match quad {
                        0 => start,
                        1 => 512 - start,
                        2 => start + 512,
                        _ => 1024 - start,
                    };
                    if entries[i] > 999 {
                        entries[i] = 999;
                    }
                    quad += 1;
                    if quad >= 4 {
                        quad = 0;
                        start += 1;
                    }
                }
                i += jump;
            }
            jump /= 2;
        }
        entries[0] = 512;
        Self { entries }
    }

    /// Reads the threshold at `(progress & 1023)`.
    #[must_use]
    #[inline]
    pub const fn get(&self, progress: usize) -> i32 {
        self.entries[progress & 1023]
    }
}
