//! Pure Safe Rust chat input router, 4-slot flood guard, 5-entry history & whisper rings,
//! local visual toggles, and channel prefix dispatcher (`TMFieldScene_Controls.cpp`).
//!
//! Slash/whisper command parsing lives in [`crate::chat_slash`] so every module stays `<= 360` LOC.

use tmclient_common::strings::{check_chat_valid, trans_curse};
use tmclient_common::types::CurseRule;

use crate::cc_macro::VisualOptionsState;
use crate::chat_slash::route_slash_command;
use crate::text_format::{copy_cstr, cstr_slice};
use crate::wire_packets::{encode_message_chat, encode_message_whisper};

/// Persistent chat router state owned by the field scene.
#[derive(Clone, Debug)]
pub struct ChatRouterState {
    pub last_chat_time: [u32; 4],
    pub chat_time: u32,
    pub last_chat_list: [[u8; 128]; 5],
    pub whisper_list: [[u8; 16]; 5],
    pub whisper_name: [u8; 16],
    pub chat_type: [u8; 64],
    pub chat_select: [u8; 64],
    pub summoner2: [u8; 64],
    pub temp_nick: [u8; 32],
    pub chat_index: i16,
    pub whisper_index: i16,
    pub last_relo_state: i8,
    pub last_relo_time: u32,
    pub last_whisper_state: i8,
    pub last_whisper_time: u32,
    pub last_whisper_pkt: [u8; 160],
    pub chat_general_selected: bool,
}

impl Default for ChatRouterState {
    fn default() -> Self {
        Self {
            last_chat_time: [0; 4],
            chat_time: 0,
            last_chat_list: [[0; 128]; 5],
            whisper_list: [[0; 16]; 5],
            whisper_name: [0; 16],
            chat_type: [0; 64],
            chat_select: [0; 64],
            summoner2: [0; 64],
            temp_nick: [0; 32],
            chat_index: 0,
            whisper_index: 0,
            last_relo_state: 0,
            last_relo_time: 0,
            last_whisper_state: 0,
            last_whisper_time: 0,
            last_whisper_pkt: [0; 160],
            chat_general_selected: false,
        }
    }
}

/// Environment snapshot passed into [`ChatRouterState::process_chat_input`].
pub struct ChatInputContext<'a> {
    pub server_time: u32,
    pub char_id: u16,
    pub mob_name: &'a [u8],
    pub nick_name: &'a [u8],
    pub key_type: i32,
    pub party_count: i32,
    pub autotrade_visible: bool,
    pub guild_level: i16,
    pub progress_rate: f32,
    pub curse_rules: &'a [CurseRule],
    pub msg_table: &'a dyn Fn(usize) -> &'a [u8],
    pub legacy_compat: bool,
}

/// Result produced by processing a single chat input submission.
#[derive(Clone, Debug, Default)]
pub struct ChatOutcome {
    pub return_code: i32,
    pub clear_edit_chat: bool,
    pub close_edit_panel: bool,
    pub trigger_help: bool,
    pub trigger_score_refresh: bool,
    pub packet_140: Option<[u8; 140]>,
    pub packet_160: Option<[u8; 160]>,
    pub wrapped_line: Option<([u8; 160], u32)>,
    pub sys_line: Option<([u8; 128], u32)>,
    pub panel_notice_idx: Option<(usize, u32)>,
    pub overhead_bubble: Option<([u8; 128], u32)>,
}

