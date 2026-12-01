/// @file sc_world.cpp
/// @brief Cenários de mundo: quests de NPC, buff do Carbuncle, portões, cidade, visão, ranking.
#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"
#include "net/GetFunc.h"
#include "systems/CCastleZakum.h"
#include "core/Rejects.h"

using namespace sc;

namespace
{

/// Os NPCs vivos com o Merchant pedido (o tipo do NPC no _MSG_Quest).
std::vector<int> NpcsByMerchant(int merchant)
{
	std::vector<int> out;
	for (int i = MAX_USER; i < MAX_MOB; i++)
		if (pMob[i].Mode != MOB_EMPTY && pMob[i].MOB.Merchant == merchant)
			out.push_back(i);
	return out;
}

/// O NPC de quest com Merchant 100 e o grau (EF_GRADE0 do Equip[0]) pedido.
int QuestNpc(int grade)
{
	for (int i : NpcsByMerchant(100))
		for (int k = 0; k < 3; k++)
			if (pMob[i].MOB.Equip[0].stEffect[k].cEffect == EF_GRADE0 && pMob[i].MOB.Equip[0].stEffect[k].cValue == grade)
				return i;
	return 0;
}

/// Ao lado do NPC (a fala dele, SendSay, vai só para a grade em volta) e clica.
void TalkTo(Player& p, int npc)
{
	p.Teleport(pMob[npc].TargetX + 1, pMob[npc].TargetY + 1);
	p.Clear();
	p.ClickNpc(npc);
}

bool HasAffect(const Player& p, int type)
{
	for (const STRUCT_AFFECT& a : p.Mob().Affect)
		if (a.Type == type && a.Time > 0)
			return true;
	return false;
}

}  // namespace

/// /bug #5: o Carbuncle_Wind (perto do campo de treino e ao lado do Coveiro) só falava e não dava
/// buff, porque os dados do W2PP vinham com os ShortSkill dele em 255. O global_server_data.py
/// corrige para 41, 43, 44 e 45 (NPC_SHORTSKILL_FIX). Cada Carbuncle_Wind do mundo dá os quatro.
SCENARIO(world_carbuncle_wind_buffs_bug5)
{
	const std::vector<int> carbs = NpcsByMerchant(120);
	REQUIRE_MSG(!carbs.empty(), "nenhum Carbuncle_Wind (Merchant 120) no mundo");
	for (int npc : carbs)
	{
		Player& p = Login();
		std::vector<int> types;
		for (int k = 0; k < 4; k++)
		{
			const int skill = pMob[npc].MOB.ShortSkill[k];
			CHECK_MSG(skill != 255, "%s (%d) com ShortSkill[%d] 255: a correção dos dados não chegou", pMob[npc].MOB.MobName, npc, k);
			if (skill != 255 && g_pSpell[skill].AffectType > 0)
				types.push_back(g_pSpell[skill].AffectType);
		}
		TalkTo(p, npc);
		for (int t : types)
			CHECK_MSG(HasAffect(p, t), "%s em %d,%d não deu o buff de tipo %d", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY, t);
		CHECK(p.Got(_MSG_UpdateScore));
		CHECK(p.SawMessage(_SN_CARBUNCLEMSG));
		Note("%s em %d,%d: %zu buffs", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY, types.size());
	}

	// Do nível 100 em diante, só a recusa.
	Char c;
	c.level = 101;
	Player& high = Login(c);
	TalkTo(high, carbs[0]);
	CHECK(high.SawMessage(_NN_Level_Limit2));
	for (const STRUCT_AFFECT& a : high.Mob().Affect)
		CHECK_EQ(a.Type, 0);
}

