//! `TargetType 5` `atan2f` cone sweeps, `Skill 29/44` party distance sort, and `SendAreaAttack` cleave.

use tmclient_common::raycast::get_hit_position;
use tmclient_common::types::{HeightGridInfo, SpellEntry};
use tmclient_common::world::get_distance;

use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_CASTLE_ZONE, ENT_DIE, ENT_LARGE_CLASS56, ENT_MERCHANT,
    ENT_PARTY, ENT_SUMMONS,
};
use crate::packets::AttackPacket;

/// Fast AoS vs SoA entity property view for Stage 2 (`--scalar`) vs Stage 3/4 (`SoA`) benchmarking.
#[derive(Clone, Copy)]
pub struct NodeView {
    pub id: u32,
    pub px: f32,
    pub py: f32,
    pub tx: i32,
    pub ty: i32,
    pub class: i32,
    pub head_index: i16,
    pub guild: u16,
    pub mantua: i8,
    pub flags: u16,
    pub in_town: bool,
    pub in_pk: bool,
}

impl NodeView {
    /// Extracts entity `idx` using either SoA parallel planes or AoS fallback + dynamic `attr_map` read.
    #[inline]
    #[must_use]
    pub fn load(arena: &CombatArenaSoA, idx: usize, scalar_mode: bool, attr_map: &[[u8; 1024]; 1024]) -> Self {
        if scalar_mode {
            let e = &arena.aos_fallback[idx];
            let tx = e.pos[0] as i32;
            let ty = e.pos[1] as i32;
            let ax = tx / 4;
            let ay = ty / 4;
            let attr = if (0..1024).contains(&ax) && (0..1024).contains(&ay) {
                attr_map[ay as usize][ax as usize]
            } else {
                0
            };
            Self {
                id: e.id,
                px: e.pos[0],
                py: e.pos[1],
                tx,
                ty,
                class: e.class,
                head_index: e.head_index,
                guild: e.guild,
                mantua: e.mantua,
                flags: e.packed_flags(),
                in_town: (attr & 1) != 0,
                in_pk: (attr & 0x40) != 0,
            }
        } else {
            let attr = arena.attr_cell[idx];
            Self {
                id: arena.ids[idx],
                px: arena.pos_x[idx],
                py: arena.pos_y[idx],
                tx: arena.tile_x[idx],
                ty: arena.tile_y[idx],
                class: i32::from(arena.classes[idx]),
                head_index: arena.head_indices[idx],
                guild: arena.guilds[idx],
                mantua: arena.mantuas[idx],
                flags: arena.flags[idx],
                in_town: (attr & 1) != 0,
                in_pk: (attr & 0x40) != 0,
            }
        }
    }

    #[inline]
    #[must_use]
    pub const fn is_player(&self) -> bool {
        self.id > 0 && self.id < 1000
    }
    #[inline]
    #[must_use]
    pub const fn has(&self, bit: u16) -> bool {
        (self.flags & bit) != 0
    }
}

/// `AutoSkillUse` `TargetType 5` cone sweep (`TMFieldScene_AutoSkill.cpp:474-496, 715-789`).
#[allow(clippy::too_many_arguments)]
pub fn collect_cone_targets_auto(
    arena: &CombatArenaSoA,
    caster: &CasterState,
    scene: &CombatSceneState,
    aim_xz: [f32; 2],
    mastery_special3: i16,
    spell: &SpellEntry,
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    pkt: &mut AttackPacket,
) -> bool {
    if arena.is_empty() {
        return false;
    }
    let my_angle = (aim_xz[0] - caster.pos[0]).atan2(aim_xz[1] - caster.pos[1]);
    let mastery = (i32::from(mastery_special3) / 75).min(3);
    let (x1, y1) = if scene.move_stop.next_x != 0 {
        (scene.move_stop.next_x, scene.move_stop.next_y)
    } else {
        (caster.pos[0] as i32, caster.pos[1] as i32)
    };

    let mut target_idx = 0usize;
    let limit = arena.len().min(1001);
    for i in 0..limit {
        let n = NodeView::load(arena, i, scalar_mode, attr_map);
        if n.id == caster.id {
            continue;
        }
        let mut dist = get_distance(x1, y1, n.tx, n.ty);
        if n.has(ENT_LARGE_CLASS56) {
            dist = (dist - 12).max(0);
        }
        if dist <= mastery + 3 {
            let node_angle = (n.px - caster.pos[0]).atan2(n.py - caster.pos[1]);
            if (node_angle - my_angle).abs() >= core::f32::consts::FRAC_PI_4 {
                let mut dtx = n.tx;
                let mut dty = n.ty;
                get_hit_position(x1, y1, &mut dtx, &mut dty, hgrid, hmap, 8);
                if n.has(ENT_LARGE_CLASS56) {
                    dtx = n.tx;
                    dty = n.ty;
                }
                if dtx != n.tx || dty != n.ty || n.has(ENT_DIE) || (!scene.pk_enabled && n.is_player()) {
                    continue;
                }
                pkt.dam[target_idx].target_id = n.id as u16;
                pkt.dam[target_idx].damage = -1;
                target_idx += 1;
                pkt.target_x = n.tx as u16;
                pkt.target_y = n.ty as u16;
            }
        }
        if spell.max_target <= (target_idx as i32) || target_idx >= 13 {
            break;
        }
    }
    true
}

