//! Safe runtime config parsers (`Server_Config.cpp`).

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::loaders::{next_ws_token, parse_c_int_bytes};
use crate::systems::runtime_state::{RuntimeContext, ServerRuntimeSink};
use crate::tables::MAX_ITEMLIST;

pub use crate::systems::server_config_fmt::{format_game_config_fast, format_game_config_scalar, write_game_config};

const LINE1_HDR: &[u8] = b"Drop Item Event Settings:\n";
const LINE3_HDR: &[u8] = b"Etc Event Settings:\n";
const LINE5_HDR: &[u8] = b"Billing Settings:\n";
const LINE7_HDR: &[u8] = b"Item Drop Bonus Settings:\n";
const LINE12_HDR: &[u8] = b"Treasure Settings:\n";
const ETC_HDR: &[u8] = b"Etc Settings:\n";

/// Reads next C `fgets(buf, cap, fp)` line (up to `cap - 1` bytes including '\n').
fn next_fgets_chunk<'a>(cursor: &mut &'a [u8], cap: usize) -> Option<&'a [u8]> {
    if cursor.is_empty() {
        return None;
    }
    let limit = (cap.saturating_sub(1)).min(cursor.len());
    if let Some(pos) = cursor[..limit].iter().position(|&b| b == b'\n') {
        let line = &cursor[..=pos];
        *cursor = &cursor[pos + 1..];
        Some(line)
    } else {
        let line = &cursor[..limit];
        *cursor = &cursor[limit..];
        Some(line)
    }
}

/// Checks C `sscanf` integer token validity and parses value (`strtol`-style base-10 prefix).
#[inline]
fn parse_sscanf_int(tok: &[u8], max_width: Option<usize>) -> Option<i32> {
    let slice = match max_width {
        Some(w) => &tok[..tok.len().min(w)],
        None => tok,
    };
    let mut s = slice;
    if let Some((&b, rest)) = s.split_first()
        && (b == b'-' || b == b'+')
    {
        s = rest;
    }
    if s.first().is_none_or(|b| !b.is_ascii_digit()) {
        return None;
    }
    Some(parse_c_int_bytes(slice))
}

fn scan_key_val_pairs(mut line: &[u8], num_pairs: usize, max_width: Option<usize>) -> ([&[u8]; 8], [i32; 9]) {
    let mut parms = [&[][..]; 8];
    let mut vals = [-1i32; 9];
    for p in 0..num_pairs {
        let (k, r0) = next_ws_token(line);
        if k.is_empty() {
            return (parms, vals);
        }
        parms[p] = k;
        let (vtok, r1) = next_ws_token(r0);
        if vtok.is_empty() {
            return (parms, vals);
        }
        let Some(v) = parse_sscanf_int(vtok, max_width) else {
            return (parms, vals);
        };
        vals[p] = v;
        line = r1;
    }
    (parms, vals)
}

fn scan_int_list(mut line: &[u8], dst: &mut [i32]) {
    for slot in dst.iter_mut() {
        let (tok, rest) = next_ws_token(line);
        if tok.is_empty() {
            break;
        }
        let Some(v) = parse_sscanf_int(tok, None) else {
            break;
        };
        *slot = v;
        line = rest;
    }
}

