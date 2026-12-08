//! Safe Rust slash/whisper command parser (`/...`) extracted from `OnControl_ChatInput`.
//!
//! Fixes **Latent Bugs #8 and #10**:
//! - Truncates localized shout/command names (`g_pMessageStringTable[389]`) safely into 16-byte
//!   `whisper_name` instead of overflowing via `strcpy`.
//! - Properly skips leading whitespace after `'/'` when computing message body offset in
//!   production mode (`"/   Rival   hello"` -> target `"Rival"`, body `"hello"`).

use tmclient_common::strings::{check_guild_name, trans_curse};

use crate::chat_router::{ChatInputContext, ChatOutcome, ChatRouterState};
use crate::text_format::{copy_cstr, cstr_slice};
use crate::wire_packets::{
    B_CHAT_SELECT_CITY, B_CHAT_SELECT_GUILD, B_CHAT_SELECT_GUILD2, B_CHAT_SELECT_KINGDOM, B_CHAT_SELECT_NOMAL,
    B_CHAT_SELECT_PARTY, B_CHAT_SELECT_SHOUT, B_CHAT_SELECT_WHISPER, encode_message_whisper,
};

/// Routes a `'/'`-prefixed command or player whisper safely.
pub fn route_slash_command(
    state: &mut ChatRouterState,
    chat_bytes: &[u8],
    active_buf: &[u8; 128],
    ctx: &ChatInputContext<'_>,
) -> ChatOutcome {
    let mut out = ChatOutcome::default();
    let after_slash = &chat_bytes[1..];
    let trimmed = trim_ascii_start(after_slash);
    let cmd_end = trimmed
        .iter()
        .position(u8::is_ascii_whitespace)
        .unwrap_or(trimmed.len());
    let raw_cmd = &trimmed[..cmd_end];

    if raw_cmd == b"relo"
        || raw_cmd == cstr_slice((ctx.msg_table)(234))
        || raw_cmd == b"Relocate"
        || raw_cmd == b"relocate"
    {
        if !ctx.autotrade_visible {
            let arg_rest = trim_ascii_start(&trimmed[cmd_end..]);
            let arg_end = arg_rest
                .iter()
                .position(u8::is_ascii_whitespace)
                .unwrap_or(arg_rest.len());
            copy_cstr(&mut state.summoner2, &arg_rest[..arg_end]);
            state.last_relo_state = 2;
            state.last_relo_time = ctx.server_time;
            out.clear_edit_chat = true;
            out.close_edit_panel = true;
        }
        out.return_code = 1;
        return out;
    }

    let mut target_buf = [0_u8; 16];
    if raw_cmd.len() >= 16 {
        target_buf[..14].copy_from_slice(&raw_cmd[..14]);
    } else {
        copy_cstr(&mut target_buf, raw_cmd);
    }
    let target = cstr_slice(&target_buf);
    copy_cstr(&mut state.whisper_name, target);
    state.push_whisper_history(target);

    let full_edit = cstr_slice(active_buf);
    let mut msg_body = [0_u8; 128];
    if ctx.legacy_compat {
        if full_edit.len() > raw_cmd.len() + 2 {
            copy_cstr(&mut msg_body, &full_edit[raw_cmd.len() + 2..]);
        }
    } else {
        let lead_spaces = after_slash.len() - trimmed.len();
        let body_offset = 1 + lead_spaces + cmd_end;
        if full_edit.len() > body_offset {
            let rest = &full_edit[body_offset..];
            copy_cstr(&mut msg_body, trim_ascii_start(rest));
        }
    }
    trans_curse(&mut msg_body, ctx.curse_rules);

    let in_anim = ctx.progress_rate < 0.9_f32 && ctx.progress_rate > 0.0_f32;
    let mut wire_mob = [0_u8; 16];
    copy_cstr(&mut wire_mob, target);
    let mut send_pkt = true;

    if target == b"summonguild" {
        if in_anim {
            out.return_code = 1;
            return out;
        }
    } else if target == b"king" || target == b"kingdom" || target == b"King" || target == b"Kingdom" {
        if in_anim {
            out.return_code = 1;
            return out;
        }
        state.last_whisper_pkt = encode_message_whisper(ctx.char_id, &wire_mob, &msg_body, 0);
        state.last_whisper_state = 1;
        state.last_whisper_time = ctx.server_time;
        send_pkt = false;
    } else if target == cstr_slice((ctx.msg_table)(389)) {
        copy_cstr(&mut wire_mob, b"spk");
        copy_cstr(&mut state.whisper_name, (ctx.msg_table)(389));
    } else if target == cstr_slice((ctx.msg_table)(386)) {
        if ctx.guild_level != 0 || check_guild_name(cstr_slice(&msg_body), false) == 0 {
            out.panel_notice_idx = Some((370, 2000));
            out.return_code = 1;
            return out;
        }
        copy_cstr(&mut wire_mob, b"create");
    } else if target == cstr_slice((ctx.msg_table)(387)) {
        if ctx.guild_level != 9 && !(3..=8).contains(&ctx.guild_level) {
            out.panel_notice_idx = Some((373, 2000));
            out.return_code = 1;
            return out;
        }
        copy_cstr(&mut wire_mob, b"handover");
    } else if target == cstr_slice((ctx.msg_table)(391)) {
        copy_cstr(&mut wire_mob, b"getout");
    } else if target == cstr_slice((ctx.msg_table)(390)) {
        copy_cstr(&mut wire_mob, b"war");
    } else if target == b"srv" {
        out.clear_edit_chat = true;
        out.return_code = 1;
        return out;
    } else if target == cstr_slice((ctx.msg_table)(496)) {
        copy_cstr(&mut wire_mob, b"item_lock");
    } else if target == cstr_slice((ctx.msg_table)(497)) {
        copy_cstr(&mut wire_mob, b"item_unlock");
    } else if target == b"tab" {
        if in_anim || cstr_slice(ctx.nick_name) == cstr_slice(&msg_body) {
            out.return_code = 1;
            return out;
        }
        copy_cstr(&mut state.temp_nick, cstr_slice(&msg_body));
    }

    if send_pkt {
        out.packet_160 = Some(encode_message_whisper(ctx.char_id, &wire_mob, &msg_body, 0));
    }
    out.clear_edit_chat = true;

    let mut fmt_line = [0_u8; 160];
    if target == b"r" || target == b"re" {
        format_reply_whisper(&mut fmt_line, ctx.mob_name, (ctx.msg_table)(61), &msg_body);
    } else {
        format_target_whisper(&mut fmt_line, ctx.mob_name, target, &msg_body);
    }
    out.wrapped_line = Some((fmt_line, 0xFFFF_FF00));
    state.chat_time = ctx.server_time;
    out
}

