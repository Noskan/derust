//! Interactive 2D Login, Server-Selection, and Character-Selection scene state machines,
//! wire packet codecs, and `ScenePhase` transition payloads.

#![forbid(unsafe_code)]

pub mod field_3d;
pub(crate) mod field_3d_gameplay;
pub mod field_3d_gpu;
pub(crate) mod field_3d_gpu_pool;
pub(crate) mod field_3d_prep;
pub(crate) mod field_3d_skin_prep;
pub(crate) mod field_3d_step;
pub(crate) mod field_3d_vfx_gpu;
pub mod pregame_stage_3d;
pub mod select_char;
pub(crate) mod select_char_layout;
pub mod select_server;
pub(crate) mod select_server_layout;

use tmclient_common::basedef_loaders::{MESSAGE_TABLE_BYTES, decode_message_bin_raw};
use tmclient_common::types::{Item, MAX_CARGO, MAX_EQUIP, MAX_STRING, Mob, Score};
use tmclient_net::header::{HEADER_SIZE, PacketHeader};
use tmclient_scene::select_char_fsm::{MAX_CHAR_SLOTS, VirtualKeypadState, resolve_selchar_class_display};

use crate::widgets::trim_nul_bytes;

pub use select_char::SelectCharScene;
pub use select_server::SelectServerScene;

/// Pre-game login and character-selection opcodes matching `shared/protocol/Opcodes.h`.
pub const MSG_MESSAGE_PANEL_OPCODE: u16 = 0x0101;
pub const MSG_MESSAGE_INDEX_OPCODE: u16 = 0x0105;
pub const MSG_MESSAGE_PARAM_OPCODE: u16 = 0x0106;
pub const MSG_SIGNAL_194_OPCODE: u16 = 0x0194;
pub const MSG_CNF_ACCOUNT_LOGIN_OPCODE: u16 = 0x010A;
pub const MSG_CNF_NEW_CHARACTER_OPCODE: u16 = 0x0110;
pub const MSG_CNF_DELETE_CHARACTER_OPCODE: u16 = 0x0112;
pub const MSG_CNF_CHARACTER_LOGIN_OPCODE: u16 = 0x0114;
pub const MSG_CNF_CHARACTER_LOGOUT_OPCODE: u16 = 0x0116;
pub const MSG_CHAR_LOGIN_FAIL_OPCODE: u16 = 0x0119;
pub const MSG_NEW_CHAR_FAIL_OPCODE: u16 = 0x011A;
pub const MSG_DEL_CHAR_FAIL_OPCODE: u16 = 0x011B;
pub const MSG_LOGIN_FAIL_11C_OPCODE: u16 = 0x011C;
pub const MSG_LOGIN_FAIL_11D_OPCODE: u16 = 0x011D;
pub const MSG_ACCOUNT_LOGIN_OPCODE: u16 = 0x020D;
pub const MSG_CREATE_CHARACTER_OPCODE: u16 = 0x020F;
pub const MSG_DELETE_CHARACTER_OPCODE: u16 = 0x0211;
pub const MSG_CHARACTER_LOGIN_OPCODE: u16 = 0x0213;
pub const MSG_SET_HP_MODE_OPCODE: u16 = 0x0292;
pub const MSG_SYS_QUIT_OPCODE: u16 = 0x03AE;
pub const MSG_NUMERIC_TOKEN_OPCODE: u16 = 0x0FDE;
pub const MSG_NUMERIC_TOKEN_FAIL_OPCODE: u16 = 0x0FDF;
pub const MSG_SERVER_TRANSFER_07A9: u16 = 0x07A9;
pub const MSG_SERVER_TRANSFER_0FAA: u16 = 0x0FAA;

/// Encodes a `16`-byte server-transfer request (`0x07A9` or `0x0FAA`) (`D1-15`).
#[must_use]
pub fn encode_server_transfer_pkt(opcode: u16, client_id: u16, target_server: i32, tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(16, opcode, client_id, tick);
    pkt[12..16].copy_from_slice(&target_server.to_le_bytes());
    pkt
}

