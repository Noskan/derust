/// @file sw_monsters.cpp
/// @brief Varredura dos monstros (docs/TESTES.md, T3): um personagem de referência do nível do monstro
///        enfrenta cada tipo de monstro do NPCGener e mede o dano dado e recebido por golpe, os golpes
///        até o abate, a EXP de um abate e os drops (no inventário, como o MobKilled os entrega).
///
/// A referência é um TK com o equipamento do BaseMob, Con alto (para aguentar os golpes medidos) e, antes
/// de cada golpe, o dano da curva: a AC mediana dos tipos de nível perto, mais 100 e o nível. Assim o dano
/// dado só cai perto de 1 num monstro com AC muito acima dos vizinhos. O dano recebido é o do monstro
/// contra a AC baixa do equipamento inicial. NPCs que o cliente não ataca (ClientClick, como o Tiny e os
/// guardas de cidade) ficam de fora.
///
/// Os números de um monstro valem pelo que os vizinhos de nível dão: o caso (`<nome>.L<nível>`) falha
/// quando uma medida sai da curva dos tipos de nível mais perto (a mediana deles, vezes ou dividida
/// por kFactor), e não por um número fixo. O Tauron do playtest, que dava 1 de dano, sairia na do
/// dano recebido.
#include <algorithm>
#include <cmath>
#include <functional>
#include <map>
#include <set>

#include "Scenario.h"

using namespace sc;

