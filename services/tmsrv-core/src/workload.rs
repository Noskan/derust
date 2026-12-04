//! Deterministic benchmark and differential parity workloads (`safe_rust` & `soa_simd`).

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Score;

use crate::combat::batch::CombatLaneBatch;
use crate::combat::skill_damage::get_skill_damage;
use crate::combat::{
    get_accuracy_rate, get_damage, get_damage_rate, get_double_critical, get_hit_rate, get_mana_spent,
    get_skill_damage_raw, get_speed,
};
use crate::metrics::handlers::tm_handler_name;
use crate::metrics::messages::tm_message_name;
use crate::metrics::outcomes::tm_message_is_refusal;
use crate::metrics::rejects::TmRejects;
use crate::netguard::RateLimit;
use crate::strings::{
    EnglishTable, check_hangul, check_valid_string, get_sum, get_sum2, space_to_underbar, underbar_to_space,
};
use crate::tables::spell::SpellTable;
use crate::tables::{HitRateTable, MAX_SKILLINDEX, MAX_SPELL_LIST, NAME_LENGTH};
use crate::world::terrain::{AttributeMap, HeightMap};
use crate::world::{get_arena, get_distance, get_guild_zone, get_sub_guild, get_village};

const HANDLED_OPCODES: [u16; 9] = [0x020D, 0x0213, 0x036C, 0x0367, 0x0373, 0x0379, 0x037A, 0x03A6, 0x0383];
const INST_TYPES: [i32; 9] = [0, 1, 2, 3, 4, 5, 6, 11, 12];

struct Lcg(u32);

impl Lcg {
    #[inline]
    fn new(seed: u32) -> Self {
        Self(seed)
    }

    #[inline]
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    #[inline]
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % ((hi - lo + 1) as u32)) as i32
    }
}

struct Hash64(u64);

impl Hash64 {
    #[inline]
    fn new() -> Self {
        Self(14_695_981_039_346_656_037)
    }

    #[inline]
    fn byte(&mut self, b: u8) {
        self.0 = (self.0 ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
    }

    #[inline]
    fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }

    #[inline]
    fn bytes(&mut self, slice: &[u8]) {
        for &b in slice {
            self.byte(b);
        }
    }
}

#[inline]
fn fmt_prefixed<'a>(buf: &'a mut [u8], prefix: &[u8], n: usize) -> &'a [u8] {
    let plen = prefix.len();
    buf[..plen].copy_from_slice(prefix);
    let mut pos = plen;
    if n >= 10 {
        buf[pos] = b'0' + ((n / 10) as u8);
        pos += 1;
    }
    buf[pos] = b'0' + ((n % 10) as u8);
    pos += 1;
    buf[pos] = 0;
    &buf[..pos]
}

fn fill_seed_tables(seed: u32, spells: &mut SpellTable, english: &mut EnglishTable) {
    let mut r = Lcg::new(seed.wrapping_mul(7919).wrapping_add(1));
    for sp in spells.as_mut_slice().iter_mut().take(MAX_SPELL_LIST) {
        sp.skill_point = r.range(1, 50);
        sp.target_type = r.range(0, 4);
        sp.mana_spent = r.range(5, 200);
        sp.delay = r.range(1, 20);
        sp.range = r.range(1, 10);
        sp.instance_type = INST_TYPES[r.range(0, 8) as usize];
        sp.instance_value = r.range(10, 400);
        sp.affect_value = r.range(5, 120);
        sp.affect_time = r.range(1, 100);
    }
    let (mut kbuf, mut dbuf, mut ebuf) = ([0u8; 16], [0u8; 16], [0u8; 16]);
    for i in 0..32usize {
        let kn = fmt_prefixed(&mut kbuf, b"MobKor_", i);
        let dn = fmt_prefixed(&mut dbuf, b"Desc_", i);
        let en = fmt_prefixed(&mut ebuf, b"MobEng_", i);
        english.set(i, kn, dn, en);
    }
}

fn fill_terrain(r: &mut Lcg, height: &mut HeightMap, attr: &mut AttributeMap) {
    for cell in height.cells_mut().iter_mut() {
        *cell = r.range(0, 24) as i8;
    }
    for cy in 512..576usize {
        for cx in 512..576usize {
            attr.set_cell(cx, cy, if r.range(0, 19) == 0 { 2 } else { 0 });
        }
    }
    height.apply_attribute(attr, 256);
}

