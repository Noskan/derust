//! Classic Field `.rc.bin` HUD bars, 64-bit EXP sub-segments, Mount HP/Feed, comma-formatted
//! gold, Character Score/Mastery caps, 10-slot skill/potion belt (`F1..F10` / `1..0`), `C.C`
//! Combat Control button bar, and 32-slot blinking buff/affect strip (**Wave 19 Part A**).

#![forbid(unsafe_code)]

use tmclient_assets::{rc_bin_parser::RcControlKind, rc_bin_parser::RcControlRecord, tex_set_atlas::UiTextureAtlas};
use tmclient_common::effects::{EF_MOUNTFEED, EF_MOUNTHP};
use tmclient_scene::human_affects::{
    AffectEntry as SceneAffectEntry, HumanAffectFlags, apply_packet_update_affect, evaluate_check_affect,
    step_affect_icon_blink,
};
use tmclient_scene::human_mount::resolve_gameauto_mount_max_hp;
use tmclient_ui::cc_macro::CcMacroState;
use tmclient_ui::exp_tables::{ExpHudSnapshot, compute_exp_hud};
use tmclient_ui::hud_batch_soa::{HudAffectSoA, HudSkillGrids};
use tmclient_ui::hud_score::{HudEvalInput, HudScoreSnapshot, evaluate_hud_score};
use tmclient_ui::text_format::{CommaMode, STextState, write_padded_i64};
use tmclient_ui::ui_types::{AffectEntry, HudMobState};

use crate::widgets::{
    ControlPayload, ScreenRect, TextAlign, UiDrawPrimitive, WidgetArena, make_edit_record, make_rc_record,
    resolve_atlas_quad, trim_nul_bytes,
};
use crate::{bootstrap::ClientBootstrapData, scenes::EnteredFieldState, vfs::AssetVfs};

/// Ordered `.rc.bin` lookup paths for the classic 2D field HUD (`TMFieldScene::InitializeScene`).
pub const FIELD_RC_PATHS: [&str; 3] = ["UI/MainFieldScene2.bin", "UI/FieldScene2.bin", "UI/FieldScene.bin"];

/// Control IDs of WYD Global-only and initially closed modal/pop-up panels hidden at field entry.
#[rustfmt::skip]
pub const INITIAL_HIDDEN_PANEL_IDS: [i32; 59] = [
    90_631, 90_624, 589_832, 65_696, 65_567, 65_602, 65_692, 65_686, 576, 646, 65_857, 6_432, 81_921, 86_017,
    6_185, 6_400, 65_879, 640, 65_885, 475_136, 669, 12_288, 8_705, 8_961, 2_048, 880, 258, 65_670, 66_817,
    65_648, 771, 574, 65_768, 65_771, 90_128, 90_113, 65_610, 65_788, 65_636, 289, 819, 864, 12_544,
    1_616, 1_054_256, 1_054_276, 1_054_277, 1_054_278,
    875, 878, 1_054_273, 65_642, 65_643, 65_668, 65_669, 5_749, 65_947, 65_943, 90_368,
];

#[rustfmt::skip]
const MORTAL_SKILL_CELL_IDS: [i32; 24] = [
    65_574, 65_575, 65_576, 65_577, 65_578, 65_579, 65_580, 65_581,
    65_582, 65_583, 65_584, 65_585, 65_586, 65_587, 65_588, 65_589,
    65_590, 65_591, 65_592, 65_593, 65_594, 65_595, 65_596, 65_597,
];
#[rustfmt::skip]
const SEPHIRA_SKILL_CELL_IDS: [i32; 12] = [
    94_208, 94_209, 94_210, 94_211, 94_212, 94_213, 94_214, 94_215, 94_216, 94_217, 94_218, 94_219,
];

/// Non-selectable / pass-through HUD panel IDs (`SControl.cpp:260-335`, `TMFieldScene_Init.cpp`).
#[rustfmt::skip]
pub(crate) const NON_SELECTABLE_IDS: [i32; 22] = [
    65_566, 625, 65_565, 258, 65_770, 65_695, 65_691, 577, 65_609, 1_912, 1_910, 1_911, 65_600, 65_601, 880,
    289, 291, 65_944, 5_695, 65_667, 65_943, 65_947,
];

/// Primary `.rc.bin` HUD bar, money, `C.C`, and chat edit control IDs.
pub const ID_HP_BAR: i32 = 65_621;
pub const ID_MP_BAR: i32 = 65_623;
pub const ID_MOUNT_HP_BAR: i32 = 65_625;
pub const ID_MOUNT_FEED_BAR: i32 = 65_626;
pub const ID_EXP_BAR_BASE: i32 = 65_655;
pub const ID_MONEY_TEXT: i32 = 65_564;
pub const ID_CC_SYSTEM_BTN: i32 = 66_570;
pub const ID_CC_MAIN_BTN: i32 = 66_818;
pub const ID_CHAT_EDIT: i32 = 65_671;

/// Sets `visible` on every control node matching `id` (handling duplicate `.rc.bin` IDs).
#[rustfmt::skip]
pub fn set_all_visible(arena: &mut WidgetArena, id: i32, visible: bool) {
    for n in &mut arena.nodes { if n.id == id { n.visible = visible; } }
}

/// Sets `visible` only on `Panel` nodes matching `id` (protecting button ID collisions such as `65686`).
#[rustfmt::skip]
pub fn set_panel_visible(arena: &mut WidgetArena, id: i32, visible: bool) {
    for n in &mut arena.nodes { if n.id == id && n.kind == RcControlKind::Panel { n.visible = visible; } }
}