/// O Coveiro: nível 40 a 115 com o item 4038 leva à área da quest (e gasta o item); sem o item,
/// pede; fora da faixa, recusa.
SCENARIO(world_quest_coveiro)
{
	const int npc = QuestNpc(0);
	REQUIRE_MSG(npc, "sem o Coveiro (Merchant 100, grau 0)");

	Player& low = Login();
	TalkTo(low, npc);
	CHECK(low.SawMessage(_NN_Level_limit));

	Char c;
	c.level = 50;
	Player& p = Login(c);
	TalkTo(p, npc);
	CHECK(p.SawMessage(_SN_BRINGITEM));
	CHECK_EQ(p.Mob().QuestFlag, 0);

	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(4038);
	TalkTo(p, npc);
	CHECK_EQ(p.Mob().QuestFlag, 1);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
	CHECK(p.Got(_MSG_SendItem));
	CHECK_MSG(std::abs(p.X() - 2398) <= 3 && std::abs(p.Y() - 2105) <= 3, "o Coveiro levou para %d,%d", p.X(), p.Y());
}

/// O Perzen grau 10 (do Global) troca o 4110 pelo cavalo de 30 dias 3989, com a data, como os
/// Perzen de grau 7 a 9; antes não tinha quest e ficava calado.
SCENARIO(world_quest_perzen_grade10)
{
	const int npc = QuestNpc(10);
	REQUIRE_MSG(npc, "sem o Perzen grau 10 (Merchant 100, grau 10)");
	Player& p = Login();
	TalkTo(p, npc);
	CHECK(p.SawMessage(_SN_BRINGITEM));
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(4110);
	TalkTo(p, npc);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 3989);
	CHECK_EQ(BASE_CheckItemDate(&p.MOB().Carry[slot]), 0);	// com a data: não vence ao equipar
}

/// O Sobrevivente sem o Selo Trancado (4127) pede o item; com ele, dá 100 entradas de Kefra.
SCENARIO(world_quest_sobrevivente)
{
	const int npc = QuestNpc(22);
	REQUIRE_MSG(npc, "sem o Sobrevivente (Merchant 100, grau 22)");
	Player& p = Login();
	TalkTo(p, npc);
	CHECK(p.SawMessage(_SN_BRINGITEM));
	const int before = p.Mob().extra.KefraTicket;
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(4127);
	TalkTo(p, npc);
	CHECK_EQ(p.Mob().extra.KefraTicket, before + 100);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
}

/// NPC que o cliente trata como de quest e que o servidor não atende responde que não há quest.
SCENARIO(world_quest_npc_without_quest)
{
	const int npc = FindNpc("Juli");
	REQUIRE_MSG(npc, "sem a Juli (Merchant 100, grau 12)");
	Player& p = Login();
	TalkTo(p, npc);
	CHECK(p.SawMessage(_NN_NoHave_Quest));
}

/// O Jardineiro: o mesmo com o nível 116 a 190 e o item 4039.
SCENARIO(world_quest_jardineiro)
{
	const int npc = QuestNpc(1);
	REQUIRE_MSG(npc, "sem o Jardineiro (Merchant 100, grau 1)");
	Char c;
	c.level = 150;
	Player& p = Login(c);
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(4039);
	TalkTo(p, npc);
	CHECK_EQ(p.Mob().QuestFlag, 2);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
	CHECK_MSG(std::abs(p.X() - 2234) <= 3 && std::abs(p.Y() - 1714) <= 3, "o Jardineiro levou para %d,%d", p.X(), p.Y());
}

/// A primeira quest do Treinador (Merchant 36): com o item 451 (que fica), dá o 682 e o buff 44,
/// uma vez só.
SCENARIO(world_quest_treinador1)
{
	const std::vector<int> npcs = NpcsByMerchant(36);
	REQUIRE_MSG(!npcs.empty(), "sem o Treinador 1 (Merchant 36)");
	const int npc = npcs[0];

	Player& p = Login();
	p.MOB().Carry[p.FreeCarry()] = Item(451);
	TalkTo(p, npc);
	CHECK_EQ(p.Mob().extra.QuestInfo.Mortal.Newbie, 1);
	CHECK_MSG(p.FindCarry(682) >= 0, "não deu o item 682");
	CHECK(p.FindCarry(451) >= 0);
	CHECK(HasAffect(p, 44) || p.Got(_MSG_SendAffect));
	CHECK(p.Got(_MSG_UpdateCarry));

	TalkTo(p, npc);
	CHECK(p.SawMessage(_NN_NewbieQuest_Already1));
}

