//! Item effect (`EF_*`) opcode constants shared across item, combat, and tooltip rules.
//!
//! Mirrors `client/src/common/ItemEffect.h` with `i8` constants matching the signed
//! `char Type` ABI of legacy `BASE_GetItemAbility*` functions.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::{EF_DAMAGE, EF_POS, EF_SANC};
//!
//! assert_eq!(EF_DAMAGE, 2);
//! assert_eq!(EF_POS, 17);
//! assert_eq!(EF_SANC, 43);
//! ```

/// Empty effect slot (`0`).
pub const EF_NONE: i8 = 0;
/// Item or character level requirement / bonus (`1`).
pub const EF_LEVEL: i8 = 1;
/// Physical damage bonus (`2`).
pub const EF_DAMAGE: i8 = 2;
/// Physical armor class (`3`).
pub const EF_AC: i8 = 3;
/// Maximum HP flat bonus (`4`).
pub const EF_HP: i8 = 4;
/// Maximum MP flat bonus (`5`).
pub const EF_MP: i8 = 5;
/// Experience bonus (`6`).
pub const EF_EXP: i8 = 6;
/// Strength bonus (`7`).
pub const EF_STR: i8 = 7;
/// Intelligence bonus (`8`).
pub const EF_INT: i8 = 8;
/// Dexterity bonus (`9`).
pub const EF_DEX: i8 = 9;
/// Constitution bonus (`10`).
pub const EF_CON: i8 = 10;
/// Mastery / lineage 1 (`11`).
pub const EF_SPECIAL1: i8 = 11;
/// Mastery / lineage 2 (`12`).
pub const EF_SPECIAL2: i8 = 12;
/// Mastery / lineage 3 (`13`).
pub const EF_SPECIAL3: i8 = 13;
/// Mastery / lineage 4 (`14`).
pub const EF_SPECIAL4: i8 = 14;
/// Equipment slot bitmask (`17`).
pub const EF_POS: i8 = 17;
/// Allowed character class bitmask (`18`).
pub const EF_CLASS: i8 = 18;
/// Weapon category / animation code (`21`).
pub const EF_WTYPE: i8 = 21;
/// Strength requirement (`22`).
pub const EF_REQ_STR: i8 = 22;
/// Intelligence requirement (`23`).
pub const EF_REQ_INT: i8 = 23;
/// Dexterity requirement (`24`).
pub const EF_REQ_DEX: i8 = 24;
/// Constitution requirement (`25`).
pub const EF_REQ_CON: i8 = 25;
/// Attack speed bonus (`26`).
pub const EF_ATTSPEED: i8 = 26;
/// Attack range (`27`).
pub const EF_RANGE: i8 = 27;
/// Movement speed bonus (`29`).
pub const EF_RUNSPEED: i8 = 29;
/// Inventory / cargo grid footprint index (`33`).
pub const EF_GRID: i8 = 33;
/// Consumable / volatile item category (`38`).
pub const EF_VOLATILE: i8 = 38;
/// Evasion / parry bonus (`40`).
pub const EF_PARRY: i8 = 40;
/// Critical strike rating (`42`).
pub const EF_CRITICAL: i8 = 42;
/// Refinement level (`+0..+15`, `43`).
pub const EF_SANC: i8 = 43;
/// Mana cost reduction percentage (`44`).
pub const EF_SAVEMANA: i8 = 44;
/// Percentage max HP bonus (`45`).
pub const EF_HPADD: i8 = 45;
/// Percentage max MP bonus (`46`).
pub const EF_MPADD: i8 = 46;
/// HP regeneration bonus (`47`).
pub const EF_REGENHP: i8 = 47;
/// MP regeneration bonus (`48`).
pub const EF_REGENMP: i8 = 48;
/// Additional defense bonus (`53`).
pub const EF_ACADD: i8 = 53;
/// All-elemental resistance bonus (`54`).
pub const EF_RESISTALL: i8 = 54;
/// Guild PvP attack high word (`56`).
pub const EF_HWORDGUILD: i8 = 56;
/// Guild PvP defense low word (`57`).
pub const EF_LWORDGUILD: i8 = 57;
/// Unique item tier identifier (`59`).
pub const EF_UNIQUE: i8 = 59;
/// Magic damage percentage bonus (`60`).
pub const EF_MAGIC: i8 = 60;
/// Stack count (`61`).
pub const EF_AMOUNT: i8 = 61;
/// Unique physical damage add (`67`).
pub const EF_DAMAGEADD: i8 = 67;
/// Unique magic attack add (`68`).
pub const EF_MAGICADD: i8 = 68;
/// Unique percentage HP bonus (`69`).
pub const EF_HPADD2: i8 = 69;
/// Unique percentage MP bonus (`70`).
pub const EF_MPADD2: i8 = 70;
/// Unique critical bonus (`71`).
pub const EF_CRITICAL2: i8 = 71;
/// Unique AC bonus (`72`).
pub const EF_ACADD2: i8 = 72;
/// Secondary physical damage bonus (`73`).
pub const EF_DAMAGE2: i8 = 73;
/// All-mastery bonus (`74`).
pub const EF_SPECIALALL: i8 = 74;
/// Mount egg incubation threshold (`78`).
pub const EF_INCUBATE: i8 = 78;
/// Mount remaining life (`79`).
pub const EF_MOUNTLIFE: i8 = 79;
/// Mount current HP (`80`).
pub const EF_MOUNTHP: i8 = 80;
/// Mount growth / sanc level (`81`).
pub const EF_MOUNTSANC: i8 = 81;
/// Mount feed level (`82`).
pub const EF_MOUNTFEED: i8 = 82;
/// Mount kill / experience counter (`83`).
pub const EF_MOUNTKILL: i8 = 83;
/// Incubation delay (`84`).
pub const EF_INCUDELAY: i8 = 84;
/// Previous character bonus (`86`).
pub const EF_PREVBONUS: i8 = 86;
/// Refinement reference level (`87`).
pub const EF_REFLEVEL: i8 = 87;
/// PC cafe / game room restriction (`88`).
pub const EF_GAMEROOM: i8 = 88;
/// Transcendence / evolution class restriction (`112`).
pub const EF_TRANS: i8 = 112;
/// Fame requirement (`113`).
pub const EF_FAME: i8 = 113;
/// Start of dye/color effect range (`115`).
pub const EF_STARTCOL: u8 = 115;
/// First numbered dye color (`116`).
pub const EF_COLOR0: u8 = 116;
/// Last numbered dye color (`125`).
pub const EF_COLOR9: u8 = 125;
/// End of dye/color effect range (`126`).
pub const EF_MAXCOL: u8 = 126;
