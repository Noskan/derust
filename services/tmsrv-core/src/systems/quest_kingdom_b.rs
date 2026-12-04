//! Kingdom quest NPCs part B: `URNAMMU`, `UXMAL`, `ARZAN_DRAGON`, `EXPLOIT_LEADER`, `GODGOVERNMENT`.

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::send_etc;
use crate::entities::{get_cur_kill, get_pk_point, set_cur_kill, set_pk_point};
use crate::items::inventory::next_carry;
use crate::items::sanc::get_item_sanc;
use crate::loaders::language::LangArg;
use crate::packets::builders::build_create_mob;
use crate::packets::quest_wire::{
    DN_NEEDFAME, NN_GIVE_YOU_SOME_REWARD, NN_GUARD_THIS_VILLAGE, NN_MOREKILLPOINT, NN_MY_KING_BLESS1,
    NN_NEED_5_MATERIALS, NN_NIGHT_ALREADY, NN_NIGHT_LIMITED, NN_PARTY_LEADER_ONLY, NN_SNOWIMP_CREATE_SUCCESS,
    NN_SNOWIMP_NEED_2MGOLD, NN_TICKET_USED, NN_WATCHING_TOWN_AWARDED, SN_ALL_VILLAGERS_THANKS_YOUR,
};
use crate::packets::world_wire::{SN_NEEDCLASS, SN_WANTEQUIPITEM};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_ext_state::{
    QuestExtContext, QuestExtSink, clear_ext_carry_slot, multicast_ext_mob_aoi, put_ext_item, quest_local_time,
};
use crate::systems::quest_kingdom_a::send_eq_item;
use crate::systems::world_event_state::{copy_cstr_truncate, cstr_bytes};
use crate::systems::world_quest_state::{
    NPC_ARZAN_DRAGON, NPC_EXPLOIT_LEADER, NPC_GODGOVERNMENT, NPC_URNAMMU, NPC_UXMAL, SN_BRINGITEM, send_wq_emotion,
    send_wq_fmt_client, send_wq_lang, send_wq_say_fmt, send_wq_say_lang,
};
use crate::tables::effects::EF_SANC;
use crate::tables::item_spawn_tables::{BONUS_TYPE, BONUS_VALUE};
use crate::tables::item_tables::{BASE_SIDCHM, CLASS_MASTER_CELESTIAL_CS};
use crate::tables::{MAX_CARRY, MSG_CREATE_MOB_OPCODE};

fn handle_urnammu(ctx: &mut QuestExtContext<'_, '_, '_, '_>, sink: &mut dyn QuestExtSink, conn: usize) {
    if ctx.wq.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_CELESTIAL_CS {
        send_wq_fmt_client(ctx.wq, sink, conn, SN_NEEDCLASS, &[LangArg::Str(b"Sub Celestial")]);
        return;
    }
    let eq11 = ctx.wq.sess.world.mobs[conn].mob.equip[11].index;
    if !(1760..=1763).contains(&eq11) {
        send_wq_fmt_client(
            ctx.wq,
            sink,
            conn,
            SN_WANTEQUIPITEM,
            &[LangArg::Str(b"o Sephirot da classe escolhida")],
        );
        return;
    }
    if ctx.wq.sess.world.mobs[conn].extra.fame < 2000 {
        send_wq_fmt_client(ctx.wq, sink, conn, DN_NEEDFAME, &[LangArg::Int(2000)]);
        return;
    }
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let cls_orig = usize::from(ctx.wq.sess.world.mobs[conn].mob.class);
    let (target_cls, lvl) = (
        i32::from(eq11 - 1760),
        i32::from(ctx.wq.sess.world.mobs[conn].mob.base_score.level),
    );
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,change SubClass class:");
    push_i(lb, &mut lp, cls_orig as i32);
    push_b(lb, &mut lp, b" to ");
    push_i(lb, &mut lp, target_cls);
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" level:");
    push_i(lb, &mut lp, lvl);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);

    let m = &mut ctx.wq.sess.world.mobs[conn];
    m.extra.fame -= 2000;
    let sc = &mut m.extra.save_celestial[1];
    sc.class = target_cls;
    if cls_orig < BASE_SIDCHM.len() {
        sc.base_score.str_stat = BASE_SIDCHM[cls_orig][0] as i16;
        sc.base_score.int_stat = BASE_SIDCHM[cls_orig][1] as i16;
        sc.base_score.dex_stat = BASE_SIDCHM[cls_orig][2] as i16;
        sc.base_score.con_stat = BASE_SIDCHM[cls_orig][3] as i16;
    }
    sc.skill_bar1 = [0; 4];
    sc.skill_bar2 = [0; 16];
    let mut special = i32::from(sc.special_bonus);
    for sp in &mut sc.base_score.special {
        let v = i32::from(*sp);
        let take = v.min(55);
        special += take;
        *sp = (v - take) as i16;
    }
    sc.special_bonus = special as u16;
    sc.learned_skill &= 0xFF00_0000;
    m.mob.equip[11] = Item::empty();
    send_eq_item(ctx, sink, conn, 11, &Item::empty());
    send_wq_lang(ctx.wq, sink, conn, NN_MY_KING_BLESS1);
}

