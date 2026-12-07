//! Struct-of-Arrays combat arena (`CombatArenaSoA`), AoS entity snapshots, and tactical scene state.

use crate::packets::MoveStopState;

/// Bitflag: entity is in the player's party (`m_bParty`).
pub const ENT_PARTY: u16 = 1 << 0;
/// Bitflag: entity is a summon (`m_cSummons == 1`).
pub const ENT_SUMMONS: u16 = 1 << 1;
/// Bitflag: entity is dead (`m_cDie == 1`).
pub const ENT_DIE: u16 = 1 << 2;
/// Bitflag: entity is in shadow stealth (`m_cShadow == 1`).
pub const ENT_SHADOW: u16 = 1 << 3;
/// Bitflag: cursor is hovering over entity (`m_bMouseOver == 1`).
pub const ENT_MOUSE_OVER: u16 = 1 << 4;
/// Bitflag: entity is an NPC merchant (`IsMerchant() == 1`).
pub const ENT_MERCHANT: u16 = 1 << 5;
/// Bitflag: `(m_stScore.Merchant & 0xF) == 15` kingdom tower/altar.
pub const ENT_MERCHANT15: u16 = 1 << 6;
/// Bitflag: personal auto-trade shop open (`m_TradeDesc[0] != 0`).
pub const ENT_TRADE_DESC: u16 = 1 << 7;
/// Bitflag: inside castle siege zone (`IsInCastleZone() == 1`).
pub const ENT_CASTLE_ZONE: u16 = 1 << 8;
/// Bitflag: large gate/boss (`m_nClass == 56 && FaceMesh == 0`) with `-12` range adjustment.
pub const ENT_LARGE_CLASS56: u16 = 1 << 9;

/// AoS snapshot of a field entity (`TMHuman`) used for FFI sync and Stage 2 (`--scalar`) sweeps.
#[derive(Clone, Copy, Debug, Default)]
pub struct CombatEntity {
    pub id: u32,
    pub pos: [f32; 2],
    pub height: f32,
    pub class: i32,
    pub head_index: i16,
    pub face_mesh: i16,
    pub guild: u16,
    pub mantua: i8,
    pub summons: i8,
    pub die: i8,
    pub shadow: i8,
    pub party: bool,
    pub mouse_over: bool,
    pub merchant_nibble: u8,
    pub has_trade_desc: bool,
    pub in_castle_zone: bool,
}

impl CombatEntity {
    /// Replicates `TMHuman::IsMerchant()`.
    #[inline]
    #[must_use]
    pub const fn is_merchant(&self) -> bool {
        let nib = self.merchant_nibble & 0x0F;
        if nib >= 1 && nib <= 14 {
            return true;
        }
        matches!(self.head_index, 51 | 54 | 55 | 56 | 57 | 67 | 68)
    }

    /// Packs boolean properties into a single 16-bit `ENT_*` flag word.
    #[inline]
    #[must_use]
    pub const fn packed_flags(&self) -> u16 {
        let mut f = 0u16;
        if self.party {
            f |= ENT_PARTY;
        }
        if self.summons == 1 {
            f |= ENT_SUMMONS;
        }
        if self.die == 1 {
            f |= ENT_DIE;
        }
        if self.shadow == 1 {
            f |= ENT_SHADOW;
        }
        if self.mouse_over {
            f |= ENT_MOUSE_OVER;
        }
        if self.is_merchant() {
            f |= ENT_MERCHANT;
        }
        if (self.merchant_nibble & 0x0F) == 15 {
            f |= ENT_MERCHANT15;
        }
        if self.has_trade_desc {
            f |= ENT_TRADE_DESC;
        }
        if self.in_castle_zone {
            f |= ENT_CASTLE_ZONE;
        }
        if self.class == 56 && self.face_mesh == 0 {
            f |= ENT_LARGE_CLASS56;
        }
        f
    }
}

