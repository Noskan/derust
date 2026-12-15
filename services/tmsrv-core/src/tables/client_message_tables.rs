//! Wire opcodes, session constants, and `Language.h` IDs for Slice 13 client handlers.

use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_DB2GAME, FLAG_GAME2CLIENT, FLAG_GAME2DB};

/// Expected client protocol version (`Basedef.h::APP_VERSION`).
pub const APP_VERSION: i32 = 1758;
/// Top player slots reserved for GM logins (`Basedef.h::ADMIN_RESERV`).
pub const ADMIN_RESERV: usize = 10;
/// Session lifecycle mode waiting for DB character login confirmation (`CUser.h::USER_CHARWAIT`).
pub const USER_CHARWAIT: i32 = 12;
/// Session lifecycle mode waiting for DB response (`CUser.h::USER_WAITDB`).
pub const USER_WAITDB: i32 = 13;
/// Pre-game login confirmation mode (`CUser.h::USER_LOGIN`).
pub const USER_LOGIN: i32 = 2;

/// Slice 13 client -> game and internal forwarding opcodes (`Basedef.h`).
pub const MSG_ACCOUNT_LOGIN_OPCODE: i16 = 13 | FLAG_CLIENT2GAME;
pub const MSG_CREATE_CHARACTER_OPCODE: i16 = 15 | FLAG_CLIENT2GAME;
pub const MSG_DELETE_CHARACTER_OPCODE: i16 = 17 | FLAG_CLIENT2GAME;
pub const MSG_CHARACTER_LOGIN_OPCODE: i16 = 19 | FLAG_CLIENT2GAME;
pub const MSG_CHARACTER_LOGOUT_OPCODE: i16 = 21 | FLAG_CLIENT2GAME;
pub const MSG_MESSAGE_LOG_OPCODE: i16 = 188 | FLAG_CLIENT2GAME;
pub const MSG_ACCOUNT_SECURE_CLIENT_OPCODE: i16 =
    222 | FLAG_DB2GAME | FLAG_GAME2DB | FLAG_CLIENT2GAME | FLAG_GAME2CLIENT;
pub const MSG_REQ_TRANSPER_CLIENT_OPCODE: i16 = 170 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME | FLAG_DB2GAME | FLAG_GAME2DB;
pub const MSG_ACTION2_OPCODE: i16 = 102 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_ACTION3_OPCODE: i16 = 104 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_APPLY_BONUS_OPCODE: i16 = 119 | FLAG_CLIENT2GAME;
pub const MSG_SET_SHORT_SKILL_OPCODE: i16 = 120 | FLAG_CLIENT2GAME | FLAG_GAME2CLIENT;
pub const MSG_RESTART_OPCODE: i16 = 137 | FLAG_CLIENT2GAME;
pub const MSG_PK_MODE_OPCODE: i16 = 153 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_PING_OPCODE: i16 = 160 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;

/// Game -> DB forwarding opcodes (`Basedef.h`).
pub const MSG_DB_CREATE_CHARACTER_OPCODE: i16 = 2 | FLAG_GAME2DB;
pub const MSG_DB_ACCOUNT_LOGIN_OPCODE: i16 = 3 | FLAG_GAME2DB;
pub const MSG_DB_CHARACTER_LOGIN_OPCODE: i16 = 4 | FLAG_GAME2DB;
pub const MSG_DB_DELETE_CHARACTER_OPCODE: i16 = 9 | FLAG_GAME2DB;

