/// @file Rejects.cpp
/// @brief w2_tmsrv_rejects_total{handler,motivo} (core/Rejects.h).
#include <string.h>

#include "common/Basedef.h"
#include "core/Language.h"
#include "core/Rejects.h"

namespace
{

struct Slot
{
	const char* handler;
	char motivo[40];
	double value;
};

Slot g_slots[W2_REJECT_SLOTS];
int g_used = 0;

// O pedido atual (TmRejectScope).
const char* g_handler = nullptr;
int g_conn = 0;
int g_type = 0;
bool g_counted = false;

#define N(x) { _NN_##x, #x }
const struct
{
	int id;
	const char* name;
} kMessageNames[] = {
	N(Get_Skill_Point), N(Weapon_Enchanted), N(Get_Watching_Town_Mission), N(Watching_Town_Success),
	N(Watching_Town_Awarded), N(Qest06Complete), N(Qest07Complete), N(Qest08Complete), N(Qest09Complete),
	N(Qest10Complete), N(Qest11Complete), N(Qest12Complete), N(Qest13Complete), N(Qest14Complete),
	N(Qest15Complete), N(Qest16Complete), N(ServerRebootAfter_1minute), N(Rerun_Game_For_Auto_Patch),
	N(ServerReboot_After_30Sec), N(ServerReboot_Takes_10min), N(ServerReboot_After_10Sec), N(ServerReboot_Now),
	N(Bad_Network_Packets), N(Only_Guild_Master_can), N(Champions_Cant_Challange), N(Last_Challange_Cant),
	N(Allready_Challanged), N(Cant_Get_More_Challanger), N(Need_Sign_Of_Challanger), N(Challanged),
	N(Cant_Create_More_Summons), N(1_Kind_Summon_in_1_Party), N(Party_Full_Cant_Summon), N(SelectCharacter),
	N(ServerReboot_Cant_Connect), N(Version_Not_Match_Rerun), N(3_Tims_Wrong_Pass), N(Wait_Checking_Billing),
	N(Using_Other_Server_Group), N(Wait_Checking_Billing_t), N(Not_Allowed_Account_t),
	N(Using_Other_Server_Group_t), N(Cant_Deposit_That_Much), N(Cant_Withdraw_That_Much), N(Newbie_zone),
	N(Only_Guild_Members), N(Cant_Summon_Dead_Person), N(Summon_Not_Allowed_Here), N(Too_High_Level_To_Summon),
	N(Not_Enough_Mana), N(Level_Up), N(3_Quarters_Bonus), N(2_Quarters_Bonus), N(1_Quarters_Bonus),
	N(Teleport_Gate_Requir), N(Gather_7_Clistals), N(Equip_Weapon_To_Enchant), N(Only_Nomal_Weapons),
	N(Give_You_Some_Reward), N(Guard_This_Village), N(Monster_Attaking_Us_Help), N(Thanks_for_Helping_us),
	N(Youve_Done_It_Already), N(Cant_Drop_Here), N(Guild_Medal_Cant_Be_Droped), N(Only_To_Equips),
	N(Cant_Refine_More), N(Fail_To_Refine), N(Fail_To_Level_Up), N(No_Return_Point), N(No_Key),
	N(Wrong_Trade_Packet1), N(Only_With_Guild_Master), N(Already_Trading), N(Havent_Money_So_Much),
	N(Opponent_Havent_Money), N(Each_Of_You_Havent_Space), N(You_Have_No_Space_To_Trade),
	N(Opponent_Have_No_Space_To), N(Wrong_Trade_Packet2), N(Summon), N(Cant_Use_Killed), N(Not_Connected),
	N(Cant_Use_To_Yourself), N(Cant_Use_To_Killed), N(Only_To_Party_Or_Guild), N(Didnt_Learn_Summon_Skill),
	N(Cant_Use_That_Here), N(Too_High_Level), N(Relocate), N(Reply), N(No_One_To_Reply),
	N(Only_Guild_Member_Can), N(Maximum_Point_Now), N(Maximum_Point_200_Now), N(Cant_Learn_Other_Class_Skill),
	N(Not_Enough_Skill_Point), N(Already_Learned_It), N(Need_More_Level_To_Learn),
	N(Need_More_Mastery_To_Learn), N(Only_Merchant_Sells), N(Not_Enough_Money), N(Only_Guild_Master_Can_Buy_It),
	N(He_Is_Not_Merchant), N(Only_Merchant_Buy_Yours), N(Dropped_Current_Party_First2), N(Not_Connected2),
	N(Other_Partys_Member), N(Have_Own_Party_Already), N(Dropped_Current_Party_First), N(Partys_Full),
	N(Billing_Notice3), N(Billing_Notice4), N(Billing_Notice5), N(Billing_Notice6), N(Try_Reconnect),
	N(No_Account_With_That_Name), N(Wrong_Password), N(Your_Account_From_Others), N(Guild_Battle_Notice1),
	N(Guild_Battle_Notice2), N(Guild_Battle_Notice3), N(Guild_Battle_Notice4), N(Guild_Battle_Notice5),
	N(Guild_Battle_Notice6), N(Below_lv20_No_Exp_Loss), N(In_Arena_No_Exp_Loss), N(Only_Guild_Master_Can),
	N(Disqualified_By_Guild_Master), N(Disqualify), N(Haven_Guild_Medal), N(Deprivate), N(CarryFull),
	N(Equip_Particle), N(Purify_Particle), N(Need_1000000_Gold), N(Hurry_Helping_them), N(Party_Only),
	N(Need_Pure_Divine), N(Initialize_Skill), N(Need_10_Particle), N(Processing_Complete), N(Disabled_Account),
	N(No_Guild_Members), N(CastleQuest_Initialize), N(Deny_Whisper), N(Need_5000000_Gold), N(Cant_Sell_Potion),
	N(Guild_Tax_0_to_30), N(CantWhenAutoTrade), N(ItemSold), N(OnlyVillage), N(Only_Named_Guild),
	N(Only_Once_Per_Day), N(Refine_Success), N(My_King_Bless1), N(My_King_Bless2), N(Need_Level),
	N(King1_Killed), N(King2_Killed), N(Kingdom), N(King), N(Set_Warp), N(Need_Master), N(Need_Guild_Medal),
	N(Reconnect), N(Battle_In_Progress), N(Battle_Started), N(Leaving_kingdom), N(Next_Chance),
	N(Congratulations), N(Stat_Initialized), N(Cant_with_armor), N(Child_Pay), N(War_Stop), N(Cant_Declare_War),
	N(Party_Level_Limit), N(Summon_Guild), N(Only_Village), N(Zakum_Quest_empty), N(Only_Level1_Armor),
	N(Only_Level2_Armor), N(Only_Level3_Armor), N(Only_Level4_Armor), N(Only_By_Water_Scroll),
	N(Party_Leader_Only), N(NewbieQuest_Already1), N(NewbieQuest_Cheerup1), N(NewbieQuest_Complete1),
	N(NewbieQuest_Reward1), N(NewbieQuest_Already2), N(NewbieQuest_Cheerup2), N(NewbieQuest_Complete2),
	N(NewbieQuest_Reward2), N(NewbieQuest_Already3), N(NewbieQuest_Cheerup3), N(NewbieQuest_Complete3),
	N(NewbieQuest_Reward3), N(NewbieQuest_Already4), N(NewbieQuest_Cheerup4), N(NewbieQuest_Complete4),
	N(NewbieQuest_Reward4), N(BR_Start1), N(BR_Start2), N(BR_Start3), N(BR_Rewarded), N(BR_Ready1),
	N(BR_Ready2), N(BR_Ready3), N(INCUBATED), N(Cant_Upgrade_More), N(Mount_Growth), N(Mount_Not_Match),
	N(Cure_animals), N(Cured), N(Cure_failed), N(Incu_Wait_More), N(Incu_Proceed), N(Mount_Level),
	N(Mount_died), N(3rd_village_limit), N(Only_Sunday), N(Treasure_Map), N(TicketUsed), N(CombineFailed),
	N(Wrong_Combination), N(Item_Arrived), N(Cant_get_more_than_2G), N(Only_when_castle_war),
	N(Only_same_kingdom), N(Ally_Stop), N(Cant_Declare_Ally), N(Need_5_materials), N(snowimp_create_success),
	N(snowimp_need_2MGold), N(Someone_is_on_quest), N(Only_at_tor_alter), N(Only_quiz_time), N(Level_limit),
	N(Message_Sent), N(New_Class_quest), N(New_Class_quest_Lv), N(Set_Soul), N(Soul_Merged),
	N(Go_to_skill_master), N(Sepherot_created), N(VS_Server), N(NoEmptySlot), N(NewCharacter),
	N(Soul_n_8_Sephera), N(Congratulations_Trans), N(Need_8_Sephera), N(Cant_in_castle_war), N(SameCharAlready),
	N(NeedMoreExp), N(BelongToS), N(You_get_the_Apple), N(Already_you_have), N(YouNeedTicket),
	N(Incorrect_kicked), N(Quiz_Cleared), N(Only_By_Quiz_Scroll), N(Only_at_south_of), N(VS_Battle),
	N(Party_Battle1), N(Party_Battle2), N(Party_Battle3), N(Guild_Battle), N(You_need_feeding_mount),
	N(Cant_trade_pkmode), N(No_Lotto_Result_Yet), N(Lotto_No_0), N(Lotto_No_1), N(Lotto_No_2), N(Lotto_No_3),
	N(Lotto_No_5), N(FromMonday), N(Level_Limit2), N(HitNumber), N(SelectedNumber), N(CantEatMore),
	N(SameLevelOnly), N(Need_Elixer), N(Quiz2_Cleared), N(Night_Limited), N(Night_Already), N(Water_Cleared),
	N(Chat_Prohibition), N(No_Speak), N(Chat_Free), N(Event_Stop), N(Hell_Clear), N(Not_KillBoss),
	N(Not_Teleport), N(Not_NeedUp), N(Killed_Boss), N(Used_Chao), N(Not_StatInit), N(Another_Server),
	N(Not_SellItem), N(End_Service), N(Name_Khepra), N(CantGetItem), N(CantAdultUsed),
	N(Only_when_castle_start), N(Castle_Can_charge), N(Stop_Service), N(Cant_MoveItem), N(Need_ExpMore),
	N(Need_Trans), N(Need_BeforeQuest), N(NoHave_Quest), N(SND_MESSAGE), N(NOT_TRANSITEM), N(ITEM_DESTROY),
	N(NotEquip_Saturday), N(Need_Kingdom), N(NeedOverSapp), N(Complete_Quest), N(GAMEROOM_ITEM), N(PLUS_POINT),
	N(Only_OneSkillLearn), N(Befor_LearnSkill), N(Cash_ChargeOk), N(Cash_ChargeErr), N(NOTUSE_TRANS),
	N(NOTUSE_YET), N(Maximum_Point_255_Now), N(EquipArmor_Refine), N(Crack_Block), N(GIVE_TOWN_TAX),
	N(CANT_USE_NIGHTMARE), N(CHANGE_PASSWORD), N(GSTRING_ERR), N(CANT_USE_ID), N(OPEN_HELLGATE),
	N(Check_User_Info), N(LockSetMessage), N(CanelMessage), N(LockCheckMessage), N(LockPsSetMessage),
	N(LockPsChangeMessage), N(LockPsWrongPassMessage), N(Refine_Down), N(CantCreateGOD2), N(CantUseIt),
	N(AlreadyClosing), N(NotMatchMission), N(ClearMission), N(NOT_TRANS3ITEM), N(FUll_CARRY), N(APPLY_EVENT),
	N(CANT_APPLY_EVENT), N(KINGDOM_BLUE), N(KINGDOM_RED), N(SWAR_AHEAD), N(SWAR_TRUCE), N(GIVEUP_SERVERWAR),
	N(Charm_Stone), N(PARTY_TEL), N(WAITFORDELCHAR), N(WAITFORLOGIN), N(PASSWORDERROR), N(ISNOTALLOWEDACCOUNT),
	N(GETJEWALITEM), N(FAILURE), N(Maximum_Point_320_Now), N(NOT_SUBJECT_TO_EVENT), N(LIMITDURING_OVER),
	N(AUCTION_END), N(AUCTION_PLACE), N(NEWBIEEVENTSERVER), N(LIMIT_FAME), N(GOD2CHARONLY_), N(MOREKILLPOINT),
	N(CHANNELWAR_ZONE), N(MAC_Block), N(MAX_ACCOUNTMAC), N(ONLYTRADE), N(NOSTOCK), N(PINCODE_3TIMES),
	N(MAX_BAG), N(GUILDCREATECLAN), N(ENCAMPMENTBORN),
};
#undef N

/// Mensagens da tabela que não são recusa: sucesso, recompensa, aviso ou o resultado de um sorteio
/// (o pedido foi aceito e o item foi gasto).
const int kOutcome[] = {
	_NN_Get_Skill_Point, _NN_Weapon_Enchanted, _NN_Get_Watching_Town_Mission, _NN_Watching_Town_Success,
	_NN_Watching_Town_Awarded, _NN_Qest06Complete, _NN_Qest07Complete, _NN_Qest08Complete, _NN_Qest09Complete,
	_NN_Qest10Complete, _NN_Qest11Complete, _NN_Qest12Complete, _NN_Qest13Complete, _NN_Qest14Complete,
	_NN_Qest15Complete, _NN_Qest16Complete, _NN_ServerRebootAfter_1minute, _NN_Rerun_Game_For_Auto_Patch,
	_NN_ServerReboot_After_30Sec, _NN_ServerReboot_Takes_10min, _NN_ServerReboot_After_10Sec,
	_NN_ServerReboot_Now, _NN_Challanged, _NN_SelectCharacter, _NN_Wait_Checking_Billing,
	_NN_Wait_Checking_Billing_t, _NN_Level_Up, _NN_3_Quarters_Bonus, _NN_2_Quarters_Bonus, _NN_1_Quarters_Bonus,
	_NN_Give_You_Some_Reward, _NN_Guard_This_Village, _NN_Monster_Attaking_Us_Help, _NN_Thanks_for_Helping_us,
	_NN_Fail_To_Refine, _NN_Summon, _NN_Relocate, _NN_Reply, _NN_Billing_Notice3, _NN_Billing_Notice4,
	_NN_Billing_Notice5, _NN_Billing_Notice6, _NN_Guild_Battle_Notice1, _NN_Guild_Battle_Notice2,
	_NN_Guild_Battle_Notice3, _NN_Guild_Battle_Notice4, _NN_Guild_Battle_Notice5, _NN_Guild_Battle_Notice6,
	_NN_Below_lv20_No_Exp_Loss, _NN_In_Arena_No_Exp_Loss, _NN_Disqualify, _NN_Deprivate, _NN_Equip_Particle,
	_NN_Purify_Particle, _NN_Hurry_Helping_them, _NN_Initialize_Skill, _NN_Processing_Complete,
	_NN_CastleQuest_Initialize, _NN_ItemSold, _NN_Refine_Success, _NN_My_King_Bless1, _NN_My_King_Bless2,
	_NN_King1_Killed, _NN_King2_Killed, _NN_Kingdom, _NN_King, _NN_Set_Warp, _NN_Reconnect, _NN_Battle_Started,
	_NN_Leaving_kingdom, _NN_Next_Chance, _NN_Congratulations, _NN_Stat_Initialized, _NN_War_Stop,
	_NN_Summon_Guild, _NN_NewbieQuest_Complete1, _NN_NewbieQuest_Reward1, _NN_NewbieQuest_Complete2,
	_NN_NewbieQuest_Reward2, _NN_NewbieQuest_Complete3, _NN_NewbieQuest_Reward3, _NN_NewbieQuest_Complete4,
	_NN_NewbieQuest_Reward4, _NN_BR_Start1, _NN_BR_Start2, _NN_BR_Start3, _NN_BR_Rewarded, _NN_BR_Ready1,
	_NN_BR_Ready2, _NN_BR_Ready3, _NN_INCUBATED, _NN_Mount_Growth, _NN_Cured, _NN_Cure_failed, _NN_Incu_Proceed,
	_NN_Mount_Level, _NN_Mount_died, _NN_Treasure_Map, _NN_TicketUsed, _NN_CombineFailed, _NN_Item_Arrived,
	_NN_Ally_Stop, _NN_snowimp_create_success, _NN_Message_Sent, _NN_New_Class_quest, _NN_New_Class_quest_Lv,
	_NN_Set_Soul, _NN_Soul_Merged, _NN_Go_to_skill_master, _NN_Sepherot_created, _NN_NewCharacter,
	_NN_Congratulations_Trans, _NN_You_get_the_Apple, _NN_Quiz_Cleared, _NN_VS_Battle, _NN_Party_Battle1,
	_NN_Party_Battle2, _NN_Party_Battle3, _NN_Guild_Battle, _NN_Lotto_No_0, _NN_Lotto_No_1, _NN_Lotto_No_2,
	_NN_Lotto_No_3, _NN_Lotto_No_5, _NN_HitNumber, _NN_SelectedNumber, _NN_Quiz2_Cleared, _NN_Water_Cleared,
	_NN_Chat_Free, _NN_Event_Stop, _NN_Hell_Clear, _NN_Killed_Boss, _NN_Used_Chao, _NN_Name_Khepra,
	_NN_Castle_Can_charge, _NN_Complete_Quest, _NN_PLUS_POINT, _NN_Cash_ChargeOk, _NN_GIVE_TOWN_TAX,
	_NN_OPEN_HELLGATE, _NN_ClearMission, _NN_APPLY_EVENT, _NN_KINGDOM_BLUE, _NN_KINGDOM_RED, _NN_SWAR_AHEAD,
	_NN_SWAR_TRUCE, _NN_GETJEWALITEM, _NN_FAILURE, _NN_AUCTION_END, _NN_Refine_Down, _NN_Charm_Stone,
};

void Clean(char* out, size_t size, const char* in)
{
	size_t n = 0;
	for (; in != nullptr && in[n] != 0 && n + 1 < size; n++)
	{
		const char c = in[n];
		const bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
		out[n] = ok ? c : '_';
	}
	out[n] = 0;
	if (n == 0 && size > 1)
		strcpy(out, "_");
}

Slot* Find(const char* handler, const char* motivo)
{
	for (int i = 0; i < g_used; i++)
		if (strcmp(g_slots[i].handler, handler) == 0 && strcmp(g_slots[i].motivo, motivo) == 0)
			return &g_slots[i];
	return nullptr;
}

/// A série da recusa, criando se couber; senão `outro` (do handler, ou geral).
Slot* Series(const char* handler, const char* motivo)
{
	Slot* s = Find(handler, motivo);
	if (s != nullptr)
		return s;
	int perHandler = 0;
	for (int i = 0; i < g_used; i++)
		perHandler += strcmp(g_slots[i].handler, handler) == 0;
	// Reserva duas vagas: o `outro` do handler e o geral.
	if (perHandler >= W2_REJECT_PER_HANDLER - 1 || g_used >= W2_REJECT_SLOTS - 2)
	{
		if (g_used >= W2_REJECT_SLOTS - 1)
			handler = "outro";
		motivo = "outro";
		s = Find(handler, motivo);
		if (s != nullptr)
			return s;
	}
	s = &g_slots[g_used++];
	s->handler = handler;
	strcpy(s->motivo, motivo);
	s->value = 0;
	return s;
}

void Count(const char* motivo)
{
	if (g_handler == nullptr || g_counted)
		return;
	g_counted = true;
	char clean[sizeof(Slot::motivo)];
	Clean(clean, sizeof(clean), motivo);
	Series(g_handler, clean)->value += 1;
}

}  // namespace

