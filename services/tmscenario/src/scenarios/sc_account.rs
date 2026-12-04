//! Account & session lifecycle scenarios (`tests/scenario/sc_account.cpp`).

use tmsrv_core::items::stack::get_item_amount;
use tmsrv_core::tables::client_message_tables::{
    MSG_CHARACTER_LOGOUT_OPCODE, MSG_DB_CREATE_CHARACTER_OPCODE, MSG_RESTART_OPCODE,
};
use tmsrv_core::tables::db_message_tables::{
    MSG_ACCOUNT_SECURE_FAIL_OPCODE, MSG_ACCOUNT_SECURE_OPCODE, MSG_ALREADY_PLAYING_OPCODE,
    MSG_CNF_CHARACTER_LOGOUT_OPCODE, MSG_CNF_DELETE_CHARACTER_OPCODE, MSG_CNF_NEW_CHARACTER_OPCODE,
    MSG_DB_SAVE_MOB_OPCODE, MSG_DELETE_CHARACTER_FAIL_OPCODE, MSG_NEW_CHARACTER_FAIL_OPCODE, MSG_REQ_TRANSPER_OPCODE,
    USER_SELCHAR,
};
use tmsrv_core::tables::effects::EF_AMOUNT;
use tmsrv_core::tables::{MSG_ACTION_OPCODE, MSG_UPDATE_SCORE_OPCODE, NAME_LENGTH, USER_PLAY};

use crate::harness::{CharSpec, PlayerRef, ScenarioEnv, make_item};
use crate::packet_sc::{
    encode_account_secure, encode_create_character, encode_delete_character, encode_message_log, encode_req_transper,
};
use crate::scenarios::{NN_NO_ACCOUNT_WITH_THAT_NAME, NN_WRONG_PASSWORD};

fn at_character_select(env: &mut ScenarioEnv) -> Result<PlayerRef, String> {
    let acc = env.new_account();
    let p = env.connect(Some(&acc))?;
    env.send_account_login(&p, "senha");
    if env.world.users[p.id].mode != USER_SELCHAR {
        return Err(format!(
            "o login da conta não chegou a USER_SELCHAR (Mode {})",
            env.world.users[p.id].mode
        ));
    }
    Ok(p)
}

fn create_char(env: &mut ScenarioEnv, id: usize, slot: i32, name: &str, cls: i32) {
    let pkt = encode_create_character(id as i16, env.sink.tick_ms(), slot, name, cls);
    env.send_raw(id, pkt);
}

fn delete_char(env: &mut ScenarioEnv, id: usize, slot: i32, name: &str, pass: &str) {
    let pkt = encode_delete_character(id as i16, env.sink.tick_ms(), slot, name, pass);
    env.send_raw(id, pkt);
}

fn send_numeric(env: &mut ScenarioEnv, id: usize, token: &str, change: bool) {
    let pkt = encode_account_secure(id as i16, env.sink.tick_ms(), token, change);
    env.send_raw(id, pkt);
}

pub fn account_wrong_password_closes(env: &mut ScenarioEnv) -> Result<(), String> {
    let acc = env.new_account();
    let p = env.connect(Some(&acc))?;
    env.send_account_login(&p, "errada");
    env.check(env.saw_message(p.id, NN_WRONG_PASSWORD), || {
        "esperado _NN_Wrong_Password".to_owned()
    });
    env.check(!env.online(p.id), || "conexão deveria ter fechado".to_owned());
    Ok(())
}

pub fn account_unknown_account_closes(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.connect(Some("NAOEXISTE"))?;
    env.send_account_login(&p, "senha");
    env.check(env.saw_message(p.id, NN_NO_ACCOUNT_WITH_THAT_NAME), || {
        "esperado _NN_No_Account_With_That_Name".to_owned()
    });
    env.check(!env.online(p.id), || "conexão deveria ter fechado".to_owned());
    Ok(())
}

pub fn account_already_playing_refused(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let q = env.connect(Some(&p.account))?;
    env.send_account_login(&q, "senha");
    env.check(env.got_packet(q.id, MSG_ALREADY_PLAYING_OPCODE, |_| true), || {
        "esperado _MSG_AlreadyPlaying".to_owned()
    });
    env.check(!env.online(q.id), || "segunda conexão deveria ter fechado".to_owned());
    env.check_eq(env.world.users[p.id].mode, USER_PLAY, "p.mode");
    Ok(())
}

