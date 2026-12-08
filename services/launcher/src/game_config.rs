//! Leitura e gravação do `Config.bin` do cliente (`SaveUpdatAndConfig` em `client/src/core/NewApp.h`).
//!
//! O `TMProject.exe` lê 30 bytes (`i16` little-endian: `Version` + `Config[14]`):
//! - `Config[0]`: índice 1-based em `stResList` (`6..=10` ou `1..=5`: 640×480 a 1600×1200)
//! - `Config[2]`: volume de efeitos sonoros (`0` = desligado, `1..=100` -> `-2475..=0` centésimos de dB)
//! - `Config[3]`: volume da música (`0` = desligada, `1..=100` -> `-2970..=0` centésimos de dB)
//! - `Config[8]`: modo de exibição (`1` = janela, `0` = tela cheia)
//!
//! Os demais campos e quaisquer bytes extras ao final (o `Config.bin` do Global tem 32 bytes) são
//! preservados ao salvar.

use std::fs;
use std::io;
use std::path::Path;

use crate::manifest::TMP_SUFFIX;

pub const FILE: &str = "Config.bin";
const STRUCT_BYTES: usize = 30;
const DEFAULT_VERSION: i16 = 10526;
const DEFAULT_RAW: [i16; 14] = [8, 2, 40, 40, -1, 57, 2, 1, 1, 1, 0, 0, 0, 1];

/// Resoluções suportadas pela tabela `stResList` de `NewApp::Initialize`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    R640x480,
    R800x600,
    R1024x768,
    R1280x1024,
    R1600x1200,
}

impl Resolution {
    pub const ALL: [Resolution; 5] = [
        Resolution::R640x480,
        Resolution::R800x600,
        Resolution::R1024x768,
        Resolution::R1280x1024,
        Resolution::R1600x1200,
    ];

    pub fn from_code(code: i16) -> Option<Resolution> {
        match code {
            1 | 6 => Some(Resolution::R640x480),
            2 | 7 => Some(Resolution::R800x600),
            3 | 8 => Some(Resolution::R1024x768),
            4 | 9 => Some(Resolution::R1280x1024),
            5 | 10 => Some(Resolution::R1600x1200),
            _ => None,
        }
    }

    pub fn code(self) -> i16 {
        match self {
            Resolution::R640x480 => 6,
            Resolution::R800x600 => 7,
            Resolution::R1024x768 => 8,
            Resolution::R1280x1024 => 9,
            Resolution::R1600x1200 => 10,
        }
    }

    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Resolution::R640x480 => (640, 480),
            Resolution::R800x600 => (800, 600),
            Resolution::R1024x768 => (1024, 768),
            Resolution::R1280x1024 => (1280, 1024),
            Resolution::R1600x1200 => (1600, 1200),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Resolution::R640x480 => "640 × 480",
            Resolution::R800x600 => "800 × 600",
            Resolution::R1024x768 => "1024 × 768",
            Resolution::R1280x1024 => "1280 × 1024",
            Resolution::R1600x1200 => "1600 × 1200",
        }
    }

    pub fn prev(self) -> Resolution {
        let idx = Self::ALL.iter().position(|&r| r == self).unwrap_or(2);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn next(self) -> Resolution {
        let idx = Self::ALL.iter().position(|&r| r == self).unwrap_or(2);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameConfig {
    version: i16,
    raw: [i16; 14],
    trailing: Vec<u8>,
    pub resolution: Resolution,
    pub windowed: bool,
    /// `0..=100` (`0` desliga o som no cliente).
    pub sound: u8,
    /// `0..=100` (`0` desliga a música no cliente).
    pub music: u8,
    /// `true` quando um `Config.bin` binário existente tinha `Config[0]` fora de `1..=10` (como o
    /// `0` do pacote do Global, que indexa `stResList[-1]` no cliente).
    pub needs_repair: bool,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            version: DEFAULT_VERSION,
            raw: DEFAULT_RAW,
            trailing: Vec::new(),
            resolution: Resolution::R1024x768,
            windowed: true,
            sound: 40,
            music: 40,
            needs_repair: false,
        }
    }
}

