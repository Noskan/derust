//! `TMHuman` visual part, `.msa` weapon, cape (`MantleException` / `newmt*.wys`),
//! costume (`apply_costume_override` / `God2Exception`), and mounted rider assembler.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use tmclient_assets::{
    bone_ani::{MAX_BONE_ANIMATION_LIST, parse_bone_ani_catalog},
    legend_stage::{LegendStageDecision, evaluate_legend_multitex_stage},
    skin_resolver::{apply_costume_override, is_god2_exception, is_mantle_exception},
};
use tmclient_common::types::{Item, MAX_EQUIP};
use tmclient_scene::{
    human_look::{ResolvedHumanEquip, mirror_dual_wield_if_wtype_41, resolve_packet_mob_item},
    human_mount::{MountState, compute_char_height_and_race},
    item_look_soa::LookTableView,
};

use crate::{
    skin_render::{
        MANTUA_LEN_TABLE, compose_mantua_base_d3d, compute_set_vec_mantua, hand_bone_pair, normalize_msh_stem,
    },
    vfs::AssetVfs,
};

#[rustfmt::skip]
const DEFAULT_BONE_SLOTS: &[(usize, u32, &str)] = &[
    (0, 8, "mesh\\ch01"), (1, 8, "mesh\\ch02"), (2, 8, "mesh\\or01"), (3, 8, "mesh\\wb01"), (4, 8, "mesh\\mi01"), (8, 8, "mesh\\bm01"),
    (20, 2, "mesh\\dr01"), (25, 2, "mesh\\bo01"), (28, 2, "mesh\\wf01"), (29, 2, "mesh\\be01"), (31, 3, "mesh\\hs01"), (38, 2, "mesh\\tg01"),
    (39, 3, "mesh\\dr02"), (40, 3, "mesh\\bd02"), (45, 3, "mesh\\LB01"), (46, 3, "mesh\\LK01"), (48, 2, "mesh\\CP01"), (49, 1, "mesh\\KK01"),
    (50, 1, "mesh\\mc01"), (85, 1, "mesh\\mt01"),
];

#[rustfmt::skip]
const TEX_ALIASES: &[(&str, &str)] = &[
    ("mesh\\ch020113.wyt", "mesh\\ch010130.wyt"), ("mesh\\ch020413.wyt", "mesh\\ch010430.wyt"), ("mesh\\ch020513.wyt", "mesh\\ch010530.wyt"),
    ("mesh\\ch020315.wyt", "mesh\\ch020314.wyt"), ("mesh\\bm010102.wyt", "mesh\\mi010105.wyt"), ("mesh\\tr13", "mesh\\tr130101.wyt"),
    ("mesh\\tr14", "mesh\\tr130101.wyt"), ("mesh\\tr15", "mesh\\tr130101.wyt"), ("mesh\\tr16", "mesh\\tr130101.wyt"),
    ("mesh\\tr17", "mesh\\tr130101.wyt"), ("mesh\\tr190101", "mesh\\tr180101.wyt"), ("mesh\\tr200101", "mesh\\tr180101.wyt"),
    ("mesh\\tr190102", "mesh\\tr180102.wyt"), ("mesh\\tr200102", "mesh\\tr180102.wyt"), ("mesh\\ch010237", "mesh\\ch010137.wyt"),
    ("mesh\\ch010238", "mesh\\ch010138.wyt"), ("mesh\\ch020217", "mesh\\ch020117.wyt"), ("mesh\\LB010201.wyt", "mesh\\LB010101.wyt"),
    ("mesh\\LB010301.wyt", "mesh\\LB010201.wyt"), ("mesh\\LK010201.wyt", "mesh\\LK010101.wyt"), ("mesh\\LK010301.wyt", "mesh\\LK010201.wyt"),
];

/// Logical equipment / cape visual part slot (`0..7`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[rustfmt::skip]
pub enum HumanPartSlot { Face = 0, Helm = 1, Body = 2, Pants = 3, Gloves = 4, Boots = 5, Mantle = 6 }

#[rustfmt::skip]
const BODY_SLOTS_6: [HumanPartSlot; 6] = [
    HumanPartSlot::Face, HumanPartSlot::Helm, HumanPartSlot::Body,
    HumanPartSlot::Pants, HumanPartSlot::Gloves, HumanPartSlot::Boots,
];