/// Parses `gameconfig.txt` raw bytes matching `Server_Config.cpp::ReadConfig` 1:1.
pub fn read_config_bytes(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink, raw: &[u8]) {
    let mut cur = raw;
    let l1 = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
    if l1 != LINE1_HDR {
        sink.server_alert("not game-server generated gameconfig.txt - Line1", "Error");
        return;
    }

    let l2 = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
    let mut p2 = [&[][..]; 6];
    let mut v2 = [-1i32; 9];
    {
        let mut s = l2;
        for i in 0..6 {
            let (k, r0) = next_ws_token(s);
            if k.is_empty() {
                break;
            }
            p2[i] = k;
            let (vt, r1) = next_ws_token(r0);
            let Some(v) = (!vt.is_empty()).then(|| parse_sscanf_int(vt, None)).flatten() else {
                s = r0;
                break;
            };
            v2[i] = v;
            s = r1;
        }
        if !s.is_empty() && v2[5] != -1 {
            scan_int_list(s, &mut v2[6..9]);
        }
    }
    if p2[0] != b"evindex"
        || p2[1] != b"evdelete"
        || p2[2] != b"evon"
        || p2[3] != b"evitem"
        || p2[4] != b"evrate"
        || p2[5] != b"evstart"
        || v2[..8].contains(&-1)
    {
        sink.server_alert("not game-server generated gameconfig.txt - Line2", "Error");
        return;
    }
    let cfg = &mut ctx.state.config;
    cfg.ev_index = v2[0];
    cfg.ev_delete = v2[1];
    cfg.ev_on = v2[2];
    cfg.ev_item = v2[3];
    cfg.ev_rate = v2[4];
    cfg.ev_start_index = v2[5];
    cfg.ev_current_index = v2[6];
    cfg.ev_end_index = v2[7];
    cfg.ev_notice = v2[8];

    if next_fgets_chunk(&mut cur, 512).unwrap_or(&[]) != LINE3_HDR {
        sink.server_alert("not game server generated gameconfig.txt - Line3", "Error");
        return;
    }
    let l4 = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
    let (p4, v4) = scan_key_val_pairs(l4, 5, None);
    if p4[0] != b"double"
        || p4[1] != b"deadpoint"
        || p4[2] != b"dungeonevent"
        || p4[3] != b"statsapphire"
        || v4[..4].contains(&-1)
    {
        sink.server_alert("not game-server generated gameconfig.txt - Line4", "Error");
        return;
    }
    // Preserves legacy ReadConfig assignment where DUNGEONEVENT = value[1] and DEADPOINT = value[2].
    cfg.double_mode = v4[0];
    cfg.dungeon_event = v4[1];
    cfg.dead_point = v4[2];
    cfg.stat_sapphire = v4[3];
    cfg.br_item = v4[4];

    if next_fgets_chunk(&mut cur, 512).unwrap_or(&[]) != LINE5_HDR {
        sink.server_alert("not game server generated gameconfig.txt - Line5", "Error");
        return;
    }
    let l6 = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
    let (p6, v6) = scan_key_val_pairs(l6, 6, None);
    if p6[0] != b"billmode" || p6[1] != b"freeexp" || v6[0] == -1 || v6[1] == -1 {
        sink.server_alert("not game-server generated gameconfig.txt - Line6", "Error");
        return;
    }
    cfg.billing = v6[0];
    cfg.free_exp = v6[1];
    cfg.char_sel_bill = v6[2];
    cfg.potion_count = v6[3];
    cfg.party_bonus = if v6[4] < 50 || v6[4] > 200 { 100 } else { v6[4] };
    cfg.guild_board = v6[5];

    if next_fgets_chunk(&mut cur, 512).unwrap_or(&[]) != LINE7_HDR {
        sink.server_alert("not game server generated gameconfig.txt - Line7", "Error");
        return;
    }
    const LINE_NAMES: [&str; 4] = [
        "not game-server generated gameconfig.txt - Line8",
        "not game-server generated gameconfig.txt - Line9",
        "not game-server generated gameconfig.txt - Line10",
        "not game-server generated gameconfig.txt - Line11",
    ];
    let mut drop_vals = [-1i32; 16];
    for (row, err_msg) in LINE_NAMES.iter().enumerate() {
        let lrow = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
        scan_int_list(lrow, &mut drop_vals);
        for (col, val) in drop_vals.iter_mut().enumerate() {
            if !(0..=9999).contains(val) {
                sink.server_alert(err_msg, "Error");
                return;
            }
            cfg.drop_bonus[row * 16 + col] = *val;
            *val = -1;
        }
    }

    if next_fgets_chunk(&mut cur, 512).unwrap_or(&[]) != LINE12_HDR {
        sink.server_alert("not game server generated gameconfig.txt - Line12", "Error");
        return;
    }
    for k in 0..8 {
        let mut vals = [-1i32; 26];
        let l_it = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
        scan_int_list(l_it, &mut vals);
        let tr = &mut cfg.treasures[k];
        *tr = Default::default();
        tr.source = vals[0] as i16;
        for i in 0..5 {
            tr.targets[i] = Item::new(
                vals[1 + i * 5] as i16,
                [
                    ItemEffect {
                        effect: vals[2 + i * 5] as u8,
                        value: vals[3 + i * 5] as u8,
                    },
                    ItemEffect {
                        effect: vals[4 + i * 5] as u8,
                        value: vals[5 + i * 5] as u8,
                    },
                    ItemEffect::default(),
                ],
            );
        }
        let mut rvals = [-1i32; 5];
        let l_rt = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
        scan_int_list(l_rt, &mut rvals);
        for (dst, &rv) in tr.rates.iter_mut().zip(rvals.iter()) {
            *dst = rv as i16;
        }
    }

    if next_fgets_chunk(&mut cur, 512).unwrap_or(&[]) != ETC_HDR {
        sink.server_alert("not game server generated gameconfig.txt - Line13", "Error");
        return;
    }
    let l14 = next_fgets_chunk(&mut cur, 512).unwrap_or(&[]);
    let (p14, v14) = scan_key_val_pairs(l14, 8, Some(3));
    if p14[0] != b"partydif"
        || p14[1] != b"kefrastatus"
        || p14[2] != b"GTorreHour"
        || p14[3] != b"RVRHour"
        || p14[4] != b"DropItem"
        || p14[5] != b"BRHour"
        || p14[6] != b"maxNightmare"
        || p14[7] != b"PotionDelay"
        || v14[..8].contains(&-1)
    {
        sink.server_alert("not game-server generated gameconfig.txt - Line13", "Error");
        return;
    }
    cfg.party_dif = v14[0];
    cfg.kefra_live = v14[1];
    cfg.g_torre_hour = v14[2];
    cfg.rvr_hour = v14[3];
    cfg.is_drop_item = v14[4];
    cfg.br_hour = v14[5];
    cfg.max_nightmare = v14[6];
    cfg.potion_delay = v14[7];
}