impl ChatRouterState {
    /// Resets all active buffers and timestamps in `O(1)` without zeroing full 640-byte history arrays.
    #[inline]
    pub fn reset(&mut self) {
        self.last_chat_time = [0; 4];
        self.chat_time = 0;
        for s in &mut self.last_chat_list {
            s[0] = 0;
        }
        for w in &mut self.whisper_list {
            w[0] = 0;
        }
        self.whisper_name[0] = 0;
        self.chat_type[0] = 0;
        self.chat_select[0] = 0;
        self.summoner2[0] = 0;
        self.temp_nick[0] = 0;
        self.chat_index = 0;
        self.whisper_index = 0;
        self.last_relo_state = 0;
        self.last_relo_time = 0;
        self.last_whisper_state = 0;
        self.last_whisper_time = 0;
        self.chat_general_selected = false;
    }
    pub fn push_chat_history(&mut self, text: &[u8]) {
        if self.last_chat_list[0][0] != 0 {
            if cstr_slice(&self.last_chat_list[0]) != text {
                self.last_chat_list.copy_within(0..4, 1);
                copy_cstr(&mut self.last_chat_list[0], text);
            }
        } else {
            for slot in &mut self.last_chat_list {
                copy_cstr(slot, text);
            }
        }
        self.chat_index = 0;
    }

    /// Pushes an entry into the 5-slot whisper target ring (`m_szWhisperList`).
    pub fn push_whisper_history(&mut self, target: &[u8]) {
        if self.whisper_list[0][0] != 0 {
            if cstr_slice(&self.whisper_list[0]) != target {
                self.whisper_list.copy_within(0..4, 1);
                copy_cstr(&mut self.whisper_list[0], target);
            }
        } else {
            for slot in &mut self.whisper_list {
                copy_cstr(slot, target);
            }
        }
        self.whisper_index = 0;
    }

