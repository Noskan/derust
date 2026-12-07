//! Disk loaders and binary/text table codecs for [`super::TmWorld`].

use std::collections::HashMap;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use tmsrv_core::loaders::binary::{ITEMLIST_RECORD_BYTES, encode_item_list_bin, encode_item_list_entry};
use tmsrv_core::loaders::npc_gen::NpcGenEntry;
use tmsrv_core::loaders::runtime_files::{
    GuildZoneState, parse_admin_bytes, parse_challenger_bytes, parse_mac_block_bytes, parse_mob_merc_bytes,
};
use tmsrv_core::loaders::settings::{QuestsRateConfig, SancRateConfig};
use tmsrv_core::loaders::world_tables::{ServerListTable, encode_init_item_bin};
use tmsrv_core::loaders::{next_ws_token, parse_c_int_bytes, read_mob_bytes, trim_c_eol};
use tmsrv_core::strings::EnglishTable;
use tmsrv_core::systems::spawn_soa::{CastleQuestEntry, NpcGenRuntime};
use tmsrv_core::systems::world_event_state::WorldEventSink;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::{MAX_CARRY, MAX_GUILDZONE, MAX_NPCGENERATOR, MAX_SERVERGROUP, MAX_SERVERNUMBER};

use super::TmWorld;
use crate::runtime::server_alert;
use crate::sink::{LiveSink, cstr_slice};

/// Reads `<run_dir>/../../Common/<rel>` or falls back to `<run_dir>/<rel>`.
pub fn read_common_or_local(run_dir: &Path, rel: &str) -> Option<Vec<u8>> {
    let common = run_dir.join("../../Common").join(rel);
    if let Ok(b) = fs::read(common) {
        return Some(b);
    }
    fs::read(run_dir.join(rel)).ok()
}

/// Writes `../../Common/ExtraItem.bin` and `../../Common/ItemList.bin` matching `BaseLoaders.cpp`.
pub fn write_common_item_bins(common_dir: &Path, list: &ItemList) {
    if !common_dir.is_dir() {
        return;
    }
    let mut extra = Vec::new();
    let mut rec = [0u8; ITEMLIST_RECORD_BYTES];
    for idx in list.populated_indices() {
        if let Some(entry) = list.get(i32::from(idx)) {
            extra.extend_from_slice(&idx.to_le_bytes());
            encode_item_list_entry(entry, &mut rec);
            extra.extend_from_slice(&rec);
        }
    }
    let _ = fs::write(common_dir.join("ExtraItem.bin"), extra);
    let (item_bin, _sum) = encode_item_list_bin(list, 0x0134_3B16, true);
    let _ = fs::write(common_dir.join("ItemList.bin"), item_bin);
}

/// Writes `../../Common/InitItem.bin` and `./serverlist.bin`.
pub fn write_init_and_serverlist_bins(
    run_dir: &Path,
    init_items: &[tmsrv_core::loaders::world_tables::InitItemEntry],
    server_list: &ServerListTable,
) {
    let common = run_dir.join("../../Common");
    if common.is_dir() {
        let _ = fs::write(common.join("InitItem.bin"), encode_init_item_bin(init_items));
    }
    let _ = fs::write(run_dir.join("serverlist.bin"), server_list.encode_bin());
}

/// Builds runtime generator structs + resistance tables using a filename template cache.
pub fn build_npc_gen_runtime(
    run_dir: &Path,
    entries: &[NpcGenEntry],
    english: &EnglishTable,
    cache: &mut HashMap<String, Mob>,
) -> (Vec<NpcGenRuntime>, Vec<[u8; 4]>) {
    let npc_dir = run_dir.join("npc");
    let mut runtimes = Vec::with_capacity(entries.len().min(MAX_NPCGENERATOR));
    let mut resists = Vec::with_capacity(entries.len().min(MAX_NPCGENERATOR));

    let mut load_tpl = |name_bytes: &[u8]| -> Mob {
        let key = String::from_utf8_lossy(cstr_slice(name_bytes)).into_owned();
        if key.is_empty() || key.contains('/') || key.contains('\\') || key.contains("..") {
            return Mob::default();
        }
        if let Some(m) = cache.get(&key) {
            return m.clone();
        }
        let mob = fs::read(npc_dir.join(&key))
            .ok()
            .and_then(|raw| read_mob_bytes(&raw, key.as_bytes(), Some(english)))
            .unwrap_or_default();
        cache.insert(key, mob.clone());
        mob
    };

    for entry in entries.iter().take(MAX_NPCGENERATOR) {
        let leader = load_tpl(&entry.leader_name);
        let follower = load_tpl(&entry.follower_name);
        resists.push([leader.resist[0], leader.resist[1], leader.resist[2], leader.resist[3]]);
        runtimes.push(NpcGenRuntime {
            entry: entry.clone(),
            leader,
            follower,
        });
    }
    (runtimes, resists)
}

