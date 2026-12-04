//! Social scenarios: chat, whisper, /day, GM commands, party, guild, ally/war, city challenge (`sc_social.cpp`).

use tmsrv_core::packets::social_wire::{
    MSG_CHALLANGE_CONFIRM_OPCODE, MSG_CHALLANGE_OPCODE, MSG_GUILD_ALLY_OPCODE, MSG_INVITE_GUILD_OPCODE,
    MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_REQ_CHALLANGE_OPCODE, MSG_SEND_REQ_PARTY_OPCODE,
    MSG_WAR_OPCODE,
};
use tmsrv_core::packets::whisper_wire::MSG_MESSAGE_WHISPER_OPCODE;
use tmsrv_core::tables::db_message_tables::MSG_DB_NOTICE_OPCODE;
use tmsrv_core::tables::{MAX_MOB, MAX_USER, MOB_EMPTY, MSG_CNF_ADD_PARTY_OPCODE, NAME_LENGTH};

use crate::harness::{CharSpec, PlayerRef, ScenarioEnv};
use crate::packet::latin1_cstr;
use crate::packet_sc::{encode_accept_party, encode_guild_ally, encode_send_req_party};
use crate::scenarios::{
    NN_DENY_WHISPER, NN_NO_SPEAK, NN_NOT_CONNECTED, NN_NOT_EQUIP_SATURDAY, NN_ONLY_GUILD_MASTER_CAN_LO, SN_JOINGUILD,
    SN_NO_CHALLANGER,
};

fn pair(env: &mut ScenarioEnv, ca: CharSpec, cb: CharSpec) -> Result<(PlayerRef, PlayerRef), String> {
    let a = env.login(ca)?;
    let b = env.login(cb)?;
    env.teleport(b.id, env.px(a.id) + 1, env.py(a.id))?;
    env.clear_inbox(a.id);
    env.clear_inbox(b.id);
    Ok((a, b))
}

fn got_whisper_from(env: &ScenarioEnv, to_id: usize, from_id: usize, text: &str) -> bool {
    let from_name = latin1_cstr(&env.world.mobs[from_id].mob.mob_name);
    env.got_packet(to_id, MSG_MESSAGE_WHISPER_OPCODE, |m| {
        m.cstr_latin1(12, NAME_LENGTH) == from_name && m.cstr_latin1(28, 96).contains(text)
    })
}

fn guild_master(guild: u16, coin: i32) -> CharSpec {
    CharSpec {
        coin,
        edit: Some(Box::new(move |m, _| {
            m.guild = guild;
            m.guild_level = 9;
        })),
        ..CharSpec::default()
    }
}

fn send_party(env: &mut ScenarioEnv, leader: usize, target: usize) {
    let pkt = encode_send_req_party(leader as i16, env.sink.tick_ms(), leader as i16, target as i32);
    env.send_raw(leader, pkt);
}

fn accept_party(env: &mut ScenarioEnv, member: usize, leader: usize) {
    let lname = latin1_cstr(&env.world.mobs[leader].mob.mob_name);
    let pkt = encode_accept_party(member as i16, env.sink.tick_ms(), leader as i16, &lname);
    env.send_raw(member, pkt);
}

pub fn social_chat_grid(env: &mut ScenarioEnv) -> Result<(), String> {
    let (a, b) = pair(env, CharSpec::default(), CharSpec::default())?;
    env.say(a.id, "ola do cenario");
    env.check(
        env.got_packet(b.id, MSG_MESSAGE_CHAT_OPCODE, |m| {
            usize::from(m.rd_u16(6)) == a.id && m.cstr_latin1(12, 128).contains("ola do cenario")
        }),
        || "B não recebeu chat de A".to_owned(),
    );
    env.check(!env.got_packet(a.id, MSG_MESSAGE_CHAT_OPCODE, |_| true), || {
        "A não deveria receber eco do chat".to_owned()
    });

    env.world.social.mute_chat[a.id] = 1;
    env.clear_inbox(b.id);
    env.say(a.id, "calado");
    env.check(env.saw_message(a.id, NN_NO_SPEAK), || {
        "esperado _NN_No_Speak".to_owned()
    });
    env.check(!env.got_packet(b.id, MSG_MESSAGE_CHAT_OPCODE, |_| true), || {
        "calado não deveria falar".to_owned()
    });
    Ok(())
}