impl GameConfig {
    /// Lê `dir/Config.bin`, caindo nos padrões se o arquivo não existir ou não tiver 30+ bytes.
    pub fn load(dir: &Path) -> GameConfig {
        let Ok(bytes) = fs::read(dir.join(FILE)) else {
            return GameConfig::default();
        };
        Self::from_bytes(&bytes).unwrap_or_default()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<GameConfig> {
        if bytes.len() < STRUCT_BYTES {
            return None;
        }
        let version = i16::from_le_bytes([bytes[0], bytes[1]]);
        let mut raw = [0i16; 14];
        for (i, slot) in raw.iter_mut().enumerate() {
            let off = 2 + i * 2;
            *slot = i16::from_le_bytes([bytes[off], bytes[off + 1]]);
        }
        let (resolution, needs_repair) = match Resolution::from_code(raw[0]) {
            Some(r) => (r, false),
            None => (Resolution::R1024x768, bytes.len() == STRUCT_BYTES || bytes.len() == 32),
        };
        // Em NewApp.cpp: `if (Config[8] >= 0) m_bwFullScreen = (Config[8] == 0);`
        let windowed = raw[8] != 0;
        let sound = raw[2].clamp(0, 100) as u8;
        let music = raw[3].clamp(0, 100) as u8;
        Some(GameConfig {
            version,
            raw,
            trailing: bytes[STRUCT_BYTES..].to_vec(),
            resolution,
            windowed,
            sound,
            music,
            needs_repair,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut raw = self.raw;
        raw[0] = self.resolution.code();
        raw[2] = i16::from(self.sound.min(100));
        raw[3] = i16::from(self.music.min(100));
        raw[8] = i16::from(self.windowed);

        let mut out = Vec::with_capacity(STRUCT_BYTES + self.trailing.len());
        out.extend_from_slice(&self.version.to_le_bytes());
        for v in raw {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.trailing);
        out
    }

    /// Grava `dir/Config.bin` atomicamente via arquivo temporário.
    pub fn save(&mut self, dir: &Path) -> io::Result<()> {
        let target = dir.join(FILE);
        let tmp = dir.join(format!("{FILE}{TMP_SUFFIX}"));
        fs::write(&tmp, self.to_bytes())?;
        fs::rename(&tmp, &target)?;
        self.needs_repair = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_unknown_fields_and_global_trailing_bytes() {
        // Layout real de build/derust-cliente/Derust/Config.bin (32 bytes, 16 i16).
        let shorts: [i16; 16] = [10526, 0, 2, 40, 40, -1, 51, 1, 0, 1, 0, 0, 1, 0, 0, 3];
        let mut raw_bytes = Vec::new();
        for s in shorts {
            raw_bytes.extend_from_slice(&s.to_le_bytes());
        }

        let mut cfg = GameConfig::from_bytes(&raw_bytes).expect("32 bytes válidos");
        assert!(cfg.needs_repair, "Config[0] == 0 do Global deve marcar reparo");
        assert_eq!(cfg.resolution, Resolution::R1024x768);
        assert!(cfg.windowed);
        assert_eq!(cfg.sound, 40);
        assert_eq!(cfg.music, 40);

        cfg.resolution = Resolution::R1280x1024;
        cfg.windowed = false;
        cfg.sound = 75;
        cfg.music = 0;

        let saved = cfg.to_bytes();
        assert_eq!(saved.len(), 32, "preserva os 2 bytes finais do Global");
        assert_eq!(&saved[30..32], &3i16.to_le_bytes());

        let reread = GameConfig::from_bytes(&saved).unwrap();
        assert!(!reread.needs_repair);
        assert_eq!(reread.resolution, Resolution::R1280x1024);
        assert!(!reread.windowed);
        assert_eq!(reread.sound, 75);
        assert_eq!(reread.music, 0);
        // Campos não expostos na UI (ex.: brilho = 51 em Config[5], DXT = 1 em Config[11]) intocados.
        assert_eq!(reread.raw[5], 51);
        assert_eq!(reread.raw[11], 1);
    }

    #[test]
    fn save_and_load_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = GameConfig::load(dir.path());
        assert_eq!(cfg, GameConfig::default());

        cfg.resolution = Resolution::R800x600;
        cfg.sound = 100;
        cfg.save(dir.path()).unwrap();

        let loaded = GameConfig::load(dir.path());
        assert_eq!(loaded.resolution, Resolution::R800x600);
        assert_eq!(loaded.sound, 100);
        assert!(loaded.windowed);
    }

    #[test]
    fn resolution_cycle_and_legacy_codes() {
        assert_eq!(Resolution::from_code(2), Some(Resolution::R800x600));
        assert_eq!(Resolution::from_code(7), Some(Resolution::R800x600));
        assert_eq!(Resolution::R640x480.prev(), Resolution::R1600x1200);
        assert_eq!(Resolution::R1600x1200.next(), Resolution::R640x480);
    }
}
