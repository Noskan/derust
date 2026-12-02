//! `NPCGener.txt` scalar & zero-alloc byte-slice parsers (`server/tmsrv/entities/CNPCGene.cpp`).
//!
//! Fixes negative indexing before `#` (`pList[-1]`), missing `MAX_NPCGENERATOR` bounds check,
//! and unbounded `sscanf`/`strcpy`/`strncpy` hazards under `#![forbid(unsafe_code)]`.

use crate::tables::{MAX_NPCGENERATOR, NAME_LENGTH};

use super::{next_ws_token, parse_c_int_bytes, trim_c_eol};

/// Number of movement segments per spawn group (`MAX_SEGMENT`).
pub const MAX_SEGMENT: usize = 5;

/// Spawn generator record (`NPCGENLIST` from `CNPCGene.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcGenEntry {
    pub mode: i32,
    pub minute_generate: i32,
    pub max_num_mob: i32,
    pub current_num_mob: i32,
    pub min_group: i32,
    pub max_group: i32,
    pub segment_list_x: [i32; MAX_SEGMENT],
    pub segment_list_y: [i32; MAX_SEGMENT],
    pub segment_range: [i32; MAX_SEGMENT],
    pub segment_wait: [i32; MAX_SEGMENT],
    pub segment_action: [[u8; 80]; MAX_SEGMENT],
    pub fight_action: [[u8; 80]; 4],
    pub flee_action: [[u8; 80]; 4],
    pub die_action: [[u8; 80]; 4],
    pub formation: i32,
    pub route_type: i32,
    pub offset: i32,
    pub leader_name: [u8; NAME_LENGTH],
    pub follower_name: [u8; NAME_LENGTH],
}

impl Default for NpcGenEntry {
    fn default() -> Self {
        Self {
            mode: 0,
            minute_generate: 0,
            max_num_mob: 0,
            current_num_mob: 0,
            min_group: 0,
            max_group: 0,
            segment_list_x: [0; MAX_SEGMENT],
            segment_list_y: [0; MAX_SEGMENT],
            segment_range: [0; MAX_SEGMENT],
            segment_wait: [0; MAX_SEGMENT],
            segment_action: [[0; 80]; MAX_SEGMENT],
            fight_action: [[0; 80]; 4],
            flee_action: [[0; 80]; 4],
            die_action: [[0; 80]; 4],
            formation: 0,
            route_type: 0,
            offset: 0,
            leader_name: [0; NAME_LENGTH],
            follower_name: [0; NAME_LENGTH],
        }
    }
}

/// Safely copies action string `act` when strictly under `79` bytes (`CNPCGene.cpp::SetAct`).
pub fn set_act(dest: &mut [u8; 80], act: &[u8]) -> bool {
    if act.len() >= 79 {
        return false;
    }
    dest.fill(0);
    dest[..act.len()].copy_from_slice(act);
    true
}

#[inline]
fn copy_mob_name(dst: &mut [u8; NAME_LENGTH], src: &[u8]) {
    dst.fill(0);
    let n = src.len().min(NAME_LENGTH - 1);
    dst[..n].copy_from_slice(&src[..n]);
}