/// Resolved `.msh` geometry, `.wyt`/`.wys` texture, and Stage-1 sheen metadata for one skeletal part.
#[derive(Debug, Clone, PartialEq, Eq)]
#[rustfmt::skip]
pub struct AssembledSkinPart {
    pub slot: HumanPartSlot, pub bone_ani_index: usize, pub msh_path: String, pub msh_stem: String,
    pub tex_path: String, pub sanc: u8, pub legend: i16, pub sheen: LegendStageDecision, pub is_dye: bool,
}

/// Resolved static `.msa` hand weapon / shield attachment (`CMesh.cpp:552-601`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[rustfmt::skip]
pub struct AssembledWeaponMsa {
    pub is_right_hand: bool, pub mesh_index: i16, pub hand_bone_id: u32, pub msa_path: String,
    pub msa_stem: String, pub is_shield: bool, pub sanc: u8, pub legend: i16, pub sheen: LegendStageDecision,
}

/// Resolved `.msh`/`.wyt` mount parts and saddle rider coupling (`TMHuman_Render.cpp:205-297`).
#[derive(Debug, Clone, PartialEq)]
#[rustfmt::skip]
pub struct AssembledMountVisual {
    pub skin_mesh_type: usize, pub scale: f32, pub parts: Vec<AssembledSkinPart>, pub rider_offset: [f32; 3],
}

impl AssembledMountVisual {
    /// Composes the rider's root matrix coupled onto `saddle_out` (`TMSkinMesh.cpp:640-649`).
    #[rustfmt::skip]
    pub fn compose_rider_root_matrix(&self, saddle_out: &[f32; 16]) -> [f32; 16] {
        compose_mantua_base_d3d(self.rider_offset, &compute_set_vec_mantua(2, self.skin_mesh_type as i32), saddle_out)
    }
}

/// Complete ready-to-draw actor assembly (body `0..6` + `Mantle`, right/left `.msa` weapons, and mount).
#[derive(Debug, Clone, PartialEq)]
#[rustfmt::skip]
pub struct AssembledActorParts {
    pub bone_ani_index: usize, pub class_id: i32, pub actor_scale: [f32; 3],
    pub body_parts: Vec<AssembledSkinPart>, pub mantua_transform: Option<([f32; 3], [f32; 16])>,
    pub right_weapon: Option<AssembledWeaponMsa>, pub left_weapon: Option<AssembledWeaponMsa>,
    pub mount: Option<AssembledMountVisual>,
}

impl AssembledActorParts {
    /// Composes the cape (`Mantle`) root matrix coupled onto `spine_out` (`TMSkinMesh.cpp:645-649`).
    #[rustfmt::skip]
    pub fn compose_mantua_root_matrix(&self, spine_out: &[f32; 16]) -> Option<[f32; 16]> {
        self.mantua_transform.map(|(vals, rot)| compose_mantua_base_d3d(vals, &rot, spine_out))
    }
}

/// Input parameters driving [`HumanVisualAssembler::assemble`].
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
pub struct ActorVisualRequest {
    pub bone_ani_index: usize, pub class_id: i32, pub actor_scale: f32, pub expand: i32,
    pub costume_type: i32, pub equip: ResolvedHumanEquip, pub alpha_tag: u8, pub legacy_low_gpu: bool,
}

#[rustfmt::skip]
impl Default for ActorVisualRequest {
    fn default() -> Self {
        Self { bone_ani_index: 0, class_id: 0, actor_scale: 1.0, expand: 0, costume_type: 0, equip: ResolvedHumanEquip::default(), alpha_tag: b'A', legacy_low_gpu: false }
    }
}

/// Pure-Rust visual part, weapon, cape, costume, and mount assembler replacing `TMSkinMesh` & `TMHuman`.
#[derive(Debug, Clone)]
pub struct HumanVisualAssembler {
    ani_prefixes: Vec<String>,
    part_counts: Vec<u32>,
    mesh_list: BTreeMap<i16, String>,
}

#[rustfmt::skip]
impl Default for HumanVisualAssembler {
    fn default() -> Self { Self::new() }
}

