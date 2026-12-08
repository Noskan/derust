//! Deterministic Workload 3 (`ChatRouterState`, flood guard, slash commands, channel selectors,
//! and backdrop opacity cycle) mirroring `bench_parity_legacy.cpp` 1:1.

use crate::chat_router::ChatInputContext;
use crate::listbox_model::ListBoxItemData;
use crate::text_format::copy_cstr;
use crate::wire_packets::{
    B_CHAT_SELECT_CITY, B_CHAT_SELECT_GUILD, B_CHAT_SELECT_GUILD2, B_CHAT_SELECT_KINGDOM, B_CHAT_SELECT_NOMAL,
    B_CHAT_SELECT_PARTY, B_CHAT_SELECT_SHOUT, B_CHAT_SELECT_WHISPER,
};
use crate::workload::{FnvHash, Lcg, Wave6Assets, Wave6Rig};

const CHATS: [&[u8]; 14] = [
    b"Ola mundo WYD",
    b"=Mensagem da party",
    b"-Mensagem da guilda",
    b"--Mensagem alianca",
    b"@Chat cidade",
    b"@@Chat reino",
    b"/Rival Bora duelo no deserto",
    b"/r Partiu arena",
    b"effects",
    b"fps",
    b"exp",
    b"/time",
    b"/gm Preciso de suporte",
    b"Flood test rapido",
];
const CHAT_SEL_IDS: [u32; 8] = [
    B_CHAT_SELECT_NOMAL,
    B_CHAT_SELECT_WHISPER,
    B_CHAT_SELECT_PARTY,
    B_CHAT_SELECT_GUILD,
    B_CHAT_SELECT_GUILD2,
    B_CHAT_SELECT_CITY,
    B_CHAT_SELECT_KINGDOM,
    B_CHAT_SELECT_SHOUT,
];
const CHAT_SEL_LABELS: [&[u8]; 8] = [
    b"Normal", b"Whisper", b"Party", b"Guild", b"Guild2", b"City", b"King", b"Shout",
];

/// Runs Workload 3 and returns the resulting `server_time` timestamp.
pub fn run_workload_3(
    rng: &mut Lcg,
    rig: &mut Wave6Rig,
    assets: &Wave6Assets,
    legacy_compat: bool,
    h: &mut FnvHash,
) -> u32 {
    let mut edit_chat_buf = [0_u8; 128];
    let mut chat_now = 200_000_u32;

    for c in 0..14_usize {
        chat_now += if c == 13 { 200 } else { rng.range(1500, 2500) as u32 };
        let idx = (c + rng.range(0, 3) as usize) % 14;
        copy_cstr(&mut edit_chat_buf, CHATS[idx]);

        let mob_name = rig.mob_state.mob_name;
        let msg_fn = |m_idx: usize| assets.msg(m_idx);
        let out = rig.chat_router.process_chat_input(
            &edit_chat_buf,
            &mut rig.visual,
            &ChatInputContext {
                server_time: chat_now,
                char_id: 100,
                mob_name: &mob_name,
                nick_name: b"",
                key_type: 0,
                party_count: 0,
                autotrade_visible: false,
                guild_level: 9,
                progress_rate: 0.0,
                curse_rules: &[],
                msg_table: &msg_fn,
                legacy_compat,
            },
        );
        if out.clear_edit_chat {
            edit_chat_buf[0] = 0;
        }
        if let Some(p140) = out.packet_140 {
            rig.push_packet(&p140);
        }
        if let Some(p160) = out.packet_160 {
            rig.push_packet(&p160);
        }
        if let Some((line, col)) = out.sys_line {
            rig.chat_list.add_item(ListBoxItemData::new_text(&line, col), 123_456);
        }
        if let Some((wline, col)) = out.wrapped_line {
            rig.chat_list.add_wrapped_text(&wline, col, 40, 123_456);
        }
        if out.trigger_score_refresh {
            rig.skill_grids.update_learned(
                rig.mob_state.mob.class,
                rig.mob_state.mob.learned_skill[0],
                rig.mob_state.mob.learned_skill[1],
            );
        }

        if c.is_multiple_of(3) {
            let sel_slot = rng.range(0, 6) as usize;
            rig.chat_router
                .select_channel(CHAT_SEL_IDS[sel_slot], CHAT_SEL_LABELS[sel_slot], assets.msg(389));
            copy_cstr(&mut edit_chat_buf, &rig.chat_router.chat_type);
        }
        if c.is_multiple_of(4) {
            let notice = rig
                .chat_router
                .toggle_general_filter(assets.msg(452), assets.msg(446), assets.msg(447));
            rig.chat_general_list
                .add_item(ListBoxItemData::new_text(&notice, 0xFFCC_AAFF), 123_456);
        }
    }

    for _ in 0..5 {
        h.u32(rig.visual.cycle_chat_backdrop());
    }
    h.cstr(&rig.chat_router.whisper_name);
    h.cstr(&rig.chat_router.chat_type);
    h.cstr(&rig.chat_router.chat_select);
    for (ch, wh) in rig
        .chat_router
        .last_chat_list
        .iter()
        .zip(rig.chat_router.whisper_list.iter())
    {
        h.cstr(ch);
        h.cstr(wh);
    }
    h.i32(i32::from(rig.visual.hide_effect));
    h.i32(i32::from(rig.visual.hide_skill_buff));
    h.i32(i32::from(rig.visual.suppress_exp_chat));
    h.i32(i32::from(rig.visual.draw_fps));
    h.i32(0);
    h.i32(rig.chat_list.num_items());
    for it in &rig.chat_list.items {
        h.cstr(&it.text);
        h.u32(it.color);
    }

    chat_now
}
