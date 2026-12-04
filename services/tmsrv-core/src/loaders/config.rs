//! `gameconfig.txt` runtime configuration parser and writer (`server/tmsrv/core/Server_Config.cpp`).

use std::fmt::Write as _;

use dbsrv_core::protocol::types::{Item, ItemEffect};

use super::{next_ws_token, parse_c_int_bytes, trim_c_eol};

/// Number of `DropBonus` slots in `gameconfig.txt` (`64`).
pub const DROP_BONUS_LEN: usize = 64;
/// Number of `Treasure` box definitions in `gameconfig.txt` (`8`).
pub const TREASURE_COUNT: usize = 8;

/// Single chest drop replacement entry (`STRUCT_TREASURE` from `GameStructs.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TreasureEntry {
    pub source: i16,
    pub targets: [Item; 5],
    pub rates: [i16; 5],
}

/// Complete server runtime configuration parsed from `gameconfig.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameConfig {
    pub ev_index: i32,
    pub ev_delete: i32,
    pub ev_on: i32,
    pub ev_item: i32,
    pub ev_rate: i32,
    pub ev_start_index: i32,
    pub ev_current_index: i32,
    pub ev_end_index: i32,
    pub ev_notice: i32,
    pub double_mode: i32,
    pub dungeon_event: i32,
    pub dead_point: i32,
    pub stat_sapphire: i32,
    pub br_item: i32,
    pub billing: i32,
    pub free_exp: i32,
    pub char_sel_bill: i32,
    pub potion_count: i32,
    pub party_bonus: i32,
    pub guild_board: i32,
    pub drop_bonus: [i32; DROP_BONUS_LEN],
    pub treasures: [TreasureEntry; TREASURE_COUNT],
    pub party_dif: i32,
    pub kefra_live: i32,
    pub g_torre_hour: i32,
    pub rvr_hour: i32,
    pub is_drop_item: i32,
    pub br_hour: i32,
    pub max_nightmare: i32,
    pub potion_delay: i32,
    pub torre_hour: i32,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            ev_index: 0,
            ev_delete: 0,
            ev_on: 0,
            ev_item: 0,
            ev_rate: 0,
            ev_start_index: 0,
            ev_current_index: 0,
            ev_end_index: 0,
            ev_notice: 0,
            double_mode: 0,
            dungeon_event: 0,
            dead_point: 0,
            stat_sapphire: 0,
            br_item: 0,
            billing: 0,
            free_exp: 0,
            char_sel_bill: 0,
            potion_count: 0,
            party_bonus: 0,
            guild_board: 0,
            drop_bonus: [0; DROP_BONUS_LEN],
            treasures: [TreasureEntry::default(); TREASURE_COUNT],
            party_dif: 0,
            kefra_live: 0,
            g_torre_hour: 0,
            rvr_hour: 0,
            is_drop_item: 0,
            br_hour: 0,
            max_nightmare: 0,
            potion_delay: 0,
            torre_hour: 0,
        }
    }
}

fn collect_tokens<const N: usize>(mut line: &[u8]) -> ([&[u8]; N], usize) {
    let mut out = [&[][..]; N];
    let mut count = 0usize;
    while count < N {
        let (tok, rest) = next_ws_token(line);
        if tok.is_empty() {
            break;
        }
        out[count] = tok;
        count += 1;
        line = rest;
    }
    (out, count)
}

impl GameConfig {
    /// Returns baseline default values when `gameconfig.txt` is absent.
    #[must_use]
    pub fn default_legacy() -> Self {
        Self {
            ev_index: 1,
            ev_item: 475,
            ev_rate: 40,
            ev_start_index: 1,
            ev_current_index: 126,
            ev_end_index: 30_000,
            ev_notice: 1,
            dungeon_event: 1,
            stat_sapphire: 30,
            free_exp: 35,
            potion_count: 100,
            party_bonus: 100,
            drop_bonus: [100; DROP_BONUS_LEN],
            party_dif: 250,
            g_torre_hour: 21,
            rvr_hour: 20,
            br_hour: 19,
            max_nightmare: 3,
            potion_delay: 100,
            torre_hour: 22,
            ..Self::default()
        }
    }

    /// Parses `gameconfig.txt` raw bytes (`Server_Config.cpp::ReadConfig`).
    pub fn from_bytes(raw: &[u8]) -> Result<Self, &'static str> {
        let mut lines = raw.split(|&b| b == b'\n').map(trim_c_eol);
        let mut cfg = Self::default();