    /// Evaluates `TMFieldScene::OnControl_ChatInput` cleanly and safely.
    pub fn process_chat_input(
        &mut self,
        raw_input: &[u8],
        vis: &mut VisualOptionsState,
        ctx: &ChatInputContext<'_>,
    ) -> ChatOutcome {
        let mut out = ChatOutcome::default();
        let edit = cstr_slice(raw_input);
        if edit.is_empty() {
            if ctx.key_type == 0 {
                out.close_edit_panel = true;
            }
            out.return_code = 1;
            return out;
        }

        let oldest = self.last_chat_time[3];
        self.last_chat_time[3] = self.last_chat_time[2];
        self.last_chat_time[2] = self.last_chat_time[1];
        self.last_chat_time[1] = self.last_chat_time[0];
        self.last_chat_time[0] = ctx.server_time;

        if ctx.server_time.wrapping_sub(oldest) < 4000 {
            out.panel_notice_idx = Some((33, 2000));
            out.clear_edit_chat = true;
            out.return_code = 1;
            return out;
        }

        self.push_chat_history(edit);

        if edit == cstr_slice((ctx.msg_table)(191)) {
            out.clear_edit_chat = true;
            out.return_code = 1;
            return out;
        }
        if edit == b"/help" {
            out.trigger_help = true;
            out.clear_edit_chat = true;
            out.return_code = 1;
            return out;
        }
        if edit == b"effects" {
            let next = !vis.hide_effect;
            vis.hide_effect = next;
            vis.hide_skill_buff = next;
            vis.hide_skill_buff2 = next;
            out.clear_edit_chat = true;
            out.return_code = 1;
            return out;
        }
        if edit == b"fps" {
            vis.draw_fps = !vis.draw_fps;
            out.clear_edit_chat = true;
            out.trigger_score_refresh = true;
            out.return_code = 1;
            return out;
        }
        if edit == b"effect" {
            vis.show_effects = !vis.show_effects;
            out.clear_edit_chat = true;
            out.return_code = 1;
            return out;
        }
        if edit == b"effectold" {
            vis.hide_skill_buff = !vis.hide_skill_buff;
            out.clear_edit_chat = true;
            out.return_code = 1;
            return out;
        }
        if edit == b"exp" {
            vis.suppress_exp_chat = !vis.suppress_exp_chat;
            let mut msg = [0_u8; 128];
            let txt: &[u8] = if vis.suppress_exp_chat {
                b"Show Exp : OFF"
            } else {
                b"Show Exp : ON"
            };
            copy_cstr(&mut msg, txt);
            out.sys_line = Some((msg, 0xFFFF_AAAA));
            out.return_code = 1;
            return out;
        }

        let mut active_buf = [0_u8; 128];
        copy_cstr(&mut active_buf, edit);
        let mut chat_check = [0_u8; 128];
        copy_cstr(&mut chat_check, edit);
        if check_chat_valid(cstr_slice(&chat_check)) == 0 {
            copy_cstr(&mut active_buf, (ctx.msg_table)(1521));
        }
        let chat_bytes = cstr_slice(&chat_check);

        match chat_bytes.first().copied().unwrap_or(0) {
            b'-' => {
                let (col, start) = if chat_bytes.get(1) == Some(&b'-') {
                    (0xFF00_FFFF, 2)
                } else {
                    (0xFFAA_FFFF, 1)
                };
                emit_channel_whisper(&mut out, &active_buf, col, 3, start, ctx);
                self.chat_time = ctx.server_time;
            }
            b'=' => {
                if ctx.party_count <= 0 {
                    out.clear_edit_chat = true;
                    out.return_code = 0;
                    return out;
                }
                emit_channel_whisper(&mut out, &active_buf, 0xFFFF_99FF, 1, 1, ctx);
                self.chat_time = ctx.server_time;
            }
            b'@' => {
                let (col, start) = if chat_bytes.get(1) == Some(&b'@') {
                    (0xF0F6_0AFF, 2)
                } else {
                    (0xFF00_AAFF, 1)
                };
                emit_channel_whisper(&mut out, &active_buf, col, 3, start, ctx);
                self.chat_time = ctx.server_time;
            }
            b'/' => {
                return route_slash_command(self, chat_bytes, &active_buf, ctx);
            }
            _ => {
                let mut body = [0_u8; 128];
                copy_cstr(&mut body, cstr_slice(&active_buf));
                trans_curse(&mut body, ctx.curse_rules);
                out.packet_140 = Some(encode_message_chat(ctx.char_id, &body));
                out.clear_edit_chat = true;

                let clean_body = cstr_slice(&body);
                let (disp, delay) = if clean_body.first() == Some(&b'*') {
                    (&clean_body[1..], 10_000_u32)
                } else {
                    (clean_body, 3_000_u32)
                };
                let mut fmt_line = [0_u8; 160];
                format_bracket_msg(&mut fmt_line, ctx.mob_name, disp);
                out.wrapped_line = Some((fmt_line, 0xFFFF_AAAA));

                let suppress_bubble = if ctx.legacy_compat {
                    chat_bytes.starts_with(b"+set")
                } else {
                    chat_bytes.starts_with(b"+set ")
                };
                if !suppress_bubble {
                    let mut bub = [0_u8; 128];
                    copy_cstr(&mut bub, disp);
                    out.overhead_bubble = Some((bub, delay));
                }
                self.chat_time = ctx.server_time;
            }
        }
        out
    }
}

fn emit_channel_whisper(
    out: &mut ChatOutcome,
    active_buf: &[u8; 128],
    color: u32,
    color_id: i16,
    start_idx: usize,
    ctx: &ChatInputContext<'_>,
) {
    let mut body = [0_u8; 128];
    copy_cstr(&mut body, cstr_slice(active_buf));
    trans_curse(&mut body, ctx.curse_rules);
    out.packet_160 = Some(encode_message_whisper(ctx.char_id, b"", &body, color_id));
    out.clear_edit_chat = true;

    let clean = cstr_slice(&body);
    let disp = if start_idx <= clean.len() {
        &clean[start_idx..]
    } else {
        b""
    };
    let mut fmt_line = [0_u8; 160];
    format_bracket_msg(&mut fmt_line, ctx.mob_name, disp);
    out.wrapped_line = Some((fmt_line, color));
}

pub(crate) fn format_bracket_msg(dst: &mut [u8; 160], name: &[u8], body: &[u8]) {
    let mut p = 0_usize;
    dst[p] = b'[';
    p += 1;
    p += copy_cstr(&mut dst[p..156], name);
    p += copy_cstr(&mut dst[p..158], b"]> ");
    let _ = copy_cstr(&mut dst[p..], body);
}
