//! Arquivo de conta do DBSrv (`STRUCT_ACCOUNTFILE`, 8640 bytes) <-> [`model::Account`],
//! além das conversões CP1252 e chaves de unicidade/diretório do jogo.
//!
//! Reutiliza diretamente `dbsrv_core::protocol::account_codec` como fonte única do layout binário.

use dbsrv_core::protocol::account_codec::{decode_account_file, encode_account_file};
use dbsrv_core::serials::SerialSlots;

pub use dbsrv_core::protocol::{
    ACCOUNT_FILE_SIZE, ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_AFFECT, MAX_CARGO, MAX_CARRY, MAX_EQUIP,
    MOB_PER_ACCOUNT, MOB_SIZE, MOBEXTRA_SIZE, NAME_LENGTH,
};

use crate::model::{self, ModelError};

/// Campos do arquivo que não voltam iguais no export (senha, senha numérica e dados pessoais):
/// offset e tamanho dentro de `STRUCT_ACCOUNTFILE`.
pub const NOT_ROUND_TRIPPED: &[(&str, usize, usize)] = &[
    ("AccountPass", 16, 16),
    ("RealName", 32, 24),
    ("SSN1", 56, 4),
    ("SSN2", 60, 4),
    ("Email", 64, 48),
    ("Telephone", 112, 16),
    ("Address", 128, 78),
    ("NumericToken", 206, 6),
];

#[derive(Debug, thiserror::Error)]
pub enum LegacyError {
    #[error("o arquivo de conta tem {0} bytes, esperava {ACCOUNT_FILE_SIZE}")]
    Size(usize),
    #[error("{0}")]
    Invalid(String),
}

impl From<ModelError> for LegacyError {
    fn from(e: ModelError) -> Self {
        Self::Invalid(e.to_string())
    }
}

/// Segredos em texto puro extraídos do arquivo legado durante `w2db import`.
pub struct Secrets {
    pub password: Vec<u8>,
    /// `None` quando a conta não tem senha numérica (`NumericToken[0] == 0xFF` ou `0`).
    pub numeric: Option<Vec<u8>>,
}

fn cstr(b: &[u8]) -> Vec<u8> {
    b.iter().take_while(|&&c| c != 0).copied().collect()
}

/// Lê um arquivo de conta de `8640` bytes usando o codec canônico de `dbsrv-core`.
pub fn decode(b: &[u8]) -> Result<(model::Account, Secrets), LegacyError> {
    if b.len() != ACCOUNT_FILE_SIZE {
        return Err(LegacyError::Size(b.len()));
    }
    let file = decode_account_file(b).map_err(|e| LegacyError::Invalid(e.to_string()))?;
    let password = cstr(&file.info.account_pass);
    let token = file.info.numeric_token;
    let numeric = (token[0] != 0xFF && token[0] != 0).then(|| cstr(&token));
    let account = model::Account::from_account_file(&file, &SerialSlots::default(), 0);
    Ok((account, Secrets { password, numeric }))
}

/// Grava um [`model::Account`] no formato binário de `8640` bytes do DBSrv.
/// Senha e dados pessoais saem zerados; sem senha numérica, `NumericToken[0]` vai em `0xFF`.
pub fn encode(a: &model::Account) -> Result<Vec<u8>, LegacyError> {
    let (file, _) = a.to_account_file()?;
    let mut out = vec![0u8; ACCOUNT_FILE_SIZE];
    encode_account_file(&file, &mut out).map_err(|e| LegacyError::Invalid(e.to_string()))?;
    Ok(out)
}

/// Diretório do arquivo dentro de `account/` e `char/`, como `BASE_GetFirstKey`: primeira letra
/// ASCII ou `etc`. Nomes começando com byte `>= 0x80` são rejeitados.
pub fn first_key(name: &[u8]) -> Result<String, LegacyError> {
    match name.first() {
        Some(c) if c.is_ascii_alphabetic() => Ok((*c as char).to_string()),
        Some(c) if *c >= 0x80 => Err(LegacyError::Invalid("nome começando com byte >= 0x80".into())),
        _ => Ok("etc".to_string()),
    }
}