namespace
{

constexpr int kRounds = 10;		// golpes medidos por tipo
constexpr int kKills = 3;		// abates por tipo (EXP e drops)
constexpr int kNeighbors = 12;	// tipos de nível mais perto na comparação
constexpr double kFactor = 8.0;	// fora da curva: mais que kFactor vezes a mediana, ou menos que 1/kFactor

struct Kind
{
	std::string key, name;
	int mob = 0;			// uma instância
	int level = 0;			// CurrentScore.Level do monstro
	int maxHp = 0;
	std::vector<int> instances;
	int refDamage = 0;		// o dano da referência (a curva de AC)
};

struct Measure
{
	std::vector<int> dealt;		// dano do personagem em cada golpe que acertou
	std::vector<int> taken;		// dano do monstro em cada golpe que acertou o personagem
	int swings = 0, misses = 0, attacksOnMe = 0;
	long long exp = -1;			// EXP do primeiro abate (-1: não abateu)
	int kills = 0, drops = 0;
	bool died = false;
	bool reached = true;
};

std::string Clean(const char* raw)
{
	std::string n = raw;
	while (!n.empty() && (n.back() == ' ' || n.back() == '_'))
		n.pop_back();
	for (char& ch : n)
		if (ch == ' ' || ch == '/')
			ch = '_';
	return n;
}

/// Os danos de um pacote de ataque (_MSG_Attack, AttackOne, AttackTwo): o cabeçalho é o mesmo e o
/// vetor Dam vai até o fim do pacote.
void Damages(const Packet& pk, int& attacker, std::vector<STRUCT_DAM>& dams)
{
	dams.clear();
	const MSG_AttackOne head = pk.As<MSG_AttackOne>();
	attacker = head.AttackerID;
	const size_t off = offsetof(MSG_AttackOne, Dam);
	for (size_t o = off; o + sizeof(STRUCT_DAM) <= pk.bytes.size(); o += sizeof(STRUCT_DAM))
	{
		STRUCT_DAM d;
		std::memcpy(&d, pk.bytes.data() + o, sizeof(d));
		dams.push_back(d);
	}
}

bool IsAttack(short t)
{
	return t == _MSG_Attack || t == _MSG_AttackOne || t == _MSG_AttackTwo;
}

double Median(std::vector<double> v)
{
	if (v.empty())
		return 0;
	std::sort(v.begin(), v.end());
	return v.size() % 2 ? v[v.size() / 2] : (v[v.size() / 2 - 1] + v[v.size() / 2]) / 2;
}

double Mean(const std::vector<int>& v)
{
	if (v.empty())
		return 0;
	double s = 0;
	for (const int x : v)
		s += x;
	return s / static_cast<double>(v.size());
}

/// Chega ao lado do monstro (teleporte, como o harness faz nos outros casos).
bool Approach(Player& p, int mob)
{
	if (BASE_GetDistance(p.X(), p.Y(), pMob[mob].TargetX, pMob[mob].TargetY) <= 1)
		return true;
	return p.TryTeleport(pMob[mob].TargetX + 1, pMob[mob].TargetY) && BASE_GetDistance(p.X(), p.Y(), pMob[mob].TargetX, pMob[mob].TargetY) <= 2;
}

void Read(Player& p, int mob, Measure& m)
{
	int attacker = 0;
	std::vector<STRUCT_DAM> dams;
	for (const Packet& pk : p.inbox)
	{
		if (!IsAttack(pk.Type()))
			continue;
		Damages(pk, attacker, dams);
		for (const STRUCT_DAM& d : dams)
		{
			if (attacker == p.id && d.TargetID == mob)
			{
				if (d.Damage > 0)
					m.dealt.push_back(d.Damage);
				else
					m.misses++;
			}
			if (attacker == mob && d.TargetID == p.id)
			{
				m.attacksOnMe++;
				if (d.Damage > 0)
					m.taken.push_back(d.Damage);
			}
		}
	}
}

Measure Fight(const Kind& k)
{
	Measure m;
	Char c;
	c.cls = 0;
	c.level = std::clamp(k.level + 1, 1, MAX_LEVEL + 1);
	c.emptyCarry = true;
	c.edit = [](STRUCT_MOB& mob, STRUCT_MOBEXTRA&) { mob.BaseScore.Con = 30000; };
	Player& p = Login(c);
	// O servidor recalcula o CurrentScore de tempos em tempos: a referência vai logo antes do golpe.
	auto arm = [&]() {
		p.MOB().CurrentScore.Damage = k.refDamage;
		p.MOB().CurrentScore.Hp = p.MOB().CurrentScore.MaxHp;
	};
	auto carried = [&]() {
		int n = 0;
		for (int s = 0; s < MAX_CARRY; s++)
			n += p.MOB().Carry[s].sIndex > 0;
		return n;
	};
	int mob = k.mob;
	if (!Approach(p, mob))
	{
		m.reached = false;
		Logout(p);
		return m;
	}
	// Golpes medidos.
	for (int r = 0; r < kRounds && pMob[mob].Mode != MOB_EMPTY && pMob[mob].MOB.CurrentScore.Hp > 0; r++)
	{
		if (!Approach(p, mob))
			break;
		arm();
		p.Clear();
		Step(1050);	// o monstro ataca nesse tempo
		Read(p, mob, m);
		if (p.MOB().CurrentScore.Hp <= 0)
		{
			m.died = true;
			break;
		}
		// O monstro não morre nos golpes medidos.
		pMob[mob].MOB.CurrentScore.Hp = pMob[mob].MOB.CurrentScore.MaxHp;
		arm();
		p.Clear();
		p.Attack(mob, -1, false);
		m.swings++;
		Read(p, mob, m);
		if (p.MOB().CurrentScore.Hp <= 0)
		{
			m.died = true;
			break;
		}
	}
	// Abates: o HP do monstro vai a 1 e o golpe seguinte o mata.
	for (size_t i = 0; i < k.instances.size() && m.kills < kKills && !m.died; i++)
	{
		mob = k.instances[i];
		if (pMob[mob].Mode == MOB_EMPTY || pMob[mob].MOB.CurrentScore.Hp <= 0 || !Approach(p, mob))
			continue;
		const long long before = p.MOB().Exp;
		const int items = carried();
		bool killed = false;
		for (int r = 0; r < 4 && !killed; r++)
		{
			if (!Approach(p, mob))
				break;
			Step(1050);
			if (pMob[mob].Mode == MOB_EMPTY)
				break;
			arm();
			pMob[mob].MOB.CurrentScore.Hp = 1;
			p.Clear();
			p.Attack(mob, -1, false);
			killed = p.Got(_MSG_CNFMobKill, [&](const Packet& e) { return e.As<MSG_CNFMobKill>().KilledMob == mob; });
			if (killed)
			{
				m.kills++;
				if (m.exp < 0)
					m.exp = p.MOB().Exp - before;
				m.drops += carried() - items;
			}
		}
	}
	Logout(p);
	return m;
}

}  // namespace

