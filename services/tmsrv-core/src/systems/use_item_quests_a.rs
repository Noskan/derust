//! Slice 24 Quest items (`Vol 191`) and Molar do Gargula (`Vol 194`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_emotion, send_etc, send_score};
use crate::entities::progression::check_get_level;
use crate::items::sanc::{get_item_sanc, set_item_sanc};
use crate::items::stack::get_item_amount;
use crate::loaders::language::LangArg;
use crate::packets::use_item_wire::{
    DN_PLAY_QUEST, MsgUseItemWire, NN_LEVEL_LIMIT, NN_LEVEL_LIMIT2, NN_LEVEL_UP, NN_YOUVE_DONE_IT_ALREADY, NS_GETEXP,
};
use crate::systems::item_handlers_state::{get_item_pointer, push_b, push_i};
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, recompute_use_score, send_use_fmt,
    send_use_item_at, send_use_lang,
};
use crate::systems::whisper_state::WhisperLocalTime;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_PARTY, MAX_USER, USER_PLAY};

/// Configurable quest-item XP/coin/level tables (`CReadFiles::QuestCoin`, `QuestExp`, `QuestLevel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestItemTables {
    pub quest_coin: [i32; 5],
    pub quest_exp: [[i32; 2]; 5],
    pub quest_level: [[i32; 4]; 5],
}

impl Default for QuestItemTables {
    fn default() -> Self {
        Self {
            quest_coin: [2000, 4000, 6000, 8000, 10_000],
            quest_exp: [[1000, 500], [2000, 1000], [3000, 1500], [4000, 2000], [5000, 2500]],
            quest_level: [
                [39, 115, 39, 115],
                [115, 190, 115, 190],
                [190, 265, 190, 265],
                [265, 320, 265, 320],
                [320, 350, 320, 350],
            ],
        }
    }
}

/// Predefined Nightmare N party warp coordinates (`Server.cpp::PesaNPosStandard`).
pub const PESA_N_POS: [[i32; 2]; 13] = [[1304, 335]; 13];
/// Predefined Nightmare M fallback party warp coordinates (`Server.cpp::PesaMPosStandard`).
pub const PESA_M_POS: [[i32; 2]; 13] = [[1083, 308]; 13];
/// Predefined Nightmare A party warp coordinates (`Server.cpp::PesaAPosStandard`).
#[rustfmt::skip]
pub const PESA_A_POS: [[i32; 2]; 13] = [
    [1204,152],[1217,155],[1195,175],[1182,174],[1171,190],[1189,196],
    [1209,182],[1226,190],[1230,174],[1247,184],[1224,190],[1211,165],[1209,174],
];

/// Predefined Hunting Scroll teleport destinations (`UseItem_Quests.cpp::HuntingScrolls`).
#[rustfmt::skip]
pub const HUNTING_SCROLLS: [[[i32; 2]; 10]; 6] = [
    [[2370,2106],[2508,2101],[2526,2109],[2529,1882],[2126,1600],[2005,1617],[2241,1474],[1858,1721],[2250,1316],[1989,1755]],
    [[290,3799],[724,3781],[481,4062],[876,4058],[855,3922],[808,3876],[959,3813],[926,3750],[1096,3730],[1132,3800]],
    [[1242,4035],[1264,4017],[1333,3994],[1358,4041],[1462,4033],[1326,3788],[1493,3777],[1437,3741],[1389,3740],[1422,3810]],
    [[1376,1722],[1426,1686],[1381,1861],[1326,1896],[1510,1723],[1543,1726],[1580,1758],[1182,1714],[1634,1727],[1237,1764]],
    [[2367,4024],[2236,4044],[2236,3993],[2209,3989],[2453,4067],[2485,4043],[2537,3897],[2489,3919],[2269,3910],[2202,3866]],
    [[3664,3024],[3582,3007],[3514,3008],[3819,2977],[3517,2889],[3745,2977],[3639,2877],[3650,2727],[3660,2773],[3746,2879]],
];

#[inline]
pub(crate) fn is_any_celestial(cm: i16) -> bool {
    matches!(
        cm,
        CLASS_MASTER_CELESTIAL | CLASS_MASTER_CELESTIAL_CS | CLASS_MASTER_SCELESTIAL
    )
}

#[inline]
fn grant_quest_exp_and_check_level(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    target: usize,
    exp: i32,
    yday: i32,
    msg_before_daylog: bool,
) {
    ctx.sess.world.mobs[target].mob.exp += i64::from(exp);
    if msg_before_daylog {
        send_use_fmt(ctx, sink, target, NS_GETEXP, &[LangArg::Int(exp)]);
    }
    if yday != ctx.sess.world.mobs[target].extra.day_log_year_day {
        ctx.sess.world.mobs[target].extra.day_log_exp = 0;
    }
    ctx.sess.world.mobs[target].extra.day_log_year_day = yday;
    ctx.sess.world.mobs[target].extra.day_log_exp += i64::from(exp);
    if !msg_before_daylog {
        send_use_fmt(ctx, sink, target, NS_GETEXP, &[LangArg::Int(exp)]);
    }
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, target, 14, 3));

    let use_soa = ctx.sess.world.use_soa;
    let w = &mut *ctx.sess.world;
    let lv_res = check_get_level(&mut w.mobs[target], target, w.users, &[], w.item_list, use_soa);
    if lv_res == 4 {
        sink.on_set_circlet_sub_god(target);
        send_use_lang(ctx, sink, target, NN_LEVEL_UP);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, target));
        if ctx.sess.world.mobs[target].extra.class_master == CLASS_MASTER_MORTAL {
            sink.on_do_item_level(target);
        }
    }
    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, target));
}