/// Builds a deterministic fallback field HUD `.rc.bin` control tree when `UI/*FieldScene*.bin` is absent.
#[must_use]
#[rustfmt::skip]
pub fn default_field_hud_rc_records() -> Vec<RcControlRecord> {
    let mk_pb = |id, rect, col: u32| {
        let mut r = make_rc_record([10, id, 65_628, -2], rect);
        (r.param_b, r.param_c, r.param_d, r.color) = (col as i32, 100, 100, 0xCC18_1820_u32 as i32);
        r
    };
    let base = [
        ([1, 65_628, 0, -2], [0, 520, 800, 80]), ([12, 69_635, 65_628, -2], [12, 4, 140, 16]),
        ([12, ID_MONEY_TEXT, 65_628, -2], [630, 8, 156, 16]), ([12, 65_689, 65_628, -2], [630, 24, 156, 16]),
        ([12, 65_710, 65_628, -2], [630, 40, 156, 16]), ([2, ID_CC_SYSTEM_BTN, 65_628, 458], [486, 26, 32, 24]),
        ([1, 66_817, 0, -2], [480, 440, 160, 76]), ([2, ID_CC_MAIN_BTN, 66_817, 458], [8, 26, 32, 24]),
        ([2, 66_819, 66_817, 462], [44, 26, 28, 24]), ([2, 66_821, 66_817, 465], [76, 26, 28, 24]),
        ([16, 65_644, 65_628, -2], [200, 20, 300, 32]), ([1, 65_636, 65_628, -2], [180, 56, 14, 10]),
        ([1, 65_672, 0, -2], [10, 492, 320, 24]), ([1, 65_670, 0, -2], [72, 492, 256, 22]),
    ];
    let mut recs: Vec<_> = base.into_iter().map(|(m, r)| make_rc_record(m, r)).collect();
    recs.extend([
        mk_pb(ID_HP_BAR, [12, 22, 160, 12], 0xFFDC_2828), mk_pb(ID_MP_BAR, [12, 36, 160, 12], 0xFF28_64EA),
        mk_pb(ID_MOUNT_HP_BAR, [12, 50, 96, 8], 0xFF32_B450), mk_pb(ID_MOUNT_FEED_BAR, [112, 50, 60, 8], 0xFFE6_A028),
        make_edit_record([ID_CHAT_EDIT, 65_670, 120, 0], [4, 2, 248, 18]),
    ]);
    recs.extend((0..10).map(|k| mk_pb(ID_EXP_BAR_BASE + k, [200 + k * 30, 66, 28, 8], 0xFFE8_C838)));
    recs.extend(INITIAL_HIDDEN_PANEL_IDS[2..19].iter().map(|&h| make_rc_record([1, h, 0, -2], [260, 40, 240, 320])));
    recs
}

/// Loads `UI/*FieldScene*.bin` into [`WidgetArena`], falling back to [`default_field_hud_rc_records`].
#[must_use]
pub fn load_field_hud_arena(vfs: &AssetVfs, ui_strings: Option<&[[u8; 64]]>) -> (WidgetArena, bool) {
    let parse = |p| {
        vfs.read(p)
            .ok()
            .and_then(|b| WidgetArena::from_rc_bin(&b, ui_strings).ok())
    };
    let loaded = FIELD_RC_PATHS.into_iter().find_map(parse);
    let from_rc = loaded.is_some();
    let mut arena = loaded.unwrap_or_else(|| WidgetArena::from_records(&default_field_hud_rc_records(), ui_strings));
    for id in INITIAL_HIDDEN_PANEL_IDS {
        if id == 65_686 {
            set_panel_visible(&mut arena, id, false);
        } else {
            set_all_visible(&mut arena, id, false);
        }
    }
    for id in 90_400..=90_431 {
        set_all_visible(&mut arena, id, false);
    }
    if from_rc {
        for n in &mut arena.nodes {
            if n.parent_id == 0
                && n.id != 69_633
                && n.local_rect.x < 32.0
                && n.local_rect.y < 32.0
                && n.local_rect.width <= 40.0
            {
                n.visible = false;
            } else if matches!(n.id, 65_614 | 65_616) {
                (n.design_rect.x, n.design_rect.width) = (145.0, 115.0);
                (n.local_rect.x, n.local_rect.width) = (145.0, 115.0);
            } else if matches!(n.id, 65_755 | 65_758 | 65_761 | 65_764) {
                (n.design_rect.x, n.design_rect.width) = (52.0, 96.0);
                (n.local_rect.x, n.local_rect.width) = (52.0, 96.0);
            } else if matches!(n.id, 65_753 | 65_756 | 65_759 | 65_762) {
                (n.design_rect.x, n.design_rect.width) = (152.0, 62.0);
                (n.local_rect.x, n.local_rect.width) = (152.0, 62.0);
            }
        }
    }
    for id in NON_SELECTABLE_IDS {
        if let Some(n) = arena.get_mut(id) {
            n.selectable = false;
        }
    }
    for n in &mut arena.nodes {
        if !from_rc && n.kind == RcControlKind::Button {
            n.local_rect.width = n.local_rect.width.max(24.0);
            n.local_rect.height = n.local_rect.height.max(20.0);
        }
    }
    (arena, from_rc)
}

