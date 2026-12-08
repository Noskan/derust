//! Pure Safe Rust modal confirmation dispatcher (`TMFieldScene_MsgBox.cpp::OnMsgBoxEvent`).
//!
//! Fixes **Latent Bugs #15 and #16**:
//! - Safely guards `Option<SellItemSlot>` in `case 740` (delete item confirmation) and sets
//!   `detach_and_free_sell_item = true` so the C++ Humble View deletes the detached
//!   `SGridControlItem*` instead of leaking it.
//! - Bounds-checks `Special[nSkill / 8 + 1]` against `0..4` in `case 84` (`skill 83` extraction)
//!   so non-Huntress classes (`Class == 0..2`) never read `CurrentScore.Special[5..=11]` OOB.

use tmclient_common::combat::get_mana_spent;
use tmclient_common::types::{Mob, SpellEntry};

use crate::text_format::{copy_cstr, cstr_slice, write_padded_i64};
use crate::ui_types::query_attr_flat;
use crate::wire_packets::{
    MSG_CHALLENGE_CONFIRM_OPCODE, MSG_COMBINE_EXTRACAO_OPCODE, MSG_DELAY_START_OPCODE, MSG_DELETE_ITEM_OPCODE,
    MSG_DEPRIVATE_OPCODE, MSG_GUILD_ALLY_OPCODE, MSG_QUEST_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_REQ_RANKING_OPCODE,
    MSG_REQ_TELEPORT_OPCODE, MSG_SELL_OPCODE, MSG_WAR_OPCODE, TradePacketState, encode_apply_bonus, encode_attack_one,
    encode_hell_buy, encode_sell, encode_std_parm, encode_std_parm2,
};

/// Selected grid item metadata passed into `case 740` (delete) and `case 890` (NPC sell).
#[derive(Clone, Copy, Debug)]
pub struct SellItemSlot {
    pub item_s_index: i16,
    pub cell_x: i32,
    pub cell_y: i32,
    pub grid_control_id: u32,
    pub check_type: i16,
    pub check_pos: i16,
}

/// Environment snapshot passed into [`dispatch_msgbox_event`].
pub struct MsgBoxContext<'a> {
    pub message_code: u32,
    pub arg: u32,
    pub event_server_time: u32,
    pub timer_server_time: u32,
    pub my_id: u16,
    pub char_id: u16,
    pub tid: u32,
    pub my_guild: u16,
    pub my_name: &'a [u8],
    pub peer_name: Option<&'a [u8]>,
    pub trade_panel_visible: bool,
    pub pos_x: i32,
    pub pos_y: i32,
    pub move_next_x: i16,
    pub move_next_y: i16,
    pub attr_map: &'a [u8],
    pub sell_item: Option<SellItemSlot>,
    pub has_inv_and_shop: bool,
    pub merchant_id: u16,
    pub dest_type: i16,
    pub dest_pos: i16,
    pub mob: &'a Mob,
    pub spells: &'a [SpellEntry],
    /// Callback returning `Some((cell_x, cell_y))` on the first inventory bag (`0..4`)
    /// that can fit a `(grid_w, grid_h)` item (`case 6193..=6196`).
    pub find_hell_buy_slot: &'a dyn Fn(usize, i32, i32) -> Option<(i32, i32)>,
}

/// Side-effect descriptor emitted by [`dispatch_msgbox_event`].
#[derive(Clone, Debug, Default)]
pub struct MsgBoxOutcome {
    pub return_code: i32,
    pub packet_16: Option<[u8; 16]>,
    pub packet_20: Option<[u8; 20]>,
    pub packet_20_second: Option<[u8; 20]>,
    pub packet_24: Option<[u8; 24]>,
    pub packet_72: Option<[u8; 72]>,
    pub packet_156: Option<[u8; 156]>,
    pub open_trade_names: Option<([u8; 64], [u8; 64])>,
    pub panel_notice_idx: Option<(usize, u32)>,
    pub chat_notice_idx: Option<usize>,
    pub hide_pgt_panel: bool,
    pub hide_msgbox: bool,
    pub clear_pgt_over: bool,
    pub clear_cnf_mob_kill: bool,
    pub set_town_timer: Option<u32>,
    pub set_get_item_timer: Option<u32>,
    pub set_resurrect_timer: Option<u32>,
    pub set_relo_timer: Option<u32>,
    pub set_npc_click_timer: Option<u32>,
    pub set_skill83_timers: Option<u32>,
    pub reset_dest_type_pos: bool,
    pub set_gold_swing: bool,
    pub detach_and_free_sell_item: bool,
    pub clear_sell_item: bool,
    pub trigger_use_item: Option<(i32, i32)>,
    pub trigger_req_buy: Option<u32>,
    pub trigger_use_ticket: Option<(i32, i32)>,
    pub trigger_combine: bool,
    pub trigger_combine4: bool,
    pub trigger_item_mix: bool,
    pub trigger_mission_mix: bool,
}

