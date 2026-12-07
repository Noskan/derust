#![forbid(unsafe_code)]
//! Regression tests for `TMSrv` production boot, combine rates, `InitItem` gate persistence,
//! gate heightmap updates, and exact language-ID rejection attribution.

use std::path::PathBuf;
use std::time::Instant;

use tmsrv::world::actions::drain_actions;
use tmsrv::world::dispatch::tick_sec;
use tmsrv::world::loader::boot_from_dir_opts;
use tmsrv_core::dispatch::unicast::send_client_lang;
use tmsrv_core::items::ability::get_item_ability;
use tmsrv_core::packets::item_wire::MSG_BUY_OPCODE;
use tmsrv_core::systems::world_event_state::WorldEventSink;
use tmsrv_core::tables::effects::EF_KEYID;
use tmsrv_core::tables::world_event_tables::STATE_LOCKED;
use tmsrv_core::tables::{MAX_ITEM, STATE_OPEN};

fn repo_game_tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree")
}

#[test]
fn boot_applies_comprate_preserves_locked_gates_and_updates_gate_state() {
    let tree = repo_game_tree();
    if !tree.join("TMSRV/Run/heightmap.dat").is_file() {
        return;
    }

    let (mut world, mut sink) = boot_from_dir_opts(
        tree.join("TMSRV/Run"),
        Instant::now(),
        Some(1000),
        Some(1_700_000_000),
        true,
    )
    .expect("boot read-only");

    // 1. Settings/CompRate.txt and Settings/QuestsRate.txt must populate runtime configs on boot.
    assert_eq!(world.combine.cfg.comp_rates.ehre_rate[8], 100);
    assert_eq!(world.combine.cfg.comp_rates.odin_rate[3], 100);
    assert_eq!(world.combine.cfg.comp_rates.tiny_base, 15);
    assert_eq!(world.combine.cfg.comp_rates.shany_base, 20);
    assert_eq!(world.combine.cfg.comp_rates.odin_rate[1], 5);
    assert_eq!(world.use_item_cfg.quest_tables.quest_coin[0], 4000);
    assert_eq!(
        world.use_item_cfg.quest_tables.quest_exp,
        [
            [30_000, 30_000],
            [40_000, 40_000],
            [250_000, 250_000],
            [500_000, 500_000],
            [800_000, 800_000],
        ]
    );

    // 2. InitItem locked gates must survive ProcessDecayItem (dw_init_item synced to item_spawn).
    assert!(world.item_handlers.item_spawn.dw_init_item > 0);
    for _ in 0..120 {
        let _ = sink.advance_virtual_tick_ms(500);
        world.refresh_clock(&sink);
        tick_sec(&mut world, &mut sink);
    }

    let gate = (1..MAX_ITEM)
        .find(|&i| {
            let g = &world.ground_items[i];
            g.mode != 0
                && g.state == STATE_LOCKED
                && get_item_ability(&g.item, EF_KEYID, &world.item_list) > 0
                && get_item_ability(&g.item, EF_KEYID, &world.item_list) < 15
        })
        .expect("locked InitItem gate must survive 60s of ProcessDecayItem");

    // 3. Opening a locked gate returns 1 and updates heightmap; re-opening an already-open gate returns 0.
    let mut h = 0;
    let first = sink.on_update_world_item(&mut world.ground_items, gate, STATE_OPEN, &mut h);
    assert_eq!(first, 1);
    drain_actions(&mut world, &mut sink);
    assert_eq!(world.ground_items[gate].state, STATE_OPEN);

    let second = sink.on_update_world_item(&mut world.ground_items, gate, STATE_OPEN, &mut h);
    assert_eq!(second, 0, "already-open gate must not re-broadcast");

    // 4. send_client_lang records exact Language.txt ID (113 Not_Enough_Money vs 83 Havent_Money_So_Much).
    world.rejects.reset();
    let saved = world.rejects.push_scope(1, MSG_BUY_OPCODE as u16, true);
    world.with_world_ctx(|w| w.with_dispatch(|dw| send_client_lang(dw, &mut sink, 1, 113)));
    world.rejects.pop_scope(saved);
    assert_eq!(world.rejects.count("Buy", Some("Not_Enough_Money")), 1);
    assert_eq!(world.rejects.count("Buy", Some("Havent_Money_So_Much")), 0);
}
