//! Binary codecs for world, guild, ranking, bug, and server-change packets.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, MAX_SERVER, NAME_LENGTH};
use dbsrv_core::ranking::RankEntry;

use super::{
    MAX_GUILDZONE, MsgHeader, WireError, encode_signal, ensure_len, rd_i16, rd_i32, rd_i64, wr_i16, wr_i32, wr_i64,
};

pub const SZ_DB_BUG_REPORT: usize = 184;
pub const SZ_UPDATE_EXP_RANKING: usize = 64;
pub const SZ_SEND_EXP_RANKING: usize = 172;
pub const SZ_GUILD_ZONE_REPORT: usize = 32;
pub const SZ_GUILD_REPORT: usize = 212;
pub const SZ_GUILD_ALLY: usize = 20;
pub const SZ_GUILD_INFO: usize = 24;
pub const SZ_DB_SERVER_CHANGE: usize = 20;
pub const SZ_DB_CNF_SERVER_CHANGE: usize = 80;

/// `MSG_DBBugReport` (`184` B, `_MSG_DBBugReport` = `0x0828`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgDbBugReport {
    pub header: MsgHeader,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub mob_name: [u8; NAME_LENGTH],
    pub server: i32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub text: [u8; 128],
}

impl MsgDbBugReport {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_DBBugReport", buf, SZ_DB_BUG_REPORT)?;
        let mut account_name = [0u8; ACCOUNTNAME_LENGTH];
        let mut mob_name = [0u8; NAME_LENGTH];
        let mut text = [0u8; 128];
        account_name.copy_from_slice(&buf[12..28]);
        mob_name.copy_from_slice(&buf[28..44]);
        text.copy_from_slice(&buf[56..184]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            account_name,
            mob_name,
            server: rd_i32(buf, 44),
            pos_x: rd_i32(buf, 48),
            pos_y: rd_i32(buf, 52),
            text,
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_DBBugReport", out, SZ_DB_BUG_REPORT)?;
        out[..SZ_DB_BUG_REPORT].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_DB_BUG_REPORT as u16;
        hdr.encode(out);
        out[12..28].copy_from_slice(&self.account_name);
        out[28..44].copy_from_slice(&self.mob_name);
        wr_i32(out, 44, self.server);
        wr_i32(out, 48, self.pos_x);
        wr_i32(out, 52, self.pos_y);
        out[56..184].copy_from_slice(&self.text);
        Ok(SZ_DB_BUG_REPORT)
    }
}

/// Decodes a `52`-byte packed `STRUCT_RANKING`.
pub fn decode_ranking(buf: &[u8]) -> RankEntry {
    let mut name = [0u8; 32];
    name.copy_from_slice(&buf[0..32]);
    RankEntry {
        name,
        value: rd_i64(buf, 32),
        class_master: rd_i32(buf, 40),
        level: rd_i32(buf, 44),
        class: rd_i32(buf, 48),
    }
}

/// Encodes a [`RankEntry`] into `52` packed bytes (`STRUCT_RANKING`).
pub fn encode_ranking(entry: &RankEntry, out: &mut [u8]) {
    out[..32].copy_from_slice(&entry.name);
    wr_i64(out, 32, entry.value);
    wr_i32(out, 40, entry.class_master);
    wr_i32(out, 44, entry.level);
    wr_i32(out, 48, entry.class);
}

/// `MSG_UpdateExpRanking` (`64` B, `_MSG_UpdateExpRanking` = `0x4D02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgUpdateExpRanking {
    pub header: MsgHeader,
    pub rank_info: RankEntry,
}

impl MsgUpdateExpRanking {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_UpdateExpRanking", buf, SZ_UPDATE_EXP_RANKING)?;
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            rank_info: decode_ranking(&buf[12..64]),
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_UpdateExpRanking", out, SZ_UPDATE_EXP_RANKING)?;
        let mut hdr = self.header;
        hdr.size = SZ_UPDATE_EXP_RANKING as u16;
        hdr.encode(out);
        encode_ranking(&self.rank_info, &mut out[12..64]);
        Ok(SZ_UPDATE_EXP_RANKING)
    }
}

/// `MSG_SendExpRanking` (`172` B, `_MSG_GrindRankingData` = `0x4501`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgSendExpRanking {
    pub header: MsgHeader,
    pub rank_position: i32,
    pub player_above: RankEntry,
    pub player_rank: RankEntry,
    pub player_under: RankEntry,
}

