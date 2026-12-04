//! Wire packet reader and client-to-server packet encoders matching `Scenario.h` / `Basedef.h`.

use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::types::Item;
use tmsrv_core::packets::write_header;
use tmsrv_core::tables::client_message_tables::APP_VERSION;

pub const OP_MESSAGE_PANEL: i16 = 0x0101;
pub const OP_SHOP_LIST: i16 = 0x017C;
pub const OP_SEND_ITEM: i16 = 0x0182;
pub const OP_ACCOUNT_LOGIN: i16 = 0x020D;
pub const OP_CHARACTER_LOGIN: i16 = 0x0213;
pub const OP_APPLY_BONUS: i16 = 0x0277;
pub const OP_REQ_SHOP_LIST: i16 = 0x027B;
pub const OP_QUEST: i16 = 0x028B;
pub const OP_REQ_TELEPORT: i16 = 0x0290;
pub const OP_MESSAGE_CHAT: i16 = 0x0333;
pub const OP_MESSAGE_WHISPER: i16 = 0x0334;
pub const OP_CNF_MOB_KILL: i16 = 0x0338;
pub const OP_ATTACK: i16 = 0x0367;
pub const OP_ACTION: i16 = 0x036C;
pub const OP_USE_ITEM: i16 = 0x0373;
pub const OP_TRADING_ITEM: i16 = 0x0376;
pub const OP_BUY: i16 = 0x0379;
pub const OP_SELL: i16 = 0x037A;
pub const OP_ATTACK_ONE: i16 = 0x039D;
pub const OP_ATTACK_TWO: i16 = 0x039E;
pub const OP_COMBINE_COMPLETE: i16 = 0x03A7;

/// Decrypted packet exchanged between `TmWorld`, simulated players, and `FakeDb`.
#[derive(Debug, Clone)]
pub struct Packet {
    pub bytes: Vec<u8>,
}

impl Packet {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    #[must_use]
    pub fn opcode(&self) -> i16 {
        self.rd_i16(4)
    }

    #[must_use]
    pub fn id(&self) -> i16 {
        self.rd_i16(6)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    #[must_use]
    pub fn rd_u8(&self, off: usize) -> u8 {
        self.bytes.get(off).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn rd_i16(&self, off: usize) -> i16 {
        if off + 2 > self.bytes.len() {
            return 0;
        }
        i16::from_le_bytes([self.bytes[off], self.bytes[off + 1]])
    }

    #[must_use]
    pub fn rd_u16(&self, off: usize) -> u16 {
        if off + 2 > self.bytes.len() {
            return 0;
        }
        u16::from_le_bytes([self.bytes[off], self.bytes[off + 1]])
    }

    #[must_use]
    pub fn rd_i32(&self, off: usize) -> i32 {
        if off + 4 > self.bytes.len() {
            return 0;
        }
        i32::from_le_bytes([
            self.bytes[off],
            self.bytes[off + 1],
            self.bytes[off + 2],
            self.bytes[off + 3],
        ])
    }

    #[must_use]
    pub fn rd_item(&self, off: usize) -> Item {
        if off + 8 > self.bytes.len() {
            return Item::empty();
        }
        decode_item(&self.bytes[off..off + 8])
    }

    /// Reads a NUL-terminated raw Latin-1 string slice at `[off..off+max]` preserving raw byte values 0..255.
    #[must_use]
    pub fn cstr_latin1(&self, off: usize, max: usize) -> String {
        if off >= self.bytes.len() {
            return String::new();
        }
        let slice = &self.bytes[off..(off + max).min(self.bytes.len())];
        latin1_cstr(slice)
    }
}

/// Converts a NUL-terminated byte slice directly to a `String` using 1:1 Latin-1 codepoints.
#[must_use]
pub fn latin1_cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|&b| char::from(b)).collect()
}

/// Writes `text` (truncated to `dst.len() - 1`) into NUL-padded fixed buffer `dst`.
pub fn write_cstr(dst: &mut [u8], text: &str) {
    dst.fill(0);
    let max = dst.len().saturating_sub(1);
    let src = text.as_bytes();
    let n = src.len().min(max);
    dst[..n].copy_from_slice(&src[..n]);
}

