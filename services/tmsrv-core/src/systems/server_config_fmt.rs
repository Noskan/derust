//! Safe `gameconfig.txt` formatters & writers (`Server_Window.cpp::WriteGameConfig`).

use std::fmt::Write as _;

use crate::systems::runtime_soa::DIGITS2;
use crate::systems::runtime_state::{RuntimeContext, ServerRuntimeSink};

/// Formats `gameconfig.txt` matching `Server_Window.cpp::WriteGameConfig` byte-for-byte (scalar path).
#[must_use]
pub fn format_game_config_scalar(ctx: &RuntimeContext<'_>) -> Vec<u8> {
    let c = &ctx.state.config;
    let mut s = String::with_capacity(2560);
    let _ = writeln!(s, "Drop Item Event Settings:");
    let _ = writeln!(
        s,
        "   evindex {}   evdelete {}   evon {}   evitem {}   evrate {}   evstart {} {} {} {}",
        c.ev_index,
        c.ev_delete,
        c.ev_on,
        c.ev_item,
        c.ev_rate,
        c.ev_start_index,
        c.ev_current_index,
        c.ev_end_index,
        c.ev_notice
    );
    let _ = writeln!(s, "Etc Event Settings:");
    let _ = writeln!(
        s,
        "   double {}   deadpoint {}   dungeonevent {}   statsapphire {}    battleroyal {}",
        c.double_mode, c.dead_point, c.dungeon_event, c.stat_sapphire, c.br_item
    );
    let _ = writeln!(s, "Billing Settings:");
    let _ = writeln!(
        s,
        "   billmode {}   freeexp {}   charselbill {}    potioncount {}   partybonus {}   guildboard {}",
        c.billing, c.free_exp, c.char_sel_bill, c.potion_count, c.party_bonus, c.guild_board
    );
    let _ = writeln!(s, "Item Drop Bonus Settings:");
    for row in 0..4 {
        let p = 16 * row;
        let _ = writeln!(
            s,
            "   {:3} {:3} {:3} {:3} {:3} {:3} {:3} {:3}   {:3} {:3} {:3} {:3} {:3} {:3} {:3} {:3}",
            c.drop_bonus[p],
            c.drop_bonus[p + 1],
            c.drop_bonus[p + 2],
            c.drop_bonus[p + 3],
            c.drop_bonus[p + 4],
            c.drop_bonus[p + 5],
            c.drop_bonus[p + 6],
            c.drop_bonus[p + 7],
            c.drop_bonus[p + 8],
            c.drop_bonus[p + 9],
            c.drop_bonus[p + 10],
            c.drop_bonus[p + 11],
            c.drop_bonus[p + 12],
            c.drop_bonus[p + 13],
            c.drop_bonus[p + 14],
            c.drop_bonus[p + 15]
        );
    }
    let _ = writeln!(s, "Treasure Settings:");
    for tr in &c.treasures {
        let _ = write!(s, "{:<4} ", tr.source);
        for it in &tr.targets {
            let _ = write!(
                s,
                "  {:<4} {:2} {:2} {:2} {:2}   ",
                it.index, it.effects[0].effect, it.effects[0].value, it.effects[1].effect, it.effects[1].value
            );
        }
        s.push('\n');
        let _ = writeln!(
            s,
            "       {:<5}                {:<5}                {:<5}                {:<5}                {:<5}",
            tr.rates[0], tr.rates[1], tr.rates[2], tr.rates[3], tr.rates[4]
        );
    }
    let _ = writeln!(s, "Etc Settings:");
    let _ = writeln!(
        s,
        "   partydif {}   kefrastatus {}   GTorreHour {}    RVRHour {}    DropItem {}   BRHour {}   maxNightmare {}   PotionDelay {}",
        c.party_dif,
        c.kefra_live,
        c.g_torre_hour,
        c.rvr_hour,
        c.is_drop_item,
        c.br_hour,
        c.max_nightmare,
        c.potion_delay
    );
    s.into_bytes()
}

#[inline]
fn push_i32_dec(out: &mut Vec<u8>, v: i32) {
    if (0..100).contains(&v) {
        if v >= 10 {
            let idx = (v as usize) * 2;
            out.extend_from_slice(&DIGITS2[idx..idx + 2]);
        } else {
            out.push(b'0' + v as u8);
        }
        return;
    }
    let mut tmp = [0u8; 12];
    let mut pos = 12usize;
    let neg = v < 0;
    let mut uv = v.unsigned_abs();
    while uv >= 100 {
        let rem = (uv % 100) as usize;
        uv /= 100;
        pos -= 2;
        tmp[pos..pos + 2].copy_from_slice(&DIGITS2[rem * 2..rem * 2 + 2]);
    }
    if uv >= 10 {
        let rem = (uv as usize) * 2;
        pos -= 2;
        tmp[pos..pos + 2].copy_from_slice(&DIGITS2[rem..rem + 2]);
    } else {
        pos -= 1;
        tmp[pos] = b'0' + uv as u8;
    }
    if neg {
        pos -= 1;
        tmp[pos] = b'-';
    }
    out.extend_from_slice(&tmp[pos..]);
}

#[inline]
fn push_i32_padded(out: &mut Vec<u8>, v: i32, width: usize, left_align: bool) {
    let start = out.len();
    push_i32_dec(out, v);
    let written = out.len() - start;
    if written < width {
        let pad = width - written;
        if left_align {
            out.resize(out.len() + pad, b' ');
        } else {
            out.resize(out.len() + pad, b' ');
            out.copy_within(start..start + written, start + pad);
            out[start..start + pad].fill(b' ');
        }
    }
}