/// Loads and parses `gameconfig.txt` (`Server_Config.cpp::ReadConfig`).
pub fn read_config(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink, fast_write: bool) {
    let Some(raw) = sink.read_text_file("gameconfig.txt") else {
        sink.server_alert("no gameconfig.txt, server will generate default setting.", "Error");
        ctx.state.config_ready = 1;
        write_game_config(ctx, sink, fast_write);
        return;
    };
    read_config_bytes(ctx, sink, &raw);
}

/// Parses `LevelItem.txt` raw bytes matching `Server_Config.cpp::ReadLevelItemConfig` 1:1.
pub fn read_level_item_bytes(ctx: &mut RuntimeContext<'_>, raw: &[u8]) {
    ctx.state.level_items.clear();
    let mut cur = raw;
    while let Some(line) = next_fgets_chunk(&mut cur, 256) {
        let mut p = line;
        while p.first().is_some_and(|&b| b == b' ' || b == b'\t') {
            p = &p[1..];
        }
        if p.is_empty() || matches!(p[0], b'\n' | b'\r' | b'#') {
            continue;
        }
        let mut vals = [0i32; 10];
        let mut parsed = 0usize;
        let mut rest = p;
        for slot in &mut vals {
            let (tok, nxt) = next_ws_token(rest);
            let Some(v) = (!tok.is_empty()).then(|| parse_sscanf_int(tok, None)).flatten() else {
                break;
            };
            *slot = v;
            parsed += 1;
            rest = nxt;
        }
        if parsed < 4 {
            continue;
        }
        let (cls, kind, level, idx) = (vals[0], vals[1], vals[2], vals[3]);
        if !(0..=4).contains(&cls)
            || !(0..=4).contains(&kind)
            || !(0..400).contains(&level)
            || idx <= 0
            || idx >= MAX_ITEMLIST as i32
        {
            continue;
        }
        let item = Item::new(
            idx as i16,
            [
                ItemEffect {
                    effect: vals[4] as u8,
                    value: vals[5] as u8,
                },
                ItemEffect {
                    effect: vals[6] as u8,
                    value: vals[7] as u8,
                },
                ItemEffect {
                    effect: vals[8] as u8,
                    value: vals[9] as u8,
                },
            ],
        );
        let (cs, ce) = if cls == 4 { (0, 3) } else { (cls as usize, cls as usize) };
        let (ts, te) = if kind == 4 {
            (0, 3)
        } else {
            (kind as usize, kind as usize)
        };
        for c in cs..=ce {
            for t in ts..=te {
                ctx.state.push_level_item(c, t, level as usize, item);
            }
        }
    }
}

/// Loads `LevelItem.txt` (`Server_Config.cpp::ReadLevelItemConfig`).
pub fn read_level_item_config(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink) {
    let Some(raw) = sink.read_text_file("LevelItem.txt") else {
        sink.server_alert("no LevelItem.txt", "Error");
        return;
    };
    read_level_item_bytes(ctx, &raw);
}
