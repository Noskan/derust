//! Classic Field `.rc.bin` HUD bars, 64-bit EXP sub-segments, Mount HP/Feed, comma-formatted
//! gold, Character Score/Mastery caps, 10-slot skill/potion belt (`F1..F10` / `1..0`), `C.C`
//! Combat Control button bar, and 32-slot blinking buff/affect strip (**Wave 19 Part A**).

#![forbid(unsafe_code)]

use tmclient_assets::{rc_bin_parser::RcControlKind, rc_bin_parser::RcControlRecord, tex_set_atlas::UiTextureAtlas};
use tmclient_common::effects::{EF_MOUNTFEED, EF_MOUNTHP};
use tmclient_scene::{human_affects::step_affect_icon_blink, human_mount::resolve_gameauto_mount_max_hp};
use tmclient_ui::cc_macro::CcMacroState;
use tmclient_ui::exp_tables::{ExpHudSnapshot, compute_exp_hud};
use tmclient_ui::hud_batch_soa::{HudAffectSoA, HudSkillGrids};
use tmclient_ui::hud_score::{HudEvalInput, HudScoreSnapshot, evaluate_hud_score};
use tmclient_ui::text_format::{CommaMode, STextState, write_padded_i64};
use tmclient_ui::ui_types::{AffectEntry, HudMobState};

use crate::widgets::{
    ControlPayload, ScreenRect, TextAlign, UiDrawPrimitive, WidgetArena, make_edit_record, make_rc_record,
    resolve_atlas_quad,
};
use crate::{bootstrap::ClientBootstrapData, scenes::EnteredFieldState, vfs::AssetVfs};

/// Ordered `.rc.bin` lookup paths for the classic 2D field HUD (`TMFieldScene::InitializeScene`).
pub const FIELD_RC_PATHS: [&str; 3] = ["UI/MainFieldScene2.bin", "UI/FieldScene2.bin", "UI/FieldScene.bin"];

/// Control IDs of WYD Global-only and initially closed modal/pop-up panels hidden at field entry.
#[rustfmt::skip]
pub const INITIAL_HIDDEN_PANEL_IDS: [i32; 49] = [
    90_631, 90_624, 589_832, 65_696, 65_567, 65_602, 65_692, 65_686, 576, 646, 65_857, 6_432, 81_921, 86_017,
    6_185, 6_400, 65_879, 640, 65_885, 475_136, 669, 12_288, 8_705, 8_961, 2_048, 880, 258, 65_670, 66_817,
    131_073, 65_648, 771, 574, 65_768, 65_771, 90_128, 90_113, 65_610, 65_788, 65_636, 289, 819, 864, 12_544,
    1_616, 1_054_256, 1_054_276, 1_054_277, 1_054_278,
];