SWEEP(monsters)
{
	// Os tipos: nome e nível, e uma variante por (MaxHp, Damage, Ac, Exp) diferente com o mesmo nome e nível.
	std::map<std::string, Kind> kinds;
	std::map<std::string, std::vector<std::string>> variants;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		const STRUCT_MOB& mob = pMob[i].MOB;
		if (pMob[i].Mode == MOB_EMPTY || mob.Merchant != 0 || pMob[i].GenerateIndex < 0 || mob.CurrentScore.Hp <= 0 ||
			ClientClick(i) != Click::None)
			continue;
		const std::string base = Clean(mob.MobName) + ".L" + std::to_string(mob.CurrentScore.Level);
		const std::string stats = std::to_string(mob.CurrentScore.MaxHp) + "/" + std::to_string(mob.CurrentScore.Damage) + "/" +
			std::to_string(mob.CurrentScore.Ac) + "/" + std::to_string(mob.Exp);
		auto& vs = variants[base];
		auto it = std::find(vs.begin(), vs.end(), stats);
		const size_t v = static_cast<size_t>(it - vs.begin());
		if (it == vs.end())
			vs.push_back(stats);
		const std::string key = v == 0 ? base : base + "." + std::to_string(v + 1);
		Kind& k = kinds[key];
		if (k.instances.empty())
		{
			k.key = key;
			k.name = mob.MobName;
			k.mob = i;
			k.level = mob.CurrentScore.Level;
			k.maxHp = mob.CurrentScore.MaxHp;
		}
		k.instances.push_back(i);
	}
	REQUIRE_MSG(!kinds.empty(), "nenhum monstro no mundo");

	// A curva de AC: a mediana dos tipos até 20 níveis de distância.
	for (auto& kv : kinds)
	{
		std::vector<double> acs;
		for (const auto& o : kinds)
			if (std::abs(o.second.level - kv.second.level) <= 20)
				acs.push_back(pMob[o.second.mob].MOB.CurrentScore.Ac);
		kv.second.refDamage = static_cast<int>(Median(acs)) + 100 + kv.second.level;
	}

	struct Row
	{
		const Kind* kind;
		Measure m;
		double dealt, taken, hits;
	};
	std::vector<Row> rows;
	for (const auto& kv : kinds)
	{
		const Kind& k = kv.second;
		CaseRan();
		Measure m = Fight(k);
		if (!m.reached)
		{
			CaseFail(k.key, "%s (nível %d) em %d,%d: sem casa livre em volta para chegar", k.name.c_str(), k.level, pMob[k.mob].TargetX,
				pMob[k.mob].TargetY);
			continue;
		}
		const double dealt = Mean(m.dealt), taken = Mean(m.taken);
		const double hits = dealt > 0 ? k.maxHp / dealt : 0;
		Note("%s: clan %d ac %d dmg %d ref %d | nível %d hp %d | dei %.0f (%zu de %d, %d erros) | levei %.0f (%zu de %d ataques) | golpes %.0f | exp %lld | abates %d drops %d%s",
			k.key.c_str(), pMob[k.mob].MOB.Clan, pMob[k.mob].MOB.CurrentScore.Ac, pMob[k.mob].MOB.CurrentScore.Damage, k.refDamage, k.level,
			k.maxHp, dealt, m.dealt.size(), m.swings, m.misses, taken, m.taken.size(), m.attacksOnMe, hits, m.exp,
			m.kills, m.drops, m.died ? " | MORREU" : "");
		Note("%s: em %d,%d, Exp no arquivo %lld", k.key.c_str(), pMob[k.mob].TargetX, pMob[k.mob].TargetY, static_cast<long long>(pMob[k.mob].MOB.Exp));
		rows.push_back({ &k, m, dealt, taken, hits });
	}
	// A curva: cada medida contra a mediana dos kNeighbors tipos de nível mais perto (de outro nome).
	struct Metric
	{
		const char* what;
		std::function<bool(const Row&)> has;
		std::function<double(const Row&)> value;
	};
	const Metric metrics[] = {
		{ "dano recebido por golpe", [](const Row& r) { return !r.m.taken.empty(); }, [](const Row& r) { return r.taken; } },
		{ "dano dado por golpe", [](const Row& r) { return !r.m.dealt.empty(); }, [](const Row& r) { return r.dealt; } },
		{ "golpes até o abate", [](const Row& r) { return !r.m.dealt.empty(); }, [](const Row& r) { return std::max(r.hits, 1.0); } },
		{ "EXP do abate", [](const Row& r) { return r.m.exp >= 0; }, [](const Row& r) { return static_cast<double>(r.m.exp); } },
	};
	auto family = [](const std::string& key) { return key.substr(0, key.find(".L")); };
	for (const Row& r : rows)
	{
		CASE_CHECK(r.kind->key, !r.m.died, "%s (nível %d) matou a referência em %d golpes", r.kind->name.c_str(), r.kind->level, r.m.swings);
		for (const Metric& mt : metrics)
		{
			if (!mt.has(r))
				continue;
			std::vector<const Row*> near;
			for (const Row& o : rows)
				if (&o != &r && mt.has(o) && family(o.kind->key) != family(r.kind->key))
					near.push_back(&o);
			std::sort(near.begin(), near.end(), [&](const Row* a, const Row* b) {
				return std::abs(a->kind->level - r.kind->level) < std::abs(b->kind->level - r.kind->level);
			});
			if (near.size() > static_cast<size_t>(kNeighbors))
				near.resize(kNeighbors);
			if (near.size() < 4)
				continue;
			std::vector<double> vals;
			for (const Row* o : near)
				vals.push_back(mt.value(*o));
			const double med = Median(vals), v = mt.value(r);
			if (med <= 0)
				continue;
			CASE_CHECK(r.kind->key, v <= med * kFactor && v >= med / kFactor, "%s (nível %d): %s %.0f, a mediana dos %zu tipos de nível perto é %.0f",
				r.kind->name.c_str(), r.kind->level, mt.what, v, near.size(), med);
		}
	}
	Note("%zu tipos de monstro", rows.size());
}
