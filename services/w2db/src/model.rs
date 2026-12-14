//! Modelo de domínio puro em Safe Rust compartilhado entre `w2db`, `DBSrv` e `w2gm`.
//!
//! Substitui o antigo contrato gRPC/protobuf (`pb::*`), reutilizando diretamente os tipos e
//! codecs binários de `dbsrv-core` e serializando para JSONB de forma compacta e legível.

use chrono::{DateTime, Utc};
use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::account_types::{AccountFile, Mob, MobExtra, SaveCelestial};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra, encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, Score};
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, MAX_AFFECT, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, MOB_SIZE, MOBEXTRA_SIZE,
    NAME_LENGTH,
};
use dbsrv_core::serials::SerialSlots;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Erros de validação ao converter [`Account`] de/para [`AccountFile`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    #[error("nome da conta muito longo ({0} >= {ACCOUNTNAME_LENGTH})")]
    AccountNameTooLong(usize),
    #[error("nome de personagem muito longo ({0} >= {NAME_LENGTH})")]
    CharacterNameTooLong(usize),
    #[error("vaga de personagem inválida: {0}")]
    InvalidCharSlot(u32),
    #[error("vaga vazia {0} colide com personagem existente")]
    EmptySlotCollision(u32),
    #[error("vaga {slot} fora dos limites de {container} (máx {limit})")]
    ItemSlotOutOfBounds {
        container: &'static str,
        slot: u32,
        limit: usize,
    },
}

/// Códigos de resultado das operações de persistência.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Status {
    #[default]
    Unspecified,
    Ok,
    NoAccount,
    WrongPassword,
    Locked,
    AccountExists,
    NameTaken,
    SlotTaken,
    SlotEmpty,
    VersionConflict,
    Invalid,
    InviteRequired,
    BadInvite,
    NumericNotSet,
    RateLimited,
    Banned,
}

/// Contêiner de um item armazenado no banco (`items.container`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(i16)]
pub enum Container {
    #[default]
    Unspecified = 0,
    Equip = 1,
    Carry = 2,
    Cargo = 3,
}

impl Container {
    #[must_use]
    pub const fn as_i16(self) -> i16 {
        self as i16
    }

    #[must_use]
    pub const fn from_i16(v: i16) -> Self {
        match v {
            1 => Self::Equip,
            2 => Self::Carry,
            3 => Self::Cargo,
            _ => Self::Unspecified,
        }
    }
}

/// Item numa vaga com seu serial persistido (`serial = 0` indica item novo).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredItem {
    pub serial: u64,
    pub slot: u32,
    pub item: Item,
}

fn is_empty_vec<T>(v: &[T]) -> bool {
    v.is_empty()
}

/// Dados de `STRUCT_MOB` armazenados em `characters.data` (sem nome, equip e carry).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MobData {
    pub clan: i8,
    pub merchant: u8,
    pub guild: u16,
    pub class: u8,
    pub rsv: u8,
    pub quest: u16,
    pub coin: i32,
    pub exp: i64,
    pub home_town_x: i16,
    pub home_town_y: i16,
    pub base_score: Score,
    pub current_score: Score,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub learned_skill: Vec<u32>,
    pub score_bonus: u16,
    pub special_bonus: u16,
    pub skill_bonus: u16,
    pub critical: u8,
    pub save_mana: u8,
    pub short_skill: [u8; 4],
    pub guild_level: u8,
    pub magic: u8,
    pub regen_hp: u8,
    pub regen_mp: u8,
    pub resist: [u8; 4],
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub reserved_dummy: Vec<u8>,
    pub current_kill: u16,
    pub total_kill: u16,
}

/// Snapshot salvo de Celestial/Sub-Celestial (`SaveCelestial`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveCelestialData {
    pub class: i32,
    pub exp: i64,
    pub sp_x: i16,
    pub sp_y: i16,
    pub base_score: Score,
    pub learned_skill: u32,
    pub score_bonus: u16,
    pub special_bonus: u16,
    pub skill_bonus: u16,
    pub skill_bar1: [u8; 4],
    pub skill_bar2: [u8; 16],
    pub soul: i8,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub reserved: Vec<u8>,
}