/// Parses `Common/Settings/CastleQuest.txt` safely matching `CCastleZakum::ReadCastleQuest`.
#[must_use]
pub fn parse_castle_quest_bytes(raw: &[u8]) -> Vec<CastleQuestEntry> {
    let mut list = Vec::new();
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = trim_c_eol(raw_line);
        if line.is_empty() || line.starts_with(b"//") {
            continue;
        }
        if line[0] == b'#' {
            list.push(CastleQuestEntry::default());
            continue;
        }
        let Some(cur) = list.last_mut() else { continue };
        let (k, rest) = next_ws_token(line);
        let (vtok, _) = next_ws_token(rest);
        let val = parse_c_int_bytes(vtok);
        if k.eq_ignore_ascii_case(b"Mob_Initial:") {
            cur.mob_initial = val;
        } else if k.eq_ignore_ascii_case(b"Mob_End:") {
            cur.mob_end = val;
        } else if k.eq_ignore_ascii_case(b"Boss1:") {
            cur.boss[0] = val;
        } else if k.eq_ignore_ascii_case(b"Boss2:") {
            cur.boss[1] = val;
        } else if k.eq_ignore_ascii_case(b"CoinPrize:") {
            cur.coin_prize = val;
        } else if k.eq_ignore_ascii_case(b"ExpPrize_Mortal:") {
            cur.exp_prize[1] = val;
        } else if k.eq_ignore_ascii_case(b"ExpPrize_Arch:") {
            cur.exp_prize[2] = val;
        } else if k.eq_ignore_ascii_case(b"ExpPrize_Celestial:") {
            cur.exp_prize[3] = val;
            cur.exp_prize[4] = val;
        } else if k.eq_ignore_ascii_case(b"ExpPrize_SubCelestial:") {
            cur.exp_prize[2] = val;
        } else if k.eq_ignore_ascii_case(b"PartyPrize:") {
            cur.party_prize = vtok.eq_ignore_ascii_case(b"ON");
        } else if k.eq_ignore_ascii_case(b"QuestTime:") {
            cur.quest_time = val;
        } else if k.len() > 6 && k[..6].eq_ignore_ascii_case(b"Prize_") && k.ends_with(b":") {
            let slot = parse_c_int_bytes(&k[6..k.len() - 1]);
            if (0..MAX_CARRY as i32).contains(&slot) {
                let mut vals = [0i32; 7];
                let mut r = rest;
                for v in &mut vals {
                    let (t, nxt) = next_ws_token(r);
                    if t.is_empty() {
                        break;
                    }
                    *v = parse_c_int_bytes(t);
                    r = nxt;
                }
                cur.prize[slot as usize] = Item::new(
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
            }
        }
    }
    list
}