/// Classic Field HUD bars, stats/mastery evaluator, 10-slot belt, `C.C` bar, and 32-slot blinking affects.
#[derive(Clone, Debug, Default)]
pub struct FieldBarsAndAffects {
    pub widgets: WidgetArena,
    pub loaded_rc_bin: bool,
    pub mob_state: HudMobState,
    pub fake_exp: i32,
    pub cargo_coin: i32,
    pub weather: i32,
    pub pos_xy: [i32; 2],
    pub short_skills: [i8; 20],
    pub select_short_skill: i8,
    pub cc_macro: CcMacroState,
    pub gold_text: STextState,
    pub cargo_gold_text: STextState,
    pub exp_text: STextState,
    pub last_score: Option<HudScoreSnapshot>,
    pub skill_grids: HudSkillGrids,
    pub affect_soa: HudAffectSoA,
    pub us_affect: [u16; 32],
    pub st_affect: [AffectEntry; 32],
    pub affect_start_ms: [u32; 32],
    pub affect_blink_ms: [u32; 32],
    pub affect_visible: [bool; 32],
    pub affect_flags: HumanAffectFlags,
    pub affect_event_time: u32,
    pub last_affect_now_ms: u32,
    pub belt_cooldown_frac: [f32; 10],
    pub cur_year: i32,
    pub cur_days: i32,
    pub mortal_skill_tex: [i16; 24],
    pub sephira_skill_tex: [i16; 12],
}

impl FieldBarsAndAffects {
    /// Initializes the field HUD bars & affect arena from `vfs`.
    #[must_use]
    pub fn from_vfs(vfs: &AssetVfs, ui_strings: Option<&[[u8; 64]]>) -> Self {
        let (widgets, loaded_rc_bin) = load_field_hud_arena(vfs, ui_strings);
        let mut s = Self {
            widgets,
            loaded_rc_bin,
            mortal_skill_tex: [-1; 24],
            sephira_skill_tex: [-1; 12],
            ..Self::default()
        };
        (s.pos_xy, s.short_skills, s.cur_year, s.cur_days) = ([2100, 2100], [-1; 20], 26, 100);
        for t in [&mut s.gold_text, &mut s.cargo_gold_text, &mut s.exp_text] {
            t.comma_mode = CommaMode::Plain;
        }
        s.layout_for_viewport([800, 600]);
        s
    }

    /// Scales all `800x600` `.rc.bin` controls to `vp_wh` (`SControl.cpp:31-36`) and anchors the
    /// bottom HUD (`65628`), chat controls, and non-overlapping left/center/right panels
    /// (`TMFieldScene_Init.cpp:961-1315`, `TMFieldScene_Panels.cpp:1294`).
    pub fn layout_for_viewport(&mut self, vp_wh: [u32; 2]) {
        if !self.loaded_rc_bin {
            return;
        }
        let [vw, vh] = [vp_wh[0].max(640) as f32, vp_wh[1].max(480) as f32];
        let [rw, rh] = [vw / 800.0, vh / 600.0];
        let panel_y = if vh >= 700.0 { (35.0 * rh).max(86.0) } else { 35.0 * rh };
        // Pass 1: uniform 800x600 -> viewport scaling from immutable `.rc.bin` design coordinates.
        for n in &mut self.widgets.nodes {
            n.local_rect = ScreenRect::new(
                n.design_rect.x * rw,
                n.design_rect.y * rh,
                n.design_rect.width * rw,
                n.design_rect.height * rh,
            );
        }
        // Pass 2: anchor root HUD bars, chat bar/dropdown, and floating panels without overlaps.
        let mut chat_sel_rect = ScreenRect::new(32.0 * rw, vh - 114.0 * rh, 56.0 * rw, 20.0 * rh);
        for n in &mut self.widgets.nodes {
            match (n.kind, n.id) {
                (RcControlKind::Panel, 65_628) => {
                    n.local_rect.x = 0.0;
                    n.local_rect.y = (vh - n.local_rect.height.max(60.0 * rh)).max(0.0);
                }
                (RcControlKind::Panel, 66_817) => (n.local_rect.x, n.local_rect.y) = (110.0 * rw, vh - 82.0 * rh),
                (RcControlKind::Panel, 65_788) => (n.local_rect.x, n.local_rect.y) = (445.0 * rw, vh - 80.0 * rh),
                (RcControlKind::Panel, 65_672) => (n.local_rect.x, n.local_rect.y) = (32.0 * rw, vh - 134.0 * rh),
                (RcControlKind::Panel, 90_113) => {
                    (n.local_rect.x, n.local_rect.y) = (32.0 * rw, vh - 114.0 * rh);
                    chat_sel_rect = n.local_rect;
                }
                (RcControlKind::Panel, 65_670) => (n.local_rect.x, n.local_rect.y) = (32.0 * rw, vh - 114.0 * rh),
                (RcControlKind::Button, 65_686) => (n.local_rect.x, n.local_rect.y) = (6.0 * rw, vh - 132.0 * rh),
                (RcControlKind::Button, 65_687) => (n.local_rect.x, n.local_rect.y) = (6.0 * rw, vh - 108.0 * rh),
                (RcControlKind::Panel, 475_136) => (n.local_rect.x, n.local_rect.y) = (8.0 * rw, panel_y),
                (RcControlKind::Panel, 65_696 | 65_602) => (n.local_rect.x, n.local_rect.y) = (60.0 * rw, panel_y),
                (RcControlKind::Panel, 646) => (n.local_rect.x, n.local_rect.y) = (254.0 * rw, panel_y),
                (RcControlKind::Panel, 65_692 | 65_686 | 576 | 65_857 | 6_432 | 6_185 | 6_400 | 81_921 | 86_017) => {
                    (n.local_rect.x, n.local_rect.y) = (287.0 * rw, panel_y);
                }
                (RcControlKind::Panel, 589_832 | 65_567) => {
                    (n.local_rect.x, n.local_rect.y) = (514.0 * rw, panel_y);
                }
                (RcControlKind::Panel, 65_879 | 640 | 65_885 | 2_048) => {
                    n.local_rect.x = (vw - n.local_rect.width) * 0.5;
                    n.local_rect.y = (vh - n.local_rect.height) * 0.5;
                }
                (RcControlKind::Panel, 90_368) => {
                    n.local_rect.x = (vw - n.local_rect.width.max(200.0 * rw)) * 0.5;
                    n.local_rect.y = 48.0 * rh;
                }
                _ => {}
            }
        }
        // Anchor chat dropdown `90128` directly above `90113` channel selector (`TMFieldScene_Init.cpp:992`).
        if let Some(dd) = self.widgets.get_mut_by_kind(90_128, RcControlKind::Panel) {
            dd.local_rect.x = chat_sel_rect.x;
            dd.local_rect.y = (chat_sel_rect.y - dd.local_rect.height.max(120.0 * rh)).max(8.0);
            dd.always_on_top = true;
        }
        let sel_vis = self
            .widgets
            .get_by_kind(90_113, RcControlKind::Panel)
            .is_some_and(|n| n.visible);
        if sel_vis && let Some(ed) = self.widgets.get_mut_by_kind(65_670, RcControlKind::Panel) {
            ed.local_rect.x = chat_sel_rect.x + chat_sel_rect.width;
        }
    }

