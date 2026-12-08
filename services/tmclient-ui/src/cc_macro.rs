//! Unified Safe Rust Combat Control (`C.C`) and Visual Options state machine powering
//! both classic HUD `OnControl_CC*` buttons and the modern Dear ImGui `[F5]` QoL Hub
//! (**Tab 3 `"Controle de Combate (C.C)"`** and **Tab 4 `"Opções & Visual"`**).

use crate::text_format::{copy_cstr, format_c_int_template, write_padded_i64};

/// Backdrop ARGB colors cycled by `OnControl_ChatListLight` (`0..=4`).
pub const CHAT_BACKDROP_COLORS: [u32; 5] = [0x6600_0000, 0x8800_0000, 0xAA00_0000, 0xFF00_0000, 0x0000_0000];

/// Unified Combat Control (`C.C`) state shared 1:1 between `TMFieldScene` and Dear ImGui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CcMacroState {
    /// `g_GameAuto`: `0` Off, `1` Physical Macro, `2` Skill Macro, `3` Auto-Loot Only.
    pub game_auto: i32,
    /// `m_AutoPostionUse`: `0` Continuous (Free), `1` Area (Return to Anchor), `2` Fixed (Immobile).
    pub position_mode: i32,
    /// `m_AutoStartPointX` tile coordinate anchored when `position_mode == 1`.
    pub anchor_x: i32,
    /// `m_AutoStartPointY` tile coordinate anchored when `position_mode == 1`.
    pub anchor_y: i32,
    /// `g_GameAuto_hpValue`: HP auto-potion threshold percentage (`0..=90`).
    pub hp_threshold: i32,
    /// `g_GameAuto_mountValue`: Mount auto-feed threshold percentage (`0` or `30..=90`).
    pub mount_threshold: i32,
    /// `m_AutoHpMp`: `0` All/Default (`462`), `1` HP (`461`), `2` MP (`460`), `3` Both (`466`).
    pub potion_mode: i32,
    /// `m_bSkillBeltSwitch`: `0` Bar 1 (`F1..F10`), `1` Bar 2 (`1..10`).
    pub skill_belt_page: i32,
    /// Whether the classic `m_pccmode` sub-panel is currently open.
    pub panel_visible: bool,
}

impl Default for CcMacroState {
    fn default() -> Self {
        Self {
            game_auto: 0,
            position_mode: 2,
            anchor_x: 0,
            anchor_y: 0,
            hp_threshold: 50,
            mount_threshold: 50,
            potion_mode: 0,
            skill_belt_page: 0,
            panel_visible: false,
        }
    }
}

/// UI synchronization outputs emitted by a `C.C` transition.
#[derive(Clone, Debug)]
pub struct CcUiSync {
    pub main_btn_tex: i32,
    pub main_btn_ui_str_idx: usize,
    pub potion_btn_tex: i32,
    pub pos_btn_tex: i32,
    pub sub_buttons_visible: bool,
    pub reset_auto_target: bool,
    pub reset_attack_delay: bool,
    pub tooltip: [u8; 64],
    pub chat_notice: Option<[u8; 128]>,
    pub percent_label: [u8; 16],
}

impl Default for CcUiSync {
    fn default() -> Self {
        Self {
            main_btn_tex: 458,
            main_btn_ui_str_idx: 229,
            potion_btn_tex: 462,
            pos_btn_tex: 465,
            sub_buttons_visible: false,
            reset_auto_target: false,
            reset_attack_delay: false,
            tooltip: [0; 64],
            chat_notice: None,
            percent_label: [0; 16],
        }
    }
}

impl CcMacroState {
    /// Returns `(texture_set_index, g_UIString_index)` for the main `C.C` mode button.
    #[must_use]
    pub const fn main_button_visual(&self) -> (i32, usize) {
        match self.game_auto {
            1 => (455, 226),
            2 => (456, 227),
            3 => (459, 230),
            _ => (458, 229),
        }
    }

    /// Returns `texture_set_index` for the `m_pSGameAutoBtn` potion mode button.
    #[must_use]
    pub const fn potion_button_tex(&self) -> i32 {
        match self.potion_mode {
            1 => 461,
            2 => 460,
            3 => 466,
            _ => 462,
        }
    }