/// Dados extras de evolução e quests (`STRUCT_MOBEXTRA`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MobExtraData {
    pub class_master: i16,
    pub citizen: i8,
    pub fame: i32,
    pub soul: i8,
    pub mortal_face: i16,
    pub mortal_quests: [i8; 4],
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub mortal_reserved: Vec<u8>,
    pub arch_quests: [i8; 5],
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub arch_reserved: Vec<u8>,
    pub celestial_levels: [i16; 3],
    pub celestial_quests: [i8; 8],
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub celestial_reserved: Vec<u8>,
    pub circle: i8,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub quest_reserved: Vec<u8>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub save_celestial: Vec<SaveCelestialData>,
    pub last_nt: i64,
    pub nt: i32,
    pub kefra_ticket: i32,
    pub divine_end: i64,
    pub hold: i32,
    pub day_log_exp: i64,
    pub day_log_year_day: i32,
    pub donate_last_time: i64,
    pub donate_count: i32,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub reserved: Vec<u8>,
}

/// Personagem completo (metadados, equipamentos, inventário, afetos e extras).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Character {
    pub slot: u32,
    pub name: Vec<u8>,
    pub mob: MobData,
    pub equip: Vec<StoredItem>,
    pub carry: Vec<StoredItem>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub affects: Vec<Affect>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub short_skill: Vec<u8>,
    pub extra: MobExtraData,
}

/// Resíduo de uma vaga de personagem vazia (preserva round-trip exato do `AccountFile`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EmptySlot {
    pub slot: u32,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub mob: Vec<u8>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub short_skill: Vec<u8>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub affects: Vec<u8>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub extra: Vec<u8>,
}

/// Conta completa sem segredos em claro nem dados pessoais.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub name: Vec<u8>,
    pub version: u64,
    pub cargo_coin: i32,
    pub donate: i32,
    pub year: i32,
    pub year_day: i32,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub temp_key: Vec<u8>,
    pub cargo: Vec<StoredItem>,
    pub characters: Vec<Character>,
    #[serde(skip_serializing_if = "is_empty_vec")]
    pub empty_slots: Vec<EmptySlot>,
    pub numeric_set: bool,
}

/// Serial atribuído pelo banco a um item novo ou suspeito de duplicação.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedSerial {
    pub container: Container,
    pub character_slot: u32,
    pub slot: u32,
    pub serial: u64,
}

/// Resposta de uma gravação de conta bem-sucedida.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SaveAccountReply {
    pub status: Status,
    pub version: u64,
    pub assigned: Vec<AssignedSerial>,
    pub dupe_suspects: Vec<u64>,
}

/// Estado persistido de uma guilda na tabela `guilds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GuildRecord {
    pub guild_id: u16,
    pub info: GuildInfo,
    pub ally_guild: u16,
    pub war_guild: u16,
}

/// Configuração global persistida na tabela `world_config`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorldConfig {
    pub server_index: i16,
    pub config: DbConfig,
}

/// Entrada de ranking carregada da tabela `characters` no boot do `DBSrv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankingSeedRow {
    pub name: String,
    pub exp: i64,
    pub class_master: i16,
    pub level: i32,
    pub class: i16,
}

/// Pedido de registro de relato `/bug`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportBugInput {
    pub account_name: Vec<u8>,
    pub character_name: Vec<u8>,
    pub server: i32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub text: Vec<u8>,
}

/// Versão atual do formato em disco de `w2db_pending/*.json`.
pub const PENDING_SCHEMA_VERSION: u32 = 1;

/// Arquivo de emergência gravado atomicamente em `w2db_pending/<CONTA>.json` quando o Postgres
/// falha em gravar. Nunca contém senha, senha numérica nem dados pessoais.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingAccountFile {
    pub schema_version: u32,
    pub saved_at: DateTime<Utc>,
    pub base_version: u64,
    pub logout: bool,
    pub reason: String,
    pub account: Account,
}