/// Cache-friendly Struct-of-Arrays arena for AoE cone, grid, cleave, and party entity sweeps.
///
/// Pre-computes integer tile coordinates and `g_pAttribute[y/4][x/4]` town/PK bits once per tick,
/// eliminating `TreeNode::m_pNextLink` pointer-chasing cache misses during multi-skill evaluation.
#[derive(Clone, Debug, Default)]
pub struct CombatArenaSoA {
    /// Entity IDs (`m_dwID`).
    pub ids: Vec<u32>,
    /// World X positions (`m_vecPosition.x`).
    pub pos_x: Vec<f32>,
    /// World Y positions (`m_vecPosition.y`).
    pub pos_y: Vec<f32>,
    /// Truncated integer tile X (`pos_x as i32`).
    pub tile_x: Vec<i32>,
    /// Truncated integer tile Y (`pos_y as i32`).
    pub tile_y: Vec<i32>,
    /// Entity class IDs (`m_nClass`).
    pub classes: Vec<i16>,
    /// Head mesh index (`m_sHeadIndex`).
    pub head_indices: Vec<i16>,
    /// Guild IDs (`m_usGuild`).
    pub guilds: Vec<u16>,
    /// Kingdom mantle IDs (`m_cMantua`).
    pub mantuas: Vec<i8>,
    /// Packed `ENT_*` property bitflags.
    pub flags: Vec<u16>,
    /// Pre-sampled `g_pAttribute[tile_y / 4][tile_x / 4]` byte (`& 1` = town, `& 0x40` = PK zone).
    pub attr_cell: Vec<u8>,
    /// Retained AoS slice for Stage 2 (`--scalar`) comparison and ID lookup.
    pub aos_fallback: Vec<CombatEntity>,
}

impl CombatArenaSoA {
    /// Populates all parallel SoA vectors from `entities` and the `1024 x 1024` terrain attribute map.
    pub fn rebuild_from_slice(&mut self, entities: &[CombatEntity], attr_map: &[[u8; 1024]; 1024]) {
        let n = entities.len();
        self.ids.clear();
        self.pos_x.clear();
        self.pos_y.clear();
        self.tile_x.clear();
        self.tile_y.clear();
        self.classes.clear();
        self.head_indices.clear();
        self.guilds.clear();
        self.mantuas.clear();
        self.flags.clear();
        self.attr_cell.clear();
        self.aos_fallback.clear();

        self.ids.reserve(n);
        self.pos_x.reserve(n);
        self.pos_y.reserve(n);
        self.tile_x.reserve(n);
        self.tile_y.reserve(n);
        self.classes.reserve(n);
        self.head_indices.reserve(n);
        self.guilds.reserve(n);
        self.mantuas.reserve(n);
        self.flags.reserve(n);
        self.attr_cell.reserve(n);
        self.aos_fallback.extend_from_slice(entities);

        for e in entities {
            let tx = e.pos[0] as i32;
            let ty = e.pos[1] as i32;
            let ax = tx / 4;
            let ay = ty / 4;
            let attr = if (0..1024).contains(&ax) && (0..1024).contains(&ay) {
                attr_map[ay as usize][ax as usize]
            } else {
                0
            };
            self.ids.push(e.id);
            self.pos_x.push(e.pos[0]);
            self.pos_y.push(e.pos[1]);
            self.tile_x.push(tx);
            self.tile_y.push(ty);
            self.classes.push(e.class as i16);
            self.head_indices.push(e.head_index);
            self.guilds.push(e.guild);
            self.mantuas.push(e.mantua);
            self.flags.push(e.packed_flags());
            self.attr_cell.push(attr);
        }
    }

    /// Number of entities in the arena.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Returns `true` if the arena has no entities.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Finds the arena index of `entity_id` via linear SIMD-friendly `u32` scan.
    #[inline]
    #[must_use]
    pub fn find_by_id(&self, entity_id: u32) -> Option<usize> {
        self.ids.iter().position(|&id| id == entity_id)
    }

    /// Returns `true` if entity `idx` is inside a town (`attr & 1 != 0`).
    #[inline]
    #[must_use]
    pub fn is_in_town(&self, idx: usize) -> bool {
        (self.attr_cell[idx] & 1) != 0
    }

    /// Returns `true` if entity `idx` is inside a PK zone (`attr & 0x40 != 0`).
    #[inline]
    #[must_use]
    pub fn is_in_pk_zone(&self, idx: usize) -> bool {
        (self.attr_cell[idx] & 0x40) != 0
    }
}

/// Local player character (`m_pMyHuman`) state needed by combat & movement engines.
#[derive(Clone, Copy, Debug, Default)]
pub struct CasterState {
    pub id: u32,
    pub pos: [f32; 2],
    pub class: i32,
    pub head_index: i16,
    pub costume: i16,
    pub guild: u16,
    pub mantua: i8,
    pub hide: i8,
    pub cant_attk: i8,
    pub cant_move: i8,
    pub skill_black: bool,
    pub party: bool,
    pub moving: bool,
    pub sliding: bool,
    pub mount: i8,
    pub dilpunch_jewel: bool,
    pub jewel_glasses: bool,
    pub motion: i32,
    pub progress_rate: f32,
    pub last_move_stop: i8,
    pub last_send_target_pos: [i32; 2],
    pub vec_target_pos: [i32; 2],
    pub old_move_packet_time: u32,
    pub attack_dest_id: u32,
    pub has_move_target: bool,
    pub has_move_skill_target: bool,
}

