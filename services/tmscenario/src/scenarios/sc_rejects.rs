//! Reject telemetry counter scenarios (`tests/scenario/sc_rejects.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::metrics::handlers::tm_handler_name;
use tmsrv_core::metrics::messages::tm_message_name;
use tmsrv_core::metrics::outcomes::tm_message_is_refusal;
use tmsrv_core::metrics::rejects::{W2_REJECT_PER_HANDLER, W2_REJECT_SLOTS};
use tmsrv_core::packets::combine_wire::MSG_COMBINE_ITEM_LINDY_OPCODE;
use tmsrv_core::packets::item_wire::{MSG_BUY_OPCODE, MSG_DEPOSIT_OPCODE, MSG_SELL_OPCODE, MSG_WITHDRAW_OPCODE};
use tmsrv_core::packets::trade_wire::MSG_TRADE_OPCODE;
use tmsrv_core::packets::use_item_wire::MSG_USE_ITEM_OPCODE;
use tmsrv_core::packets::world_wire::MSG_QUEST_OPCODE;
use tmsrv_core::tables::MSG_ATTACK_ONE_OPCODE;

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet_sc::encode_drop_item;
use crate::scenarios::{
    NN_CANT_REFINE_MORE, NN_CARRY_FULL, NN_COMBINE_FAILED, NN_NEED_LEVEL, NN_NOT_ENOUGH_MONEY,
    NN_ONLY_MERCHANT_BUY_YOURS, NN_OPPONENT_HAVENT_MONEY, NN_REFINE_SUCCESS, NN_WRONG_COMBINATION,
};

fn render_rejects(env: &ScenarioEnv) -> String {
    let mut out = String::new();
    env.world.rejects.render_into(&mut out);
    out
}

fn send_lang_msg(env: &mut ScenarioEnv, conn: usize, id: i32) {
    env.send_client_lang_direct(conn, id);
}

pub fn rejects_count_real_requests(env: &mut ScenarioEnv) -> Result<(), String> {
    env.world.rejects.reset();
    let p = env.login(CharSpec::default())?;

    let drop = encode_drop_item(
        p.id as i16,
        env.sink.tick_ms(),
        1,
        1,
        env.px(p.id) as u16,
        env.py(p.id) as u16,
    );
    env.send_raw(p.id, drop);
    env.check_eq(
        env.world.rejects.count("DropItem", Some("drop_desligado")),
        1,
        "DropItem/drop_desligado",
    );

    let shovel = env
        .item_by_name("Shovel")
        .ok_or_else(|| "sem a Shovel no ItemList".to_owned())? as i16;
    env.world.mobs[p.id].mob.carry[0] = make_item(shovel, 0, 0, 0, 0, 0, 0);
    env.use_item(p.id, 0, 1, 0, 0, 0);
    env.check_eq(env.world.rejects.count("UseItem", None), 1, "UseItem reject");

    env.combine_item(
        p.id,
        MSG_COMBINE_ITEM_LINDY_OPCODE as u16,
        &[Item::empty(); 8],
        &[-1; 8],
    );
    env.check_eq(
        env.world.rejects.count("CombineItemLindy", Some("Wrong_Combination")),
        1,
        "CombineItemLindy/Wrong_Combination",
    );

    env.send_parm(p.id, 0x02e6, 0);
    env.check_eq(
        env.world.rejects.count("sem_handler", Some("tipo_0x2e6")),
        1,
        "sem_handler/tipo_0x2e6",
    );

    env.clear_inbox(p.id);
    env.try_teleport(p.id, env.px(p.id) + 1, env.py(p.id));
    env.check_eq(env.world.rejects.count("Action", None), 0, "Action not reject");

    let text = render_rejects(env);
    env.check(text.contains("# TYPE w2_tmsrv_rejects_total counter\n"), || {
        "sem cabeçalho TYPE".to_owned()
    });
    env.check(
        text.contains("w2_tmsrv_rejects_total{handler=\"DropItem\",motivo=\"drop_desligado\"} 1\n"),
        || "sem série DropItem/drop_desligado".to_owned(),
    );
    env.check(
        text.contains("w2_tmsrv_rejects_total{handler=\"sem_handler\",motivo=\"tipo_0x2e6\"} 1\n"),
        || "sem série sem_handler/tipo_0x2e6".to_owned(),
    );
    Ok(())
}

