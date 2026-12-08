//! Safe bounded decoders, serializers, and schedule resolvers for `Config.bin`
//! (`SaveUpdatAndConfig`), `sn.bin` 11-group server tables, `MusicConfig.txt` paths,
//! castle siege schedule math (`IsCastle`), and `UI\demo*.bin` actor records (**Wave 11**).
//!
//! Eliminates uninitialized stack reads, truncated-`fread` garbage, `stResList[nResIndex - 1]`
//! out-of-bounds reads (`NewApp.cpp:267-358`), `szTemp1[nLen + 255]` stack over-reads
//! (`NewApp.cpp:646`), and unchecked `g_pItemList` indices on `stDemoHuman`.

/// Exact byte length of `Config.bin` (`SaveUpdatAndConfig`: `i16` version + `14` `i16` slots).
pub const CONFIG_BIN_BYTES: usize = 30;
/// Number of resolution presets in `NewApp::Initialize` (`1..=11` 1-based).
pub const MAX_RES_PRESETS: i32 = 11;
/// Number of server groups stored in `sn.bin` (`g_szServerNameList[11][9]` + `g_nServerCountList[11]`).
pub const SN_GROUP_SLOTS: usize = 11;
/// Number of addressable live server groups (`g_pServerList[10]`).
pub const MAX_ACTIVE_GROUPS: usize = 10;
/// Exact byte length of one `stDemoHuman` record (`15` 32-bit fields = `60` bytes).
pub const DEMO_ACTOR_BYTES: usize = 60;
/// Upper bound (exclusive) of `g_pItemList[6500]`.
pub const MAX_ITEMLIST_LEN: i32 = 6500;

/// Legacy 11-entry resolution table `(width, height, color_bits)` (`NewApp.cpp:224-256`).
pub const RES_LIST: [(u32, u32, u32); 11] = [
    (640, 480, 32),
    (800, 600, 32),
    (1024, 768, 32),
    (1280, 1024, 32),
    (1600, 1200, 32),
    (640, 480, 32),
    (800, 600, 32),
    (1024, 768, 32),
    (1280, 1024, 32),
    (1600, 1200, 32),
    (3200, 2400, 32),
];

/// Default `Config[14]` fallback used when `Config.bin` is missing or truncated (`NewApp.cpp:279-294`).
pub const DEFAULT_CONFIG_WORDS: [i16; 14] = [7, 2, 0, 0, -1, 57, 2, 1, 1, 1, 0, 0, 0, 1];

/// Validated startup configuration resolved from `Config.bin` (`SaveUpdatAndConfig`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppConfig {
    pub version: i16,
    pub raw_config: [i16; 14],
    pub pad0: i16,
    pub res_index: i32,
    pub screen_width: u32,
    pub screen_height: u32,
    pub color_bit: u32,
    pub font_size: i32,
    pub sound_level: i32,
    pub music_level: i32,
    pub bright: i32,
    pub cursor_type: i32,
    pub play_demo: i32,
    pub fullscreen: i32,
    pub camera_rot: i32,
    pub dxt_enabled: i32,
    pub key_type: i32,
    pub smooth: i32,
}

/// Parsed `sn.bin` 11-group name and priority count table (`NewApp::InitServerName`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnTable {
    pub group_names: [[u8; 9]; SN_GROUP_SLOTS],
    pub server_counts: [i32; SN_GROUP_SLOTS],
}

/// Recommended group (`m_nAdmitGroup`), highest active group (`m_nMaxGroup`), and daily channel rotation.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupSchedule {
    pub admit_group: i32,
    pub max_group: i32,
    pub active_groups: i32,
    pub daily_channel: [i32; MAX_ACTIVE_GROUPS],
}

/// Decoded and sanitized `UI\demo*.bin` actor record (`stDemoHuman`, `60` bytes;
/// `equip = [face, helm, body, mantua, right, left]`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DemoActorRecord {
    pub equip: [i32; 6],
    pub sanc: i32,
    pub mount: i32,
    pub pos: [f32; 2],
    pub target: [f32; 2],
    pub angle_deg: i32,
    pub speed: i32,
    pub human_ani: i32,
}