        if lines.next() != Some(b"Drop Item Event Settings:".as_slice()) {
            return Err("invalid gameconfig Line1");
        }
        let line2 = lines.next().ok_or("missing gameconfig Line2")?;
        let (t2, n2) = collect_tokens::<16>(line2);
        if n2 < 14
            || t2[0] != b"evindex"
            || t2[2] != b"evdelete"
            || t2[4] != b"evon"
            || t2[6] != b"evitem"
            || t2[8] != b"evrate"
            || t2[10] != b"evstart"
        {
            return Err("invalid gameconfig Line2");
        }
        cfg.ev_index = parse_c_int_bytes(t2[1]);
        cfg.ev_delete = parse_c_int_bytes(t2[3]);
        cfg.ev_on = parse_c_int_bytes(t2[5]);
        cfg.ev_item = parse_c_int_bytes(t2[7]);
        cfg.ev_rate = parse_c_int_bytes(t2[9]);
        cfg.ev_start_index = parse_c_int_bytes(t2[11]);
        cfg.ev_current_index = parse_c_int_bytes(t2[12]);
        cfg.ev_end_index = parse_c_int_bytes(t2[13]);
        cfg.ev_notice = if n2 > 14 { parse_c_int_bytes(t2[14]) } else { 0 };

        if lines.next() != Some(b"Etc Event Settings:".as_slice()) {
            return Err("invalid gameconfig Line3");
        }
        let line4 = lines.next().ok_or("missing gameconfig Line4")?;
        let (t4, n4) = collect_tokens::<12>(line4);
        if n4 < 8 || t4[0] != b"double" || t4[2] != b"deadpoint" || t4[4] != b"dungeonevent" || t4[6] != b"statsapphire"
        {
            return Err("invalid gameconfig Line4");
        }
        cfg.double_mode = parse_c_int_bytes(t4[1]);
        cfg.dead_point = parse_c_int_bytes(t4[3]);
        cfg.dungeon_event = parse_c_int_bytes(t4[5]);
        cfg.stat_sapphire = parse_c_int_bytes(t4[7]);
        cfg.br_item = if n4 > 9 { parse_c_int_bytes(t4[9]) } else { 0 };

        if lines.next() != Some(b"Billing Settings:".as_slice()) {
            return Err("invalid gameconfig Line5");
        }
        let line6 = lines.next().ok_or("missing gameconfig Line6")?;
        let (t6, n6) = collect_tokens::<12>(line6);
        if n6 < 4 || t6[0] != b"billmode" || t6[2] != b"freeexp" {
            return Err("invalid gameconfig Line6");
        }
        cfg.billing = parse_c_int_bytes(t6[1]);
        cfg.free_exp = parse_c_int_bytes(t6[3]);
        cfg.char_sel_bill = if n6 > 5 { parse_c_int_bytes(t6[5]) } else { 0 };
        cfg.potion_count = if n6 > 7 { parse_c_int_bytes(t6[7]) } else { 0 };
        let pb = if n6 > 9 { parse_c_int_bytes(t6[9]) } else { 100 };
        cfg.party_bonus = if !(50..=200).contains(&pb) { 100 } else { pb };
        cfg.guild_board = if n6 > 11 { parse_c_int_bytes(t6[11]) } else { 0 };

        if lines.next() != Some(b"Item Drop Bonus Settings:".as_slice()) {
            return Err("invalid gameconfig Line7");
        }
        for row in 0..4usize {
            let row_line = lines.next().ok_or("missing drop bonus row")?;
            let (toks, count) = collect_tokens::<16>(row_line);
            if count < 16 {
                return Err("incomplete drop bonus row");
            }
            for (col, tok) in toks.iter().enumerate() {
                let v = parse_c_int_bytes(tok);
                if !(0..=9999).contains(&v) {
                    return Err("out-of-range drop bonus value");
                }
                cfg.drop_bonus[row * 16 + col] = v;
            }
        }

        if lines.next() != Some(b"Treasure Settings:".as_slice()) {
            return Err("invalid gameconfig Line12");
        }
        for tr in &mut cfg.treasures {
            let l_items = lines.next().ok_or("missing treasure item row")?;
            let (ti, n_ti) = collect_tokens::<26>(l_items);
            if n_ti > 0 {
                tr.source = parse_c_int_bytes(ti[0]) as i16;
                for (i, target) in tr.targets.iter_mut().enumerate().take(5) {
                    let base = 1 + i * 5;
                    if base + 4 < n_ti {
                        *target = Item::new(
                            parse_c_int_bytes(ti[base]) as i16,
                            [
                                ItemEffect {
                                    effect: parse_c_int_bytes(ti[base + 1]) as u8,
                                    value: parse_c_int_bytes(ti[base + 2]) as u8,
                                },
                                ItemEffect {
                                    effect: parse_c_int_bytes(ti[base + 3]) as u8,
                                    value: parse_c_int_bytes(ti[base + 4]) as u8,
                                },
                                ItemEffect::default(),
                            ],
                        );
                    }
                }
            }
            let l_rates = lines.next().ok_or("missing treasure rate row")?;
            let (tr_toks, n_tr) = collect_tokens::<5>(l_rates);
            for (dst, tok) in tr.rates.iter_mut().zip(tr_toks.iter().take(n_tr)) {
                *dst = parse_c_int_bytes(tok) as i16;
            }
        }

