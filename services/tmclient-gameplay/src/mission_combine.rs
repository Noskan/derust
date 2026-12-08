//! Safe Rust `CMission` resource layout, slot/volume/cost validator, `MSG_Mission` (`88`-byte)
//! packet serializer, and Ailyn (`DoCombine`) / Tiny (`DoCombine4`) combine guards (**Wave 11**).
//!
//! Eliminates null-pointer dereferences on `m_pMissionPanel->SetVisible(0)` and `Cost`
//! (`FindControl(81948)`) in `client/src/gameplay/Mission.cpp:31-53`.

use tmclient_common::types::{BonusEffect, Item};

/// Number of result slots in `CMission::m_pGridResultItem[24]`.
pub const MISSION_RESULT_SLOTS: usize = 24;
/// Number of ingredient slots in `CMission::m_pGridNeedItem[8]` and `MSG_Mission::Item[8]`.
pub const MISSION_NEED_SLOTS: usize = 8;
/// Maximum mission definitions in `CMission::m_stMissionHelp[100]`.
pub const MAX_MISSION_RECIPES: i32 = 100;
/// Total carry slots across the 4 inventory tabs (`4 * 15 = 60`).
pub const MAX_INVENTORY_CARRY_SLOTS: i8 = 60;
/// Exact wire byte length of `MSG_Mission` (`12` header + `4` `MissionNo` + `64` items + `8` `CarryPos`).
pub const MSG_MISSION_BYTES: usize = 88;
/// Default mission/tiny combine packet opcode (`MSG_CombineItemTiny_Opcode = 0x03B5` / `0x02D4`).
pub const DEFAULT_COST_TEXT_COLOR: u32 = 0xFF00_0000;

/// Safe layout parameters computed by `CMission::TakeItResource` (`Mission.cpp:28-61`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissionResourceInit {
    pub panel_pos_x: f32,
    pub panel_pos_y: f32,
    pub cost_text_color: u32,
    pub char_id: u16,
    pub pad: u16,
    pub carry_pos: [i8; MISSION_NEED_SLOTS],
}

/// Per-ingredient volume requirement mirroring `STRUCT_MISSIONITEM`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MissionVolumeSlot {
    pub have_volume: u32,
    pub need_volume: [u32; 2],
}

/// Validation failure reason for `CMission::DoCombine`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MissionCombineError {
    InvalidMissionIndex = 1,
    EvolutionClassRequired = 2,
    InsufficientLevel = 3,
    InsufficientGold = 4,
    NoIngredientBound = 5,
    CarryPosOutOfRange = 6,
    DuplicateCarrySlot = 7,
    InvalidItemIndex = 8,
    InsufficientVolume = 9,
}

/// Request descriptor for validating a `CMission` combine attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionCombineRequest {
    pub char_id: u16,
    pub opcode: u16,
    pub mission_no: i32,
    pub is_2nd_class: bool,
    pub require_2nd_class: bool,
    pub player_level: i32,
    pub min_level: i32,
    pub player_coin: i32,
    pub required_coin: i32,
    pub items: [Item; MISSION_NEED_SLOTS],
    pub carry_pos: [i8; MISSION_NEED_SLOTS],
    pub volumes: [MissionVolumeSlot; MISSION_NEED_SLOTS],
}

/// Computes `CMission::TakeItResource` panel position, cost text color, and empty `CarryPos = [-1; 8]`.
///
/// ```
/// use tmclient_gameplay::mission_combine::{DEFAULT_COST_TEXT_COLOR, init_mission_resource};
/// let init = init_mission_resource(1024, 1.25, 1.5);
/// assert_eq!((init.panel_pos_x, init.panel_pos_y), (200.0, 52.5));
/// assert_eq!(init.cost_text_color, DEFAULT_COST_TEXT_COLOR);
/// assert_eq!(init.carry_pos, [-1_i8; 8]);
/// ```
#[must_use]
pub const fn init_mission_resource(char_id: u16, width_ratio: f32, height_ratio: f32) -> MissionResourceInit {
    MissionResourceInit {
        panel_pos_x: width_ratio * 160.0,
        panel_pos_y: height_ratio * 35.0,
        cost_text_color: DEFAULT_COST_TEXT_COLOR,
        char_id,
        pad: 0,
        carry_pos: [-1; MISSION_NEED_SLOTS],
    }
}

/// Writes an empty `88`-byte `MSG_Mission` buffer with `Header.ID = char_id` and `CarryPos = [-1; 8]`.
pub fn reset_mission_packet_bytes(char_id: u16, opcode: u16, out: &mut [u8; MSG_MISSION_BYTES]) {
    out.fill(0);
    out[0..2].copy_from_slice(&(MSG_MISSION_BYTES as u16).to_le_bytes());
    out[4..6].copy_from_slice(&opcode.to_le_bytes());
    out[6..8].copy_from_slice(&char_id.to_le_bytes());
    out[80..88].fill(0xFF);
}

fn serialize_item_8(item: &Item, dst: &mut [u8; 8]) {
    dst[0..2].copy_from_slice(&item.index.to_le_bytes());
    for (ef, slot) in item.effects.iter().zip(dst[2..8].as_chunks_mut::<2>().0) {
        slot[0] = ef.effect;
        slot[1] = ef.value;
    }
}

/// Decodes `8` 8-byte `STRUCT_ITEM` records from a `64`-byte slice.
#[must_use]
pub fn decode_mission_items(raw_64: &[u8; 64]) -> [Item; MISSION_NEED_SLOTS] {
    let mut items = [Item::empty(); MISSION_NEED_SLOTS];
    for (dst, chunk) in items.iter_mut().zip(raw_64.as_chunks::<8>().0) {
        dst.index = i16::from_le_bytes([chunk[0], chunk[1]]);
        for (ef, pair) in dst.effects.iter_mut().zip(chunk[2..8].as_chunks::<2>().0) {
            *ef = BonusEffect {
                effect: pair[0],
                value: pair[1],
            };
        }
    }
    items
}