impl HumanVisualAssembler {
    /// Creates an assembler pre-populated with standard WYD skeleton prefixes (`ch01`, `ch02`, `dr01`, `hs01`, `dr02`, `mt01`).
    pub fn new() -> Self {
        let mut ani_prefixes = vec![String::new(); MAX_BONE_ANIMATION_LIST];
        let mut part_counts = vec![0_u32; MAX_BONE_ANIMATION_LIST];
        for &(slot, parts, pref) in DEFAULT_BONE_SLOTS {
            (ani_prefixes[slot], part_counts[slot]) = (pref.to_owned(), parts);
        }
        #[rustfmt::skip]
        return Self { ani_prefixes, part_counts, mesh_list: BTreeMap::new() };
    }

    /// Creates an assembler loaded from `Mesh/BoneAni4.txt` and `Mesh/MeshList.txt` inside `vfs`.
    pub fn from_vfs(vfs: &AssetVfs) -> Self {
        let (mut out, rd) = (Self::new(), |ps: &[&str]| ps.iter().find_map(|p| vfs.read(p).ok()));
        let _ = rd(&["Mesh/BoneAni4.txt", "BoneAni4.txt"]).map(|b| out.load_bone_ani_txt(&String::from_utf8_lossy(&b)));
        let _ =
            rd(&["Mesh/MeshList.txt", "MeshList.txt"]).map(|b| out.load_mesh_list_txt(&String::from_utf8_lossy(&b)));
        out
    }

    /// Loads skeleton prefixes and part counts from `BoneAni4.txt` text.
    pub fn load_bone_ani_txt(&mut self, text: &str) {
        for e in parse_bone_ani_catalog(text) {
            (self.ani_prefixes[e.slot], self.part_counts[e.slot]) = (e.ani_prefix, e.num_parts);
        }
    }

