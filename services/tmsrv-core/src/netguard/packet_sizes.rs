//! Minimum client packet byte sizes matching `ProcessClientMessage.cpp::ClientMessageMinSize`.

/// Returns the minimum valid wire packet size in bytes for client opcode `opcode`.
///
/// Unlisted opcodes fall back to `12` bytes (`sizeof(MSG_STANDARD)`), matching
/// `server/tmsrv/net/ProcessClientMessage.cpp:43-111`.
///
/// ```rust
/// use tmsrv_core::netguard::packet_sizes::client_message_min_size;
/// assert_eq!(client_message_min_size(0x020D), 120); // _MSG_AccountLogin
/// assert_eq!(client_message_min_size(0x036C), 52);  // _MSG_Action
/// assert_eq!(client_message_min_size(0x0367), 168); // _MSG_Attack
/// assert_eq!(client_message_min_size(0x9999), 12);  // fallback MSG_STANDARD
/// ```
#[must_use]
pub const fn client_message_min_size(opcode: u16) -> usize {
    match opcode {
        0x020D => 120,                                    // _MSG_AccountLogin
        0x0213 => 36,                                     // _MSG_CharacterLogin
        0x0215 | 0x0289 | 0x0384 | 0x0336 => 12,          // _MSG_STANDARD
        0x0211 => 48,                                     // _MSG_DeleteCharacter
        0x0FAA | 0x036C | 0x0366 | 0x0368 | 0x03CC => 52, // ReqTransper / Action / PutoutSeal
        0x02BC | 0x0333 => 140,                           // MessageLog / MessageChat
        0x020F => 36,                                     // _MSG_CreateCharacter
        0x0FDE | 0x03AB | 0x0378 | 0x0272 => 32,          // AccountSecure / AcceptParty / ShortSkill / DropItem
        0x036A | 0x028F | 0x0376 | 0x0374 | 0x028B | 0x0277 | 0x037A | 0x039F | 0x02E4 | 0x03D5 | 0x02D4 | 0x0E12
        | 0x0E0E => 20, // 20-byte fixed structs
        0x0369 | 0x028C | 0x028E | 0x0290 | 0x02F0 | 0x027B | 0x0388 | 0x0387 | 0x037E | 0x0291 | 0x0399 | 0x039A
        | 0x02CD => 16, // MSG_STANDARDPARM / REQShopList / MSG_QolTeleport
        0x037F => 44,                                     // _MSG_SendReqParty
        0x0334 => 160,                                    // _MSG_MessageWhisper
        0x0367 => 168,                                    // _MSG_Attack
        0x039D => 72,                                     // _MSG_AttackOne
        0x039E => 80,                                     // _MSG_AttackTwo
        0x0270 | 0x03F1 => 28,                            // _MSG_GetItem / _MSG_QolLootFilter
        0x03F2 => 17,                                     // _MSG_MarketReq (12B hdr + 1B sub_op + 4B req_id)
        0x0373 | 0x0398 => 36,                            // _MSG_UseItem / _MSG_ReqBuy
        0x0397 => 196,                                    // _MSG_SendAutoTrade
        0x0379 | 0x02E5 => 24,                            // _MSG_Buy / _MSG_SplitItem
        0x0383 => 156,                                    // _MSG_Trade
        0x03A6 | 0x02D3 | 0x03C0 | 0x02C4 | 0x03B5 | 0x03BA | 0x02D2 | 0x02E2 | 0x02C3 | 0x02E1 => 84, // _MSG_CombineItem*
        _ => 12,
    }
}