/// Os portões (_MSG_ReqTeleport na casa do portão): o do campo de Armia é de graça; o de Noatum
/// cobra 700, recusa sem dinheiro e não faz nada fora de um portão. O reino dono de Noatum
/// (g_pGuildZone[4].ChargeClan) passa de graça; a capa 543 dá o Clan 7 (BASE_GetCurrentScore).
/// Sem dono, o ChargeClan é 0: quem não tem reino paga como os outros (antes passava de graça).
SCENARIO(world_teleport_gates)
{
	Char c;
	c.coin = 0;
	c.equip.push_back({ 15, Item(543) });
	Player& p = Login(c);
	REQUIRE_MSG(p.MOB().Clan == 7, "a capa 543 não deu o reino (Clan %d)", p.MOB().Clan);
	REQUIRE(g_pGuildZone[4].ChargeClan != 7);
	p.Clear();
	p.SendParm(_MSG_ReqTeleport, 0);	// no campo de treino: nenhum portão
	CHECK(!p.Got(_MSG_Action));

	p.Teleport(2141, 2069);
	p.Clear();
	p.SendParm(_MSG_ReqTeleport, 0);
	CHECK_MSG(std::abs(p.X() - 2588) <= 4 && std::abs(p.Y() - 2096) <= 4, "o portão do campo levou para %d,%d", p.X(), p.Y());
	CHECK(p.Got(_MSG_Action, [](const Packet& a) { return a.As<MSG_Action>().Effect == 1; }));

	p.Teleport(2117, 2101);
	p.Clear();
	p.SendParm(_MSG_ReqTeleport, 0);
	CHECK(p.SawMessage(_NN_Not_Enough_Money));
	CHECK(std::abs(p.X() - 2117) <= 1 && std::abs(p.Y() - 2101) <= 1);

	p.MOB().Coin = 1000;
	p.SendParm(_MSG_ReqTeleport, 0);
	CHECK_EQ(p.MOB().Coin, 300);
	CHECK_MSG(BASE_GetVillage(p.X(), p.Y()) == 4, "o portão de Noatum levou para %d,%d", p.X(), p.Y());

	// Sem reino, com o castelo sem dono: paga.
	g_pGuildZone[4].ChargeClan = 0;
	Char nc;
	nc.coin = 1000;
	Player& none = Login(nc);
	REQUIRE(none.MOB().Clan == 0);
	none.Teleport(2117, 2101);
	none.SendParm(_MSG_ReqTeleport, 0);
	CHECK_EQ(none.MOB().Coin, 300);
	CHECK(BASE_GetVillage(none.X(), none.Y()) == 4);

	// O reino dono passa de graça.
	g_pGuildZone[4].ChargeClan = 7;
	Char owner = c;
	owner.coin = 1000;
	Player& o = Login(owner);
	o.Teleport(2117, 2101);
	o.SendParm(_MSG_ReqTeleport, 0);
	CHECK_EQ(o.MOB().Coin, 1000);
	CHECK(BASE_GetVillage(o.X(), o.Y()) == 4);
}

