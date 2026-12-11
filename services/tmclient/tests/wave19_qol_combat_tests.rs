//! End-to-end integration tests for **Phase 3 — Wave 19 Part C**:
//! - Native `egui 0.36.2` `[F5]` (`0x74`) `QolEguiHub` (64-bit ASCII bloom search, 16B `0x02F0`
//!   teleport, 28B `0x03F1` loot filter + `QolLootFilter.cfg`, 1:1 shared `CcMacroState`, visual/audio);
//! - Headless `EguiWgpuPass` (`egui-wgpu 0.36.2`) GPU font-atlas upload and `rp.forget_lifetime()` pass;
//! - `FieldCombatController` manual melee/AoE skills (`0x039D`/`0x039E`/`0x0367`/`0x036C`/`0x02CB`),
//!   automated `C.C` (`AutoSkill`, leash return, `0x0373` potion, `0x0270` pickup), and `CombatVfxEvent`s.

#![forbid(unsafe_code)]

use tmclient::clock_input::UiInputSnapshot;
use tmclient::entities_render::{ActorId, FieldActorsArena, FieldPacketCtx, GroundDropVisual};
use tmclient::gpu::GpuContext;
use tmclient::hud::{
    combat_cc::{CombatStepEnv, CombatVfxEvent, FieldCombatController, OPCODE_GET_ITEM, OPCODE_USE_ITEM},
    egui_gpu::EguiWgpuPass,
    qol_egui::{QolEguiHub, QolTab, QolVisualAudioSettings, VK_F5},
};
use tmclient::scenes::{EnteredFieldState, copy_cstr_fixed, new_wire_pkt};
use tmclient_combat::packets::{
    AttackPacket, DamEntry, OPCODE_ACTION, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO, OPCODE_MOVESTOP,
};
use tmclient_common::{effects::EF_RANGE, item_soa::ItemTableSoA, types::*};
use tmclient_entities::anisound_table::{AniSoundTable, MAX_ANI_MOTION};
use tmclient_gameplay::qol_catalog::{
    DESTINATIONS, LOOT_GRADE_D, LOOT_GRADE_E, LOOT_GRADE_F, LOOT_QUALITY_ARCANE, LOOT_QUALITY_LEGEND,
    MSG_QOL_LOOT_FILTER_OPCODE, MSG_QOL_TELEPORT_OPCODE,
};
use tmclient_gameplay::qol_engine::{PlayerSnapshot, build_loot_filter_packet};
use tmclient_gameplay::qol_format::format_uint_with_dots;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use tmclient_ui::cc_macro::CcMacroState;

fn pkt_op(pkt: &[u8]) -> u16 {
    u16::from_le_bytes([pkt[4], pkt[5]])
}

struct CombatFixture {
    ani: AniSoundTable,
    items: Vec<ItemListEntry>,
    look_soa: SceneItemLookSoA,
    item_soa: ItemTableSoA,
    spells: Vec<SpellEntry>,
    hgrid: HeightGridInfo,
    hbuf: Vec<i8>,
}

#[rustfmt::skip]
impl CombatFixture {
    fn new() -> Self {
        let mut txt = String::from("Human0 0\n");
        (0..MAX_ANI_MOTION).for_each(|m| txt.push_str(&format!("M{m} 10 24 11 24 12 24 13 24 {}\n", 100 + m)));
        let ani = AniSoundTable::parse_bytes(txt.as_bytes()).expect("valid AniSound fixture").0;
        let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
        items[100].effects[0] = StaticEffect { effect: i16::from(EF_RANGE), value: 2 };
        items[400].name = copy_cstr_fixed(b"Pocao Cura");
        let (look_soa, item_soa) = (SceneItemLookSoA::from_aos(&items), ItemTableSoA::from_aos(&items));
        let mut spells = vec![SpellEntry::default(); 248];
        spells[25] = SpellEntry { target_type: 1, mana_spent: 10, delay: 1, range: 6, max_target: 13, aggressive: 1, ..Default::default() };
        spells[26] = SpellEntry { target_type: 5, mana_spent: 15, delay: 1, range: 6, max_target: 13, aggressive: 1, ..Default::default() };
        spells[27] = SpellEntry { target_type: 3, mana_spent: 18, delay: 1, range: 6, max_target: 13, aggressive: 1, ..Default::default() };
        let hgrid = HeightGridInfo { pos_x: 2050, pos_y: 2050, width: 128, height: 128 };
        Self { ani, items, look_soa, item_soa, spells, hgrid, hbuf: vec![0_i8; 128 * 128] }
    }