#[must_use]
pub fn encode_standard(opcode: i16, id: i16, tick: u32) -> Vec<u8> {
    let mut b = vec![0u8; 12];
    write_header(&mut b, 12, opcode, id, tick);
    b
}

#[must_use]
pub fn encode_standard_parm(opcode: i16, id: i16, tick: u32, parm: i32) -> Vec<u8> {
    let mut b = vec![0u8; 16];
    write_header(&mut b, 16, opcode, id, tick);
    b[12..16].copy_from_slice(&parm.to_le_bytes());
    b
}

#[must_use]
pub fn encode_standard_parm2(opcode: i16, id: i16, tick: u32, parm1: i32, parm2: i32) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    write_header(&mut b, 20, opcode, id, tick);
    b[12..16].copy_from_slice(&parm1.to_le_bytes());
    b[16..20].copy_from_slice(&parm2.to_le_bytes());
    b
}

#[must_use]
pub fn encode_standard_parm3(opcode: i16, id: i16, tick: u32, p1: i32, p2: i32, p3: i32) -> Vec<u8> {
    let mut b = vec![0u8; 24];
    write_header(&mut b, 24, opcode, id, tick);
    b[12..16].copy_from_slice(&p1.to_le_bytes());
    b[16..20].copy_from_slice(&p2.to_le_bytes());
    b[20..24].copy_from_slice(&p3.to_le_bytes());
    b
}

#[must_use]
pub fn encode_account_login(id: i16, tick: u32, account: &str, pass: &str, mac0: u32) -> Vec<u8> {
    let mut b = vec![0u8; 120];
    write_header(&mut b, 120, OP_ACCOUNT_LOGIN, id, tick);
    write_cstr(&mut b[12..24], pass);
    write_cstr(&mut b[28..44], account);
    b[96..100].copy_from_slice(&APP_VERSION.to_le_bytes());
    b[104..108].copy_from_slice(&mac0.to_le_bytes());
    b
}