fn handle_uxmal(ctx: &mut QuestExtContext<'_, '_, '_, '_>, sink: &mut dyn QuestExtSink, conn: usize) {
    let min = quest_local_time(ctx.cfg).min;
    if (0..=15).contains(&min) || (20..=35).contains(&min) || (40..=55).contains(&min) {
        send_wq_lang(ctx.wq, sink, conn, NN_NIGHT_ALREADY);
        return;
    }
    let leader = ctx.wq.sess.world.mobs[conn].leader;
    if leader != -1 && leader != 0 {
        send_wq_lang(ctx.wq, sink, conn, NN_PARTY_LEADER_ONLY);
        return;
    }
    let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
    let mut i = 0usize;
    let mut sala = -1i32;
    while i < MAX_CARRY - 4 {
        if carry[i].index == 5134 {
            sala = get_item_sanc(&carry[i]).min(6);
            break;
        }
        i = next_carry(carry, i);
    }
    if i >= MAX_CARRY - 4 || sala < 0 {
        let iname = ctx.wq.sess.world.item_list.get(5134).map_or([0u8; 64], |x| x.name);
        send_wq_fmt_client(ctx.wq, sink, conn, SN_BRINGITEM, &[LangArg::Str(cstr_bytes(&iname))]);
        return;
    }
    let su = sala as usize;
    let cap = if sala == 0 { 2 } else { 3 };
    let Some(j) = ctx.wq.sess.world.pista[su].party[..cap]
        .iter()
        .position(|p| p.leader_id == 0)
    else {
        send_wq_lang(ctx.wq, sink, conn, NN_NIGHT_LIMITED);
        return;
    };
    if ctx.wq.sess.world.pista[su]
        .party
        .iter()
        .any(|p| i32::from(p.leader_id) == conn as i32)
    {
        send_wq_lang(ctx.wq, sink, conn, NN_NIGHT_ALREADY);
        return;
    }
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let lvl = i32::from(ctx.wq.sess.world.mobs[conn].mob.base_score.level);
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,register RuneQuest type:");
    push_i(lb, &mut lp, sala);
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" level:");
    push_i(lb, &mut lp, lvl);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);

    let slot_p = &mut ctx.wq.sess.world.pista[su].party[j];
    slot_p.leader_id = conn as i16;
    slot_p.mob_count = 0;
    slot_p.sala = sala;
    copy_cstr_truncate(&mut slot_p.leader_name, &mname);
    clear_ext_carry_slot(ctx, sink, conn, i);
    send_wq_lang(ctx.wq, sink, conn, NN_TICKET_USED);
}

fn handle_arzan_dragon(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    if ctx.wq.sess.world.mobs[conn].mob.coin < 2_000_000 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_SNOWIMP_NEED_2MGOLD);
        return;
    }
    let mats = if ctx.wq.sess.world.use_soa
        && let Some(wq) = ctx.wq.wq_soa.as_deref()
        && let Some(es) = ctx.ext_soa.as_deref()
    {
        es.count_arzan_materials(wq, conn, &ctx.wq.sess.world.mobs[conn].mob.carry)
    } else {
        let mut cnt = [0i32; 5];
        let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            let idx = carry[i].index;
            if (1721..=1725).contains(&idx) {
                cnt[(idx - 1721) as usize] += 1;
            }
            i = next_carry(carry, i);
        }
        cnt
    };
    const REQ: [i32; 5] = [10, 2, 4, 1, 1];
    if (0..5).any(|x| mats[x] < REQ[x]) {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_NEED_5_MATERIALS);
        return;
    }
    for (x, &need) in REQ.iter().enumerate() {
        let mut rem = need;
        let target = 1721 + x as i16;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 && rem > 0 {
            if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == target {
                clear_ext_carry_slot(ctx, sink, conn, i);
                rem -= 1;
            }
            i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
        }
    }
    ctx.wq.sess.world.mobs[conn].mob.coin -= 2_000_000;
    ctx.wq.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    let val = (ctx.wq.sess.world.rng.next_u16() % 4) as u8;
    let imp = Item::new(
        1726,
        [
            ItemEffect {
                effect: EF_SANC,
                value: val,
            },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    );
    put_ext_item(ctx, sink, conn, &imp);
    send_wq_lang(ctx.wq, sink, conn, NN_SNOWIMP_CREATE_SUCCESS);
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let lvl = i32::from(ctx.wq.sess.world.mobs[conn].mob.base_score.level);
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,arzan_dragon snowimp create name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" level:");
    push_i(lb, &mut lp, lvl);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
}

