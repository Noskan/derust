//! Binary XOR codecs for `ItemList.bin`, `ExtraItem.bin`, and `SkillData.bin` (`BaseLoaders.cpp:42-252`).

use crate::tables::item_list::{ItemList, ItemListEntry, StaticEffect};
use crate::tables::spell::{Spell, SpellTable};
use crate::tables::{ITEMNAME_LENGTH, MAX_ITEMLIST, MAX_SPELL_LIST, MAX_STATICEFFECT};

use super::{get_sum2_simd, xor_bytes_scalar, xor_bytes_simd};

/// Serialized size of a single `STRUCT_ITEMLIST` wire record (`140` bytes).
pub const ITEMLIST_RECORD_BYTES: usize = 140;
/// Serialized size of a single `STRUCT_SPELL` wire record (`96` bytes).
pub const SPELL_RECORD_BYTES: usize = 96;

#[inline]
fn rd_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Decodes a single 140-byte `STRUCT_ITEMLIST` wire record and populates `compact_effects`.
#[must_use]
pub fn decode_item_list_entry(raw: &[u8]) -> ItemListEntry {
    let mut e = ItemListEntry::default();
    if raw.len() < ITEMLIST_RECORD_BYTES {
        return e;
    }
    e.name.copy_from_slice(&raw[..ITEMNAME_LENGTH]);
    e.index_mesh = rd_i16(raw, 64);
    e.index_texture = rd_i16(raw, 66);
    e.index_visual_effect = rd_i16(raw, 68);
    e.req_lvl = rd_i16(raw, 70);
    e.req_str = rd_i16(raw, 72);
    e.req_int = rd_i16(raw, 74);
    e.req_dex = rd_i16(raw, 76);
    e.req_con = rd_i16(raw, 78);
    let mut clen = 0usize;
    for j in 0..MAX_STATICEFFECT {
        let base = 80 + j * 4;
        let se = StaticEffect {
            effect: rd_i16(raw, base),
            value: rd_i16(raw, base + 2),
        };
        e.effects[j] = se;
        if se.effect != 0 {
            e.compact_effects[clen] = se;
            clen += 1;
        }
    }
    e.compact_len = clen as u8;
    e.price = rd_i32(raw, 128);
    e.unique = rd_i16(raw, 132);
    e.pos = rd_i16(raw, 134);
    e.extra = rd_i16(raw, 136);
    e.grade = rd_i16(raw, 138);
    e
}

/// Encodes an [`ItemListEntry`] into its canonical 140-byte `STRUCT_ITEMLIST` wire buffer.
pub fn encode_item_list_entry(entry: &ItemListEntry, out: &mut [u8]) {
    out[..ITEMLIST_RECORD_BYTES].fill(0);
    out[..ITEMNAME_LENGTH].copy_from_slice(&entry.name);
    wr_i16(out, 64, entry.index_mesh);
    wr_i16(out, 66, entry.index_texture);
    wr_i16(out, 68, entry.index_visual_effect);
    wr_i16(out, 70, entry.req_lvl);
    wr_i16(out, 72, entry.req_str);
    wr_i16(out, 74, entry.req_int);
    wr_i16(out, 76, entry.req_dex);
    wr_i16(out, 78, entry.req_con);
    for j in 0..MAX_STATICEFFECT {
        let base = 80 + j * 4;
        wr_i16(out, base, entry.effects[j].effect);
        wr_i16(out, base + 2, entry.effects[j].value);
    }
    wr_i32(out, 128, entry.price);
    wr_i16(out, 132, entry.unique);
    wr_i16(out, 134, entry.pos);
    wr_i16(out, 136, entry.extra);
    wr_i16(out, 138, entry.grade);
}

/// Decodes a `0x5A`-XOR'd `ItemList.bin` payload (`>= 6500 * 140` bytes) and returns `(ItemList, sum)`.
pub fn decode_item_list_bin(enc: &[u8], use_soa: bool) -> Result<(ItemList, i32), &'static str> {
    let payload_len = MAX_ITEMLIST * ITEMLIST_RECORD_BYTES;
    if enc.len() < payload_len {
        return Err("ItemList.bin truncated");
    }
    let mut plain = enc[..payload_len].to_vec();
    if use_soa {
        xor_bytes_simd(&mut plain, 0x5A);
    } else {
        xor_bytes_scalar(&mut plain, 0x5A);
    }
    let sum = get_sum2_simd(&plain);
    let mut list = ItemList::new();
    for (dst, chunk) in list
        .entries_mut()
        .iter_mut()
        .zip(plain.as_chunks::<ITEMLIST_RECORD_BYTES>().0.iter())
    {
        *dst = decode_item_list_entry(chunk);
    }
    Ok((list, sum))
}

/// Encodes an [`ItemList`] to `0x5A`-XOR'd `ItemList.bin` wire bytes (`(bytes, sum)`).
#[must_use]
pub fn encode_item_list_bin(list: &ItemList, rng_nonce: i32, use_soa: bool) -> (Vec<u8>, i32) {
    let payload_len = MAX_ITEMLIST * ITEMLIST_RECORD_BYTES;
    let mut buf = vec![0u8; payload_len + 4];
    for idx in 0..MAX_ITEMLIST {
        if let Some(entry) = list.get(idx as i32) {
            encode_item_list_entry(
                entry,
                &mut buf[idx * ITEMLIST_RECORD_BYTES..(idx + 1) * ITEMLIST_RECORD_BYTES],
            );
        }
    }
    let sum = get_sum2_simd(&buf[..payload_len]);
    if use_soa {
        xor_bytes_simd(&mut buf[..payload_len], 0x5A);
    } else {
        xor_bytes_scalar(&mut buf[..payload_len], 0x5A);
    }
    buf[payload_len..].copy_from_slice(&rng_nonce.to_le_bytes());
    (buf, sum)
}

