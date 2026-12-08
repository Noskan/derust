//! Pure Safe Rust player context menu reducer (`TMFieldScene_Controls.cpp::OnControl_PlayerMenu*`).
//!
//! Fixes **Latent Bug #14** (`OnControl_PlayerMenu642` unchecked null `m_pPGTOver->m_usGuild`
//! dereference when the hovered player despawns while the menu is open).

use tmclient_common::world::get_distance;

use crate::wire_packets::{
    MSG_INVITE_GUILD_OPCODE, MSG_REQ_RANKING_OPCODE, TradePacketState, encode_req_party, encode_std_parm2,
};

/// Snapshot of a hovered/targeted player (`m_pPGTOver`) for player context menu actions.
#[derive(Clone, Copy, Debug)]
pub struct PeerSnapshot {
    pub id: u32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub guild: u16,
    pub guild_level: i16,
    pub in_party: bool,
}

/// Context for [`eval_player_menu`].
pub struct PlayerMenuContext<'a> {
    pub my_id: u16,
    pub my_pos_x: i32,
    pub my_pos_y: i32,
    pub my_dead: bool,
    pub my_skin_mesh_type: i32,
    pub my_level: i16,
    pub my_hp: u16,
    pub my_max_hp: u16,
    pub my_name: &'a [u8],
    pub my_guild: u16,
    pub my_guild_level: i16,
    pub my_coin: i32,
    pub op_id: u32,
    pub max_cam_len: f32,
    pub party_slot0_pending: bool,
    pub trade_panel_visible: bool,
    pub msgbox_visible: bool,
    pub peer: Option<PeerSnapshot>,
    pub op_human: Option<PeerSnapshot>,
}

/// Result of a player context menu action (`OnControl_PlayerMenu*`).
#[derive(Clone, Debug, Default)]
pub struct PlayerMenuOutcome {
    pub return_code: i32,
    pub clear_pgt_over: bool,
    pub clear_op_id: bool,
    pub hide_pgt_panel: bool,
    pub show_guild_submenu_642: Option<bool>,
    pub show_guild_rank_863: Option<(bool, bool)>,
    pub show_duel_submenu_620: bool,
    pub open_subguild_input: bool,
    pub open_modal: Option<(usize, u32, u32)>,
    pub panel_notice_idx: Option<(usize, u32)>,
    pub packet_20: Option<[u8; 20]>,
    pub packet_44: Option<[u8; 44]>,
    pub packet_156: Option<[u8; 156]>,
}