/// Resolves `./localip.txt` and matches `(server_group, server_index, db_server_addr)` in `serverlist.txt`.
pub fn resolve_local_ip_and_group(world: &mut TmWorld, sink: &mut LiveSink) -> Result<(), String> {
    let Ok(raw) = fs::read(world.run_dir.join("localip.txt")) else {
        server_alert("Não foi possivel encontrar o arquivo LocalIP.txt", "Erro ao iniciar");
        return Err("missing localip.txt".to_owned());
    };
    let (name_buf, name_len, octets) = tmsrv_core::systems::server_boot::parse_ipv4_c_str(&raw);
    let local_name = &name_buf[..name_len];
    world.runtime.local_ip = octets;
    world.local_ip = Ipv4Addr::from(octets);
    world.imple.local_ip = u32::from_le_bytes(octets);
    world.sec_timer.local_ip = u32::from_le_bytes(octets);

    let mut matched_db = None;
    'outer: for g in 0..MAX_SERVERGROUP {
        for s in 1..MAX_SERVERNUMBER {
            if let Some(entry) = world.server_list.get(g, s)
                && !local_name.is_empty()
                && entry == local_name
            {
                if let Some(db_addr) = world.server_list.get(g, 0) {
                    let s_addr = String::from_utf8_lossy(db_addr).into_owned();
                    let n = db_addr.len().min(31);
                    world.runtime.db_server_addr.fill(0);
                    world.runtime.db_server_addr[..n].copy_from_slice(&db_addr[..n]);
                    matched_db = Some((g as i32, (s as i32) - 1, s_addr));
                }
                break 'outer;
            }
        }
    }
    let Some((grp, srv_idx, db_addr)) = matched_db else {
        server_alert(
            "Não foi possivel pegar o ServerGroup. LocalIP.txt / ServerList.txt",
            "Erro ao iniciar",
        );
        return Err("server group not matched in serverlist.txt".to_owned());
    };
    world.runtime.server_group = grp;
    world.runtime.server_index = srv_idx;
    world.runtime.num_server_in_group = world.runtime.count_group_servers();
    world.runtime.test_server = i32::from(db_addr == "192.168.0.153");
    world.runtime.local_server = i32::from(db_addr == "192.168.0.50");
    world.runtime.db_server_port = 7514;
    world.db_server_addr = db_addr;
    world.db_server_port = 7514;
    world.game_port = 8281;
    let _ = sink;
    Ok(())
}

/// Loads `CReadFiles` runtime files (`MobMerc`, `Admin`, `Mac`, `Guild_*`, `Chall_*`, `Settings/*`, `GuildInfo`).
pub fn load_read_files(world: &mut TmWorld, _sink: &mut LiveSink) {
    if let Some(raw) = read_common_or_local(&world.run_dir, "Settings/MobMerc.txt")
        .or_else(|| fs::read(world.run_dir.join("MobMerc.txt")).ok())
    {
        world.sec_timer.mob_merc = parse_mob_merc_bytes(&raw);
        world.mob_merc_soa.rebuild(&world.sec_timer.mob_merc);
    }
    if let Ok(raw) = fs::read(world.run_dir.join("Admin.txt")) {
        world.imple.admin_ip = parse_admin_bytes(&raw);
    }
    if let Some(raw) = read_common_or_local(&world.run_dir, "Mac.txt") {
        world.session.blocked_macs = parse_mac_block_bytes(&raw);
    }
    reload_guild_state_files(world);
    if let Ok(raw) = fs::read(world.run_dir.join("../../Common/GuildInfo")) {
        let (chunks, _) = raw.as_chunks::<8>();
        for (dst, chunk) in world.guild_info.iter_mut().zip(chunks) {
            dst.fame = i16::from_le_bytes([chunk[0], chunk[1]]);
            dst.clan = chunk[2] as i8;
            dst.citizen = chunk[3] as i8;
            dst.sub1 = chunk[4] as i8;
            dst.sub2 = chunk[5] as i8;
            dst.sub3 = chunk[6] as i8;
        }
    }
    if let Some(raw) = read_common_or_local(&world.run_dir, "Settings/SancRate.txt") {
        let sanc = SancRateConfig::from_bytes(&raw);
        world.use_item_cfg.sanc_rate = sanc.sanc_rate;
        world.use_item_cfg.sanc_grade = sanc.sanc_grade;
    }
    if let Some(raw) = read_common_or_local(&world.run_dir, "Settings/QuestsRate.txt") {
        let q = QuestsRateConfig::from_bytes(&raw);
        world.use_item_cfg.quest_tables.quest_coin = q.quest_coin;
        world.use_item_cfg.quest_tables.quest_exp = q.quest_exp;
        world.use_item_cfg.quest_tables.quest_level = q.quest_level;
    }
    if let Some(raw) = read_common_or_local(&world.run_dir, "Settings/CompRate.txt") {
        world.combine.cfg.comp_rates.apply_bytes(&raw);
    }
    if let Some(raw) = read_common_or_local(&world.run_dir, "Settings/CastleQuest.txt") {
        world.castle_zakum.quests = parse_castle_quest_bytes(&raw);
    }
    if let Ok(raw) = fs::read(world.run_dir.join("biserver.txt")) {
        let s = String::from_utf8_lossy(&raw);
        let mut p = s.split_whitespace();
        if let (Some(h), Some(pt)) = (p.next(), p.next())
            && let Ok(port) = pt.parse::<i32>()
        {
            world.sec_timer.bill_server_addr = h.to_owned();
            world.sec_timer.bill_server_port = port;
            world.imple.bill_server_port = port;
        }
    }
    if let Ok(raw) = fs::read(world.run_dir.join("ItemEffect.h")) {
        let _ = raw;
    }
}

