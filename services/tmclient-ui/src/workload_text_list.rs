//! Deterministic Workload 1 (`STextState` comma/brightness formatting and `ListBoxModel`
//! FIFO ring/word-wrap/delete operations) mirroring `bench_parity_legacy.cpp` 1:1.

use crate::listbox_model::ListBoxItemData;
use crate::text_format::{CommaMode, copy_cstr, write_padded_i64};
use crate::workload::{FnvHash, Lcg, Wave6Rig};

/// Runs Workload 1 across 24 `SText` and `SListBox` operations.
pub fn run_workload_1(rng: &mut Lcg, rig: &mut Wave6Rig, h: &mut FnvHash) {
    rig.work_list.editable = rng.range(0, 1);
    rig.work_list.set_time = rng.range(0, 1) as u32;

    for step in 0..24_i32 {
        let comma_mode = CommaMode::from_raw(rng.range(0, 2) as i8);
        let check_zero = rng.range(0, 1);
        let bright = 40 + rng.range(0, 3) * 20;
        let r = rng.range(20, 250) as u32;
        let g = rng.range(20, 250) as u32;
        let b = rng.range(20, 250) as u32;
        let col = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        let kind = rng.range(0, 5);
        let mut buf = [0_u8; 128];
        match kind {
            0 => {
                let n = write_padded_i64(&mut buf[..120], i64::from(rng.range(0, 999_999_999)), 0, b' ');
                buf[n] = 0;
            }
            1 => {
                buf[..3].fill(b' ');
                let n = write_padded_i64(&mut buf[3..120], i64::from(rng.range(1000, 95_000_000)), 0, b' ');
                buf[3 + n] = 0;
            }
            2 => {
                copy_cstr(&mut buf, b"_");
            }
            3 => {
                copy_cstr(&mut buf, b"0");
            }
            4 => {
                let mut p = copy_cstr(&mut buf[..64], b"Item_Divino_");
                p += write_padded_i64(&mut buf[p..96], i64::from(rng.range(1, 99)), 0, b' ');
                p += copy_cstr(&mut buf[p..], b"_+9");
                buf[p] = 0;
            }
            _ => {
                // GCC x86_64 SysV ABI evaluates variadic snprintf arguments right-to-left:
                let b_num = rng.range(10, 999);
                let a = rng.range(10, 999);
                let mut p = write_padded_i64(&mut buf[..32], i64::from(a), 0, b' ');
                buf[p] = b'_';
                p += 1;
                p += write_padded_i64(&mut buf[p..64], i64::from(b_num), 0, b' ');
                buf[p] = 0;
            }
        }

        rig.work_text.comma_mode = comma_mode;
        rig.work_text.set_text_color(col, bright);
        rig.work_text.set_text(Some(&buf), check_zero);

        h.cstr(&rig.work_text.primary);
        h.cstr(&rig.work_text.seg2);
        h.cstr(&rig.work_text.seg3);
        h.cstr(&rig.work_text.seg4);
        for &fc in &rig.work_text.font_colors {
            h.u32(fc);
        }
        h.i32(rig.work_text.check_zero);

        let list_op = rng.range(0, 3);
        if list_op == 0 {
            let mut lbuf = [0_u8; 64];
            let mut p = copy_cstr(&mut lbuf[..20], b"Linha_");
            p += write_padded_i64(&mut lbuf[p..36], i64::from(step), 0, b' ');
            lbuf[p] = b'_';
            p += 1;
            p += write_padded_i64(&mut lbuf[p..56], i64::from(rng.range(10, 99)), 0, b' ');
            lbuf[p] = 0;
            rig.work_list.add_item(ListBoxItemData::new_text(&lbuf, col), 123_456);
        } else if list_op == 1 {
            let max_len = (22 + rng.range(0, 14)) as usize;
            rig.work_list.add_wrapped_text(
                b"Mensagem longa do servidor WYD para testar quebra automatica de linhas no chat",
                col,
                max_len,
                123_456,
            );
        } else if list_op == 2 {
            let idx = rng.range(-1, rig.work_list.num_items());
            h.i32(rig.work_list.delete_item(idx));
        } else if rig.work_list.num_items() > 0 {
            let idx = rng.range(0, rig.work_list.num_items() - 1);
            h.i32(rig.work_list.delete_item(idx));
        }

        h.i32(rig.work_list.num_items());
        h.i32(rig.work_list.start_item_index);
        h.i32(rig.work_list.scroll_max);
        h.i32(rig.work_list.scroll_cur);
        for it in &rig.work_list.items {
            h.cstr(&it.text);
            h.u32(it.color);
            h.u32(it.timestamp);
        }
    }
}
