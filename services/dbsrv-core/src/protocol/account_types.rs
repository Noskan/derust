//! Account, character, extra evolution metadata, and character-select structs (`Basedef.h`).

use super::types::{Affect, Item, Score};
use super::{
    ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, CLASS_MASTER_MORTAL, MAX_AFFECT, MAX_CARGO, MAX_CARRY, MAX_EQUIP,
    MOB_PER_ACCOUNT, NAME_LENGTH,
};

/// Saved Celestial/Sub-Celestial snapshot (`SaveCelestial[2]` inside `STRUCT_MOBEXTRA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SaveCelestial {
    /// Saved evolution class index.
    pub class: i32,
    /// Saved 64-bit experience points.
    pub exp: i64,
    /// Saved X field (`SPX`).
    pub sp_x: i16,
    /// Saved Y field (`SPY`).
    pub sp_y: i16,
    /// Saved base score snapshot.
    pub base_score: Score,
    /// Learned skill bitmask (`u32`).
    pub learned_skill: u32,
    /// Unspent status points.
    pub score_bonus: u16,
    /// Unspent mastery points.
    pub special_bonus: u16,
    /// Unspent skill points.
    pub skill_bonus: u16,
    /// Hotkey bar 1 (`4` bytes).
    pub skill_bar1: [u8; 4],
    /// Hotkey bar 2 (`16` bytes).
    pub skill_bar2: [u8; 16],
    /// Soul alignment byte.
    pub soul: i8,
    /// Reserved alignment-preserving bytes (`EMPTY[30]`).
    pub empty: [u8; 30],
}

/// Evolution and quest state per character (`STRUCT_MOBEXTRA`, `536` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MobExtra {
    /// Class master stage (`CLASS_MASTER_*`).
    pub class_master: i16,
    /// Citizenship kingdom.
    pub citizen: i8,
    /// Character fame points.
    pub fame: i32,
    /// Soul alignment.
    pub soul: i8,
    /// Original Mortal face ID used for character-select skin substitution.
    pub mortal_face: i16,
    /// Mortal quests `(Newbie, TerraMistica, MolarGargula, PilulaOrc)`.
    pub mortal_quests: [i8; 4],
    /// Mortal quest reserved padding.
    pub mortal_reserved: [u8; 30],
    /// Arch quests `(MortalSlot, MortalLevel, Level355, Level370, Cristal)`.
    pub arch_quests: [i8; 5],
    /// Arch quest reserved padding.
    pub arch_reserved: [u8; 30],
    /// Celestial level milestones `(ArchLevel, CelestialLevel, SubCelestialLevel)`.
    pub celestial_levels: [i16; 3],
    /// Celestial quest flags.
    pub celestial_quests: [i8; 8],
    /// Celestial quest reserved padding.
    pub celestial_reserved: [u8; 30],
    /// Divine circle byte.
    pub circle: i8,
    /// QuestInfo trailing reserved bytes.
    pub quest_reserved: [u8; 30],
    /// Two saved celestial/sub-celestial states.
    pub save_celestial: [SaveCelestial; 2],
    /// Last Nightmare quest timestamp.
    pub last_nt: i64,
    /// Remaining Nightmare entries.
    pub nt: i32,
    /// Kefra ticket flag.
    pub kefra_ticket: i32,
    /// Divine end timestamp.
    pub divine_end: i64,
    /// Hold penalty timer.
    pub hold: i32,
    /// Daily XP log total.
    pub day_log_exp: i64,
    /// Daily XP log year-day.
    pub day_log_year_day: i32,
    /// Last donate timestamp.
    pub donate_last_time: i64,
    /// Donate count.
    pub donate_count: i32,
    /// Struct trailing reserved bytes (`EMPTY[36]`).
    pub reserved: [u8; 36],
}

impl Default for MobExtra {
    fn default() -> Self {
        Self {
            class_master: 0,
            citizen: 0,
            fame: 0,
            soul: 0,
            mortal_face: 0,
            mortal_quests: [0; 4],
            mortal_reserved: [0; 30],
            arch_quests: [0; 5],
            arch_reserved: [0; 30],
            celestial_levels: [0; 3],
            celestial_quests: [0; 8],
            celestial_reserved: [0; 30],
            circle: 0,
            quest_reserved: [0; 30],
            save_celestial: [SaveCelestial::default(); 2],
            last_nt: 0,
            nt: 0,
            kefra_ticket: 0,
            divine_end: 0,
            hold: 0,
            day_log_exp: 0,
            day_log_year_day: 0,
            donate_last_time: 0,
            donate_count: 0,
            reserved: [0; 36],
        }
    }
}