/// As salas do castelo do Zakum só deixam entrar o grupo da quest. Quem não é do grupo volta à
/// posição em que estava, e o movimento não vale (o original devolvia o jogador e aplicava o
/// movimento assim mesmo: ele entrava, e o cliente ficava uma casa atrás do servidor).
SCENARIO(world_castle_zakum_room_blocks_move)
{
	TmRejectsReset();
	Player& p = Login();
	p.Teleport(2280, 1236);	// logo abaixo da sala { 2273, 1210, 2291, 1232 }
	const int x = p.X(), y = p.Y();
	REQUIRE(!CCastleZakum::InCastleRoom(x, y));
	p.Clear();
	CHECK(!p.Walk(x, 1229));
	CHECK_MSG(p.X() == x && p.Y() == y, "o jogador foi para %d,%d (estava em %d,%d)", p.X(), p.Y(), x, y);
	CHECK(p.Got(_MSG_Action, [&](const Packet& a) {
		const MSG_Action& m = a.As<MSG_Action>();
		return m.Effect == 1 && m.TargetX == x && m.TargetY == y;
	}));
	CHECK_EQ(TmRejectCount("Action", "castelo_zakum"), 1.0);

	// Fora das salas, o mesmo jogador anda.
	CHECK(p.Walk(x + 4, y + 2));
}

/// A cidade do personagem (bits altos do Merchant) muda para a vila onde ele está; fora de vila,
/// nada muda.
SCENARIO(world_change_city)
{
	Player& p = Login();
	const unsigned char before = p.MOB().Merchant;
	p.SendParm(_MSG_ChangeCity, 0);	// campo de treino: fora das vilas
	CHECK_EQ(p.MOB().Merchant, before);

	p.Teleport(2460, 1990);	// Erion
	CHECK_EQ(BASE_GetVillage(p.X(), p.Y()), 2);
	p.SendParm(_MSG_ChangeCity, 0);
	CHECK_EQ(p.MOB().Merchant >> 6, 2);
	CHECK_EQ(p.MOB().Merchant & 0x3F, before & 0x3F);
}

/// O cliente pede um mob que não vê: à vista, o servidor manda o mob; longe, manda tirar.
SCENARIO(world_no_view_mob)
{
	Player& p = Login();
	const int near = FindMob("Porco", p.X(), p.Y(), 15);
	REQUIRE_MSG(near, "nenhum Porco à vista do campo de treino");
	p.Clear();
	p.SendParm(_MSG_NoViewMob, near);
	CHECK(p.Got(_MSG_CreateMob, [&](const Packet& m) { return m.As<MSG_CreateMob>().MobID == near; }));

	const std::vector<int> all = FindMobs("Porco", p.X(), p.Y());
	int far = 0;
	for (int i : all)
		if (std::abs(pMob[i].TargetX - p.X()) > VIEWGRIDX || std::abs(pMob[i].TargetY - p.Y()) > VIEWGRIDY)
			far = i;
	REQUIRE_MSG(far, "nenhum Porco fora da vista");
	p.Clear();
	p.SendParm(_MSG_NoViewMob, far);
	CHECK(p.Got(_MSG_RemoveMob));
}

/// O pedido de duelo de ranking chega ao outro; quem recusa sussurros recusa também o pedido.
SCENARIO(world_ranking_request)
{
	Player& a = Login();
	Player& b = Login();
	b.Clear();
	a.SendParm2(_MSG_ReqRanking, b.id, 0);
	const Packet* req = b.Last(_MSG_ReqRanking);
	REQUIRE_MSG(req, "o pedido de ranking não chegou");
	CHECK_EQ(req->As<MSG_STANDARDPARM2>().Parm1, a.id);
	CHECK_EQ(a.User().RankingTarget, b.id);

	Player& c = Login();
	c.User().Whisper = 1;
	a.Clear();
	a.SendParm2(_MSG_ReqRanking, c.id, 0);
	CHECK(a.SawMessage(_NN_Deny_Whisper));
	CHECK(!c.Got(_MSG_ReqRanking));
}

