//! Core [`MixSession`] state container, slot clearers, and zero-allocation CP1252 text formatting.
//!
//! # Examples
//!
//! ```
//! use tmclient_gameplay::mix_session::MixSession;
//!
//! let mut s = MixSession::new(42);
//! assert_eq!(s.char_id, 42);
//! assert_eq!(s.combine_pkt.carry_pos, [-1; 8]);
//! s.clear_grid_list();
//! assert_eq!(s.result_index, -1);
//! ```

use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, MAX_MIX_RESULT, MAX_STRING};

use crate::mix_soa::MixTableSoA;
use crate::mix_types::{
    COLOR_TEXT_MISSING, COLOR_TEXT_READY, CombinePacket, MIX_NEED_SLOTS, MIX_RESULT_SLOTS, MixNeedRule,
    MixResultRecipe, NeedRefer,
};

/// Stack-allocated CP1252 text row for one ingredient slot (`T_ITEM_MIX_NAME_i` & `T_ITEM_MIX_VOLUME_i`).
#[derive(Clone, Copy, Debug)]
pub struct MixTextRow {
    /// Raw CP1252 bytes of the ingredient name (without NUL).
    pub name_buf: [u8; 128],
    /// Active byte length in `name_buf`.
    pub name_len: u8,
    /// ARGB color of the ingredient name (`0xFFAA_0000` or `0xFFFF_FFFF`).
    pub name_color: u32,
    /// Raw ASCII bytes of the `" have / need"` counter.
    pub vol_buf: [u8; 32],
    /// Active byte length in `vol_buf`.
    pub vol_len: u8,
    /// ARGB color of the volume counter (`0xFFAA_0000` or `0xFFFF_FFFF`).
    pub vol_color: u32,
}

impl Default for MixTextRow {
    fn default() -> Self {
        Self {
            name_buf: [0u8; 128],
            name_len: 0,
            name_color: 0,
            vol_buf: [0u8; 32],
            vol_len: 0,
            vol_color: 0,
        }
    }
}

/// Complete pure-Rust state machine replacing `CItemMix`'s non-UI fields.
#[derive(Clone, Debug)]
pub struct MixSession {
    /// Active NPC head ID (`m_NPCHead`).
    pub npc_head: u32,
    /// Active NPC X coordinate (`m_dNPCX`).
    pub npc_x: u32,
    /// Active NPC Y coordinate (`m_dNPCY`).
    pub npc_y: u32,
    /// Raw matched recipe indices before zero filtering (`m_dResultIndexList[24]`).
    pub result_index_list: [u32; MIX_RESULT_SLOTS],
    /// Compacted recipe index per visible result grid slot (`m_dResultSlotRecipe[24]`).
    pub result_slot_recipe: [u32; MIX_RESULT_SLOTS],
    /// Result item displayed in each of the 24 result grid slots (`m_pGridResultItem[i]`).
    pub result_slot_items: [Option<Item>; MIX_RESULT_SLOTS],
    /// Ingredient references and matched volumes (`m_dNeedRefer[8]`).
    pub need_refer: [NeedRefer; MIX_NEED_SLOTS],
    /// Item displayed in each of the 8 ingredient grid slots (`m_pGridNeedItem[i]`).
    pub need_slot_items: [Option<Item>; MIX_NEED_SLOTS],
    /// Bound character ID (`m_dwID`).
    pub char_id: u16,
    /// Outgoing `MSG_CombineItem` state (`m_stCombineItem`).
    pub combine_pkt: CombinePacket,
    /// Currently selected recipe index (`-1` when none, `m_dResultIndex`).
    pub result_index: i16,
    /// Formatted text & colors for the 8 ingredient rows.
    pub rows: [MixTextRow; MIX_NEED_SLOTS],
    /// Formatted gold cost string (`T_ITEM_MIX_MONEY`).
    pub cost_buf: [u8; 32],
    /// Active byte length in `cost_buf`.
    pub cost_len: u8,
    /// Whether comma formatting is enabled on `T_ITEM_MIX_MONEY` (`Cost->m_cComma`).
    pub cost_comma: u8,
    /// Feedback message panel visibility (`SMessagePanel::m_bVisible`).
    pub msg_visible: i32,
    /// Feedback message panel CP1252 string (`SMessagePanel::m_msg`).
    pub msg_buf: [u8; 128],
    /// Active byte length in `msg_buf`.
    pub msg_len: u8,
    /// Feedback message display duration in ms (`SMessagePanel::m_dwTime`).
    pub msg_time: u32,
    /// Opt-in parity toggle reproducing the legacy `MrItemMix.cpp:1259` NPC 55 `CarryPos[0]%15` quirk (`false` in production).
    pub legacy_npc55_coord_bug: bool,
}