/// Evaluates `OnControl_PlayerMenu{641, 643, 912, 913, 639, 642, 863, 816, 817, 818, 862, 620}`.
///
/// # Examples
///
/// ```
/// use tmclient_ui::player_menu::{PlayerMenuContext, eval_player_menu};
/// use tmclient_ui::wire_packets::TradePacketState;
///
/// let mut trade = TradePacketState::default();
/// // Menu 642 with peer == None safely returns can_invite = false instead of crashing:
/// let out = eval_player_menu(
///     642,
///     0,
///     &mut trade,
///     &PlayerMenuContext {
///         my_id: 100,
///         my_pos_x: 2100,
///         my_pos_y: 2100,
///         my_dead: false,
///         my_skin_mesh_type: 1,
///         my_level: 100,
///         my_hp: 500,
///         my_max_hp: 500,
///         my_name: b"Hero",
///         my_guild: 10,
///         my_guild_level: 9,
///         my_coin: 0,
///         op_id: 0,
///         max_cam_len: 15.0,
///         party_slot0_pending: false,
///         trade_panel_visible: false,
///         msgbox_visible: false,
///         peer: None,
///         op_human: None,
///     },
/// );
/// assert_eq!(out.show_guild_submenu_642, Some(false));
/// ```
pub fn eval_player_menu(
    menu_code: u32,
    control_id: u32,
    trade: &mut TradePacketState,
    ctx: &PlayerMenuContext<'_>,
) -> PlayerMenuOutcome {
    let mut out = PlayerMenuOutcome::default();
    match menu_code {
        641 => {
            let Some(op) = ctx.op_human else {
                out.clear_pgt_over = true;
                out.return_code = 1;
                return out;
            };
            if op.in_party || ctx.my_dead {
                out.clear_pgt_over = true;
                out.return_code = 1;
                return out;
            }
            if !ctx.party_slot0_pending {
                out.packet_44 = Some(encode_req_party(
                    ctx.my_id,
                    (ctx.my_skin_mesh_type - 1) as u8,
                    ctx.my_level,
                    ctx.my_max_hp,
                    ctx.my_hp,
                    ctx.my_name,
                    ctx.op_id,
                ));
                out.clear_op_id = true;
                out.hide_pgt_panel = true;
                out.clear_pgt_over = true;
                out.return_code = 0;
            } else {
                out.panel_notice_idx = Some((156, 2000));
                out.clear_pgt_over = true;
                out.return_code = 1;
            }
        }
        643 => {
            let Some(peer) = ctx.peer else {
                out.return_code = 1;
                return out;
            };
            let dist = get_distance(ctx.my_pos_x, ctx.my_pos_y, peer.pos_x, peer.pos_y) as f32;
            if dist > (ctx.max_cam_len - 11.0_f32) + 6.0_f32 {
                out.return_code = 1;
                return out;
            }
            out.clear_pgt_over = true;
            let in_no_trade_rect = (2601..2652).contains(&ctx.my_pos_x) && (1702..1750).contains(&ctx.my_pos_y);
            if ctx.my_dead || in_no_trade_rect {
                out.return_code = 1;
                return out;
            }
            if trade.opponent_id == 0 || !ctx.trade_panel_visible {
                trade.header_id = ctx.my_id;
                trade.opponent_id = ctx.op_id as u16;
                out.packet_156 = Some(trade.to_bytes());
                out.clear_op_id = true;
                out.hide_pgt_panel = true;
                out.return_code = 0;
            } else {
                out.panel_notice_idx = Some((35, 2000));
                out.return_code = 1;
            }
        }
        912 => {
            let Some(peer) = ctx.peer else {
                return out;
            };
            if peer.guild != 0 {
                out.panel_notice_idx = Some((364, 2000));
                return out;
            }
            if ctx.my_coin >= 1_000_000 {
                out.packet_20 = Some(encode_std_parm2(MSG_INVITE_GUILD_OPCODE, ctx.my_id, peer.id as i32, 0));
                out.hide_pgt_panel = true;
                out.clear_pgt_over = true;
            } else {
                out.panel_notice_idx = Some((155, 2000));
            }
        }
        913 => {
            let Some(peer) = ctx.peer else {
                return out;
            };
            if peer.guild == 0 {
                out.panel_notice_idx = Some((367, 2000));
            } else if peer.guild != ctx.my_guild {
                out.panel_notice_idx = Some((365, 2000));
            } else if (3..=8).contains(&peer.guild_level) {
                out.panel_notice_idx = Some((366, 2000));
            } else if ctx.my_coin < 50_000_000 {
                out.panel_notice_idx = Some((155, 2000));
            } else {
                out.open_subguild_input = true;
                out.hide_pgt_panel = true;
            }
        }
        639 => {
            if let Some(peer) = ctx.peer {
                let p2 = match control_id {
                    0x26D => 1,
                    0x26E => 2,
                    0x26F => 3,
                    _ => 0,
                };
                out.packet_20 = Some(encode_std_parm2(MSG_REQ_RANKING_OPCODE, ctx.my_id, peer.id as i32, p2));
                out.clear_pgt_over = true;
                out.hide_pgt_panel = true;
            }
        }
        642 => {
            let can_invite = if let Some(peer) = ctx.peer {
                ((3..=8).contains(&ctx.my_guild_level) || ctx.my_guild_level == 9)
                    && (peer.guild == 0
                        || (peer.guild == ctx.my_guild && (peer.guild_level == 0 || peer.guild_level == 1)))
                    && peer.guild_level != 9
            } else {
                false
            };
            out.show_guild_submenu_642 = Some(can_invite);
        }
        863 => {
            if let Some(peer) = ctx.peer {
                let is_chief =
                    ctx.my_guild_level == 9 && !(3..=8).contains(&peer.guild_level) && ctx.my_guild == peer.guild;
                out.show_guild_rank_863 = Some((true, is_chief));
            } else {
                out.show_guild_rank_863 = Some((false, false));
            }
        }
        816 => {
            out.clear_pgt_over = true;
            if ctx.msgbox_visible {
                out.hide_pgt_panel = true;
            } else {
                out.open_modal = Some((36, 816, ctx.op_id));
                out.return_code = 1;
            }
        }
        817 => {
            if ctx.msgbox_visible {
                out.hide_pgt_panel = true;
            } else {
                if let Some(peer) = ctx.peer {
                    out.open_modal = Some((158, 817, u32::from(peer.guild)));
                    out.clear_pgt_over = true;
                }
                out.return_code = 1;
            }
        }
        818 => {
            out.clear_pgt_over = true;
            if ctx.msgbox_visible {
                out.hide_pgt_panel = true;
            } else {
                out.open_modal = Some((159, 818, ctx.op_id));
                out.return_code = 1;
            }
        }
        862 => {
            if ctx.msgbox_visible {
                out.hide_pgt_panel = true;
            } else {
                if let Some(peer) = ctx.peer {
                    out.open_modal = Some((221, 862, u32::from(peer.guild)));
                    out.clear_pgt_over = true;
                }
                out.return_code = 1;
            }
        }
        620 => {
            out.show_duel_submenu_620 = true;
        }
        _ => {}
    }
    out
}