    /// Populates local character state from `MSG_CNFCharacterLogin` ([`EnteredFieldState`]).
    pub fn sync_from_entered(&mut self, e: &EnteredFieldState, boot: &ClientBootstrapData) {
        (self.mob_state.mob, self.mob_state.mob_name) = (e.mob, e.mob_name);
        (self.mob_state.coin, self.mob_state.exp, self.cargo_coin) = (e.coin, e.exp, e.cargo_coin);
        (
            self.mob_state.score_bonus,
            self.mob_state.special_bonus,
            self.mob_state.skill_bonus,
        ) = (e.score_bonus, e.special_bonus, e.skill_bonus);
        self.mob_state.resist = e.resist;
        self.fake_exp = e.fake_exp;
        (self.weather, self.pos_xy) = (i32::from(e.weather), [i32::from(e.world_x), i32::from(e.world_y)]);
        self.short_skills = core::array::from_fn(|i| e.short_skill[i] as i8);
        let _ = self.refresh_score(boot);
    }

    /// Returns `((mount_hp, mount_max_hp), (mount_feed, 100))` for equipped mount `Equip[14]`.
    #[must_use]
    pub fn mount_bars(&self, boot: &ClientBootstrapData) -> ((i32, i32), (i32, i32)) {
        let mnt = &self.mob_state.mob.equip[14];
        if mnt.index <= 0 {
            return ((0, 0), (0, 0));
        }
        let max_hp = resolve_gameauto_mount_max_hp(mnt.index, false).max(1);
        let hp = boot.item_soa.get_item_ability(mnt, EF_MOUNTHP).clamp(0, max_hp);
        (
            (hp, max_hp),
            (boot.item_soa.get_item_ability(mnt, EF_MOUNTFEED).clamp(0, 100), 100),
        )
    }

    /// Evaluates [`evaluate_hud_score`], 64-bit EXP sub-bars, comma-formatted gold, belt, and `C.C` visuals.
    pub fn refresh_score(&mut self, boot: &ClientBootstrapData) -> HudScoreSnapshot {
        let (mounted, (mhp, mfd)) = (self.mob_state.mob.equip[14].index > 0, self.mount_bars(boot));
        let inp = mk_hud_eval_input(self, mounted, mhp.0 <= 0);
        let snap = evaluate_hud_score(
            &mut self.mob_state,
            &boot.items,
            Some(&boot.item_soa),
            &boot.spells,
            &inp,
        );
        let lrn = self.mob_state.mob.learned_skill;
        let _ = self.skill_grids.update_learned(snap.resolved_class, lrn[0], lrn[1]);
        let cls_base = 5000 + 24 * i16::from(snap.resolved_class.min(3));
        let sk_tex = |v: i16| {
            if v >= 5000 {
                boot.items.get(v as usize).map_or(v - 5000, |e| e.index_texture)
            } else {
                -1
            }
        };
        self.mortal_skill_tex = core::array::from_fn(|i| sk_tex(cls_base + i as i16));
        self.sephira_skill_tex = core::array::from_fn(|i| sk_tex(self.skill_grids.sec_sephira[i]));
        self.skill_grids
            .update_belts(&self.short_skills, self.select_short_skill);
        fmt_comma_i64(&mut self.gold_text, i64::from(self.mob_state.coin), 10);
        fmt_comma_i64(&mut self.cargo_gold_text, i64::from(self.cargo_coin), 10);
        fmt_comma_i64(&mut self.exp_text, self.mob_state.exp, 0);
        let lv = i32::from(self.mob_state.mob.current_score.level);
        let (tier, re, fk) = (snap.class_tier, self.mob_state.exp, self.fake_exp);
        let exp = snap.exp_hud.unwrap_or_else(|| compute_exp_hud(lv, tier, re, fk, false));
        self.sync_widgets(&snap, &exp, mhp, mfd, boot);
        self.last_score = Some(snap);
        snap
    }