/// Complete character state (`STRUCT_MOB`, `1024` bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mob {
    /// NUL-terminated CP1252 character name (`[u8; 16]`).
    pub mob_name: [u8; NAME_LENGTH],
    /// Clan/faction byte.
    pub clan: i8,
    /// Merchant flags.
    pub merchant: u8,
    /// Guild identifier (`0` = none).
    pub guild: u16,
    /// Class index (`0..=3`).
    pub class: u8,
    /// Reserved flag byte.
    pub rsv: u8,
    /// Quest bitmask.
    pub quest: u16,
    /// Gold coin balance.
    pub coin: i32,
    /// 64-bit experience points.
    pub exp: i64,
    /// Bind X coordinate.
    pub home_town_x: i16,
    /// Bind Y coordinate.
    pub home_town_y: i16,
    /// Base (unbuffed) score.
    pub base_score: Score,
    /// Effective score.
    pub current_score: Score,
    /// Equipped items (`16` slots).
    pub equip: [Item; MAX_EQUIP],
    /// Inventory carry items (`64` slots).
    pub carry: [Item; MAX_CARRY],
    /// Learned skill bitmasks (`[u32; 2]`).
    pub learned_skill: [u32; 2],
    /// Unspent status bonus points.
    pub score_bonus: u16,
    /// Unspent mastery bonus points.
    pub special_bonus: u16,
    /// Unspent skill bonus points.
    pub skill_bonus: u16,
    /// Critical strike stat.
    pub critical: u8,
    /// Mana preservation byte.
    pub save_mana: u8,
    /// Legacy 4-byte skill bar.
    pub short_skill: [u8; 4],
    /// Guild member rank level.
    pub guild_level: u8,
    /// Magic bonus percentage.
    pub magic: u8,
    /// HP regeneration stat.
    pub regen_hp: u8,
    /// MP regeneration stat.
    pub regen_mp: u8,
    /// Elemental resistances (`4` bytes).
    pub resist: [u8; 4],
    /// Legacy opaque bytes (`dummy[212]`).
    pub dummy: [u8; 212],
    /// Current PvP kill counter.
    pub current_kill: u16,
    /// Lifetime PvP kill counter.
    pub total_kill: u16,
}

impl Default for Mob {
    fn default() -> Self {
        Self {
            mob_name: [0; NAME_LENGTH],
            clan: 0,
            merchant: 0,
            guild: 0,
            class: 0,
            rsv: 0,
            quest: 0,
            coin: 0,
            exp: 0,
            home_town_x: 0,
            home_town_y: 0,
            base_score: Score::default(),
            current_score: Score::default(),
            equip: [Item::empty(); MAX_EQUIP],
            carry: [Item::empty(); MAX_CARRY],
            learned_skill: [0; 2],
            score_bonus: 0,
            special_bonus: 0,
            skill_bonus: 0,
            critical: 0,
            save_mana: 0,
            short_skill: [0; 4],
            guild_level: 0,
            magic: 0,
            regen_hp: 0,
            regen_mp: 0,
            resist: [0; 4],
            dummy: [0; 212],
            current_kill: 0,
            total_kill: 0,
        }
    }
}

/// Account metadata header (`STRUCT_ACCOUNTINFO`, `220` bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountInfo {
    /// NUL-padded uppercase account name.
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    /// Account password buffer.
    pub account_pass: [u8; ACCOUNTPASS_LENGTH],
    /// Real name field.
    pub real_name: [u8; 24],
    /// SSN part 1.
    pub ssn1: i32,
    /// SSN part 2.
    pub ssn2: i32,
    /// Contact email buffer.
    pub email: [u8; 48],
    /// Telephone buffer.
    pub telephone: [u8; 16],
    /// Postal address buffer.
    pub address: [u8; 78],
    /// Numeric token (`NumericToken[0] == -1i8 as u8` when unset).
    pub numeric_token: [u8; 6],
    /// Ban expiration year (`tm_year` epoch, `0` = not banned).
    pub year: i32,
    /// Ban expiration day-of-year (`tm_yday`).
    pub year_day: i32,
}

impl Default for AccountInfo {
    fn default() -> Self {
        Self {
            account_name: [0; ACCOUNTNAME_LENGTH],
            account_pass: [0; ACCOUNTPASS_LENGTH],
            real_name: [0; 24],
            ssn1: 0,
            ssn2: 0,
            email: [0; 48],
            telephone: [0; 16],
            address: [0; 78],
            numeric_token: [0; 6],
            year: 0,
            year_day: 0,
        }
    }
}

