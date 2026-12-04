//! Rate tables (`SancRate.txt`, `QuestsRate.txt`, `CompRate.txt`) from `server/tmsrv/core/CReadFiles.cpp`.

use super::{next_ws_token, parse_c_int_bytes, trim_c_eol};

/// `SancRate.txt` configuration (`CReadFiles::ReadSancRate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SancRateConfig {
    pub sanc_rate: [[i32; 12]; 3],
    pub sanc_grade: [[i32; 5]; 2],
}

impl Default for SancRateConfig {
    fn default() -> Self {
        Self {
            sanc_rate: [
                [100, 100, 100, 85, 70, 40, 10, 0, 0, 0, 0, 0],
                [100, 100, 100, 100, 100, 80, 70, 70, 50, 60, 0, 0],
                [100, 80, 60, 40, 20, 10, 10, 10, 5, 5, 5, 5],
            ],
            sanc_grade: [[1; 5]; 2],
        }
    }
}

/// `QuestsRate.txt` configuration (`CReadFiles::ReadQuestsRate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestsRateConfig {
    pub quest_coin: [i32; 5],
    pub quest_exp: [[i32; 2]; 5],
    pub quest_level: [[i32; 4]; 5],
}

impl Default for QuestsRateConfig {
    fn default() -> Self {
        Self {
            quest_coin: [2000, 4000, 6000, 8000, 10000],
            quest_exp: [[1000, 500], [2000, 1000], [3000, 1500], [4000, 2000], [5000, 2500]],
            quest_level: [
                [39, 115, 39, 115],
                [115, 190, 115, 190],
                [190, 265, 190, 265],
                [265, 320, 265, 320],
                [320, 350, 320, 350],
            ],
        }
    }
}

/// `CompRate.txt` composition probabilities (`CReadFiles::ReadCompRate`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompRateConfig {
    pub ehre_rate: [i32; 10],
    pub tiny_base: i32,
    pub shany_base: i32,
    pub ailyn_base: i32,
    pub agatha_base: i32,
    pub odin_rate: [i32; 12],
    pub item_sanc_rate_12: [i32; 11],
    pub item_sanc_rate_12_minus: [i32; 4],
    pub anct_chance: [i32; 3],
}

#[inline]
fn is_amago_tag(tag: &[u8]) -> bool {
    let upper: Vec<u8> = tag.iter().map(|b| b.to_ascii_uppercase()).collect();
    matches!(
        upper.as_slice(),
        b"AMAGO" | b"\xC3\x82MAGO" | b"\xC3\xA2MAGO" | b"\xC2MAGO" | b"\xE2MAGO" | b"\xE2\x80\xA0MAGO"
    ) || (upper.len() == 6 && upper[1..] == *b"MAGO" && !upper[0].is_ascii_alphanumeric())
}

impl SancRateConfig {
    /// Parses `SancRate.txt` raw bytes preserving legacy CP1252 `Âmago` tag handling.
    #[must_use]
    pub fn from_bytes(raw: &[u8]) -> Self {
        let mut cfg = Self::default();
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let (s1, r1) = next_ws_token(line);
            let (s2, r2) = next_ws_token(r1);
            let (s3, _) = next_ws_token(r2);
            if s1.is_empty() {
                continue;
            }
            let v2 = parse_c_int_bytes(s2);
            let v3 = parse_c_int_bytes(s3);
            if s1.eq_ignore_ascii_case(b"PO") && (0..12).contains(&v2) && (0..=100).contains(&v3) {
                cfg.sanc_rate[0][v2 as usize] = v3;
            } else if s1.eq_ignore_ascii_case(b"PL") && (0..12).contains(&v2) && (0..=100).contains(&v3) {
                cfg.sanc_rate[1][v2 as usize] = v3;
            } else if is_amago_tag(s1) && (0..12).contains(&v2) && (0..=100).contains(&v3) {
                cfg.sanc_rate[2][v2 as usize] = v3;
            } else if s1.len() == 4
                && (s1[..3].eq_ignore_ascii_case(b"PO_") || s1[..3].eq_ignore_ascii_case(b"PL_"))
                && (0..=9).contains(&v2)
            {
                let row = usize::from(!s1[..3].eq_ignore_ascii_case(b"PO_"));
                if let Some(col) = b"ABCDE".iter().position(|&c| c == s1[3].to_ascii_uppercase()) {
                    cfg.sanc_grade[row][col] = v2;
                }
            }
        }
        cfg
    }
}

impl QuestsRateConfig {
    /// Parses `QuestsRate.txt` raw bytes (`CReadFiles::ReadQuestsRate`).
    #[must_use]
    pub fn from_bytes(raw: &[u8]) -> Self {
        let mut cfg = Self::default();
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let (s1, r1) = next_ws_token(line);
            let (s2, r2) = next_ws_token(r1);
            let (s3, r3) = next_ws_token(r2);
            let (s4, r4) = next_ws_token(r3);
            let (s5, r5) = next_ws_token(r4);
            let (s6, _) = next_ws_token(r5);
            let v2 = parse_c_int_bytes(s2);
            if !(0..5).contains(&v2) {
                continue;
            }
            let idx = v2 as usize;
            if s1.eq_ignore_ascii_case(b"EXP") {
                let (v3, v4) = (parse_c_int_bytes(s3), parse_c_int_bytes(s4));
                if (0..2_000_000_000).contains(&v3) && (0..2_000_000_000).contains(&v4) {
                    cfg.quest_exp[idx] = [v3, v4];
                }
            } else if s1.eq_ignore_ascii_case(b"COIN") {
                let v3 = parse_c_int_bytes(s3);
                if (0..=2_000_000_000).contains(&v3) {
                    cfg.quest_coin[idx] = v3;
                }
            } else if s1.eq_ignore_ascii_case(b"LEVEL") {
                let lvls = [
                    parse_c_int_bytes(s3),
                    parse_c_int_bytes(s4),
                    parse_c_int_bytes(s5),
                    parse_c_int_bytes(s6),
                ];
                if lvls.iter().all(|&l| (0..400).contains(&l)) {
                    cfg.quest_level[idx] = lvls;
                }
            }
        }
        cfg
    }
}