    #[rustfmt::skip]
    fn sync_widgets(&mut self, s: &HudScoreSnapshot, exp: &ExpHudSnapshot, mhp: (i32, i32), mfd: (i32, i32), boot: &ClientBootstrapData) {
        set_pb(&mut self.widgets, ID_HP_BAR, s.clamped_hp, s.max_hp, Some(s.hp_bar_tex));
        for (id, (c, m)) in [(ID_MP_BAR, (s.mp, s.max_mp)), (ID_MOUNT_HP_BAR, mhp), (ID_MOUNT_FEED_BAR, mfd)] { set_pb(&mut self.widgets, id, c, m, None); }
        set_all_visible(&mut self.widgets, 65_636, exp.exp_hold_visible);
        set_all_visible(&mut self.widgets, 66_817, self.cc_macro.panel_visible);
        for (idx, (&cur, &mx)) in exp.bars_cur.iter().zip(&exp.bars_max).enumerate() {
            set_pb(&mut self.widgets, ID_EXP_BAR_BASE + idx as i32, cur, mx, None);
            // `D5-08`: illuminate EXP lamps (`65637..=65639`) as each 25% sub-bar fills.
            if idx < 3 {
                set_all_visible(&mut self.widgets, 65_637 + idx as i32, mx > 0 && cur >= mx);
            }
        }
        // `D5-08`: HUD portrait (`69636`), kingdom flag (`65768`), Fame/Kills (`65705`), belt page (`65643`).
        if let Some(p) = self.widgets.get_mut(69_636) {
            p.texture_set = 240 + i32::from(s.resolved_class.min(3));
        }
        let cape_idx = self.mob_state.mob.equip[15].index;
        let is_blue_k = matches!(cape_idx, 543 | 545 | 549 | 1766..=1768 | 3197);
        let is_red_k = matches!(cape_idx, 544 | 546 | 548 | 1769..=1770 | 3198);
        set_all_visible(&mut self.widgets, 65_768, is_blue_k || is_red_k);
        if let Some(kf) = self.widgets.get_mut(65_768) {
            kf.color_argb = if is_blue_k { 0xFF44_88FF } else if is_red_k { 0xFFFF_4444 } else { 0xFFFF_FFFF };
        }
        let nm = trim_nul_bytes(&self.mob_state.mob_name);
        for (id, txt) in [(69_635, nm), (65_703, nm), (ID_MONEY_TEXT, self.gold_text.text()), (65_689, self.cargo_gold_text.text()), (65_710, self.exp_text.text())] { let _ = self.widgets.set_text_bytes(id, txt); }
        let mut nxt_exp = STextState { comma_mode: CommaMode::Plain, ..STextState::default() };
        fmt_comma_i64(&mut nxt_exp, exp.next_level_exp, 0);
        let _ = self.widgets.set_text_bytes(65_711, nxt_exp.text());
        let cls_b = boot.strdef.get_bytes(121 + usize::from(s.resolved_class.min(3)));
        let _ = self.widgets.set_text_bytes(65_707, cls_b);
        let f_idx = self.mob_state.mob.equip[0].index;
        let sub_b = if (0..40).contains(&f_idx) && f_idx % 10 >= 6 { boot.strdef.get_bytes(121 + ((f_idx / 10).clamp(0, 3) as usize)) } else { b"" };
        let _ = self.widgets.set_text_bytes(65_708, sub_b);
        let pk_cp = i32::from(self.mob_state.mob.current_score.chaos_rate) - 75;
        let fame_str = format!("CP:{pk_cp}");
        let _ = self.widgets.set_text_bytes(65_705, fame_str.as_bytes());
        set_all_visible(&mut self.widgets, 65_643, true);
        let _ = self.widgets.set_text_bytes(65_643, if self.cc_macro.skill_belt_page == 0 { b"1" } else { b"2" });
        for (&msg_i, id) in s.caption_msg_indices.iter().zip([65_755, 65_758, 65_761, 65_764, 65_570, 65_571, 65_572]) {
            let _ = self.widgets.set_text_bytes(id, boot.strdef.get_bytes(msg_i));
        }
        let sc = &self.mob_state.mob.current_score;
        if self.loaded_rc_bin {
            let _ = self.widgets.set_text_bytes(65_614, format!("{}/{}", s.clamped_hp, s.max_hp).as_bytes());
            let _ = self.widgets.set_text_bytes(65_616, format!("{}/{}", s.mp, s.max_mp).as_bytes());
            let _ = self.widgets.set_text_bytes(65_615, b"");
            let _ = self.widgets.set_text_bytes(65_617, b"");
        } else {
            let _ = self.widgets.set_text_bytes(65_614, format!("{}", s.clamped_hp).as_bytes());
            let _ = self.widgets.set_text_bytes(65_616, format!("{}", s.mp).as_bytes());
        }
        let _ = self.widgets.set_text_bytes(65_729, format!("{}", s.clamped_hp).as_bytes());
        let _ = self.widgets.set_text_bytes(65_731, format!("{}", s.mp).as_bytes());
        let _ = self.widgets.set_text_bytes(65_741, format!("{}%", s.attack_speed_pct).as_bytes());
        let _ = self.widgets.set_text_bytes(65_743, format!("{}.{}%", s.critical_tenths / 10, (s.critical_tenths % 10).abs()).as_bytes());
        let vals = [
            (65_613, exp.display_level), (65_713, exp.display_level),
            (65_715, sc.str_stat.into()), (65_718, sc.int_stat.into()), (65_721, sc.dex_stat.into()), (65_724, sc.con_stat.into()),
            (65_727, self.mob_state.score_bonus.into()), (65_765, self.mob_state.special_bonus.into()), (65_600, self.mob_state.skill_bonus.into()),
            (65_733, sc.damage), (65_735, s.skill_damage), (65_737, s.speed_int), (65_739, sc.ac),
            (65_745, s.resists_display[0].into()), (65_747, s.resists_display[1].into()), (65_749, s.resists_display[2].into()), (65_751, s.resists_display[3].into()),
        ];
        for (id, v) in vals { let _ = self.widgets.set_text_bytes(id, format!("{v}").as_bytes()); }
        for id in [65_716, 65_719, 65_722, 65_725] { set_all_visible(&mut self.widgets, id, self.mob_state.score_bonus > 0); }
        for id in [65_754, 65_757, 65_760, 65_763] { set_all_visible(&mut self.widgets, id, self.mob_state.special_bonus > 0); }
        for ((&sp, &cap), id) in sc.special.iter().zip(&s.mastery_caps).zip([65_753, 65_756, 65_759, 65_762]) { let _ = self.widgets.set_text_bytes(id, format!("{sp:3}/{cap:3}").as_bytes()); }
        let pos_tex = [463, 464, 465][(self.cc_macro.position_mode.clamp(0, 2)) as usize];
        for (id, t) in [(ID_CC_MAIN_BTN, self.cc_macro.main_button_visual().0), (66_819, self.cc_macro.potion_button_tex()), (66_821, pos_tex)] { if let Some(n) = self.widgets.get_mut(id) { n.texture_set = t; } }
    }