/// Applies WYD `BASE_TransCurse`-compatible profanity / reserved-tag filtering (`D1-12`),
/// masking forbidden tokens with `'*'` so `validate_character_name(&raw, &filtered)` rejects them.
#[must_use]
pub fn filter_curse_bytes(raw: &[u8]) -> Vec<u8> {
    const CURSE_TOKENS: [&[u8]; 10] = [
        b"admin", b"gm_", b"[gm]", b"staff", b"fuck", b"shit", b"bitch", b"puta", b"caralho", b"porra",
    ];
    let mut out = raw.to_vec();
    let lower: Vec<u8> = raw.iter().map(u8::to_ascii_lowercase).collect();
    for tok in CURSE_TOKENS {
        if tok.len() > lower.len() {
            continue;
        }
        for i in 0..=lower.len() - tok.len() {
            if &lower[i..i + tok.len()] == tok {
                out[i..i + tok.len()].fill(b'*');
            }
        }
    }
    out
}

/// Decodes pregame alert packets (`0x0101` with optional `^` alert prefix, `0x0105` message index,
/// `0x0106` parameterized message index, and `0x0194` server notice) (`D1-12`).
#[must_use]
pub fn decode_pregame_alert_message(hdr: &PacketHeader, pkt: &[u8], strdef: &StrDefTable) -> Option<Vec<u8>> {
    match hdr.msg_type {
        MSG_MESSAGE_PANEL_OPCODE if pkt.len() >= HEADER_SIZE + 2 => {
            let end = pkt.len().min(HEADER_SIZE + 128);
            let msg = trim_nul_bytes(&pkt[HEADER_SIZE..end]);
            let stripped = msg.strip_prefix(b"^").unwrap_or(msg);
            Some(stripped.to_vec())
        }
        MSG_MESSAGE_INDEX_OPCODE | MSG_MESSAGE_PARAM_OPCODE if pkt.len() >= HEADER_SIZE + 4 => {
            let idx = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
            if (0..2000).contains(&idx) {
                let s = strdef.get_bytes(idx as u16);
                if !s.is_empty() {
                    return Some(s.to_vec());
                }
            }
            Some(format!("Server Notice #{idx}").into_bytes())
        }
        MSG_SIGNAL_194_OPCODE => {
            let s = strdef.get_bytes(13);
            Some(if s.is_empty() {
                b"Server notice".to_vec()
            } else {
                s.to_vec()
            })
        }
        _ => None,
    }
}

/// Exact wire sizes for `STRUCT_SELCHAR`, `MSG_CNFAccountLogin`, `MSG_CNFNewCharacter`, and `MSG_CNFCharacterLogin`.
pub const SELCHAR_WIRE_BYTES: usize = 840;
pub const CNF_ACCOUNT_LOGIN_WIRE_BYTES: usize = 1928;
pub const CNF_SELCHAR_UPDATE_WIRE_BYTES: usize = 856;
pub const CNF_CHARACTER_LOGIN_WIRE_BYTES: usize = 1712;

/// High-level client lifecycle phase across the 2D pre-game scenes into the 3D world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScenePhase {
    SelectServer,
    SelectChar,
    EnterField(Box<EnteredFieldState>),
}

/// Bounds-checked `strdef.bin` (`g_pMessageStringTable[2000][128]`) string lookup table.
#[derive(Debug, Clone, Default)]
pub struct StrDefTable {
    buf: Vec<u8>,
}

impl StrDefTable {
    /// Decodes either a `256,004`-byte XOR+checksum `UI/strdef.bin` or a `256,000`-byte `Lang/*/strdef.bin`.
    #[must_use]
    pub fn from_strdef_bytes(raw: &[u8]) -> Option<Self> {
        let mut buf = vec![0_u8; MESSAGE_TABLE_BYTES];
        if decode_message_bin_raw(raw, &mut buf) {
            return Some(Self { buf });
        }
        (raw.len() == MESSAGE_TABLE_BYTES).then(|| {
            let xor = raw.starts_with(&[0x5A; 16]);
            let buf = raw.iter().map(|&b| if xor { b ^ 0x5A } else { b }).collect();
            Self { buf }
        })
    }

    /// Returns the NUL-trimmed CP1252 message slice at `idx` (`0..2000`), or `b""` if out of bounds.
    #[must_use]
    pub fn get_bytes(&self, idx: u16) -> &[u8] {
        let start = usize::from(idx).saturating_mul(128);
        if usize::from(idx) < MAX_STRING && start + 128 <= self.buf.len() {
            trim_nul_bytes(&self.buf[start..start + 128])
        } else {
            b""
        }
    }
}

/// Decoded character preview metadata for one of the 4 account character slots (`STRUCT_SELCHAR`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CharSlotPreview {
    pub occupied: bool,
    pub name: [u8; 16],
    pub home_town_x: i16,
    pub home_town_y: i16,
    pub score: Score,
    pub equip: [Item; MAX_EQUIP],
    pub guild: u16,
    pub coin: i32,
    pub exp: i64,
    pub class_index: usize,
    pub is_celestial_or_above: bool,
}

