//! Deterministic 100-seed Wave 11 benchmark & parity workload exercising
//! `select_server_fsm` (`serv00.htm` channel population classifier, `"FULL"` padding,
//! login cooldown/credential validator, alpha fades, adapter GUID parser) and
//! `select_char_fsm` (virtual keypad permutation & `keypass` accumulator, 4-slot character
//! login/creation/rename validation, class & kingdom-flag resolvers).

use crate::select_char_fsm::{
    KeypadSubmitOutcome, VirtualKeypadState, resolve_char_creation_slot, resolve_kingdom_flag_texture,
    resolve_selchar_class_display, validate_char_login, validate_char_slot_index, validate_character_name,
};
use crate::select_server_fsm::{
    ChannelEntryView, ChannelLoadBand, GroupChannelQuery, compute_login_panel_argb, compute_server_panel_argb,
    evaluate_login_attempt, parse_adapter_guid_words, parse_and_classify_group_channels, should_force_enable_login,
    validate_channel_selection,
};

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn fnv_u32(h: &mut u64, v: u32) {
    for b in v.to_le_bytes() {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0100_0000_01B3);
    }
}

/// Pre-allocated workspace for Wave 11 `tmclient-scene` server/char selection kernels.
pub struct Wave11SceneArena {
    pub channels: [ChannelEntryView; 10],
    pub htm_buf: [u8; 96],
}

impl Default for Wave11SceneArena {
    fn default() -> Self {
        Self::new()
    }
}

impl Wave11SceneArena {
    /// Creates a zero-allocation Wave 11 scene arena.
    #[must_use]
    pub const fn new() -> Self {
        const EMPTY_CH: ChannelEntryView = ChannelEntryView {
            channel_num: 0,
            clamped_users: 0,
            connected: false,
            is_castle: false,
            texture_set: -1,
            server_age: 0,
            band: ChannelLoadBand::Offline,
            color_argb: 0,
            label: [0; 64],
            label_len: 0,
        };
        Self {
            channels: [EMPTY_CH; 10],
            htm_buf: [0; 96],
        }
    }
}

