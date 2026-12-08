//! Deterministic multi-subsystem benchmark and A/B differential parity runner.
//!
//! Executes the exact 5-pass (`Checksums & Terrain`, `Items & Grids`, `Combat & Skills`,
//! `World, Route & Raycast`, `Strings & Parsers`) deterministic workload as
//! `bench_parity_legacy.cpp`, supporting both:
//! - `scalar = true` (`Stage 2: safe_rust` — scalar checksums, per-tile attribute scan, AoS item table)
//! - `scalar = false` (`Stage 3/4: soa_simd` / `pgo_lto` — `7x256`/`9x256` LUTs, 4-tile span scan, [`crate::item_soa::ItemTableSoA`])

use crate::assets::{ARMIA_HEIGHT_POS, ARMIA_HEIGHT_SIZE, WorkloadAssets};
use crate::checksum::{get_sum, get_sum_scalar, get_sum2, get_sum2_scalar};
use crate::combat::{MsvcrtRng, get_mana_spent, get_skill_damage_by_spell, get_skill_damage_pvp, get_speed};
use crate::combat_mob::{
    get_double_critical, get_max_ability, get_max_ability_soa, get_mob_ability, get_mob_ability_soa,
};
use crate::item_ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
    get_static_item_ability,
};
use crate::item_color::{get_color_count, get_item_color, get_item_color_soa, get_mesh_index, get_mesh_index_soa};
use crate::item_equip::{can_equip, can_equip_recv_res, can_equip_recv_res_soa, can_equip_soa};
use crate::item_grid::{can_cargo, can_cargo_soa, can_carry, can_trade, can_trade_soa};
use crate::item_sanc::{can_refine, get_item_color_effect, get_item_sanc, get_item_sanc_success, get_item_ten_color};
use crate::raycast::{get_hit_position, get_hit_position2};
use crate::route::get_route;
use crate::strings::{c_str_bytes, check_guild_name, check_valid_string, underbar_to_space, wrap_chat_text_into};
use crate::tables::DEFAULT_GUILD_ZONES;
use crate::types::{
    BonusEffect, EquipReq, HeightGridInfo, Item, MAX_CARGO, MAX_CARRY, MAX_ITEMLIST, MAX_SPELL_LIST, MAX_TRADE,
};
use crate::world::{
    apply_attribute, apply_attribute_scalar, check_low_zone, define_skin_mesh_type, get_attr, get_attribute,
    get_distance, get_mount_scale, get_village,
};

const EFFECTS_POOL: [u8; 65] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 26, 27, 28, 42, 43, 44, 45, 46, 47, 48, 50, 53, 54, 59, 60, 61, 62, 63, 66, 67,
    68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 115, 116, 117, 118,
    119, 120, 121, 122, 123, 124, 125, 126, 127,
];

const HOT_ABILITY_TYPES: [i8; 16] = [1, 2, 3, 4, 5, 17, 18, 21, 22, 26, 29, 42, 45, 53, 60, 73];
const ALPHA_BYTES: &[u8; 15] = b"abcqwezAZ09-_ !";

/// Deterministic 32-bit LCG matching `bench_parity_legacy.cpp::Lcg`.
#[derive(Clone, Copy)]
pub struct WorkloadLcg {
    s: u32,
}

impl WorkloadLcg {
    /// Creates a new LCG with `seed`.
    #[inline]
    pub const fn new(seed: u32) -> Self {
        Self { s: seed }
    }

    /// Advances the LCG and returns the upper 24 bits.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.s = self.s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.s >> 8
    }

    /// Returns a deterministic integer in `[lo, hi]`.
    #[inline]
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (hi - lo + 1) as u32;
        lo + (self.next_u32() % span) as i32
    }
}

/// 64-bit FNV-1a digest builder matching `bench_parity_legacy.cpp::Hash`.
#[derive(Clone, Copy)]
pub struct Fnv1a64 {
    /// Current 64-bit digest state.
    pub h: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Creates a new FNV-1a 64-bit hasher with standard offset basis.
    #[inline]
    pub const fn new() -> Self {
        Self {
            h: 1_469_598_103_934_665_603,
        }
    }

    /// Absorbs raw bytes.
    #[inline]
    pub fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.h ^= b as u64;
            self.h = self.h.wrapping_mul(1_099_511_628_211);
        }
    }

    /// Absorbs a little-endian `u64`.
    #[inline]
    pub fn u64_val(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }

    /// Absorbs a little-endian `i64`.
    #[inline]
    pub fn i64_val(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }

    /// Absorbs a little-endian `f32`.
    #[inline]
    pub fn f32_val(&mut self, v: f32) {
        self.bytes(&v.to_le_bytes());
    }
}