#[inline]
fn sample_combat_actor(r: &mut Lcg, mob: &mut Mob, def: &mut Score) -> i32 {
    mob.class = r.range(0, 3) as u8;
    mob.magic = r.range(0, 150) as u8;
    mob.critical = r.range(0, 255) as u8;
    mob.learned_skill[0] = r.next();
    mob.current_score.level = r.range(1, 400) as i16;
    mob.current_score.ac = r.range(0, 4000);
    mob.current_score.damage = r.range(10, 4500);
    mob.current_score.attack_run = r.range(0, 255) as u8;
    mob.current_score.str_stat = r.range(10, 3000) as i16;
    mob.current_score.int_stat = r.range(10, 3000) as i16;
    mob.current_score.dex_stat = r.range(1, 3000) as i16;
    for slot in &mut mob.current_score.special {
        *slot = r.range(0, 255) as i16;
    }
    def.level = r.range(1, 400) as i16;
    def.ac = r.range(0, 3500);
    def.dex_stat = r.range(1, 3000) as i16;
    r.range(0, 30)
}

#[inline]
fn step_terrain(r: &mut Lcg, h: &mut Hash64, height: &HeightMap) {
    for _ in 0..4 {
        let sx = r.range(2056, 2295);
        let sy = r.range(2056, 2295);
        let mut tx = (sx + r.range(-18, 18)).clamp(2049, 2302);
        let mut ty = (sy + r.range(-18, 18)).clamp(2049, 2302);
        let (ok, route) = height.compute_route(sx, sy, &mut tx, &mut ty, 20, 6);
        h.i64(i64::from(ok));
        h.i64(i64::from(tx));
        h.i64(i64::from(ty));
        h.bytes(&route);
    }
}

#[inline]
fn step_world_strings(r: &mut Lcg, h: &mut Hash64, english: &EnglishTable, use_soa: bool) {
    let mut sbuf = [0u8; NAME_LENGTH];
    for _ in 0..4 {
        let x = r.range(1000, 4095);
        let y = r.range(1500, 3500);
        h.i64(i64::from(get_village(x, y)));
        h.i64(i64::from(get_arena(x, y)));
        h.i64(i64::from(get_guild_zone(x, y)));
        let gx = x + r.range(-20, 20);
        let gy = y + r.range(-20, 20);
        h.i64(i64::from(get_distance(x, y, gx, gy)));
        h.i64(i64::from(get_sub_guild(r.range(0, 12))));

        sbuf.fill(0);
        let tag = r.range(0, 40) as usize;
        fmt_prefixed(&mut sbuf, b"MobKor_", tag);
        let matched = if use_soa {
            english.translate_in_place_soa(&mut sbuf)
        } else {
            english.translate_in_place(&mut sbuf)
        };
        h.i64(i64::from(matched));
        h.bytes(&sbuf[..12]);
        h.i64(i64::from(check_valid_string(&sbuf)));
        space_to_underbar(&mut sbuf);
        underbar_to_space(&mut sbuf);
        h.i64(i64::from(get_sum(&sbuf[..12])));
        h.i64(i64::from(get_sum2(&sbuf[..12])));
        h.i64(i64::from(check_hangul(r.range(0, 65535) as u16)));
    }
}

#[inline]
fn step_rate_rejects(op: usize, r: &mut Lcg, h: &mut Hash64, rl: &mut RateLimit, rej: &mut TmRejects) {
    let ip = 0x0A00_0001u32.wrapping_add(r.range(0, 15) as u32);
    let now = 0xFFFF_FF00u32.wrapping_add((op as u32).wrapping_mul(150));
    h.i64(i64::from(rl.allow(ip, now)));

    let opc = HANDLED_OPCODES[op % 9];
    h.byte(tm_handler_name(opc).map_or(0, |s| s.as_bytes()[0]));
    let msg_id = 1 + (op as i32 % 537);
    h.byte(tm_message_name(msg_id).map_or(0, |s| s.as_bytes()[0]));
    h.byte(u8::from(tm_message_is_refusal(msg_id)));

    let mut mbuf = [0u8; 16];
    let m_slice = fmt_prefixed(&mut mbuf, b"m_", op % 40);
    let m_str = std::str::from_utf8(m_slice).unwrap_or("m_0");
    rej.record_motivo(opc, m_str);
}

