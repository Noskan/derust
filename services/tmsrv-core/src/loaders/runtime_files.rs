//! Mercenary stock, admin IPs, MAC blocks, challenger bids, and city guild state (`CReadFiles.cpp`).

use std::fmt::Write as _;

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::tables::{MAX_ADMIN, MAX_CARRY, MAX_GUILDZONE, MAX_MAC, MAX_MOB_MERC, NAME_LENGTH};

use super::guild_names::GuildNameTable;
use super::{next_ws_token, parse_c_int_bytes, trim_c_eol};

/// Single mercenary stock definition (`STRUCT_MERC` from `MobMerc.txt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobMercEntry {
    pub generate_index: i32,
    pub mob_name: [u8; NAME_LENGTH],
    pub carry: [Item; MAX_CARRY],
    pub stock: [i16; MAX_CARRY],
    pub max_stock: [i16; MAX_CARRY],
    pub renew_time: i32,
    pub reborn_time: i32,
}

impl Default for MobMercEntry {
    fn default() -> Self {
        Self {
            generate_index: 0,
            mob_name: [0; NAME_LENGTH],
            carry: [Item::empty(); MAX_CARRY],
            stock: [0; MAX_CARRY],
            max_stock: [0; MAX_CARRY],
            renew_time: 0,
            reborn_time: 0,
        }
    }
}

/// Persisted city ownership & tax table (`Guild_*.txt` / `ChampionCity_*.txt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildZoneState {
    pub guild_counter: i32,
    pub charge_guild: [i32; MAX_GUILDZONE],
    pub challange_guild: [i32; MAX_GUILDZONE],
    pub tax: [i32; MAX_GUILDZONE],
    pub charge_clan: [i32; MAX_GUILDZONE],
    pub charge_count: [i32; MAX_GUILDZONE],
}

/// Parses `MobMerc.txt` safely, fixing C++ `Num >= MAX_MOB_MERC` off-by-one and uninitialized stack UB.
#[must_use]
pub fn parse_mob_merc_bytes(raw: &[u8]) -> Vec<MobMercEntry> {
    let mut list: Vec<MobMercEntry> = Vec::new();
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = trim_c_eol(raw_line);
        if line.starts_with(b"/") || line.is_empty() {
            continue;
        }
        if line[0] == b'#' {
            if list.len() >= MAX_MOB_MERC {
                break;
            }
            list.push(MobMercEntry::default());
            continue;
        }
        let Some(entry) = list.last_mut() else {
            continue;
        };
        let (key, mut rest) = next_ws_token(line);
        let (vtok, _) = next_ws_token(rest);
        if key.is_empty() || vtok.len() > 80 {
            continue;
        }
        match key.to_ascii_uppercase().as_slice() {
            b"MOBNAME:" => {
                let n = vtok.len().min(NAME_LENGTH - 1);
                entry.mob_name.fill(0);
                entry.mob_name[..n].copy_from_slice(&vtok[..n]);
            }
            b"GENERATEINDEX:" => entry.generate_index = parse_c_int_bytes(vtok),
            b"RENEWTIME:" => entry.renew_time = parse_c_int_bytes(vtok) * 2,
            b"REBORNTIME:" => entry.reborn_time = parse_c_int_bytes(vtok) * 2,
            other if other.starts_with(b"ITEM_") && other.ends_with(b":") => {
                let slot_idx = parse_c_int_bytes(&other[5..other.len() - 1]);
                if (0..MAX_CARRY as i32).contains(&slot_idx) {
                    let mut vals = [0i32; 8];
                    let mut vi = 0usize;
                    while vi < 8 {
                        let (t, nxt) = next_ws_token(rest);
                        if t.is_empty() {
                            break;
                        }
                        rest = nxt;
                        if t != b"-" {
                            vals[vi] = parse_c_int_bytes(t);
                            vi += 1;
                        }
                    }
                    let slot = slot_idx as usize;
                    entry.carry[slot] = Item::new(
                        vals[0] as i16,
                        [
                            ItemEffect {
                                effect: vals[1] as u8,
                                value: vals[2] as u8,
                            },
                            ItemEffect {
                                effect: vals[3] as u8,
                                value: vals[4] as u8,
                            },
                            ItemEffect {
                                effect: vals[5] as u8,
                                value: vals[6] as u8,
                            },
                        ],
                    );
                    entry.max_stock[slot] = vals[7] as i16;
                    entry.stock[slot] = vals[7] as i16;
                }
            }
            _ => {}
        }
    }
    list
}

/// Parses `Admin.txt` (`<idx> <a.b.c.d>`) into packed little-endian IPv4 integers (`CReadFiles::ReadAdmin`).
#[must_use]
pub fn parse_admin_bytes(raw: &[u8]) -> [u32; MAX_ADMIN] {
    let mut out = [0u32; MAX_ADMIN];
    for raw_line in raw.split(|&b| b == b'\n') {
        let mut buf = [0u8; 256];
        let n = raw_line.len().min(buf.len());
        for (dst, &b) in buf[..n].iter_mut().zip(&raw_line[..n]) {
            *dst = if b == b'.' { b' ' } else { b };
        }
        let (t0, mut r) = next_ws_token(&buf[..n]);
        if t0.is_empty() {
            continue;
        }
        let idx = parse_c_int_bytes(t0);
        if !(0..MAX_ADMIN as i32).contains(&idx) {
            continue;
        }
        let mut oct = [0u32; 4];
        for slot in &mut oct {
            let (tok, nxt) = next_ws_token(r);
            r = nxt;
            *slot = parse_c_int_bytes(tok) as u32;
        }
        out[idx as usize] = (oct[3] << 24) | (oct[2] << 16) | (oct[1] << 8) | oct[0];
    }
    out
}

