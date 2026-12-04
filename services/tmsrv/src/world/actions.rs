//! Re-entrant [`DeferredAction`] queue drainer for session, world, file, and metric callbacks.

use tmsrv_core::metrics::TmMetricId;
use tmsrv_core::systems::client_message::process_client_message;
use tmsrv_core::systems::imple_admin_lo::process_imple;
use tmsrv_core::systems::item_combine::{do_item_level, set_circlet_sub_god};
use tmsrv_core::systems::item_spawn::{create_item, process_decay_item, put_item, update_world_item};
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::systems::session_core::add_crack_error;
use tmsrv_core::systems::session_lifecycle::{
    char_logout, close_user, do_great_teleport, do_summon, do_teleport, remove_trade, save_user,
};
use tmsrv_core::systems::world_area::do_recall;
use tmsrv_core::systems::world_clear::{clear_area, clear_area_teleport};
use tmsrv_core::systems::world_doors::finish_castle_war;
use tmsrv_core::systems::world_social::remove_party;

use super::loader::{
    rebuild_generator_counts, reload_admin, reload_game_config, reload_guild, reload_macblock, reload_npc_generator,
};
use super::loader_files::{load_read_files, save_game_config, write_guild_state_files};
use super::{TmWorld, actions_sim, dispatch_ext};
use crate::sink::{DeferredAction, LiveSink};

const MAX_DRAIN_ACTIONS: usize = 4096;

fn metric_from_index(id: usize) -> Option<TmMetricId> {
    match id {
        0 => Some(TmMetricId::UsersOnline),
        1 => Some(TmMetricId::Connections),
        2 => Some(TmMetricId::TickMax),
        3 => Some(TmMetricId::TickSeconds),
        4 => Some(TmMetricId::Ticks),
        5 => Some(TmMetricId::Packets),
        6 => Some(TmMetricId::RejectedRead),
        7 => Some(TmMetricId::RejectedShort),
        8 => Some(TmMetricId::ConnectionsRefused),
        9 => Some(TmMetricId::LoginsLimited),
        10 => Some(TmMetricId::BugReports),
        11 => Some(TmMetricId::DbSrvConnected),
        _ => None,
    }
}

/// Drains all queued sink metric increments and re-entrant [`DeferredAction`] entries.
pub fn drain_actions(world: &mut TmWorld, sink: &mut LiveSink) {
    flush_metric_deltas(world, sink);
    let mut steps = 0usize;
    while let Some(act) = sink.actions.pop_front() {
        steps += 1;
        if steps > MAX_DRAIN_ACTIONS {
            sink.push_log(LogChannel::General, "warn,deferred action cap reached", "-system", 0);
            break;
        }
        handle_action(world, sink, act);
        flush_metric_deltas(world, sink);
    }
}

fn flush_metric_deltas(world: &mut TmWorld, sink: &mut LiveSink) {
    for (id, delta) in sink.metric_deltas.drain(..) {
        if let Some(m) = metric_from_index(id) {
            world.client.metrics.add(m, delta);
        }
    }
}