#[rustfmt::skip]
const NON_SELECTABLE_IDS: [i32; 20] = [
    65_566, 625, 65_565, 258, 65_770, 65_695, 65_691, 577, 65_609, 1_912, 1_910, 1_911, 65_600, 65_601, 880,
    289, 291, 65_944, 5_695, 65_667,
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
        set_all_visible(&mut arena, id, false);
    }
    for id in NON_SELECTABLE_IDS {
        if let Some(n) = arena.get_mut(id) {
            n.selectable = false;
        }
    }
    for n in &mut arena.nodes {
        if n.kind == RcControlKind::Button {
            n.local_rect.width = n.local_rect.width.max(24.0);
            n.local_rect.height = n.local_rect.height.max(20.0);
        } else if n.kind == RcControlKind::ListBox && n.local_rect.y < 480.0 {
            n.selectable = false;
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
    pub cur_year: i32,
    pub cur_days: i32,
}

impl FieldBarsAndAffects {
    /// Initializes the field HUD bars & affect arena from `vfs`.
    #[must_use]
    pub fn from_vfs(vfs: &AssetVfs, ui_strings: Option<&[[u8; 64]]>) -> Self {
        let (widgets, loaded_rc_bin) = load_field_hud_arena(vfs, ui_strings);
        let mut s = Self {
            widgets,
            loaded_rc_bin,
            ..Self::default()
        };
        (s.pos_xy, s.short_skills, s.cur_year, s.cur_days) = ([2100, 2100], [-1; 20], 26, 100);
        for t in [&mut s.gold_text, &mut s.cargo_gold_text, &mut s.exp_text] {
            t.comma_mode = CommaMode::Plain;
        }
        s
    }

    /// Populates local character state from `MSG_CNFCharacterLogin` ([`EnteredFieldState`]).
    pub fn sync_from_entered(&mut self, e: &EnteredFieldState, boot: &ClientBootstrapData) {
        (self.mob_state.mob, self.mob_state.mob_name) = (e.mob, e.mob_name);
        (self.mob_state.coin, self.mob_state.exp, self.cargo_coin) = (e.coin, e.exp, e.cargo_coin);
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
        self.skill_grids
            .update_belts(&self.short_skills, self.select_short_skill);
        fmt_comma_i64(&mut self.gold_text, i64::from(self.mob_state.coin), 10);
        fmt_comma_i64(&mut self.cargo_gold_text, i64::from(self.cargo_coin), 10);
        fmt_comma_i64(&mut self.exp_text, self.mob_state.exp, 0);
        let lv = i32::from(self.mob_state.mob.current_score.level);
        let (tier, re, fk) = (snap.class_tier, self.mob_state.exp, self.fake_exp);
        let exp = snap.exp_hud.unwrap_or_else(|| compute_exp_hud(lv, tier, re, fk, false));
        self.sync_widgets(&snap, &exp, mhp, mfd);
        self.last_score = Some(snap);
        snap
    }

    #[rustfmt::skip]
    fn sync_widgets(&mut self, s: &HudScoreSnapshot, exp: &ExpHudSnapshot, mhp: (i32, i32), mfd: (i32, i32)) {
        set_pb(&mut self.widgets, ID_HP_BAR, s.clamped_hp, s.max_hp, Some(s.hp_bar_tex));
        for (id, (c, m)) in [(ID_MP_BAR, (s.mp, s.max_mp)), (ID_MOUNT_HP_BAR, mhp), (ID_MOUNT_FEED_BAR, mfd)] { set_pb(&mut self.widgets, id, c, m, None); }
        set_all_visible(&mut self.widgets, 65_636, exp.exp_hold_visible);
        set_all_visible(&mut self.widgets, 66_817, self.cc_macro.panel_visible);
        for (idx, (&cur, &mx)) in exp.bars_cur.iter().zip(&exp.bars_max).enumerate() { set_pb(&mut self.widgets, ID_EXP_BAR_BASE + idx as i32, cur, mx, None); }
        for (id, txt) in [(69_635, self.mob_state.mob_name.as_slice()), (ID_MONEY_TEXT, self.gold_text.text()), (65_689, self.cargo_gold_text.text()), (65_710, self.exp_text.text())] { let _ = self.widgets.set_text_bytes(id, txt); }
        let sc = &self.mob_state.mob.current_score;
        let vals = [s.clamped_hp, s.mp, exp.display_level, sc.str_stat.into(), sc.int_stat.into(), sc.dex_stat.into(), sc.con_stat.into()];
        for (id, v) in [65_614, 65_616, 65_713, 65_715, 65_718, 65_721, 65_724].into_iter().zip(vals) { let _ = self.widgets.set_text_bytes(id, format!("{v}").as_bytes()); }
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

    /// Loads `MSG_UpdateAffect` (`0x03B9`) or `MSG_UpdateScore` affects into [`HudAffectSoA`].
    pub fn apply_affects(&mut self, us: &[u16; 32], st: &[AffectEntry; 32], now_ms: u32) {
        for (idx, (&inc_us, &inc_st)) in us.iter().zip(st).enumerate() {
            if self.st_affect[idx].affect_type != inc_st.affect_type || self.st_affect[idx].time != inc_st.time {
                self.affect_start_ms[idx] = now_ms;
            }
            (self.us_affect[idx], self.st_affect[idx]) = (inc_us, inc_st);
            self.affect_visible[idx] = inc_st.affect_type > 0 && (self.affect_visible[idx] || inc_st.time > 0);
        }
        self.affect_soa.load_from_aos(&self.us_affect, &self.st_affect);
        self.affect_soa.evaluate_soa(self.cur_year, self.cur_days);
    }

    /// Advances expiring buff icon blink timers (`1 < remaining_sec <= 10`) across all 32 slots.
    pub fn step_affect_blinks(&mut self, now_ms: u32) {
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

    /// Emits `.rc.bin` HUD controls, 10-slot belt, `C.C` buttons, and 32-slot blinking affect strip.
    #[rustfmt::skip]
    pub fn emit_draw_primitives(&self, atlas: &UiTextureAtlas, vp_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
        self.widgets.emit_draw_primitives(atlas, out);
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
        let mut avail = 0_usize;
        for (idx, (&st, &vis)) in self.st_affect.iter().zip(&self.affect_visible).enumerate() {
            if (self.affect_soa.active_mask & (1_u32 << idx)) == 0 { continue; }
            let x = 30.0 + ((avail + 1) as f32) * 26.0;
            avail += 1;
            if vis {
                let _ = push_quad_or_box(atlas, self.affect_soa.icon_tex[idx], ScreenRect::new(x, 80.0, 24.0, 24.0), 0xCC22_5588, out);
                let lbl = if self.affect_soa.is_rental[idx] != 0 { format!("{}D", self.affect_soa.rental_free_days[idx]) } else { format!("{}", st.time.saturating_mul(8)) };
                let col = (idx == 0).then_some(self.affect_soa.slot0_food_color).flatten().unwrap_or(0xFFFF_FFFF);
                push_txt(out, ScreenRect::new(x - 4.0, 104.0, 32.0, 14.0), lbl.into_bytes(), col);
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
        face_mesh: 0, speed_up: 0, speed_down: 0, freeze: 0, has_mantua: eq[15].index > 0, mantua_skin0: 0,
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