/// Evaluates `TMFieldScene::OnMsgBoxEvent` across all modal message codes.
///
/// # Examples
///
/// ```
/// use tmclient_common::types::Mob;
/// use tmclient_ui::msgbox_dispatch::{MsgBoxContext, dispatch_msgbox_event};
/// use tmclient_ui::wire_packets::TradePacketState;
///
/// let mob = Mob::default();
/// let mut trade = TradePacketState::default();
/// let mut old_atk = 0_u32;
/// // Case 740 with sell_item == None safely returns without crashing:
/// let ctx = MsgBoxContext {
///     message_code: 740,
///     arg: 0,
///     event_server_time: 5000,
///     timer_server_time: 5000,
///     my_id: 100,
///     char_id: 100,
///     tid: 0,
///     my_guild: 0,
///     my_name: b"Hero",
///     peer_name: None,
///     trade_panel_visible: false,
///     pos_x: 2100,
///     pos_y: 2100,
///     move_next_x: 0,
///     move_next_y: 0,
///     attr_map: &[],
///     sell_item: None,
///     has_inv_and_shop: true,
///     merchant_id: 0,
///     dest_type: -1,
///     dest_pos: -1,
///     mob: &mob,
///     spells: &[],
///     find_hell_buy_slot: &|_, _, _| None,
/// };
/// let out = dispatch_msgbox_event(&mut trade, &mut old_atk, &ctx);
/// assert_eq!(out.return_code, 1);
/// assert!(out.packet_20.is_none());
/// ```
pub fn dispatch_msgbox_event(
    trade: &mut TradePacketState,
    old_attack_time: &mut u32,
    ctx: &MsgBoxContext<'_>,
) -> MsgBoxOutcome {
    let mut out = MsgBoxOutcome {
        return_code: 1,
        ..MsgBoxOutcome::default()
    };

    match ctx.message_code {
        601 => {
            trade.opponent_id = ctx.arg as u16;
            trade.header_id = ctx.my_id;
            out.packet_156 = Some(trade.to_bytes());
            if !ctx.trade_panel_visible {
                if let Some(peer) = ctx.peer_name {
                    out.open_trade_names = Some((format_trade_tag(ctx.my_name), format_trade_tag(peer)));
                } else {
                    out.panel_notice_idx = Some((37, 2000));
                }
            }
        }
        11 => {
            out.set_town_timer = Some(ctx.timer_server_time);
            out.clear_cnf_mob_kill = true;
            out.packet_16 = Some(encode_std_parm(MSG_DELAY_START_OPCODE, ctx.my_id, 2));
        }
        4 => {
            out.packet_20 = Some(encode_apply_bonus(ctx.my_id, 2, (ctx.arg >> 16) as i16, ctx.arg as u16));
        }
        6193..=6196 => {
            let (gx, gy, val) = match ctx.message_code {
                6193 => (2, 4, 1_u8),
                6194 => (2, 3, 2_u8),
                6195 => (1, 1, 3_u8),
                _ => (2, 4, 4_u8),
            };
            let mut placed = None;
            for page in 0..4 {
                if let Some((cx, cy)) = (ctx.find_hell_buy_slot)(page, gx, gy) {
                    placed = Some((cx + 5 * cy) as i16);
                    break;
                }
            }
            if let Some(my_pos) = placed {
                out.packet_24 = Some(encode_hell_buy(ctx.my_id, ctx.arg as u16, val, my_pos));
            } else {
                out.chat_notice_idx = Some(1);
            }
        }
        816 => {
            out.packet_16 = Some(encode_std_parm(MSG_DEPRIVATE_OPCODE, ctx.my_id, ctx.arg as i32));
            out.hide_pgt_panel = true;
        }
        817 => {
            out.packet_20 = Some(encode_std_parm2(
                MSG_WAR_OPCODE,
                ctx.my_id,
                i32::from(ctx.my_guild),
                ctx.arg as i32,
            ));
            out.hide_pgt_panel = true;
        }
        862 => {
            out.packet_20 = Some(encode_std_parm2(
                MSG_GUILD_ALLY_OPCODE,
                ctx.my_id,
                i32::from(ctx.my_guild),
                ctx.arg as i32,
            ));
            out.hide_pgt_panel = true;
        }
        818 => {
            out.hide_pgt_panel = true;
        }
        16 => {
            out.set_get_item_timer = Some(ctx.timer_server_time);
            let attr = query_attr_flat(ctx.attr_map, ctx.pos_x, ctx.pos_y);
            if (attr & 0x10) != 0 {
                out.packet_16 = Some(encode_std_parm(MSG_REQ_TELEPORT_OPCODE, ctx.char_id, 0));
            } else {
                out.panel_notice_idx = Some((38, 2000));
            }
            out.hide_msgbox = true;
        }
        927 => {
            out.packet_20 = Some(encode_std_parm2(MSG_REQ_RANKING_OPCODE, ctx.my_id, ctx.arg as i32, 4));
            out.clear_pgt_over = true;
        }
        883 => {
            let cx = (ctx.arg >> 16) as i32;
            let cy = (ctx.arg & 0xFFFF) as i32;
            out.trigger_use_item = Some((cx, cy));
        }
        13 | 88 | 271 => {
            out.packet_20 = Some(encode_std_parm2(MSG_QUEST_OPCODE, ctx.my_id, ctx.arg as i32, 0));
        }
        10 | 15 | 58 | 233 | 1742 => {
            out.packet_20 = Some(encode_std_parm2(MSG_QUEST_OPCODE, ctx.my_id, ctx.arg as i32, 1));
        }
        646 => {
            out.trigger_req_buy = Some(ctx.arg);
        }
        38 => {
            let cx = (ctx.arg >> 16) as i32;
            let cy = (ctx.arg & 0xFFFF) as i32;
            out.trigger_use_ticket = Some((cx, cy));
        }
        99 => {
            out.set_resurrect_timer = Some(ctx.timer_server_time);
        }
        228 => {
            out.set_relo_timer = Some(ctx.timer_server_time);
        }
        50_001 => {
            out.packet_16 = Some(encode_std_parm(MSG_REMOVE_PARTY_OPCODE, ctx.my_id, ctx.arg as i32));
        }
        60 => {
            out.packet_20 = Some(encode_std_parm2(
                MSG_CHALLENGE_CONFIRM_OPCODE,
                ctx.char_id,
                ctx.tid as i32,
                0,
            ));
        }
        65_859 => out.trigger_combine = true,
        6_434 => out.trigger_combine4 = true,
        81_923 => out.trigger_item_mix = true,
        86_019 => out.trigger_mission_mix = true,
        51 => {
            out.packet_20 = Some(encode_std_parm2(MSG_QUEST_OPCODE, ctx.my_id, ctx.arg as i32, 0));
            out.set_npc_click_timer = Some(ctx.event_server_time);
        }
        740 => {
            let Some(sell) = ctx.sell_item else {
                return out;
            };
            if sell.check_type != 1 {
                return out;
            }
            let pos = clamp_inv_page(sell.grid_control_id) + sell.cell_x + 5 * sell.cell_y;
            out.detach_and_free_sell_item = true;
            out.clear_sell_item = true;
            out.packet_20 = Some(encode_std_parm2(
                MSG_DELETE_ITEM_OPCODE,
                ctx.my_id,
                pos,
                i32::from(sell.item_s_index),
            ));
        }
        890 => {
            if !ctx.has_inv_and_shop {
                return out;
            }
            if let Some(sell) = ctx.sell_item {
                let rel_pos = if sell.check_pos == -1 {
                    sell.cell_x + 5 * sell.cell_y
                } else {
                    i32::from(sell.check_pos)
                };
                let pos = clamp_inv_page(sell.grid_control_id) + rel_pos;
                out.packet_20 = Some(encode_sell(
                    MSG_SELL_OPCODE,
                    ctx.my_id,
                    ctx.merchant_id,
                    sell.check_type,
                    pos as i16,
                ));
            }
            out.clear_sell_item = true;
        }
        84 => {
            let now = ctx.timer_server_time;
            if now.wrapping_sub(*old_attack_time) < 1000 {
                return out;
            }
            let n_skill = 83 - 24 * i32::from(ctx.mob.class);
            let sp_slot = n_skill.div_euclid(8) + 1;
            let special = if (0..4).contains(&sp_slot) {
                i32::from(ctx.mob.current_score.special[sp_slot as usize])
            } else {
                0
            };
            if get_mana_spent(ctx.spells, 83, i32::from(ctx.mob.save_mana), special) <= ctx.mob.current_score.mp {
                *old_attack_time = now;
                out.set_skill83_timers = Some(now);
                out.packet_72 = Some(encode_attack_one(ctx.my_id, ctx.move_next_x, ctx.move_next_y, 83));
                out.packet_20_second = Some(encode_sell(
                    MSG_COMBINE_EXTRACAO_OPCODE,
                    ctx.my_id,
                    0,
                    ctx.dest_type,
                    ctx.dest_pos,
                ));
                out.reset_dest_type_pos = true;
                out.set_gold_swing = true;
            } else {
                out.chat_notice_idx = Some(30);
            }
        }
        _ => {}
    }

    out
}

#[must_use]
#[inline]
const fn clamp_inv_page(grid_control_id: u32) -> i32 {
    let raw = 15 * (grid_control_id as i32 - 67_072);
    if raw < 0 || raw > 45 { 0 } else { raw }
}

fn format_trade_tag(name: &[u8]) -> [u8; 64] {
    let clean = cstr_slice(name);
    let mut dst = [0_u8; 64];
    let mut p = 0_usize;
    dst[p] = b'[';
    p += 1;
    p += copy_cstr(&mut dst[p..48], clean);
    p += copy_cstr(&mut dst[p..51], b"]:");
    p += write_padded_i64(&mut dst[p..63], clean.len() as i64, 0, b' ');
    dst[p] = 0;
    dst
}