/// `SkillUse` `TargetType 5` cone sweep (`TMFieldScene_Combat.cpp:623-644, 966-1129`).
#[allow(clippy::too_many_arguments)]
pub fn collect_cone_targets_manual(
    arena: &CombatArenaSoA,
    caster: &CasterState,
    scene: &CombatSceneState,
    aim_xz: [f32; 2],
    mastery_special3: i16,
    spell: &SpellEntry,
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    legacy_compat: bool,
    pkt: &mut AttackPacket,
) -> bool {
    if arena.is_empty() {
        return false;
    }
    let my_angle = (aim_xz[0] - caster.pos[0]).atan2(aim_xz[1] - caster.pos[1]);
    let mastery = (i32::from(mastery_special3) / 75).min(3);
    let (x1, y1) = if scene.move_stop.next_x != 0 {
        (scene.move_stop.next_x, scene.move_stop.next_y)
    } else {
        (caster.pos[0] as i32, caster.pos[1] as i32)
    };
    let aggr = spell.aggressive == 1;

    let mut target_idx = 0usize;
    let limit = arena.len().min(1001);
    for i in 0..limit {
        let n = NodeView::load(arena, i, scalar_mode, attr_map);
        if n.id == caster.id {
            continue;
        }
        let mut dist = get_distance(x1, y1, n.tx, n.ty);
        if n.has(ENT_LARGE_CLASS56) {
            dist = (dist - 12).max(0);
        }
        if dist <= mastery + 3 {
            let node_angle = (n.px - caster.pos[0]).atan2(n.py - caster.pos[1]);
            if (node_angle - my_angle).abs() > core::f32::consts::FRAC_PI_4 {
                let mut dtx = n.tx;
                let mut dty = n.ty;
                get_hit_position(x1, y1, &mut dtx, &mut dty, hgrid, hmap, 8);
                if n.has(ENT_LARGE_CLASS56) {
                    dtx = n.tx;
                    dty = n.ty;
                }
                let blocked = if legacy_compat {
                    dtx != n.tx && dty != n.ty
                } else {
                    dtx != n.tx || dty != n.ty
                };
                if blocked || (!n.in_pk && aggr && n.is_player()) {
                    continue;
                }
                if n.in_pk && aggr {
                    if n.has(ENT_PARTY) {
                        continue;
                    }
                    if !scene.pk_enabled {
                        if n.is_player()
                            && scene.war_guild != n.guild
                            && (!scene.castle_war || (caster.mantua != 0 && n.mantua == caster.mantua))
                        {
                            continue;
                        }
                        if n.has(ENT_SUMMONS)
                            && ((scene.war_guild != n.guild && n.guild != 0) || n.guild == 0)
                            && (!scene.castle_war
                                || (caster.mantua > 0 && n.mantua == caster.mantua && !n.has(ENT_CASTLE_ZONE)))
                        {
                            continue;
                        }
                    }
                    if caster.mantua > 0
                        && n.mantua > 0
                        && caster.mantua == n.mantua
                        && !scene.pk_enabled
                        && (!scene.castle_war || !n.is_player())
                    {
                        continue;
                    }
                    if !scene.pk_enabled && scene.castle_war && !n.has(ENT_CASTLE_ZONE) && n.is_player() {
                        continue;
                    }
                    if n.id == 0 || (n.id >= 1000 && !n.has(ENT_PARTY) && !n.has(ENT_SUMMONS) && n.has(ENT_MERCHANT)) {
                        continue;
                    }
                }
                if n.has(ENT_DIE) {
                    continue;
                }
                pkt.dam[target_idx].target_id = n.id as u16;
                pkt.dam[target_idx].damage = -1;
                target_idx += 1;
                pkt.target_x = n.tx as u16;
                pkt.target_y = n.ty as u16;
            }
        }
        if spell.max_target <= (target_idx as i32) || target_idx >= 13 {
            break;
        }
    }
    true
}

