//! Full disk boot sequence (`boot_from_dir` / `reboot_load`) and live hot-reload commands.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use tmsrv_core::loaders::config::GameConfig;
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::{LanguageTable, load_mobname_bytes};
use tmsrv_core::loaders::level_item::LevelItemTable as RuntimeLevelItemTable;
use tmsrv_core::loaders::npc_gen::parse_npc_gener_bytes;
use tmsrv_core::loaders::runtime_files::{parse_admin_bytes, parse_mac_block_bytes};
use tmsrv_core::loaders::world_tables::{ServerListTable, SummonTable, parse_init_item_csv};
use tmsrv_core::strings::EnglishTable;
use tmsrv_core::systems::item_spawn::{create_item, get_empty_item, update_world_item};
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::systems::spawn::rebuild_generator;
use tmsrv_core::systems::spawn_generate::generate_mob;
use tmsrv_core::systems::world_doors::{set_castle_door, set_coloseum_door, set_coloseum_door2};
use tmsrv_core::tables::effects::{EF_KEYID, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::item_spawn_tables::parse_level_item_bytes;
use tmsrv_core::tables::spell::load_skill_data_csv;
use tmsrv_core::tables::world_event_tables::STATE_LOCKED;
use tmsrv_core::tables::{MAX_GRIDX, MAX_GRIDY, MAX_ITEM};
use tmsrv_core::world::attribute_io::attribute_map_from_bytes;

use super::loader_files::{
    build_npc_gen_runtime, load_read_files, read_common_or_local, reload_guild_state_files, resolve_local_ip_and_group,
    write_common_item_bins, write_init_and_serverlist_bins,
};
use super::{TmWorld, actions};
use crate::runtime::server_alert;
use crate::sink::{LiveSink, cstr_slice};

/// Boots [`TmWorld`] + [`LiveSink`] from `run_dir` (`Main.cpp` + `Server.cpp::Reboot`).
pub fn boot_from_dir(run_dir: PathBuf, start_instant: Instant) -> Result<(TmWorld, LiveSink), String> {
    boot_from_dir_opts(run_dir, start_instant, None, None, false)
}

/// Boots [`TmWorld`] + [`LiveSink`] with optional deterministic virtual clock and read-only mode (no disk writes).
pub fn boot_from_dir_opts(
    run_dir: PathBuf,
    start_instant: Instant,
    virtual_tick_ms: Option<u32>,
    virtual_wall_secs: Option<i64>,
    read_only: bool,
) -> Result<(TmWorld, LiveSink), String> {
    let mut world = TmWorld::new_empty(run_dir.clone(), start_instant);
    let mut sink = LiveSink::new(run_dir, start_instant);
    sink.virtual_tick_ms = virtual_tick_ms;
    sink.virtual_wall_secs = virtual_wall_secs;
    sink.read_only = read_only;
    reboot_load_opts(&mut world, &mut sink, read_only)?;
    Ok((world, sink))
}

/// Loads all Common/Run tables, terrain grids, configs, and initial world entities.
pub fn reboot_load(world: &mut TmWorld, sink: &mut LiveSink) -> Result<(), String> {
    reboot_load_opts(world, sink, false)
}

fn reboot_load_opts(world: &mut TmWorld, sink: &mut LiveSink, read_only: bool) -> Result<(), String> {
    let run_dir = world.run_dir.clone();
    let common_dir = run_dir.join("../../Common");

    let effects = read_common_or_local(&run_dir, "ItemEffect.h")
        .map(|b| EffectTable::parse_header(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();

    let Some(item_csv) = read_common_or_local(&run_dir, "itemlist.csv") else {
        server_alert("There is no file.", "itemlist.csv");
        return Err("missing itemlist.csv".to_owned());
    };
    let mut items = ItemList::new();
    items.apply_csv(&String::from_utf8_lossy(&item_csv), &effects);
    if !read_only {
        write_common_item_bins(&common_dir, &items);
    }
    if let Some(extra_csv) = read_common_or_local(&run_dir, "extraitem.csv") {
        items.apply_csv(&String::from_utf8_lossy(&extra_csv), &effects);
    }
    let items_arc = Arc::new(items);
    world.item_list = Arc::clone(&items_arc);
    sink.item_list = items_arc;

    let Some(skill_raw) = read_common_or_local(&run_dir, "SkillData.csv") else {
        server_alert("There is no file.", "SkillData.csv");
        return Err("missing SkillData.csv".to_owned());
    };
    world.spells = load_skill_data_csv(&String::from_utf8_lossy(&skill_raw));

    if let Some(lang_raw) =
        read_common_or_local(&run_dir, "strdef.txt").or_else(|| fs::read(run_dir.join("Language.txt")).ok())
    {
        world.lang = LanguageTable::from_txt_bytes(&lang_raw);
    }
    if let Some(mobname_raw) = read_common_or_local(&run_dir, "MobName.txt") {
        world.english = EnglishTable::new();
        load_mobname_bytes(&mut world.english, &mobname_raw, 0);
    }
    if let Some(guilds_raw) = read_common_or_local(&run_dir, "Guilds.txt") {
        world.guild_names = GuildNameTable::new();
        world.guild_names.load_server_guilds_bytes(&guilds_raw);
    }
    if let Some(sl_raw) = read_common_or_local(&run_dir, "serverlist.txt") {
        world.server_list = ServerListTable::from_txt_bytes(&sl_raw);
        world.runtime.server_list = world.server_list.clone();
    }
    if let Some(init_raw) = read_common_or_local(&run_dir, "InitItem.csv") {
        world.sec_timer.init_items = parse_init_item_csv(&init_raw);
        let n = world.sec_timer.init_items.len();
        world.sec_timer.dw_init_item = n;
        world.item_handlers.item_spawn.dw_init_item = n as i32;
        world.item_handlers.item_spawn.item_count = (n as i32 + 1).max(100);
    }
    if let Some(lvl_raw) = read_common_or_local(&run_dir, "LevelItem.txt") {
        world.runtime.level_items = RuntimeLevelItemTable::from_bytes(&lvl_raw);
        world.spawn_level_items = parse_level_item_bytes(&lvl_raw);
    }
    let local_summon = run_dir.join("BaseSummon");
    let summon_dir = if local_summon.is_dir() {
        local_summon
    } else {
        common_dir.join("BaseSummon")
    };
    let (summons, max_hps) = SummonTable::load_from_dir(&summon_dir, Some(&world.english));
    world.summon_table = summons;
    let max_copy = max_hps.min(world.summon_max_hp.len());
    for i in 0..max_copy {
        let hp = world.summon_table.get(i).map_or(0, |m| m.current_score.max_hp);
        world.summon_max_hp[i] = hp;
        if i < world.use_item_cfg.summon_max_hp.len() {
            world.use_item_cfg.summon_max_hp[i] = hp;
        }
    }
    if !read_only {
        write_init_and_serverlist_bins(&run_dir, &world.sec_timer.init_items, &world.server_list);
    }
    resolve_local_ip_and_group(world, sink)?;

    if let Some(attr_raw) =
        read_common_or_local(&run_dir, "AttributeMap.dat").or_else(|| fs::read(run_dir.join("AttributeMap.dat")).ok())
    {
        world.attr = attribute_map_from_bytes(&attr_raw);
    }
    let Ok(hm_raw) = fs::read(run_dir.join("heightmap.dat")) else {
        server_alert("Can't read heightmap.dat", "ERROR");
        return Err("missing heightmap.dat".to_owned());
    };
    let expected_hm = MAX_GRIDX * MAX_GRIDY;
    if hm_raw.len() < expected_hm {
        server_alert("Can't read heightmap.dat", "ERROR");
        return Err("short heightmap.dat".to_owned());
    }
    for (dst, &b) in world
        .heights
        .cells_mut()
        .iter_mut()
        .zip(hm_raw.iter().take(expected_hm))
    {
        *dst = b as i8;
    }
    world.heights.apply_attribute(&world.attr, MAX_GRIDX as i32);

    reload_game_config(world);
    reload_npc_generator(world, sink, false);
    load_read_files(world, sink);
    populate_lang_banners(world);
    world.sync_shared_scalars();
    world.sec_timer.sec_counter = 1;
    world.refresh_clock(sink);
    apply_week_mode(world, sink);

    sink.push_log(LogChannel::General, "sys,start server", "-system", 0);
    spawn_initial_world(world, sink);
    actions::drain_actions(world, sink);
    world.sync_imple_npc_mobs();
    world.update_metrics_gauges(sink.db_connected);
    Ok(())
}

fn populate_lang_banners(world: &mut TmWorld) {
    if let Some(r) = world.lang.get_raw(191) {
        let n = r.len().min(world.runtime.msg_reconnect.len() - 1);
        world.runtime.msg_reconnect.fill(0);
        world.runtime.msg_reconnect[..n].copy_from_slice(&r[..n]);
    }
    if let Some(r) = world.lang.get_raw(35) {
        let n = r.len().min(world.runtime.msg_reboot_no_conn.len() - 1);
        world.runtime.msg_reboot_no_conn.fill(0);
        world.runtime.msg_reboot_no_conn[..n].copy_from_slice(&r[..n]);
    }
}

fn apply_week_mode(world: &mut TmWorld, sink: &LiveSink) {
    let now = sink.wall_clock_parts();
    let wday = now.wday;
    let g_day = world.world_state.guild_day;
    let g_hour = world.world_state.guild_hour;
    let prev = if g_day <= 0 { g_day + 6 } else { g_day - 1 };
    let mut mode = 4;
    if wday == prev {
        mode = 5;
    }
    if wday == g_day && now.hour < g_hour {
        mode = 0;
    }
    world.world_state.week_mode = mode;
}

fn spawn_initial_world(world: &mut TmWorld, sink: &mut LiveSink) {
    let init_items = world.sec_timer.init_items.clone();
    let mut locked_ids = Vec::new();
    world.with_item_spawn_ctx(|ctx| {
        for entry in &init_items {
            let item = dbsrv_core::protocol::types::Item {
                index: entry.index,
                ..dbsrv_core::protocol::types::Item::empty()
            };
            let id = get_empty_item(ctx);
            let ok = create_item(
                ctx,
                sink,
                i32::from(entry.pos_x),
                i32::from(entry.pos_y),
                &item,
                i32::from(entry.rotate),
                1,
            );
            if ok && id > 0 && id < MAX_ITEM {
                let key = tmsrv_core::items::ability::get_item_ability(&item, EF_KEYID, ctx.world.item_list);
                if key > 0 && key < 15 {
                    locked_ids.push(id);
                }
            }
        }
    });
    for id in locked_ids {
        let mut h = 0;
        let _ = update_world_item(
            &mut world.ground_items,
            &mut world.heights,
            &world.item_list,
            sink,
            id,
            STATE_LOCKED,
            &mut h,
        );
    }
    world.with_world_ctx(|w| {
        set_coloseum_door(w, sink, 1);
        set_castle_door(w, sink, 1);
        set_coloseum_door2(w, sink, 3);
    });
}

/// Reloads `./gameconfig.txt` and syncs subsystem config mirrors.
pub fn reload_game_config(world: &mut TmWorld) {
    if let Some(raw) = fs::read(world.run_dir.join("gameconfig.txt"))
        .ok()
        .or_else(|| read_common_or_local(&world.run_dir, "gameconfig.txt"))
        && let Ok(cfg) = GameConfig::from_bytes(&raw)
    {
        world.runtime.config = cfg;
        world.runtime.config_ready = 1;
        world.sync_shared_scalars();
    }
}

/// Reloads `./NPCGener.txt`, updates generator templates, and optionally respawns missing mobs.
pub fn reload_npc_generator(world: &mut TmWorld, sink: &mut LiveSink, spawn_missing: bool) {
    let Some(raw) = fs::read(world.run_dir.join("NPCGener.txt"))
        .ok()
        .or_else(|| read_common_or_local(&world.run_dir, "NPCGener.txt"))
    else {
        return;
    };
    let entries = parse_npc_gener_bytes(&raw, false);
    let (rts, resists) = build_npc_gen_runtime(&world.run_dir, &entries, &world.english, &mut sink.npc_template_cache);
    world.sec_timer.npc_gen = entries;
    world.npc_gen_runtime = rts;
    world.npc_gen_resists = resists;
    if spawn_missing {
        let n = world.npc_gen_runtime.len();
        world.with_spawn_ctx(|ctx| {
            rebuild_generator(ctx, sink);
            for i in 0..n {
                if ctx.npc_gen[i].entry.minute_generate != -1
                    && ctx.npc_gen[i].entry.current_num_mob == 0
                    && ctx.npc_gen[i].entry.max_num_mob > 0
                {
                    generate_mob(ctx, sink, i, 0, 0);
                }
            }
        });
    }
    world.sync_imple_npc_mobs();
}

/// Reloads `Guild_<group>_<server>.txt` and `Chall_<group>_<server>.txt`.
pub fn reload_guild(world: &mut TmWorld) {
    reload_guild_state_files(world);
    world.sync_shared_scalars();
}

/// Reloads `Guilds.txt` into `world.guild_names`.
pub fn reload_guild_names(world: &mut TmWorld) {
    if let Some(raw) = read_common_or_local(&world.run_dir, "Guilds.txt") {
        world.guild_names.load_server_guilds_bytes(&raw);
    }
}

/// Reloads `Mac.txt` into `world.session.blocked_macs`.
pub fn reload_macblock(world: &mut TmWorld) {
    if let Some(raw) = read_common_or_local(&world.run_dir, "Mac.txt") {
        world.session.blocked_macs = parse_mac_block_bytes(&raw);
    }
}

/// Reloads `./Admin.txt` into `world.imple.admin_ip`.
pub fn reload_admin(world: &mut TmWorld) {
    if let Ok(raw) = fs::read(world.run_dir.join("Admin.txt")) {
        world.imple.admin_ip = parse_admin_bytes(&raw);
    }
}

/// Recomputes live NPC generator counters (`RebuildGenerator`).
pub fn rebuild_generator_counts(world: &mut TmWorld, sink: &mut LiveSink) {
    world.with_spawn_ctx(|ctx| rebuild_generator(ctx, sink));
    let _ = cstr_slice;
}
