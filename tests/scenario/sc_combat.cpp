/// @file sc_combat.cpp
/// @brief Cenários de combate: ataque, abate, EXP.
#include "Scenario.h"
#include "core/Language.h"

using namespace sc;

/// O passo 14 do teste de partida: um TK novo abate um Porco do Campo de Treino e ganha EXP.
SCENARIO(combat_porco_kill_gives_exp)
{
	Player& p = Login();
	const int porco = FindMob("Porco", p.X(), p.Y(), 40);
	REQUIRE_MSG(porco, "nenhum Porco a até 40 casas de %d,%d", p.X(), p.Y());
	const long long expBefore = p.MOB().Exp;
	Packet kill;
	REQUIRE_MSG(p.Kill(porco, &kill), "o Porco %d não morreu", porco);
	const MSG_CNFMobKill k = kill.As<MSG_CNFMobKill>();
	CHECK_EQ(k.Killer, p.id);
	CHECK(k.Exp > expBefore);
	CHECK_EQ(p.MOB().Exp, k.Exp);
	Note("Porco %d abatido; EXP %lld -> %lld", porco, expBefore, k.Exp);
}

namespace
{

/// A build que o DoItemLevel usa quando nenhum atributo se destaca: TK/BM força, FM inteligência,
/// HT destreza (systems/ItemSpawnSystem.cpp).
constexpr int kDefaultType[4] = { 1, 2, 1, 3 };

/// Primeiro nível (BaseScore.Level, de 0) com recompensa no LevelItem.txt para a classe e o tipo.
int FirstRewardLevel(int cls, int type)
{
	for (int level = 1; level < 400; level++)
		if (LevelItem[cls][type][level][0].sIndex != 0)
			return level;
	return -1;
}

/// Sobe de nível com um abate e confere a recompensa do LevelItem.txt para a classe.
void LevelUpReward(int cls)
{
	const int type = kDefaultType[cls];
	const int level = FirstRewardLevel(cls, type);
	REQUIRE_MSG(level > 0, "o LevelItem.txt não tem recompensa para a classe %d, tipo %d", cls, type);

	Char c;
	c.cls = cls;
	c.level = level;	// BaseScore.Level = level - 1: o abate leva a `level`
	c.edit = [&](STRUCT_MOB& mob, STRUCT_MOBEXTRA&) {
		mob.Exp = g_pNextLevel[level] - 1;
		// O atributo da build da classe bem acima dos outros, para o DoItemLevel escolher o tipo.
		mob.BaseScore.Str = mob.BaseScore.Int = mob.BaseScore.Dex = 20;
		(type == 1 ? mob.BaseScore.Str : type == 2 ? mob.BaseScore.Int : mob.BaseScore.Dex) = 200;
	};
	Player& p = Login(c);
	CHECK_EQ(p.MOB().BaseScore.Level, level - 1);

	// O Porco é só o gatilho do abate: o que se testa é a subida e a recompensa.
	const int porco = FindMob("Porco", p.X(), p.Y(), 40);
	REQUIRE_MSG(porco, "nenhum Porco perto de %d,%d", p.X(), p.Y());
	pMob[porco].MOB.CurrentScore.Hp = 1;
	pMob[porco].MOB.Exp = 2000;
	REQUIRE_MSG(p.Kill(porco), "o Porco não morreu");

	CHECK_EQ(p.MOB().BaseScore.Level, level);
	CHECK(p.SawMessage(_NN_Level_Up));
	for (int s = 0; s < MAX_LEVEL_ITEM_PER_LEVEL; s++)
	{
		const STRUCT_ITEM& want = LevelItem[cls][type][level][s];
		if (want.sIndex == 0)
			break;
		bool inCargo = false;
		for (int i = 0; i < MAX_CARGO; i++)
			inCargo = inCargo || std::memcmp(&p.User().Cargo[i], &want, sizeof(want)) == 0;
		CHECK_MSG(inCargo, "classe %d nível %d: %s (%d) não chegou ao baú", cls, level + 1, g_pItemList[want.sIndex].Name, want.sIndex);
		CHECK_MSG(p.SawText(g_pItemList[want.sIndex].Name), "sem o aviso de item chegou para %s", g_pItemList[want.sIndex].Name);
	}
	Note("classe %d: nível %d -> %d, recompensa %s", cls, level, level + 1, g_pItemList[LevelItem[cls][type][level][0].sIndex].Name);
}

}  // namespace

SCENARIO(combat_level_up_reward_tk) { LevelUpReward(0); }
SCENARIO(combat_level_up_reward_fm) { LevelUpReward(1); }
SCENARIO(combat_level_up_reward_bm) { LevelUpReward(2); }
SCENARIO(combat_level_up_reward_ht) { LevelUpReward(3); }