fn make_item(r: &mut WorkloadLcg, idx: i16) -> Item {
    let mut effects = [BonusEffect::default(); 3];
    for slot in &mut effects {
        slot.effect = EFFECTS_POOL[r.range(0, (EFFECTS_POOL.len() - 1) as i32) as usize];
        slot.value = r.range(0, 255) as u8;
    }
    Item { index: idx, effects }
}

fn random_item(r: &mut WorkloadLcg, item_indices: &[i16]) -> Item {
    if r.range(0, 9) == 0 {
        make_item(r, 0)
    } else {
        let pick = item_indices[r.range(0, (item_indices.len() - 1) as i32) as usize];
        make_item(r, pick)
    }
}

/// Executes one deterministic workload `seed`, returning its 64-bit FNV-1a digest.
pub fn run_seed(assets: &WorkloadAssets, seed: u32, scalar: bool, work_height: &mut [i8]) -> u64 {
    let mut r = WorkloadLcg::new(0x9E37_79B9 ^ seed.wrapping_mul(0x85EB_CA6B).wrapping_add(17));
    let mut h = Fnv1a64::new();
    let grid = HeightGridInfo {
        pos_x: ARMIA_HEIGHT_POS,
        pos_y: ARMIA_HEIGHT_POS,
        width: ARMIA_HEIGHT_SIZE as i32,
        height: ARMIA_HEIGHT_SIZE as i32,
    };

    // 1. Checksums & Terrain Attribute Pass
    let attr_off = (seed.wrapping_mul(9973) as usize) % (1024 * 1024 - 262_144);
    let attr_slice = &assets.raw_attribute[attr_off..(attr_off + 262_144)];
    if scalar {
        h.i64_val(get_sum_scalar(attr_slice) as i64);
        h.i64_val(get_sum2_scalar(&assets.raw_spell_decoded) as i64);
        work_height.copy_from_slice(&assets.height_window);
        apply_attribute_scalar(&assets.attribute, grid, work_height, ARMIA_HEIGHT_SIZE as i32);
    } else {
        h.i64_val(get_sum(attr_slice) as i64);
        h.i64_val(get_sum2(&assets.raw_spell_decoded) as i64);
        work_height.copy_from_slice(&assets.height_window);
        apply_attribute(&assets.attribute, grid, work_height, ARMIA_HEIGHT_SIZE as i32);
    }
    for &cell in work_height.iter() {
        h.bytes(&[cell as u8]);
    }

    // 2. Item Ability, Sanc, Color, Equip, Carry, Cargo & Trade Pass
    for _ in 0..512 {
        let it = random_item(&mut r, &assets.item_indices);
        h.i64_val(get_item_sanc(&it) as i64);
        h.i64_val(get_item_ten_color(&it) as i64);
        h.i64_val(get_item_color_effect(&it) as i64);
        let col = if scalar {
            get_item_color(&assets.item_list, Some(&it))
        } else {
            get_item_color_soa(&assets.item_soa, Some(&it))
        };
        h.i64_val(col as i64);
        h.i64_val(get_color_count(col) as i64);
        h.i64_val(get_item_sanc_success(&it) as i64);
        h.i64_val(can_refine(&it) as i64);
        if it.index > 0 && (it.index as usize) < MAX_ITEMLIST {
            let mesh = if scalar {
                get_mesh_index(&assets.item_list, it.index)
            } else {
                get_mesh_index_soa(&assets.item_soa, it.index)
            };
            h.i64_val(mesh as i64);
        }
        for &t in &HOT_ABILITY_TYPES {
            if scalar {
                h.i64_val(get_item_ability(&assets.item_list, &it, t) as i64);
                h.i64_val(get_static_item_ability(&assets.item_list, &it, t) as i64);
                h.i64_val(get_bonus_item_ability(&assets.item_list, &it, t) as i64);
                h.i64_val(get_bonus_item_ability_nosanc(&it, t) as i64);
                h.i64_val(get_item_ability_nosanc(&assets.item_list, &it, t) as i64);
            } else {
                h.i64_val(assets.item_soa.get_item_ability(&it, t) as i64);
                h.i64_val(assets.item_soa.get_static_item_ability(&it, t) as i64);
                h.i64_val(assets.item_soa.get_bonus_item_ability(&it, t) as i64);
                h.i64_val(get_bonus_item_ability_nosanc(&it, t) as i64);
                h.i64_val(assets.item_soa.get_item_ability_nosanc(&it, t) as i64);
            }
        }
    }

    let mob_max = (assets.mobs.len() - 1) as i32;
    for _ in 0..64 {
        let mut mob = assets.mobs[r.range(0, mob_max) as usize];
        let it = random_item(&mut r, &assets.item_indices);
        let score = assets.mobs[r.range(0, mob_max) as usize].current_score;
        let pos = r.range(-1, 15);
        let cls = r.range(0, 3);
        let face = r.range(0, 40);
        let soul = r.range(0, 1) != 0;

        let mut req = EquipReq::default();
        if scalar {
            h.i64_val(can_equip(&assets.item_list, &it, &score, pos, cls, &mob.equip, face, soul) as i64);
            h.i64_val(can_equip_recv_res(&assets.item_list, &mut req, &it, &score, pos, cls, &mob.equip, face) as i64);
        } else {
            h.i64_val(can_equip_soa(&assets.item_soa, &it, &score, pos, cls, &mob.equip, face, soul) as i64);
            h.i64_val(
                can_equip_recv_res_soa(&assets.item_soa, &mut req, &it, &score, pos, cls, &mob.equip, face) as i64,
            );
        }
        for flag in [
            req.class_ok,
            req.level_ok,
            req.str_ok,
            req.dex_ok,
            req.int_ok,
            req.con_ok,
        ] {
            h.i64_val(flag as i64);
        }

        if r.range(0, 3) == 0 {
            mob.carry[60].index = 3467;
        }
        if r.range(0, 3) == 0 {
            mob.carry[61].index = 3467;
        }
        let cpos = r.range(0, (MAX_CARRY - 1) as i32);
        h.i64_val(can_carry(&mob.carry, cpos) as i64);

        let mut cargo = [Item::empty(); MAX_CARGO];
        for slot in &mut cargo {
            if r.range(0, 2) != 0 {
                *slot = random_item(&mut r, &assets.item_indices);
            }
        }
        let cdx = r.range(0, 8);
        let cdy = r.range(0, 13);
        let ok_cargo = if scalar {
            can_cargo(&assets.item_list, &it, &cargo, cdx, cdy)
        } else {
            can_cargo_soa(&assets.item_soa, &it, &cargo, cdx, cdy)
        };
        h.i64_val(ok_cargo as i64);

        let mut my_trade = [0i8; MAX_TRADE];
        for slot in &mut my_trade {
            *slot = r.range(0, (MAX_CARRY - 1) as i32) as i8;
        }
        let mut opp = [Item::empty(); MAX_TRADE];
        for slot in &mut opp {
            *slot = random_item(&mut r, &assets.item_indices);
        }
        let mut dest = [Item::empty(); MAX_CARRY];
        let ok_trade = if scalar {
            can_trade(&assets.item_list, &mut dest, &mob.carry, &my_trade, &opp)
        } else {
            can_trade_soa(&assets.item_soa, &mut dest, &mob.carry, &my_trade, &opp)
        };
        h.i64_val(ok_trade as i64);
        for d_it in &dest {
            h.bytes(&d_it.to_le_bytes());
        }
    }

    // 3. Combat & Skill Formulas Pass
    let mut crt_rng = MsvcrtRng::new(10_000u32.wrapping_add(seed));
    for _ in 0..128 {
        let mob = assets.mobs[r.range(0, mob_max) as usize];
        let def = assets.mobs[r.range(0, mob_max) as usize].current_score;
        h.i64_val(get_speed(&mob.current_score) as i64);
        let combat_val = r.range(-5, 30);
        h.i64_val(get_skill_damage_pvp(mob.current_score.damage, def.ac, combat_val, crt_rng.next_rand()) as i64);
        let skill = r.range(0, (MAX_SPELL_LIST - 1) as i32);
        let sm = r.range(0, 100);
        let spec = r.range(0, 255);
        h.i64_val(get_mana_spent(&assets.spells, skill, sm, spec) as i64);
        let weather = r.range(0, 3);
        let wdam = r.range(0, 3000);
        let oface = r.range(0, 40);
        h.i64_val(get_skill_damage_by_spell(&assets.spells, skill, &mob, weather, wdam, oface) as i64);
        for mt in [2i8, 3, 26, 27, 42, 60] {
            if scalar {
                h.i64_val(get_mob_ability(&assets.item_list, &mob, mt) as i64);
                h.i64_val(get_max_ability(&assets.item_list, &mob, mt) as i64);
            } else {
                h.i64_val(get_mob_ability_soa(&assets.item_soa, &mob, mt) as i64);
                h.i64_val(get_max_ability_soa(&assets.item_soa, &mob, mt) as i64);
            }
        }
        let mut sp = r.range(0, 2000) as u16;
        let mut cp = r.range(0, 2000) as u16;
        let mut dc = 0i8;
        let use_sp = r.range(0, 1) != 0;
        let ret_dc = get_double_critical(
            &assets.hit_rate,
            &mob,
            if use_sp { Some(&mut sp) } else { None },
            Some(&mut cp),
            &mut dc,
        );
        h.i64_val(ret_dc as i64);
        h.i64_val(sp as i64);
        h.i64_val(cp as i64);
        h.i64_val(dc as i64);
    }

    // 4. World, Route & Raycast Pass
    work_height.copy_from_slice(&assets.height_window);
    let lo = ARMIA_HEIGHT_POS + 40;
    let hi = ARMIA_HEIGHT_POS + (ARMIA_HEIGHT_SIZE as i32) - 40;
    for _ in 0..256 {
        let sm_cls = r.range(-1, 74);
        h.i64_val(define_skin_mesh_type(sm_cls) as i64);
        let m_type = r.range(0, 40);
        let m_idx = r.range(0, 10);
        h.f32_val(get_mount_scale(m_type, m_idx));
        let (dx1, dy1, dx2, dy2) = (r.range(0, 4095), r.range(0, 4095), r.range(0, 4095), r.range(0, 4095));
        h.i64_val(get_distance(dx1, dy1, dx2, dy2) as i64);
        let (vx, vy) = (r.range(0, 4095), r.range(0, 4095));
        h.i64_val(get_village(&DEFAULT_GUILD_ZONES, vx, vy) as i64);
        let (ax, ay) = (r.range(-10, 4200), r.range(-10, 4200));
        h.i64_val(get_attribute(&assets.attribute, ax, ay) as i64);
        let (gx, gy) = (r.range(-4, 8191), r.range(-4, 8191));
        h.i64_val(get_attr(&assets.attribute, gx, gy) as i64);
        let (lx, ly) = (r.range(0, 4095), r.range(0, 4095));
        h.i64_val(check_low_zone(&assets.attribute, lx, ly).unwrap_or(false) as i64);

        let sx = r.range(lo, hi);
        let sy = r.range(lo, hi);
        let tx = sx + r.range(-30, 30);
        let ty = sy + r.range(-30, 30);
        let mut route = [0u8; 24];
        let (mut rtx, mut rty) = (tx, ty);
        let rdist = r.range(0, 30);
        let rmh = r.range(1, 30);
        h.i64_val(get_route(sx, sy, &mut rtx, &mut rty, &mut route, rdist, grid, work_height, rmh) as i64);
        h.bytes(&route);
        h.i64_val(rtx as i64);
        h.i64_val(rty as i64);

        let (mut htx, mut hty) = (tx, ty);
        let hmh1 = r.range(1, 30);
        get_hit_position(sx, sy, &mut htx, &mut hty, grid, work_height, hmh1);
        h.i64_val(htx as i64);
        h.i64_val(hty as i64);

        let (mut htx2, mut hty2) = (tx, ty);
        let hmh2 = r.range(1, 30);
        get_hit_position2(sx, sy, &mut htx2, &mut hty2, grid, work_height, hmh2);
        h.i64_val(htx2 as i64);
        h.i64_val(hty2 as i64);
    }

    // 5. Strings & Parsers Pass
    for _ in 0..128 {
        let mut s = [0u8; 64];
        let len = r.range(0, 56) as usize;
        for slot in s.iter_mut().take(len) {
            *slot = ALPHA_BYTES[r.range(0, (ALPHA_BYTES.len() - 1) as i32) as usize];
        }
        h.i64_val(check_valid_string(&s) as i64);
        let sub = r.range(0, 1) != 0;
        h.i64_val(check_guild_name(&s, sub) as i64);
        let mut u = s;
        underbar_to_space(&mut u);
        h.bytes(&u);
        let mut lines = [[0u8; 128]; 4];
        let wl = wrap_chat_text_into(&s, 20, &mut lines);
        h.i64_val(wl as i64);
        for line in lines.iter().take(wl) {
            h.bytes(c_str_bytes(line));
        }
    }

    h.h
}