impl CharSlotPreview {
    /// Returns the character name without trailing NUL padding.
    #[must_use]
    pub fn name_bytes(&self) -> &[u8] {
        trim_nul_bytes(&self.name)
    }

    /// Returns the 1-based UI display level (`Score.level + 1`, matching `TMSelectCharScene.cpp:977`).
    #[must_use]
    pub const fn display_level(&self) -> i32 {
        (self.score.level as i32) + 1
    }
}

/// Decoded `MSG_CNFAccountLogin` (`0x010A`) session handoff state from `SelectServerScene` to `SelectCharScene`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountLoginPayload {
    pub secret_code: [u8; 16],
    pub account_name: [u8; 16],
    pub slots: [CharSlotPreview; MAX_CHAR_SLOTS],
    pub cargo: Vec<Item>,
    pub cargo_coin: i32,
    pub server_tick: u32,
}

/// Complete character and world bootstrap state emitted upon `MSG_CNFCharacterLogin` (`0x0114`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnteredFieldState {
    pub account_name: [u8; 16],
    pub secret_code: [u8; 16],
    pub client_id: u16,
    pub slot: u16,
    pub world_x: i16,
    pub world_y: i16,
    pub weather: u16,
    pub short_skill: [u8; 20],
    pub mob_name: [u8; 16],
    pub coin: i32,
    pub exp: i64,
    pub guild: u16,
    pub guild_level: i16,
    pub clan: u8,
    pub merchant: u8,
    pub base_score: Score,
    pub score_bonus: i16,
    pub special_bonus: i16,
    pub skill_bonus: i16,
    pub resist: [i16; 4],
    pub fake_exp: i32,
    pub current_kill: u16,
    pub total_kill: u16,
    pub mob: Mob,
    pub cargo: Vec<Item>,
    pub cargo_coin: i32,
}

/// Copies `src` (up to its first NUL byte or `N - 1`) into a zero-padded `[u8; N]` C-string buffer.
#[must_use]
pub fn copy_cstr_fixed<const N: usize>(src: &[u8]) -> [u8; N] {
    let mut out = [0_u8; N];
    let clean = trim_nul_bytes(src);
    let cap = clean.len().min(N.saturating_sub(1));
    out[..cap].copy_from_slice(&clean[..cap]);
    out
}

/// Allocates a zeroed wire packet of `size` bytes with an encoded 12-byte [`PacketHeader`].
#[must_use]
pub fn new_wire_pkt(size: usize, msg_type: u16, id: u16, tick: u32) -> Vec<u8> {
    let mut buf = vec![0_u8; size];
    buf[0..2].copy_from_slice(&(size as u16).to_le_bytes());
    buf[4..6].copy_from_slice(&msg_type.to_le_bytes());
    buf[6..8].copy_from_slice(&id.to_le_bytes());
    buf[8..12].copy_from_slice(&tick.to_le_bytes());
    buf
}

pub(crate) fn encode_account_login_pkt(id_b: &[u8], pw_b: &[u8], ver: i32, mac: &[u32; 4], tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(120, MSG_ACCOUNT_LOGIN_OPCODE, 0, tick);
    pkt[12..28].copy_from_slice(&copy_cstr_fixed::<16>(pw_b));
    pkt[28..44].copy_from_slice(&copy_cstr_fixed::<16>(id_b));
    pkt[96..100].copy_from_slice(&ver.to_le_bytes());
    pkt[100] = 1;
    for (dst, &w) in pkt[104..120].as_chunks_mut::<4>().0.iter_mut().zip(mac.iter()) {
        *dst = w.to_le_bytes();
    }
    pkt
}

pub(crate) fn encode_numeric_token_pkt(password: &[u8; 16], state: i32, tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(32, MSG_NUMERIC_TOKEN_OPCODE, 0, tick);
    pkt[12..28].copy_from_slice(password);
    pkt[28..32].copy_from_slice(&state.to_le_bytes());
    pkt
}

pub(crate) fn encode_create_char_pkt(slot: usize, name: &[u8], cls: usize, tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(36, MSG_CREATE_CHARACTER_OPCODE, 0, tick);
    pkt[12..16].copy_from_slice(&(slot as i32).to_le_bytes());
    pkt[16..32].copy_from_slice(&copy_cstr_fixed::<16>(name));
    pkt[32..36].copy_from_slice(&(cls as i32).to_le_bytes());
    pkt
}

