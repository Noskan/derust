//! Real `game-tree` fixture loader for TMSrv Slice 26 differential parity & benchmarks.

use std::fs;
use std::io;
use std::path::Path;

use crate::loaders::world_tables::ServerListTable;

/// Real unmodified assets loaded from `build/linux/game-tree/TMSRV/Run`.
#[derive(Debug, Clone)]
pub struct Slice26GameData {
    pub gameconfig: Vec<u8>,
    pub level_item: Vec<u8>,
    pub server_list_bin: Vec<u8>,
    pub base_server_list: ServerListTable,
    pub group0_ip: [u8; 64],
}

impl Slice26GameData {
    /// Loads `gameconfig.txt`, `LevelItem.txt`, and `serverlist.bin` from `<tree>/TMSRV/Run`.
    pub fn load_game_tree(tree_path: &Path) -> io::Result<Self> {
        let run = tree_path.join("TMSRV").join("Run");
        let gameconfig = fs::read(run.join("gameconfig.txt"))?;
        let level_item = fs::read(run.join("LevelItem.txt"))?;
        let server_list_bin = fs::read(run.join("serverlist.bin"))?;
        let base_server_list = ServerListTable::decode_bin(&server_list_bin);
        let mut group0_ip = [0u8; 64];
        if let Some(ip) = base_server_list.get(0, 1) {
            let n = ip.len().min(63);
            group0_ip[..n].copy_from_slice(&ip[..n]);
        }
        Ok(Self {
            gameconfig,
            level_item,
            server_list_bin,
            base_server_list,
            group0_ip,
        })
    }
}