#[inline]
pub(crate) fn write_u32_ascii(mut val: u32, dst: &mut [u8]) -> usize {
    if val == 0 {
        dst[0] = b'0';
        return 1;
    }
    let mut tmp = [0u8; 10];
    let mut n = 0usize;
    while val > 0 {
        tmp[n] = b'0' + (val % 10) as u8;
        val /= 10;
        n += 1;
    }
    for i in 0..n {
        dst[i] = tmp[n - 1 - i];
    }
    n
}

#[inline]
pub(crate) fn copy_cstr_bytes(src: &[u8], dst: &mut [u8; 128]) -> u8 {
    let nul = src.iter().position(|&b| b == 0).unwrap_or(src.len());
    let len = nul.min(127);
    dst[..len].copy_from_slice(&src[..len]);
    len as u8
}

impl MixSession {
    /// Initializes a clean [`MixSession`] (`CItemMix::TakeItResource`).
    pub fn new(char_id: u16) -> Self {
        Self {
            npc_head: 0,
            npc_x: 0,
            npc_y: 0,
            result_index_list: [0; MIX_RESULT_SLOTS],
            result_slot_recipe: [0; MIX_RESULT_SLOTS],
            result_slot_items: [None; MIX_RESULT_SLOTS],
            need_refer: [NeedRefer::default(); MIX_NEED_SLOTS],
            need_slot_items: [None; MIX_NEED_SLOTS],
            char_id,
            combine_pkt: CombinePacket::new(char_id),
            result_index: 0,
            rows: [MixTextRow::default(); MIX_NEED_SLOTS],
            cost_buf: [0; 32],
            cost_len: 0,
            cost_comma: 0,
            msg_visible: 0,
            msg_buf: [0; 128],
            msg_len: 0,
            msg_time: 0,
            legacy_npc55_coord_bug: false,
        }
    }

    /// Resets session resources as `CItemMix::TakeItResource` does when binding UI controls.
    pub fn take_it_resource(&mut self, char_id: u16) {
        self.char_id = char_id;
        self.combine_pkt = CombinePacket::new(char_id);
    }

    /// Returns the CP1252 byte slice for row `i`'s name label.
    #[inline]
    pub fn name_slice(&self, i: usize) -> &[u8] {
        &self.rows[i].name_buf[..self.rows[i].name_len as usize]
    }

    /// Returns the ASCII byte slice for row `i`'s `" have / need"` label.
    #[inline]
    pub fn vol_slice(&self, i: usize) -> &[u8] {
        &self.rows[i].vol_buf[..self.rows[i].vol_len as usize]
    }

    /// Returns the ASCII byte slice for the recipe cost label.
    #[inline]
    pub fn cost_slice(&self) -> &[u8] {
        &self.cost_buf[..self.cost_len as usize]
    }

    /// Returns the CP1252 byte slice of the last `SMessagePanel` notification.
    #[inline]
    pub fn msg_slice(&self) -> &[u8] {
        &self.msg_buf[..self.msg_len as usize]
    }

    /// Clears result slots (`CItemMix::ClearResultGridList`).
    pub fn clear_result_grid_list(&mut self) {
        self.result_index = -1;
        self.result_slot_items = [None; MIX_RESULT_SLOTS];
    }

    /// Clears ingredient slots and text labels (`CItemMix::ClearNeedGridList`).
    pub fn clear_need_grid_list(&mut self) {
        self.need_slot_items = [None; MIX_NEED_SLOTS];
        self.need_refer = [NeedRefer::default(); MIX_NEED_SLOTS];
        for row in &mut self.rows {
            row.name_len = 0;
            row.vol_len = 0;
        }
        self.cost_len = 0;
    }

