//! Guild name directory (`Guilds.txt`), Hangul guild-mark synthesis, and `BASE_GetFirstKey`.
//!
//! Ported from `server/common/BaseLoaders.cpp::BASE_InitializeGuildName`,
//! `BASE_InitializeClientGuildName`, and `server/common/Basedef.cpp`.

use crate::tables::{GUILDNAME_LENGTH, MAX_GUILD, MAX_SERVERGROUP};

use super::{is_clear_string3, next_ws_token, parse_c_int_bytes, trim_c_eol};

/// Number of sub-guilds per server slot in client guild tables (`Guilds.txt`).
pub const CLIENT_GUILD_SERVERS: usize = 16;

/// Sub-guild suffix table (`Basedef.cpp::g_pGuildSub`).
pub const GUILD_SUB: [u8; 8] = [0xA5, 0xB0, 0xA5, 0xB1, 0xA5, 0xB2, 0x00, 0x00];

/// Server prefix table (`Basedef.cpp::g_pGuildIndex`).
pub const GUILD_INDEX: [u8; 36] = [
    0xA5, 0xB0, 0xA5, 0xB1, 0xA5, 0xB2, 0xA5, 0xB3, 0xA5, 0xB4, 0xA5, 0xB5, 0xA5, 0xB6, 0xA5, 0xB7, 0xA5, 0xB8, 0xA5,
    0xB9, 0xA3, 0xC1, 0xA3, 0xC2, 0xA3, 0xC3, 0xA3, 0xC4, 0xA3, 0xC5, 0xA3, 0xC6, 0x00, 0x00, 0x00, 0x00,
];

/// Two-byte Hangul symbol alphabet for synthetic guild marks (`Basedef.cpp::g_pGuildMark`).
pub const GUILD_MARK: [u8; 132] = [
    0xA5, 0xB0, 0xA5, 0xB1, 0xA5, 0xB2, 0xA5, 0xB3, 0xA5, 0xB4, 0xA5, 0xB5, 0xA5, 0xB6, 0xA5, 0xB7, 0xA5, 0xB8, 0xA5,
    0xB9, 0xA1, 0xE2, 0xA1, 0xE0, 0xA1, 0xDD, 0xA1, 0xD9, 0xA1, 0xBF, 0xA2, 0xB2, 0xA1, 0xDE, 0xA6, 0xB6, 0xA1, 0xCC,
    0xA5, 0xC8, 0xA2, 0xAF, 0xA1, 0xDB, 0xA2, 0xB7, 0xA2, 0xBF, 0xA2, 0xC1, 0xA2, 0xC2, 0xA2, 0xC3, 0xA2, 0xC4, 0xA2,
    0xD3, 0xA2, 0xD4, 0xA1, 0xC4, 0xA1, 0xD4, 0xA1, 0xF3, 0xA2, 0xB3, 0xA8, 0xCD, 0xA3, 0xC1, 0xA5, 0xC6, 0xA5, 0xCE,
    0xA2, 0xE7, 0xA2, 0xB9, 0xA5, 0xE1, 0xA5, 0xE2, 0xA5, 0xE3, 0xA5, 0xE4, 0xA5, 0xE5, 0xA5, 0xE6, 0xA5, 0xE7, 0xA5,
    0xE8, 0xA5, 0xE9, 0xA5, 0xEA, 0xA5, 0xEB, 0xA5, 0xEC, 0xA5, 0xED, 0xA5, 0xEE, 0xA5, 0xEF, 0xA5, 0xF0, 0xA5, 0xF1,
    0xA5, 0xF2, 0xA5, 0xF3, 0xA5, 0xF4, 0xA5, 0xF5, 0xA5, 0xF6, 0xA5, 0xD7, 0xA5, 0xF8, 0x00, 0x00, 0x00, 0x00,
];

/// Hangul choseong glyphs (`Basedef.cpp::KorFirst`).
pub const KOR_FIRST: [u8; 36] = [
    0xA4, 0xA1, 0xA4, 0xA2, 0xA4, 0xA4, 0xA4, 0xA7, 0xA4, 0xA8, 0xA4, 0xA9, 0xA4, 0xB1, 0xA4, 0xB2, 0xA4, 0xB3, 0xA4,
    0xB5, 0xA4, 0xB6, 0xA4, 0xB7, 0xA4, 0xB8, 0xA4, 0xB9, 0xA4, 0xBA, 0xA4, 0xBB, 0xA4, 0xBC, 0xA4, 0xBD,
];

/// KS X 1001 Hangul syllabic boundary table (`Basedef.cpp::KorIndex`).
pub const KOR_INDEX: [i32; 19] = [
    171, 291, 432, 560, 646, 773, 902, 1031, 1104, 1237, 1353, 1561, 1696, 1770, 1890, 1997, 2103, 2208, 2350,
];

/// Extracts initial Korean jamo index `(temp >> 10) & 31) - 1` (`Basedef.cpp::BASE_GetKorFirst`).
#[must_use]
#[inline]
pub const fn get_kor_first(temp: i32) -> i32 {
    ((temp >> 10) & 31) - 1
}