TmRejectScope::TmRejectScope(int conn, int type, int client)
	: m_handler(g_handler), m_conn(g_conn), m_type(g_type), m_counted(g_counted)
{
	g_handler = nullptr;
	if (client && conn > 0 && conn < MAX_USER)
	{
		g_handler = TmHandlerName(type);
		if (g_handler == nullptr)
			g_handler = "sem_handler";
	}
	g_conn = conn;
	g_type = type;
	g_counted = false;
}

TmRejectScope::~TmRejectScope()
{
	g_handler = m_handler;
	g_conn = m_conn;
	g_type = m_type;
	g_counted = m_counted;
}

void TmReject(const char* motivo)
{
	Count(motivo);
}

void TmRejectMessage(int conn, const char* message)
{
	if (g_handler == nullptr || g_counted || conn != g_conn || message == nullptr || message[0] == 0)
		return;
	// A mensagem da tabela (pelo endereço, ou pelo texto quando o handler copiou para um buffer).
	int id = -1;
	const char* first = g_pMessageStringTable[0];
	if (message >= first && message < first + sizeof(g_pMessageStringTable) && (message - first) % 128 == 0)
		id = (int)((message - first) / 128);
	else
		for (int i = 1; i < MAX_STRING && id < 0; i++)
			if (g_pMessageStringTable[i][0] == message[0] && strcmp(g_pMessageStringTable[i], message) == 0)
				id = i;
	if (id < 0 || !TmMessageIsRefusal(id))
		return;
	const char* name = TmMessageName(id);
	char motivo[sizeof(Slot::motivo)];
	if (name == nullptr)
		snprintf(motivo, sizeof(motivo), "msg_%d", id);
	Count(name != nullptr ? name : motivo);
}