/// Fast zero-`core::fmt` byte formatter matching [`format_game_config_scalar`] byte-for-byte.
#[must_use]
pub fn format_game_config_fast(ctx: &RuntimeContext<'_>) -> Vec<u8> {
    let c = &ctx.state.config;
    let mut out = Vec::with_capacity(2560);
    out.extend_from_slice(b"Drop Item Event Settings:\n   evindex ");
    push_i32_dec(&mut out, c.ev_index);
    out.extend_from_slice(b"   evdelete ");
    push_i32_dec(&mut out, c.ev_delete);
    out.extend_from_slice(b"   evon ");
    push_i32_dec(&mut out, c.ev_on);
    out.extend_from_slice(b"   evitem ");
    push_i32_dec(&mut out, c.ev_item);
    out.extend_from_slice(b"   evrate ");
    push_i32_dec(&mut out, c.ev_rate);
    out.extend_from_slice(b"   evstart ");
    push_i32_dec(&mut out, c.ev_start_index);
    out.push(b' ');
    push_i32_dec(&mut out, c.ev_current_index);
    out.push(b' ');
    push_i32_dec(&mut out, c.ev_end_index);
    out.push(b' ');
    push_i32_dec(&mut out, c.ev_notice);
    out.extend_from_slice(b"\nEtc Event Settings:\n   double ");
    push_i32_dec(&mut out, c.double_mode);
    out.extend_from_slice(b"   deadpoint ");
    push_i32_dec(&mut out, c.dead_point);
    out.extend_from_slice(b"   dungeonevent ");
    push_i32_dec(&mut out, c.dungeon_event);
    out.extend_from_slice(b"   statsapphire ");
    push_i32_dec(&mut out, c.stat_sapphire);
    out.extend_from_slice(b"    battleroyal ");
    push_i32_dec(&mut out, c.br_item);
    out.extend_from_slice(b"\nBilling Settings:\n   billmode ");
    push_i32_dec(&mut out, c.billing);
    out.extend_from_slice(b"   freeexp ");
    push_i32_dec(&mut out, c.free_exp);
    out.extend_from_slice(b"   charselbill ");
    push_i32_dec(&mut out, c.char_sel_bill);
    out.extend_from_slice(b"    potioncount ");
    push_i32_dec(&mut out, c.potion_count);
    out.extend_from_slice(b"   partybonus ");
    push_i32_dec(&mut out, c.party_bonus);
    out.extend_from_slice(b"   guildboard ");
    push_i32_dec(&mut out, c.guild_board);
    out.extend_from_slice(b"\nItem Drop Bonus Settings:\n");
    for row in 0..4 {
        let p = 16 * row;
        out.extend_from_slice(b"   ");
        for col in 0..16 {
            if col == 8 {
                out.extend_from_slice(b"  ");
            }
            push_i32_padded(&mut out, c.drop_bonus[p + col], 3, false);
            if col < 15 {
                out.push(b' ');
            }
        }
        out.push(b'\n');
    }
    out.extend_from_slice(b"Treasure Settings:\n");
    for tr in &c.treasures {
        push_i32_padded(&mut out, i32::from(tr.source), 4, true);
        out.push(b' ');
        for it in &tr.targets {
            out.extend_from_slice(b"  ");
            push_i32_padded(&mut out, i32::from(it.index), 4, true);
            out.push(b' ');
            push_i32_padded(&mut out, i32::from(it.effects[0].effect), 2, false);
            out.push(b' ');
            push_i32_padded(&mut out, i32::from(it.effects[0].value), 2, false);
            out.push(b' ');
            push_i32_padded(&mut out, i32::from(it.effects[1].effect), 2, false);
            out.push(b' ');
            push_i32_padded(&mut out, i32::from(it.effects[1].value), 2, false);
            out.extend_from_slice(b"   ");
        }
        out.push(b'\n');
        out.extend_from_slice(b"       ");
        for (idx, r) in tr.rates.iter().enumerate() {
            push_i32_padded(&mut out, i32::from(*r), 5, true);
            if idx < 4 {
                out.extend_from_slice(b"                ");
            }
        }
        out.push(b'\n');
    }
    out.extend_from_slice(b"Etc Settings:\n   partydif ");
    push_i32_dec(&mut out, c.party_dif);
    out.extend_from_slice(b"   kefrastatus ");
    push_i32_dec(&mut out, c.kefra_live);
    out.extend_from_slice(b"   GTorreHour ");
    push_i32_dec(&mut out, c.g_torre_hour);
    out.extend_from_slice(b"    RVRHour ");
    push_i32_dec(&mut out, c.rvr_hour);
    out.extend_from_slice(b"    DropItem ");
    push_i32_dec(&mut out, c.is_drop_item);
    out.extend_from_slice(b"   BRHour ");
    push_i32_dec(&mut out, c.br_hour);
    out.extend_from_slice(b"   maxNightmare ");
    push_i32_dec(&mut out, c.max_nightmare);
    out.extend_from_slice(b"   PotionDelay ");
    push_i32_dec(&mut out, c.potion_delay);
    out.push(b'\n');
    out
}

/// Writes `gameconfig.txt` when `config_ready != 0` (`Server_Window.cpp::WriteGameConfig`).
pub fn write_game_config(ctx: &RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink, fast: bool) {
    if ctx.state.config_ready == 0 {
        return;
    }
    let bytes = if fast {
        format_game_config_fast(ctx)
    } else {
        format_game_config_scalar(ctx)
    };
    let _ = sink.write_text_file("gameconfig.txt", &bytes);
}