    /// Toggles the active 10-slot skill belt page (`0` <-> `1`) and updates `skill_grids`.
    pub fn toggle_belt_page(&mut self) -> i32 {
        let next = i32::from(self.cc_macro.skill_belt_page == 0);
        self.cc_macro.set_skill_belt_page(next);
        self.select_short_skill = (if next == 0 { 0 } else { 10 }) + self.select_short_skill.rem_euclid(10);
        let sel = self.select_short_skill;
        self.skill_grids.update_belts(&self.short_skills, sel);
        next
    }

    /// Selects a belt slot (`0..10`) on the active belt page (`F1..F10` = `0x70..=0x79` or `1..0`).
    pub fn select_belt_slot(&mut self, local_slot: u8) -> Option<(u8, i16)> {
        (local_slot < 10).then_some(())?;
        let p0 = self.cc_macro.skill_belt_page == 0;
        let full = (if p0 { 0 } else { 10 }) + local_slot;
        self.select_short_skill = full as i8;
        self.skill_grids.update_belts(&self.short_skills, full as i8);
        let bar = if p0 {
            &self.skill_grids.belt_bar1
        } else {
            &self.skill_grids.belt_bar2
        };
        Some((full, bar[usize::from(local_slot)]))
    }

    /// Loads `MSG_UpdateAffect` (`0x03B9`) affects into [`HudAffectSoA`] and computes [`HumanAffectFlags`].
    /// Returns `true` when the client should request `"day"` via `MSG_MessageWhisper`.
    pub fn apply_affects(&mut self, us: &[u16; 32], st: &[AffectEntry; 32], now_ms: u32) -> bool {
        let to_scene = |a: AffectEntry| SceneAffectEntry {
            affect_type: a.affect_type,
            level: a.level,
            value: a.value,
            time: a.time,
        };
        let inc_scene: [SceneAffectEntry; 32] = core::array::from_fn(|i| to_scene(st[i]));
        let mut cur_scene: [SceneAffectEntry; 32] = core::array::from_fn(|i| to_scene(self.st_affect[i]));
        let need_day = apply_packet_update_affect(
            &inc_scene,
            &mut cur_scene,
            &mut self.affect_start_ms,
            &mut self.affect_flags,
            now_ms,
            self.cur_year,
            self.cur_days,
            &mut self.affect_event_time,
        );
        for (idx, (&inc_us, &inc_st)) in us.iter().zip(st).enumerate() {
            (self.us_affect[idx], self.st_affect[idx]) = (inc_us, inc_st);
            self.affect_visible[idx] = inc_st.affect_type > 0 && (self.affect_visible[idx] || inc_st.time > 0);
        }
        self.recompute_affect_flags();
        self.affect_soa.load_from_aos(&self.us_affect, &self.st_affect);
        self.affect_soa.evaluate_soa(self.cur_year, self.cur_days);
        need_day
    }

    /// Updates `us_affect` from `MSG_UpdateScore` (`0x0336`) and recomputes [`HumanAffectFlags`].
    pub fn apply_us_affects(&mut self, us: &[u16; 32]) {
        self.us_affect = *us;
        self.recompute_affect_flags();
        self.affect_soa.load_from_aos(&self.us_affect, &self.st_affect);
        self.affect_soa.evaluate_soa(self.cur_year, self.cur_days);
    }