    /// Clears both result and ingredient panels (`CItemMix::ClearGridList`).
    pub fn clear_grid_list(&mut self) {
        self.clear_result_grid_list();
        self.clear_need_grid_list();
        self.need_refer = [NeedRefer::default(); MIX_NEED_SLOTS];
        self.combine_pkt.carry_pos = [-1; MIX_NEED_SLOTS];
    }

    /// Updates ingredient names, `" have / need"` counters, and colors (`SoA`).
    pub fn set_text_list_soa(&mut self, soa: &MixTableSoA, item_list: &[ItemListEntry], messages: &[[u8; 128]]) {
        let cost = if self.result_index >= 0 && (self.result_index as usize) < MAX_MIX_RESULT {
            soa.cost[self.result_index as usize]
        } else {
            0
        };
        self.format_text_rows(
            cost,
            |idx| {
                let nd = soa.need_at(idx);
                (nd.text_num, nd.volume)
            },
            item_list,
            messages,
        );
    }

    /// Updates ingredient names, `" have / need"` counters, and colors (`AoS`).
    pub fn set_text_list_aos(
        &mut self,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) {
        let cost = if self.result_index >= 0 && (self.result_index as usize) < recipes.len() {
            recipes[self.result_index as usize].cost
        } else {
            0
        };
        self.format_text_rows(
            cost,
            |idx| {
                if idx >= 0 && (idx as usize) < needs.len() {
                    (needs[idx as usize].text_num, needs[idx as usize].volume)
                } else {
                    (0, 0)
                }
            },
            item_list,
            messages,
        );
    }

    fn format_text_rows<F>(&mut self, cost: u32, need_info: F, item_list: &[ItemListEntry], messages: &[[u8; 128]])
    where
        F: Fn(i32) -> (i32, u32),
    {
        for row in &mut self.rows {
            row.name_len = 0;
            row.name_color = COLOR_TEXT_MISSING;
            row.vol_len = 0;
            row.vol_color = COLOR_TEXT_MISSING;
        }
        self.cost_len = write_u32_ascii(cost, &mut self.cost_buf) as u8;
        self.cost_comma = 1;

        for i in 0..MIX_NEED_SLOTS {
            let refer = self.need_refer[i];
            let index = refer.d_index as i32;
            if index <= 0 {
                continue;
            }
            let (text_num, req_vol) = need_info(index);
            if refer.item_list_refer != 0 {
                if (index as usize) < item_list.len().min(MAX_ITEMLIST) {
                    self.rows[i].name_len =
                        copy_cstr_bytes(&item_list[index as usize].name, &mut self.rows[i].name_buf);
                }
            } else if text_num >= 0 && (text_num as usize) < messages.len().min(MAX_STRING) {
                self.rows[i].name_len = copy_cstr_bytes(&messages[text_num as usize], &mut self.rows[i].name_buf);
            }

            let is_direct = refer.item_list_refer != 0;
            if (!is_direct && req_vol == 1) || refer.item_list_refer == 1 || (!is_direct && req_vol > 1) {
                let target = if is_direct { 1 } else { req_vol };
                let vbuf = &mut self.rows[i].vol_buf;
                vbuf[0] = b' ';
                let mut pos = 1 + write_u32_ascii(refer.have_volume, &mut vbuf[1..]);
                vbuf[pos..pos + 3].copy_from_slice(b" / ");
                pos += 3;
                pos += write_u32_ascii(target, &mut vbuf[pos..]);
                self.rows[i].vol_len = pos as u8;

                let ready = if (!is_direct && req_vol == 1) || refer.item_list_refer == 1 {
                    (refer.item_list_refer == 1 && refer.have_volume != 0)
                        || (!is_direct && refer.have_volume != 0 && req_vol != 0 && refer.have_volume == req_vol)
                } else {
                    refer.have_volume == req_vol
                };
                if ready {
                    self.rows[i].name_color = COLOR_TEXT_READY;
                    self.rows[i].vol_color = COLOR_TEXT_READY;
                }
            }
        }
    }
}
