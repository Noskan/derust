//! Startup validation, `serverlist.txt`, `BaseMob`, `Config.txt`, `GuildInfo`, and `Admin.txt` loaders.

use std::fs;
use std::net::{Ipv4Addr, ToSocketAddrs};
use std::path::{Path, PathBuf};

use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::mob_codec::decode_mob;
use dbsrv_core::protocol::{MAX_SERVER, MAX_SERVERGROUP, MOB_SIZE};

use super::server_alert;
use crate::state::DbServerState;

/// Verifies `../../Common/SkillData.csv` (or `../../TMSRV/Run/SkillData.csv`) before opening ports.
pub fn check_skill_data(run_dir: &Path) -> Result<(), String> {
    let common = run_dir.join("../../Common/SkillData.csv");
    let tm = run_dir.join("../../TMSRV/Run/SkillData.csv");
    if common.is_file() || tm.is_file() {
        return Ok(());
    }
    server_alert("There is no file", "SkillData.csv");
    Err("SkillData.csv not found".to_string())
}

/// Resolves `./serverlist.txt` or `../../Common/serverlist.txt` into a `[MAX_SERVERGROUP][MAX_SERVER + 1]` table.
pub fn load_server_list(run_dir: &Path) -> Result<Vec<[String; MAX_SERVER + 1]>, String> {
    let local = run_dir.join("serverlist.txt");
    let common = run_dir.join("../../Common/serverlist.txt");
    let path = if local.is_file() {
        local
    } else if common.is_file() {
        common
    } else {
        server_alert("Can't open server list.txt", "adress");
        return Err("serverlist.txt not found".to_string());
    };
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut table = vec![std::array::from_fn(|_| String::new()); MAX_SERVERGROUP];
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(g_str) = parts.next() else { continue };
        let Some(n_str) = parts.next() else { continue };
        let Some(addr) = parts.next() else { continue };
        let (Ok(group), Ok(num)) = (g_str.parse::<usize>(), n_str.parse::<usize>()) else {
            break;
        };
        if group >= MAX_SERVERGROUP || num > MAX_SERVER {
            break;
        }
        table[group][num] = addr.to_string();
    }
    Ok(table)
}

/// Discovers local host IPv4 addresses matching `getaddrinfo(gethostname())` order.
#[must_use]
pub fn resolve_local_ipv4s() -> Vec<String> {
    let host = fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| fs::read_to_string("/etc/hostname"))
        .unwrap_or_default();
    let host = host.trim();
    let mut ips = Vec::new();
    if !host.is_empty()
        && let Ok(addrs) = (host, 0u16).to_socket_addrs()
    {
        for addr in addrs {
            if let std::net::IpAddr::V4(v4) = addr.ip() {
                let s = v4.to_string();
                if !ips.contains(&s) {
                    ips.push(s);
                }
            }
        }
    }
    if ips.is_empty() {
        ips.push("127.0.0.1".to_string());
    }
    ips
}

/// Matches host IPv4 addresses against column `0` of `serverlist.txt`.
pub fn resolve_server_group(
    table: &[[String; MAX_SERVER + 1]],
    host_ips: &[String],
) -> Result<(usize, [u8; 4]), String> {
    for ip in host_ips {
        for (idx, row) in table.iter().enumerate() {
            if row[0] == *ip
                && let Ok(parsed) = ip.parse::<Ipv4Addr>()
            {
                return Ok((idx, parsed.octets()));
            }
        }
    }
    let first = table.first().map(|r| r[0].as_str()).unwrap_or("");
    server_alert("Can't get Server Group Index LocalIP:", "");
    server_alert(&format!("Can't get Server Group Index TestServerIP: {first}"), first);
    Err(format!("no server group matched host IPs {host_ips:?}"))
}