fn finish_seed(rej: &TmRejects, prom: &mut String, h: &mut Hash64) -> u64 {
    rej.render_into(prom);
    h.i64(prom.len() as i64);
    if !prom.is_empty() {
        h.bytes(prom.as_bytes());
    }
    h.0
}

fn collect_seeds(seeds: u32, mut f: impl FnMut(u32) -> u64) -> (Vec<u64>, u64) {
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined: u64 = 14_695_981_039_346_656_037;
    for s in 0..seeds {
        let d = f(s);
        combined ^= d;
        combined = combined.wrapping_mul(1_099_511_628_211);
        digests.push(d);
    }
    (digests, combined)
}

fn run_seed_scalar(seed: u32, ops: usize, hit_rates: &HitRateTable) -> u64 {
    let mut h = Hash64::new();
    let mut r = Lcg::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
    let mut rng = W2Rng::new(seed.wrapping_mul(7919).wrapping_add(1));
    let mut spells = SpellTable::default();
    let mut english = EnglishTable::new();
    fill_seed_tables(seed, &mut spells, &mut english);
    let mut height = HeightMap::new(2048, 2048, 256, 256);
    let mut attr = AttributeMap::new();
    fill_terrain(&mut r, &mut height, &mut attr);
    let (mut rl, mut rej) = (RateLimit::new(10, 10_000), TmRejects::new());
    let (mut mob, mut def) = (Mob::default(), Score::default());

    for op in 0..ops {
        step_terrain(&mut r, &mut h, &height);
        for _ in 0..6 {
            let combat = sample_combat_actor(&mut r, &mut mob, &mut def);
            let sc = &mob.current_score;
            for v in [
                get_damage(sc.damage, def.ac, combat, &mut rng),
                get_skill_damage_raw(sc.damage, def.ac, combat, &mut rng),
                get_hit_rate(sc, &def),
                get_accuracy_rate(sc),
                get_speed(sc),
            ] {
                h.i64(i64::from(v));
            }
            let skill = r.range(0, (MAX_SKILLINDEX - 1) as i32);
            let (save_mana, spec_arg) = (r.range(0, 99), r.range(0, 255));
            h.i64(i64::from(get_mana_spent(&spells, skill, save_mana, spec_arg)));
            h.i64(i64::from(get_damage_rate(&mob.current_score, skill)));
            let (f1, f2) = (if r.range(0, 1) != 0 { 6 } else { 1 }, r.range(0, 3) * 10);
            let (weather, wdam) = (r.range(0, 2), r.range(10, 2500));
            h.i64(i64::from(get_skill_damage(
                &spells,
                skill,
                &mob,
                weather,
                wdam,
                f1 + f2,
            )));
            let (mut sp, mut cp) = (r.range(0, 1050) as u16, r.range(0, 1050) as u16);
            let (ok, dc0) = get_double_critical(&mob, hit_rates, Some(&mut sp), &mut cp);
            h.i64(i64::from(ok));
            h.i64(i64::from(sp));
            h.i64(i64::from(cp));
            h.byte(dc0);
        }
        step_world_strings(&mut r, &mut h, &english, false);
        step_rate_rejects(op, &mut r, &mut h, &mut rl, &mut rej);
    }

    let mut prom = String::new();
    finish_seed(&rej, &mut prom, &mut h)
}

/// Runs the scalar `safe_rust` workload across `0..seeds` and returns `(per_seed_digests, combined)`.
#[must_use]
pub fn run_workload(seeds: u32, ops: usize) -> (Vec<u64>, u64) {
    let hit_rates = HitRateTable::new();
    collect_seeds(seeds, |s| run_seed_scalar(s, ops, &hit_rates))
}

type TailRow = (i32, i32, i32, i32, bool, u16, u16, u8);

struct SoaWorkspace {
    spells: SpellTable,
    english: EnglishTable,
    height: HeightMap,
    attr: AttributeMap,
    rl: RateLimit,
    rej: TmRejects,
    lane: CombatLaneBatch<6>,
    tail: [TailRow; 6],
    mob: Mob,
    def: Score,
    prom: String,
}