/// `Language.h` string IDs used by Slice 13 client handlers.
pub const NN_SELECT_CHARACTER: i32 = 34;
pub const NN_VERSION_NOT_MATCH_RERUN: i32 = 36;
pub const NN_3_TIMS_WRONG_PASS: i32 = 37;
pub const NN_WAIT_CHECKING_BILLING: i32 = 38;
pub const DN_NOT_ALLOWED_ACCOUNT: i32 = 39;
pub const NN_USING_OTHER_SERVER_GROUP: i32 = 40;
pub const NN_NEWBIE_ZONE: i32 = 46;
pub const NN_ONLY_GUILD_MEMBERS: i32 = 47;
pub const NN_MAXIMUM_POINT_NOW: i32 = 105;
pub const NN_MAXIMUM_POINT_200_NOW: i32 = 106;
pub const NN_CANT_LEARN_OTHER_CLASS_SKILL: i32 = 107;
pub const NN_NOT_ENOUGH_SKILL_POINT: i32 = 108;
pub const NN_ALREADY_LEARNED_IT: i32 = 109;
pub const NN_NEED_MORE_LEVEL_TO_LEARN: i32 = 110;
pub const NN_NEED_MORE_MASTERY_TO_LEARN: i32 = 111;
pub const NN_ONLY_VILLAGE: i32 = 172;
pub const NN_RECONNECT: i32 = 191;
pub const DN_D_COST: i32 = 204;
pub const NN_CHILD_PAY: i32 = 206;
pub const NN_CANT_TRADE_PKMODE: i32 = 331;
pub const NN_ONLY_ONE_SKILL_LEARN: i32 = 402;
pub const NN_BEFOR_LEARN_SKILL: i32 = 403;

/// Returns `true` for client opcodes dispatched in `ProcessClientMessage` outside Slice 13 (Slices 14–20).
#[must_use]
#[inline]
pub const fn is_delegated_client_opcode(opcode: u16) -> bool {
    matches!(
        opcode as i16,
        x if x == (51 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)      // _MSG_MessageChat
            || x == (52 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)    // _MSG_MessageWhisper
            || x == (103 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_Attack
            || x == (157 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_AttackOne
            || x == (158 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_AttackTwo
            || x == (105 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_NoViewMob
            || x == (112 | FLAG_CLIENT2GAME)                      // _MSG_GetItem
            || x == (114 | FLAG_CLIENT2GAME)                      // _MSG_DropItem
            || x == (115 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_UseItem
            || x == (116 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_UpdateItem
            || x == (118 | FLAG_CLIENT2GAME | FLAG_GAME2CLIENT)   // _MSG_TradingItem
            || x == (121 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_Buy
            || x == (122 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_Sell
            || x == (123 | FLAG_CLIENT2GAME)                      // _MSG_REQShopList
            || x == (126 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_RemoveParty
            || x == (127 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_SendReqParty
            || x == (131 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_Trade
            || x == (132 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_QuitTrade
            || x == (135 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_Withdraw
            || x == (136 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_Deposit
            || x == (139 | FLAG_CLIENT2GAME)                      // _MSG_Quest
            || x == (140 | FLAG_CLIENT2GAME)                      // _MSG_Deprivate
            || x == (142 | FLAG_CLIENT2GAME)                      // _MSG_Challange
            || x == (143 | FLAG_CLIENT2GAME)                      // _MSG_ChallangeConfirm
            || x == (144 | FLAG_CLIENT2GAME)                      // _MSG_ReqTeleport
            || x == (145 | FLAG_CLIENT2GAME)                      // _MSG_ChangeCity
            || x == (151 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_SendAutoTrade
            || x == (152 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_ReqBuy
            || x == (154 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_ReqTradeList
            || x == (159 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_ReqRanking
            || x == (166 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_CombineItem
            || x == (171 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_AcceptParty
            || x == (181 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_CombineItemAilyn
            || x == (186 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_CombineItemAgatha
            || x == (192 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_CombineItemTiny
            || x == (195 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemLindy
            || x == (196 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemShany
            || x == (204 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_PutoutSeal
            || x == (205 | FLAG_CLIENT2GAME)                      // _MSG_CapsuleInfo
            || x == (210 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemOdin
            || x == (226 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemOdin2
            || x == (211 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemEhre
            || x == (212 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemExtracao
            || x == (213 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_InviteGuild
            || x == (225 | FLAG_CLIENT2GAME)                      // _MSG_CombineItemAlquimia
            || x == (228 | FLAG_CLIENT2GAME)                      // _MSG_DeleteItem
            || x == (229 | FLAG_CLIENT2GAME)                      // _MSG_SplitItem
            || x == (240 | FLAG_CLIENT2GAME)                      // _MSG_QolTeleport
            || x == (241 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_QolLootFilter
            || x == (242 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME)   // _MSG_MarketReq
            || x == (14 | FLAG_CLIENT2GAME | FLAG_DB2GAME | FLAG_GAME2DB) // _MSG_War
            || x == (18 | FLAG_CLIENT2GAME | FLAG_DB2GAME | FLAG_GAME2DB) // _MSG_GuildAlly
    )
}
