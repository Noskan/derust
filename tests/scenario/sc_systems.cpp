/// @file sc_systems.cpp
/// @brief Cenários dos sistemas do mundo: respawn e IA de monstro, guerra de cidades, castelo.
///
/// Os sistemas andam pelos timers (ProcessSecTimer a cada 500 ms, ProcessMinTimer a cada 12 s) e
/// pela hora de parede (W2Time): os cenários fixam a hora com SetWallClock e andam o relógio.
#include "Scenario.h"
#include "core/Language.h"

using namespace sc;

namespace
{

constexpr time_t kMonday = 1796032800 - 10 * 3600;	// segunda, 30/11/2026, 00:00 UTC
constexpr time_t kDay = 86400;

/// O primeiro dia `wday` (0 domingo) a partir de segunda 30/11/2026, à hora `hour`:`min` (UTC).
time_t NextWeekday(int wday, int hour, int min, int extraWeeks = 0)
{
	const int ahead = (wday - 1 + 7) % 7;
	return kMonday + (ahead + 7 * extraWeeks) * kDay + hour * 3600 + min * 60;
}

/// Até `ms` de relógio, em passos de 1 s, ou até `done` valer.
template <class F> bool StepUntil(unsigned ms, F done)
{
	for (unsigned t = 0; t < ms; t += 1000)
	{
		if (done())
			return true;
		Step(1000);
	}
	return done();
}

}  // namespace

/// O monstro abatido volta: o gerador do NPCGener põe outro do mesmo grupo no mapa.
SCENARIO(systems_mob_respawn)
{
	Player& p = Login();
	const int porco = FindMob("Porco", p.X(), p.Y(), 40);
	REQUIRE_MSG(porco, "nenhum Porco perto");
	const int gen = pMob[porco].GenerateIndex;
	auto alive = [gen]() {
		int n = 0;
		for (int i = MAX_USER; i < MAX_MOB; i++)
			n += pMob[i].Mode != MOB_EMPTY && pMob[i].GenerateIndex == gen && pMob[i].MOB.CurrentScore.Hp > 0;
		return n;
	};
	const int before = alive();
	REQUIRE(p.Kill(porco));
	CHECK_EQ(alive(), before - 1);
	unsigned waited = 0;
	const bool back = StepUntil(20 * 60 * 1000, [&]() { waited += 1000; return alive() >= before; });
	CHECK_MSG(back, "o grupo %d (Porco) não voltou a %d em 20 minutos", gen, before);
	Note("o grupo %d voltou a %d Porco(s) em %u s", gen, before, waited / 1000);
}

/// O monstro agressivo ataca quem chega perto: o Lich Batama fere o personagem sem ser atacado.
SCENARIO(systems_aggressive_mob_attacks)
{
	int lich = 0;
	for (int i = MAX_USER; i < MAX_MOB && !lich; i++)
		if (pMob[i].Mode != MOB_EMPTY && std::strncmp(pMob[i].MOB.MobName, "Lich Batama", NAME_LENGTH) == 0)
			lich = i;
	REQUIRE_MSG(lich, "sem o Lich Batama no mundo");
	Char c;
	c.level = 350;
	Player& p = Login(c);
	p.MOB().CurrentScore.Hp = p.MOB().CurrentScore.MaxHp;
	const int hp = p.MOB().CurrentScore.Hp;
	p.Teleport(pMob[lich].TargetX + 1, pMob[lich].TargetY);
	p.Clear();
	const bool hit = StepUntil(10000, [&]() { return p.MOB().CurrentScore.Hp < hp; });
	CHECK_MSG(hit, "o Lich não atacou em 10 s (hp %d)", p.MOB().CurrentScore.Hp);
	CHECK(p.Got(_MSG_AttackOne, [&](const Packet& a) { return a.As<MSG_AttackOne>().AttackerID == lich; })
		|| p.Got(_MSG_Attack, [&](const Packet& a) { return a.As<MSG_STANDARD>().ID == lich; }));
}

/// A guerra de cidades pela agenda (GuildDay, GuildHour): na hora, o aviso e o WeekMode 1; aos 3
/// minutos o 2; aos 6 o 3.
SCENARIO(systems_city_war_schedule)
{
	Player& p = Login();
	ForceWeekMode = -1;
	WeekMode = 0;
	const time_t start = NextWeekday(GuildDay, GuildHour, 0);
	SetWallClock(start);
	Step(12000);
	CHECK_EQ(WeekMode, 1);
	CHECK(p.SawMessage(_NN_Guild_Battle_Notice1));
	SetWallClock(start + 3 * 60);
	Step(12000);
	CHECK_EQ(WeekMode, 2);
	SetWallClock(start + 6 * 60);
	Step(12000);
	CHECK_EQ(WeekMode, 3);
	Note("guerra de cidades: dia %d às %dh", GuildDay, GuildHour);
}

/// O castelo de Noatum: no domingo do servidor (semanas alternadas pelo ServerIndex), às 21h o
/// aviso; às 21h06 abre, com as três torres; às 21h51 avisa que fecha; às 21h56 fecha.
SCENARIO(systems_castle_war)
{
	Player& p = Login();
	// O domingo em que (dias - 3) / 7 tem a paridade do ServerIndex (ProcessMinTimer).
	time_t sunday = NextWeekday(0, 21, 1);
	if (((sunday / kDay - 3) / 7) % 2 != ServerIndex % 2)
		sunday += 7 * kDay;
	SetWallClock(sunday);
	Step(24000);	// o CastleServer é recalculado a cada dois ProcessMinTimer
	REQUIRE_MSG(CastleServer == 1, "não é o domingo do castelo (CastleServer %d)", CastleServer);
	CHECK_EQ(CastleState, 1);
	CHECK(p.SawMessage(_DN_Castle_will_be_open));

	SetWallClock(sunday + 5 * 60);	// 21h06
	Step(12000);
	CHECK_EQ(CastleState, 2);
	CHECK(p.SawMessage(_DN_Castle_opened));
	for (int t = 0; t < 3; t++)
		CHECK_EQ(LiveTower[t], 1);

	SetWallClock(sunday + 50 * 60);	// 21h51
	Step(12000);
	CHECK_EQ(CastleState, 3);
	CHECK(p.SawMessage(_DN_Castle_will_be_closed));

	SetWallClock(sunday + 55 * 60);	// 21h56
	Step(12000);
	CHECK_EQ(CastleState, 0);
	CHECK(p.SawMessage(_DN_Castle_closed));
}