/// Chave de unicidade de nomes (conta e personagem): maiúsculas ASCII (`W2StrUpper`).
pub fn name_key(name: &[u8]) -> Vec<u8> {
    name.to_ascii_uppercase()
}

// ---------------------------------------------------------------- CP1252

const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}',
    '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}',
    '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// Converte bytes CP1252 do jogo para UTF-8 lossless (os 5 bytes não atribuídos viram controles C1).
pub fn cp1252_to_string(b: &[u8]) -> String {
    b.iter()
        .map(|&c| match c {
            0x80..=0x9F => CP1252_HIGH[(c - 0x80) as usize],
            _ => c as char,
        })
        .collect()
}

/// Converte UTF-8 de volta para bytes CP1252 do jogo.
pub fn string_to_cp1252(s: &str) -> Result<Vec<u8>, LegacyError> {
    s.chars()
        .map(|ch| {
            let u = ch as u32;
            if u < 0x80 || (0xA0..=0xFF).contains(&u) {
                return Ok(u as u8);
            }
            CP1252_HIGH
                .iter()
                .position(|&h| h == ch)
                .map(|i| 0x80 + i as u8)
                .ok_or_else(|| LegacyError::Invalid(format!("caractere {ch:?} fora do CP1252")))
        })
        .collect()
}

#[doc(hidden)]
pub mod testkit {
    //! Contas sintéticas e máscara de bytes verificados no round-trip para testes.
    use super::*;

    const LAYOUT: &str = include_str!("../../../shared/protocol/account_layout.txt");
    const OFF_CHAR: usize = 224;
    const OFF_MOBEXTRA: usize = 6440;
    const SAVE_CELESTIAL_OFF: [usize; 2] = [160, 296];