const char* TmHandlerName(int type)
{
	switch (type)
	{
	case _MSG_AccountLogin:
		return "AccountLogin";
	case _MSG_CharacterLogin:
		return "CharacterLogin";
	case _MSG_CharacterLogout:
		return "CharacterLogout";
	case _MSG_DeleteCharacter:
		return "DeleteCharacter";
	case _MSG_ReqTransper:
		return "ReqTransper";
	case _MSG_MessageLog:
		return "MessageLog";
	case _MSG_CreateCharacter:
		return "CreateCharacter";
	case _MSG_AccountSecure:
		return "AccountSecure";
	case _MSG_MessageChat:
		return "MessageChat";
	case _MSG_Action:
	case _MSG_Action2:
	case _MSG_Action3:
		return "Action";
	case _MSG_Motion:
		return "Motion";
	case _MSG_NoViewMob:
		return "NoViewMob";
	case _MSG_Restart:
		return "Restart";
	case _MSG_Deprivate:
		return "Deprivate";
	case _MSG_Challange:
		return "Challange";
	case _MSG_ChallangeConfirm:
		return "ChallangeConfirm";
	case _MSG_ReqTeleport:
		return "ReqTeleport";
	case _MSG_REQShopList:
		return "REQShopList";
	case _MSG_Deposit:
		return "Deposit";
	case _MSG_Withdraw:
		return "Withdraw";
	case _MSG_RemoveParty:
		return "RemoveParty";
	case _MSG_SendReqParty:
		return "SendReqParty";
	case _MSG_AcceptParty:
		return "AcceptParty";
	case _MSG_TradingItem:
		return "TradingItem";
	case _MSG_MessageWhisper:
		return "MessageWhisper";
	case _MSG_ChangeCity:
		return "ChangeCity";
	case _MSG_PKMode:
		return "PKMode";
	case _MSG_ReqTradeList:
		return "ReqTradeList";
	case _MSG_UpdateItem:
		return "UpdateItem";
	case _MSG_Quest:
		return "Quest";
	case _MSG_SetShortSkill:
		return "SetShortSkill";
	case _MSG_Attack:
	case _MSG_AttackOne:
	case _MSG_AttackTwo:
		return "Attack";
	case _MSG_DropItem:
		return "DropItem";
	case _MSG_GetItem:
		return "GetItem";
	case _MSG_QuitTrade:
		return "QuitTrade";
	case _MSG_UseItem:
		return "UseItem";
	case _MSG_ApplyBonus:
		return "ApplyBonus";
	case _MSG_SendAutoTrade:
		return "SendAutoTrade";
	case _MSG_ReqBuy:
		return "ReqBuy";
	case _MSG_Buy:
		return "Buy";
	case _MSG_Sell:
		return "Sell";
	case _MSG_Trade:
		return "Trade";
	case _MSG_SplitItem:
		return "SplitItem";
	case _MSG_UpdateScore:
		return "UpdateScore";
	case _MSG_CombineItem:
		return "CombineItem";
	case _MSG_ReqRanking:
		return "ReqRanking";
	case _MSG_CombineItemEhre:
		return "CombineItemEhre";
	case _MSG_CombineItemTiny:
		return "CombineItemTiny";
	case _MSG_CombineItemShany:
		return "CombineItemShany";
	case _MSG_CombineItemAilyn:
		return "CombineItemAilyn";
	case _MSG_CombineItemAgatha:
		return "CombineItemAgatha";
	case _MSG_CombineItemOdin:
	case _MSG_CombineItemOdin2:
		return "CombineItemOdin";
	case _MSG_DeleteItem:
		return "DeleteItem";
	case _MSG_InviteGuild:
		return "InviteGuild";
	case _MSG_CombineItemLindy:
		return "CombineItemLindy";
	case _MSG_CombineItemAlquimia:
		return "CombineItemAlquimia";
	case _MSG_CombineItemExtracao:
		return "CombineItemExtracao";
	case _MSG_GuildAlly:
		return "GuildAlly";
	case _MSG_War:
		return "War";
	case _MSG_CapsuleInfo:
		return "CapsuleInfo";
	case _MSG_PutoutSeal:
		return "PutoutSeal";
	}
	return nullptr;
}

