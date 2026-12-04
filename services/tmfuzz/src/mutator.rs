//! Byte-level and protocol-aware mutation operators for `sock` and `client` fuzzing.

use dbsrv_core::protocol::{INITCODE, MAX_MESSAGE_SIZE};

use crate::client_target::K_TYPES;
use crate::rng::FuzzRng;

const INTERESTING_U8: &[u8] = &[0, 1, 2, 4, 12, 16, 32, 63, 64, 127, 128, 254, 255];
const INTERESTING_U16: &[u16] = &[
    0,
    1,
    2,
    4,
    11,
    12,
    13,
    16,
    32,
    64,
    120,
    255,
    256,
    512,
    1000,
    1758,
    4095,
    4096,
    MAX_MESSAGE_SIZE as u16,
    (MAX_MESSAGE_SIZE as u16).saturating_add(1),
    0x7FFF,
    0x8000,
    0xFFFF,
];
const INTERESTING_U32: &[u32] = &[0, 1, 12, 1758, 65_535, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF, INITCODE];

/// Mutates `buf` in place using stacked byte-level, arithmetic, splice, and dictionary mutations.
pub fn mutate_bytes(buf: &mut Vec<u8>, corpus: &[Vec<u8>], rng: &mut FuzzRng, max_len: usize, client_aware: bool) {
    let stack = 1 + rng.gen_range(6);
    for _ in 0..stack {
        if buf.is_empty() {
            let n = 1 + rng.gen_range(32.min(max_len.max(1)));
            buf.resize_with(n, || rng.next_u8());
            continue;
        }
        let op = rng.gen_range(if client_aware { 12 } else { 10 });
        match op {
            0 => flip_bit(buf, rng),
            1 => replace_interesting_byte(buf, rng),
            2 => replace_interesting_u16(buf, rng),
            3 => replace_interesting_u32(buf, rng),
            4 => add_sub_byte(buf, rng),
            5 => insert_random_bytes(buf, rng, max_len),
            6 => delete_range(buf, rng),
            7 => duplicate_slice(buf, rng, max_len),
            8 => splice_from_corpus(buf, corpus, rng, max_len),
            9 => overwrite_random_slice(buf, rng),
            10 => inject_client_packet_record(buf, rng, max_len),
            _ => flip_client_stage_or_opcode(buf, rng),
        }
    }
    if buf.len() > max_len {
        buf.truncate(max_len);
    }
}

fn flip_bit(buf: &mut [u8], rng: &mut FuzzRng) {
    let idx = rng.gen_range(buf.len());
    let bit = 1u8 << rng.gen_range(8);
    buf[idx] ^= bit;
}

fn replace_interesting_byte(buf: &mut [u8], rng: &mut FuzzRng) {
    let idx = rng.gen_range(buf.len());
    buf[idx] = INTERESTING_U8[rng.gen_range(INTERESTING_U8.len())];
}

fn replace_interesting_u16(buf: &mut [u8], rng: &mut FuzzRng) {
    if buf.len() < 2 {
        return;
    }
    let idx = rng.gen_range(buf.len() - 1);
    let val = if rng.one_in(2) {
        INTERESTING_U16[rng.gen_range(INTERESTING_U16.len())]
    } else {
        K_TYPES[rng.gen_range(K_TYPES.len())]
    };
    buf[idx..idx + 2].copy_from_slice(&val.to_le_bytes());
}

fn replace_interesting_u32(buf: &mut [u8], rng: &mut FuzzRng) {
    if buf.len() < 4 {
        return;
    }
    let idx = rng.gen_range(buf.len() - 3);
    let val = INTERESTING_U32[rng.gen_range(INTERESTING_U32.len())];
    buf[idx..idx + 4].copy_from_slice(&val.to_le_bytes());
}

fn add_sub_byte(buf: &mut [u8], rng: &mut FuzzRng) {
    let idx = rng.gen_range(buf.len());
    let delta = (1 + rng.gen_range(35)) as u8;
    buf[idx] = if rng.one_in(2) {
        buf[idx].wrapping_add(delta)
    } else {
        buf[idx].wrapping_sub(delta)
    };
}

