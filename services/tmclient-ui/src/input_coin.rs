//! Pure Safe Rust modal numeric/text input reducer for coin deposits, cargo withdrawals,
//! P2P trade gold & confirmation lock, AutoTrade shop setup, subguild creation, and stack splitting
//! (`TMFieldScene_Controls.cpp::{OnControl_Money, OnControl_CargoMoney, OnControl_InputOk, OnControl_AutoTrade667, OnControl_TradeCheck}`).
//!
//! Fixes **Latent Bugs #11, #12, and #13** (`INT32_MAX` truncation, dead `j == 11` AutoTrade guard,
//! and null `m_pPGTOver` + `text[strlen(str2)+1]` heap over-read in `subcreate`).

use tmclient_common::item_sanc::get_item_amount;
use tmclient_common::strings::{check_guild_name, trans_curse};
use tmclient_common::types::{CurseRule, Item};

use crate::chat_router::ChatRouterState;
use crate::text_format::{copy_cstr, cstr_slice, write_padded_i64};
use crate::wire_packets::{
    AutoTradePacketState, MSG_ALLY_COIN_OPCODE, MSG_BET_COIN_OPCODE, MSG_DECLARATION_OF_WAR_OPCODE, MSG_DEPOSIT_OPCODE,
    MSG_SPLIT_ITEM_OPCODE, MSG_WITHDRAW_OPCODE, TradePacketState, encode_message_whisper, encode_std_parm,
    encode_std_parm3,
};

/// Result of clicking `B_MONEY` (`OnControl_Money`) or `B_CARGO_MONEY` (`OnControl_CargoMoney`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenCoinPrompt {
    pub return_code: i32,
    pub opened: bool,
    pub close_panel: bool,
    pub hide_chat_select: bool,
    pub coin_msg_type: i32,
    pub prompt_msg_idx: usize,
}

/// Evaluates `OnControl_Money`.
#[must_use]
pub fn eval_money_button(
    is_dead: bool,
    cargo_visible: bool,
    cargo1_visible: bool,
    trade_visible: bool,
    cur_trade_money: i32,
) -> OpenCoinPrompt {
    if is_dead {
        return OpenCoinPrompt {
            return_code: 1,
            ..OpenCoinPrompt::default()
        };
    }
    if cargo1_visible || cargo_visible {
        OpenCoinPrompt {
            return_code: 0,
            opened: true,
            close_panel: false,
            hide_chat_select: true,
            coin_msg_type: 0,
            prompt_msg_idx: 136,
        }
    } else if trade_visible {
        if cur_trade_money > 0 {
            OpenCoinPrompt {
                return_code: 1,
                ..OpenCoinPrompt::default()
            }
        } else {
            OpenCoinPrompt {
                return_code: 0,
                opened: true,
                close_panel: false,
                hide_chat_select: true,
                coin_msg_type: 1,
                prompt_msg_idx: 137,
            }
        }
    } else {
        OpenCoinPrompt {
            return_code: 0,
            opened: false,
            close_panel: true,
            hide_chat_select: true,
            coin_msg_type: 0,
            prompt_msg_idx: 0,
        }
    }
}

/// Evaluates `OnControl_CargoMoney`.
#[must_use]
pub fn eval_cargo_money_button(is_dead: bool, autotrade_visible: bool, cargo_visible: bool) -> OpenCoinPrompt {
    if !is_dead && !autotrade_visible && cargo_visible {
        OpenCoinPrompt {
            return_code: 1,
            opened: true,
            close_panel: false,
            hide_chat_select: true,
            coin_msg_type: 2,
            prompt_msg_idx: 138,
        }
    } else {
        OpenCoinPrompt {
            return_code: 1,
            ..OpenCoinPrompt::default()
        }
    }
}

/// Selected stackable item context for mode `12` (`MSG_SplitItem`).
#[derive(Clone, Copy, Debug)]
pub struct SplitItemContext {
    pub item: Item,
    pub cell_x: i32,
    pub cell_y: i32,
    pub grid_control_id: u32,
    pub check_type_result: i16,
}

/// Inputs for [`eval_input_ok`].
pub struct InputOkContext<'a> {
    pub coin_msg_type: i32,
    pub my_id: u16,
    pub char_id: u16,
    pub my_name: &'a [u8],
    pub peer_name: Option<&'a [u8]>,
    pub server_time: u32,
    pub inv_coin: i32,
    pub cargo_coin: i32,
    pub last_autotrade_pos: i32,
    pub autotrade_slot_occupied: [bool; 10],
    pub cargo_item_at_pos: Option<Item>,
    pub split_ctx: Option<SplitItemContext>,
    pub curse_rules: &'a [CurseRule],
    pub legacy_compat: bool,
}