    fn pkt_ctx(&self) -> FieldPacketCtx<'_> {
        FieldPacketCtx { look: LookTableView::Soa(&self.look_soa, &self.item_soa), ani: &self.ani, grid: self.hgrid, height_buf: &self.hbuf, now_ms: 1_000, ground_h: 0.0 }
    }

    fn env<'a>(&'a self, actors: &'a FieldActorsArena, drops: &'a [GroundDropVisual], mob: &'a Mob, t: u32, hov: Option<ActorId>, aim: [f32; 2]) -> CombatStepEnv<'a> {
        CombatStepEnv { actors, drops, hovered_actor: hov, hovered_drop_id: None, aim_xz: aim, server_time_ms: t, mob, items: &self.items, item_soa: Some(&self.item_soa), spells: &self.spells, height_grid: self.hgrid, height_buf: &self.hbuf }
    }
}

#[rustfmt::skip]
fn spawn_local(arena: &mut FieldActorsArena, class: u8, [wx, wy]: [i16; 2], hp: i32, ctx: &FieldPacketCtx<'_>) -> Mob {
    let mut sc = Score::default();
    (sc.level, sc.hp, sc.max_hp, sc.mp, sc.max_mp, sc.attack_run) = (250, hp, 1_000, 800, 1_000, 0x35);
    let mut mob = Mob::default();
    (mob.class, mob.current_score, mob.learned_skill, mob.equip[6].index, mob.carry[0].index) = (class, sc, [0x3FFF_FFFF, 0xFFFF_FFFF], 100, 400);
    let st = EnteredFieldState {
        account_name: copy_cstr_fixed(b"QOL19"), secret_code: [0; 16], client_id: 12, slot: 0, world_x: wx, world_y: wy,
        weather: 0, short_skill: [u8::MAX; 20], mob_name: copy_cstr_fixed(b"Arcanista"), coin: 250_000, exp: 5_000_000,
        guild: 0, mob, cargo: Vec::new(), cargo_coin: 0, ..EnteredFieldState::default()
    };
    arena.spawn_from_entered_field(&st, ctx);
    if let Some(local) = arena.get_mut(ActorId(12)) { local.class_id = i32::from(class); }
    mob
}

#[rustfmt::skip]
fn spawn_monster(arena: &mut FieldActorsArena, id: u16, [x, y]: [i16; 2], merchant: u8, ctx: &FieldPacketCtx<'_>) {
    let mut pkt = new_wire_pkt(232, OPCODE_CREATE_MOB, id, 1_000);
    pkt[12..18].copy_from_slice(&[x.to_le_bytes(), y.to_le_bytes(), id.to_le_bytes()].concat());
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(b"OrcGuerreiro"));
    pkt[136..138].copy_from_slice(&120_i16.to_le_bytes());
    pkt[148] = merchant;
    pkt[152..156].copy_from_slice(&5_000_i32.to_le_bytes());
    pkt[160..164].copy_from_slice(&5_000_i32.to_le_bytes());
    assert!(arena.on_packet(&pkt, ctx));
}