/// Runs one deterministic seed across all `select_server_fsm` & `select_char_fsm` kernels.
///
/// ```
/// use tmclient_scene::workload_wave11::{Wave11SceneArena, run_wave11_scene_seed};
/// let mut arena = Wave11SceneArena::new();
/// assert_eq!(run_wave11_scene_seed(11, &mut arena, true), run_wave11_scene_seed(11, &mut arena, false));
/// ```
pub fn run_wave11_scene_seed(seed: u32, arena: &mut Wave11SceneArena, scalar_mode: bool) -> u64 {
    let mut rng = 0x5731_315F_5343_4E00 ^ u64::from(seed);
    let mut h = 0xCBF2_9CE4_8422_2325_u64;

    let sub_names = [[0_u8; 9]; 10];
    let has_ip = [true, true, true, true, true, true, false, false, false, false];

    for round in 0..32_u32 {
        // Build deterministic serv00.htm payload ("120\n640\n-1\n450\n...")
        let mut pos = 0_usize;
        for _ in 0..8 {
            let val = ((splitmix64(&mut rng) % 800) as i32) - 50;
            let s = if scalar_mode {
                format!("{val}\n")
            } else {
                let mut stack_num = [0_u8; 16];
                let mut len = 0;
                let mut v = val;
                if v < 0 {
                    stack_num[0] = b'-';
                    len = 1;
                    v = -v;
                }
                let d0 = (v / 100) % 10;
                let d1 = (v / 10) % 10;
                let d2 = v % 10;
                if d0 > 0 {
                    stack_num[len] = b'0' + d0 as u8;
                    len += 1;
                }
                if d0 > 0 || d1 > 0 {
                    stack_num[len] = b'0' + d1 as u8;
                    len += 1;
                }
                stack_num[len] = b'0' + d2 as u8;
                stack_num[len + 1] = b'\n';
                arena.htm_buf[pos..pos + len + 2].copy_from_slice(&stack_num[..len + 2]);
                pos += len + 2;
                String::new()
            };
            if scalar_mode {
                let b = s.as_bytes();
                arena.htm_buf[pos..pos + b.len()].copy_from_slice(b);
                pos += b.len();
            }
        }

        let q = GroupChannelQuery {
            serv_htm: &arena.htm_buf[..pos],
            group_idx: (round as usize) % 4,
            admit_enabled: true,
            admit_group: 2,
            daily_channel: ((round % 6) + 1) as i32,
            fallback_week: (seed * 7) as i32,
            group_name: b"SEPHIRA\0",
            sub_names: &sub_names,
            channel_has_ip: &has_ip,
        };
        let n = parse_and_classify_group_channels(&q, &mut arena.channels);
        for ch in &arena.channels[..n] {
            fnv_u32(
                &mut h,
                (ch.clamped_users as u32) ^ ch.color_argb ^ (ch.label_len as u32),
            );
            let sel = validate_channel_selection(q.group_idx as i32, ch.channel_num, true, ch.clamped_users);
            fnv_u32(&mut h, sel.err().unwrap_or(0) as u32);
        }

        let login = evaluate_login_attempt(5000 + round * 600, 4000, b"ArchHero\0", b"Pass123\0");
        let login_tag = match login {
            crate::select_server_fsm::LoginAttemptOutcome::CooldownActive => 1_u32,
            crate::select_server_fsm::LoginAttemptOutcome::InvalidInput { msg_table_idx } => u32::from(msg_table_idx),
            crate::select_server_fsm::LoginAttemptOutcome::ReadyToConnect => 2_u32,
        };
        let a_srv = compute_server_panel_argb(1000, 1000 + round * 300, 12_000, (round & 1) != 0, true);
        let a_lgn = compute_login_panel_argb(1000, 1000 + round * 50, 1000, false).unwrap_or(0xFFFF_FFFF);
        let mac = parse_adapter_guid_words(b"{12345678-9ABC-DEF0-1122-334455667788}\0");
        fnv_u32(
            &mut h,
            a_srv ^ a_lgn ^ mac[0] ^ u32::from(should_force_enable_login(8000, 1000)) ^ login_tag,
        );

        // Virtual keypad & 4-slot character selection/creation
        let mut kp = VirtualKeypadState::default();
        let mut entropy = [0_u32; 10];
        for e in &mut entropy {
            *e = splitmix64(&mut rng) as u32;
        }
        kp.reset_with_entropy(&entropy);
        let mut mask = [0_u8; 10];
        for btn in -1..7_i32 {
            let _ = kp.push_button(btn, &mut mask);
        }
        let sub_res = match kp.submit((round & 1) != 0) {
            KeypadSubmitOutcome::SendPasswordPacket { password, state } => u32::from(password[0]) ^ (state as u32),
            KeypadSubmitOutcome::PromptConfirmNewPin => 2,
            KeypadSubmitOutcome::ConfirmMismatchCleared => 3,
            KeypadSubmitOutcome::Ignored => 0,
        };
        let occ = [true, (round & 1) == 0, false, true];
        let nm = validate_character_name(b"HeroKnight", b"HeroKnight").err().unwrap_or(0);
        let cl = validate_char_login((round % 5) as i32 - 1, 9000, 6000, &occ).unwrap_or(9) as u32;
        let cr = resolve_char_creation_slot(&occ, (round & 3) as i32).map_or(99, |(s, c)| (s * 4 + c) as u32);
        let sl = validate_char_slot_index((round % 6) as i32 - 1).unwrap_or(9) as u32;
        let cd = resolve_selchar_class_display((round * 7) as i16, 11);
        let kf = resolve_kingdom_flag_texture(true, ((round % 5) + 1) as u16, 3504).unwrap_or(0);
        fnv_u32(
            &mut h,
            sub_res ^ u32::from(nm) ^ cl ^ cr ^ sl ^ (cd.0 as u32) ^ u32::from(kf),
        );
    }
    h
}
