/// @file sw_levels.cpp
/// @brief Varredura dos níveis (docs/TESTES.md, T3): cada classe, nas três builds (força, inteligência e
///        destreza), sobe do nível 1 ao máximo do mortal pelo caminho do jogo: um abate com a EXP do
///        personagem a 1 da tabela, e o GridMulticast do ataque chama o CheckGetLevel e o DoItemLevel.
///
/// Em cada nível confere (caso `<classe>.<build>.L<nível>`, o nível mostrado depois da subida):
///   - a tabela de EXP (g_pNextLevel) sobe de um nível para o outro (caso `tabela.L<nível>`);
///   - o nível subiu, com o aviso _NN_Level_Up;
///   - vieram pontos de atributo, de skill (SkillBonus) e de maestria (SpecialBonus);
///   - a recompensa do LevelItem.txt para a classe e a build (o DoItemLevel cai na build padrão da
///     classe e depois na 0 quando a build não tem) chegou ao baú, com o aviso. Era o /bug #9.
/// Os pontos de atributo de cada nível vão para o atributo da build, como um jogador faria.
#include <algorithm>
#include <cstring>

#include "Scenario.h"
#include "core/Language.h"

using namespace sc;

namespace
{

const char* const kClassName[4] = { "TK", "FM", "BM", "HT" };
const char* const kBuildName[4] = { "livre", "str", "int", "dex" };
constexpr int kDefaultType[4] = { 1, 2, 1, 3 };	// DoItemLevel (systems/ItemSpawnSystem.cpp)

/// O monstro vivo mais perto que o cliente ataca (o alvo do abate que sobe o nível).
int NearestMonster(int x, int y)
{
	int best = 0, bestDist = 1 << 30;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		if (pMob[i].Mode == MOB_EMPTY || pMob[i].MOB.Merchant != 0 || pMob[i].GenerateIndex < 0 || pMob[i].MOB.CurrentScore.Hp <= 0 ||
			pMob[i].MOB.Clan == 3 || ClientClick(i) != Click::None)
			continue;
		const int d = std::abs(pMob[i].TargetX - x) + std::abs(pMob[i].TargetY - y);
		if (d < bestDist)
		{
			best = i;
			bestDist = d;
		}
	}
	return best;
}

/// A recompensa que o DoItemLevel daria (a build, a padrão da classe ou a 0).
const STRUCT_ITEM* Reward(int cls, int type, int level)
{
	if (LevelItem[cls][type][level][0].sIndex)
		return LevelItem[cls][type][level];
	if (LevelItem[cls][kDefaultType[cls]][level][0].sIndex)
		return LevelItem[cls][kDefaultType[cls]][level];
	if (LevelItem[cls][0][level][0].sIndex)
		return LevelItem[cls][0][level];
	return nullptr;
}

short& BuildAttr(STRUCT_MOB& mob, int type)
{
	return type == 1 ? mob.BaseScore.Str : type == 2 ? mob.BaseScore.Int : mob.BaseScore.Dex;
}