    /// Re-evaluates `TMHuman::CheckAffect` (`cant_attk`, `cant_move`, `skill_black`, `dilpunch_jewel`, `shadow`, `freeze`).
    pub fn recompute_affect_flags(&mut self) {
        let st_scene: [SceneAffectEntry; 32] = core::array::from_fn(|i| SceneAffectEntry {
            affect_type: self.st_affect[i].affect_type,
            level: self.st_affect[i].level,
            value: self.st_affect[i].value,
            time: self.st_affect[i].time,
        });
        let mob = &self.mob_state.mob;
        evaluate_check_affect(
            &self.us_affect,
            &st_scene,
            i32::from(mob.class),
            mob.equip[0].index,
            mob.equip[6].index,
            mob.equip[7].index,
            i8::from(mob.equip[7].index > 0),
            &mut self.affect_flags,
            false,
        );
    }

    /// Advances expiring buff icon blink timers (`1 < remaining_sec <= 10`) across all 32 slots.
    pub fn step_affect_blinks(&mut self, now_ms: u32) {
        self.last_affect_now_ms = now_ms;
        let it = self.st_affect.iter().zip(&self.affect_start_ms);
        for ((st, &start), (blink, vis)) in it.zip(self.affect_blink_ms.iter_mut().zip(&mut self.affect_visible)) {
            if st.affect_type == 0 || st.time == 0 {
                (*vis, *blink) = (false, 0);
            } else if st.time >= 1_000_000 {
                (*vis, *blink) = (true, 0);
            } else {
                let elapsed = (now_ms.wrapping_sub(start) / 1_000) as i32;
                let s_time = (8_i32.saturating_mul(st.time as i32)).saturating_sub(elapsed);
                step_affect_icon_blink(s_time, s_time.max(0) / 8, now_ms, blink, vis);
            }
        }
    }

    /// Formats remaining affect seconds into WYD compact `s / M / H / D` labels (`D5-08`).
    #[must_use]
    pub fn format_affect_duration(rem_secs: u32) -> String {
        if rem_secs >= 86_400 {
            format!("{}D", rem_secs / 86_400)
        } else if rem_secs >= 3_600 {
            format!("{}H", rem_secs / 3_600)
        } else if rem_secs >= 60 {
            format!("{}M", rem_secs / 60)
        } else {
            format!("{rem_secs}s")
        }
    }

    /// Computes live remaining seconds for affect slot `idx` at `self.last_affect_now_ms` (`D5-08`).
    #[must_use]
    pub fn affect_remaining_secs(&self, idx: usize) -> u32 {
        let Some(st) = self.st_affect.get(idx) else {
            return 0;
        };
        if st.affect_type == 0 || st.time == 0 {
            return 0;
        }
        let total = st.time.saturating_mul(8);
        let elapsed = self.last_affect_now_ms.wrapping_sub(self.affect_start_ms[idx]) / 1_000;
        total.saturating_sub(elapsed)
    }

    /// Returns the affect slot index (`0..32`) under cursor `(mx, my)`, if any (`D5-08` / `D6-12`).
    #[must_use]
    pub fn affect_slot_at_cursor(&self, vp_wh: [u32; 2], mx: f32, my: f32) -> Option<usize> {
        let rh = (vp_wh[1].max(200) as f32 / 600.0).max(0.85);
        let base_y = (104.0 * rh).max(98.0);
        let mut avail = 0_usize;
        for (idx, &vis) in self.affect_visible.iter().enumerate() {
            if (self.affect_soa.active_mask & (1_u32 << idx)) == 0 {
                continue;
            }
            let col = avail % 16;
            let row = avail / 16;
            avail += 1;
            if vis {
                let r = ScreenRect::new(12.0 + (col as f32) * 26.0, base_y + (row as f32) * 38.0, 22.0, 22.0);
                if r.contains(mx, my) {
                    return Some(idx);
                }
            }
        }
        None
    }