impl CasterState {
    /// Checks `m_pMyHuman->IsInTown()` on `attr_map`.
    #[inline]
    #[must_use]
    pub fn is_in_town(&self, attr_map: &[[u8; 1024]; 1024]) -> bool {
        let ax = (self.pos[0] as i32) / 4;
        let ay = (self.pos[1] as i32) / 4;
        (0..1024).contains(&ax) && (0..1024).contains(&ay) && (attr_map[ay as usize][ax as usize] & 1) != 0
    }

    /// Checks `m_pMyHuman->IsInPKZone()` on `attr_map`.
    #[inline]
    #[must_use]
    pub fn is_in_pk_zone(&self, attr_map: &[[u8; 1024]; 1024]) -> bool {
        let ax = (self.pos[0] as i32) / 4;
        let ay = (self.pos[1] as i32) / 4;
        (0..1024).contains(&ax) && (0..1024).contains(&ay) && (attr_map[ay as usize][ax as usize] & 0x40) != 0
    }
}

/// Mutable `TMFieldScene` combat & skill-belt tactical state.
#[derive(Clone, Debug)]
pub struct CombatSceneState {
    pub scene_id: u16,
    pub pk_enabled: bool,
    pub castle_war: bool,
    pub ally_guild: u16,
    pub war_guild: u16,
    pub portal_visible: bool,
    pub cargo_visible: bool,
    pub alt_pressed: bool,
    pub left_btn_down: bool,
    pub app_active: bool,
    pub has_ground: bool,
    pub my_sanc: i32,
    pub human_speed: i32,
    pub auto_trade_target_id: u32,
    pub progress: u16,
    pub old_attack_time: u32,
    pub get_item_time: u32,
    pub last_set_target_time: u32,
    pub skill_last_time: [u32; 248],
    pub move_stop: MoveStopState,
    pub vec_my_next: [i32; 2],
    pub short_skills: [i8; 20],
    pub select_short_skill: i8,
    pub auto_attack: i8,
    pub auto_skill_num: i32,
    pub belt2_has_item: [bool; 10],
    pub belt2_tex_set: [i32; 10],
    pub belt3_has_item: [bool; 10],
    pub belt3_tex_set: [i32; 10],
    pub belt3_visible: bool,
    pub motion_index: i32,
    pub last_stop_opcode: u16,
    pub mouse_over_idx: Option<usize>,
    pub target_idx: Option<usize>,
    pub coin: i32,
    pub sent_packets: Vec<Vec<u8>>,
    pub local_packet_events: Vec<u32>,
    pub chat_messages: Vec<usize>,
    pub panel_msg_index: Option<usize>,
    pub try_get_item_from_ground: bool,
    pub ignore_ground_item_ret: bool,
    pub clear_target_item: bool,
    pub toggle_mix_panel: bool,
    pub request_approach_route: bool,
}

impl Default for CombatSceneState {
    fn default() -> Self {
        Self {
            scene_id: 100,
            pk_enabled: false,
            castle_war: false,
            ally_guild: 0,
            war_guild: 0,
            portal_visible: false,
            cargo_visible: false,
            alt_pressed: false,
            left_btn_down: false,
            app_active: true,
            has_ground: true,
            my_sanc: 0,
            human_speed: 4,
            auto_trade_target_id: 0,
            progress: 1,
            old_attack_time: 0,
            get_item_time: 0,
            last_set_target_time: 0,
            skill_last_time: [0; 248],
            move_stop: MoveStopState::default(),
            vec_my_next: [0, 0],
            short_skills: [-1; 20],
            select_short_skill: 0,
            auto_attack: 1,
            auto_skill_num: 5,
            belt2_has_item: [false; 10],
            belt2_tex_set: [199; 10],
            belt3_has_item: [false; 10],
            belt3_tex_set: [199; 10],
            belt3_visible: false,
            motion_index: 0,
            last_stop_opcode: 0,
            mouse_over_idx: None,
            target_idx: None,
            coin: 0,
            sent_packets: Vec::new(),
            local_packet_events: Vec::new(),
            chat_messages: Vec::new(),
            panel_msg_index: None,
            try_get_item_from_ground: false,
            ignore_ground_item_ret: false,
            clear_target_item: false,
            toggle_mix_panel: false,
            request_approach_route: false,
        }
    }
}
