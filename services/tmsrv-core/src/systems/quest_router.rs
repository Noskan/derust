//! NPC quest/dialog dispatcher and mode resolver (`_MSG_Quest.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::items::ability::{get_item_ability_nosanc, get_item_ability_nosanc_soa};
use crate::packets::world_wire::MsgWorldParm2Wire;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_progression_a::handle_quest_progression_a;
use crate::systems::quest_progression_b::handle_quest_progression_b;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NN_CANT_WHEN_AUTO_TRADE, NN_NO_HAVE_QUEST, NPC_AMU_MISTICO, NPC_ARZAN_DRAGON, NPC_BLACKORACLE,
    NPC_CAPAVERDE_TELEPORT, NPC_CAPAVERDE_TRADE, NPC_CARBUNCLE_WIND, NPC_COMP_SEPHI, NPC_EXPLOIT_LEADER,
    NPC_GODGOVERNMENT, NPC_GOLD_DRAGON, NPC_GUARDA_REAL_EVT1, NPC_JEFFI, NPC_JULI_AZRAN_TO_GELO,
    NPC_JULI_GELO_TO_AZRAN, NPC_KIBITA, NPC_KING, NPC_KINGDOM,
    NPC_LIDER_APRENDIZ, NPC_MESTREHAB, NPC_MOLARGARGULA, NPC_MOUNT_MASTER, NPC_PERZEN, NPC_QUEST_CAPAREAL,
    NPC_QUEST_COVEIRO, NPC_QUEST_ELFOS, NPC_QUEST_HIDRA, NPC_QUEST_JARDINEIRO, NPC_QUEST_KAIZEN, NPC_SHAMA,
    NPC_SOBREVIVENTE, NPC_TREINADORNEWBIE1, NPC_TREINADORNEWBIE2, NPC_TREINADORNEWBIE3, NPC_TREINADORNEWBIE4,
    NPC_URNAMMU, NPC_UXMAL, NPC_ZAKUM, WorldQuestContext, WorldQuestSink, emit_wq_log, send_wq_lang,
};
use crate::tables::effects::EF_GRADE0;
use crate::tables::item_list::ItemList;
use crate::tables::{MAX_MOB, MAX_USER};

/// Maps `(npc_merc, npc_grade, equip0)` to canonical `NPC_MODE_*` (`-1` when unmapped, `-2` when `merc == 100` lacks `EF_GRADE0`).
#[must_use]
pub fn resolve_npc_mode(npc_merc: i32, npc_grade: i32, equip0: &Item) -> i32 {
    if npc_merc == 100 {
        if !equip0.effects.iter().any(|e| e.effect == EF_GRADE0) {
            return -2;
        }
        return match npc_grade {
            0 => NPC_QUEST_COVEIRO,
            1 => NPC_QUEST_JARDINEIRO,
            2 => NPC_QUEST_KAIZEN,
            3 => NPC_QUEST_HIDRA,
            4 => NPC_QUEST_ELFOS,
            5 => NPC_LIDER_APRENDIZ,
            7..=10 => NPC_PERZEN,
            11 => NPC_JULI_GELO_TO_AZRAN,
            12 => NPC_JULI_AZRAN_TO_GELO,
            13 => NPC_QUEST_CAPAREAL,
            14 => NPC_CAPAVERDE_TELEPORT,
            15 => NPC_MOLARGARGULA,
            16 => NPC_TREINADORNEWBIE4,
            22 => NPC_SOBREVIVENTE,
            30 => NPC_GUARDA_REAL_EVT1,
            _ => -1,
        };
    }
    match npc_merc {
        4 => NPC_GOLD_DRAGON,
        8 => NPC_CAPAVERDE_TRADE,
        10 => NPC_AMU_MISTICO,
        11 => NPC_EXPLOIT_LEADER,
        12 => NPC_JEFFI,
        13 => NPC_SHAMA,
        14 | 15 => NPC_KING,
        19 => NPC_COMP_SEPHI,
        26 => NPC_KINGDOM,
        30 => NPC_ZAKUM,
        31 => NPC_MESTREHAB,
        36 => NPC_TREINADORNEWBIE1,
        40 => NPC_TREINADORNEWBIE2,
        41 => NPC_TREINADORNEWBIE3,
        58 => NPC_MOUNT_MASTER,
        62 => NPC_ARZAN_DRAGON,
        68 => NPC_GODGOVERNMENT,
        72 => NPC_UXMAL,
        74 => NPC_KIBITA,
        76 => NPC_URNAMMU,
        78 => NPC_BLACKORACLE,
        120 => NPC_CARBUNCLE_WIND,
        _ => -1,
    }
}

#[inline]
fn read_npc_grade(equip0: &Item, list: &ItemList, use_soa: bool) -> i32 {
    if use_soa {
        get_item_ability_nosanc_soa(equip0, EF_GRADE0, list)
    } else {
        get_item_ability_nosanc(equip0, EF_GRADE0, list)
    }
}

/// Processes NPC quest dialog packets (`_MSG_Quest.cpp`).
#[inline(never)]
pub fn exec_msg_quest(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize, raw: &[u8]) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    let Some(pkt) = MsgWorldParm2Wire::decode(raw) else {
        return;
    };
    let npc_index_i32 = pkt.parm1;
    let confirm = pkt.parm2;
    if npc_index_i32 < MAX_USER as i32
        || npc_index_i32 >= MAX_MOB as i32
        || (npc_index_i32 as usize) >= ctx.sess.world.mobs.len()
    {
        return;
    }
    let npc_index = npc_index_i32 as usize;

    let opp = ctx.sess.session.ext[conn].trade_opponent_id;
    if opp != 0 {
        sink.on_remove_trade(opp as usize);
        sink.on_remove_trade(conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        send_wq_lang(ctx, sink, conn, NN_CANT_WHEN_AUTO_TRADE);
        return;
    }

    let npc_merc = i32::from(ctx.sess.world.mobs[npc_index].mob.merchant);
    let equip0 = ctx.sess.world.mobs[npc_index].mob.equip[0];
    let npc_grade = read_npc_grade(&equip0, ctx.sess.world.item_list, ctx.sess.world.use_soa);
    let npc_mode = resolve_npc_mode(npc_merc, npc_grade, &equip0);

    if npc_mode == -2 {
        let npc_name = ctx.sess.world.mobs[npc_index].mob.mob_name;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let mut lp = 0usize;
        let lbuf = &mut *ctx.state.log_buf;
        push_b(lbuf, &mut lp, b"etc,quest npc sem EF_GRADE0: ");
        push_b(lbuf, &mut lp, cstr_bytes(&npc_name));
        emit_wq_log(lbuf, lp, &acc, ip, sink);
        send_wq_lang(ctx, sink, conn, NN_NO_HAVE_QUEST);
        return;
    }
    if npc_mode == -1 {
        send_wq_lang(ctx, sink, conn, NN_NO_HAVE_QUEST);
        return;
    }

    if handle_quest_progression_a(ctx, sink, conn, npc_index, confirm, npc_mode)
        || handle_quest_progression_b(ctx, sink, conn, npc_index, confirm, npc_mode)
        || sink.on_quest_kingdom(conn, npc_index, confirm, npc_mode, npc_merc, npc_grade)
        || sink.on_quest_special(conn, npc_index, confirm, npc_mode, npc_merc, npc_grade)
    {
        return;
    }

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,quest ");
    push_i(lbuf, &mut lp, npc_merc);
    push_b(lbuf, &mut lp, b" ");
    push_i(lbuf, &mut lp, npc_grade);
    emit_wq_log(lbuf, lp, &acc, ip, sink);
}