impl CompRateConfig {
    /// Applies `CompRate.txt` entries onto `self`, matching both category (`s1`) and key (`s2`)
    /// case-insensitively while preserving default rates for any keys not present in `raw`.
    pub fn apply_bytes(&mut self, raw: &[u8]) {
        self.apply_bytes_inner(raw, true);
    }

    /// Parses `CompRate.txt` raw bytes (`CReadFiles::ReadCompRate`, strict `s2` case from zero).
    #[must_use]
    pub fn from_bytes(raw: &[u8]) -> Self {
        let mut cfg = Self::default();
        cfg.apply_bytes_inner(raw, false);
        cfg
    }

    fn apply_bytes_inner(&mut self, raw: &[u8], fold_key: bool) {
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let (s1, r1) = next_ws_token(line);
            let (s2, r2) = next_ws_token(r1);
            let (s3, _) = next_ws_token(r2);
            let v3 = parse_c_int_bytes(s3);
            if s1.is_empty() || !(0..=100).contains(&v3) {
                continue;
            }
            let s2_up;
            let k2: &[u8] = if fold_key {
                s2_up = s2.to_ascii_uppercase();
                s2_up.as_slice()
            } else {
                s2
            };
            match s1.to_ascii_uppercase().as_slice() {
                b"EHRE" => match k2 {
                    b"PACOTE_ORI" => self.ehre_rate[1] = v3,
                    b"MISTERIOSA" => self.ehre_rate[2] = v3,
                    b"ESPIRITUAL" => self.ehre_rate[3] = v3,
                    b"AMUNRA" => self.ehre_rate[4] = v3,
                    b"TRAJE_MONTARIA" => self.ehre_rate[6] = v3,
                    b"RETIRAR_TRAJE_MONTARIA" => self.ehre_rate[7] = v3,
                    b"SOUL" => self.ehre_rate[8] = v3,
                    _ => {}
                },
                b"TINY" if k2 == b"CHANCEBASE" => self.tiny_base = v3,
                b"SHANY" if k2 == b"CHANCEBASE" => self.shany_base = v3,
                b"AILYN" if k2 == b"CHANCEBASE" => self.ailyn_base = v3,
                b"AGATHA" if k2 == b"CHANCEBASE" => self.agatha_base = v3,
                b"COMPOSITOR" => match k2 {
                    b"ITEM_+7" => self.anct_chance[0] = v3,
                    b"ITEM_+8" => self.anct_chance[1] = v3,
                    b"ITEM_+9" => self.anct_chance[2] = v3,
                    _ => {}
                },
                b"ODIN" => match k2 {
                    b"ITEM_CELESTIAL" => self.odin_rate[1] = v3,
                    b"ITEM_12_SECRETA" => self.item_sanc_rate_12[0] = v3,
                    b"ITEM_12_REF_0" => self.item_sanc_rate_12[1] = v3,
                    b"ITEM_12_REF_1" => self.item_sanc_rate_12[2] = v3,
                    b"ITEM_12_REF_2" => self.item_sanc_rate_12[3] = v3,
                    b"ITEM_12_REF_3" => self.item_sanc_rate_12[4] = v3,
                    b"ITEM_12_REF_4" => self.item_sanc_rate_12[5] = v3,
                    b"ITEM_12_REF_5" => self.item_sanc_rate_12[6] = v3,
                    b"ITEM_12_REF_6" => self.item_sanc_rate_12[7] = v3,
                    b"ITEM_12_REF_7" => self.item_sanc_rate_12[8] = v3,
                    b"ITEM_12_REF_8" => self.item_sanc_rate_12[9] = v3,
                    b"ITEM_12_REF_9" => self.item_sanc_rate_12[10] = v3,
                    b"ITEM_12_MINUS_12" => self.item_sanc_rate_12_minus[0] = v3,
                    b"ITEM_12_MINUS_13" => self.item_sanc_rate_12_minus[1] = v3,
                    b"ITEM_12_MINUS_14" => self.item_sanc_rate_12_minus[2] = v3,
                    b"ITEM_12_MINUS_15" => self.item_sanc_rate_12_minus[3] = v3,
                    b"PISTA" => self.odin_rate[3] = v3,
                    b"DESTRAVE_LV40" => self.odin_rate[4] = v3,
                    b"PEDRA_DA_FURIA" => self.odin_rate[5] = v3,
                    b"SECRETA_AGUA" => self.odin_rate[6] = v3,
                    b"SECRETA_TERRA" => self.odin_rate[7] = v3,
                    b"SECRETA_SOL" => self.odin_rate[8] = v3,
                    b"SECRETA_VENTO" => self.odin_rate[9] = v3,
                    b"SEMENTE_CRISTAL" => self.odin_rate[10] = v3,
                    b"CAPA_CELESTIAL" => self.odin_rate[11] = v3,
                    _ => {}
                },
                _ => {}
            }
        }
    }
}