pub fn social_whisper(env: &mut ScenarioEnv) -> Result<(), String> {
    let (a, b) = pair(env, CharSpec::default(), CharSpec::default())?;
    let far = env.login(CharSpec::default())?;
    env.teleport(far.id, 2300, 2300)?;
    env.clear_inbox(far.id);
    let far_name = latin1_cstr(&env.world.mobs[far.id].mob.mob_name);
    env.command(a.id, &far_name, "segredo");
    env.check(got_whisper_from(env, far.id, a.id, "segredo"), || {
        "sussurro não chegou ao destino".to_owned()
    });
    env.check(!env.got_packet(b.id, MSG_MESSAGE_WHISPER_OPCODE, |_| true), || {
        "sussurro vazou para B".to_owned()
    });

    env.command(a.id, "NinguemAqui", "oi");
    env.check(env.saw_message(a.id, NN_NOT_CONNECTED), || {
        "esperado _NN_Not_Connected".to_owned()
    });

    env.world.session.ext[far.id].whisper = 1;
    env.clear_inbox(far.id);
    env.clear_inbox(a.id);
    env.command(a.id, &far_name, "de novo");
    env.check(env.saw_message(a.id, NN_DENY_WHISPER), || {
        "esperado _NN_Deny_Whisper".to_owned()
    });
    env.check(!env.got_packet(far.id, MSG_MESSAGE_WHISPER_OPCODE, |_| true), || {
        "sussurro recusado não deveria chegar".to_owned()
    });
    Ok(())
}

pub fn social_player_command_day(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    env.command(p.id, "day", "");
    env.check(env.saw_text(p.id, "!#11"), || "esperado !#11 do /day".to_owned());
    Ok(())
}

pub fn social_gm_commands(env: &mut ScenarioEnv) -> Result<(), String> {
    let normal = env.login(CharSpec::default())?;
    let coin = env.world.mobs[normal.id].mob.coin;
    env.command(normal.id, "gm", "+set coin 4321");
    env.check_eq(env.world.mobs[normal.id].mob.coin, coin, "normal coin unchanged");

    let gm = env.login(CharSpec {
        gm: true,
        edit: Some(Box::new(|m, _| {
            m.base_score.level = 1010;
            m.current_score.level = 1010;
        })),
        ..CharSpec::default()
    })?;
    if env.world.mobs[gm.id].mob.current_score.level < 1008 {
        return Err(format!(
            "o GM entrou com nível {}",
            env.world.mobs[gm.id].mob.current_score.level
        ));
    }
    env.check_eq(env.world.session.ext[gm.id].admin, 1, "gm.admin=1");
    env.check_eq(env.world.session.ext[normal.id].admin, 0, "normal.admin=0");
    env.command(gm.id, "gm", "+set coin 4321");
    env.check_eq(env.world.mobs[gm.id].mob.coin, 4321, "gm set coin");
    env.check(env.saw_text(gm.id, "set coin"), || "esperado texto set coin".to_owned());

    env.command(gm.id, "gm", "+teleport 2200 2210");
    let (gx, gy) = (env.px(gm.id), env.py(gm.id));
    env.check((gx - 2200).abs() <= 2 && (gy - 2210).abs() <= 2, || {
        format!("o teleporte do GM levou para {gx},{gy}")
    });

    let notices = env.count_db(MSG_DB_NOTICE_OPCODE);
    env.command(gm.id, "gm", "+notice aviso do cenario");
    env.check_eq(env.count_db(MSG_DB_NOTICE_OPCODE), notices + 1, "db notice count");
    Ok(())
}

pub fn social_party(env: &mut ScenarioEnv) -> Result<(), String> {
    let (a, b) = pair(env, CharSpec::default(), CharSpec::default())?;
    send_party(env, a.id, b.id);
    let req = env
        .last_packet(b.id, MSG_SEND_REQ_PARTY_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| "o convite de grupo não chegou".to_owned())?;
    env.check_eq(usize::from(req.rd_u16(20)), a.id, "Leader.PartyID");
    env.check_eq(env.world.mobs[b.id].last_req_party as usize, a.id, "b.last_req_party");

    accept_party(env, b.id, a.id);
    env.check_eq(env.world.mobs[b.id].leader as usize, a.id, "b.leader");
    env.check_eq(env.world.mobs[a.id].party_list[0] as usize, b.id, "a.party_list[0]");
    env.check(env.got_packet(a.id, MSG_CNF_ADD_PARTY_OPCODE, |_| true), || {
        "A sem _MSG_CNFAddParty".to_owned()
    });
    env.check(env.got_packet(b.id, MSG_CNF_ADD_PARTY_OPCODE, |_| true), || {
        "B sem _MSG_CNFAddParty".to_owned()
    });

    let out = env.login(CharSpec::default())?;
    env.clear_inbox(out.id);
    env.clear_inbox(b.id);
    env.command(a.id, "", "=reuniao");
    env.check(got_whisper_from(env, b.id, a.id, "reuniao"), || {
        "B não recebeu chat de grupo".to_owned()
    });
    env.check(!env.got_packet(out.id, MSG_MESSAGE_WHISPER_OPCODE, |_| true), || {
        "chat de grupo vazou para out".to_owned()
    });

    env.clear_inbox(a.id);
    env.send_parm(b.id, MSG_REMOVE_PARTY_OPCODE, 0);
    env.check_eq(env.world.mobs[b.id].leader, 0, "b.leader=0");
    env.check_eq(env.world.mobs[a.id].party_list[0], 0, "a.party_list[0]=0");
    env.check(env.got_packet(a.id, MSG_REMOVE_PARTY_OPCODE, |_| true), || {
        "A sem _MSG_RemoveParty".to_owned()
    });

    accept_party(env, out.id, a.id);
    env.check_eq(env.world.mobs[out.id].leader, 0, "uninvited accept ignored");
    Ok(())
}