/// Populates `stAttack.Dam` with distance-sorted party members (`Skill 29 / 44`, `964-1038, 1372-1446`).
#[allow(clippy::too_many_arguments)]
pub fn collect_party_targets(
    arena: &CombatArenaSoA,
    party_ids: &[u32],
    caster: &CasterState,
    scene: &CombatSceneState,
    spec_force: i32,
    spell: &SpellEntry,
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    pkt: &mut AttackPacket,
) {
    if !caster.party {
        pkt.dam[0].target_id = caster.id as u16;
        pkt.dam[0].damage = -1;
        return;
    }
    let my_in_pk = caster.is_in_pk_zone(attr_map);
    let (mx, my) = if scene.move_stop.next_x != 0 {
        (scene.move_stop.next_x, scene.move_stop.next_y)
    } else {
        (caster.pos[0] as i32, caster.pos[1] as i32)
    };
    let mut partys = [(0u32, 0i32); 12];
    let mut n_index = 0usize;

    for &pid in party_ids {
        if let Some(aidx) = arena.find_by_id(pid) {
            let n = NodeView::load(arena, aidx, scalar_mode, attr_map);
            if (my_in_pk || !n.in_pk) && n_index < 12 {
                let d = get_distance(mx, my, n.tx, n.ty);
                if d < spec_force + spell.range {
                    partys[n_index] = (pid, d);
                    n_index += 1;
                }
            }
        }
        let count = n_index.min(12);
        for s_idx in 0..count {
            let mut min_idx = s_idx;
            let mut best = partys[s_idx];
            for (j, &cand) in partys.iter().enumerate().take(count).skip(s_idx + 1) {
                if best.1 > cand.1 {
                    best = cand;
                    min_idx = j;
                }
            }
            partys[min_idx] = partys[s_idx];
            partys[s_idx] = best;
        }
        let mut t_i = 0usize;
        n_index = 0;
        while n_index < count && spell.max_target > (t_i as i32) && t_i < 13 {
            pkt.dam[t_i].target_id = partys[n_index].0 as u16;
            pkt.dam[t_i].damage = -1;
            t_i += 1;
            n_index += 1;
        }
    }
}

/// Appends secondary cleave target behind `target_idx` for skills `12, 16, 28` (`SendAreaAttack`).
#[allow(clippy::too_many_arguments)]
pub fn append_send_area_attack(
    arena: &CombatArenaSoA,
    caster: &CasterState,
    scene: &CombatSceneState,
    target_arena_idx: usize,
    skill_idx: u8,
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    legacy_compat: bool,
    pkt: &mut AttackPacket,
    dam_slot: &mut usize,
) {
    if !matches!(skill_idx, 12 | 16 | 28) || arena.is_empty() || *dam_slot >= 13 {
        return;
    }
    let t = NodeView::load(arena, target_arena_idx, scalar_mode, attr_map);
    let dx = (t.tx - (caster.pos[0] as i32)).signum();
    let dy = (t.ty - (caster.pos[1] as i32)).signum();
    let tx = t.tx + dx;
    let ty = t.ty + dy;

    let end = if legacy_compat {
        arena.len().saturating_sub(1)
    } else {
        arena.len()
    };
    for i in 0..end {
        let n = NodeView::load(arena, i, scalar_mode, attr_map);
        if n.id == caster.id || n.id == t.id || n.tx != tx || n.ty != ty {
            continue;
        }
        if n.is_player() {
            if !n.in_pk || !scene.pk_enabled || n.has(ENT_PARTY) {
                continue;
            }
        } else if !scene.pk_enabled && n.has(ENT_SUMMONS) && (!scene.castle_war || !n.has(ENT_CASTLE_ZONE)) {
            continue;
        }
        pkt.dam[*dam_slot].target_id = n.id as u16;
        pkt.dam[*dam_slot].damage = -1;
        *dam_slot += 1;
        break;
    }
}