/// O Rei do reino (Merchant 14 e 15): do nível 219 (sem capa, 255) em diante, com as safiras da
/// taxa (Sapphire, 8 na partida), dá a capa do reino dele e gasta as safiras. O pedido ao DBSrv
/// (_MSG_DBUpdateSapphire) leva no Parm se o reino é o 7: antes ia sem o Parm (12 bytes), e o
/// DBSrv lia 4 bytes além da mensagem para decidir se dobrava ou cortava a taxa.
SCENARIO(world_king_mantle_sapphire)
{
	int king = 0;
	for (int i = MAX_USER; i < MAX_MOB && !king; i++)
		if (pMob[i].Mode != MOB_EMPTY && (pMob[i].MOB.Merchant == 14 || pMob[i].MOB.Merchant == 15) && pMob[i].MOB.Clan != 0)
			king = i;
	REQUIRE_MSG(king, "sem o Rei (Merchant 14 ou 15, com reino)");
	const int clan = pMob[king].MOB.Clan;
	REQUIRE_MSG(Sapphire == 8, "a taxa de safiras não é a da partida (%d)", Sapphire);

	Char c;
	c.level = 260;
	for (int i = 0; i < 8; i++)
		c.carry.push_back({ 10 + i, Item(697) });
	Player& p = Login(c);
	REQUIRE(p.MOB().Equip[15].sIndex == 0);
	TalkTo(p, king);	// confirm 0: só diz quantas safiras
	CHECK(p.SawMessage(_DN_Need_D_Sapphire));
	CHECK_EQ(p.FindCarry(697), 10);

	const size_t before = DBRequests().size();
	p.Clear();
	p.ClickNpc(king, 1);
	CHECK_EQ(p.FindCarry(697), -1);
	CHECK_EQ(p.MOB().Equip[15].sIndex, clan == 7 ? 545 : 546);
	const Packet* update = nullptr;
	for (size_t i = before; i < DBRequests().size(); i++)
		if (DBRequests()[i].Type() == _MSG_DBUpdateSapphire)
			update = &DBRequests()[i];
	REQUIRE_MSG(update, "o Rei não avisou o DBSrv da taxa de safiras");
	CHECK_EQ(update->Size(), static_cast<int>(sizeof(MSG_STANDARDPARM)));
	CHECK_EQ(update->As<MSG_STANDARDPARM>().Parm, clan == 7 ? 1 : 0);
	Note("%s (reino %d) em %d,%d", pMob[king].MOB.MobName, clan, pMob[king].TargetX, pMob[king].TargetY);
}

/// O GetEmptyMobGrid confere a altura da casa candidata (achado da varredura do mapa, sw_map.cpp):
/// alvo em parede com vizinha andável acha a vizinha, e alvo ocupado não manda para a parede.
SCENARIO(world_empty_grid_checks_candidate)
{
	Player& p = Login();
	auto walkable = [](int x, int y) { return pHeightGrid[y][x] != 127; };
	// Uma parede com a casa de cima à esquerda (a primeira do anel) livre e andável.
	int wx = 0, wy = 0;
	for (int y = 2; y < MAX_GRIDY - 2 && !wx; y++)
		for (int x = 2; x < MAX_GRIDX - 2 && !wx; x++)
			if (!walkable(x, y) && walkable(x - 1, y - 1) && pMobGrid[y - 1][x - 1] == 0)
			{
				wx = x;
				wy = y;
			}
	REQUIRE_MSG(wx, "nenhuma parede com vizinha andável no mapa");
	int tx = wx, ty = wy;
	CHECK(GetEmptyMobGrid(p.id, &tx, &ty));
	CHECK(walkable(tx, ty));

	// Uma casa andável ocupada com a primeira do anel em parede: o resultado é andável.
	int ox = 0, oy = 0;
	for (int y = 2; y < MAX_GRIDY - 2 && !ox; y++)
		for (int x = 2; x < MAX_GRIDX - 2 && !ox; x++)
			if (walkable(x, y) && pMobGrid[y][x] == 0 && !walkable(x - 1, y - 1) && pMobGrid[y - 1][x - 1] == 0)
			{
				ox = x;
				oy = y;
			}
	REQUIRE_MSG(ox, "nenhuma casa andável com parede em cima à esquerda");
	pMobGrid[oy][ox] = static_cast<unsigned short>(MAX_MOB - 1);
	tx = ox;
	ty = oy;
	const bool found = GetEmptyMobGrid(p.id, &tx, &ty);
	pMobGrid[oy][ox] = 0;
	CHECK(found);
	CHECK(walkable(tx, ty));
}