/// Side-effect descriptor returned by [`eval_input_ok`].
#[derive(Clone, Debug, Default)]
pub struct InputOkOutcome {
    pub return_code: i32,
    pub close_dialog: bool,
    pub replace_edit_text: Option<[u8; 32]>,
    pub panel_notice_idx: Option<(usize, u32)>,
    pub max_price_notice: bool,
    pub packet_16: Option<[u8; 16]>,
    pub packet_24: Option<[u8; 24]>,
    pub packet_156: Option<[u8; 156]>,
    pub packet_160: Option<[u8; 160]>,
    pub trade_gold_display: Option<[u8; 32]>,
    pub updated_last_check_time: Option<u32>,
    pub open_autotrade_setup: bool,
    pub placed_autotrade_slot: Option<(usize, Item, i32)>,
    pub autotrade_full_rejected: bool,
    pub clear_last_autotrade_pos: bool,
    pub trigger_capsule: bool,
    pub trigger_pass_sell2: bool,
}

/// Evaluates `TMFieldScene::OnControl_InputOk` across all 13 modal modes (`0..=12`).
pub fn eval_input_ok(
    raw_text: &[u8],
    trade: &mut TradePacketState,
    autotrade: &mut AutoTradePacketState,
    chat_state: &mut ChatRouterState,
    ctx: &InputOkContext<'_>,
) -> InputOkOutcome {
    let mut out = InputOkOutcome {
        return_code: 1,
        ..InputOkOutcome::default()
    };
    let src = cstr_slice(raw_text);

    if src == b"all" {
        let fill_val = if matches!(ctx.coin_msg_type, 0 | 1 | 7) {
            Some(ctx.inv_coin)
        } else if ctx.coin_msg_type == 2 {
            Some(ctx.cargo_coin)
        } else {
            None
        };
        if let Some(v) = fill_val {
            let mut buf = [0_u8; 32];
            let n = write_padded_i64(&mut buf[..31], i64::from(v), 0, b' ');
            buf[n] = 0;
            out.replace_edit_text = Some(buf);
        }
        return out;
    }
    if src.is_empty() {
        return out;
    }

    let mut sanitized = [0_u8; 128];
    let len = copy_cstr(&mut sanitized, src);
    let has_non_digit = sanitized[..len].iter().any(|&b| !b.is_ascii_digit());
    for b in &mut sanitized[..len] {
        if *b == b'%' {
            *b = b'!';
        }
    }
    let parsed_val = parse_leading_i64(&sanitized[..len]);

    let mode = ctx.coin_msg_type;
    if !matches!(mode, 3 | 6 | 8 | 11 | 12) {
        let over_cap = if ctx.legacy_compat {
            mode == 0 && parsed_val > i64::from(ctx.inv_coin)
        } else {
            parsed_val > i64::from(i32::MAX)
                || (mode == 0 && parsed_val > i64::from(ctx.inv_coin))
                || (mode == 2 && parsed_val > i64::from(ctx.cargo_coin))
        };
        if has_non_digit || parsed_val < 0 || over_cap {
            out.panel_notice_idx = Some((34, 1000));
            return out;
        }
    }
    if has_non_digit && mode == 12 {
        out.panel_notice_idx = Some((409, 1000));
        return out;
    }
    if mode == 4 && (has_non_digit || !(0..=1_999_999_999).contains(&parsed_val)) {
        if parsed_val > 1_999_999_999 {
            out.max_price_notice = true;
        } else {
            out.panel_notice_idx = Some((34, 1000));
        }
        return out;
    }

    match mode {
        0 => out.packet_16 = Some(encode_std_parm(MSG_DEPOSIT_OPCODE, ctx.my_id, parsed_val as i32)),
        1 => {
            trade.my_check = 0;
            trade.trade_money = parsed_val as i32;
            out.updated_last_check_time = Some(ctx.server_time);
            out.packet_156 = Some(trade.to_bytes());
            let mut disp = [0_u8; 32];
            let n = write_padded_i64(&mut disp[..31], parsed_val, 10, b' ');
            disp[n] = 0;
            out.trade_gold_display = Some(disp);
        }
        2 => out.packet_16 = Some(encode_std_parm(MSG_WITHDRAW_OPCODE, ctx.my_id, parsed_val as i32)),
        3 => {
            autotrade.target_id = ctx.my_id;
            copy_cstr(&mut autotrade.desc, &sanitized[..len]);
            out.open_autotrade_setup = true;
        }
        4 => {
            if ctx.last_autotrade_pos >= 0 {
                if let Some(slot) = ctx.autotrade_slot_occupied.iter().position(|&occ| !occ) {
                    let Some(cargo_item) = ctx.cargo_item_at_pos else {
                        return out;
                    };
                    autotrade.carry_pos[slot] = ctx.last_autotrade_pos as i8;
                    autotrade.trade_money[slot] = parsed_val as i32;
                    autotrade.items[slot] = cargo_item;
                    out.placed_autotrade_slot = Some((slot, cargo_item, parsed_val as i32));
                } else if !ctx.legacy_compat {
                    out.panel_notice_idx = Some((1, 2000));
                    out.autotrade_full_rejected = true;
                }
                out.clear_last_autotrade_pos = true;
            }
        }
        6 => out.trigger_capsule = true,
        7 => out.packet_16 = Some(encode_std_parm(MSG_BET_COIN_OPCODE, ctx.my_id, parsed_val as i32)),
        8 => {
            let Some(peer) = ctx.peer_name else {
                out.panel_notice_idx = Some((370, 2000));
                return out;
            };
            let mut str2 = [0_u8; 128];
            let p1 = copy_cstr(&mut str2[..120], peer);
            str2[p1] = b' ';
            let _ = copy_cstr(&mut str2[p1 + 1..], &sanitized[..len]);
            if check_guild_name(cstr_slice(&str2), true) == 0 {
                out.panel_notice_idx = Some((370, 2000));
                return out;
            }
            let mut short_hist = [0_u8; 16];
            if cstr_slice(&str2).len() >= 16 {
                short_hist[..14].copy_from_slice(&str2[..14]);
            } else {
                copy_cstr(&mut short_hist, &str2);
            }
            chat_state.push_whisper_history(cstr_slice(&short_hist));
            trans_curse(&mut str2, ctx.curse_rules);
            out.packet_160 = Some(encode_message_whisper(ctx.char_id, b"subcreate", &str2, 0));
        }
        9 => {
            out.packet_16 = Some(encode_std_parm(
                MSG_DECLARATION_OF_WAR_OPCODE,
                ctx.my_id,
                parsed_val as i32,
            ))
        }
        10 => out.packet_16 = Some(encode_std_parm(MSG_ALLY_COIN_OPCODE, ctx.my_id, parsed_val as i32)),
        11 => out.trigger_pass_sell2 = true,
        12 => {
            let Some(sp) = ctx.split_ctx else {
                return out;
            };
            let amount = get_item_amount(&sp.item);
            let bad_low = !ctx.legacy_compat && parsed_val <= 0;
            if bad_low || parsed_val >= i64::from(amount) || parsed_val > i64::from(i32::MAX) {
                out.return_code = 0;
                out.close_dialog = true;
                return out;
            }
            if sp.check_type_result != 1 {
                return out;
            }
            let raw_page = 15 * (sp.grid_control_id as i32 - 67_072);
            let page = if (0..=45).contains(&raw_page) { raw_page } else { 0 };
            let pos = page + sp.cell_x + 5 * sp.cell_y;
            out.packet_24 = Some(encode_std_parm3(
                MSG_SPLIT_ITEM_OPCODE,
                ctx.my_id,
                pos,
                i32::from(sp.item.index),
                parsed_val as i32,
            ));
        }
        _ => {}
    }

    out.close_dialog = true;
    out
}