pub fn social_guild_invite_and_chat(env: &mut ScenarioEnv) -> Result<(), String> {
    let (a, b) = pair(env, guild_master(321, 10_000_000), CharSpec::default())?;
    let out = env.login(CharSpec::default())?;
    env.teleport(out.id, env.px(a.id) - 1, env.py(a.id))?;
    env.send_parm2(a.id, MSG_INVITE_GUILD_OPCODE, b.id as i32, 0);
    env.check_eq(env.world.mobs[b.id].mob.guild, 321, "b.guild=321");
    env.check_eq(env.world.mobs[b.id].mob.guild_level, 0, "b.guild_level=0");
    env.check_eq(env.world.mobs[a.id].mob.coin, 6_000_000, "a.coin=6M");
    env.check(env.saw_message(b.id, SN_JOINGUILD), || {
        "esperado _SN_JOINGUILD".to_owned()
    });

    env.clear_inbox(out.id);
    env.clear_inbox(b.id);
    env.command(a.id, "", "-reuniao da guilda");
    env.check(got_whisper_from(env, b.id, a.id, "reuniao da guilda"), || {
        "B não recebeu chat de guilda".to_owned()
    });
    env.check(!env.got_packet(out.id, MSG_MESSAGE_WHISPER_OPCODE, |_| true), || {
        "chat de guilda vazou para out".to_owned()
    });

    // Domingo, 6 de dezembro de 2026, 12:00 UTC.
    env.set_wall_clock(1_796_558_400);
    env.clear_inbox(a.id);
    env.send_parm2(a.id, MSG_INVITE_GUILD_OPCODE, out.id as i32, 0);
    env.check(env.saw_message(a.id, NN_NOT_EQUIP_SATURDAY), || {
        "esperado _NN_NotEquip_Saturday".to_owned()
    });
    env.check_eq(env.world.mobs[out.id].mob.guild, 0, "sunday invite blocked");
    Ok(())
}

pub fn social_guild_ally_and_war(env: &mut ScenarioEnv) -> Result<(), String> {
    let master = env.login(guild_master(321, 0))?;
    let allies = env.count_db(MSG_GUILD_ALLY_OPCODE);
    let pkt = encode_guild_ally(master.id as i16, env.sink.tick_ms(), 321, 654);
    env.send_raw(master.id, pkt);
    env.check_eq(env.count_db(MSG_GUILD_ALLY_OPCODE), allies + 1, "db ally count");

    let wars = env.count_db(MSG_WAR_OPCODE);
    env.send_parm2(master.id, MSG_WAR_OPCODE, 321, 654);
    env.check_eq(env.count_db(MSG_WAR_OPCODE), wars + 1, "db war count");

    env.send_parm2(master.id, MSG_WAR_OPCODE, 999, 654);
    let member = env.login(CharSpec::default())?;
    env.world.mobs[member.id].mob.guild = 321;
    env.world.mobs[member.id].mob.guild_level = 1;
    env.send_parm2(member.id, MSG_WAR_OPCODE, 321, 654);
    env.check_eq(env.count_db(MSG_WAR_OPCODE), wars + 1, "unauthorized war ignored");
    Ok(())
}

pub fn social_city_challenge(env: &mut ScenarioEnv) -> Result<(), String> {
    let npc = env
        .world
        .mobs
        .iter()
        .enumerate()
        .take(MAX_MOB)
        .skip(MAX_USER)
        .find(|(_, m)| m.mode != MOB_EMPTY && m.mob.merchant == 6 && m.mob.base_score.level == 0)
        .map(|(i, _)| i)
        .ok_or_else(|| "sem o NPC da zona de Armia (Merchant 6, nível 0)".to_owned())?;
    let p = env.login(CharSpec::default())?;
    let (nx, ny) = (env.world.mobs[npc].target_x, env.world.mobs[npc].target_y);
    env.teleport(p.id, nx + 1, ny + 1)?;

    env.world.world_state.week_mode = 0;
    env.world.world_state.guild_zones[0].challange_guild = 0;
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_CHALLANGE_OPCODE, npc as i32);
    env.check(env.saw_message(p.id, SN_NO_CHALLANGER), || {
        "esperado _SN_No_Challanger".to_owned()
    });

    env.world.world_state.week_mode = 5;
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_CHALLANGE_OPCODE, npc as i32);
    env.check(env.got_packet(p.id, MSG_REQ_CHALLANGE_OPCODE, |_| true), || {
        "esperado _MSG_ReqChallange".to_owned()
    });

    env.clear_inbox(p.id);
    env.send_parm2(p.id, MSG_CHALLANGE_CONFIRM_OPCODE, npc as i32, 0);
    env.check(env.saw_message(p.id, NN_ONLY_GUILD_MASTER_CAN_LO), || {
        "esperado _NN_Only_Guild_Master_can".to_owned()
    });
    let nname = latin1_cstr(&env.world.mobs[npc].mob.mob_name);
    env.note(format!("NPC da zona: {nname} em {nx},{ny}"));
    Ok(())
}