impl Account {
    /// Aplica os seriais atribuídos pelo `place_items` e atualiza a versão para gerar o snapshot
    /// de `account_versions` diretamente em memória (sem re-ler o banco).
    pub fn apply_saved_state(&mut self, version: u64, numeric_set: bool, assigned: &[AssignedSerial]) {
        self.version = version;
        self.numeric_set = numeric_set;
        for a in assigned {
            match a.container {
                Container::Cargo => {
                    if let Some(it) = self.cargo.iter_mut().find(|i| i.slot == a.slot) {
                        it.serial = a.serial;
                    }
                }
                Container::Equip => {
                    if let Some(ch) = self.characters.iter_mut().find(|c| c.slot == a.character_slot)
                        && let Some(it) = ch.equip.iter_mut().find(|i| i.slot == a.slot)
                    {
                        it.serial = a.serial;
                    }
                }
                Container::Carry => {
                    if let Some(ch) = self.characters.iter_mut().find(|c| c.slot == a.character_slot)
                        && let Some(it) = ch.carry.iter_mut().find(|i| i.slot == a.slot)
                    {
                        it.serial = a.serial;
                    }
                }
                Container::Unspecified => {}
            }
        }
    }

    /// Converte um [`AccountFile`] + [`SerialSlots`] do `DBSrv` para [`Account`].
    #[must_use]
    pub fn from_account_file(file: &AccountFile, serials: &SerialSlots, version: u64) -> Self {
        let name = cstr_bytes(&file.info.account_name[..ACCOUNTNAME_LENGTH]);
        let temp_key = reserved_bytes(&file.temp_key);
        let tok0 = file.info.numeric_token[0] as i8;
        let numeric_set = tok0 != -1 && tok0 != 0;

        let default_mob = Mob::default();
        let default_af = Affect::default();
        let mut characters = Vec::new();
        let mut empty_slots = Vec::new();

        for slot in 0..MOB_PER_ACCOUNT {
            let mob = &file.chars[slot];
            if mob.mob_name[0] == 0 {
                let rmob = if *mob != default_mob {
                    let mut mob_buf = [0u8; MOB_SIZE];
                    encode_mob(mob, &mut mob_buf);
                    reserved_bytes(&mob_buf)
                } else {
                    Vec::new()
                };
                let rshort = if file.short_skill[slot].iter().all(|&b| b == 0) {
                    Vec::new()
                } else {
                    file.short_skill[slot].to_vec()
                };
                let raf = if file.affects[slot].iter().any(|a| *a != default_af) {
                    let mut af_buf = [0u8; MAX_AFFECT * 8];
                    encode_affects_bytes(&file.affects[slot], &mut af_buf);
                    reserved_bytes(&af_buf)
                } else {
                    Vec::new()
                };
                let mut extra_buf = [0u8; MOBEXTRA_SIZE];
                encode_mob_extra(&file.mob_extra[slot], &mut extra_buf);
                let rex = reserved_bytes(&extra_buf);
                if !(rmob.is_empty() && rshort.is_empty() && raf.is_empty() && rex.is_empty()) {
                    empty_slots.push(EmptySlot {
                        slot: slot as u32,
                        mob: rmob,
                        short_skill: rshort,
                        affects: raf,
                        extra: rex,
                    });
                }
                continue;
            }

            let eq_start = SerialSlots::equip_offset(slot, 0);
            let ca_start = SerialSlots::carry_offset(slot, 0);
            let mut af_n = MAX_AFFECT;
            while af_n > 0 && file.affects[slot][af_n - 1] == default_af {
                af_n -= 1;
            }

            characters.push(Character {
                slot: slot as u32,
                name: cstr_bytes(&mob.mob_name[..NAME_LENGTH]),
                mob: MobData::from_mob(mob),
                equip: items_to_stored(
                    &mob.equip[..MAX_EQUIP],
                    &serials.serials[eq_start..eq_start + MAX_EQUIP],
                ),
                carry: items_to_stored(
                    &mob.carry[..MAX_CARRY],
                    &serials.serials[ca_start..ca_start + MAX_CARRY],
                ),
                affects: file.affects[slot][..af_n].to_vec(),
                short_skill: file.short_skill[slot].to_vec(),
                extra: MobExtraData::from_extra(&file.mob_extra[slot]),
            });
        }

        let cg_start = SerialSlots::cargo_offset(0);
        let cargo = items_to_stored(
            &file.cargo[..MAX_CARGO],
            &serials.serials[cg_start..cg_start + MAX_CARGO],
        );

        Self {
            name,
            version,
            cargo_coin: file.coin,
            donate: file.donate,
            year: file.info.year,
            year_day: file.info.year_day,
            temp_key,
            cargo,
            characters,
            empty_slots,
            numeric_set,
        }
    }

