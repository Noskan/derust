//! QoL simulation slice of the deterministic A/B parity & PGO benchmark workload.
//!
//! Uses idiomatic `String`/`Vec` APIs in `--scalar` mode (`safe_rust`) and zero-allocation
//! stack-buffer kernels (`write_*`, `filter_and_select_into`, `can_teleport_to_buf`) in
//! SoA mode (`soa_simd` & `pgo_lto`).

use crate::qol_catalog::{LOOT_CAT_ALL, LOOT_CATEGORIES, LOOT_GRADE_ALL, LOOT_QUALITY_ALL, find_destination_by_id};
use crate::qol_engine::{LootFilterPacket, PlayerSnapshot, QolEngine};
use crate::qol_format::{
    format_grade_summary, format_hud_tooltip, format_quality_summary, write_grade_summary, write_hud_tooltip,
    write_quality_summary, write_uint_with_dots,
};
use crate::workload::{Fnv1a64, GameplayAssets, Lcg};

const SEARCH_QUERIES: [&str; 10] = [
    "",
    "Kefra",
    "Dungeon",
    "Gelo",
    "Armia",
    "Zakum",
    "Orc",
    "Runas",
    "Submundo",
    "inexistente",
];

const RADIO_FILTERS: [i32; 5] = [-1, 0, 1, 2, 3];

const DEST_IDS: [u16; 30] = [
    1, 2, 3, 4, 5, 6, 10, 11, 12, 13, 14, 15, 16, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 999, 0,
];

