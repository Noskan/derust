//! Core domain types and module declarations for the DBSrv wire & persistence protocol.

pub mod account_codec;
pub mod account_types;
pub mod cipher;
pub mod framer;
pub mod market_wire;
pub mod mob_codec;
pub mod types;

/// Stream handshake magic expected on the first 4 bytes of every peer connection (`0x1F11F311`).
pub const INITCODE: u32 = 0x1F11_F311;
/// Size in bytes of the fixed protocol packet header (`HEADER` in `CPSock.h`).
pub const HEADER_SIZE: usize = 12;
/// Maximum allowed wire packet size in bytes (`MAX_MESSAGE_SIZE` in `CPSock.h`).
pub const MAX_MESSAGE_SIZE: usize = 8192;
/// Default receive buffer capacity (`128 KiB`).
pub const RECV_BUFFER_SIZE: usize = 128 * 1024;
/// Default send buffer capacity (`128 KiB`).
pub const SEND_BUFFER_SIZE: usize = 128 * 1024;
/// Maximum growable server send buffer capacity (`16 MiB`, matching commit `1cbcdba`).
pub const MAX_SEND_BUFFER_SIZE: usize = 16 * 1024 * 1024;

/// Maximum number of TMSrv game servers connected to a DBSrv (`MAX_SERVER`).
pub const MAX_SERVER: usize = 10;
/// Maximum number of server groups (`MAX_SERVERGROUP`).
pub const MAX_SERVERGROUP: usize = 10;
/// Maximum concurrent players per TMSrv channel (`MAX_USER`).
pub const MAX_USER: usize = 1000;
/// Maximum concurrent accounts per DBSrv (`MAX_USER * MAX_SERVER`).
pub const MAX_DBACCOUNT: usize = MAX_USER * MAX_SERVER;
/// Fixed capacity of the global grind experience ranking table (`MAX_RANK_INDEX`).
pub const MAX_RANK_INDEX: usize = 500;
/// Maximum cross-server guild transfer mappings (`MAX_TRANS`).
pub const MAX_TRANS: usize = 20_480;

/// Character slots per account (`MOB_PER_ACCOUNT`).
pub const MOB_PER_ACCOUNT: usize = 4;
/// Equipment slots per character (`MAX_EQUIP`).
pub const MAX_EQUIP: usize = 16;
/// Inventory carry slots per character (`MAX_CARRY`).
pub const MAX_CARRY: usize = 64;
/// Shared storage chest slots per account (`MAX_CARGO`).
pub const MAX_CARGO: usize = 128;
/// Active affect slots per character (`MAX_AFFECT`).
pub const MAX_AFFECT: usize = 32;
/// Total tracked item slots per account (`4 * (16 + 64) + 128 = 448`).
pub const TOTAL_ITEM_SLOTS: usize = MOB_PER_ACCOUNT * (MAX_EQUIP + MAX_CARRY) + MAX_CARGO;

/// Fixed-width account name buffer size (`ACCOUNTNAME_LENGTH`).
pub const ACCOUNTNAME_LENGTH: usize = 16;
/// Fixed-width password buffer size (`ACCOUNTPASS_LENGTH`).
pub const ACCOUNTPASS_LENGTH: usize = 16;
/// Fixed-width character name buffer size (`NAME_LENGTH`).
pub const NAME_LENGTH: usize = 16;
/// Byte size of an on-disk/binary `STRUCT_ACCOUNTFILE` record.
pub const ACCOUNT_FILE_SIZE: usize = 8640;
/// Byte size of `STRUCT_MOB`.
pub const MOB_SIZE: usize = 1024;
/// Byte size of `STRUCT_MOBEXTRA`.
pub const MOBEXTRA_SIZE: usize = 536;
/// Byte size of `STRUCT_SCORE`.
pub const SCORE_SIZE: usize = 48;
/// Byte size of `STRUCT_AFFECT`.
pub const AFFECT_SIZE: usize = 8;
/// Byte size of `STRUCT_ITEM`.
pub const ITEM_SIZE: usize = 8;

/// Packet direction flag: Game Server -> DB Server (`FLAG_GAME2DB`).
pub const FLAG_GAME2DB: u16 = 0x0800;
/// Packet direction flag: DB Server -> Game Server (`FLAG_DB2GAME`).
pub const FLAG_DB2GAME: u16 = 0x0400;

/// Evolution tier value for Arch (`ARCH`).
pub const CLASS_MASTER_ARCH: i16 = 1;
/// Evolution tier value for Mortal (`MORTAL`).
pub const CLASS_MASTER_MORTAL: i16 = 2;
/// Evolution tier value for Celestial (`CELESTIAL`).
pub const CLASS_MASTER_CELESTIAL: i16 = 3;
/// Evolution tier value for Celestial CS (`CELESTIALCS`).
pub const CLASS_MASTER_CELESTIAL_CS: i16 = 4;
/// Evolution tier value for Sub-Celestial (`SCELESTIAL`).
pub const CLASS_MASTER_SCELESTIAL: i16 = 5;

/// Item effect ID carrying the upper 8 bits of a guild ID (`EF_HWORDGUILD`).
pub const EF_HWORDGUILD: u8 = 56;
/// Item effect ID carrying the lower 8 bits of a guild ID (`EF_LWORDGUILD`).
pub const EF_LWORDGUILD: u8 = 57;

/// Errors raised by `dbsrv-core` protocol codecs, framing, and domain parsers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    /// Wire handshake failed because the 4-byte stream magic did not equal [`INITCODE`].
    #[error("invalid handshake magic {0:#010x} (expected {INITCODE:#010x})")]
    InvalidHandshake(u32),
    /// Packet size field fell outside [`HEADER_SIZE`]..=[`MAX_MESSAGE_SIZE`].
    #[error("invalid packet size {0} (must be in {HEADER_SIZE}..={MAX_MESSAGE_SIZE})")]
    InvalidPacketSize(usize),
    /// Caller buffer was too small for encoding/decoding a fixed-size wire structure.
    #[error("buffer too small: needed {needed} bytes, got {available}")]
    BufferTooSmall {
        /// Minimum required byte length.
        needed: usize,
        /// Actual byte slice length provided.
        available: usize,
    },
    /// Send buffer exceeded its configured capacity limit (`nSendBufferMax`).
    #[error("send buffer full (capacity {capacity}, requested {requested})")]
    SendBufferFull {
        /// Maximum configured capacity in bytes.
        capacity: usize,
        /// Required total bytes to queue the outgoing packet.
        requested: usize,
    },
    /// Receive buffer could not accept more bytes without dropping buffered frames.
    #[error("receive buffer full (capacity {0} bytes)")]
    RecvBufferFull(usize),
    /// Parsed field contained an invalid slot or capacity bound.
    #[error("invalid field {field}: {reason}")]
    InvalidField {
        /// Field or structure name.
        field: &'static str,
        /// Human-readable validation failure.
        reason: String,
    },
}