    /// Emits `.rc.bin` HUD controls, learned `PNL_SKILL` icons, 10-slot fallback belt, and 32-slot blinking affect strip.
    #[rustfmt::skip]
    pub fn emit_draw_primitives(&self, atlas: &UiTextureAtlas, vp_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
        self.widgets.emit_draw_primitives(atlas, out);
        if self.widgets.get(65_567).is_some_and(|n| n.visible) {
            let m_it = MORTAL_SKILL_CELL_IDS
                .iter()
                .enumerate()
                .map(|(i, &cid)| (cid, self.mortal_skill_tex[i], self.skill_grids.sec_mortal[i] >= 5000));
            let s_it = SEPHIRA_SKILL_CELL_IDS
                .iter()
                .enumerate()
                .map(|(i, &cid)| (cid, self.sephira_skill_tex[i], true));
            for (cid, tex, learned) in m_it.chain(s_it) {
                if tex >= 0 && let Some((n_idx, _)) = self.widgets.nodes.iter().enumerate().find(|(_, n)| n.id == cid) {
                    let tint = if learned { 0xFFFF_FFFF } else { 0x6688_8888 };
                    out.extend(resolve_atlas_quad(atlas, 199, tex as usize, self.widgets.screen_rect(n_idx), tint));
                }
            }
        }
        if !self.loaded_rc_bin {
            let (belt_y, p0) = ((vp_wh[1].max(200) as f32) - 38.0, self.cc_macro.skill_belt_page == 0);
            let bar = if p0 { &self.skill_grids.belt_bar1 } else { &self.skill_grids.belt_bar2 };
            let active_local = self.select_short_skill - if p0 { 0 } else { 10 };
            for (slot, &sk_item) in bar.iter().enumerate() {
                let r = ScreenRect::new(210.0 + (slot as f32) * 30.0, belt_y, 26.0, 26.0);
                out.push(UiDrawPrimitive::SolidRect { dst_rect: r, color_argb: if active_local == slot as i8 { 0xCC44_88FF } else { 0x9918_1C24 } });
                if sk_item > 0 { push_txt(out, r, format!("F{}", slot + 1).into_bytes(), 0xFFFF_EE88); }
            }
            for (k, tex, tag) in [(0, self.cc_macro.main_button_visual().0, b"C.C".as_slice()), (1, self.cc_macro.potion_button_tex(), b"POT")] {
                let r = ScreenRect::new(520.0 + (k as f32) * 36.0, belt_y, 32.0, 24.0);
                if !push_quad_or_box(atlas, tex, r, 0xCC2A_3444, out) { push_txt(out, r, tag.to_vec(), 0xFFFF_FFFF); }
            }
        }
        let rh = (vp_wh[1].max(200) as f32 / 600.0).max(0.85);
        let base_y = (104.0 * rh).max(98.0);
        let mut avail = 0_usize;
        for (idx, (&_st, &vis)) in self.st_affect.iter().zip(&self.affect_visible).enumerate() {
            if (self.affect_soa.active_mask & (1_u32 << idx)) == 0 { continue; }
            let col = avail % 16;
            let row = avail / 16;
            let x = 12.0 + (col as f32) * 26.0;
            let y = base_y + (row as f32) * 38.0;
            avail += 1;
            if vis {
                let icon_r = ScreenRect::new(x, y, 22.0, 22.0);
                let ic = self.affect_soa.icon_tex[idx];
                if let Some(q) = (ic >= 0).then(|| resolve_atlas_quad(atlas, 199, ic as usize, icon_r, 0xFFFF_FFFF)).flatten() {
                    out.push(q);
                } else {
                    let _ = push_quad_or_box(atlas, ic, icon_r, 0xCC22_5588, out);
                }
                let lbl = if self.affect_soa.is_rental[idx] != 0 {
                    format!("{}D", self.affect_soa.rental_free_days[idx])
                } else {
                    Self::format_affect_duration(self.affect_remaining_secs(idx))
                };
                let col = (idx == 0).then_some(self.affect_soa.slot0_food_color).flatten().unwrap_or(0xFFFF_FFFF);
                push_txt(out, ScreenRect::new(x - 5.0, y + 22.0, 32.0, 14.0), lbl.into_bytes(), col);
            }
        }
    }
}

#[rustfmt::skip]
fn mk_hud_eval_input(s: &FieldBarsAndAffects, mounted: bool, m_dead: bool) -> HudEvalInput {
    let eq = &s.mob_state.mob.equip;
    HudEvalInput {
        un_flag: 0, fake_exp: s.fake_exp, rmb_count: 0, cargo_coin: s.cargo_coin, bet_coin: 0, total_kill: 0,
        select_short_skill: s.select_short_skill, short_skills: s.short_skills, orig_face_s_index: eq[0].index,
        weather: s.weather, weapon_damage: s.mob_state.mob.current_score.damage, pos_x: s.pos_xy[0], pos_y: s.pos_xy[1],
        mount_dead: mounted && m_dead, only_move: false, current_max_speed: 6.0, human_class: i32::from(s.mob_state.mob.class),
        face_mesh: 0, speed_up: s.affect_flags.speed_up, speed_down: s.affect_flags.speed_down, freeze: s.affect_flags.freeze, has_mantua: eq[15].index > 0, mantua_skin0: 0,
        helm_index: eq[1].index, mounted, mount_skin_mesh_type: if mounted { 20 } else { 0 }, mount_mesh0: 0,
        running: true, legacy_compat: false,
    }
}
#[rustfmt::skip]
fn push_quad_or_box(atlas: &UiTextureAtlas, tex: i32, dst_rect: ScreenRect, color_argb: u32, out: &mut Vec<UiDrawPrimitive>) -> bool {
    let Some(q) = resolve_atlas_quad(atlas, tex, 0, dst_rect, 0xFFFF_FFFF) else { out.push(UiDrawPrimitive::SolidRect { dst_rect, color_argb }); return false; };
    out.push(q);
    true
}
#[rustfmt::skip]
fn push_txt(out: &mut Vec<UiDrawPrimitive>, dst_rect: ScreenRect, text_cp1252: Vec<u8>, color_argb: u32) {
    out.push(UiDrawPrimitive::TextLabel { dst_rect, text_cp1252, color_argb, shadow: true, align: TextAlign::Center, check_zero: false });
}
fn fmt_comma_i64(st: &mut STextState, val: i64, width: usize) {
    let mut raw = [0_u8; 32];
    let n = write_padded_i64(&mut raw[..31], val, width, b' ');
    st.set_text(Some(&raw[..n]), 0);
}
#[rustfmt::skip]
fn set_pb(arena: &mut WidgetArena, id: i32, cur: i32, max_v: i32, tex_opt: Option<i32>) {
    if let Some(node) = arena.get_mut(id) {
        if let Some(ts) = tex_opt { node.texture_set = ts; }
        if let ControlPayload::ProgressBar(pb) = &mut node.payload { (pb.max_val, pb.current) = (max_v.max(1), cur.clamp(0, max_v.max(1))); }
    }
}