namespace
{

/// O mestre de skill (Merchant 19, a loja de skill do _MSG_REQShopList) mais perto de (x, y).
int NearestSkillMaster(int x, int y)
{
	int best = 0, bestDist = 1 << 30;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		if (pMob[i].Mode == MOB_EMPTY || pMob[i].MOB.Merchant != 19)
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

/// Aprende do mestre a primeira skill de ataque da classe (fora as 7, 15 e 23, que pedem as
/// anteriores e 50 milhões) e a usa num Porco.
void LearnAndUseSkill(int cls)
{
	int skill = -1;
	for (int pos = 0; pos < 24 && skill < 0; pos++)
	{
		const int s = cls * 24 + pos;
		if (pos == 7 || pos == 15 || pos == 23 || g_pSpell[s].Passive || !g_pSpell[s].Aggressive || g_pSpell[s].ManaSpent <= 0)
			continue;
		if (g_pItemList[5000 + s].nReqInt || g_pItemList[5000 + s].nReqDex || g_pItemList[5000 + s].nReqCon)
			continue;
		skill = s;
	}
	REQUIRE_MSG(skill >= 0, "classe %d sem skill de ataque sem requisito de maestria", cls);
	const int reqLevel = g_pItemList[5000 + skill].nReqLvl;

	Char c;
	c.cls = cls;
	c.level = reqLevel + 1;
	Player& p = Login(c);
	if (p.MOB().SkillBonus < g_pSpell[skill].SkillPoint)
		p.MOB().SkillBonus = static_cast<short>(g_pSpell[skill].SkillPoint);
	const int master = NearestSkillMaster(p.X(), p.Y());
	REQUIRE_MSG(master, "nenhum mestre de skill (Merchant 19) no mundo");
	const int bonusBefore = p.MOB().SkillBonus;
	const long long learnBit = 1LL << (skill % 24);

	MSG_ApplyBonus m{};
	m.Type = _MSG_ApplyBonus;
	m.BonusType = 2;
	m.Detail = static_cast<short>(5000 + skill);
	// O bug da compra de skill (c2d5d84): o cliente mandava TargetID 0, e o servidor recusa.
	m.TargetID = 0;
	p.Send(m);
	CHECK_MSG((p.MOB().LearnedSkill[0] & learnBit) == 0, "aprendeu a skill %d com TargetID 0", skill);

	m.TargetID = static_cast<unsigned short>(master);
	p.Send(m);
	REQUIRE_MSG(p.MOB().LearnedSkill[0] & learnBit, "classe %d: a skill %d (%s) não foi aprendida do mestre %s", cls, skill,
		g_pItemList[5000 + skill].Name, pMob[master].MOB.MobName);
	CHECK_EQ(p.MOB().SkillBonus, bonusBefore - g_pSpell[skill].SkillPoint);
	CHECK(p.Got(_MSG_UpdateEtc));

	// O uso: um Porco ao lado, MP cheio.
	const int porco = FindMob("Porco", p.X(), p.Y(), 60);
	REQUIRE_MSG(porco, "nenhum Porco perto");
	p.Teleport(pMob[porco].TargetX + 1, pMob[porco].TargetY);
	p.MOB().CurrentScore.Mp = p.MOB().CurrentScore.MaxMp;
	p.User().ReqMp = p.MOB().CurrentScore.MaxMp;
	const int mpBefore = p.MOB().CurrentScore.Mp;
	const int hpBefore = pMob[porco].MOB.CurrentScore.Hp;
	p.Clear();
	p.Attack(porco, skill);
	const Packet* echo = p.Last(_MSG_AttackOne, [&](const Packet& e) {
		const MSG_AttackOne a = e.As<MSG_AttackOne>();
		return a.AttackerID == p.id && a.SkillIndex == skill;
	});
	CHECK_MSG(echo, "classe %d: sem o eco do ataque com a skill %d", cls, skill);
	CHECK_MSG(p.MOB().CurrentScore.Mp < mpBefore, "classe %d: a skill %d não gastou MP (%d)", cls, skill, mpBefore);
	CHECK_MSG(pMob[porco].MOB.CurrentScore.Hp < hpBefore || pMob[porco].Mode == MOB_EMPTY, "classe %d: a skill %d não feriu o Porco", cls, skill);
	Note("classe %d: aprendeu e usou %s (skill %d, nível %d); MP %d -> %d", cls, g_pItemList[5000 + skill].Name, skill, reqLevel + 1, mpBefore,
		p.MOB().CurrentScore.Mp);
}

}  // namespace

SCENARIO(combat_learn_and_use_skill_tk) { LearnAndUseSkill(0); }
SCENARIO(combat_learn_and_use_skill_fm) { LearnAndUseSkill(1); }
SCENARIO(combat_learn_and_use_skill_bm) { LearnAndUseSkill(2); }
SCENARIO(combat_learn_and_use_skill_ht) { LearnAndUseSkill(3); }

/// O movimento: quem está perto vê o _MSG_Action de quem andou; quem andou não recebe eco.
SCENARIO(combat_walk_seen_by_others)
{
	Player& a = Login();
	Player& b = Login();
	b.Teleport(a.X() + 2, a.Y());
	a.Clear();
	b.Clear();
	const int x0 = a.X(), y0 = a.Y();
	REQUIRE_MSG(a.Walk(x0 + 3, y0 + 3) || a.X() != x0 || a.Y() != y0, "não andou de %d,%d", x0, y0);
	CHECK(b.Got(_MSG_Action, [&](const Packet& m) { return m.As<MSG_Action>().ID == a.id; }));
	CHECK(!a.Got(_MSG_Action, [&](const Packet& m) { return m.As<MSG_Action>().ID == a.id; }));
}

/// A emoção (_MSG_Motion) vai para a grade, com quem a fez.
SCENARIO(combat_motion_broadcast)
{
	Player& a = Login();
	Player& b = Login();
	b.Teleport(a.X() + 2, a.Y());
	b.Clear();
	MSG_Motion m{};
	m.Type = _MSG_Motion;
	m.Motion = 14;
	a.Send(m);
	CHECK(a.Got(_MSG_Motion));
	CHECK(b.Got(_MSG_Motion, [&](const Packet& p) { return p.As<MSG_Motion>().ID == a.id && p.As<MSG_Motion>().Motion == 14; }));

	a.MOB().CurrentScore.Hp = 0;	// morto não faz emoção
	b.Clear();
	a.Send(m);
	CHECK(!b.Got(_MSG_Motion));
}

/// O modo PK liga e desliga, e o estado vai para a grade (_MSG_PKInfo). No servidor do evento de
/// novatos (NewbieEventServer, o do dia pelo ServerIndex) o estado mandado é sempre 1.
SCENARIO(combat_pk_mode)
{
	NewbieEventServer = 0;
	Player& a = Login();
	Player& b = Login();
	b.Teleport(a.X() + 2, a.Y());
	b.Clear();
	a.SendParm(_MSG_PKMode, 1);
	CHECK_EQ(a.User().PKMode, 1);
	CHECK(b.Got(_MSG_PKInfo, [&](const Packet& p) { return p.As<MSG_STANDARDPARM>().ID == a.id && p.As<MSG_STANDARDPARM>().Parm == 1; }));
	a.Clear();
	a.SendParm(_MSG_PKMode, 0);
	CHECK_EQ(a.User().PKMode, 0);
	CHECK(a.Got(_MSG_PKInfo, [&](const Packet& p) { return p.As<MSG_STANDARDPARM>().Parm == 0; }));

	NewbieEventServer = 1;
	a.Clear();
	a.SendParm(_MSG_PKMode, 0);
	CHECK(a.Got(_MSG_PKInfo, [&](const Packet& p) { return p.As<MSG_STANDARDPARM>().Parm == 1; }));
}

/// A barra de skills: as 4 primeiras no MOB, as outras 16 no usuário; voltam da base no relogin.
SCENARIO(combat_short_skill_bar_persists)
{
	Player& p = Login();
	MSG_SetShortSkill m{};
	m.Type = _MSG_SetShortSkill;
	for (int i = 0; i < 20; i++)
		m.Skill[i] = static_cast<unsigned char>(i + 1);
	p.Send(m);
	CHECK_EQ(p.MOB().ShortSkill[0], 1);
	CHECK_EQ(p.MOB().ShortSkill[3], 4);
	CHECK_EQ(p.User().CharShortSkill[0], 5);
	CHECK_EQ(p.User().CharShortSkill[15], 20);
	Player& q = Relogin(p);
	CHECK_EQ(q.MOB().ShortSkill[2], 3);
	CHECK_EQ(q.User().CharShortSkill[7], 12);
}

/// Pontos de atributo (BonusType 0) e de maestria (BonusType 1), com o teto da maestria pelo nível.
/// Os pontos de atributo vêm do nível (BASE_GetBonusScorePoints: 5 por nível, menos os usados).
SCENARIO(combat_apply_bonus_points)
{
	Char c;
	c.level = 2;	// 5 pontos de atributo; teto da maestria 3 * (1 + 1) / 2 = 3
	c.edit = [](STRUCT_MOB& m, STRUCT_MOBEXTRA&) {
		m.SpecialBonus = 5;
		m.BaseScore.Special[1] = 2;
	};
	Player& p = Login(c);
	const int str = p.MOB().BaseScore.Str;
	const int points = p.MOB().ScoreBonus;
	REQUIRE_MSG(points > 0, "nível 2 sem ponto de atributo");
	MSG_ApplyBonus m{};
	m.Type = _MSG_ApplyBonus;
	m.BonusType = 0;
	m.Detail = 0;	// Str
	p.Clear();
	p.Send(m);
	CHECK_EQ(p.MOB().BaseScore.Str, str + 1);
	CHECK_EQ(p.MOB().ScoreBonus, points - 1);
	CHECK(p.Got(_MSG_UpdateScore));
	CHECK(p.Got(_MSG_UpdateEtc));

	m.BonusType = 1;
	m.Detail = 1;
	p.Send(m);
	CHECK_EQ(p.MOB().BaseScore.Special[1], 3);
	CHECK_EQ(p.MOB().SpecialBonus, 4);
	p.Clear();
	p.Send(m);
	CHECK_EQ(p.MOB().BaseScore.Special[1], 3);
	CHECK_EQ(p.MOB().SpecialBonus, 4);
	CHECK(p.SawMessage(_NN_Maximum_Point_Now));
}