const char* TmMessageName(int id)
{
	for (const auto& m : kMessageNames)
		if (m.id == id)
			return m.name;
	return nullptr;
}

bool TmMessageIsRefusal(int id)
{
	for (int o : kOutcome)
		if (o == id)
			return false;
	return id > 0;
}

int TmRejectsRender(char* out, int size)
{
	int len = snprintf(out, (size_t)size,
		"# HELP w2_tmsrv_rejects_total Pedidos de cliente recusados por um handler (mensagem de recusa ou saída sem efeito).\n"
		"# TYPE w2_tmsrv_rejects_total counter\n");
	if (len < 0 || len >= size)
		return -1;
	for (int i = 0; i < g_used; i++)
	{
		const int n = snprintf(out + len, (size_t)(size - len), "w2_tmsrv_rejects_total{handler=\"%s\",motivo=\"%s\"} %.0f\n",
			g_slots[i].handler, g_slots[i].motivo, g_slots[i].value);
		if (n < 0 || n >= size - len)
			return -1;
		len += n;
	}
	return len;
}

double TmRejectCount(const char* handler, const char* motivo)
{
	double sum = 0;
	for (int i = 0; i < g_used; i++)
		if (strcmp(g_slots[i].handler, handler) == 0 && (motivo == nullptr || strcmp(g_slots[i].motivo, motivo) == 0))
			sum += g_slots[i].value;
	return sum;
}

void TmRejectsReset()
{
	g_used = 0;
}