        if lines.next() != Some(b"Etc Settings:".as_slice()) {
            return Err("invalid gameconfig Line13");
        }
        let line_etc = lines.next().ok_or("missing Etc Settings values")?;
        let (te, ne) = collect_tokens::<16>(line_etc);
        if ne < 16
            || te[0] != b"partydif"
            || te[2] != b"kefrastatus"
            || te[4] != b"GTorreHour"
            || te[6] != b"RVRHour"
            || te[8] != b"DropItem"
            || te[10] != b"BRHour"
            || te[12] != b"maxNightmare"
            || te[14] != b"PotionDelay"
        {
            return Err("invalid gameconfig Line13 values");
        }
        cfg.party_dif = parse_c_int_bytes(te[1]);
        cfg.kefra_live = parse_c_int_bytes(te[3]);
        cfg.g_torre_hour = parse_c_int_bytes(te[5]);
        cfg.rvr_hour = parse_c_int_bytes(te[7]);
        cfg.is_drop_item = parse_c_int_bytes(te[9]);
        cfg.br_hour = parse_c_int_bytes(te[11]);
        cfg.max_nightmare = parse_c_int_bytes(te[13]);
        cfg.potion_delay = parse_c_int_bytes(te[15]);

        if lines.next() == Some(b"Guerras Settings:".as_slice())
            && let Some(gw_line) = lines.next()
        {
            let (tg, ng) = collect_tokens::<2>(gw_line);
            if ng >= 2 && tg[0] == b"TorreHour" {
                cfg.torre_hour = parse_c_int_bytes(tg[1]);
            }
        }
        Ok(cfg)
    }

    /// Formats [`GameConfig`] in `gameconfig.txt` layout.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = String::with_capacity(1024);
        let _ = writeln!(s, "Drop Item Event Settings:");
        let _ = writeln!(
            s,
            "   evindex {}   evdelete {}   evon {}   evitem {}   evrate {}   evstart {} {} {} {}",
            self.ev_index,
            self.ev_delete,
            self.ev_on,
            self.ev_item,
            self.ev_rate,
            self.ev_start_index,
            self.ev_current_index,
            self.ev_end_index,
            self.ev_notice
        );
        let _ = writeln!(s, "Etc Event Settings:");
        let _ = writeln!(
            s,
            "   double {}   deadpoint {}   dungeonevent {}   statsapphire {}    battleroyal {}",
            self.double_mode, self.dead_point, self.dungeon_event, self.stat_sapphire, self.br_item
        );
        let _ = writeln!(s, "Billing Settings:");
        let _ = writeln!(
            s,
            "   billmode {}   freeexp {}   charselbill {}    potioncount {}   partybonus {}   guildboard {}",
            self.billing, self.free_exp, self.char_sel_bill, self.potion_count, self.party_bonus, self.guild_board
        );
        let _ = writeln!(s, "Item Drop Bonus Settings:");
        for row in 0..4 {
            s.push_str("  ");
            for col in 0..16 {
                let _ = write!(s, " {}", self.drop_bonus[row * 16 + col]);
            }
            s.push('\n');
        }
        let _ = writeln!(s, "Treasure Settings:");
        for t in &self.treasures {
            let _ = write!(s, "{}", t.source);
            for it in &t.targets {
                let _ = write!(
                    s,
                    "  {} {} {} {} {}",
                    it.index, it.effects[0].effect, it.effects[0].value, it.effects[1].effect, it.effects[1].value
                );
            }
            s.push('\n');
            for r in &t.rates {
                let _ = write!(s, " {r}");
            }
            s.push('\n');
        }
        let _ = writeln!(s, "Etc Settings:");
        let _ = writeln!(
            s,
            "   partydif {}   kefrastatus {}   GTorreHour {}   RVRHour {}   DropItem {}   BRHour {}   maxNightmare {}   PotionDelay {}",
            self.party_dif,
            self.kefra_live,
            self.g_torre_hour,
            self.rvr_hour,
            self.is_drop_item,
            self.br_hour,
            self.max_nightmare,
            self.potion_delay
        );
        let _ = writeln!(s, "Guerras Settings:");
        let _ = writeln!(s, "   TorreHour {}", self.torre_hour);
        s.into_bytes()
    }
}