/// Parses `Mac.txt` (`<idx> <a.b.c.d>`) hardware block list (`CReadFiles::ReadMacblock`).
#[must_use]
pub fn parse_mac_block_bytes(raw: &[u8]) -> Vec<[i32; 4]> {
    let mut out = vec![[0i32; 4]; MAX_MAC];
    for raw_line in raw.split(|&b| b == b'\n') {
        let mut buf = [0u8; 256];
        let n = raw_line.len().min(buf.len());
        for (dst, &b) in buf[..n].iter_mut().zip(&raw_line[..n]) {
            *dst = if b == b'.' { b' ' } else { b };
        }
        let (t0, mut r) = next_ws_token(&buf[..n]);
        if t0.is_empty() {
            continue;
        }
        let idx = parse_c_int_bytes(t0);
        if !(0..MAX_MAC as i32).contains(&idx) {
            continue;
        }
        for slot in &mut out[idx as usize] {
            let (tok, nxt) = next_ws_token(r);
            r = nxt;
            *slot = parse_c_int_bytes(tok);
        }
    }
    out
}

/// Parses `Chall_*.txt` challenger bid table (`CReadFiles::ReadChallanger`).
#[must_use]
pub fn parse_challenger_bytes(raw: &[u8], valid_guild: usize) -> Vec<i32> {
    let mut out = vec![0i32; valid_guild];
    let mut rest = raw;
    for slot in &mut out {
        let (tok, nxt) = next_ws_token(rest);
        if tok.is_empty() {
            break;
        }
        *slot = parse_c_int_bytes(tok);
        rest = nxt;
    }
    out
}

/// Serializes challenger bids to `Chall_*.txt` format (`CReadFiles::WriteChallanger`).
#[must_use]
pub fn format_challenger_bytes(bids: &[i32]) -> Vec<u8> {
    let mut s = String::with_capacity(bids.len() * 8);
    for &b in bids {
        let _ = writeln!(s, "{b} ");
    }
    s.into_bytes()
}

impl GuildZoneState {
    /// Parses `Guild_*.txt` state (`CReadFiles::ReadGuild`).
    #[must_use]
    pub fn from_bytes(raw: &[u8]) -> Self {
        let mut st = Self::default();
        let mut toks = Vec::with_capacity(26);
        let mut rest = raw;
        while toks.len() < 26 {
            let (t, nxt) = next_ws_token(rest);
            if t.is_empty() {
                break;
            }
            toks.push(parse_c_int_bytes(t));
            rest = nxt;
        }
        if toks.is_empty() {
            return st;
        }
        st.guild_counter = toks[0];
        let mut k = 1usize;
        for slot in &mut st.charge_guild {
            *slot = *toks.get(k).unwrap_or(&0);
            k += 1;
        }
        for slot in &mut st.challange_guild {
            *slot = *toks.get(k).unwrap_or(&0);
            k += 1;
        }
        for slot in &mut st.tax {
            let t = *toks.get(k).unwrap_or(&0);
            *slot = if !(0..=20).contains(&t) { 10 } else { t };
            k += 1;
        }
        for slot in &mut st.charge_clan {
            *slot = *toks.get(k).unwrap_or(&0);
            k += 1;
        }
        for slot in &mut st.charge_count {
            *slot = *toks.get(k).unwrap_or(&0);
            k += 1;
        }
        st
    }

    /// Formats `Guild_*.txt` state (`CReadFiles::WriteGuild`).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = String::with_capacity(256);
        let _ = write!(s, "{}", self.guild_counter);
        for row in [
            &self.charge_guild,
            &self.challange_guild,
            &self.tax,
            &self.charge_clan,
            &self.charge_count,
        ] {
            for &v in row {
                let _ = write!(s, " {v}");
            }
            s.push('\n');
        }
        s.into_bytes()
    }

    /// Formats `ChampionCity_*.txt` summary (`CReadFiles::WriteGuild`).
    #[must_use]
    pub fn format_champion_city_bytes(&self, server_group: i32, guilds: &GuildNameTable) -> Vec<u8> {
        const CITIES: [&[u8]; 5] = [b"Armia", b"Arzan", b"Erion", b"Noatun", b"Nipplehein"];
        let mut out = Vec::with_capacity(256);
        let mut gbuf = [0u8; 32];
        for (city, &gid) in CITIES.iter().zip(&self.charge_guild) {
            guilds.get_guild_name_into(server_group, gid as u16, &mut gbuf);
            let glen = gbuf.iter().position(|&b| b == 0).unwrap_or(gbuf.len());
            out.extend_from_slice(city);
            out.push(b' ');
            out.extend_from_slice(&gbuf[..glen]);
            let mark = format!(" b01{:06}.bmp\n", gid);
            out.extend_from_slice(mark.as_bytes());
        }
        out
    }
}