pub(crate) fn encode_delete_char_pkt(slot: usize, name: &[u8; 16], pw: &[u8], tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(48, MSG_DELETE_CHARACTER_OPCODE, 0, tick);
    pkt[12..16].copy_from_slice(&(slot as i32).to_le_bytes());
    pkt[16..32].copy_from_slice(name);
    pkt[32..48].copy_from_slice(&copy_cstr_fixed::<16>(pw));
    pkt
}

pub(crate) fn encode_char_login_pkt(slot: usize, secret: &[u8; 16], tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(36, MSG_CHARACTER_LOGIN_OPCODE, 0, tick);
    pkt[12..16].copy_from_slice(&(slot as i32).to_le_bytes());
    pkt[20..36].copy_from_slice(secret);
    pkt
}

pub(crate) fn apply_numeric_token_reply(keypad: &mut VirtualKeypadState, msg_type: u16) -> Option<bool> {
    if msg_type != MSG_NUMERIC_TOKEN_OPCODE && msg_type != MSG_NUMERIC_TOKEN_FAIL_OPCODE {
        return None;
    }
    let ok = msg_type == MSG_NUMERIC_TOKEN_OPCODE;
    let keep_open = !ok || keypad.account_lock == 3;
    if keep_open {
        keypad.clear_keypass();
    }
    keypad.account_lock = if !ok { 0 } else { 1 + 3 * u8::from(keep_open) };
    Some(keep_open)
}

