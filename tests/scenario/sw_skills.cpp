/// @file sw_skills.cpp
/// @brief Varredura das skills (docs/TESTES.md, T3): cada skill de cada classe é aprendida do mestre
///        (_MSG_ApplyBonus com o mestre como alvo, como o cliente manda desde c2d5d84) e usada.
///
/// Um personagem por grupo de oito skills da classe (0-7, 8-15, 16-23: das skills 7, 15 e 23 só se
/// aprende uma, e ela pede as sete antes), no nível máximo, com pontos, maestrias e gold de sobra.
/// Caso `<classe>.<skill>` (o índice no SkillData):
///   - aprendeu: o bit no LearnedSkill e o SkillBonus descontado;
///   - usou: a skill de ataque num monstro ao lado, as outras no próprio personagem; o servidor ecoa
///     o ataque com a skill ou desconta o MP. As passivas só se aprendem.
#include <algorithm>

#include "Scenario.h"
#include "core/Language.h"

using namespace sc;

namespace
{

const char* const kClassName[4] = { "TK", "FM", "BM", "HT" };

int NearestSkillMaster(int x, int y)
{
	int best = 0, bestDist = 1 << 30;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		if (pMob[i].Mode == MOB_EMPTY || pMob[i].MOB.Merchant != 19 || ClientClick(i) != Click::SkillMaster)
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

std::string LastText(const Player& p)
{
	const std::vector<std::string> t = p.Texts();
	return t.empty() ? std::string("sem mensagem") : t.back();
}

/// Aprende e usa as skills `first`..`first+7` da classe.
void Group(int cls, int first)
{
	Char c;
	c.cls = cls;
	c.level = MAX_LEVEL + 1;
	c.coin = 2000000000;
	c.emptyCarry = true;
	c.edit = [](STRUCT_MOB& mob, STRUCT_MOBEXTRA&) {
		mob.SkillBonus = 9999;
		for (int i = 0; i < 4; i++)
			mob.BaseScore.Special[i] = 320;
		mob.LearnedSkill[0] = 0;
	};
	Player& p = Login(c);
	const int master = NearestSkillMaster(p.X(), p.Y());
	REQUIRE_MSG(master, "nenhum mestre de skill (Merchant 19, tipo 3 no cliente) no mundo");
	REQUIRE_MSG(p.TryTeleport(pMob[master].TargetX + 1, pMob[master].TargetY + 1), "sem casa ao lado do mestre %s", pMob[master].MOB.MobName);

	// Aprender, em ordem (a última do grupo pede as sete antes).
	for (int pos = first; pos < first + 8; pos++)
	{
		const int skill = cls * 24 + pos;
		const std::string key = std::string(kClassName[cls]) + "." + std::to_string(skill);
		CaseRan();
		p.MOB().CurrentScore.Special[1] = p.MOB().CurrentScore.Special[2] = p.MOB().CurrentScore.Special[3] = 320;
		const int bonus = p.MOB().SkillBonus;
		MSG_ApplyBonus m{};
		m.Type = _MSG_ApplyBonus;
		m.BonusType = 2;
		m.Detail = static_cast<short>(5000 + skill);
		m.TargetID = static_cast<unsigned short>(master);
		p.Clear();
		p.Send(m);
		if (!(p.MOB().LearnedSkill[0] & (1 << pos)))
		{
			CaseFail(key, "%s (skill %d) não foi aprendida do mestre %s: %s", g_pItemList[5000 + skill].Name, skill, pMob[master].MOB.MobName,
				LastText(p).c_str());
			continue;
		}
		CASE_CHECK(key, p.MOB().SkillBonus == bonus - g_pSpell[skill].SkillPoint, "%s: SkillBonus %d -> %d, o custo é %d", g_pItemList[5000 + skill].Name,
			bonus, p.MOB().SkillBonus, g_pSpell[skill].SkillPoint);
	}

	// Usar.
	for (int pos = first; pos < first + 8; pos++)
	{
		const int skill = cls * 24 + pos;
		const std::string key = std::string(kClassName[cls]) + "." + std::to_string(skill);
		if (!(p.MOB().LearnedSkill[0] & (1 << pos)) || g_pSpell[skill].Passive)
			continue;
		int target = p.id;
		if (g_pSpell[skill].Aggressive)
		{
			target = NearestMonster(p.X(), p.Y());
			if (!target || !p.TryTeleport(pMob[target].TargetX + 1, pMob[target].TargetY))
			{
				CaseFail(key, "sem monstro ao alcance para usar %s", g_pItemList[5000 + skill].Name);
				continue;
			}
			pMob[target].MOB.CurrentScore.Hp = pMob[target].MOB.CurrentScore.MaxHp;
		}
		Step(std::max(1050, g_pSpell[skill].Delay * 1000 + 50));
		p.MOB().CurrentScore.Mp = p.MOB().CurrentScore.MaxMp;
		p.User().ReqMp = p.MOB().CurrentScore.MaxMp;
		const int mp = p.MOB().CurrentScore.Mp;
		p.Clear();
		p.Attack(target, skill, false);
		const bool echo = p.Got(_MSG_AttackOne, [&](const Packet& e) {
			const MSG_AttackOne a = e.As<MSG_AttackOne>();
			return a.AttackerID == p.id && a.SkillIndex == skill;
		});
		CaseRan();
		Note("%s %s: %s, eco %s, MP %d -> %d%s", key.c_str(), g_pItemList[5000 + skill].Name, g_pSpell[skill].Aggressive ? "ataque" : "em si",
			echo ? "sim" : "não", mp, p.MOB().CurrentScore.Mp,
			g_pSpell[skill].Aggressive ? (" | alvo hp " + std::to_string(pMob[target].MOB.CurrentScore.Hp) + "/" + std::to_string(pMob[target].MOB.CurrentScore.MaxHp)).c_str() : "");
		CASE_CHECK(key, echo || p.MOB().CurrentScore.Mp < mp, "%s (skill %d, %s) não saiu: sem eco e sem gasto de MP; %s", g_pItemList[5000 + skill].Name,
			skill, g_pSpell[skill].Aggressive ? "no monstro" : "em si", LastText(p).c_str());
	}
	Logout(p);
}

}  // namespace

SWEEP(skills)
{
	for (int cls = 0; cls < 4; cls++)
		for (int first = 0; first < 24; first += 8)
			Group(cls, first);
}