/// Clamps 1-based `nResIndex` into `1..=11` so `stResList[nResIndex - 1]` can never read out of bounds.
///
/// ```
/// use tmclient_common::app_config::{clamp_res_index, resolve_resolution};
/// assert_eq!((clamp_res_index(0), clamp_res_index(-9), clamp_res_index(99)), (1, 1, 11));
/// assert_eq!((resolve_resolution(0), resolve_resolution(3)), ((640, 480, 32), (1024, 768, 32)));
/// ```
#[must_use]
pub fn clamp_res_index(raw: i32) -> i32 {
    raw.clamp(1, MAX_RES_PRESETS)
}

/// Resolves `(width, height, color_bits)` for any raw `nResIndex` with `1..=11` clamping.
#[must_use]
pub fn resolve_resolution(raw_res_index: i32) -> (u32, u32, u32) {
    RES_LIST[(clamp_res_index(raw_res_index) - 1) as usize]
}

/// Maps horizontal resolution to legacy UI font point size (`NewApp.cpp:367-384`).
#[must_use]
pub fn font_size_for_width(w: u32) -> i32 {
    [(640, 10), (800, 12), (1024, 14), (1280, 20)]
        .into_iter()
        .find_map(|(rw, sz)| (rw == w).then_some(sz))
        .unwrap_or(24)
}

/// Clamps Direct3D mipmap LOD threshold against available VRAM in MB (`NewApp.cpp:589-604`).
#[must_use]
pub fn adjust_mipmap_for_vram(mem_mb: u32, cur: i32) -> i32 {
    [(64, cur), (56, cur.min(20)), (48, cur.min(10))]
        .into_iter()
        .find_map(|(min_mb, cap)| (mem_mb > min_mb).then_some(cap))
        .unwrap_or(0)
}

/// Computes DirectSound SFX attenuation in hundredths of a dB (`-2500..=0`).
#[must_use]
pub fn sound_volume_db(s: i32) -> i32 {
    (25 * i64::from(s) - 2500).clamp(-2500, 0) as i32
}

/// Computes DirectShow BGM attenuation in hundredths of a dB (`-10000..=0`).
#[must_use]
pub fn bgm_volume_db(m: i32) -> i32 {
    (30 * i64::from(m) - 3000).clamp(-10_000, 0) as i32
}

/// Decodes `Config.bin` (`30` bytes) or falls back cleanly when missing/truncated.
///
/// ```
/// use tmclient_common::app_config::{decode_app_config, encode_app_config};
/// let fallback = decode_app_config(&[0x01, 0x02], 1);
/// assert_eq!((fallback.version, fallback.res_index, fallback.screen_width), (7000, 7, 800));
/// let mut bad = fallback.raw_config;
/// bad[0] = -5;
/// bad[5] = 250;
/// let fixed = decode_app_config(&encode_app_config(7000, &bad), 0);
/// assert_eq!((fixed.res_index, fixed.bright), (1, 100));
/// ```
#[must_use]
pub fn decode_app_config(bytes: &[u8], default_fullscreen: i32) -> AppConfig {
    let (version, raw_config) = if bytes.len() >= CONFIG_BIN_BYTES {
        let mut cfg = [0_i16; 14];
        for (slot, chunk) in cfg.iter_mut().zip(bytes[2..CONFIG_BIN_BYTES].as_chunks::<2>().0) {
            *slot = i16::from_le_bytes(*chunk);
        }
        (i16::from_le_bytes([bytes[0], bytes[1]]), cfg)
    } else {
        (7000, DEFAULT_CONFIG_WORDS)
    };
    let res_index = clamp_res_index(i32::from(raw_config[0]));
    let (screen_width, screen_height, color_bit) = resolve_resolution(res_index);
    let fs_flag = if raw_config[8] >= 0 {
        raw_config[8] == 0
    } else {
        default_fullscreen != 0
    };
    AppConfig {
        version,
        raw_config,
        pad0: 0,
        res_index,
        screen_width,
        screen_height,
        color_bit,
        font_size: font_size_for_width(screen_width),
        sound_level: i32::from(raw_config[2]),
        music_level: i32::from(raw_config[3]),
        bright: i32::from(raw_config[5]).clamp(0, 100),
        cursor_type: if raw_config[6] == 1 { 0 } else { 2 },
        play_demo: i32::from(raw_config[7]),
        fullscreen: i32::from(fs_flag),
        camera_rot: i32::from(raw_config[10] > 0),
        dxt_enabled: i32::from(raw_config[11] <= 0),
        key_type: i32::from(raw_config[12]),
        smooth: i32::from(raw_config[1]).clamp(0, 2),
    }
}

