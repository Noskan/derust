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
    /// Loads `gameconfig.txt`, `LevelItem.txt`, and `serverlist.bin` (falling back to
    /// `Common/serverlist.txt` on freshly built game-trees) from `<tree>`.
    pub fn load_game_tree(tree_path: &Path) -> io::Result<Self> {
        let run = tree_path.join("TMSRV").join("Run");
        let gameconfig = fs::read(run.join("gameconfig.txt"))?;
        let level_item = fs::read(run.join("LevelItem.txt"))?;
        let (server_list_bin, base_server_list) = match fs::read(run.join("serverlist.bin")) {
            Ok(bin) => {
                let parsed = ServerListTable::decode_bin(&bin);
                (bin, parsed)
            }
            Err(_) => {
                let txt = fs::read(tree_path.join("Common").join("serverlist.txt"))?;
                let parsed = ServerListTable::from_txt_bytes(&txt);
                let bin = parsed.encode_bin();
                (bin, parsed)
            }
        };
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