/// Mover para uma casa ocupada por outro mob desvia no servidor para a casa livre e avisa o
/// cliente (antes o laço não tinha break, saía sempre em i == -1 e voltava sem GridMulticast: o
/// cliente ia para a casa livre enquanto o servidor mantinha o jogador parado, acumulando
/// `cra point: 1 type: 5`). Sem nenhuma casa livre ao alcance, devolve _MSG_Action3 na posição atual.
SCENARIO(world_action_occupied_target_redirects)
{
	int cx = 0, cy = 0;
	for (int y = 2080; y <= 2140 && !cx; y++)
	{
		for (int x = 2080; x <= 2140 && !cx; x++)
		{
			const int ch = pHeightGrid[y][x];
			if (ch == 127)
				continue;
			bool clear = true;
			for (int dy = -5; dy <= 5 && clear; dy++)
				for (int dx = -5; dx <= 5 && clear; dx++)
				{
					const int h = pHeightGrid[y + dy][x + dx];
					const int diff = h > ch ? h - ch : ch - h;
					if (h == 127 || pMobGrid[y + dy][x + dx] != 0 || diff >= MH)
						clear = false;
				}
			if (clear)
			{
				cx = x;
				cy = y;
			}
		}
	}
	REQUIRE_MSG(cx, "nenhum bloco aberto 11x11 perto de Armia");

	Player& a = Login();
	Player& b = Login();
	a.Teleport(cx - 4, cy);
	b.Teleport(cx, cy);
	REQUIRE(a.X() == cx - 4);
	REQUIRE(a.Y() == cy);
	REQUIRE(b.X() == cx);
	REQUIRE(b.Y() == cy);

	// 1. Rota vazia (como os bots de carga e _MSG_Action2).
	Step(1000);
	a.Clear();
	{
		MSG_Action m{};
		m.Type = _MSG_Action;
		m.PosX = static_cast<short>(a.X());
		m.PosY = static_cast<short>(a.Y());
		m.TargetX = static_cast<short>(b.X());
		m.TargetY = static_cast<short>(b.Y());
		m.Speed = a.MOB().CurrentScore.AttackRun & 0xF;
		a.Send(m);
	}
	CHECK(a.X() != cx - 4 || a.Y() != cy);
	CHECK(!(a.X() == b.X() && a.Y() == b.Y()));
	CHECK_EQ(pMobGrid[a.Y()][a.X()], a.id);
	CHECK_EQ(pMobGrid[b.Y()][b.X()], b.id);
	CHECK_EQ(pMobGrid[cy][cx - 4], 0);
	CHECK(pHeightGrid[a.Y()][a.X()] != 127);
	CHECK(a.Got(_MSG_Action, [&](const Packet& p) {
		const MSG_Action m = p.As<MSG_Action>();
		return m.TargetX == a.X() && m.TargetY == a.Y() && m.Effect == 0 && m.Route[0] != 0;
	}));

	// 2. Rota preenchida (como o cliente real).
	a.Teleport(cx - 4, cy);
	Step(1000);
	a.Clear();
	{
		MSG_Action m{};
		m.Type = _MSG_Action;
		m.PosX = static_cast<short>(a.X());
		m.PosY = static_cast<short>(a.Y());
		m.TargetX = static_cast<short>(b.X());
		m.TargetY = static_cast<short>(b.Y());
		m.Speed = a.MOB().CurrentScore.AttackRun & 0xF;
		int rx = b.X(), ry = b.Y();
		BASE_GetRoute(a.X(), a.Y(), &rx, &ry, m.Route, 4, (char*)pHeightGrid, MH);
		a.Send(m);
	}
	CHECK(a.X() != cx - 4 || a.Y() != cy);
	CHECK(!(a.X() == b.X() && a.Y() == b.Y()));
	CHECK_EQ(pMobGrid[a.Y()][a.X()], a.id);
	CHECK_EQ(pMobGrid[b.Y()][b.X()], b.id);
	CHECK_EQ(pMobGrid[cy][cx - 4], 0);
	CHECK(pHeightGrid[a.Y()][a.X()] != 127);
	CHECK(a.Got(_MSG_Action, [&](const Packet& p) {
		const MSG_Action m = p.As<MSG_Action>();
		return m.TargetX == a.X() && m.TargetY == a.Y() && m.Effect == 0 && m.Route[0] != 0;
	}));

	// 3. Alvo cercado sem nenhuma casa livre ao redor: mantém posição e envia _MSG_Action3.
	a.Teleport(cx - 4, cy);
	std::vector<std::pair<int, int>> filled;
	for (int y = b.Y() - 4; y <= b.Y() + 4; y++)
		for (int x = b.X() - 4; x <= b.X() + 4; x++)
			if (pMobGrid[y][x] == 0)
			{
				pMobGrid[y][x] = static_cast<unsigned short>(MAX_MOB - 1);
				filled.push_back({ x, y });
			}
	Step(1000);
	a.Clear();
	{
		MSG_Action m{};
		m.Type = _MSG_Action;
		m.PosX = static_cast<short>(a.X());
		m.PosY = static_cast<short>(a.Y());
		m.TargetX = static_cast<short>(b.X());
		m.TargetY = static_cast<short>(b.Y());
		m.Speed = a.MOB().CurrentScore.AttackRun & 0xF;
		a.Send(m);
	}
	for (const auto& [x, y] : filled)
		pMobGrid[y][x] = 0;

	CHECK_EQ(a.X(), cx - 4);
	CHECK_EQ(a.Y(), cy);
	CHECK_EQ(pMobGrid[cy][cx - 4], a.id);
	CHECK(a.Got(_MSG_Action3, [&](const Packet& p) {
		const MSG_Action m = p.As<MSG_Action>();
		return m.Effect == 1 && m.TargetX == cx - 4 && m.TargetY == cy;
	}));

	// 4. Primeira casa livre do anel tem degrau de altura: tenta outras vizinhas no anel 1.
	a.Teleport(cx - 1, cy);
	const char savedH = pHeightGrid[cy - 1][cx - 1];
	const int baseH = pHeightGrid[cy][cx];
	pHeightGrid[cy - 1][cx - 1] = static_cast<char>(baseH <= 90 ? baseH + 27 : baseH - 27);
	Step(1000);
	a.Clear();
	{
		MSG_Action m{};
		m.Type = _MSG_Action;
		m.PosX = static_cast<short>(a.X());
		m.PosY = static_cast<short>(a.Y());
		m.TargetX = static_cast<short>(b.X());
		m.TargetY = static_cast<short>(b.Y());
		m.Speed = a.MOB().CurrentScore.AttackRun & 0xF;
		a.Send(m);
	}
	pHeightGrid[cy - 1][cx - 1] = savedH;

	CHECK(a.X() != cx - 1 || a.Y() != cy);
	CHECK(!(a.X() == b.X() && a.Y() == b.Y()));
	CHECK(!(a.X() == cx - 1 && a.Y() == cy - 1));
	CHECK_EQ(pMobGrid[a.Y()][a.X()], a.id);
	CHECK_EQ(pMobGrid[cy][cx - 1], 0);
	CHECK(a.Got(_MSG_Action, [&](const Packet& p) {
		const MSG_Action m = p.As<MSG_Action>();
		return m.TargetX == a.X() && m.TargetY == a.Y() && m.Effect == 0;
	}));
	CHECK(!a.Got(_MSG_Action3));
}