    /// Loads common static `.msa` weapon/prop stems from `MeshList.txt` text.
    pub fn load_mesh_list_txt(&mut self, text: &str) {
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if let (Some(Ok(idx)), Some(p)) = (it.next().map(str::parse::<i16>), it.next())
                && idx > 0
            {
                self.mesh_list.insert(idx, p.replace("\\\\", "\\"));
            }
        }
    }

    /// End-to-end helper resolving raw `equip_items` via `tmclient_scene` and assembling all visual parts.
    #[rustfmt::skip]
    pub fn assemble_from_mob_items(&self, table: LookTableView<'_>, equip_items: &[Item; MAX_EQUIP], (entity_id, level, con, total_kill): (u32, i16, i16, u16), costume_type: i32) -> AssembledActorParts {
        let mut equip = resolve_packet_mob_item(table, equip_items, total_kill, 0, 0, 0, 0, 0, false, false);
        mirror_dual_wield_if_wtype_41(table, equip_items[6].index, &mut equip.look, &mut equip.sanc_info);
        let (actor_scale, class_id, st) = compute_char_height_and_race(table, entity_id, false, level, con, equip.head_index, 0, false);
        self.assemble(&ActorVisualRequest { bone_ani_index: st.max(0) as usize, class_id, actor_scale, costume_type, equip, ..Default::default() })
    }

    /// Resolves body parts `0..6` + `Mantle` (`6`), `.msa` hand weapons, and mount `.msh`/`.wyt` stems.
    pub fn assemble(&self, req: &ActorVisualRequest) -> AssembledActorParts {
        let slot = req.bone_ani_index.min(MAX_BONE_ANIMATION_LIST - 1);
        let pref = [self.ani_prefixes[slot].as_str(), "mesh\\ch01"][usize::from(self.ani_prefixes[slot].is_empty())];
        let num_body = self.part_counts[slot].clamp(1, 8).min(6) as usize;
        let (l, mut sanc, mut col) = (req.equip.look, req.equip.sanc_info, req.equip.color_info);
        #[rustfmt::skip]
        let mut pairs = [
            (l.face_mesh, l.face_skin), (l.helm_mesh, l.helm_skin), (l.coat_mesh, l.coat_skin),
            (l.pants_mesh, l.pants_skin), (l.gloves_mesh, l.gloves_skin), (l.boots_mesh, l.boots_skin),
        ];
        // Match `TMHuman.cpp:485-508, 1543-1568`: Arch/Celestial/sample faces (`40`, `64`, `80`)
        // default unequipped body meshes to `40` and bind `HelmMesh` to `FaceMesh` (e.g. `ch0*0241.msh`).
        if matches!(l.face_mesh, 40 | 64 | 80) {
            for p in &mut pairs[2..6] {
                if p.0 == 0 {
                    p.0 = 40;
                }
            }
            pairs[1].0 = l.face_mesh;
        }
        if matches!(req.class_id, 39 | 40 | 63) {
            let (p0, s0, lg0, c0) = (pairs[0], sanc.sanc[0], sanc.legend[0], col.sanc[0]);
            pairs.fill(p0);
            sanc.sanc[1..6].fill(s0);
            sanc.legend[1..6].fill(lg0);
            col.sanc[1..6].fill(c0);
        }
        let (mut body_parts, mut cos_step) = (Vec::with_capacity(7), 1_i32);
        for (idx, (&pslot, &(mv, sv))) in BODY_SLOTS_6.iter().zip(&pairs).enumerate().take(num_body) {
            let (mut msh_p, mut tex_p) = resolve_part_paths(pref, slot, idx as u32, (mv, sv), req.expand);
            if req.costume_type != 0 && req.costume_type != 100 {
                apply_costume_override(req.costume_type, &mut cos_step, &mut tex_p, &mut msh_p);
            }
            if !(l.face_mesh >= 90 && idx > 0 && mv == 0 && req.costume_type == 0) {
                let head = (idx == 1 && l.helm_mesh == 40) || req.costume_type != 0;
                let gr = (sanc.sanc[idx], sanc.legend[idx], col.sanc[idx]);
                body_parts.push(build_skin_part((pslot, slot), (msh_p, tex_p), gr, (false, head), req));
            }
        }
        let mantua_transform = (req.equip.mantua > 0 && matches!(slot, 0..=3 | 8)).then(|| {
            let (m_part, m_tr) = assemble_mantle(req, slot, pairs[2].0);
            body_parts.push(m_part);
            m_tr
        });
        let ([rh_b, lh_b], hold) = (hand_bone_pair(slot), matches!(slot, 0..=2 | 4..=6 | 9..=12 | 45 | 46));
        #[rustfmt::skip]
        let wpn = |r, m, b, si| hold.then(|| resolve_weapon(&self.mesh_list, r, (m, b), (sanc.sanc[si], sanc.legend[si], col.sanc[si]), req)).flatten();
        let (right_weapon, left_weapon) = (wpn(true, l.right_mesh, rh_b, 6), wpn(false, l.left_mesh, lh_b, 7));
        let mount =
            (req.equip.mount.mounted > 0 && req.equip.mount.skin_mesh_type > 0).then(|| self.assemble_mount(req));
        let s = req.actor_scale;
        let actor_scale = [s, if slot == 31 && s < 1.0 { s / (2.0 - s) } else { s }, s];
        #[rustfmt::skip]
        return AssembledActorParts { bone_ani_index: slot, class_id: req.class_id, actor_scale, body_parts, mantua_transform, right_weapon, left_weapon, mount };
    }

    fn assemble_mount(&self, req: &ActorVisualRequest) -> AssembledMountVisual {
        let m = &req.equip.mount;
        let ms = (m.skin_mesh_type as usize).min(MAX_BONE_ANIMATION_LIST - 1);
        let pref = [self.ani_prefixes[ms].as_str(), "mesh\\hs01"][usize::from(self.ani_prefixes[ms].is_empty())];
        let count = self.part_counts[ms].clamp(1, 3) as usize;
        #[rustfmt::skip]
        let trips = [(m.look.mesh0, m.look.skin0, m.sanc.sanc0), (m.look.mesh1, m.look.skin1, m.sanc.sanc1), (m.look.mesh2, m.look.skin2, m.sanc.sanc2)];
        let mut parts = Vec::with_capacity(count);
        for (i, (&ps, &(mv, sv, sc))) in BODY_SLOTS_6.iter().zip(&trips).enumerate().take(count) {
            let paths = resolve_part_paths(pref, ms, i as u32, (mv, sv), 0);
            parts.push(build_skin_part((ps, ms), paths, (sc, 0, 0), (true, false), req));
        }
        let rider_offset = compute_rider_offset(m, req.class_id, req.actor_scale);
        #[rustfmt::skip]
        return AssembledMountVisual { skin_mesh_type: ms, scale: m.scale.max(0.01), parts, rider_offset };
    }
}