/// Checks if incoming `TMSrv` peer IP matches `serverlist[server_idx][1..]` or shares `/24` prefix with `local_ip`.
#[must_use]
pub fn find_tmsrv_slot(
    table: &[[String; MAX_SERVER + 1]],
    server_idx: usize,
    local_ip: [u8; 4],
    peer_ip: Ipv4Addr,
) -> Option<usize> {
    let peer_str = peer_ip.to_string();
    let row = table.get(server_idx)?;
    for (slot, entry) in row.iter().enumerate().skip(1) {
        if *entry == peer_str {
            return Some(slot - 1);
        }
    }
    if peer_ip.octets()[..3] == local_ip[..3] || (peer_ip.is_loopback() && Ipv4Addr::from(local_ip).is_loopback()) {
        return row.iter().skip(1).position(|e| !e.is_empty()).or(Some(0));
    }
    None
}

/// Loads `./BaseMob/{TK,FM,BM,HT}` (`4 x 1024` bytes).
pub fn load_base_mobs(run_dir: &Path) -> Result<[Mob; 4], String> {
    const FILES: [(&str, &str); 4] = [
        ("TK", "no TransKnight file"),
        ("FM", "no Foema file"),
        ("BM", "no BeastMaster file"),
        ("HT", "no Huntress file"),
    ];
    let mut mobs: [Mob; 4] = std::array::from_fn(|_| Mob::default());
    for (idx, (name, err_msg)) in FILES.iter().enumerate() {
        let path = run_dir.join("BaseMob").join(name);
        let Ok(raw) = fs::read(&path) else {
            server_alert(err_msg, "BOOTING ERROR");
            return Err(format!("missing {}", path.display()));
        };
        if raw.len() < MOB_SIZE {
            server_alert(err_msg, "BOOTING ERROR");
            return Err(format!("truncated {}", path.display()));
        }
        mobs[idx] = decode_mob(&raw[..MOB_SIZE]);
    }
    Ok(mobs)
}

/// Loads `Config.txt` (`Sapphire`, `LastCapsule`).
pub fn read_config(run_dir: &Path) -> Result<DbConfig, String> {
    let path = run_dir.join("Config.txt");
    let text = fs::read_to_string(&path).map_err(|_| {
        server_alert("cant find Config.txt", "BOOTING ERROR");
        "missing Config.txt".to_string()
    })?;
    let mut cfg = DbConfig {
        sapphire: 8,
        last_capsule: 0,
    };
    for line in text.lines() {
        let mut p = line.split_whitespace();
        match (p.next(), p.next()) {
            (Some("Sapphire"), Some(v)) => {
                if let Ok(n) = v.parse() {
                    cfg.sapphire = n;
                }
            }
            (Some("LastCapsule"), Some(v)) => {
                if let Ok(n) = v.parse() {
                    cfg.last_capsule = n;
                }
            }
            _ => {}
        }
    }
    Ok(cfg)
}

/// Atomically writes `Config.txt` (`tmp` + `rename`) for legacy flat-file mode.
pub fn write_config(run_dir: &Path, cfg: &DbConfig) {
    let body = format!("Sapphire {}\nLastCapsule {}\n", cfg.sapphire, cfg.last_capsule);
    let target = run_dir.join("Config.txt");
    let tmp = run_dir.join(".Config.txt.tmp");
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, &target);
    }
}

/// Reads `../../Common/GuildInfo` (`65536 * 8` bytes).
pub fn read_guild_info(run_dir: &Path, out: &mut [GuildInfo]) {
    let path = run_dir.join("../../Common/GuildInfo");
    let Ok(raw) = fs::read(path) else { return };
    let (chunks, _) = raw.as_chunks::<8>();
    for (dst, chunk) in out.iter_mut().zip(chunks) {
        dst.fame = i16::from_le_bytes([chunk[0], chunk[1]]);
        dst.clan = chunk[2] as i8;
        dst.citizen = chunk[3] as i8;
        dst.sub1 = chunk[4] as i8;
        dst.sub2 = chunk[5] as i8;
        dst.sub3 = chunk[6] as i8;
    }
}

