//! Wire-exact binary packet encoders for `SGrid` inventory, shop, skill-belt, and whisper messages.

/// `MSG_REQShopList_Opcode` (`0x27B`).
pub const OPCODE_REQ_SHOPLIST: u16 = 0x27B;
/// `MSG_RequestCapsuleInfo_Opcode` (`0x2CD`).
pub const OPCODE_REQ_CAPSULE_INFO: u16 = 0x2CD;
/// `MSG_DeleteItem_Opcode` (`0x2E4`).
pub const OPCODE_DELETE_ITEM: u16 = 0x2E4;
/// `MSG_MessageWhisper_Opcode` (`0x334`).
pub const OPCODE_MESSAGE_WHISPER: u16 = 0x334;
/// `MSG_UseItem_Opcode` (`0x373`).
pub const OPCODE_USE_ITEM: u16 = 0x373;
/// `MSG_SwapItem_Opcode` (`0x376`).
pub const OPCODE_SWAP_ITEM: u16 = 0x376;
/// `MSG_SetShortSkill_Opcode` (`0x378`).
pub const OPCODE_SET_SHORT_SKILL: u16 = 0x378;
/// `MSG_Buy_Opcode` (`0x379`).
pub const OPCODE_BUY: u16 = 0x379;
/// `MSG_Sell_Opcode` (`0x37A`).
pub const OPCODE_SELL: u16 = 0x37A;
/// `MSG_DelayStart_Opcode` (`0x3AE`).
pub const OPCODE_DELAY_START: u16 = 0x3AE;
/// `MSG_RepurchaseItems_Opcode` (`0x3E8`).
pub const OPCODE_REPURCHASE_ITEMS: u16 = 0x3E8;

/// Encodes the 12-byte `MSG_STANDARD` header into `dst[..12]`.
#[inline]
pub fn write_msg_header(dst: &mut [u8], size_field: u16, opcode: u16, sender_id: u16) {
    dst[0..2].copy_from_slice(&size_field.to_le_bytes());
    dst[2] = 0;
    dst[3] = 0;
    dst[4..6].copy_from_slice(&opcode.to_le_bytes());
    dst[6..8].copy_from_slice(&sender_id.to_le_bytes());
    dst[8..12].copy_from_slice(&0u32.to_le_bytes());
}

/// Encodes a 24-byte `MSG_Buy` (`0x379`) packet.
#[must_use]
pub fn encode_msg_buy(sender_id: u16, target_id: u16, target_carry_pos: i16, my_carry_pos: i16, coin: i32) -> [u8; 24] {
    let mut b = [0u8; 24];
    write_msg_header(&mut b, 0, OPCODE_BUY, sender_id);
    b[12..14].copy_from_slice(&target_id.to_le_bytes());
    b[14..16].copy_from_slice(&target_carry_pos.to_le_bytes());
    b[16..18].copy_from_slice(&my_carry_pos.to_le_bytes());
    b[20..24].copy_from_slice(&coin.to_le_bytes());
    b
}

/// Encodes a 20-byte `MSG_Sell` (`0x37A`) packet.
#[must_use]
pub fn encode_msg_sell(sender_id: u16, target_id: u16, my_type: i16, my_pos: i16) -> [u8; 20] {
    let mut b = [0u8; 20];
    write_msg_header(&mut b, 0, OPCODE_SELL, sender_id);
    b[12..14].copy_from_slice(&target_id.to_le_bytes());
    b[14..16].copy_from_slice(&my_type.to_le_bytes());
    b[16..18].copy_from_slice(&my_pos.to_le_bytes());
    b
}

/// Encodes a 20-byte `MSG_SwapItem` (`0x376`) packet (`Sour*` = drop destination, `Dest*` = origin).
#[must_use]
pub fn encode_msg_swap_item(
    sender_id: u16,
    sour_type: i8,
    sour_pos: i8,
    dest_type: i8,
    dest_pos: i8,
    target_id: u16,
) -> [u8; 20] {
    let mut b = [0u8; 20];
    write_msg_header(&mut b, 0, OPCODE_SWAP_ITEM, sender_id);
    b[12] = sour_type as u8;
    b[13] = sour_pos as u8;
    b[14] = dest_type as u8;
    b[15] = dest_pos as u8;
    b[16..18].copy_from_slice(&target_id.to_le_bytes());
    b
}

/// Encodes a 36-byte `MSG_UseItem` (`0x373`) packet.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn encode_msg_use_item(
    sender_id: u16,
    sour_type: i32,
    sour_pos: i32,
    dest_type: i32,
    dest_pos: i32,
    grid_x: u16,
    grid_y: u16,
    item_id: u16,
) -> [u8; 36] {
    let mut b = [0u8; 36];
    write_msg_header(&mut b, 0, OPCODE_USE_ITEM, sender_id);
    b[12..16].copy_from_slice(&sour_type.to_le_bytes());
    b[16..20].copy_from_slice(&sour_pos.to_le_bytes());
    b[20..24].copy_from_slice(&dest_type.to_le_bytes());
    b[24..28].copy_from_slice(&dest_pos.to_le_bytes());
    b[28..30].copy_from_slice(&grid_x.to_le_bytes());
    b[30..32].copy_from_slice(&grid_y.to_le_bytes());
    b[32..34].copy_from_slice(&item_id.to_le_bytes());
    b
}

/// Encodes a 32-byte `MSG_SetShortSkill` (`0x378`) packet with class-relative skill IDs.
///
/// # Examples
/// ```
/// use tmclient_inventory::wire_packets::{OPCODE_SET_SHORT_SKILL, encode_msg_set_short_skill};
///
/// let mut bar = [-1i8; 20];
/// bar[0] = 26;
/// let pkt = encode_msg_set_short_skill(100, 1, &bar);
/// assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), OPCODE_SET_SHORT_SKILL);
/// assert_eq!(pkt[12] as i8, 2);
/// ```
#[must_use]
pub fn encode_msg_set_short_skill(sender_id: u16, class: u8, short_skills: &[i8; 20]) -> [u8; 32] {
    let mut b = [0u8; 32];
    write_msg_header(&mut b, 0, OPCODE_SET_SHORT_SKILL, sender_id);
    for (j, &sk) in short_skills.iter().enumerate() {
        let mut adj = i32::from(sk);
        if (0..96).contains(&adj) {
            adj -= 24 * i32::from(class);
        } else if (105..153).contains(&adj) {
            adj -= 12 * i32::from(class);
        }
        b[12 + j] = adj as i8 as u8;
    }
    b
}

/// Encodes a 16-byte `MSG_STANDARDPARM` packet.
#[must_use]
pub fn encode_msg_standard_parm(size_field: u16, opcode: u16, sender_id: u16, parm: i32) -> [u8; 16] {
    let mut b = [0u8; 16];
    write_msg_header(&mut b, size_field, opcode, sender_id);
    b[12..16].copy_from_slice(&parm.to_le_bytes());
    b
}

/// Encodes the 160-byte `MSG_MessageWhisper` (`"nig"`) packet sent by Nightmare ticket tooltips.
#[must_use]
pub fn encode_msg_whisper_nig(sender_id: u16) -> [u8; 160] {
    let mut b = [0u8; 160];
    write_msg_header(&mut b, 0, OPCODE_MESSAGE_WHISPER, sender_id);
    b[12..15].copy_from_slice(b"nig");
    b
}