#[rustfmt::skip]
fn eval_sheen((raw_sc, raw_lg, dye): (u8, u8, u8), (mnt, hd): (bool, bool), req: &ActorVisualRequest) -> (u8, i16, bool, LegendStageDecision) {
    let (sanc, is_dye) = (raw_sc.min(15), (116..=125).contains(&dye));
    let legend = if is_dye { i16::from(dye) } else { i16::from(raw_lg.min(15)) };
    (sanc, legend, is_dye, evaluate_legend_multitex_stage(i16::from(sanc), legend, req.alpha_tag, mnt, hd, req.legacy_low_gpu))
}

#[rustfmt::skip]
fn build_skin_part((slot, bone_ani_index): (HumanPartSlot, usize), (msh_path, tex_path): (String, String), gr: (u8, u8, u8), fl: (bool, bool), req: &ActorVisualRequest) -> AssembledSkinPart {
    let ((sanc, legend, is_dye, sheen), msh_stem) = (eval_sheen(gr, fl, req), normalize_msh_stem(&msh_path));
    AssembledSkinPart { slot, bone_ani_index, msh_path, msh_stem, tex_path, sanc, legend, sheen, is_dye }
}

#[rustfmt::skip]
fn resolve_weapon(mesh_list: &BTreeMap<i16, String>, is_right_hand: bool, (mesh_index, hand_bone_id): (i16, u32), gr: (u8, u8, u8), req: &ActorVisualRequest) -> Option<AssembledWeaponMsa> {
    let valid_idx = (13..1000).contains(&mesh_index) || (1701..=1800).contains(&mesh_index) || (2701..=3200).contains(&mesh_index);
    if mesh_index < 13 || (!valid_idx && !mesh_list.contains_key(&mesh_index)) { return None; }
    let msa_path = mesh_list.get(&mesh_index).cloned().unwrap_or_else(|| format!("mesh\\w{mesh_index:04}.msa"));
    let msa_stem = msa_path.replace('\\', "/").to_ascii_lowercase().trim_end_matches(".msa").to_owned();
    let is_shield = !is_right_hand && ((1701..=1800).contains(&mesh_index) || msa_stem.contains("shield"));
    let (sanc, legend, _, sheen) = eval_sheen(gr, (false, is_shield), req);
    Some(AssembledWeaponMsa { is_right_hand, mesh_index, hand_bone_id, msa_path, msa_stem, is_shield, sanc, legend, sheen })
}

fn resolve_part_paths(pref: &str, slot: usize, part_idx: u32, (mv, sv): (i16, i16), expand: i32) -> (String, String) {
    let (p_num, fixed_01) = (part_idx + 1, matches!(slot, 45 | 46 | 53 | 54));
    let m_num = (i32::from(mv) + 20 * expand + 1).max(1);
    let t_num = ((i32::from(sv) & 0xFFF) + i32::from(mv) + 20 * expand + 1).max(1);
    let msh_n = if fixed_01 { 1 } else { m_num };
    let mut msh = format!("{pref}{p_num:02}{msh_n:02}.msh");
    let mut tex = if is_god2_exception(pref, part_idx) && slot != 53 {
        format!("{pref}01{t_num:02}.wyt")
    } else if fixed_01 || is_god2_exception(pref, part_idx) {
        format!("{pref}{p_num:02}01.wyt")
    } else {
        let mut t = format!("{pref}{p_num:02}{t_num:02}.wyt");
        if (msh.as_str(), t.as_str()) == ("mesh\\ch010218.msh", "mesh\\ch010219.wyt") {
            t = "mesh\\ch010214.wyt".to_owned();
        } else if is_mantle_exception(&t) || (32..=37).any(|n| t == format!("mesh\\mt0101{n}.wyt")) {
            msh = "mesh\\mt010131.msh".to_owned();
        } else if t == "mesh\\mt010124.wyt" {
            msh = "mesh\\mt010124.msh".to_owned();
        }
        t
    };
    #[rustfmt::skip]
    let hit = |k: &str| tex.eq_ignore_ascii_case(k) || (!k.ends_with(".wyt") && tex.get(..k.len()).is_some_and(|p| p.eq_ignore_ascii_case(k)));
    if let Some(&(_, a)) = TEX_ALIASES.iter().find(|&&(k, _)| hit(k)) {
        tex = a.to_owned();
    }
    (msh, tex)
}