/// Serializes `SaveUpdatAndConfig` into `30` little-endian bytes after clamping `nResIndex` and `nBright`.
#[must_use]
pub fn encode_app_config(version: i16, raw_config: &[i16; 14]) -> [u8; CONFIG_BIN_BYTES] {
    let mut out = [0_u8; CONFIG_BIN_BYTES];
    out[..2].copy_from_slice(&version.to_le_bytes());
    for ((idx, &val), dst) in raw_config.iter().enumerate().zip(out[2..].as_chunks_mut::<2>().0) {
        let c = match idx {
            0 => clamp_res_index(i32::from(val)) as i16,
            5 => i32::from(val).clamp(0, 100) as i16,
            _ => val,
        };
        *dst = c.to_le_bytes();
    }
    out
}

/// Strips the 17-byte key prefix and trailing CR/LF from a `MusicConfig.txt` line safely.
#[must_use]
pub fn trim_music_config_line(line: &[u8]) -> &[u8] {
    let mut end = line.iter().position(|&b| b == 0).unwrap_or(line.len());
    while end > 0 && (line[end - 1] == b'\r' || line[end - 1] == b'\n') {
        end -= 1;
    }
    if end <= 17 { &[] } else { &line[17..end] }
}

/// Parses `sn.bin` (`99` name bytes + `44` count bytes) with guaranteed NUL termination.
#[must_use]
pub fn parse_sn_bin(bytes: &[u8]) -> SnTable {
    let mut group_names = [[0_u8; 9]; SN_GROUP_SLOTS];
    for (slot, chunk) in group_names.iter_mut().zip(bytes.chunks(9)) {
        let n = chunk.len().min(8);
        slot[..n].copy_from_slice(&chunk[..n]);
        slot[8] = 0;
    }
    let mut server_counts = [0_i32; SN_GROUP_SLOTS];
    if bytes.len() > 99 {
        for (dst, chunk) in server_counts.iter_mut().zip(bytes[99..].as_chunks::<4>().0) {
            *dst = i32::from_le_bytes(*chunk);
        }
    }
    SnTable {
        group_names,
        server_counts,
    }
}

/// Resolves `m_nAdmitGroup`, `m_nMaxGroup`, active group count, and daily rotated channels (`m_nDay`).
#[must_use]
pub fn compute_group_schedule(
    server_counts: &[i32; SN_GROUP_SLOTS],
    group_has_url: &[bool; SN_GROUP_SLOTS],
    group_sub_counts: &[u8; MAX_ACTIVE_GROUPS],
    day_of_month: u16,
) -> GroupSchedule {
    let mut max_group = group_has_url
        .iter()
        .position(|&has| !has)
        .map_or(10_i32, |idx| (idx as i32) - 1);
    let mut daily_channel = [0_i32; MAX_ACTIVE_GROUPS];
    for (day_slot, &sub_count) in daily_channel.iter_mut().zip(group_sub_counts.iter()) {
        let count = i32::from(sub_count);
        if count > 0 {
            let rem = i32::from(day_of_month) % count;
            *day_slot = if rem == 0 { count } else { rem };
        }
    }
    let mut admit = server_counts.iter().copied().fold(0_i32, i32::max);
    max_group = server_counts.iter().copied().fold(max_group, i32::max);
    admit -= 1;
    if group_has_url[9] {
        max_group = 9;
    }
    max_group = max_group.clamp(-1, 10);
    let active_limit = (max_group.max(0) as usize).min(SN_GROUP_SLOTS);
    let active_groups = server_counts[..active_limit].iter().filter(|&&c| c != 0).count() as i32;
    GroupSchedule {
        admit_group: admit.clamp(-1, 9),
        max_group,
        active_groups,
        daily_channel,
    }
}