/// Validates a `CMission` combine request (recipe bounds, evolution/level/gold, unique `CarryPos` in `0..60`,
/// item indices in `1..6500`, and ingredient volumes) and encodes a deterministic `88`-byte `MSG_Mission`.
///
/// ```
/// use tmclient_common::types::Item;
/// use tmclient_gameplay::mission_combine::{
///     MSG_MISSION_BYTES, MissionCombineError, MissionCombineRequest, MissionVolumeSlot,
///     validate_and_encode_mission,
/// };
/// let mut items = [Item::empty(); 8];
/// items[0].index = 413;
/// let mut carry = [-1_i8; 8];
/// carry[0] = 5;
/// let mut vols = [MissionVolumeSlot::default(); 8];
/// vols[0] = MissionVolumeSlot { have_volume: 3, need_volume: [2, 0] };
/// let req = MissionCombineRequest {
///     char_id: 77,
///     opcode: 0x03B5,
///     mission_no: 1,
///     is_2nd_class: true,
///     require_2nd_class: true,
///     player_level: 200,
///     min_level: 100,
///     player_coin: 50_000,
///     required_coin: 10_000,
///     items,
///     carry_pos: carry,
///     volumes: vols,
/// };
/// let pkt = validate_and_encode_mission(&req).expect("valid mission combine");
/// assert_eq!(pkt.len(), MSG_MISSION_BYTES);
/// assert_eq!(pkt[80], 5);
/// ```
pub fn validate_and_encode_mission(
    req: &MissionCombineRequest,
) -> Result<[u8; MSG_MISSION_BYTES], MissionCombineError> {
    if req.mission_no < 0 || req.mission_no >= MAX_MISSION_RECIPES {
        return Err(MissionCombineError::InvalidMissionIndex);
    }
    if req.require_2nd_class && !req.is_2nd_class {
        return Err(MissionCombineError::EvolutionClassRequired);
    }
    if req.player_level < req.min_level {
        return Err(MissionCombineError::InsufficientLevel);
    }
    if req.player_coin < req.required_coin || req.required_coin < 0 {
        return Err(MissionCombineError::InsufficientGold);
    }

    let mut seen_carry_mask = 0_u64;
    let mut active_slots = 0_usize;

    for ((item, &pos), vol) in req.items.iter().zip(req.carry_pos.iter()).zip(req.volumes.iter()) {
        if vol.need_volume[0] > 0 && vol.have_volume < vol.need_volume[0] {
            return Err(MissionCombineError::InsufficientVolume);
        }
        if pos == -1 {
            continue;
        }
        if !(0..MAX_INVENTORY_CARRY_SLOTS).contains(&pos) {
            return Err(MissionCombineError::CarryPosOutOfRange);
        }
        let bit = 1_u64 << (pos as u32);
        if (seen_carry_mask & bit) != 0 {
            return Err(MissionCombineError::DuplicateCarrySlot);
        }
        if item.index <= 0 || item.index >= 6500 {
            return Err(MissionCombineError::InvalidItemIndex);
        }
        seen_carry_mask |= bit;
        active_slots += 1;
    }

    if active_slots == 0 {
        return Err(MissionCombineError::NoIngredientBound);
    }

    let mut pkt = [0_u8; MSG_MISSION_BYTES];
    reset_mission_packet_bytes(req.char_id, req.opcode, &mut pkt);
    pkt[12..16].copy_from_slice(&req.mission_no.to_le_bytes());
    let (items_region, carry_region) = pkt[16..88].split_at_mut(64);
    for ((item, &pos), (item_dst, pos_dst)) in req.items.iter().zip(req.carry_pos.iter()).zip(
        items_region
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(carry_region.iter_mut()),
    ) {
        if pos >= 0 {
            serialize_item_8(item, item_dst);
            *pos_dst = pos as u8;
        }
    }
    Ok(pkt)
}

/// Validates Ailyn 8-slot combine (`TMFieldScene::DoCombine` in `TMFieldScene_Panels.cpp:542-569`).
///
/// Returns `Ok(true)` to send `MSG_CombineItem`, `Ok(false)` when all slots are empty (no-op),
/// or `Err(274)` when `combine_mode == 1` and any of the first 6 item slots is empty.
pub fn validate_ailyn_combine(
    combine_mode: i32,
    item_indices: &[i16; MISSION_NEED_SLOTS],
    carry_pos: &[i8; MISSION_NEED_SLOTS],
) -> Result<bool, u16> {
    if combine_mode == 1 && item_indices[..6].iter().any(|&idx| idx <= 0) {
        return Err(274);
    }
    let has_any = carry_pos
        .iter()
        .all(|&p| p == -1 || (0..MAX_INVENTORY_CARRY_SLOTS).contains(&p))
        && carry_pos.iter().any(|&p| p >= 0);
    Ok(has_any)
}

/// Validates Tiny 3-slot combine (`TMFieldScene::DoCombine4` in `TMFieldScene_Panels.cpp:571-592`).
pub fn validate_tiny_combine4(
    item_indices: &[i16; MISSION_NEED_SLOTS],
    carry_pos: &[i8; MISSION_NEED_SLOTS],
) -> Result<bool, u16> {
    if item_indices[0] <= 0 || item_indices[1] <= 0 {
        return Err(274);
    }
    let has_any = carry_pos
        .iter()
        .all(|&p| p == -1 || (0..MAX_INVENTORY_CARRY_SLOTS).contains(&p))
        && carry_pos.iter().any(|&p| p >= 0);
    Ok(has_any)
}