/// Complete persistent account record (`STRUCT_ACCOUNTFILE`, `8640` bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountFile {
    /// Account header metadata.
    pub info: AccountInfo,
    /// Four character slots.
    pub chars: [Mob; MOB_PER_ACCOUNT],
    /// Shared storage chest items (`128` slots).
    pub cargo: [Item; MAX_CARGO],
    /// Shared storage gold coin.
    pub coin: i32,
    /// Per-character extended hotkey skill bars (`4 * 16` bytes).
    pub short_skill: [[u8; 16]; MOB_PER_ACCOUNT],
    /// Per-character active affects (`4 * 32` entries).
    pub affects: [[Affect; MAX_AFFECT]; MOB_PER_ACCOUNT],
    /// Per-character evolution/quest state.
    pub mob_extra: [MobExtra; MOB_PER_ACCOUNT],
    /// Donate point balance.
    pub donate: i32,
    /// Temporary channel-transfer authentication token (`52` bytes).
    pub temp_key: [u8; 52],
}

impl Default for AccountFile {
    fn default() -> Self {
        Self {
            info: AccountInfo::default(),
            chars: std::array::from_fn(|_| Mob::default()),
            cargo: [Item::empty(); MAX_CARGO],
            coin: 0,
            short_skill: [[0; 16]; MOB_PER_ACCOUNT],
            affects: [[Affect::default(); MAX_AFFECT]; MOB_PER_ACCOUNT],
            mob_extra: [MobExtra::default(); MOB_PER_ACCOUNT],
            donate: 0,
            temp_key: [0; 52],
        }
    }
}

/// Character selection summary sent to `TMSrv` (`STRUCT_SELCHAR`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelChar {
    /// Bind X coordinate per character slot.
    pub home_town_x: [i16; MOB_PER_ACCOUNT],
    /// Bind Y coordinate per character slot.
    pub home_town_y: [i16; MOB_PER_ACCOUNT],
    /// Character names per slot.
    pub mob_name: [[u8; NAME_LENGTH]; MOB_PER_ACCOUNT],
    /// Effective score snapshots per slot.
    pub score: [Score; MOB_PER_ACCOUNT],
    /// Equipped items per slot.
    pub equip: [[Item; MAX_EQUIP]; MOB_PER_ACCOUNT],
    /// Guild IDs per slot.
    pub guild: [u16; MOB_PER_ACCOUNT],
    /// Character gold balances per slot.
    pub coin: [i32; MOB_PER_ACCOUNT],
    /// Character 64-bit experience points per slot.
    pub exp: [i64; MOB_PER_ACCOUNT],
}

impl Default for SelChar {
    fn default() -> Self {
        Self {
            home_town_x: [0; MOB_PER_ACCOUNT],
            home_town_y: [0; MOB_PER_ACCOUNT],
            mob_name: [[0; NAME_LENGTH]; MOB_PER_ACCOUNT],
            score: [Score::default(); MOB_PER_ACCOUNT],
            equip: [[Item::empty(); MAX_EQUIP]; MOB_PER_ACCOUNT],
            guild: [0; MOB_PER_ACCOUNT],
            coin: [0; MOB_PER_ACCOUNT],
            exp: [0; MOB_PER_ACCOUNT],
        }
    }
}

/// Builds a [`SelChar`] screen summary from an [`AccountFile`] (`CFileDB::DBGetSelChar`).
#[must_use]
pub fn build_sel_char(file: &AccountFile) -> SelChar {
    let mut sel = SelChar::default();
    for i in 0..MOB_PER_ACCOUNT {
        sel.mob_name[i] = file.chars[i].mob_name;
        sel.equip[i] = file.chars[i].equip;
        if matches!(sel.equip[i][0].index, 22 | 23 | 24 | 25 | 32) {
            sel.equip[i][0].index = if file.mob_extra[i].class_master == CLASS_MASTER_MORTAL {
                21
            } else {
                file.mob_extra[i].mortal_face.saturating_add(7)
            };
        }
        sel.guild[i] = file.chars[i].guild;
        sel.home_town_x[i] = file.chars[i].home_town_x;
        sel.home_town_y[i] = file.chars[i].home_town_y;
        sel.score[i] = file.chars[i].current_score;
        sel.coin[i] = file.chars[i].coin;
        sel.exp[i] = file.chars[i].exp;
    }
    sel
}