pub fn account_create_login_logout_delete(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = at_character_select(env)?;

    let before = env.count_db(MSG_DB_CREATE_CHARACTER_OPCODE);
    create_char(env, p.id, 0, "ab", 2);
    env.check(env.got_packet(p.id, MSG_NEW_CHARACTER_FAIL_OPCODE, |_| true), || {
        "esperado _MSG_NewCharacterFail para nome curto".to_owned()
    });
    env.check_eq(env.count_db(MSG_DB_CREATE_CHARACTER_OPCODE), before, "db create count");
    env.check_eq(env.world.users[p.id].mode, USER_SELCHAR, "mode after short name");

    env.clear_inbox(p.id);
    create_char(env, p.id, 0, "CenNovo", 2);
    let cnf = env
        .last_packet(p.id, MSG_CNF_NEW_CHARACTER_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| "sem _MSG_CNFNewCharacter".to_owned())?;
    // MSG_CNFNewCharacter: Header(12) + dummy(4) + SelChar(HomeTownX[4]@0, HomeTownY[4]@8, MobName[4][16]@16)
    let mob0_name = cnf.cstr_latin1(16 + 16, NAME_LENGTH);
    env.check_eq(mob0_name, "CenNovo".to_owned(), "SelChar.MobName[0]");
    env.check_eq(env.world.users[p.id].mode, USER_SELCHAR, "mode after create");

    env.clear_inbox(p.id);
    create_char(env, p.id, 0, "CenOutro", 1);
    env.check(env.got_packet(p.id, MSG_NEW_CHARACTER_FAIL_OPCODE, |_| true), || {
        "esperado _MSG_NewCharacterFail para vaga ocupada".to_owned()
    });
    env.check_eq(env.world.users[p.id].mode, USER_SELCHAR, "mode after occupied slot");

    env.send_character_login(&p, 0);
    if env.world.users[p.id].mode != USER_PLAY {
        return Err(format!(
            "o personagem criado não entrou (Mode {})",
            env.world.users[p.id].mode
        ));
    }
    env.check_eq(env.world.mobs[p.id].mob.class, 2, "mob.class");
    let (px, py) = (env.px(p.id), env.py(p.id));
    env.check((px - 2112).abs() <= 3 && (py - 2042).abs() <= 3, || {
        format!("nasceu fora do campo de treino: {px},{py}")
    });

    let saves = env.count_db(MSG_DB_SAVE_MOB_OPCODE);
    env.clear_inbox(p.id);
    env.send_signal(p.id, MSG_CHARACTER_LOGOUT_OPCODE);
    env.check(env.got_packet(p.id, MSG_CNF_CHARACTER_LOGOUT_OPCODE, |_| true), || {
        "esperado _MSG_CNFCharacterLogout".to_owned()
    });
    env.check_eq(env.world.users[p.id].mode, USER_SELCHAR, "mode after logout");
    env.check_eq(env.count_db(MSG_DB_SAVE_MOB_OPCODE), saves + 1, "db save count");

    env.clear_inbox(p.id);
    delete_char(env, p.id, 0, "OutroNome", "senha");
    env.check(env.got_packet(p.id, MSG_DELETE_CHARACTER_FAIL_OPCODE, |_| true), || {
        "esperado _MSG_DeleteCharacterFail".to_owned()
    });

    env.clear_inbox(p.id);
    delete_char(env, p.id, 0, "CenNovo", "senha");
    let del = env
        .last_packet(p.id, MSG_CNF_DELETE_CHARACTER_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| "sem _MSG_CNFDeleteCharacter".to_owned())?;
    env.check_eq(del.rd_u8(16 + 16), 0, "deleted MobName[0][0]");
    env.check_eq(env.world.users[p.id].mode, USER_SELCHAR, "mode after delete");
    Ok(())
}

pub fn account_relogin_keeps_state(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        coin: 12_345,
        carry: vec![(5, make_item(413, EF_AMOUNT, 3, 0, 0, 0, 0))],
        ..CharSpec::default()
    })?;
    env.world.mobs[p.id].mob.coin = 777;
    env.world.mobs[p.id].mob.carry[5].effects[0].value = 2;
    let q = env.relogin(&p)?;
    env.check_eq(env.world.mobs[q.id].mob.coin, 777, "coin after relogin");
    env.check_eq(env.world.mobs[q.id].mob.carry[5].index, 413, "carry[5].index");
    let amt = get_item_amount(&env.world.mobs[q.id].mob.carry[5]);
    env.check_eq(amt, 2, "carry[5] amount");
    Ok(())
}