fn assemble_mantle(req: &ActorVisualRequest, slot: usize, coat: i16) -> (AssembledSkinPart, ([f32; 3], [f32; 16])) {
    let eq = &req.equip;
    let (paths, sanc) = if req.costume_type == 100 {
        #[rustfmt::skip]
        let hc = match eq.mantua_index { 545 | 3197 | 1766..=1768 => "mesh\\newmtB000.wys", 546 | 3198 | 1769..=1770 => "mesh\\newmtR000.wys", _ => "mesh\\newmtW000.wys" };
        (("mesh\\newmt.msh".to_owned(), hc.to_owned()), eq.citizen.max(0) as u8)
    } else {
        let p = resolve_part_paths("mesh\\mt01", 85, 0, (0, eq.mantua_skin as i16), 0);
        (p, eq.mantua_sanc.max(0) as u8)
    };
    let gr = (sanc, eq.mantua_legend.max(0) as u8, 0);
    let part = build_skin_part((HumanPartSlot::Mantle, 85), paths, gr, (false, false), req);
    #[rustfmt::skip]
    let vals = match eq.head_index {
        22 | 23 => [0.07, 1.2, -0.2], 24 => [0.0, 1.2, 0.0], 25 => [0.01, 1.0, 0.05], 26 => [0.07, 1.2, 0.05],
        _ => {
            let row = match req.class_id { 2 | 38 => 1, 4 => 2, 8 => 3, _ => 0 };
            let (l, u) = if (3197..=3199).contains(&eq.mantua_index) { (0.11, 0.05) }
                else if matches!(eq.mantua_index, 573 | 1767 | 1770) { (0.15, 0.05) }
                else { (MANTUA_LEN_TABLE[row][(coat.max(0) as usize) % 20], 0.0) };
            [l, if slot == 1 { 0.9 } else { 1.0 }, u]
        }
    };
    let m_skin = eq.mount.skin_mesh_type * i32::from(eq.mount.mounted > 0);
    (part, (vals, compute_set_vec_mantua(1, m_skin)))
}

fn compute_rider_offset(m: &MountState, class_id: i32, actor_scale: f32) -> [f32; 3] {
    let s = m.scale.max(0.01);
    #[rustfmt::skip]
    let mut v = match m.skin_mesh_type {
        25 => [-0.35 * s, 1.0 / s, -0.1 * s], 28 => [-0.2 * s, 1.0 / s, 0.1 * s],
        29 if m.look.mesh0 == 1 || m.look.mesh0 == 4 => [-0.1 * s, 1.0 / s, -0.6 * s],
        29 => [-0.37 * s, 1.0 / s, -0.6 * s], 20 if m.look.mesh0 == 7 => [0.5 * s, 1.0 / s, -0.1 * s],
        20 => [0.25 * s, 1.0 / s, -0.1 * s], _ => [-0.37 * s, 1.0 / s, 0.2 * s],
    };
    if class_id == 40 {
        (v[0], v[1]) = match (m.skin_mesh_type, m.look.mesh0) {
            (20, 7) => (v[0], actor_scale * 1.7),
            (20, _) => (v[0] / 1.45, actor_scale / 1.3),
            _ => (v[0] + 0.05, actor_scale),
        };
    }
    #[rustfmt::skip]
    let (dx, dy, dz) = match m.skin_mesh_type {
        29 if m.look.mesh1 == 5 => (-0.2 - v[0], 1.0 / s - v[1], 0.0), 48 => (-0.8, 0.0, 0.2),
        49 | 52 => (-0.2, 0.0, -0.2), 50 => (-0.5, 0.0, -0.2), _ => (0.0, 0.0, 0.0),
    };
    [v[0] + dx, v[1] + dy, v[2] + dz]
}