void Climb(int cls, int type)
{
	const std::string who = std::string(kClassName[cls]) + "." + kBuildName[type];
	Char c;
	c.cls = cls;
	c.level = 1;
	Player& p = Login(c);
	int rewards = 0;

	for (int cur = 0; cur < MAX_LEVEL; cur++)
	{
		const std::string key = who + ".L" + std::to_string(cur + 2);
		CaseRan();
		// Os pontos de atributo vão para a build, como o jogador faria.
		BuildAttr(p.MOB(), type) = static_cast<short>(BuildAttr(p.MOB(), type) + p.MOB().ScoreBonus);
		p.MOB().ScoreBonus = 0;
		std::memset(p.User().Cargo, 0, sizeof(p.User().Cargo));

		const int target = NearestMonster(p.X(), p.Y());
		if (!target)
		{
			CaseFail(key, "nenhum monstro perto de %d,%d para o abate", p.X(), p.Y());
			break;
		}
		if (BASE_GetDistance(p.X(), p.Y(), pMob[target].TargetX, pMob[target].TargetY) > 1 &&
			!p.TryTeleport(pMob[target].TargetX + 1, pMob[target].TargetY))
		{
			CaseFail(key, "sem casa livre ao lado de %s em %d,%d", pMob[target].MOB.MobName, pMob[target].TargetX, pMob[target].TargetY);
			break;
		}
		// O alvo, no nível do personagem (GetExpApply: 100%), dá EXP para passar da tabela sem chegar
		// ao nível seguinte (um quarto do intervalo dele: o abate chama o CheckGetLevel mais de uma vez)
		// e não revida.
		const long long gap = cur + 2 <= MAX_LEVEL ? g_pNextLevel[cur + 2] - g_pNextLevel[cur + 1] : 400000;
		pMob[target].MOB.CurrentScore.Hp = 1;
		pMob[target].MOB.CurrentScore.Level = pMob[target].MOB.BaseScore.Level = static_cast<short>(cur);
		pMob[target].MOB.Exp = std::clamp<long long>(gap / 4, 300, 100000);
		pMob[target].MOB.CurrentScore.Damage = 0;
		pMob[target].MOB.Equip[13] = STRUCT_ITEM{};
		p.MOB().Exp = g_pNextLevel[cur + 1] - 1;
		const int skill = p.MOB().SkillBonus, special = p.MOB().SpecialBonus;
		p.MOB().CurrentScore.Hp = p.MOB().CurrentScore.MaxHp;

		p.Clear();
		p.Attack(target);
		const bool killed = p.Got(_MSG_CNFMobKill, [&](const Packet& e) { return e.As<MSG_CNFMobKill>().KilledMob == target; });
		if (!killed)
		{
			CaseFail(key, "o abate de %s não aconteceu", pMob[target].MOB.MobName);
			continue;
		}
		if (p.MOB().BaseScore.Level != cur + 1)
		{
			CaseFail(key, "com %lld de EXP (a tabela pede %lld), o nível ficou %d", static_cast<long long>(p.MOB().Exp),
				static_cast<long long>(g_pNextLevel[cur + 1]), p.MOB().BaseScore.Level + 1);
			p.MOB().BaseScore.Level = static_cast<short>(cur + 1);	// segue a subida para conferir os outros níveis
			continue;
		}
		CASE_CHECK(key, p.SawMessage(_NN_Level_Up), "sem o aviso _NN_Level_Up");
		CASE_CHECK(key, p.MOB().ScoreBonus > 0, "nenhum ponto de atributo");
		CASE_CHECK(key, p.MOB().SkillBonus > skill, "nenhum ponto de skill (SkillBonus %d)", p.MOB().SkillBonus);
		CASE_CHECK(key, p.MOB().SpecialBonus > special, "nenhum ponto de maestria (SpecialBonus %d)", p.MOB().SpecialBonus);
		if (const STRUCT_ITEM* want = Reward(cls, type, cur + 1))
			for (int s = 0; s < MAX_LEVEL_ITEM_PER_LEVEL && want[s].sIndex; s++)
			{
				rewards++;
				bool inCargo = false;
				for (int i = 0; i < MAX_CARGO && !inCargo; i++)
					inCargo = std::memcmp(&p.User().Cargo[i], &want[s], sizeof(STRUCT_ITEM)) == 0;
				CASE_CHECK(key, inCargo, "a recompensa %s (%d) não chegou ao baú", g_pItemList[want[s].sIndex].Name, want[s].sIndex);
				CASE_CHECK(key, p.SawText(g_pItemList[want[s].sIndex].Name), "sem o aviso da recompensa %s", g_pItemList[want[s].sIndex].Name);
			}
	}
	Note("%s: nível %d, %d recompensas do LevelItem conferidas", who.c_str(), p.MOB().BaseScore.Level + 1, rewards);
	Logout(p);
}

}  // namespace

SWEEP(levels)
{
	for (int level = 1; level <= MAX_LEVEL; level++)
	{
		CaseRan();
		CASE_CHECK("tabela.L" + std::to_string(level + 1), g_pNextLevel[level] > g_pNextLevel[level - 1],
			"g_pNextLevel[%d] = %lld não passa de g_pNextLevel[%d] = %lld", level, static_cast<long long>(g_pNextLevel[level]), level - 1,
			static_cast<long long>(g_pNextLevel[level - 1]));
	}
	for (int cls = 0; cls < 4; cls++)
		for (int type = 1; type <= 3; type++)
			Climb(cls, type);
}