/// Computes bucket directory key from a player or account name (`Basedef.cpp::BASE_GetFirstKey`).
///
/// ```rust
/// use tmsrv_core::loaders::guild_names::get_first_key;
/// assert_eq!(&get_first_key(b"Alpha"), b"A\0\0\0");
/// assert_eq!(&get_first_key(b"123"), b"etc\0");
/// ```
#[must_use]
pub fn get_first_key(source: &[u8]) -> [u8; 4] {
    let mut out = [0u8; 4];
    let Some(&b0) = source.first() else {
        out[..3].copy_from_slice(b"etc");
        return out;
    };
    if b0.is_ascii_alphabetic() {
        out[0] = b0;
        return out;
    }
    if (b0 as i8) < 0 && source.len() >= 2 {
        let point = (i32::from(b0) - 176) * 94 + i32::from(source[1]) - 161;
        if !(0..2350).contains(&point) {
            out[..3].copy_from_slice(b"etc");
            return out;
        }
        let mut a = 0usize;
        while a < 18 {
            if point < KOR_INDEX[a] {
                break;
            }
            a += 1;
        }
        if a <= 17 {
            out[0] = KOR_FIRST[a * 2];
            out[1] = KOR_FIRST[a * 2 + 1];
            return out;
        }
    }
    out[..3].copy_from_slice(b"etc");
    out
}

/// Server & client guild name directory (`g_pGuildName` + `g_pClientGuildName`).
#[derive(Debug, Clone)]
pub struct GuildNameTable {
    server_names: Vec<[u8; GUILDNAME_LENGTH]>,
    client_names: Vec<[[u8; GUILDNAME_LENGTH]; 4]>,
    pub current_client_group: i32,
}

impl Default for GuildNameTable {
    fn default() -> Self {
        Self::new()
    }
}

impl GuildNameTable {
    /// Allocates zero-initialized server & client guild name tables.
    #[must_use]
    pub fn new() -> Self {
        Self {
            server_names: vec![[0u8; GUILDNAME_LENGTH]; MAX_SERVERGROUP * CLIENT_GUILD_SERVERS * MAX_GUILD],
            client_names: vec![[[0u8; GUILDNAME_LENGTH]; 4]; CLIENT_GUILD_SERVERS * MAX_GUILD],
            current_client_group: -1,
        }
    }

    #[inline]
    fn srv_idx(group: usize, server: usize, guild: usize) -> Option<usize> {
        if group < MAX_SERVERGROUP && server < CLIENT_GUILD_SERVERS && guild < MAX_GUILD {
            Some((group * CLIENT_GUILD_SERVERS + server) * MAX_GUILD + guild)
        } else {
            None
        }
    }

    /// Returns true if a non-empty server guild name exists for `(group, server, guild)`.
    #[must_use]
    pub fn has_server_guild_name(&self, group: usize, server: usize, guild: usize) -> bool {
        Self::srv_idx(group, server, guild).is_some_and(|pos| self.server_names[pos][0] != 0)
    }

    /// Sets a guild name directly at `(group, server, guild)` (truncated cleanly to 11 bytes + NUL).
    pub fn set_server_guild_name(&mut self, group: usize, server: usize, guild: usize, name: &[u8]) {
        if let Some(pos) = Self::srv_idx(group, server, guild) {
            let dst = &mut self.server_names[pos];
            dst.fill(0);
            let n = name.len().min(GUILDNAME_LENGTH - 1);
            dst[..n].copy_from_slice(&name[..n]);
        }
    }

