//! Deterministic 100-seed Wave 11 `CMission` / Ailyn / Tiny combine benchmark & parity workload.

use tmclient_common::types::Item;

use crate::mission_combine::{
    MISSION_NEED_SLOTS, MissionCombineRequest, MissionVolumeSlot, init_mission_resource, validate_ailyn_combine,
    validate_and_encode_mission, validate_tiny_combine4,
};

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Runs one deterministic Wave 11 `mission_combine` seed across 128 combine evaluations.
///
/// ```
/// use tmclient_gameplay::workload_wave11::run_wave11_mission_seed;
/// assert_eq!(run_wave11_mission_seed(3, true), run_wave11_mission_seed(3, false));
/// ```
pub fn run_wave11_mission_seed(seed: u32, scalar_mode: bool) -> u64 {
    let mut rng = 0x5731_315F_4D53_4E00 ^ u64::from(seed);
    let mut h = 0xCBF2_9CE4_8422_2325_u64;
    let init = init_mission_resource((seed & 0xFFFF) as u16, 1.25, 1.25);
    h ^= u64::from(init.cost_text_color ^ init.panel_pos_x.to_bits());

    for _ in 0..128 {
        let mut items = [Item::empty(); MISSION_NEED_SLOTS];
        let mut indices = [0_i16; MISSION_NEED_SLOTS];
        let mut carry = [-1_i8; MISSION_NEED_SLOTS];
        let mut vols = [MissionVolumeSlot::default(); MISSION_NEED_SLOTS];

        for ((it, idx_slot), (cp, vol)) in items
            .iter_mut()
            .zip(indices.iter_mut())
            .zip(carry.iter_mut().zip(vols.iter_mut()))
        {
            let r = splitmix64(&mut rng);
            let active = (r & 3) != 0;
            if active {
                let sidx = (((r >> 4) % 6490) + 1) as i16;
                it.index = sidx;
                *idx_slot = sidx;
                *cp = ((r >> 18) % 62) as i8 - 1;
                *vol = MissionVolumeSlot {
                    have_volume: ((r >> 26) & 7) as u32 + 1,
                    need_volume: [((r >> 30) & 3) as u32, 0],
                };
            }
        }

        let r0 = splitmix64(&mut rng);
        let req = MissionCombineRequest {
            char_id: (seed & 0xFFFF) as u16,
            opcode: 0x03B5,
            mission_no: ((r0 % 104) as i32) - 2,
            is_2nd_class: (r0 & 1) != 0,
            require_2nd_class: (r0 & 2) != 0,
            player_level: ((r0 >> 4) % 400) as i32,
            min_level: 80,
            player_coin: ((r0 >> 16) % 500_000) as i32,
            required_coin: 25_000,
            items: if scalar_mode {
                let v = items.to_vec();
                let mut arr = [Item::empty(); MISSION_NEED_SLOTS];
                arr.copy_from_slice(&v);
                arr
            } else {
                items
            },
            carry_pos: carry,
            volumes: vols,
        };

        match validate_and_encode_mission(&req) {
            Ok(pkt) => {
                for &b in &pkt {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01B3);
                }
            }
            Err(e) => {
                h ^= u64::from(e as u8);
                h = h.wrapping_mul(0x0100_0000_01B3);
            }
        }
        let ailyn = validate_ailyn_combine((r0 & 1) as i32, &indices, &carry).unwrap_or(false);
        let tiny = validate_tiny_combine4(&indices, &carry).unwrap_or(false);
        h ^= (u64::from(ailyn) << 1) | u64::from(tiny);
        h = h.wrapping_mul(0x0100_0000_01B3);
    }
    h
}