    /// Converte [`Account`] de volta para `(AccountFile, SerialSlots)` com validação de limites.
    pub fn to_account_file(&self) -> Result<(AccountFile, SerialSlots), ModelError> {
        let mut file = AccountFile::default();
        let mut serials = SerialSlots::default();

        if self.name.len() >= ACCOUNTNAME_LENGTH {
            return Err(ModelError::AccountNameTooLong(self.name.len()));
        }
        put_bytes(&mut file.info.account_name, &self.name);
        if !self.numeric_set {
            file.info.numeric_token[0] = (-1i8) as u8;
        }
        file.info.year = self.year;
        file.info.year_day = self.year_day;

        for c in &self.characters {
            let slot = c.slot as usize;
            if slot >= MOB_PER_ACCOUNT {
                return Err(ModelError::InvalidCharSlot(c.slot));
            }
            if c.name.len() >= NAME_LENGTH {
                return Err(ModelError::CharacterNameTooLong(c.name.len()));
            }
            let mob = &mut file.chars[slot];
            c.mob.write_into_mob(&c.name, mob);

            let eq_start = SerialSlots::equip_offset(slot, 0);
            let ca_start = SerialSlots::carry_offset(slot, 0);
            stored_to_items(
                "equip",
                &c.equip,
                &mut mob.equip[..MAX_EQUIP],
                &mut serials.serials[eq_start..eq_start + MAX_EQUIP],
            )?;
            stored_to_items(
                "carry",
                &c.carry,
                &mut mob.carry[..MAX_CARRY],
                &mut serials.serials[ca_start..ca_start + MAX_CARRY],
            )?;
            for (i, &a) in c.affects.iter().take(MAX_AFFECT).enumerate() {
                file.affects[slot][i] = a;
            }
            put_bytes(&mut file.short_skill[slot], &c.short_skill);
            c.extra.write_into_extra(&mut file.mob_extra[slot]);
        }

        if !self.empty_slots.is_empty() {
            let mut scratch_mob = [0u8; MOB_SIZE];
            let mut scratch_extra = [0u8; MOBEXTRA_SIZE];
            let mut scratch_af = [0u8; MAX_AFFECT * 8];
            for e in &self.empty_slots {
                let slot = e.slot as usize;
                if slot >= MOB_PER_ACCOUNT {
                    return Err(ModelError::InvalidCharSlot(e.slot));
                }
                if file.chars[slot].mob_name[0] != 0 {
                    return Err(ModelError::EmptySlotCollision(e.slot));
                }
                put_bytes(&mut scratch_mob, &e.mob);
                file.chars[slot] = decode_mob(&scratch_mob);
                put_bytes(&mut file.short_skill[slot], &e.short_skill);
                put_bytes(&mut scratch_af, &e.affects);
                file.affects[slot] = decode_affects_bytes(&scratch_af);
                put_bytes(&mut scratch_extra, &e.extra);
                file.mob_extra[slot] = decode_mob_extra(&scratch_extra);
            }
        }

        let cg_start = SerialSlots::cargo_offset(0);
        stored_to_items(
            "cargo",
            &self.cargo,
            &mut file.cargo[..MAX_CARGO],
            &mut serials.serials[cg_start..cg_start + MAX_CARGO],
        )?;
        file.coin = self.cargo_coin;
        file.donate = self.donate;
        put_bytes(&mut file.temp_key, &self.temp_key);
        Ok((file, serials))
    }
}

impl MobData {
    #[must_use]
    pub fn from_mob(m: &Mob) -> Self {
        let mut ls_len = m.learned_skill.len();
        while ls_len > 0 && m.learned_skill[ls_len - 1] == 0 {
            ls_len -= 1;
        }
        Self {
            clan: m.clan,
            merchant: m.merchant,
            guild: m.guild,
            class: m.class,
            rsv: m.rsv,
            quest: m.quest,
            coin: m.coin,
            exp: m.exp,
            home_town_x: m.home_town_x,
            home_town_y: m.home_town_y,
            base_score: m.base_score,
            current_score: m.current_score,
            learned_skill: m.learned_skill[..ls_len].to_vec(),
            score_bonus: m.score_bonus,
            special_bonus: m.special_bonus,
            skill_bonus: m.skill_bonus,
            critical: m.critical,
            save_mana: m.save_mana,
            short_skill: m.short_skill,
            guild_level: m.guild_level,
            magic: m.magic,
            regen_hp: m.regen_hp,
            regen_mp: m.regen_mp,
            resist: m.resist,
            reserved_dummy: reserved_bytes(&m.dummy),
            current_kill: m.current_kill,
            total_kill: m.total_kill,
        }
    }