pub fn rejects_counting_rules(env: &mut ScenarioEnv) -> Result<(), String> {
    env.world.rejects.reset();
    let p = env.login(CharSpec::default())?;
    let other = env.login(CharSpec::default())?;

    env.check_eq(
        tm_message_name(NN_WRONG_COMBINATION),
        Some("Wrong_Combination"),
        "tm_message_name",
    );
    env.check_eq(
        tm_handler_name(MSG_ATTACK_ONE_OPCODE as u16),
        Some("Attack"),
        "handler Attack",
    );
    env.check_eq(tm_handler_name(0x02e6), None, "handler 0x2e6 none");
    env.check(tm_message_is_refusal(NN_NOT_ENOUGH_MONEY), || {
        "Not_Enough_Money is refusal".to_owned()
    });
    env.check(!tm_message_is_refusal(NN_REFINE_SUCCESS), || {
        "Refine_Success not refusal".to_owned()
    });
    env.check(!tm_message_is_refusal(NN_COMBINE_FAILED), || {
        "CombineFailed not refusal".to_owned()
    });

    // Uma recusa por pedido: a primeira.
    let s = env.world.rejects.push_scope(p.id, MSG_BUY_OPCODE as u16, true);
    send_lang_msg(env, p.id, NN_NOT_ENOUGH_MONEY);
    send_lang_msg(env, p.id, NN_CARRY_FULL);
    env.world.rejects.record_scoped_motivo("depois");
    env.world.rejects.pop_scope(s);
    env.check_eq(env.world.rejects.count("Buy", None), 1, "Buy total=1");
    env.check_eq(
        env.world.rejects.count("Buy", Some("Not_Enough_Money")),
        1,
        "Buy/Not_Enough_Money",
    );

    // Sucesso não conta, e a recusa depois dele conta.
    let s = env.world.rejects.push_scope(p.id, MSG_USE_ITEM_OPCODE as u16, true);
    send_lang_msg(env, p.id, NN_REFINE_SUCCESS);
    env.check_eq(env.world.rejects.count("UseItem", None), 0, "success ignored");
    send_lang_msg(env, p.id, NN_CANT_REFINE_MORE);
    env.world.rejects.pop_scope(s);
    env.check_eq(
        env.world.rejects.count("UseItem", Some("Cant_Refine_More")),
        1,
        "UseItem/Cant_Refine_More",
    );

    // Mensagem copiada para um buffer é achada pelo texto.
    let s = env.world.rejects.push_scope(p.id, MSG_SELL_OPCODE as u16, true);
    let copy = env
        .world
        .lang
        .get_raw(NN_ONLY_MERCHANT_BUY_YOURS)
        .unwrap_or(b"")
        .to_vec();
    env.send_client_message_direct(p.id, &copy);
    env.world.rejects.pop_scope(s);
    env.check_eq(
        env.world.rejects.count("Sell", Some("Only_Merchant_Buy_Yours")),
        1,
        "Sell copied buffer",
    );

    // Mensagem para outro jogador não é recusa do pedido.
    let s = env.world.rejects.push_scope(p.id, MSG_TRADE_OPCODE as u16, true);
    send_lang_msg(env, other.id, NN_OPPONENT_HAVENT_MONEY);
    env.world.rejects.pop_scope(s);
    env.check_eq(env.world.rejects.count("Trade", None), 0, "other player ignored");

    // Mensagem interna (isServer) não conta; pedido de fora volta a contar depois.
    let outer = env.world.rejects.push_scope(p.id, MSG_QUEST_OPCODE as u16, true);
    let inner = env.world.rejects.push_scope(p.id, MSG_QUEST_OPCODE as u16, false);
    send_lang_msg(env, p.id, NN_NOT_ENOUGH_MONEY);
    env.world.rejects.pop_scope(inner);
    env.check_eq(env.world.rejects.count("Quest", None), 0, "inner isServer ignored");
    send_lang_msg(env, p.id, NN_NEED_LEVEL);
    env.world.rejects.pop_scope(outer);
    env.check_eq(
        env.world.rejects.count("Quest", Some("Need_Level")),
        1,
        "outer Quest/Need_Level",
    );

    // Fora de um pedido nada conta.
    send_lang_msg(env, p.id, NN_NOT_ENOUGH_MONEY);
    env.world.rejects.record_scoped_motivo("fora");
    env.check_eq(env.world.rejects.count("Buy", None), 1, "outside scope ignored");

    // Motivo sanitizado para snake_case.
    let s = env.world.rejects.push_scope(p.id, MSG_DEPOSIT_OPCODE as u16, true);
    env.world.rejects.record_scoped_motivo("a b\"c\\d{e}");
    env.world.rejects.pop_scope(s);
    env.check_eq(
        env.world.rejects.count("Deposit", Some("a_b_c_d_e_")),
        1,
        "sanitized motivo",
    );

    // Limite por handler: W2_REJECT_PER_HANDLER - 1 únicos, resto em `outro`.
    for i in 0..(W2_REJECT_PER_HANDLER + 8) {
        let s = env.world.rejects.push_scope(p.id, MSG_WITHDRAW_OPCODE as u16, true);
        env.world.rejects.record_scoped_motivo(&format!("m{i}"));
        env.world.rejects.pop_scope(s);
    }
    env.check_eq(
        env.world.rejects.count("Withdraw", None),
        (W2_REJECT_PER_HANDLER + 8) as u64,
        "Withdraw total",
    );
    env.check_eq(env.world.rejects.count("Withdraw", Some("outro")), 9, "Withdraw/outro");
    env.check_eq(env.world.rejects.count("Withdraw", Some("m30")), 1, "Withdraw/m30");
    env.check_eq(env.world.rejects.count("Withdraw", Some("m31")), 0, "Withdraw/m31");

    // Tipos sem handler caem no limite de sem_handler.
    for t in 0x1000u16..0x1100 {
        let s = env.world.rejects.push_scope(p.id, t, true);
        env.world.rejects.record_scoped_motivo(&format!("tipo_{t}"));
        env.world.rejects.pop_scope(s);
    }
    env.check_eq(
        env.world.rejects.count("sem_handler", Some("outro")),
        (0x100 - (W2_REJECT_PER_HANDLER - 1)) as u64,
        "sem_handler/outro",
    );

    // Limite geral: W2_REJECT_SLOTS séries.
    let mut sent = 0usize;
    for t in 0u16..0x1000 {
        if tm_handler_name(t).is_some() {
            for i in 0..W2_REJECT_PER_HANDLER {
                let s = env.world.rejects.push_scope(p.id, t, true);
                env.world.rejects.record_scoped_motivo(&format!("g{i}"));
                env.world.rejects.pop_scope(s);
                sent += 1;
            }
        }
    }
    env.check(env.world.rejects.count("outro", Some("outro")) > 0, || {
        "outro/outro deveria ter recebido overflow".to_owned()
    });
    let text = render_rejects(env);
    let lines = text.matches("\nw2_tmsrv_rejects_total{").count();
    env.check(lines <= W2_REJECT_SLOTS, || {
        format!("{lines} séries excedeu W2_REJECT_SLOTS ({W2_REJECT_SLOTS})")
    });
    env.note(format!("{lines} séries depois de {sent} recusas de teste"));
    Ok(())
}