    /// Synchronizes position mode (`0..=2`), optionally capturing `(cur_x, cur_y)` as anchor
    /// and generating Latin-1/CP1252 tooltip + chat notification bytes matching `SyncCCPositionModeUI`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tmclient_ui::cc_macro::CcMacroState;
    /// let mut cc = CcMacroState::default();
    /// let sync = cc.set_position_mode(1, Some((2112, 2098)), true);
    /// assert_eq!((cc.anchor_x, cc.anchor_y), (2112, 2098));
    /// assert_eq!(sync.pos_btn_tex, 464);
    /// assert!(sync.chat_notice.is_some());
    /// ```
    pub fn set_position_mode(&mut self, mode: i32, capture_pos: Option<(i32, i32)>, notify_chat: bool) -> CcUiSync {
        self.position_mode = if (0..=2).contains(&mode) { mode } else { 2 };
        let mut out = self.snapshot_visuals();
        let mut chat = [0_u8; 128];

        match self.position_mode {
            0 => {
                out.pos_btn_tex = 463;
                if capture_pos.is_some() {
                    self.anchor_x = 0;
                    self.anchor_y = 0;
                }
                copy_cstr(&mut out.tooltip, b"  Posi\xE7\xE3o: Cont\xEDnua (Livre)");
                copy_cstr(&mut chat, b"Modo Auto Posi\xE7\xE3o: Cont\xEDnua (Livre)");
            }
            1 => {
                out.pos_btn_tex = 464;
                if let Some((px, py)) = capture_pos {
                    self.anchor_x = px;
                    self.anchor_y = py;
                }
                copy_cstr(&mut out.tooltip, b"  Posi\xE7\xE3o: \xC1rea (Retornar)");
                format_c_int_template(
                    b"Modo Auto Posi\xE7\xE3o: \xC1rea (%d, %d)",
                    &[i64::from(self.anchor_x), i64::from(self.anchor_y)],
                    &mut chat,
                );
            }
            _ => {
                self.position_mode = 2;
                out.pos_btn_tex = 465;
                if capture_pos.is_some() {
                    self.anchor_x = 0;
                    self.anchor_y = 0;
                }
                copy_cstr(&mut out.tooltip, b"  Posi\xE7\xE3o: Fixa (Im\xF3vel)");
                copy_cstr(&mut chat, b"Modo Auto Posi\xE7\xE3o: Fixa (Im\xF3vel)");
            }
        }
        if notify_chat {
            out.chat_notice = Some(chat);
        }
        out
    }

    /// Cycles `position_mode` (`0 -> 1 -> 2 -> 0`), matching `OnControl_CCModeDialog` and `OnControl_CCMove`.
    pub fn cycle_position_mode(&mut self, cur_pos: (i32, i32)) -> CcUiSync {
        let next = if self.position_mode + 1 >= 3 {
            0
        } else {
            self.position_mode + 1
        };
        self.set_position_mode(next, Some(cur_pos), true)
    }

    /// Sets `game_auto` (`0..=3`) directly (for ImGui) or via cyclic HUD button,
    /// auto-anchoring `(cur_x, cur_y)` when transitioning from non-combat into combat in Area mode.
    pub fn set_game_auto(&mut self, new_mode: i32, cur_pos: Option<(i32, i32)>, from_hud_attack_btn: bool) -> CcUiSync {
        let prev = self.game_auto;
        self.game_auto = new_mode.clamp(0, 3);
        if let Some((px, py)) = cur_pos
            && self.position_mode == 1
            && (self.game_auto == 1 || self.game_auto == 2)
            && prev != 1
            && prev != 2
        {
            self.anchor_x = px;
            self.anchor_y = py;
        }
        let mut out = self.snapshot_visuals();
        out.reset_auto_target = true;
        out.reset_attack_delay = from_hud_attack_btn && cur_pos.is_some();
        out
    }

    /// Cycles `game_auto` (`0 -> 1 -> 2 -> 3 -> 0`).
    pub fn cycle_game_auto(&mut self, cur_pos: Option<(i32, i32)>, from_hud_attack_btn: bool) -> CcUiSync {
        let next = if self.game_auto + 1 >= 4 { 0 } else { self.game_auto + 1 };
        self.set_game_auto(next, cur_pos, from_hud_attack_btn)
    }

    /// Toggles the `C.C` dialog panel (`OnControl_CCModeSystem`), formatting `msg_476` when opened.
    pub fn toggle_panel(&mut self, msg_476: &[u8]) -> Option<[u8; 128]> {
        self.panel_visible = !self.panel_visible;
        if self.panel_visible {
            let mut chat = [0_u8; 128];
            format_c_int_template(
                msg_476,
                &[i64::from(self.hp_threshold), i64::from(self.mount_threshold)],
                &mut chat,
            );
            Some(chat)
        } else {
            None
        }
    }

    /// Cycles `mount_threshold` by `+10` wrapping `> 90 -> 30` (`OnControl_CCModeMount`).
    pub fn cycle_mount_threshold(&mut self, msg_off_477: &[u8], msg_on_478: &[u8]) -> CcUiSync {
        let mut v = self.mount_threshold + 10;
        if v > 90 {
            v = 30;
        }
        self.set_mount_threshold(v, msg_off_477, msg_on_478)
    }

