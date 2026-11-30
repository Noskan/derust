/// @file sw_quests.cpp
/// @brief Varredura dos NPCs de quest (docs/TESTES.md, T3).
///
/// O cliente decide o que mandar ao clicar num NPC pelo tipo que vê (`Score.Merchant & 0xF`, que o
/// GetCurrentScore monta do MOB.Merchant) e pela cabeça (TMFieldScene::MouseClick_NPC e
/// MouseClick_QuestNPC): os tipos 4 e 8 a 15 mandam o _MSG_Quest (direto ou depois da caixa de
/// confirmação). A varredura faz o mesmo clique em cada NPC desses, com personagens de vários níveis
/// e das quatro classes (mortal, arch, celestial e sub), com Parm2 0 e 1, e confere:
///   - o NPC responde (`<NPC>.<gerador>`): fala, item, teleporte, qualquer pacote. NPC que fica
///     calado em todos é o Coveiro do playtest;
///   - em algum nível e classe a resposta não é só a recusa por nível ou classe: senão a faixa da
///     quest não tem como ser alcançada;
///   - NPCs de nomes diferentes não dão a mesma resposta (`<NPC>~<outro>~...`, os textos, os tipos de
///     pacote e o destino do teleporte): era o Loki e o Sacerdote_Kruno rodando a quest do Coveiro;
///   - o NPC tem quest no servidor: o que só responde `_NN_NoHave_Quest` (a recusa do _MSG_Quest para
///     NPC sem quest) falha com esse motivo, e essa resposta não conta para as regras acima.
/// E o contrário: NPC que o cliente não trata como de quest (tipo fora de 4, 8 a 15, sem ser loja,
/// mestre de técnica ou carga) e que responde ao _MSG_Quest tem uma quest que ninguém alcança
/// (`<NPC>.<gerador>/inalcancavel`).
#include <map>
#include <set>

#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"
#include "net/GetFunc.h"

using namespace sc;

namespace
{

/// O tipo que o cliente vê e a cabeça (m_sHeadIndex), como o CreateMob manda.
void Visible(int npc, int& type, int& head)
{
	MSG_CreateMob sm{};
	GetCreateMob(npc, &sm);
	type = sm.Score.Merchant & 0xF;
	head = pMob[npc].MOB.Equip[0].sIndex;
}

const int kLevels[] = { 0, 10, 39, 60, 99, 114, 120, 149, 160, 199, 220, 254, 260, 299, 330, 355, 369, 380, 399 };
const int kClasses[] = { MORTAL, ARCH, CELESTIAL, SCELESTIAL };

/// O nome do NPC sem os espaços do fim e com `_` no lugar dos de dentro (os casos não têm espaço).
std::string CleanName(int npc)
{
	std::string n = pMob[npc].MOB.MobName;
	while (!n.empty() && (n.back() == ' ' || n.back() == '_'))
		n.pop_back();
	for (char& ch : n)
		if (ch == ' ')
			ch = '_';
	return n;
}

bool IsLimitText(const std::string& t)
{
	for (const int idx : { _NN_Level_limit, _NN_Level_Limit2, _NN_Need_Level, _NN_Too_High_Level })
		if (t == g_pMessageStringTable[idx])
			return true;
	return false;
}

struct Outcome
{
	int clicks = 0, answered = 0, beyondLimit = 0, noQuest = 0;
	std::set<std::string> signature;	// os textos e tipos de pacote das respostas além da recusa
};

/// Um clique como o do cliente, com o personagem no nível e classe dados; o personagem volta ao
/// estado de antes depois.
Player* g_player = nullptr;

void ClickQuest(int npc, int level, int cls, int confirm, Outcome& out)
{
	Player& p = *g_player;
	const int x0 = p.X(), y0 = p.Y();
	const STRUCT_MOB mob = p.MOB();
	const STRUCT_MOBEXTRA extra = p.Mob().extra;
	p.MOB().BaseScore.Level = static_cast<short>(level);
	p.MOB().CurrentScore.Level = static_cast<short>(level);
	p.Mob().extra.ClassMaster = static_cast<short>(cls);
	p.Clear();
	p.SendParm2(_MSG_Quest, npc, confirm);
	out.clicks++;
	bool answered = false, beyond = false;
	const std::string noQuest = g_pMessageStringTable[_NN_NoHave_Quest];
	for (const Packet& pk : p.inbox)
	{
		if (pk.Type() == _MSG_MessagePanel && noQuest == pk.As<MSG_MessagePanel>().String)
		{
			out.noQuest++;
			continue;
		}
		answered = true;
		if (pk.Type() != _MSG_MessagePanel && pk.Type() != _MSG_MessageChat)
		{
			beyond = true;
			out.signature.insert("tipo " + std::to_string(pk.Type()));
		}
	}
	for (const std::string& t : p.Texts())
		if (!IsLimitText(t) && t != noQuest)
		{
			beyond = true;
			out.signature.insert(t);
		}
	// O teleporte entra pelo destino (em casas de 16, porque o sorteio desloca algumas casas).
	if (p.Online() && (p.X() != x0 || p.Y() != y0))
	{
		beyond = true;
		out.signature.insert("teleporte " + std::to_string((p.X() + 8) / 16) + "," + std::to_string((p.Y() + 8) / 16));
	}
	out.answered += answered;
	out.beyondLimit += beyond;

	// Volta: o personagem (se a quest o desconectou, outro entra) e a posição ao lado do NPC.
	if (!p.Online() || p.User().Mode != USER_PLAY)
	{
		Note("%s: o clique (nível %d, classe %d, Parm2 %d) tirou o personagem do jogo", MobKey(npc).c_str(), level, cls, confirm);
		if (p.Online())
			Logout(p);
		Char c;
		c.emptyCarry = true;
		g_player = &Login(c);
		return;
	}
	p.MOB() = mob;
	p.Mob().extra = extra;
}

}  // namespace