    pub fn write_into_mob(&self, name: &[u8], m: &mut Mob) {
        *m = Mob::default();
        put_bytes(&mut m.mob_name, name);
        m.clan = self.clan;
        m.merchant = self.merchant;
        m.guild = self.guild;
        m.class = self.class;
        m.rsv = self.rsv;
        m.quest = self.quest;
        m.coin = self.coin;
        m.exp = self.exp;
        m.home_town_x = self.home_town_x;
        m.home_town_y = self.home_town_y;
        m.base_score = self.base_score;
        m.current_score = self.current_score;
        for (i, &v) in self.learned_skill.iter().take(2).enumerate() {
            m.learned_skill[i] = v;
        }
        m.score_bonus = self.score_bonus;
        m.special_bonus = self.special_bonus;
        m.skill_bonus = self.skill_bonus;
        m.critical = self.critical;
        m.save_mana = self.save_mana;
        m.short_skill = self.short_skill;
        m.guild_level = self.guild_level;
        m.magic = self.magic;
        m.regen_hp = self.regen_hp;
        m.regen_mp = self.regen_mp;
        m.resist = self.resist;
        put_bytes(&mut m.dummy, &self.reserved_dummy);
        m.current_kill = self.current_kill;
        m.total_kill = self.total_kill;
    }
}

impl SaveCelestialData {
    #[must_use]
    pub fn from_core(s: &SaveCelestial) -> Self {
        Self {
            class: s.class,
            exp: s.exp,
            sp_x: s.sp_x,
            sp_y: s.sp_y,
            base_score: s.base_score,
            learned_skill: s.learned_skill,
            score_bonus: s.score_bonus,
            special_bonus: s.special_bonus,
            skill_bonus: s.skill_bonus,
            skill_bar1: s.skill_bar1,
            skill_bar2: s.skill_bar2,
            soul: s.soul,
            reserved: reserved_bytes(&s.empty),
        }
    }

    #[must_use]
    pub fn to_core(&self) -> SaveCelestial {
        let mut s = SaveCelestial {
            class: self.class,
            exp: self.exp,
            sp_x: self.sp_x,
            sp_y: self.sp_y,
            base_score: self.base_score,
            learned_skill: self.learned_skill,
            score_bonus: self.score_bonus,
            special_bonus: self.special_bonus,
            skill_bonus: self.skill_bonus,
            skill_bar1: self.skill_bar1,
            skill_bar2: self.skill_bar2,
            soul: self.soul,
            empty: [0; 30],
        };
        put_bytes(&mut s.empty, &self.reserved);
        s
    }
}

impl MobExtraData {
    #[must_use]
    pub fn from_extra(e: &MobExtra) -> Self {
        let mut save_celestial: Vec<SaveCelestialData> =
            e.save_celestial.iter().map(SaveCelestialData::from_core).collect();
        let zero = SaveCelestialData::default();
        while save_celestial.last() == Some(&zero) {
            save_celestial.pop();
        }
        Self {
            class_master: e.class_master,
            citizen: e.citizen,
            fame: e.fame,
            soul: e.soul,
            mortal_face: e.mortal_face,
            mortal_quests: e.mortal_quests,
            mortal_reserved: reserved_bytes(&e.mortal_reserved),
            arch_quests: e.arch_quests,
            arch_reserved: reserved_bytes(&e.arch_reserved),
            celestial_levels: e.celestial_levels,
            celestial_quests: e.celestial_quests,
            celestial_reserved: reserved_bytes(&e.celestial_reserved),
            circle: e.circle,
            quest_reserved: reserved_bytes(&e.quest_reserved),
            save_celestial,
            last_nt: e.last_nt,
            nt: e.nt,
            kefra_ticket: e.kefra_ticket,
            divine_end: e.divine_end,
            hold: e.hold,
            day_log_exp: e.day_log_exp,
            day_log_year_day: e.day_log_year_day,
            donate_last_time: e.donate_last_time,
            donate_count: e.donate_count,
            reserved: reserved_bytes(&e.reserved),
        }
    }