/// Atomically writes `../../Common/GuildInfo` (`tmp` + `rename`) for legacy flat-file mode.
pub fn write_guild_info(run_dir: &Path, guilds: &[GuildInfo]) {
    let path = run_dir.join("../../Common/GuildInfo");
    let Some(parent) = path.parent().filter(|p| p.exists()) else {
        return;
    };
    let mut buf = vec![0u8; guilds.len() * 8];
    let (chunks, _) = buf.as_chunks_mut::<8>();
    for (g, chunk) in guilds.iter().zip(chunks) {
        chunk[..2].copy_from_slice(&g.fame.to_le_bytes());
        chunk[2] = g.clan as u8;
        chunk[3] = g.citizen as u8;
        chunk[4] = g.sub1 as u8;
        chunk[5] = g.sub2 as u8;
        chunk[6] = g.sub3 as u8;
    }
    let tmp = parent.join(".GuildInfo.tmp");
    if fs::write(&tmp, buf).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

/// Applies PostgreSQL world state (`world_config`, `guilds`, and top-500 `characters` ranking)
/// onto [`DbServerState`] at daemon startup.
pub fn apply_world_state_from_db(
    state: &mut DbServerState,
    cfg: Option<DbConfig>,
    guilds: &[w2db::model::GuildRecord],
    ranking: &[w2db::model::RankingSeedRow],
) {
    if let Some(c) = cfg {
        state.config = c;
    }
    for g in guilds {
        let idx = usize::from(g.guild_id);
        if idx < state.guild_info.len() {
            state.guild_info[idx] = g.info;
            state.guild_ally[idx] = g.ally_guild;
            state.guild_war[idx] = g.war_guild;
        }
    }
    for r in ranking {
        let name_bytes = w2db::legacy::string_to_cp1252(&r.name).unwrap_or_else(|_| r.name.as_bytes().to_vec());
        let fixed = crate::wire::write_cstr::<{ dbsrv_core::protocol::NAME_LENGTH }>(&name_bytes);
        let _ = state.ranking.try_insert(
            &fixed,
            r.exp,
            i32::from(r.class_master),
            r.level,
            i32::from(r.class),
            dbsrv_core::ranking::RankConnId::offline(),
        );
    }
}

/// Loads `Admin.txt` credentials `(UPPER_NAME, PASS, LEVEL)`.
pub fn read_admin_list(run_dir: &Path) -> Vec<(String, String, i32)> {
    let Ok(text) = fs::read_to_string(run_dir.join("Admin.txt")) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut p = line.split_whitespace();
            let user = p.next()?.to_ascii_uppercase();
            let pass = p.next()?.to_string();
            let lvl = p.next()?.parse().ok()?;
            Some((user, pass, lvl))
        })
        .collect()
}

/// Initializes [`DbServerState`] from `run_dir` configuration files, failing before socket bind on fatal errors.
pub fn init_state_from_dir(run_dir: &Path) -> Result<DbServerState, String> {
    check_skill_data(run_dir)?;
    let mobs = load_base_mobs(run_dir)?;
    let cfg = read_config(run_dir)?;
    let list = load_server_list(run_dir)?;
    let host_ips = resolve_local_ipv4s();
    let (server_index, local_ip) = resolve_server_group(&list, &host_ips)?;

    let mut state = DbServerState::new(server_index, local_ip);
    state.base_mobs = mobs;
    state.config = cfg;
    state.server_list = list;
    read_guild_info(run_dir, &mut state.guild_info);
    state.admin_credentials = read_admin_list(run_dir);
    Ok(state)
}

/// Picks daemon working directory: keeps `cwd` if it already looks like a `DBSRV/Run` tree
/// (has `./serverlist.txt` or `../../Common/serverlist.txt`), otherwise falls back to `exe.parent()`
/// matching C++ `BASE_InitModuleDir` (`docs/LINUX.md`).
#[must_use]
pub fn resolve_daemon_run_dir(cwd: &Path, exe: Option<&Path>) -> PathBuf {
    if cwd.join("serverlist.txt").is_file() || cwd.join("../../Common/serverlist.txt").is_file() {
        return cwd.to_path_buf();
    }
    if let Some(parent) = exe.and_then(Path::parent)
        && !parent.as_os_str().is_empty()
    {
        return parent.to_path_buf();
    }
    cwd.to_path_buf()
}