pub(crate) fn run_qol_part(
    rng: &mut Lcg,
    h: &mut Fnv1a64,
    assets: &GameplayAssets,
    use_soa: bool,
    test_config_disk: bool,
) {
    let mut qol_pkts = [([0u8; 28], 0usize); 24];
    let mut qol_pkt_count = 0usize;
    let mut disk_cfg: Option<String> = None;

    if rng.range(0, 1) == 1 {
        if test_config_disk {
            // GCC x86_64 evaluates variadic fprintf arguments right-to-left.
            let qu = rng.range(0, 31) as u32;
            let gr = rng.range(0, 127) as u32;
            let cat = rng.range(0, 255) as u32;
            let en = rng.range(0, 1) as u32;
            disk_cfg = Some(format!(
                "enabled={en}\ncategory_mask={cat}\ngrade_mask={gr}\nquality_mask={qu}\n"
            ));
        } else {
            let _ = rng.range(0, 1);
            let _ = rng.range(0, 255);
            let _ = rng.range(0, 127);
            let _ = rng.range(0, 31);
        }
    }

    let mut qol = QolEngine::new();
    qol.init_with_config(disk_cfg.as_deref());
    qol.visible = true;

    let char_id = if rng.range(0, 4) == 0 {
        0
    } else {
        rng.range(1, 999) as u32
    };
    let mut server_time = 10_000u32;
    if let Some(p28) = qol.update_periodic(char_id, true) {
        qol_pkts[qol_pkt_count] = (p28, 28);
        qol_pkt_count += 1;
    }

    let soa_opt = if use_soa { Some(&assets.qol_soa) } else { None };

    for _ in 0..8 {
        server_time = server_time.wrapping_add(rng.range(500, 6000) as u32);
        let hp = if rng.range(0, 6) == 0 {
            0
        } else {
            rng.range(100, 20_000)
        };
        let lvl_roll = rng.range(0, 6);
        let raw_level = if lvl_roll == 0 {
            0
        } else if lvl_roll == 6 {
            1002
        } else {
            rng.range(1, 399)
        };
        let face_roll = rng.range(0, 3);
        let equip0_index = match face_roll {
            0 => rng.range(0, 5) as i16,
            1 => rng.range(6, 9) as i16,
            2 => rng.range(16, 19) as i16,
            _ => rng.range(40, 60) as i16,
        };
        let player = PlayerSnapshot {
            char_id,
            hp,
            raw_level,
            equip0_index,
        };

        if rng.range(0, 2) == 0 {
            let pkt = LootFilterPacket {
                enabled: rng.range(0, 1) as u8,
                grade_mask: rng.range(0, 255) as u8,
                quality_mask: rng.range(0, 255) as u8,
                flags: 0,
                category_mask: rng.range(0, 1023) as u16,
                sold_count: rng.range(0, 2_500_000) as u32,
                gold_earned: rng.range(0, 999_999_999) as u32,
            };
            qol.on_packet_loot_filter(&pkt);
        }

        qol.visible = true;
        let apply_search = rng.range(0, 1) == 1;
        let search_str = SEARCH_QUERIES[rng.range(0, 9) as usize];
        let click_radio = if rng.range(0, 1) == 1 {
            Some(RADIO_FILTERS[rng.range(0, 4) as usize])
        } else {
            None
        };
        let click_sel_id = DEST_IDS[rng.range(0, 29) as usize];
        let action = rng.range(0, 5);
        let action_sub = rng.range(0, 83) as usize;

        if use_soa {
            step_qol_soa(
                h,
                &mut qol,
                &player,
                server_time,
                apply_search,
                search_str,
                click_radio,
                click_sel_id,
                action,
                action_sub,
                test_config_disk,
                &assets.qol_soa,
                &mut disk_cfg,
                &mut qol_pkts,
                &mut qol_pkt_count,
            );
        } else {
            step_qol_scalar(
                h,
                &mut qol,
                &player,
                server_time,
                apply_search,
                search_str,
                click_radio,
                click_sel_id,
                action,
                action_sub,
                test_config_disk,
                soa_opt,
                &mut disk_cfg,
                &mut qol_pkts,
                &mut qol_pkt_count,
            );
        }
    }

    h.u32(qol_pkt_count as u32);
    for (buf, len) in &qol_pkts[..qol_pkt_count] {
        h.u32(*len as u32);
        h.bytes(&buf[..*len]);
    }

    if test_config_disk {
        if let Some(cfg) = &disk_cfg {
            h.u8(1);
            h.byte_str(cfg.as_bytes());
        } else {
            h.u8(0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_loot_mutation(
    qol: &mut QolEngine,
    char_id: u32,
    action: i32,
    action_sub: usize,
    disk_cfg: &mut Option<String>,
    qol_pkts: &mut [([u8; 28], usize); 24],
    qol_pkt_count: &mut usize,
) {
    let changed = match action {
        1 => qol.apply_loot_preset((action_sub % 3) as i32),
        2 => {
            let bit = LOOT_CATEGORIES[action_sub % 7].bit;
            qol.loot_category_mask = (qol.loot_category_mask ^ bit) & LOOT_CAT_ALL;
            qol.loot_has_local_config = true;
            true
        }
        3 => {
            let bit = 1u8 << (action_sub % 6);
            qol.loot_grade_mask = (qol.loot_grade_mask ^ bit) & LOOT_GRADE_ALL;
            qol.loot_has_local_config = true;
            true
        }
        _ => {
            let bit = 1u8 << (action_sub % 4);
            qol.loot_quality_mask = (qol.loot_quality_mask ^ bit) & LOOT_QUALITY_ALL;
            qol.loot_has_local_config = true;
            true
        }
    };
    if changed {
        *disk_cfg = Some(qol.serialize_config_str());
        if let Some(p28) = qol.build_loot_sync_packet(char_id, 0) {
            qol_pkts[*qol_pkt_count] = (p28, 28);
            *qol_pkt_count += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn step_qol_soa(
    h: &mut Fnv1a64,
    qol: &mut QolEngine,
    player: &PlayerSnapshot,
    server_time: u32,
    apply_search: bool,
    search_str: &str,
    click_radio: Option<i32>,
    click_sel_id: u16,
    action: i32,
    action_sub: usize,
    test_config_disk: bool,
    soa: &crate::qol_catalog::QolCatalogSoA,
    disk_cfg: &mut Option<String>,
    qol_pkts: &mut [([u8; 28], usize); 24],
    qol_pkt_count: &mut usize,
) {
    let mut hud_buf = [0u8; 128];
    let hud_slice = write_hud_tooltip(
        qol.loot_enabled,
        qol.loot_sold_count,
        qol.loot_gold_earned,
        &mut hud_buf,
    );

    if apply_search {
        qol.set_search(search_str);
    }
    if let Some(cat_f) = click_radio {
        qol.category_filter = cat_f;
    }
    let mut vis_buf = [(0u16, 0u8); 28];
    let vis_len = qol.filter_and_select_into(Some(click_sel_id), Some(soa), &mut vis_buf);

    let sel_dest = soa.destination_by_id(qol.selected_dest_id);
    let mut tp_buf = [0u8; 48];
    let (tp_slice, progress_permille): (&[u8], i32) = match sel_dest {
        None => (b"Nenhum destino encontrado para o filtro atual.", -1),
        Some(d) => {
            let (allowed, reason_b, permille) = qol.can_teleport_to_buf(Some(d), player, server_time, &mut tp_buf);
            if action == 0
                && allowed
                && let Some(p16) = qol.try_teleport_id(d.id, player, server_time, Some(soa))
            {
                let mut b28 = [0u8; 28];
                b28[..16].copy_from_slice(&p16);
                qol_pkts[*qol_pkt_count] = (b28, 16);
                *qol_pkt_count += 1;
            }
            (reason_b, permille)
        }
    };

    if test_config_disk && (1..=4).contains(&action) {
        apply_loot_mutation(
            qol,
            player.char_id,
            action,
            action_sub,
            disk_cfg,
            qol_pkts,
            qol_pkt_count,
        );
    }

    let mut gr_buf = [0u8; 32];
    let mut qu_buf = [0u8; 48];
    let gr_slice = write_grade_summary(qol.loot_grade_mask, &mut gr_buf);
    let qu_slice = write_quality_summary(qol.loot_quality_mask, &mut qu_buf);

    let mut s_num = [0u8; 16];
    let mut g_num = [0u8; 16];
    let s_digits = write_uint_with_dots(qol.loot_sold_count, &mut s_num).as_bytes();
    let g_digits = write_uint_with_dots(qol.loot_gold_earned, &mut g_num).as_bytes();
    let mut sold_buf = [0u8; 40];
    sold_buf[..17].copy_from_slice(b"Itens filtrados: ");
    sold_buf[17..17 + s_digits.len()].copy_from_slice(s_digits);
    let mut gold_buf = [0u8; 40];
    gold_buf[..13].copy_from_slice(b"Gold ganho: +");
    gold_buf[13..13 + g_digits.len()].copy_from_slice(g_digits);

    if action == 5 && (qol.loot_sold_count > 0 || qol.loot_gold_earned > 0) {
        qol.loot_sold_count = 0;
        qol.loot_gold_earned = 0;
        if let Some(p28) = qol.build_loot_sync_packet(player.char_id, 1) {
            qol_pkts[*qol_pkt_count] = (p28, 28);
            *qol_pkt_count += 1;
        }
    }

    h.i32(i32::from(qol.visible));
    h.byte_str(hud_slice);
    h.u32(vis_len as u32);
    for &(id, sel) in &vis_buf[..vis_len] {
        h.u32(u32::from(id));
        h.u8(sel);
    }
    h.byte_str(tp_slice);
    h.i32(progress_permille);
    h.byte_str(gr_slice);
    h.byte_str(qu_slice);
    h.byte_str(&sold_buf[..17 + s_digits.len()]);
    h.byte_str(&gold_buf[..13 + g_digits.len()]);
}

#[allow(clippy::too_many_arguments)]
fn step_qol_scalar(
    h: &mut Fnv1a64,
    qol: &mut QolEngine,
    player: &PlayerSnapshot,
    server_time: u32,
    apply_search: bool,
    search_str: &str,
    click_radio: Option<i32>,
    click_sel_id: u16,
    action: i32,
    action_sub: usize,
    test_config_disk: bool,
    soa_opt: Option<&crate::qol_catalog::QolCatalogSoA>,
    disk_cfg: &mut Option<String>,
    qol_pkts: &mut [([u8; 28], usize); 24],
    qol_pkt_count: &mut usize,
) {
    let hud_tooltip = format_hud_tooltip(qol.loot_enabled, qol.loot_sold_count, qol.loot_gold_earned);
    if apply_search {
        qol.set_search(search_str);
    }
    if let Some(cat_f) = click_radio {
        qol.category_filter = cat_f;
    }
    let visible_dests = qol.filter_and_select(Some(click_sel_id), soa_opt);

    let sel_dest = find_destination_by_id(qol.selected_dest_id);
    let (tp_status, progress_permille) = match sel_dest {
        None => ("Nenhum destino encontrado para o filtro atual.".to_owned(), -1),
        Some(d) => {
            let chk = qol.can_teleport_to(Some(d), player, server_time);
            if action == 0
                && chk.allowed
                && let Some(p16) = qol.try_teleport_id(d.id, player, server_time, soa_opt)
            {
                let mut b28 = [0u8; 28];
                b28[..16].copy_from_slice(&p16);
                qol_pkts[*qol_pkt_count] = (b28, 16);
                *qol_pkt_count += 1;
            }
            (chk.reason, chk.cooldown_permille)
        }
    };

    if test_config_disk && (1..=4).contains(&action) {
        apply_loot_mutation(
            qol,
            player.char_id,
            action,
            action_sub,
            disk_cfg,
            qol_pkts,
            qol_pkt_count,
        );
    }

    let grade_sum = format_grade_summary(qol.loot_grade_mask);
    let qual_sum = format_quality_summary(qol.loot_quality_mask);
    let mut s_buf = [0u8; 16];
    let mut g_buf = [0u8; 16];
    let sold_line = format!(
        "Itens filtrados: {}",
        write_uint_with_dots(qol.loot_sold_count, &mut s_buf)
    );
    let gold_line = format!(
        "Gold ganho: +{}",
        write_uint_with_dots(qol.loot_gold_earned, &mut g_buf)
    );

    if action == 5 && (qol.loot_sold_count > 0 || qol.loot_gold_earned > 0) {
        qol.loot_sold_count = 0;
        qol.loot_gold_earned = 0;
        if let Some(p28) = qol.build_loot_sync_packet(player.char_id, 1) {
            qol_pkts[*qol_pkt_count] = (p28, 28);
            *qol_pkt_count += 1;
        }
    }

    h.i32(i32::from(qol.visible));
    h.byte_str(hud_tooltip.as_bytes());
    h.u32(visible_dests.len() as u32);
    for (id, sel) in visible_dests {
        h.u32(u32::from(id));
        h.u8(sel);
    }
    h.byte_str(tp_status.as_bytes());
    h.i32(progress_permille);
    h.byte_str(grade_sum.as_bytes());
    h.byte_str(qual_sum.as_bytes());
    h.byte_str(sold_line.as_bytes());
    h.byte_str(gold_line.as_bytes());
}