    pub fn write_into_extra(&self, e: &mut MobExtra) {
        *e = MobExtra::default();
        e.class_master = self.class_master;
        e.citizen = self.citizen;
        e.fame = self.fame;
        e.soul = self.soul;
        e.mortal_face = self.mortal_face;
        e.mortal_quests = self.mortal_quests;
        put_bytes(&mut e.mortal_reserved, &self.mortal_reserved);
        e.arch_quests = self.arch_quests;
        put_bytes(&mut e.arch_reserved, &self.arch_reserved);
        e.celestial_levels = self.celestial_levels;
        e.celestial_quests = self.celestial_quests;
        put_bytes(&mut e.celestial_reserved, &self.celestial_reserved);
        e.circle = self.circle;
        put_bytes(&mut e.quest_reserved, &self.quest_reserved);
        for (i, sc) in self.save_celestial.iter().take(2).enumerate() {
            e.save_celestial[i] = sc.to_core();
        }
        e.last_nt = self.last_nt;
        e.nt = self.nt;
        e.kefra_ticket = self.kefra_ticket;
        e.divine_end = self.divine_end;
        e.hold = self.hold;
        e.day_log_exp = self.day_log_exp;
        e.day_log_year_day = self.day_log_year_day;
        e.donate_last_time = self.donate_last_time;
        e.donate_count = self.donate_count;
        put_bytes(&mut e.reserved, &self.reserved);
    }
}

fn cstr_bytes(buf: &[u8]) -> Vec<u8> {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..end].to_vec()
}

fn reserved_bytes(buf: &[u8]) -> Vec<u8> {
    if buf.iter().all(|&b| b == 0) {
        Vec::new()
    } else {
        buf.to_vec()
    }
}

fn put_bytes(dst: &mut [u8], src: &[u8]) {
    dst.fill(0);
    let n = src.len().min(dst.len());
    dst[..n].copy_from_slice(&src[..n]);
}

fn items_to_stored(items: &[Item], serials: &[u64]) -> Vec<StoredItem> {
    let mut out = Vec::new();
    for (slot, (&item, &serial)) in items.iter().zip(serials.iter()).enumerate() {
        if item.is_empty() {
            continue;
        }
        out.push(StoredItem {
            serial,
            slot: slot as u32,
            item,
        });
    }
    out
}

fn stored_to_items(
    container: &'static str,
    src: &[StoredItem],
    dst: &mut [Item],
    serials: &mut [u64],
) -> Result<(), ModelError> {
    let limit = dst.len();
    for s in src {
        let slot = s.slot as usize;
        if slot >= limit {
            return Err(ModelError::ItemSlotOutOfBounds {
                container,
                slot: s.slot,
                limit,
            });
        }
        dst[slot] = s.item;
        serials[slot] = s.serial;
    }
    Ok(())
}

fn encode_affects_bytes(affects: &[Affect; MAX_AFFECT], out: &mut [u8; MAX_AFFECT * 8]) {
    for (i, a) in affects.iter().enumerate() {
        let p = i * 8;
        out[p] = a.kind;
        out[p + 1] = a.level;
        out[p + 2..p + 4].copy_from_slice(&a.value.to_le_bytes());
        out[p + 4..p + 8].copy_from_slice(&a.time.to_le_bytes());
    }
}

fn decode_affects_bytes(raw: &[u8; MAX_AFFECT * 8]) -> [Affect; MAX_AFFECT] {
    let mut out = [Affect::default(); MAX_AFFECT];
    for (i, slot) in out.iter_mut().enumerate() {
        let p = i * 8;
        *slot = Affect {
            kind: raw[p],
            level: raw[p + 1],
            value: u16::from_le_bytes([raw[p + 2], raw[p + 3]]),
            time: u32::from_le_bytes([raw[p + 4], raw[p + 5], raw[p + 6], raw[p + 7]]),
        };
    }
    out
}