impl MsgSendExpRanking {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_SendExpRanking", out, SZ_SEND_EXP_RANKING)?;
        out[..SZ_SEND_EXP_RANKING].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_SEND_EXP_RANKING as u16;
        hdr.encode(out);
        wr_i32(out, 12, self.rank_position);
        encode_ranking(&self.player_above, &mut out[16..68]);
        encode_ranking(&self.player_rank, &mut out[68..120]);
        encode_ranking(&self.player_under, &mut out[120..172]);
        Ok(SZ_SEND_EXP_RANKING)
    }
}

/// `MSG_GuildZoneReport` (`32` B, `0x080D`).
pub fn decode_guild_zone_report(buf: &[u8]) -> Result<(MsgHeader, [i32; MAX_GUILDZONE]), WireError> {
    ensure_len("MSG_GuildZoneReport", buf, SZ_GUILD_ZONE_REPORT)?;
    let mut guild = [0i32; MAX_GUILDZONE];
    for (i, g) in guild.iter_mut().enumerate() {
        *g = rd_i32(buf, 12 + i * 4);
    }
    Ok((MsgHeader::decode(buf)?, guild))
}

/// `MSG_GuildReport` (`212` B, `0x0427`).
pub fn encode_guild_report(id: u16, charged: &[[i32; MAX_GUILDZONE]; MAX_SERVER]) -> Vec<u8> {
    let mut out = vec![0u8; SZ_GUILD_REPORT];
    MsgHeader::new(SZ_GUILD_REPORT, super::opcodes::GUILD_REPORT, id).encode(&mut out);
    for (srv, row) in charged.iter().enumerate() {
        for (z, &val) in row.iter().enumerate() {
            wr_i32(&mut out, 12 + (srv * MAX_GUILDZONE + z) * 4, val);
        }
    }
    out
}

/// `MSG_GuildAlly` (`20` B, `0x0E12`).
pub fn decode_guild_ally(buf: &[u8]) -> Result<(MsgHeader, i32, i32), WireError> {
    ensure_len("MSG_GuildAlly", buf, SZ_GUILD_ALLY)?;
    Ok((MsgHeader::decode(buf)?, rd_i32(buf, 12), rd_i32(buf, 16)))
}

/// `MSG_GuildInfo` (`24` B, `0x0E13`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgGuildInfo {
    pub header: MsgHeader,
    pub guild: i32,
    pub info: GuildInfo,
}

impl MsgGuildInfo {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_GuildInfo", buf, SZ_GUILD_INFO)?;
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            guild: rd_i32(buf, 12),
            info: GuildInfo {
                fame: rd_i16(buf, 16),
                clan: buf[18] as i8,
                citizen: buf[19] as i8,
                sub1: buf[20] as i8,
                sub2: buf[21] as i8,
                sub3: buf[22] as i8,
            },
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_GuildInfo", out, SZ_GUILD_INFO)?;
        out[..SZ_GUILD_INFO].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_GUILD_INFO as u16;
        hdr.encode(out);
        wr_i32(out, 12, self.guild);
        wr_i16(out, 16, self.info.fame);
        out[18] = self.info.clan as u8;
        out[19] = self.info.citizen as u8;
        out[20] = self.info.sub1 as u8;
        out[21] = self.info.sub2 as u8;
        out[22] = self.info.sub3 as u8;
        Ok(SZ_GUILD_INFO)
    }
}

/// `MSG_DBServerChange` (`20` B, `0x0814`).
pub fn decode_server_change(buf: &[u8]) -> Result<(MsgHeader, i32, i32), WireError> {
    ensure_len("MSG_DBServerChange", buf, SZ_DB_SERVER_CHANGE)?;
    Ok((MsgHeader::decode(buf)?, rd_i32(buf, 12), rd_i32(buf, 16)))
}

/// `MSG_DBCNFServerChange` (`80` B, `0x052A`).
pub fn encode_cnf_server_change(id: u16, account: &[u8; ACCOUNTNAME_LENGTH], enc: &[u8; 52]) -> Vec<u8> {
    let mut out = vec![0u8; SZ_DB_CNF_SERVER_CHANGE];
    MsgHeader::new(SZ_DB_CNF_SERVER_CHANGE, super::opcodes::DB_CNF_SERVER_CHANGE, id).encode(&mut out);
    out[12..28].copy_from_slice(account);
    out[28..80].copy_from_slice(enc);
    out
}

/// `MSG_DBSetIndex` (`24` B = `MSG_STANDARDPARM3`, `0x0423`).
pub fn encode_db_set_index(id: u16, server_index: i32, sapphire: i32, trans_flag: i32) -> Vec<u8> {
    encode_signal(super::opcodes::DB_SET_INDEX, id, &[server_index, sapphire, trans_flag])
}