fn run_seed_soa(seed: u32, ops: usize, hit_rates: &HitRateTable, ws: &mut SoaWorkspace) -> u64 {
    let mut h = Hash64::new();
    let mut r = Lcg::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
    let mut rng = W2Rng::new(seed.wrapping_mul(7919).wrapping_add(1));
    ws.english.clear();
    fill_seed_tables(seed, &mut ws.spells, &mut ws.english);
    fill_terrain(&mut r, &mut ws.height, &mut ws.attr);
    ws.rl.clear();
    ws.rej.reset();

    for op in 0..ops {
        step_terrain(&mut r, &mut h, &ws.height);
        for (k, tail_slot) in ws.tail.iter_mut().enumerate() {
            let combat = sample_combat_actor(&mut r, &mut ws.mob, &mut ws.def);
            let c_phys = (combat / 2).min(7);
            let rnd_phys = (i32::from(rng.next_u16()) % (12 - c_phys)) + c_phys + 99;
            let c_skill = combat.min(15);
            let rnd_skill = (i32::from(rng.next_u16()) % (21 - c_skill)) + c_skill + 90;
            ws.lane.dam[k] = ws.mob.current_score.damage;
            ws.lane.ac[k] = ws.def.ac;
            ws.lane.rnd_phys[k] = rnd_phys;
            ws.lane.rnd_skill[k] = rnd_skill;
            ws.lane.att_dex[k] = ws.mob.current_score.dex_stat;
            ws.lane.def_dex[k] = ws.def.dex_stat;
            ws.lane.att_lvl[k] = ws.mob.current_score.level;
            ws.lane.def_lvl[k] = ws.def.level;

            let skill = r.range(0, (MAX_SKILLINDEX - 1) as i32);
            let (save_mana, spec_arg) = (r.range(0, 99), r.range(0, 255));
            let (f1, f2) = (if r.range(0, 1) != 0 { 6 } else { 1 }, r.range(0, 3) * 10);
            let (weather, wdam) = (r.range(0, 2), r.range(10, 2500));
            let (mut sp, mut cp) = (r.range(0, 1050) as u16, r.range(0, 1050) as u16);
            let (ok, dc0) = get_double_critical(&ws.mob, hit_rates, Some(&mut sp), &mut cp);
            *tail_slot = (
                get_speed(&ws.mob.current_score),
                get_mana_spent(&ws.spells, skill, save_mana, spec_arg),
                get_damage_rate(&ws.mob.current_score, skill),
                get_skill_damage(&ws.spells, skill, &ws.mob, weather, wdam, f1 + f2),
                ok,
                sp,
                cp,
                dc0,
            );
        }
        ws.lane.evaluate_all();
        for (k, &(spd, mana, drate, sdam, ok, sp, cp, dc0)) in ws.tail.iter().enumerate() {
            for v in [
                ws.lane.out_phys[k],
                ws.lane.out_skill[k],
                ws.lane.out_hit_rate[k],
                ws.lane.out_accuracy[k],
                spd,
                mana,
                drate,
                sdam,
            ] {
                h.i64(i64::from(v));
            }
            h.i64(i64::from(ok));
            h.i64(i64::from(sp));
            h.i64(i64::from(cp));
            h.byte(dc0);
        }
        step_world_strings(&mut r, &mut h, &ws.english, true);
        step_rate_rejects(op, &mut r, &mut h, &mut ws.rl, &mut ws.rej);
    }

    finish_seed(&ws.rej, &mut ws.prom, &mut h)
}

/// Runs the preallocated fixed-lane SoA (`soa_simd`) workload across `0..seeds`.
#[must_use]
pub fn run_workload_soa(seeds: u32, ops: usize) -> (Vec<u64>, u64) {
    let hit_rates = HitRateTable::new();
    let mut ws = SoaWorkspace {
        spells: SpellTable::default(),
        english: EnglishTable::new(),
        height: HeightMap::new(2048, 2048, 256, 256),
        attr: AttributeMap::new(),
        rl: RateLimit::new(10, 10_000),
        rej: TmRejects::new(),
        lane: CombatLaneBatch::<6>::new(),
        tail: [(0i32, 0i32, 0i32, 0i32, false, 0u16, 0u16, 0u8); 6],
        mob: Mob::default(),
        def: Score::default(),
        prom: String::with_capacity(8192),
    };
    collect_seeds(seeds, |s| run_seed_soa(s, ops, &hit_rates, &mut ws))
}