#[test]
#[rustfmt::skip]
fn qol_f5_toggle_bloom_search_and_16b_teleport_packet() {
    let (mut hub, mut cc, mut va) = (QolEguiHub::new(), CcMacroState::default(), QolVisualAudioSettings::default());
    let player_low = PlayerSnapshot { char_id: 12, hp: 500, raw_level: 0, equip0_index: 1 };
    let player_high = PlayerSnapshot { char_id: 12, hp: 900, raw_level: 399, equip0_index: 7 };

    let closed = hub.step_frame(&UiInputSnapshot::default(), [1024, 768], 1_000, &player_high, (2100, 2100), &mut cc, &mut va);
    assert!(!hub.is_visible() && !hub.wants_pointer_input() && !closed.primitives.is_empty());

    let f5 = UiInputSnapshot { cursor_x: 240, cursor_y: 180, keys_pressed: vec![VK_F5], ..Default::default() };
    let open_out = hub.step_frame(&f5, [1024, 768], 1_100, &player_high, (2100, 2100), &mut cc, &mut va);
    assert!(hub.is_visible() && !open_out.primitives.is_empty() && !open_out.textures_delta.set.is_empty() && hub.wants_pointer_input());

    hub.engine.category_filter = -1;
    let mut rows = [(0_u16, 0_u8); 28];
    assert_eq!(hub.engine.filter_and_select_into(None, Some(&hub.catalog_soa), &mut rows), 28);

    hub.engine.set_search("armia");
    let armia_n = hub.engine.filter_and_select_into(None, Some(&hub.catalog_soa), &mut rows);
    assert!(armia_n >= 1 && rows[0].0 == 1);
    let _ = hub.step_frame(&UiInputSnapshot::default(), [1024, 768], 1_200, &player_high, (2100, 2100), &mut cc, &mut va);

    hub.engine.set_search("kefra");
    let kefra_n = hub.engine.filter_and_select_into(None, Some(&hub.catalog_soa), &mut rows);
    assert!(kefra_n >= 1);
    let kefra_dest = hub.catalog_soa.destination_by_id(rows[0].0).expect("Kefra destination");
    assert!(kefra_dest.name.to_ascii_lowercase().contains("kefra"));
    let gated = DESTINATIONS.iter().find(|d| d.min_level > 10).expect("level-gated destination");
    assert!(!hub.engine.can_teleport_to(Some(gated), &player_low, 20_000).allowed);
    assert!(hub.engine.can_teleport_to(Some(gated), &player_high, 20_000).allowed);

    assert!(hub.engine.can_teleport_to_id(1, &player_high, 20_000).allowed);
    let pkt16 = hub.engine.try_teleport_id(1, &player_high, 20_000, Some(&hub.catalog_soa)).expect("16B teleport");
    assert_eq!((pkt16.len(), u16::from_le_bytes([pkt16[0], pkt16[1]]), pkt_op(&pkt16)), (16, 16, MSG_QOL_TELEPORT_OPCODE));
    assert_eq!((u16::from_le_bytes([pkt16[6], pkt16[7]]), u16::from_le_bytes([pkt16[12], pkt16[13]])), (12, 1));
    assert!(!hub.is_visible() && hub.engine.can_teleport_to_id(1, &player_high, 21_000).cooldown_permille > 0);

    let _ = hub.step_frame(&f5, [1024, 768], 26_000, &player_high, (2100, 2100), &mut cc, &mut va);
    assert!(hub.is_visible());
    let _ = hub.step_frame(&f5, [1024, 768], 26_100, &player_high, (2100, 2100), &mut cc, &mut va);
    assert!(!hub.is_visible());
}