SWEEP(quests)
{
	Char c;
	c.emptyCarry = true;
	g_player = &Login(c);

	std::map<std::string, std::set<std::string>> byName;	// assinatura de cada nome de NPC
	std::map<std::string, std::string> firstKey;
	int quests = 0, others = 0;
	for (int npc = MAX_USER; npc < MAX_MOB; npc++)
	{
		if (pMob[npc].Mode == MOB_EMPTY || pMob[npc].MOB.Merchant == 0 || pMob[npc].GenerateIndex < 0)
			continue;
		const Click click = ClientClick(npc);
		if (click == Click::Shop || click == Click::Cargo || click == Click::SkillMaster || click == Click::Panel || click == Click::Challenge)
			continue;
		const std::string key = MobKey(npc);
		CaseRan();
		if (!g_player->TryTeleport(pMob[npc].TargetX + 1, pMob[npc].TargetY + 1))
		{
			CaseFail(key, "%s em %d,%d: sem casa livre em volta para chegar", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY);
			continue;
		}
		const int px = g_player->X(), py = g_player->Y();
		int type = 0, head = 0;
		Visible(npc, type, head);
		Outcome out;
		for (const int cls : kClasses)
			for (const int level : kLevels)
				for (const int confirm : { 0, 1 })
				{
					if (pMob[npc].Mode == MOB_EMPTY)
						break;
					ClickQuest(npc, level, cls, confirm, out);
					if (g_player->X() != px || g_player->Y() != py)
						g_player->TryTeleport(px, py);
				}

		if (click == Click::None)
		{
			others++;
			CASE_CHECK(key + "/inalcancavel", out.answered == 0,
				"%s (Merchant %d, tipo %d no cliente, cabeça %d) responde ao _MSG_Quest, mas o cliente não o manda para esse tipo",
				pMob[npc].MOB.MobName, pMob[npc].MOB.Merchant, type, head);
			continue;
		}
		quests++;
		if (out.answered == 0 && out.noQuest > 0)
		{
			CaseFail(key, "%s (Merchant %d, tipo %d) em %d,%d não tem quest no servidor: só responde que não há quest em progresso",
				pMob[npc].MOB.MobName, pMob[npc].MOB.Merchant, type, pMob[npc].TargetX, pMob[npc].TargetY);
			continue;
		}
		if (out.answered == 0)
		{
			CaseFail(key, "%s (Merchant %d, tipo %d) em %d,%d não responde ao _MSG_Quest em nenhum nível ou classe", pMob[npc].MOB.MobName,
				pMob[npc].MOB.Merchant, type, pMob[npc].TargetX, pMob[npc].TargetY);
			continue;
		}
		CASE_CHECK(key, out.beyondLimit > 0, "%s (Merchant %d) só recusa por nível ou classe, em todos os %d cliques", pMob[npc].MOB.MobName,
			pMob[npc].MOB.Merchant, out.clicks);
		const std::string name = CleanName(npc);
		{
			std::string sig;
			for (const std::string& t : out.signature)
				sig += " | " + t.substr(0, 60);
			Note("%s: Merchant %d tipo %d, %d de %d cliques respondidos, %d além da recusa:%s", key.c_str(), pMob[npc].MOB.Merchant, type,
				out.answered, out.clicks, out.beyondLimit, sig.c_str());
		}
		byName[name].insert(out.signature.begin(), out.signature.end());
		if (!firstKey.count(name))
			firstKey[name] = key;
	}

	// Nomes diferentes com a mesma resposta: um caso por grupo, com os nomes em ordem.
	std::map<std::set<std::string>, std::vector<std::string>> bySignature;
	for (const auto& n : byName)
		if (!n.second.empty())
			bySignature[n.second].push_back(n.first);
	for (const auto& g : bySignature)
	{
		if (g.second.size() < 2)
			continue;
		std::string id, names;
		for (const std::string& n : g.second)
		{
			id += (id.empty() ? "" : "~") + n;
			names += (names.empty() ? "" : ", ") + n;
		}
		CaseRan();
		CaseFail(id, "%s dão a mesma resposta (%s): um roda a quest do outro", names.c_str(), g.first.begin()->substr(0, 80).c_str());
	}
	REQUIRE_MSG(quests > 0, "nenhum NPC de quest no mundo");
	Note("%d NPCs de quest, %d outros NPCs conferidos", quests, others);
}
