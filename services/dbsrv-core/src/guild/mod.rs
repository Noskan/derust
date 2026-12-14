//! Guild transfer mapping, DBSrv configuration files, and Prometheus text metrics.
//!
//! Replaces `server/dbsrv/core/Server_Config.cpp` and `ServerMetrics.cpp`, fixing
//! unchecked `FILE*` dereferences, `EOF` scan loops, and `MAX_TRANS` buffer overflows.

pub mod metrics;
pub use metrics::{DbMetrics, MetricEntry};

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::protocol::types::Item;
use crate::protocol::{MAX_TRANS, ProtocolError};

/// Per-guild metadata stored in memory by `DBSrv` (`STRUCT_GUILDINFO`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct GuildInfo {
    /// Guild fame points (reset weekly).
    pub fame: i16,
    /// Kingdom clan identifier.
    pub clan: i8,
    /// Primary server citizen index.
    pub citizen: i8,
    /// Sub-guild 1 name/flag byte.
    pub sub1: i8,
    /// Sub-guild 2 name/flag byte.
    pub sub2: i8,
    /// Sub-guild 3 name/flag byte.
    pub sub3: i8,
}

/// Active cross-server guild transfer mapping (`Trans.txt` in `Server_Config.cpp`).
#[derive(Debug, Default, Clone)]
pub struct GuildTransferTable {
    entries: Vec<(i32, i32)>,
    index: HashMap<(i32, i32), usize>,
}

impl GuildTransferTable {
    /// Creates an empty bounded transfer table (`MAX_TRANS = 20480`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// Number of mapped `(group, guild_id)` transfers currently stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no guild transfer mappings are recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Resolves or allocates a transferred guild ID for `(group, source_guild)` (`ConvertGuildNumber`).
    ///
    /// Encodes the assigned `index + 2 * MAX_TRANS` across `EF_HWORDGUILD` / `EF_LWORDGUILD`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidField`] if the table has reached [`MAX_TRANS`] entries.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use dbsrv_core::guild::GuildTransferTable;
    /// use dbsrv_core::protocol::types::{Item, ItemEffect};
    /// use dbsrv_core::protocol::{EF_HWORDGUILD, EF_LWORDGUILD, MAX_TRANS};
    ///
    /// let mut table = GuildTransferTable::new();
    /// let mut badge = Item::new(508, [
    ///     ItemEffect { effect: EF_HWORDGUILD, value: 0 },
    ///     ItemEffect { effect: EF_LWORDGUILD, value: 42 },
    ///     ItemEffect::default(),
    /// ]);
    /// let target = table.convert_guild_item(1, &mut badge).unwrap();
    /// assert_eq!(target, (MAX_TRANS * 2) as u16);
    /// assert_eq!(badge.guild_id(), target);
    /// ```
    pub fn convert_guild_item(&mut self, group: i32, item: &mut Item) -> Result<u16, ProtocolError> {
        let guild_num = i32::from(item.guild_id());
        let key = (group, guild_num);
        let slot = if let Some(&existing) = self.index.get(&key) {
            existing
        } else {
            if self.entries.len() >= MAX_TRANS {
                return Err(ProtocolError::InvalidField {
                    field: "TransGuild",
                    reason: format!("capacity exceeded ({MAX_TRANS})"),
                });
            }
            let pos = self.entries.len();
            self.entries.push(key);
            self.index.insert(key, pos);
            pos
        };

        let target_guild = (slot + MAX_TRANS * 2) as u16;
        item.set_transferred_guild_id(target_guild);
        Ok(target_guild)
    }

    /// Parses legacy `Trans.txt` text safely, ignoring truncated trailing EOF lines cleanly.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidField`] on malformed count header.
    pub fn parse_trans_txt(text: &str) -> Result<Self, ProtocolError> {
        let mut lines = text.lines();
        let Some(first) = lines.next().map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::new());
        };
        let _declared: usize = first.parse().map_err(|_| ProtocolError::InvalidField {
            field: "Trans.txt",
            reason: format!("invalid count header '{first}'"),
        })?;
        let mut table = Self::new();
        for (i, line) in lines.enumerate().take(MAX_TRANS) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() != 3 {
                break;
            }
            let (Ok(target), Ok(group), Ok(gid)) = (
                parts[0].parse::<usize>(),
                parts[1].parse::<i32>(),
                parts[2].parse::<i32>(),
            ) else {
                break;
            };
            if target != i + MAX_TRANS * 2 {
                break;
            }
            table.entries.push((group, gid));
            table.index.insert((group, gid), i);
        }
        Ok(table)
    }

    /// Formats the transfer table back into canonical `Trans.txt` layout.
    #[must_use]
    pub fn format_trans_txt(&self) -> String {
        let mut out = format!("{}\n", self.entries.len());
        for (i, &(group, gid)) in self.entries.iter().enumerate() {
            let _ = writeln!(out, "{} {} {}", i + MAX_TRANS * 2, group, gid);
        }
        out
    }
}

/// Core DBSrv `Config.txt` values (`Sapphire` betting count and `LastCapsule` sequence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct DbConfig {
    /// Current sapphire war/betting multiplier (`1..=64`).
    pub sapphire: i32,
    /// Last issued character capsule file ID.
    pub last_capsule: u16,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            sapphire: 8,
            last_capsule: 0,
        }
    }
}

impl DbConfig {
    /// Parses `Config.txt` safely (`Sapphire <i32>`, `LastCapsule <u16>`).
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidField`] when values are malformed.
    pub fn parse(text: &str) -> Result<Self, ProtocolError> {
        let mut cfg = Self::default();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some("Sapphire"), Some(v)) => {
                    cfg.sapphire = v.parse().map_err(|_| ProtocolError::InvalidField {
                        field: "Sapphire",
                        reason: format!("invalid integer '{v}'"),
                    })?;
                }
                (Some("LastCapsule"), Some(v)) => {
                    cfg.last_capsule = v.parse().map_err(|_| ProtocolError::InvalidField {
                        field: "LastCapsule",
                        reason: format!("invalid u16 '{v}'"),
                    })?;
                }
                _ => {}
            }
        }
        Ok(cfg)
    }

    /// Formats the configuration into `Config.txt` text.
    #[must_use]
    pub fn format_txt(&self) -> String {
        format!("Sapphire {}\nLastCapsule {}\n", self.sapphire, self.last_capsule)
    }
}