    /// Parses server `Guilds.txt` lines (`BASE_InitializeGuildName`), fixing the C++ `ret[3 + len]` bug.
    pub fn load_server_guilds_bytes(&mut self, raw: &[u8]) {
        for slot in &mut self.server_names {
            slot.fill(0);
        }
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let (t0, r0) = next_ws_token(line);
            let (t1, r1) = next_ws_token(r0);
            let (t2, r2) = next_ws_token(r1);
            let (name_tok, _) = next_ws_token(r2);
            if t0.is_empty() || name_tok.is_empty() {
                break;
            }
            let grp = parse_c_int_bytes(t0);
            let srv = parse_c_int_bytes(t1);
            let gld = parse_c_int_bytes(t2);
            if grp < 0
                || grp as usize >= MAX_SERVERGROUP
                || srv < 0
                || srv as usize >= CLIENT_GUILD_SERVERS
                || gld < 0
                || gld as usize >= MAX_GUILD
            {
                break;
            }
            let len = name_tok.len().min(GUILDNAME_LENGTH - 1);
            let clean_len = if len > 0 && !is_clear_string3(name_tok, len - 1) {
                len - 1
            } else {
                len
            };
            self.set_server_guild_name(grp as usize, srv as usize, gld as usize, &name_tok[..clean_len]);
        }
    }

    /// Parses client sub-guild `Guilds.txt` lines for `group` (`BASE_InitializeClientGuildName`).
    pub fn load_client_guilds_bytes(&mut self, group: i32, raw: &[u8]) {
        for slot in &mut self.client_names {
            for s in slot.iter_mut() {
                s.fill(0);
            }
        }
        self.current_client_group = group;
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let (t0, r0) = next_ws_token(line);
            let (t1, r1) = next_ws_token(r0);
            let (t2, mut rest) = next_ws_token(r1);
            let grp = parse_c_int_bytes(t0);
            let srv = parse_c_int_bytes(t1);
            let gld = parse_c_int_bytes(t2);
            let (s0, r_next) = next_ws_token(rest);
            if grp != group
                || grp < 0
                || grp as usize >= MAX_SERVERGROUP
                || srv < 0
                || srv as usize >= CLIENT_GUILD_SERVERS
                || gld < 0
                || gld as usize >= MAX_GUILD
                || s0.is_empty()
            {
                continue;
            }
            let base = (srv as usize) * MAX_GUILD + (gld as usize);
            rest = r_next;
            let tokens = [
                s0,
                {
                    let (a, b) = next_ws_token(rest);
                    rest = b;
                    a
                },
                {
                    let (a, b) = next_ws_token(rest);
                    rest = b;
                    a
                },
                next_ws_token(rest).0,
            ];
            for (i, tok) in tokens.into_iter().enumerate() {
                let dst = &mut self.client_names[base][i];
                dst.fill(0);
                let n = tok.len().min(GUILDNAME_LENGTH - 1);
                dst[..n].copy_from_slice(&tok[..n]);
            }
        }
    }

    /// Resolves server guild name or deterministic Hangul mark into `out` (`Basedef.cpp::BASE_GetGuildName`).
    pub fn get_guild_name_into(&self, server_group: i32, us_guild: u16, out: &mut [u8; 32]) {
        out.fill(0);
        let server = usize::from(us_guild) / MAX_GUILD;
        let guild = usize::from(us_guild) - (server * MAX_GUILD);
        let Some(pos) = (server_group >= 0)
            .then(|| Self::srv_idx(server_group as usize, server, guild))
            .flatten()
        else {
            return;
        };
        let entry = &self.server_names[pos];
        if entry[0] != 0 {
            out[..GUILDNAME_LENGTH].copy_from_slice(entry);
            for b in out.iter_mut().take(GUILDNAME_LENGTH) {
                if *b == 0 {
                    break;
                }
                if *b == b'_' {
                    *b = b' ';
                }
            }
            return;
        }
        let srv_off = (server * 2).min(GUILD_INDEX.len().saturating_sub(2));
        let hi_off = 2 * ((usize::from(us_guild) / 64) & 63);
        let lo_off = 2 * (usize::from(us_guild) & 63);
        out[0..2].copy_from_slice(&GUILD_INDEX[srv_off..srv_off + 2]);
        out[2] = b'-';
        out[3..5].copy_from_slice(&GUILD_MARK[hi_off..hi_off + 2]);
        out[5..7].copy_from_slice(&GUILD_MARK[lo_off..lo_off + 2]);
    }

    /// Resolves client guild + subguild name safely (`Basedef.cpp::BASE_GetClientGuildName`).
    ///
    /// Fixes swapped `[Server][Guild]` indexing and out-of-bounds `(char*)&g_pGuildSub - 2 + 2 * Sub`.
    #[must_use]
    pub fn get_client_guild_name(&self, server_group: i32, us_guild: u16, sub: i32) -> [u8; 32] {
        let mut out = [0u8; 32];
        let mut pos = 0usize;
        let server = usize::from(us_guild) / MAX_GUILD;
        let guild = usize::from(us_guild) & (MAX_GUILD - 1);
        if let Some(srv_pos) = (server_group >= 0)
            .then(|| Self::srv_idx(server_group as usize, server, guild))
            .flatten()
            && self.server_names[srv_pos][0] != 0
        {
            for &b in &self.server_names[srv_pos] {
                if b == 0 {
                    break;
                }
                out[pos] = if b == b'_' { b' ' } else { b };
                pos += 1;
            }
            if (1..=3).contains(&sub) {
                out[pos] = b'-';
                pos += 1;
                let cname = &self.client_names[server * MAX_GUILD + guild][sub as usize];
                if cname[0] != 0 {
                    for &b in cname {
                        if b == 0 || pos >= out.len() - 1 {
                            break;
                        }
                        out[pos] = b;
                        pos += 1;
                    }
                } else {
                    let s_off = ((sub - 1) * 2) as usize;
                    out[pos..pos + 2].copy_from_slice(&GUILD_SUB[s_off..s_off + 2]);
                }
            }
            return out;
        }
        self.get_guild_name_into(server_group, us_guild, &mut out);
        if (1..=3).contains(&sub) {
            let s_off = ((sub - 1) * 2) as usize;
            let len = out.iter().position(|&b| b == 0).unwrap_or(out.len());
            if len + 2 < out.len() {
                out[len..len + 2].copy_from_slice(&GUILD_SUB[s_off..s_off + 2]);
            }
        }
        out
    }
}