#[test]
#[rustfmt::skip]
fn qol_loot_filter_tab_28b_packet_cfg_and_inbound_sync() {
    let mut hub = QolEguiHub::with_loot_config(Some("enabled=1\ncategory_mask=31\ngrade_mask=56\nquality_mask=12\n"));
    let (mut cc, mut va) = (CcMacroState::default(), QolVisualAudioSettings::default());
    let player = PlayerSnapshot { char_id: 77, hp: 800, raw_level: 200, equip0_index: 1 };
    hub.set_visible(true);
    hub.active_tab = QolTab::LootFilter;

    let out = hub.step_frame(&UiInputSnapshot::default(), [1024, 768], 2_000, &player, (2100, 2100), &mut cc, &mut va);
    assert!(!out.primitives.is_empty() && out.outbound_packets.len() == 1);
    let pkt28 = &out.outbound_packets[0];
    assert_eq!((pkt28.len(), pkt_op(pkt28), pkt28[12]), (28, MSG_QOL_LOOT_FILTER_OPCODE, 1));
    assert_eq!((pkt28[13], pkt28[14]), (LOOT_GRADE_D | LOOT_GRADE_E | LOOT_GRADE_F, LOOT_QUALITY_ARCANE | LOOT_QUALITY_LEGEND));

    let reloaded_cfg = hub.engine.serialize_config_str();
    let mut reloaded = QolEguiHub::with_loot_config(Some(&reloaded_cfg));
    assert!(reloaded.engine.loot_enabled && reloaded.engine.loot_grade_mask == hub.engine.loot_grade_mask);

    let mut inbound = build_loot_filter_packet(77, true, 0x1F, LOOT_GRADE_F, LOOT_QUALITY_LEGEND, 0).expect("28B");
    inbound[20..24].copy_from_slice(&1_234_u32.to_le_bytes());
    inbound[24..28].copy_from_slice(&9_876_543_u32.to_le_bytes());
    assert!(reloaded.on_packet(&inbound));
    assert_eq!((reloaded.engine.loot_sold_count, format_uint_with_dots(reloaded.engine.loot_gold_earned).as_str()), (1_234, "9.876.543"));
}

#[test]
#[rustfmt::skip]
fn qol_cc_tab3_bidirectional_1_to_1_sync_and_tab4_visual_options() {
    let mut hub = QolEguiHub::new();
    let (mut cc, mut va) = (CcMacroState::default(), QolVisualAudioSettings { in_dungeon: true, ..Default::default() });
    let player = PlayerSnapshot { char_id: 12, hp: 900, raw_level: 250, equip0_index: 1 };
    hub.set_visible(true);
    hub.active_tab = QolTab::CombatControl;

    let _ = cc.set_game_auto(2, Some((2112, 2098)), false);
    let _ = cc.set_position_mode(1, Some((2112, 2098)), true);
    assert_eq!((cc.game_auto, cc.position_mode, cc.anchor_x, cc.anchor_y), (2, 1, 2112, 2098));
    assert_eq!(cc.main_button_visual(), (456, 227));

    let out_cc = hub.step_frame(&UiInputSnapshot::default(), [1024, 768], 3_000, &player, (2112, 2098), &mut cc, &mut va);
    assert!(!out_cc.primitives.is_empty());

    let sync = cc.set_hp_threshold(70, b"Auto HP OFF", b"Auto HP %d%%");
    assert_eq!((cc.hp_threshold, sync.main_btn_tex), (70, 456));
    cc.potion_mode = 3;
    cc.set_skill_belt_page(1);
    assert_eq!((cc.potion_button_tex(), cc.skill_belt_page), (466, 1));

    hub.active_tab = QolTab::VisualOptions;
    (va.roof_fade_opacity, va.sfx_volume, va.bgm_muted) = (0.45, 0.75, true);
    let out_va = hub.step_frame(&UiInputSnapshot::default(), [1024, 768], 3_100, &player, (2112, 2098), &mut cc, &mut va);
    assert!(!out_va.primitives.is_empty());
}