/// Evaluates `OnControl_AutoTrade667` (`Start AutoTrade`).
pub fn eval_autotrade_start(autotrade: &mut AutoTradePacketState, my_id: u16) -> Result<[u8; 196], usize> {
    if !autotrade.items[..10].iter().any(|it| it.index > 0) {
        return Err(145);
    }
    autotrade.header_id = 0;
    autotrade.target_id = my_id;
    Ok(autotrade.to_bytes())
}

/// Evaluates `OnControl_TradeCheck` (`2000 ms` anti-scam cooldown lock).
pub fn eval_trade_check(
    trade: &mut TradePacketState,
    btn_selected: &mut bool,
    last_check_time: &mut u32,
    server_time: u32,
) -> Result<[u8; 156], usize> {
    if last_check_time.saturating_add(2000) <= server_time {
        *btn_selected = !*btn_selected;
        trade.my_check = u8::from(*btn_selected);
        *last_check_time = server_time;
        Ok(trade.to_bytes())
    } else {
        *last_check_time = server_time;
        Err(41)
    }
}

fn parse_leading_i64(bytes: &[u8]) -> i64 {
    let s = cstr_slice(bytes);
    let mut i = 0_usize;
    while i < s.len() && s[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut sign = 1_i64;
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        if s[i] == b'-' {
            sign = -1;
        }
        i += 1;
    }
    let mut acc = 0_i64;
    while i < s.len() && s[i].is_ascii_digit() {
        acc = acc.saturating_mul(10).saturating_add(i64::from(s[i] - b'0'));
        i += 1;
    }
    acc.saturating_mul(sign)
}