/// Handles `Vol == 191` quest boxes (`4117..=4121`) with daily `tm_yday` log and party sharing.
pub fn handle_quest_items_191(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    item_idx: i16,
) -> bool {
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    if cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH {
        send_use_lang(ctx, sink, conn, NN_LEVEL_LIMIT2);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let Some(q) = usize::try_from(i32::from(item_idx) - 4117).ok().filter(|&v| v < 5) else {
        return true;
    };
    let qt = &ctx.cfg.quest_tables;
    let (min_lv, max_lv) = if cm == CLASS_MASTER_MORTAL {
        (qt.quest_level[q][0], qt.quest_level[q][1])
    } else {
        (qt.quest_level[q][2], qt.quest_level[q][3])
    };
    let cur_lv = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
    if cur_lv < min_lv || cur_lv >= max_lv {
        send_use_lang(ctx, sink, conn, NN_LEVEL_LIMIT);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let yday = WhisperLocalTime::from_unix_local(ctx.sess.world.state.now_secs, ctx.cfg.tz_offset_secs).yday();
    let q_exp = if cm == CLASS_MASTER_MORTAL {
        qt.quest_exp[q][0]
    } else {
        qt.quest_exp[q][1]
    };
    let q_exp_party = q_exp / 10;

    let m = &mut ctx.sess.world.mobs[conn];
    m.mob.coin = (m.mob.coin + qt.quest_coin[q]).min(2_000_000_000);
    grant_quest_exp_and_check_level(ctx, sink, conn, q_exp, yday, false);

    let mut leader = ctx.sess.world.mobs[conn].leader;
    if leader <= 0 || leader >= MAX_USER as i32 {
        leader = conn as i32;
    }
    let lidx = leader as usize;
    if lidx != conn
        && matches!(
            ctx.sess.world.mobs[lidx].extra.class_master,
            CLASS_MASTER_MORTAL | CLASS_MASTER_ARCH
        )
        && ctx.sess.world.mobs[lidx].mob.current_score.level < 350
        && ctx.sess.world.users[lidx].only_trade == 0
    {
        grant_quest_exp_and_check_level(ctx, sink, lidx, q_exp_party, yday, true);
    }

    for i in 0..MAX_PARTY {
        let pm = i32::from(ctx.sess.world.mobs[lidx].party_list[i]);
        if pm <= 0 || pm >= MAX_USER as i32 {
            continue;
        }
        let pu = pm as usize;
        if ctx.sess.world.users[pu].mode != USER_PLAY || pu == conn {
            continue;
        }
        if matches!(
            ctx.sess.world.mobs[pu].extra.class_master,
            CLASS_MASTER_MORTAL | CLASS_MASTER_ARCH
        ) && ctx.sess.world.mobs[pu].mob.current_score.level < 350
            && ctx.sess.world.users[pu].only_trade == 0
        {
            grant_quest_exp_and_check_level(ctx, sink, pu, q_exp_party, yday, false);
        }
    }

    let iname = ctx
        .sess
        .world
        .item_list
        .get(i32::from(item_idx))
        .map_or(&[][..], |e| cstr_bytes(&e.name));
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,");
    push_b(lb, &mut lp, iname);
    push_b(lb, &mut lp, b" level:");
    push_i(lb, &mut lp, i32::from(ctx.sess.world.mobs[conn].mob.base_score.level));
    push_b(lb, &mut lp, b" classmaster:");
    push_i(lb, &mut lp, i32::from(cm));
    emit_item_log_player(ctx, sink, conn, lp);

    let amt = get_item_amount(
        get_item_pointer(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.sour_type,
            pkt.sour_pos,
        )
        .unwrap_or(&Item::empty()),
    );
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amt);
    send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
    true
}

/// Handles `Vol == 194` (Molar do Gargula): refines `Equip[1..6]` under `+6` to `+6`.
pub fn handle_molar_gargula_194(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) -> bool {
    if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_MORTAL {
        send_use_lang(ctx, sink, conn, NN_LEVEL_LIMIT2);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let lv = ctx.sess.world.mobs[conn].mob.current_score.level;
    if !(199..254).contains(&lv) {
        send_use_lang(ctx, sink, conn, NN_LEVEL_LIMIT);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if ctx.sess.world.mobs[conn].extra.mortal_quests[2] != 0 {
        send_use_lang(ctx, sink, conn, NN_YOUVE_DONE_IT_ALREADY);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    for i in 1..6 {
        if ctx.sess.world.mobs[conn].mob.equip[i].index == 0 {
            continue;
        }
        if get_item_sanc(&ctx.sess.world.mobs[conn].mob.equip[i]) < 6 {
            set_item_sanc(&mut ctx.sess.world.mobs[conn].mob.equip[i], 6, 0);
            send_use_item_at(ctx, sink, conn, ITEM_PLACE_EQUIP, i as i32);
        }
    }
    ctx.sess.world.mobs[conn].extra.mortal_quests[2] = 1;
    recompute_use_score(ctx, conn);
    send_use_fmt(ctx, sink, conn, DN_PLAY_QUEST, &[LangArg::Str(b"Molar do Gargula")]);

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,itemquest molar ");
    push_i(lb, &mut lp, i32::from(ctx.sess.world.mobs[conn].extra.mortal_quests[2]));
    emit_item_log_player(ctx, sink, conn, lp);

    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
    true
}