pub fn account_numeric_password(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = at_character_select(env)?;
    send_numeric(env, p.id, "123456", false);
    env.check(env.got_packet(p.id, MSG_ACCOUNT_SECURE_OPCODE, |_| true), || {
        "definir numérica falhou".to_owned()
    });
    env.clear_inbox(p.id);
    send_numeric(env, p.id, "999999", false);
    env.check(env.got_packet(p.id, MSG_ACCOUNT_SECURE_FAIL_OPCODE, |_| true), || {
        "numérica errada não recusou".to_owned()
    });
    env.check(!env.got_packet(p.id, MSG_ACCOUNT_SECURE_OPCODE, |_| true), || {
        "numérica errada não deveria confirmar".to_owned()
    });
    env.clear_inbox(p.id);
    send_numeric(env, p.id, "123456", false);
    env.check(env.got_packet(p.id, MSG_ACCOUNT_SECURE_OPCODE, |_| true), || {
        "numérica certa falhou".to_owned()
    });
    env.clear_inbox(p.id);
    send_numeric(env, p.id, "654321", true);
    env.check(env.got_packet(p.id, MSG_ACCOUNT_SECURE_OPCODE, |_| true), || {
        "trocar numérica falhou".to_owned()
    });
    env.clear_inbox(p.id);
    send_numeric(env, p.id, "123456", false);
    env.check(env.got_packet(p.id, MSG_ACCOUNT_SECURE_FAIL_OPCODE, |_| true), || {
        "numérica antiga ainda passou".to_owned()
    });
    Ok(())
}

pub fn account_transfer_request(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = at_character_select(env)?;
    let pkt = encode_req_transper(p.id as i16, env.sink.tick_ms(), 0, "Velho", "Novo");

    env.world.session.transper_character = 0;
    let before = env.count_db(MSG_REQ_TRANSPER_OPCODE);
    env.send_raw(p.id, pkt.clone());
    env.check_eq(env.count_db(MSG_REQ_TRANSPER_OPCODE), before, "db transper off");
    env.check(!env.got_packet(p.id, MSG_REQ_TRANSPER_OPCODE, |_| true), || {
        "transper desligado não deveria responder".to_owned()
    });

    env.world.session.transper_character = 1;
    env.send_raw(p.id, pkt);
    env.check_eq(env.count_db(MSG_REQ_TRANSPER_OPCODE), before + 1, "db transper on");
    let r = env
        .last_packet(p.id, MSG_REQ_TRANSPER_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| "a resposta da transferência não voltou ao cliente".to_owned())?;
    env.check_eq(r.rd_i32(12), 4, "transper Result");
    env.check_eq(env.world.users[p.id].mode, USER_SELCHAR, "mode after transper");
    Ok(())
}

pub fn account_message_log_is_silent(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    env.clear_inbox(p.id);
    let pkt = encode_message_log(p.id as i16, env.sink.tick_ms(), "teste\x01\x02 do cenario");
    env.send_raw(p.id, pkt);
    env.check_eq(env.inbox(p.id).len(), 0, "inbox empty");
    env.check_eq(env.world.users[p.id].mode, USER_PLAY, "mode stays USER_PLAY");
    Ok(())
}

pub fn account_restart_after_death(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    env.teleport(p.id, 2150, 2100)?;
    env.world.mobs[p.id].mob.current_score.hp = 0;
    env.clear_inbox(p.id);
    env.send_signal(p.id, MSG_RESTART_OPCODE);
    env.check_eq(env.world.mobs[p.id].mob.current_score.hp, 2, "hp after restart");
    env.check(env.got_packet(p.id, MSG_ACTION_OPCODE, |a| a.rd_i32(16) == 1), || {
        "esperado _MSG_Action Effect=1".to_owned()
    });
    let (px, py) = (env.px(p.id), env.py(p.id));
    env.check((px - 2112).abs() <= 3 && (py - 2042).abs() <= 3, || {
        format!("voltou para {px},{py}")
    });
    env.check(env.got_packet(p.id, MSG_UPDATE_SCORE_OPCODE, |_| true), || {
        "esperado _MSG_UpdateScore".to_owned()
    });
    Ok(())
}