#[inline]
fn trim_ascii_start(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn format_reply_whisper(dst: &mut [u8; 160], name: &[u8], tag: &[u8], body: &[u8]) {
    let mut p = 0_usize;
    dst[p] = b'[';
    p += 1;
    p += copy_cstr(&mut dst[p..150], name);
    p += copy_cstr(&mut dst[p..153], b"] [");
    p += copy_cstr(&mut dst[p..156], tag);
    p += copy_cstr(&mut dst[p..159], b"]> ");
    let _ = copy_cstr(&mut dst[p..], body);
}

fn format_target_whisper(dst: &mut [u8; 160], name: &[u8], target: &[u8], body: &[u8]) {
    let mut p = 0_usize;
    dst[p] = b'[';
    p += 1;
    p += copy_cstr(&mut dst[p..150], name);
    p += copy_cstr(&mut dst[p..154], b"] : ");
    p += copy_cstr(&mut dst[p..157], target);
    p += copy_cstr(&mut dst[p..159], b"> ");
    let _ = copy_cstr(&mut dst[p..], body);
}

impl ChatRouterState {
    /// Updates `chat_type` and `chat_select` for `OnControl_ChatSelect` safely without overflow.
    pub fn select_channel(&mut self, control_id: u32, btn_label: &[u8], msg_389: &[u8]) {
        match control_id {
            B_CHAT_SELECT_NOMAL => self.chat_type[0] = 0,
            B_CHAT_SELECT_WHISPER => {
                let mut tmp = [0_u8; 64];
                tmp[0] = b'/';
                let n = copy_cstr(&mut tmp[1..62], &self.whisper_name.clone());
                tmp[1 + n] = b' ';
                tmp[2 + n] = 0;
                self.chat_type = tmp;
            }
            B_CHAT_SELECT_PARTY => {
                let _ = copy_cstr(&mut self.chat_type, b"=");
            }
            B_CHAT_SELECT_GUILD => {
                let _ = copy_cstr(&mut self.chat_type, b"-");
            }
            B_CHAT_SELECT_GUILD2 => {
                let _ = copy_cstr(&mut self.chat_type, b"--");
            }
            B_CHAT_SELECT_CITY => {
                let _ = copy_cstr(&mut self.chat_type, b"@");
            }
            B_CHAT_SELECT_KINGDOM => {
                let _ = copy_cstr(&mut self.chat_type, b"@@");
            }
            B_CHAT_SELECT_SHOUT => {
                let mut tmp = [0_u8; 64];
                tmp[0] = b'/';
                let n = copy_cstr(&mut tmp[1..62], msg_389);
                tmp[1 + n] = b' ';
                tmp[2 + n] = 0;
                self.chat_type = tmp;
            }
            _ => {}
        }
        copy_cstr(&mut self.chat_select, btn_label);
    }

    /// Toggles general chat filter (`OnControl_ChatGeneralToggle`) and returns notice line.
    pub fn toggle_general_filter(&mut self, msg_452: &[u8], msg_446: &[u8], msg_447: &[u8]) -> [u8; 128] {
        self.chat_general_selected = !self.chat_general_selected;
        let suffix = if self.chat_general_selected { msg_446 } else { msg_447 };
        let mut buf = [0_u8; 128];
        let n1 = copy_cstr(&mut buf, msg_452);
        copy_cstr(&mut buf[n1..], suffix);
        buf
    }
}