fn handle_exploit_leader(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let tm = ctx.wq.sess.world.mobs[conn].extra.mortal_quests[1];
    if tm == 0 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_GUARD_THIS_VILLAGE);
        return;
    }
    if tm != 2 {
        let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
        send_wq_say_fmt(
            ctx.wq,
            sink,
            npc_index,
            SN_ALL_VILLAGERS_THANKS_YOUR,
            &[LangArg::Str(cstr_bytes(&mname))],
        );
        return;
    }
    let lvl = ctx.wq.sess.world.mobs[conn].mob.current_score.level;
    let r = &mut ctx.wq.sess.world.rng;
    let (item_id, item_type) = if lvl >= 80 {
        ((r.next_u16() % 4) as i16 + 559, 0usize)
    } else if lvl >= 50 {
        ((r.next_u16() % 4) as i16 + 555, 1usize)
    } else {
        ((r.next_u16() % 4) as i16 + 551, 1usize)
    };
    let rd = usize::from(r.next_u16() % 10);
    let _bt = BONUS_TYPE[rd];
    let fval = (BONUS_VALUE[rd][item_type][1] + 1 - BONUS_VALUE[rd][item_type][0]).max(1) as u16;
    let _tval = r.next_u16() % fval; // Preserves exact W2Rand stream consumption from Quest_Kingdom.cpp:1015
    let mut efs = [
        ItemEffect {
            effect: EF_SANC,
            value: 0,
        },
        ItemEffect::default(),
        ItemEffect::default(),
    ];
    for ef in &mut efs[1..=2] {
        let (k, v) = match r.next_u16() % 8 {
            1 => (2, (r.next_u16() % 21 + 5) as u8),
            2 => (26, (r.next_u16() % 11 + 5) as u8),
            3 => (5, (r.next_u16() % 51 + 20) as u8),
            4 => (60, (r.next_u16() % 7 + 2) as u8),
            5 => (7, (r.next_u16() % 16 + 5) as u8),
            6 => (8, (r.next_u16() % 16 + 5) as u8),
            7 => (9, (r.next_u16() % 16 + 5) as u8),
            _ => (4, (r.next_u16() % 41 + 20) as u8),
        };
        *ef = ItemEffect { effect: k, value: v };
    }
    let item = Item::new(item_id, efs);
    put_ext_item(ctx, sink, conn, &item);
    send_wq_say_lang(ctx.wq, sink, npc_index, NN_GIVE_YOU_SOME_REWARD);
    ctx.wq.sess.world.mobs[conn].extra.mortal_quests[1] = 3;
    send_wq_lang(ctx.wq, sink, conn, NN_WATCHING_TOWN_AWARDED);
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,mystical_land complete ");
    push_i(lb, &mut lp, i32::from(item.index));
    for (idx_e, ef) in item.effects.iter().enumerate() {
        push_b(lb, &mut lp, if idx_e == 0 { b"-" } else { b":" });
        push_i(lb, &mut lp, i32::from(ef.effect));
        push_b(lb, &mut lp, b":");
        push_i(lb, &mut lp, i32::from(ef.value));
    }
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
}

fn handle_godgovernment(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let cur_kill = get_cur_kill(ctx.wq.sess.world.mobs, conn);
    if cur_kill < 100 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_MOREKILLPOINT);
        return;
    }
    let pk_point = (get_pk_point(ctx.wq.sess.world.mobs, conn) + 20).min(150);
    set_cur_kill(ctx.wq.sess.world.mobs, conn, cur_kill - 100);
    set_pk_point(ctx.wq.sess.world.mobs, conn, pk_point);
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,resetpk curpk:");
    push_i(lb, &mut lp, pk_point);
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
    let (cm, _) = build_create_mob(
        ctx.wq.sess.world.mobs,
        conn,
        ctx.wq.sess.world.state.current_time,
        ctx.wq.sess.world.state.br_state,
    );
    let mut cm_raw = cm.encode(MSG_CREATE_MOB_OPCODE);
    multicast_ext_mob_aoi(ctx, sink, conn, &mut cm_raw);
    send_wq_emotion(ctx.wq, sink, conn, 14, 3);
}

pub(crate) fn handle_quest_kingdom_b(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    npc_mode: i32,
) -> bool {
    match npc_mode {
        NPC_URNAMMU => handle_urnammu(ctx, sink, conn),
        NPC_UXMAL => handle_uxmal(ctx, sink, conn),
        NPC_ARZAN_DRAGON => handle_arzan_dragon(ctx, sink, conn, npc_index),
        NPC_EXPLOIT_LEADER => handle_exploit_leader(ctx, sink, conn, npc_index),
        NPC_GODGOVERNMENT => handle_godgovernment(ctx, sink, conn, npc_index),
        _ => return false,
    }
    true
}