fn handle_action(world: &mut TmWorld, sink: &mut LiveSink, act: DeferredAction) {
    match act {
        DeferredAction::DelegateOpcode { opcode, conn, raw } => {
            dispatch_ext::dispatch_delegated_opcode(world, sink, opcode, conn, &raw);
        }
        DeferredAction::ProcessClientMessage { conn, msg, is_server } => {
            world.with_client_ctx(|c| process_client_message(c, sink, conn, &msg, is_server != 0));
        }
        DeferredAction::DoTeleport { mob, x, y } => world.with_session_ctx(|s| do_teleport(s, sink, mob, x, y)),
        DeferredAction::DoGreatTeleport { mob, x, y } => {
            world.with_session_ctx(|s| do_great_teleport(s, sink, mob, x, y));
        }
        DeferredAction::DoSummon { target, x, y } => world.with_session_ctx(|s| do_summon(s, sink, target, x, y)),
        DeferredAction::DoRecall { conn } => world.with_world_ctx(|w| do_recall(w, sink, conn)),
        DeferredAction::CloseUser { conn } => world.with_session_ctx(|s| close_user(s, sink, conn)),
        DeferredAction::CharLogout { conn } => {
            if conn > 0 && conn < world.users.len() && world.users[conn].mode == tmsrv_core::tables::USER_PLAY {
                world.last_play_pos[conn] = (world.mobs[conn].target_x, world.mobs[conn].target_y);
            }
            world.with_session_ctx(|s| char_logout(s, sink, conn));
        }
        DeferredAction::SaveUser { conn, export } => world.with_session_ctx(|s| save_user(s, sink, conn, export)),
        DeferredAction::RemoveTrade { conn } => world.with_session_ctx(|s| remove_trade(s, sink, conn)),
        DeferredAction::RemoveParty { conn } => world.with_world_ctx(|w| remove_party(w, sink, conn)),
        DeferredAction::ClearArea { x1, y1, x2, y2 } => world.with_world_ctx(|w| clear_area(w, sink, x1, y1, x2, y2)),
        DeferredAction::ClearAreaTeleport { x1, y1, x2, y2, tx, ty } => {
            world.with_world_ctx(|w| clear_area_teleport(w, sink, (x1, y1, x2, y2), (tx, ty)));
        }
        DeferredAction::PutItem { conn, item, stack } => {
            let copy = item;
            let _ = world.with_item_spawn_ctx(|c| put_item(c, sink, conn, &copy, stack));
        }
        DeferredAction::CreateGroundItem {
            x,
            y,
            item,
            rotate,
            create,
        } => {
            let _ = world.with_item_spawn_ctx(|c| create_item(c, sink, x, y, &item, rotate, create));
        }
        DeferredAction::UpdateWorldItem {
            gate,
            prev_state,
            state,
        } => {
            if gate < world.ground_items.len() {
                if let Some(prev) = prev_state {
                    world.ground_items[gate].state = prev;
                }
                let mut h = 0;
                let _ = update_world_item(
                    &mut world.ground_items,
                    &mut world.heights,
                    &world.item_list,
                    sink,
                    gate,
                    state,
                    &mut h,
                );
            }
        }
        DeferredAction::DoItemLevel { conn } => world.with_item_spawn_ctx(|c| do_item_level(c, sink, conn)),
        DeferredAction::SetCircletSubGod { conn } => world.with_item_spawn_ctx(|c| set_circlet_sub_god(c, sink, conn)),
        DeferredAction::ProcessImple { conn, level, cmd } => {
            world.sync_imple_npc_mobs();
            world.with_imple_ctx(|c| process_imple(c, sink, conn, level, cmd.as_bytes()));
            world.runtime.config = world.imple.config.clone();
            world.sync_shared_scalars();
        }
        DeferredAction::ProcessDecayItem => world.with_item_spawn_ctx(|c| process_decay_item(c, sink)),
        DeferredAction::FinishCastleWar => world.with_world_ctx(|w| finish_castle_war(w, sink)),
        DeferredAction::ClearCrown { conn } => {
            if conn < world.mobs.len() && conn > 0 {
                world.mobs[conn].mob.equip[15] = dbsrv_core::protocol::types::Item::empty();
            }
        }
        DeferredAction::WriteGuild | DeferredAction::WriteChallenger => {
            if !sink.read_only {
                write_guild_state_files(world);
            }
        }
        DeferredAction::WriteGameConfig => {
            if !sink.read_only {
                save_game_config(world);
            }
        }
        DeferredAction::ReadMacblock => reload_macblock(world),
        DeferredAction::ReadGuild => reload_guild(world),
        DeferredAction::ReadAdmin => reload_admin(world),
        DeferredAction::ReadNpcGenerator => reload_npc_generator(world, sink, true),
        DeferredAction::RebuildGenerator => rebuild_generator_counts(world, sink),
        DeferredAction::ReloadFiles => {
            reload_game_config(world);
            load_read_files(world, sink);
            world.sync_shared_scalars();
        }
        DeferredAction::InitializeGuildNames => super::loader::reload_guild_names(world),
        DeferredAction::RestartLogs
        | DeferredAction::StartLog
        | DeferredAction::StartChatLog
        | DeferredAction::StartItemLog => {}
        DeferredAction::CloseSocket { conn } => {
            if conn > 0 && conn < world.users.len() {
                world.users[conn].sock_active = false;
            }
        }
        DeferredAction::FlushSocket { .. } | DeferredAction::FlushDbSocket => {}
        DeferredAction::LoopQuit { code } => sink.quit_requested = Some(code),
        DeferredAction::CrackLog { conn, msg } => {
            if conn > 0 && conn < world.users.len() {
                let ip = world.users[conn].ip;
                let tag =
                    String::from_utf8_lossy(crate::sink::cstr_slice(&world.users[conn].account_name)).into_owned();
                sink.push_log(LogChannel::General, &msg, &tag, ip);
            }
        }
        DeferredAction::AddCrackError { conn, val, kind } => {
            let _ = world.with_session_ctx(|s| add_crack_error(s, sink, conn, val, kind));
        }
        DeferredAction::TmReject { motivo } => {
            world.rejects.record_scoped_motivo(&motivo);
        }
        other => actions_sim::handle_sim_action(world, sink, other),
    }
}