/// Overlays `(i16 idx, 140-byte STRUCT_ITEMLIST)` records from `ExtraItem.bin` (`BaseLoaders.cpp:207-232`).
pub fn apply_extra_item_bin(raw: &[u8], list: &mut ItemList) -> usize {
    let stride = 2 + ITEMLIST_RECORD_BYTES;
    let mut applied = 0usize;
    for chunk in raw.chunks_exact(stride) {
        let idx = rd_i16(chunk, 0);
        if idx > 0 && (idx as usize) < MAX_ITEMLIST {
            list.entries_mut()[idx as usize] = decode_item_list_entry(&chunk[2..]);
            applied += 1;
        }
    }
    applied
}

/// Decodes `0x5A`-XOR'd `SkillData.bin` payload (`BaseLoaders.cpp::BASE_ReadSkillBin`).
pub fn decode_skill_bin(enc: &[u8]) -> Result<(SpellTable, i32), &'static str> {
    let payload_len = MAX_SPELL_LIST * SPELL_RECORD_BYTES;
    if enc.len() < payload_len {
        return Err("SkillData.bin truncated");
    }
    let mut plain = enc[..payload_len].to_vec();
    xor_bytes_simd(&mut plain, 0x5A);
    let sum = get_sum2_simd(&plain);
    let mut table = SpellTable::default();
    for (dst, raw) in table
        .as_mut_slice()
        .iter_mut()
        .zip(plain.as_chunks::<SPELL_RECORD_BYTES>().0.iter())
    {
        *dst = Spell {
            skill_point: rd_i32(raw, 0),
            target_type: rd_i32(raw, 4),
            mana_spent: rd_i32(raw, 8),
            delay: rd_i32(raw, 12),
            range: rd_i32(raw, 16),
            instance_type: rd_i32(raw, 20),
            instance_value: rd_i32(raw, 24),
            tick_type: rd_i32(raw, 28),
            tick_value: rd_i32(raw, 32),
            affect_type: rd_i32(raw, 36),
            affect_value: rd_i32(raw, 40),
            affect_time: rd_i32(raw, 44),
            act1: std::array::from_fn(|k| raw[48 + k] as i8),
            act2: std::array::from_fn(|k| raw[56 + k] as i8),
            instance_attribute: rd_i32(raw, 64),
            tick_attribute: rd_i32(raw, 68),
            aggressive: rd_i32(raw, 72),
            max_target: rd_i32(raw, 76),
            b_party: rd_i32(raw, 80),
            affect_resist: rd_i32(raw, 84),
            passive: rd_i32(raw, 88),
            force_damage: rd_i32(raw, 92),
        };
    }
    Ok((table, sum))
}

/// Encodes [`SpellTable`] into `0x5A`-XOR'd `SkillData.bin` wire bytes (`(bytes, sum)`).
#[must_use]
pub fn encode_skill_bin(table: &SpellTable, rng_nonce: i32) -> (Vec<u8>, i32) {
    let payload_len = MAX_SPELL_LIST * SPELL_RECORD_BYTES;
    let mut buf = vec![0u8; payload_len + 4];
    for (sp, out) in table
        .as_slice()
        .iter()
        .zip(buf[..payload_len].as_chunks_mut::<SPELL_RECORD_BYTES>().0.iter_mut())
    {
        wr_i32(out, 0, sp.skill_point);
        wr_i32(out, 4, sp.target_type);
        wr_i32(out, 8, sp.mana_spent);
        wr_i32(out, 12, sp.delay);
        wr_i32(out, 16, sp.range);
        wr_i32(out, 20, sp.instance_type);
        wr_i32(out, 24, sp.instance_value);
        wr_i32(out, 28, sp.tick_type);
        wr_i32(out, 32, sp.tick_value);
        wr_i32(out, 36, sp.affect_type);
        wr_i32(out, 40, sp.affect_value);
        wr_i32(out, 44, sp.affect_time);
        for k in 0..8 {
            out[48 + k] = sp.act1[k] as u8;
            out[56 + k] = sp.act2[k] as u8;
        }
        wr_i32(out, 64, sp.instance_attribute);
        wr_i32(out, 68, sp.tick_attribute);
        wr_i32(out, 72, sp.aggressive);
        wr_i32(out, 76, sp.max_target);
        wr_i32(out, 80, sp.b_party);
        wr_i32(out, 84, sp.affect_resist);
        wr_i32(out, 88, sp.passive);
        wr_i32(out, 92, sp.force_damage);
    }
    let sum = get_sum2_simd(&buf[..payload_len]);
    xor_bytes_simd(&mut buf[..payload_len], 0x5A);
    buf[payload_len..].copy_from_slice(&rng_nonce.to_le_bytes());
    (buf, sum)
}