#[test]
#[rustfmt::skip]
fn egui_wgpu_pass_renders_f5_hub_headless() {
    let (mut hub, mut cc, mut va) = (QolEguiHub::new(), CcMacroState::default(), QolVisualAudioSettings::default());
    let player = PlayerSnapshot { char_id: 12, hp: 900, raw_level: 250, equip0_index: 1 };
    let f1 = hub.step_frame(&UiInputSnapshot { keys_pressed: vec![VK_F5], ..Default::default() }, [800, 600], 1_000, &player, (2100, 2100), &mut cc, &mut va);
    assert!(!f1.primitives.is_empty());

    let Some(gpu) = GpuContext::new_headless_if_available() else { return };
    let mut pass = EguiWgpuPass::for_context(&gpu);
    assert!(pass.submit_headless_frame(&gpu, Some(wgpu::Color::BLACK), &f1.primitives, &f1.textures_delta, f1.pixels_per_point));
    assert!(pass.total_textures_uploaded() >= 1 && pass.last_primitive_count() == f1.primitives.len());

    hub.active_tab = QolTab::CombatControl;
    let f2 = hub.step_frame(&UiInputSnapshot::default(), [800, 600], 1_050, &player, (2100, 2100), &mut cc, &mut va);
    assert!(pass.submit_headless_frame(&gpu, None, &f2.primitives, &f2.textures_delta, f2.pixels_per_point));
    assert!(pass.last_primitive_count() > 0);
}

#[test]
#[rustfmt::skip]
fn field_combat_manual_melee_movestop_aoe_skills_and_vfx() {
    let fx = CombatFixture::new();
    let pctx = fx.pkt_ctx();
    let mut actors = FieldActorsArena::with_capacity(8);
    let mob = spawn_local(&mut actors, 1, [2100, 2100], 950, &pctx);
    for (id, xy) in [(1001, [2101, 2100]), (1002, [2102, 2100]), (1003, [2108, 2100])] {
        spawn_monster(&mut actors, id, xy, 0, &pctx);
    }
    if let Some(local) = actors.get_mut(ActorId(12)) {
        (local.move_state.max_route_index, local.move_state.progress_rate) = (3, 0.4);
    }

    let mut ctl = FieldCombatController::new();
    ctl.set_belt_skill(0, 26); // Cone AoE (`TargetType 5`)
    ctl.set_belt_skill(1, 27); // Grid AoE (`TargetType 3`)

    assert_eq!(ctl.manual_melee_attack(Some(ActorId(1001)), &fx.env(&actors, &[], &mob, 2_000, None, [2101.5, 2100.5])), 1);
    let pkts = ctl.drain_outbound_packets();
    assert!(pkts.iter().any(|p| p.len() == 36 && pkt_op(p) == OPCODE_MOVESTOP));
    assert!(pkts.iter().any(|p| p.len() == 72 && pkt_op(p) == OPCODE_ATTACK_ONE));
    assert!(ctl.drain_vfx_events().iter().any(|e| matches!(e, CombatVfxEvent::MeleeSwing { target_id: 1001, .. })));

    if let Some(local) = actors.get_mut(ActorId(12)) { local.move_state.max_route_index = 0; }
    let _ = ctl.manual_melee_attack(Some(ActorId(1003)), &fx.env(&actors, &[], &mob, 3_500, None, [2108.5, 2100.5]));
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 52 && pkt_op(p) == OPCODE_ACTION));

    let mut cc = CcMacroState::default();
    let f1 = UiInputSnapshot { keys_pressed: vec![0x70], ..Default::default() };
    ctl.step_tick(&f1, &mut cc, &fx.env(&actors, &[], &mob, 5_000, Some(ActorId(1001)), [2099.0, 2100.5]));
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 168 && pkt_op(p) == OPCODE_ATTACK_MULTI));
    assert!(ctl.drain_vfx_events().iter().any(|e| matches!(e, CombatVfxEvent::SkillCast { skill_index: 26, .. })));

    assert_eq!(ctl.manual_skill_cast(1, Some(ActorId(1001)), &fx.env(&actors, &[], &mob, 7_000, None, [2101.5, 2100.5])), 1);
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 168 && pkt_op(p) == OPCODE_ATTACK_MULTI));
    assert!(ctl.drain_vfx_events().iter().any(|e| matches!(e, CombatVfxEvent::SkillCast { skill_index: 27, .. })));

    let mut ht_actors = FieldActorsArena::with_capacity(4);
    let ht_mob = spawn_local(&mut ht_actors, 3, [2100, 2100], 950, &pctx);
    for (id, xy) in [(1001, [2101, 2100]), (1002, [2102, 2100])] { spawn_monster(&mut ht_actors, id, xy, 0, &pctx); }
    let _ = ctl.manual_melee_attack(Some(ActorId(1001)), &fx.env(&ht_actors, &[], &ht_mob, 9_000, None, [2101.5, 2100.5]));
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 80 && pkt_op(p) == OPCODE_ATTACK_TWO));
    let _ = ctl.drain_vfx_events();

    let mut atk = AttackPacket::new(OPCODE_ATTACK_MULTI, 12, 2100, 2100, 27);
    atk.double_critical = 2;
    (atk.dam[0], atk.dam[1]) = (DamEntry { target_id: 1001, damage: 1_450 }, DamEntry { target_id: 1002, damage: 1_320 });
    assert!(ctl.on_inbound_packet(&atk.to_wire_bytes(168), &actors));
    let vfx = ctl.drain_vfx_events();
    assert!(vfx.iter().any(|e| matches!(e, CombatVfxEvent::SkillCast { skill_index: 27, .. })));
    assert_eq!(vfx.iter().filter(|e| matches!(e, CombatVfxEvent::DamagePop { is_critical: true, .. })).count(), 2);
}