fn insert_random_bytes(buf: &mut Vec<u8>, rng: &mut FuzzRng, max_len: usize) {
    let avail = max_len.saturating_sub(buf.len());
    if avail == 0 {
        return;
    }
    let add = (1 + rng.gen_range(32)).min(avail);
    let pos = rng.gen_range(buf.len() + 1);
    let fill_zero = rng.one_in(3);
    let mut chunk = Vec::with_capacity(add);
    for _ in 0..add {
        chunk.push(if fill_zero { 0 } else { rng.next_u8() });
    }
    buf.splice(pos..pos, chunk);
}

fn delete_range(buf: &mut Vec<u8>, rng: &mut FuzzRng) {
    if buf.len() <= 1 {
        return;
    }
    let start = rng.gen_range(buf.len());
    let max_del = (buf.len() - start).clamp(1, 64);
    let del = 1 + rng.gen_range(max_del);
    buf.drain(start..start + del);
}

fn duplicate_slice(buf: &mut Vec<u8>, rng: &mut FuzzRng, max_len: usize) {
    let avail = max_len.saturating_sub(buf.len());
    if avail == 0 || buf.is_empty() {
        return;
    }
    let start = rng.gen_range(buf.len());
    let len = (1 + rng.gen_range((buf.len() - start).min(64))).min(avail);
    let slice = buf[start..start + len].to_vec();
    let dst = rng.gen_range(buf.len() + 1);
    buf.splice(dst..dst, slice);
}

fn splice_from_corpus(buf: &mut Vec<u8>, corpus: &[Vec<u8>], rng: &mut FuzzRng, max_len: usize) {
    if corpus.is_empty() {
        return;
    }
    let other = &corpus[rng.gen_range(corpus.len())];
    if other.is_empty() {
        return;
    }
    let cut_a = rng.gen_range(buf.len() + 1);
    let cut_b = rng.gen_range(other.len());
    buf.truncate(cut_a);
    let take = (other.len() - cut_b).min(max_len.saturating_sub(buf.len()));
    buf.extend_from_slice(&other[cut_b..cut_b + take]);
}

fn overwrite_random_slice(buf: &mut [u8], rng: &mut FuzzRng) {
    let start = rng.gen_range(buf.len());
    let len = 1 + rng.gen_range((buf.len() - start).min(32));
    if rng.one_in(3) {
        let fill = if rng.one_in(2) { 0x00 } else { 0xFF };
        buf[start..start + len].fill(fill);
    } else {
        for b in &mut buf[start..start + len] {
            *b = rng.next_u8();
        }
    }
}

fn inject_client_packet_record(buf: &mut Vec<u8>, rng: &mut FuzzRng, max_len: usize) {
    let pick = if rng.one_in(8) {
        255u8
    } else {
        rng.gen_range(K_TYPES.len()) as u8
    };
    let opcode = if pick == 255 {
        rng.next_u16()
    } else {
        K_TYPES[usize::from(pick)]
    };
    let min_body = tmsrv_core::netguard::packet_sizes::client_message_min_size(opcode).saturating_sub(12);
    let body_len = if rng.one_in(3) { rng.gen_range(256) } else { min_body };
    let header_len = if pick == 255 { 6 } else { 4 };
    if buf.len() + header_len + body_len > max_len {
        return;
    }
    buf.push(pick);
    if pick == 255 {
        buf.extend_from_slice(&opcode.to_le_bytes());
    }
    buf.push(rng.next_u8() % 40);
    buf.extend_from_slice(&(body_len as u16).to_le_bytes());
    let start = buf.len();
    buf.resize(start + body_len, 0);
    if !rng.one_in(2) {
        for b in &mut buf[start..] {
            *b = rng.next_u8();
        }
    }
}

fn flip_client_stage_or_opcode(buf: &mut [u8], rng: &mut FuzzRng) {
    if buf.is_empty() {
        return;
    }
    if rng.one_in(2) || buf.len() < 2 {
        buf[0] = rng.gen_range(4) as u8;
    } else {
        buf[1] = rng.gen_range(K_TYPES.len()) as u8;
    }
}
