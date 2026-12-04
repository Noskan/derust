//! Opcode-to-handler name mapping matching `server/tmsrv/core/Rejects.cpp::TmHandlerName`.

/// Returns the handler name used as the `handler` Prometheus label for client packet `opcode`.
///
/// ```rust
/// use tmsrv_core::metrics::handlers::tm_handler_name;
/// assert_eq!(tm_handler_name(0x020D), Some("AccountLogin"));
/// assert_eq!(tm_handler_name(0x036C), Some("Action"));
/// assert_eq!(tm_handler_name(0x9999), None);
/// ```
#[must_use]
pub const fn tm_handler_name(opcode: u16) -> Option<&'static str> {
    match opcode {
        0x020D => Some("AccountLogin"),
        0x0213 => Some("CharacterLogin"),
        0x0215 => Some("CharacterLogout"),
        0x0211 => Some("DeleteCharacter"),
        0x0FAA => Some("ReqTransper"),
        0x02BC => Some("MessageLog"),
        0x020F => Some("CreateCharacter"),
        0x0FDE => Some("AccountSecure"),
        0x0333 => Some("MessageChat"),
        0x036C | 0x0366 | 0x0368 => Some("Action"),
        0x036A => Some("Motion"),
        0x0369 => Some("NoViewMob"),
        0x0289 => Some("Restart"),
        0x028C => Some("Deprivate"),
        0x028E => Some("Challange"),
        0x028F => Some("ChallangeConfirm"),
        0x0290 => Some("ReqTeleport"),
        0x027B => Some("REQShopList"),
        0x0388 => Some("Deposit"),
        0x0387 => Some("Withdraw"),
        0x037E => Some("RemoveParty"),
        0x037F => Some("SendReqParty"),
        0x03AB => Some("AcceptParty"),
        0x0376 => Some("TradingItem"),
        0x0334 => Some("MessageWhisper"),
        0x0291 => Some("ChangeCity"),
        0x0399 => Some("PKMode"),
        0x039A => Some("ReqTradeList"),
        0x0374 => Some("UpdateItem"),
        0x028B => Some("Quest"),
        0x0378 => Some("SetShortSkill"),
        0x0367 | 0x039D | 0x039E => Some("Attack"),
        0x0272 => Some("DropItem"),
        0x0270 => Some("GetItem"),
        0x0384 => Some("QuitTrade"),
        0x0373 => Some("UseItem"),
        0x0277 => Some("ApplyBonus"),
        0x0397 => Some("SendAutoTrade"),
        0x0398 => Some("ReqBuy"),
        0x0379 => Some("Buy"),
        0x037A => Some("Sell"),
        0x0383 => Some("Trade"),
        0x02E5 => Some("SplitItem"),
        0x0336 => Some("UpdateScore"),
        0x03A6 => Some("CombineItem"),
        0x039F => Some("ReqRanking"),
        0x02D3 => Some("CombineItemEhre"),
        0x03C0 => Some("CombineItemTiny"),
        0x02C4 => Some("CombineItemShany"),
        0x03B5 => Some("CombineItemAilyn"),
        0x03BA => Some("CombineItemAgatha"),
        0x02D2 | 0x02E2 => Some("CombineItemOdin"),
        0x02E4 => Some("DeleteItem"),
        0x03D5 => Some("InviteGuild"),
        0x02C3 => Some("CombineItemLindy"),
        0x02E1 => Some("CombineItemAlquimia"),
        0x02D4 => Some("CombineItemExtracao"),
        0x0E12 => Some("GuildAlly"),
        0x0E0E => Some("War"),
        0x02CD => Some("CapsuleInfo"),
        0x03CC => Some("PutoutSeal"),
        _ => None,
    }
}