#[rustfmt::skip]
fn rd_i16(b: &[u8], o: usize) -> i16 { i16::from_le_bytes([b[o], b[o + 1]]) }
#[rustfmt::skip]
fn rd_i32(b: &[u8], o: usize) -> i32 { i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[rustfmt::skip]
fn rd_i64(b: &[u8], o: usize) -> i64 { b[o..o + 8].try_into().map_or(0, i64::from_le_bytes) }

/// Decodes a 48-byte `STRUCT_SCORE` wire slice.
#[must_use]
pub fn decode_score_48(b: &[u8]) -> Score {
    Score {
        level: rd_i16(b, 0),
        ac: rd_i32(b, 4),
        damage: rd_i32(b, 8),
        merchant: b[12],
        attack_run: b[13],
        direction: b[14],
        chaos_rate: b[15],
        max_hp: rd_i32(b, 16),
        max_mp: rd_i32(b, 20),
        hp: rd_i32(b, 24),
        mp: rd_i32(b, 28),
        str_stat: rd_i16(b, 32),
        int_stat: rd_i16(b, 34),
        dex_stat: rd_i16(b, 36),
        con_stat: rd_i16(b, 38),
        special: [rd_i16(b, 40), rd_i16(b, 42), rd_i16(b, 44), rd_i16(b, 46)],
    }
}

/// Decodes an `840`-byte `STRUCT_SELCHAR` buffer into 4 [`CharSlotPreview`] descriptors.
#[must_use]
pub fn decode_sel_char_840(b: &[u8]) -> Option<[CharSlotPreview; MAX_CHAR_SLOTS]> {
    (b.len() >= SELCHAR_WIRE_BYTES).then_some(())?;
    let (mut slots, mut bm) = ([CharSlotPreview::default(); MAX_CHAR_SLOTS], 0_i32);
    for (s, dst) in slots.iter_mut().enumerate() {
        dst.name.copy_from_slice(&b[16 + s * 16..16 + (s + 1) * 16]);
        dst.occupied = dst.name[0] != 0;
        let eq_slice = &b[272 + s * MAX_EQUIP * 8..272 + (s + 1) * MAX_EQUIP * 8];
        for (eq, chunk) in dst.equip.iter_mut().zip(eq_slice.as_chunks::<8>().0) {
            *eq = Item::from_le_bytes(*chunk);
        }
        (dst.class_index, dst.is_celestial_or_above, bm) = resolve_selchar_class_display(dst.equip[0].index, bm);
        (dst.home_town_x, dst.home_town_y) = (rd_i16(b, s * 2), rd_i16(b, 8 + s * 2));
        dst.score = decode_score_48(&b[80 + s * 48..80 + (s + 1) * 48]);
        (dst.guild, dst.coin, dst.exp) = (
            rd_i16(b, 784 + s * 2) as u16,
            rd_i32(b, 792 + s * 4),
            rd_i64(b, 808 + s * 8),
        );
    }
    Some(slots)
}

/// Decodes a `1928`-byte `MSG_CNFAccountLogin` (`0x010A`) packet.
#[must_use]
pub fn decode_cnf_account_login(pkt: &[u8]) -> Option<AccountLoginPayload> {
    let hdr = PacketHeader::decode(pkt).ok()?;
    (pkt.len() >= CNF_ACCOUNT_LOGIN_WIRE_BYTES && hdr.msg_type == MSG_CNF_ACCOUNT_LOGIN_OPCODE).then_some(())?;
    let (mut secret_code, mut account_name) = ([0_u8; 16], [0_u8; 16]);
    secret_code.copy_from_slice(&pkt[HEADER_SIZE..HEADER_SIZE + 16]);
    account_name.copy_from_slice(&pkt[1900..1916]);
    let chunks = pkt[872..872 + MAX_CARGO * 8].as_chunks::<8>().0;
    let cargo = chunks.iter().copied().map(Item::from_le_bytes).collect();
    Some(AccountLoginPayload {
        secret_code,
        account_name,
        slots: decode_sel_char_840(&pkt[32..872])?,
        cargo,
        cargo_coin: rd_i32(pkt, 1896),
        server_tick: hdr.tick,
    })
}

/// Decodes `MSG_CNFCharacterLogin` (`0x0114`, `>= 1062` / `1712` bytes) into [`EnteredFieldState`].
#[must_use]
pub fn decode_cnf_character_login(pkt: &[u8], account: &AccountLoginPayload) -> Option<EnteredFieldState> {
    let hdr = PacketHeader::decode(pkt).ok()?;
    (pkt.len() >= 1062 && hdr.msg_type == MSG_CNF_CHARACTER_LOGIN_OPCODE).then_some(())?;
    let (mob_buf, mut mob_name) = (&pkt[16..1040], [0_u8; 16]);
    mob_name.copy_from_slice(&mob_buf[..16]);
    let mut mob = Mob {
        class: mob_buf[20],
        current_score: decode_score_48(&mob_buf[92..140]),
        learned_skill: [rd_i32(mob_buf, 780) as u32, rd_i32(mob_buf, 784) as u32],
        critical: mob_buf[794],
        save_mana: mob_buf[795],
        magic: mob_buf[801],
        ..Mob::default()
    };
    for (dst, chunk) in mob.equip.iter_mut().zip(mob_buf[140..268].as_chunks::<8>().0) {
        *dst = Item::from_le_bytes(*chunk);
    }
    for (dst, chunk) in mob.carry.iter_mut().zip(mob_buf[268..780].as_chunks::<8>().0) {
        *dst = Item::from_le_bytes(*chunk);
    }
    let mut short_skill = [0_u8; 20];
    short_skill[..4].copy_from_slice(&mob_buf[796..800]);
    short_skill[4..20].copy_from_slice(&pkt[1046..1062]);
    for sk in &mut short_skill {
        if *sk < 24 {
            *sk = sk.wrapping_add(24_u8.wrapping_mul(mob.class));
        } else if (105..117).contains(sk) {
            *sk = sk.wrapping_add(12_u8.wrapping_mul(mob.class));
        }
    }
    let resist = core::array::from_fn(|i| i16::from(mob_buf[804 + i]));
    let fake_exp = if pkt.len() >= 1068 { rd_i32(pkt, 1064) } else { 0 };
    Some(EnteredFieldState {
        account_name: account.account_name,
        secret_code: account.secret_code,
        client_id: rd_i16(pkt, 1042) as u16,
        slot: rd_i16(pkt, 1040) as u16,
        world_x: rd_i16(pkt, 12),
        world_y: rd_i16(pkt, 14),
        weather: rd_i16(pkt, 1044) as u16,
        short_skill,
        mob_name,
        coin: rd_i32(mob_buf, 24),
        exp: rd_i64(mob_buf, 32),
        guild: rd_i16(mob_buf, 18) as u16,
        guild_level: i16::from(mob_buf[800]),
        clan: mob_buf[16],
        merchant: mob_buf[17],
        base_score: decode_score_48(&mob_buf[44..92]),
        score_bonus: rd_i16(mob_buf, 788),
        special_bonus: rd_i16(mob_buf, 790),
        skill_bonus: rd_i16(mob_buf, 792),
        resist,
        fake_exp,
        current_kill: rd_i16(mob_buf, 1020) as u16,
        total_kill: rd_i16(mob_buf, 1022) as u16,
        mob,
        cargo: account.cargo.clone(),
        cargo_coin: account.cargo_coin,
    })
}