#[must_use]
pub fn encode_char_login(id: i16, tick: u32, slot: i32) -> Vec<u8> {
    let mut b = vec![0u8; 36];
    write_header(&mut b, 36, OP_CHARACTER_LOGIN, id, tick);
    b[12..16].copy_from_slice(&slot.to_le_bytes());
    b
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_action(id: i16, tick: u32, pos_x: i16, pos_y: i16, target_x: i16, target_y: i16, speed: i32) -> Vec<u8> {
    let mut b = vec![0u8; 52];
    write_header(&mut b, 52, OP_ACTION, id, tick);
    b[12..14].copy_from_slice(&pos_x.to_le_bytes());
    b[14..16].copy_from_slice(&pos_y.to_le_bytes());
    b[16..20].copy_from_slice(&speed.to_le_bytes());
    b[48..50].copy_from_slice(&target_x.to_le_bytes());
    b[50..52].copy_from_slice(&target_y.to_le_bytes());
    b
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_attack_one(
    id: i16,
    tick: u32,
    pos_x: u16,
    pos_y: u16,
    target_x: u16,
    target_y: u16,
    target_id: u16,
    skill: i16,
) -> Vec<u8> {
    let mut b = vec![0u8; 72];
    write_header(&mut b, 72, OP_ATTACK_ONE, id, tick);
    b[34..36].copy_from_slice(&pos_x.to_le_bytes());
    b[36..38].copy_from_slice(&pos_y.to_le_bytes());
    b[38..40].copy_from_slice(&target_x.to_le_bytes());
    b[40..42].copy_from_slice(&target_y.to_le_bytes());
    b[42..44].copy_from_slice(&(id as u16).to_le_bytes());
    b[46] = 4; // Motion = 4
    b[56..58].copy_from_slice(&skill.to_le_bytes());
    b[60..62].copy_from_slice(&target_id.to_le_bytes());
    b[64..68].copy_from_slice(&(-2i32).to_le_bytes());
    b
}

#[must_use]
pub fn encode_chat(id: i16, tick: u32, text: &str) -> Vec<u8> {
    let mut b = vec![0u8; 140];
    write_header(&mut b, 140, OP_MESSAGE_CHAT, id, tick);
    write_cstr(&mut b[12..108], text);
    b
}

#[must_use]
pub fn encode_whisper(id: i16, tick: u32, name: &str, arg: &str) -> Vec<u8> {
    let mut b = vec![0u8; 160];
    write_header(&mut b, 160, OP_MESSAGE_WHISPER, id, tick);
    write_cstr(&mut b[12..28], name);
    write_cstr(&mut b[28..124], arg);
    b
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_use_item(
    id: i16,
    tick: u32,
    sour_type: i32,
    sour_pos: i32,
    dest_type: i32,
    dest_pos: i32,
    grid_x: u16,
    grid_y: u16,
) -> Vec<u8> {
    let mut b = vec![0u8; 36];
    write_header(&mut b, 36, OP_USE_ITEM, id, tick);
    b[12..16].copy_from_slice(&sour_type.to_le_bytes());
    b[16..20].copy_from_slice(&sour_pos.to_le_bytes());
    b[20..24].copy_from_slice(&dest_type.to_le_bytes());
    b[24..28].copy_from_slice(&dest_pos.to_le_bytes());
    b[28..30].copy_from_slice(&grid_x.to_le_bytes());
    b[30..32].copy_from_slice(&grid_y.to_le_bytes());
    b
}

#[must_use]
pub fn encode_trading_item(id: i16, tick: u32, src_type: u8, src_pos: u8, dst_type: u8, dst_pos: u8) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    write_header(&mut b, 20, OP_TRADING_ITEM, id, tick);
    b[12] = dst_type;
    b[13] = dst_pos;
    b[14] = src_type;
    b[15] = src_pos;
    b
}

#[must_use]
pub fn encode_open_shop(id: i16, tick: u32, npc: u16) -> Vec<u8> {
    let mut b = vec![0u8; 16];
    write_header(&mut b, 16, OP_REQ_SHOP_LIST, id, tick);
    b[12..14].copy_from_slice(&npc.to_le_bytes());
    b
}

#[must_use]
pub fn encode_buy(id: i16, tick: u32, npc: u16, shop_slot: i16, carry_pos: i16) -> Vec<u8> {
    let mut b = vec![0u8; 24];
    write_header(&mut b, 24, OP_BUY, id, tick);
    b[12..14].copy_from_slice(&npc.to_le_bytes());
    b[14..16].copy_from_slice(&shop_slot.to_le_bytes());
    b[16..18].copy_from_slice(&carry_pos.to_le_bytes());
    b
}

#[must_use]
pub fn encode_sell(id: i16, tick: u32, npc: u16, my_type: i16, my_pos: i16) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    write_header(&mut b, 20, OP_SELL, id, tick);
    b[12..14].copy_from_slice(&npc.to_le_bytes());
    b[14..16].copy_from_slice(&my_type.to_le_bytes());
    b[16..18].copy_from_slice(&my_pos.to_le_bytes());
    b
}

#[must_use]
pub fn encode_apply_bonus(id: i16, tick: u32, bonus_type: i16, detail: i16, target_id: u16) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    write_header(&mut b, 20, OP_APPLY_BONUS, id, tick);
    b[12..14].copy_from_slice(&bonus_type.to_le_bytes());
    b[14..16].copy_from_slice(&detail.to_le_bytes());
    b[16..18].copy_from_slice(&target_id.to_le_bytes());
    b
}

#[must_use]
pub fn encode_combine_item(id: i16, tick: u32, opcode: u16, items: &[Item], inven_pos: &[i8; 8]) -> Vec<u8> {
    let mut b = vec![0u8; 84];
    write_header(&mut b, 84, opcode as i16, id, tick);
    for (i, it) in items.iter().take(8).enumerate() {
        encode_item(it, &mut b[12 + i * 8..20 + i * 8]);
    }
    for (i, &pos) in inven_pos.iter().enumerate() {
        b[76 + i] = pos as u8;
    }
    b
}