#[test]
#[rustfmt::skip]
fn field_combat_cc_autoskill_leash_potions_and_loot_pickup() {
    let fx = CombatFixture::new();
    let pctx = fx.pkt_ctx();
    let mut actors = FieldActorsArena::with_capacity(8);
    let mut mob = spawn_local(&mut actors, 1, [2100, 2100], 300, &pctx);
    spawn_monster(&mut actors, 1001, [2102, 2100], 0, &pctx);
    spawn_monster(&mut actors, 1002, [2101, 2100], 1, &pctx); // merchant NPC ignored by `C.C`

    let mut ctl = FieldCombatController::new();
    ctl.set_belt_skill(5, 25);
    ctl.set_belt_skill(6, 27);
    ctl.scene.select_short_skill = 5;

    let mut cc = CcMacroState::default();
    let _ = cc.set_game_auto(2, Some((2096, 2100)), false);
    let _ = cc.set_position_mode(1, Some((2096, 2100)), true);

    let drops = [GroundDropVisual {
        item_id: 10_005, item: Item { index: 412, effects: [BonusEffect::default(); 3] },
        grid_xy: [2100, 2101], world_pos: [2100.5, 0.0, 2101.5], ..Default::default()
    }];

    ctl.step_tick(&UiInputSnapshot::default(), &mut cc, &fx.env(&actors, &drops, &mob, 2_000, None, [2100.5, 2100.5]));
    let pot_pkts = ctl.drain_outbound_packets();
    assert_eq!((pot_pkts.len(), pot_pkts[0].len(), pkt_op(&pot_pkts[0])), (1, 36, OPCODE_USE_ITEM));

    mob.current_score.hp = 950;
    ctl.step_tick(&UiInputSnapshot::default(), &mut cc, &fx.env(&actors, &drops, &mob, 3_500, None, [2100.5, 2100.5]));
    assert_eq!((ctl.auto_target_id, ctl.scene.select_short_skill), (1001, 6));
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 168 && pkt_op(p) == OPCODE_ATTACK_MULTI));
    assert!(ctl.drain_vfx_events().iter().any(|e| matches!(e, CombatVfxEvent::SkillCast { skill_index: 25, .. })));

    actors.remove_actor(ActorId(1001));
    ctl.step_tick(&UiInputSnapshot::default(), &mut cc, &fx.env(&actors, &drops, &mob, 5_000, None, [2100.5, 2100.5]));
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 28 && pkt_op(p) == OPCODE_GET_ITEM));

    ctl.step_tick(&UiInputSnapshot::default(), &mut cc, &fx.env(&actors, &[], &mob, 6_500, None, [2100.5, 2100.5]));
    assert!(ctl.drain_outbound_packets().iter().any(|p| p.len() == 52 && pkt_op(p) == OPCODE_ACTION));
}