/// Reloads `Guild_<group>_<server>.txt` and `Chall_<group>_<server>.txt` into `world_state` + `whisper`.
pub fn reload_guild_state_files(world: &mut TmWorld) {
    let grp = world.runtime.server_group;
    let srv = world.runtime.server_index;
    let g_name = format!("Guild_{grp}_{srv}.txt");
    if let Some(raw) = read_common_or_local(&world.run_dir, &g_name) {
        let gz = GuildZoneState::from_bytes(&raw);
        world.whisper.guild_counter = gz.guild_counter;
        for z in 0..MAX_GUILDZONE {
            world.world_state.guild_zones[z].charge_guild = gz.charge_guild[z];
            world.world_state.guild_zones[z].challange_guild = gz.challange_guild[z];
            world.world_state.guild_zones[z].tax = gz.tax[z];
            world.world_state.guild_zones[z].charge_clan = gz.charge_clan[z];
            world.world_state.guild_zones[z].charge_count = gz.charge_count[z];
        }
    }
    let c_name = format!("Chall_{grp}_{srv}.txt");
    if let Some(raw) = read_common_or_local(&world.run_dir, &c_name) {
        let bids = parse_challenger_bytes(&raw, 6);
        for (dst, v) in world.world_state.challanger_money.iter_mut().zip(bids) {
            *dst = v;
        }
    }
}

/// Persists `Guild_<group>_<server>.txt` and `ChampionCity_<group>_<server>.txt` on shutdown.
pub fn write_guild_state_files(world: &TmWorld) {
    let grp = world.runtime.server_group;
    let srv = world.runtime.server_index;
    let mut gz = GuildZoneState {
        guild_counter: world.whisper.guild_counter,
        ..GuildZoneState::default()
    };
    for z in 0..MAX_GUILDZONE {
        gz.charge_guild[z] = world.world_state.guild_zones[z].charge_guild;
        gz.challange_guild[z] = world.world_state.guild_zones[z].challange_guild;
        gz.tax[z] = world.world_state.guild_zones[z].tax;
        gz.charge_clan[z] = world.world_state.guild_zones[z].charge_clan;
        gz.charge_count[z] = world.world_state.guild_zones[z].charge_count;
    }
    let common = world.run_dir.join("../../Common");
    let target_dir = if common.is_dir() { &common } else { &world.run_dir };
    let _ = fs::write(target_dir.join(format!("Guild_{grp}_{srv}.txt")), gz.to_bytes());
    let _ = fs::write(
        target_dir.join(format!("ChampionCity_{grp}_{srv}.txt")),
        gz.format_champion_city_bytes(grp, &world.guild_names),
    );
}

/// Persists `gameconfig.txt` in `run_dir`.
pub fn save_game_config(world: &TmWorld) {
    if world.runtime.config_ready == 0 {
        return;
    }
    let bytes = world.runtime.config.to_bytes();
    let _ = fs::write(world.run_dir.join("gameconfig.txt"), bytes);
}

#[allow(dead_code)]
fn _unused_sink_check(_s: &mut dyn WorldEventSink) {}