#[inline]
fn apply_key_value(entry: &mut NpcGenEntry, key: &[u8], vtok: &[u8]) -> bool {
    let val = parse_c_int_bytes(vtok);
    match key {
        b"MinuteGenerate:" => entry.minute_generate = val,
        b"MaxNumMob:" => entry.max_num_mob = val,
        b"MinGroup:" => entry.min_group = val,
        b"MaxGroup:" => entry.max_group = val,
        b"Leader:" => {
            if vtok == b"0" {
                return false;
            }
            copy_mob_name(&mut entry.leader_name, vtok);
            entry.mode = 1;
        }
        b"Follower:" => {
            if vtok == b"0" {
                return false;
            }
            copy_mob_name(&mut entry.follower_name, vtok);
            entry.mode = 1;
        }
        b"RouteType:" => entry.route_type = val,
        b"Formation:" => entry.formation = val,
        b"StartWait:" => entry.segment_wait[0] = val,
        b"StartRange:" => entry.segment_range[0] = val,
        b"StartX:" => entry.segment_list_x[0] = val,
        b"StartY:" => entry.segment_list_y[0] = val,
        b"DestRange:" => entry.segment_range[4] = val,
        b"DestX:" => entry.segment_list_x[4] = val,
        b"DestY:" => entry.segment_list_y[4] = val,
        b"DestWait:" => entry.segment_wait[4] = val,
        b"Segment1Range:" => entry.segment_range[1] = val,
        b"Segment1X:" => entry.segment_list_x[1] = val,
        b"Segment1Y:" => entry.segment_list_y[1] = val,
        b"Segment1Wait:" => entry.segment_wait[1] = val,
        b"Segment2Range:" => entry.segment_range[2] = val,
        b"Segment2X:" => entry.segment_list_x[2] = val,
        b"Segment2Y:" => entry.segment_list_y[2] = val,
        b"Segment2Wait:" => entry.segment_wait[2] = val,
        b"Segment3Range:" => entry.segment_range[3] = val,
        b"Segment3X:" => entry.segment_list_x[3] = val,
        b"Segment3Y:" => entry.segment_list_y[3] = val,
        b"Segment3Wait:" => entry.segment_wait[3] = val,
        b"StartAction:" => {
            set_act(&mut entry.segment_action[0], vtok);
        }
        b"Segment1Action:" => {
            set_act(&mut entry.segment_action[1], vtok);
        }
        b"Segment2Action:" => {
            set_act(&mut entry.segment_action[2], vtok);
        }
        b"Segment3Action:" => {
            set_act(&mut entry.segment_action[3], vtok);
        }
        _ => return false,
    }
    true
}

/// Scalar `CNPCGenerator::ParseString` implementation (`CNPCGene.cpp:129-290`).
pub fn parse_npc_line_scalar(entry: &mut NpcGenEntry, line: &[u8]) -> bool {
    if line.is_empty() || line[0] == b'/' || line[0] == 0 {
        return false;
    }
    let (k, rest1) = next_ws_token(line);
    let (vtok, _) = next_ws_token(rest1);
    if vtok.len() > 80 {
        return false;
    }
    apply_key_value(entry, k, vtok)
}

/// Zero-allocation fast byte-slice `CNPCGenerator::ParseString` path (`soa_simd` parser).
#[inline]
pub fn parse_npc_line_soa(entry: &mut NpcGenEntry, line: &[u8]) -> bool {
    let mut pos = 0usize;
    while pos < line.len() && (line[pos] == b'\t' || line[pos] == b' ') {
        pos += 1;
    }
    let s = &line[pos..];
    if s.is_empty() || s[0] == b'/' || line[0] == b'/' || line[0] == 0 {
        return false;
    }
    let Some(colon) = s.iter().position(|&b| b == b':' || b.is_ascii_whitespace()) else {
        return false;
    };
    if s[colon] != b':' {
        return false;
    }
    let key = &s[..=colon];
    let (vtok, _) = next_ws_token(&s[colon + 1..]);
    if vtok.len() > 80 {
        return false;
    }
    match key[0] {
        b'S' | b'D' | b'M' | b'L' | b'F' | b'R' => apply_key_value(entry, key, vtok),
        _ => false,
    }
}

/// Parses complete `NPCGener.txt` bytes safely bounded to `MAX_NPCGENERATOR` (`8192`) blocks.
#[must_use]
pub fn parse_npc_gener_bytes(raw: &[u8], use_soa: bool) -> Vec<NpcGenEntry> {
    let mut entries: Vec<NpcGenEntry> = Vec::with_capacity(2048);
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = trim_c_eol(raw_line);
        if line.is_empty() {
            continue;
        }
        if line[0] == b'#' {
            if entries.len() >= MAX_NPCGENERATOR {
                break;
            }
            entries.push(NpcGenEntry::default());
        } else if !line.starts_with(b"/")
            && line[0] != b'\r'
            && let Some(cur) = entries.last_mut()
        {
            if use_soa {
                parse_npc_line_soa(cur, line);
            } else {
                parse_npc_line_scalar(cur, line);
            }
        }
    }
    entries
}