    /// Sets `mount_threshold` (`0..=95`) directly and formats `"%d%%"` + chat notice.
    pub fn set_mount_threshold(&mut self, val: i32, msg_off_477: &[u8], msg_on_478: &[u8]) -> CcUiSync {
        self.mount_threshold = val.clamp(0, 95);
        let mut out = self.snapshot_visuals();
        let mut chat = [0_u8; 128];
        if self.mount_threshold != 0 {
            format_c_int_template(msg_on_478, &[i64::from(self.mount_threshold)], &mut chat);
        } else {
            copy_cstr(&mut chat, msg_off_477);
        }
        out.chat_notice = Some(chat);
        let n = write_padded_i64(&mut out.percent_label[..14], i64::from(self.mount_threshold), 0, b' ');
        out.percent_label[n] = b'%';
        out.percent_label[n + 1] = 0;
        out
    }

    /// Cycles `hp_threshold` by `+10` wrapping `> 90 -> 0` (`OnControl_CCModeHP`).
    pub fn cycle_hp_threshold(&mut self, msg_off_479: &[u8], msg_on_480: &[u8]) -> CcUiSync {
        let mut v = self.hp_threshold + 10;
        if v > 90 {
            v = 0;
        }
        self.set_hp_threshold(v, msg_off_479, msg_on_480)
    }

    /// Sets `hp_threshold` (`0..=95`) directly and formats `"%d%%"` + chat notice.
    pub fn set_hp_threshold(&mut self, val: i32, msg_off_479: &[u8], msg_on_480: &[u8]) -> CcUiSync {
        self.hp_threshold = val.clamp(0, 95);
        let mut out = self.snapshot_visuals();
        let mut chat = [0_u8; 128];
        if self.hp_threshold != 0 {
            format_c_int_template(msg_on_480, &[i64::from(self.hp_threshold)], &mut chat);
        } else {
            copy_cstr(&mut chat, msg_off_479);
        }
        out.chat_notice = Some(chat);
        let n = write_padded_i64(&mut out.percent_label[..14], i64::from(self.hp_threshold), 0, b' ');
        out.percent_label[n] = b'%';
        out.percent_label[n + 1] = 0;
        out
    }

    /// Cycles `potion_mode` (`0 -> 1 -> 2 -> 3 -> 0`, `OnControl_CCPotion`).
    pub fn cycle_potion_mode(&mut self) -> CcUiSync {
        self.potion_mode = if self.potion_mode + 1 >= 4 {
            0
        } else {
            self.potion_mode + 1
        };
        self.snapshot_visuals()
    }

    /// Sets active skill belt page (`0` for Bar 1, `1` for Bar 2).
    pub fn set_skill_belt_page(&mut self, page: i32) {
        self.skill_belt_page = i32::from(page != 0);
    }

    #[must_use]
    fn snapshot_visuals(&self) -> CcUiSync {
        let (main_btn_tex, main_btn_ui_str_idx) = self.main_button_visual();
        CcUiSync {
            main_btn_tex,
            main_btn_ui_str_idx,
            potion_btn_tex: self.potion_button_tex(),
            pos_btn_tex: match self.position_mode {
                0 => 463,
                1 => 464,
                _ => 465,
            },
            sub_buttons_visible: self.game_auto != 0,
            ..CcUiSync::default()
        }
    }
}

/// Visual & HUD toggles managed by chat commands and Dear ImGui **Tab 4 `"Opções & Visual"`**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisualOptionsState {
    pub draw_fps: bool,
    pub show_effects: bool,
    pub hide_effect: bool,
    pub hide_skill_buff: bool,
    pub hide_skill_buff2: bool,
    /// Matches `TMFieldScene::m_bShowExp` (`true` = suppress EXP chat spam, `false` = show EXP).
    pub suppress_exp_chat: bool,
    pub camera_mode: i32,
    pub chat_backdrop_step: u8,
}

impl Default for VisualOptionsState {
    fn default() -> Self {
        Self {
            draw_fps: false,
            show_effects: true,
            hide_effect: false,
            hide_skill_buff: false,
            hide_skill_buff2: false,
            suppress_exp_chat: false,
            camera_mode: 0,
            chat_backdrop_step: 0,
        }
    }
}

impl VisualOptionsState {
    /// Cycles `chat_backdrop_step` (`0..=4`) and returns the ARGB panel color (`OnControl_ChatListLight`).
    pub fn cycle_chat_backdrop(&mut self) -> u32 {
        let idx = (self.chat_backdrop_step as usize) % CHAT_BACKDROP_COLORS.len();
        let col = CHAT_BACKDROP_COLORS[idx];
        self.chat_backdrop_step = ((idx + 1) % CHAT_BACKDROP_COLORS.len()) as u8;
        col
    }
}