/// Safely maps a UI server-group row click to a `0..10` server group index (`TMSelectServerScene.cpp:352, 549`).
#[must_use]
pub fn map_group_row_to_index(active_groups: i32, row: i32, server_counts: &[i32; SN_GROUP_SLOTS]) -> Option<usize> {
    let sn_slot = usize::try_from(active_groups.checked_sub(row)?.checked_sub(1)?).ok()?;
    let group_idx = *server_counts.get(sn_slot)? - 1;
    (0..MAX_ACTIVE_GROUPS as i32)
        .contains(&group_idx)
        .then_some(group_idx as usize)
}

/// Evaluates legacy castle-siege channel parity (`IsCastle` in `TMSelectServerScene.cpp:20-24`).
///
/// ```
/// use tmclient_common::app_config::is_castle;
/// assert!(is_castle(14, 0) && is_castle(0, 1) && !is_castle(0, 0) && !is_castle(3, 1));
/// ```
#[must_use]
pub const fn is_castle(week: i32, server_idx: i32) -> bool {
    (week % 7 == 0) && (((week / 7) & 2) != (server_idx % 2))
}

/// Sanitized `g_pItemList` index (`0..6500`, falling back to `0` on out-of-range binary records).
#[must_use]
pub fn sanitize_item_index(raw: i32) -> usize {
    if (0..MAX_ITEMLIST_LEN).contains(&raw) {
        raw as usize
    } else {
        0
    }
}

/// Resolves demo mount `(item_sindex, mount_idx, mesh2)` for `nMount` in `2360..2390` or `2960..3000`.
#[must_use]
pub fn resolve_demo_mount(n_mount: i32) -> Option<(u16, i16, u16)> {
    ((2360..2390).contains(&n_mount) || (2960..3000).contains(&n_mount)).then(|| {
        let s_index = n_mount - 2045;
        let mesh2 = match s_index {
            321..=325 => (s_index - 320) as u16,
            326..=330 => (s_index - 325) as u16,
            _ => 0,
        };
        (s_index as u16, (s_index - 315) as i16, mesh2)
    })
}

/// Decodes up to `out.len()` `stDemoHuman` (`60`-byte) records from `UI\demo*.bin` with item-index clamping.
pub fn decode_demo_actors(bytes: &[u8], out: &mut [DemoActorRecord]) -> usize {
    let mut count = 0;
    for (dst, rec) in out.iter_mut().zip(bytes.as_chunks::<DEMO_ACTOR_BYTES>().0) {
        let rd_i = |o: usize| i32::from_le_bytes([rec[o], rec[o + 1], rec[o + 2], rec[o + 3]]);
        let rd_f = |o: usize| f32::from_le_bytes([rec[o], rec[o + 1], rec[o + 2], rec[o + 3]]);
        let mut equip = [0_i32; 6];
        for (slot, chunk) in equip.iter_mut().zip(rec[..24].as_chunks::<4>().0) {
            *slot = sanitize_item_index(i32::from_le_bytes(*chunk)) as i32;
        }
        *dst = DemoActorRecord {
            equip,
            sanc: rd_i(24).clamp(0, 255),
            mount: rd_i(28),
            pos: [rd_f(32), rd_f(36)],
            target: [rd_f(40), rd_f(44)],
            angle_deg: rd_i(48),
            speed: rd_i(52),
            human_ani: rd_i(56),
        };
        count += 1;
    }
    count
}