    pub fn cpp_layout() -> Vec<(String, String, usize, usize)> {
        let mut cur = String::new();
        let mut out = Vec::new();
        for line in LAYOUT.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p[0] == "struct" {
                cur = p[1].to_string();
            } else {
                out.push((
                    cur.clone(),
                    p[0].to_string(),
                    p[1].parse().unwrap(),
                    p[2].parse().unwrap(),
                ));
            }
        }
        out
    }

    pub fn sizes() -> std::collections::HashMap<String, usize> {
        LAYOUT
            .lines()
            .filter_map(|l| l.strip_prefix("struct "))
            .map(|l| {
                let mut p = l.split_whitespace();
                (p.next().unwrap().to_string(), p.next().unwrap().parse().unwrap())
            })
            .collect()
    }

    pub fn padding(st: &str) -> Vec<usize> {
        let size = sizes()[st];
        let mut covered = vec![false; size];
        for (s, _, o, l) in cpp_layout() {
            if s == st {
                covered[o..o + l].iter_mut().for_each(|c| *c = true);
            }
        }
        (0..size).filter(|&i| !covered[i]).collect()
    }

    pub fn round_tripped_mask() -> Vec<bool> {
        let mut m = vec![true; ACCOUNT_FILE_SIZE];
        for i in padding("STRUCT_ACCOUNTFILE") {
            m[i] = false;
        }
        for slot in 0..MOB_PER_ACCOUNT {
            for i in padding("STRUCT_MOB") {
                m[OFF_CHAR + slot * MOB_SIZE + i] = false;
            }
            for off in [44, 92] {
                for i in padding("STRUCT_SCORE") {
                    m[OFF_CHAR + slot * MOB_SIZE + off + i] = false;
                }
            }
            for i in padding("STRUCT_MOBEXTRA") {
                m[OFF_MOBEXTRA + slot * MOBEXTRA_SIZE + i] = false;
            }
            for off in SAVE_CELESTIAL_OFF {
                for i in padding("STRUCT_SCORE") {
                    m[OFF_MOBEXTRA + slot * MOBEXTRA_SIZE + off + 20 + i] = false;
                }
            }
        }
        for &(_, o, l) in NOT_ROUND_TRIPPED {
            m[o..o + l].iter_mut().for_each(|c| *c = false);
        }
        m
    }

    /// Conta com bytes pseudoaleatórios em todo campo (padding zerado), com nomes válidos.
    pub fn random_account(seed: u64, empty_slot: usize) -> Vec<u8> {
        let mask = round_tripped_mask();
        let mut x = seed;
        let mut b: Vec<u8> = (0..ACCOUNT_FILE_SIZE)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if mask[i] { x as u8 } else { 0 }
            })
            .collect();
        let put_name = |b: &mut Vec<u8>, off: usize, n: &[u8]| {
            b[off..off + 16].fill(0);
            b[off..off + n.len()].copy_from_slice(n);
        };
        put_name(&mut b, 0, b"CONTA");
        for slot in 0..MOB_PER_ACCOUNT {
            put_name(
                &mut b,
                OFF_CHAR + slot * MOB_SIZE,
                format!("Heroi{slot}\u{e9}").as_bytes(),
            );
        }
        b[OFF_CHAR + empty_slot * MOB_SIZE..OFF_CHAR + empty_slot * MOB_SIZE + 16].fill(0);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;

    #[test]
    fn round_trip_random_accounts() {
        let mask = round_tripped_mask();
        for seed in 1..=64u64 {
            let src = random_account(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), (seed % 4) as usize);
            let (acc, secrets) = decode(&src).unwrap();
            assert_eq!(acc.characters.len(), 3);
            assert_eq!(acc.empty_slots.len(), 1);
            assert_eq!(secrets.password, cstr(&src[16..32]));
            let out = encode(&acc).unwrap();
            for i in 0..ACCOUNT_FILE_SIZE {
                if mask[i] {
                    assert_eq!(out[i], src[i], "semente {seed}: byte {i} mudou");
                } else if !NOT_ROUND_TRIPPED.iter().any(|&(_, o, l)| (o..o + l).contains(&i)) {
                    assert_eq!(out[i], 0, "semente {seed}: padding {i} não ficou zerado");
                }
            }
            let json = serde_json::to_value(&acc).unwrap();
            let back: model::Account = serde_json::from_value(json).unwrap();
            assert_eq!(back, acc);
        }
    }

    #[test]
    fn new_account_marks_numeric_unset() {
        let mut src = vec![0u8; ACCOUNT_FILE_SIZE];
        src[..4].copy_from_slice(b"NOVA");
        src[16..20].copy_from_slice(b"1234");
        src[206] = 0xFF;
        src[5348..5348 + 8].fill(0xFF);
        let (acc, secrets) = decode(&src).unwrap();
        assert!(secrets.numeric.is_none());
        assert!(!acc.numeric_set);
        assert_eq!(acc.empty_slots.len(), 1);
        let out = encode(&acc).unwrap();
        let mut want = src.clone();
        want[16..32].fill(0);
        assert_eq!(out, want);
    }

    #[test]
    fn cp1252_round_trip() {
        let all: Vec<u8> = (1..=255).collect();
        let s = cp1252_to_string(&all);
        assert_eq!(string_to_cp1252(&s).unwrap(), all);
        assert_eq!(cp1252_to_string(b"Jo\xe3o \x80"), "João €");
        assert!(string_to_cp1252("\u{4e2d}").is_err());
    }

    #[test]
    fn first_key_like_dbsrv() {
        assert_eq!(first_key(b"derust").unwrap(), "d");
        assert_eq!(first_key(b"9abc").unwrap(), "etc");
        assert!(first_key(b"\xb0\xa1").is_err());
    }
}
