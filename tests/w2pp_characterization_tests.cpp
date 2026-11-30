/*
*   Copyright (C) {2015}  {VK, Charles TheHouse}
*
*   This program is free software: you can redistribute it and/or modify
*   it under the terms of the GNU General Public License as published by
*   the Free Software Foundation, either version 3 of the License, or
*   (at your option) any later version.
*
*   This program is distributed in the hope that it will be useful,
*   but WITHOUT ANY WARRANTY; without even the implied warranty of
*   MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
*   GNU General Public License for more details.
*
*   You should have received a copy of the GNU General Public License
*   along with this program.  If not, see [http://www.gnu.org/licenses/].
*
*/

/// @file w2pp_characterization_tests.cpp
/// @brief Testes de caracterização ("golden") das funções `BASE_*` de w2pp_common.
///
/// As tabelas são as reais: o teste recebe a árvore do servidor que o
/// `tools/global_server_data.py build` monta de data/ (W2PP + WYD Global, a mesma do VPS), entra
/// em TMSRV/Run e carrega o SkillData.csv, o ItemEffect.h e o itemlist.csv com os mesmos
/// `BASE_Initialize*` do boot do TMSrv. As entradas também: cada item com nome do ItemList, cada
/// skill que o servidor trata (0..MAX_SKILLINDEX-1) e cada mob como o TMSrv o lê (os 4 BaseMob do
/// DBSrv, BaseSummon e npc). O que é estado de jogo e não dado (os efeitos dinâmicos de cada
/// item, os buffs, o STRUCT_MOBEXTRA, coordenadas e textos) vem de um LCG próprio de semente fixa.
/// Todas as saídas vão para um hash FNV-1a de 64 bits, comparado com o valor gravado em `kExpected`.
///
/// Um hash diferente indica mudança de comportamento da função ou dos dados (data/MANIFEST).
///
/// Uso: `w2pp_characterization_tests <árvore>` (compara) ou `w2pp_characterization_tests <árvore>
/// --print` (imprime a tabela atual, para regravar `kExpected` após uma mudança intencional).

#include "common/Basedef.h"
#include "common/ItemEffect.h"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>
#include <vector>

namespace
{

/// @brief Gerador congruencial linear próprio (não depende da CRT).
struct Lcg
{
	uint32_t s;
	explicit Lcg(uint32_t seed) : s(seed) {}
	uint32_t Next() { s = s * 1664525u + 1013904223u; return s >> 8; }
	/// @brief Inteiro uniforme em [lo, hi].
	int Range(int lo, int hi) { return lo + (int)(Next() % (uint32_t)(hi - lo + 1)); }
};

/// @brief Hash FNV-1a de 64 bits sobre valores inteiros e blocos de memória.
struct Hash
{
	uint64_t h = 1469598103934665603ull;
	void Bytes(const void* p, size_t n)
	{
		auto b = static_cast<const unsigned char*>(p);
		for (size_t i = 0; i < n; ++i)
		{
			h ^= b[i];
			h *= 1099511628211ull;
		}
	}
	void Int(long long v) { Bytes(&v, sizeof(v)); }
};

/// @brief Os dados reais, carregados uma vez (Load) e restaurados antes de cada caso.
struct GameData
{
	std::vector<short> items;      // índices com nome no itemlist.csv
	std::vector<STRUCT_MOB> mobs;  // BaseMob, BaseSummon e npc, nessa ordem e por nome
	std::vector<std::string> mobNames;
	STRUCT_ITEMLIST itemList[MAX_ITEMLIST];
	STRUCT_SPELL spell[MAX_SPELL_LIST];
};
GameData g_data;

bool Fail(const char* what, const std::string& path)
{
	std::fprintf(stderr, "w2pp_characterization_tests: %s %s\n", what, path.c_str());
	return false;
}

/// @brief Lê um mob como o ReadMob do TMSrv (MobSpawnSystem.cpp): sizeof(STRUCT_MOB) bytes, o
/// nome passado por BASE_GetEnglish e BaseScore = CurrentScore.
bool ReadMobFile(const std::filesystem::path& path, STRUCT_MOB& mob)
{
	std::memset(&mob, 0, sizeof(mob));
	FILE* fp = std::fopen(path.string().c_str(), "rb");
	if (!fp)
		return Fail("não abri", path.string());
	const size_t n = std::fread(&mob, 1, sizeof(mob), fp);
	std::fclose(fp);
	if (n == 0)
		return Fail("arquivo vazio:", path.string());
	mob.MobName[NAME_LENGTH - 1] = 0;
	BASE_GetEnglish(mob.MobName);
	mob.BaseScore = mob.CurrentScore;
	return true;
}

bool ReadMobDir(const std::filesystem::path& dir)
{
	std::vector<std::filesystem::path> files;
	for (const auto& e : std::filesystem::directory_iterator(dir))
		if (e.is_regular_file())
			files.push_back(e.path());
	if (files.empty())
		return Fail("sem mobs em", dir.string());
	std::sort(files.begin(), files.end());
	for (const auto& f : files)
	{
		STRUCT_MOB m;
		if (!ReadMobFile(f, m))
			return false;
		g_data.mobs.push_back(m);
		g_data.mobNames.push_back(f.filename().string());
	}
	return true;
}

/// @brief Carrega as tabelas e os mobs da árvore `tree` (saída do global_server_data.py build).
bool Load(const char* tree)
{
	namespace fs = std::filesystem;
	const fs::path run = fs::path(tree) / "TMSRV" / "Run";
	std::error_code ec;
	fs::current_path(run, ec);
	if (ec)
		return Fail("árvore inexistente:", run.string());
	// A mesma ordem de BASE_InitializeBaseDef: os nomes dos efeitos antes do itemlist.csv.
	BASE_InitializeSkill();
	BASE_InitializeEffectName();
	BASE_InitializeItemList();
	for (int i = 0; i < MAX_ITEMLIST; ++i)
		if (g_pItemList[i].Name[0])
			g_data.items.push_back((short)i);
	if (g_data.items.size() < 1000)
		return Fail("itemlist.csv com poucos itens:", std::to_string(g_data.items.size()));
	const fs::path db = fs::path("..") / ".." / "DBSRV" / "Run" / "BaseMob";
	for (const char* cls : { "TK", "FM", "BM", "HT" })
	{
		STRUCT_MOB m;
		if (!ReadMobFile(db / cls, m))
			return false;
		g_data.mobs.push_back(m);
		g_data.mobNames.push_back(std::string("BaseMob/") + cls);
	}
	if (!ReadMobDir("BaseSummon") || !ReadMobDir("npc"))
		return false;
	std::memcpy(g_data.itemList, g_pItemList, sizeof(g_data.itemList));
	std::memcpy(g_data.spell, g_pSpell, sizeof(g_data.spell));
	return true;
}

/// @brief Volta as tabelas ao que foi carregado: alguns BASE_* gravam em globais.
void ResetTables()
{
	std::memcpy(g_pItemList, g_data.itemList, sizeof(g_data.itemList));
	std::memcpy(g_pSpell, g_data.spell, sizeof(g_data.spell));
	BASE_InitializeHitRate();
}

bool IsMount(int index)
{
	return index >= 2360 && index < 2390;
}

/// @brief Uma instância do item `index`: os efeitos dinâmicos (refinação, adicionais, quantidade)
/// são estado de jogo, não dado, e vêm do LCG.
STRUCT_ITEM ItemInstance(Lcg& r, short index)
{
	STRUCT_ITEM it{};
	it.sIndex = index;
	static const unsigned char effs[] = { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 26, 27, 28, 42, 43, 44, 45, 46, 47, 48, 50,
		53, 54, 59, 60, 61, 62, 63, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 116, 117, 118, 119, 120, 121,
		122, 123, 124, 125 };
	for (int e = 0; e < 3; ++e)
	{
		it.stEffect[e].cEffect = effs[r.Range(0, (int)(sizeof(effs) / sizeof(effs[0])) - 1)];
		it.stEffect[e].cValue = (unsigned char)r.Range(0, 255);
	}
	// Domínio do jogo: em montarias, stEffect[1].cEffect / 10 indexa g_pSancRate[2][12]
	// (BASE_GetGrowthRate não valida o índice).
	if (IsMount(index))
		it.stEffect[1].cEffect = (unsigned char)r.Range(0, 119);
	return it;
}

/// @brief Instância de um item real sorteado.
STRUCT_ITEM RandomItem(Lcg& r)
{
	return ItemInstance(r, g_data.items[r.Range(0, (int)g_data.items.size() - 1)]);
}

/// @brief Cada item real, com uma instância sorteada, e depois cada item do Equip e do Carry dos
/// mobs reais como está no arquivo.
template <typename F>
void ForEachItem(Lcg& r, F&& fn)
{
	for (short index : g_data.items)
		fn(ItemInstance(r, index));
	for (const STRUCT_MOB& m : g_data.mobs)
	{
		for (const STRUCT_ITEM& it : m.Equip)
			if (it.sIndex)
				fn(it);
		for (const STRUCT_ITEM& it : m.Carry)
			if (it.sIndex)
				fn(it);
	}
}

/// @brief Hash campo a campo de STRUCT_SCORE e STRUCT_MOB: valores, não bytes, para que o
/// resultado não dependa do layout (offsets, preenchimento, largura dos campos).
void HashScore(Hash& h, const STRUCT_SCORE& s)
{
	h.Int(s.Level); h.Int(s.Ac); h.Int(s.Damage);
	h.Int(s.Merchant); h.Int(s.AttackRun); h.Int(s.Direction); h.Int(s.ChaosRate);
	h.Int(s.MaxHp); h.Int(s.MaxMp); h.Int(s.Hp); h.Int(s.Mp);
	h.Int(s.Str); h.Int(s.Int); h.Int(s.Dex); h.Int(s.Con);
	for (int i = 0; i < 4; ++i)
		h.Int(s.Special[i]);
}

void HashMob(Hash& h, const STRUCT_MOB& m)
{
	h.Bytes(m.MobName, sizeof(m.MobName));
	h.Int(m.Clan); h.Int(m.Merchant); h.Int(m.Guild); h.Int(m.Class); h.Int(m.Rsv); h.Int(m.Quest);
	h.Int(m.Coin); h.Int(m.Exp); h.Int(m.HomeTownX); h.Int(m.HomeTownY);
	HashScore(h, m.BaseScore);
	HashScore(h, m.CurrentScore);
	h.Bytes(m.Equip, sizeof(m.Equip));
	h.Bytes(m.Carry, sizeof(m.Carry));
	h.Int((int)m.LearnedSkill[0]); h.Int(m.Magic);	// (int): o hash da referência é do antigo `long`
	h.Int(m.ScoreBonus); h.Int(m.SpecialBonus); h.Int(m.SkillBonus);
	h.Int(m.Critical); h.Int(m.SaveMana);
	for (int i = 0; i < 4; ++i)
		h.Int(m.ShortSkill[i]);
	h.Int(m.GuildLevel); h.Int(m.RegenHP); h.Int(m.RegenMP);
	for (int i = 0; i < 4; ++i)
		h.Int(m.Resist[i]);
}

STRUCT_MOBEXTRA RandomExtra(Lcg& r)
{
	STRUCT_MOBEXTRA e{};
	auto b = reinterpret_cast<unsigned char*>(&e);
	for (size_t i = 0; i < sizeof(e); ++i)
		b[i] = (unsigned char)r.Range(0, 3);
	e.ClassMaster = (short)r.Range(0, 5);
	e.Citizen = (char)r.Range(0, 5);
	e.Fame = r.Range(0, 100000);
	e.Soul = (char)r.Range(0, 9);
	e.MortalFace = (short)r.Range(0, 30);
	e.QuestInfo.Celestial.ArchLevel = (short)r.Range(0, MAX_LEVEL);
	e.QuestInfo.Celestial.CelestialLevel = (short)r.Range(0, MAX_CLEVEL);
	e.QuestInfo.Celestial.SubCelestialLevel = (short)r.Range(0, MAX_CLEVEL);
	return e;
}

// ---------------------------------------------------------------------------------------
// Casos. Cada um devolve o hash das saídas.
// ---------------------------------------------------------------------------------------

uint64_t CaseItemAbility()
{
	Lcg r(1); Hash h;
	ForEachItem(r, [&](const STRUCT_ITEM& item) {
		STRUCT_ITEM it = item;
		for (int t = 0; t < 256; t += 3)
		{
			h.Int(BASE_GetItemAbility(&it, (unsigned char)t));
			h.Int(BASE_GetItemAbilityNosanc(&it, (unsigned char)t));
			h.Int(BASE_GetStaticItemAbility(&it, (unsigned char)t));
			h.Int(BASE_GetBonusItemAbility(&it, (unsigned char)t));
			h.Int(BASE_GetBonusItemAbilityNosanc(&it, (unsigned char)t));
		}
	});
	return h.h;
}

uint64_t CaseItemSancAndAmount()
{
	Lcg r(2); Hash h;
	ForEachItem(r, [&](const STRUCT_ITEM& item) {
		STRUCT_ITEM it = item;
		h.Int(BASE_GetItemSanc(&it));
		h.Int(BASE_GetItemSancSuccess(&it));
		h.Int(BASE_GetItemGem(&it));
		h.Int(BASE_GetGrowthRate(&it));
		h.Int(BASE_GetItemAmount(&it));
		h.Int(BASE_GetSuccessRate(&it, r.Range(0, 2)));
		h.Int(BASE_NeedLog(&it, r.Range(0, 2000000000)));
		h.Int(BASE_GetGuild(&it));
		h.Int(BASE_GetIndex(&it));
		STRUCT_ITEM a = it;
		BASE_SetItemAmount(&a, r.Range(0, 200));
		h.Bytes(&a, sizeof(a));
		STRUCT_ITEM s = it;
		h.Int(BASE_SetItemSanc(&s, r.Range(0, 15), r.Range(0, 255)));
		h.Bytes(&s, sizeof(s));
		STRUCT_ITEM c = it;
		BASE_ClearItem(&c);
		h.Bytes(&c, sizeof(c));
	});
	return h.h;
}

uint64_t CaseVisualCodes()
{
	Lcg r(3); Hash h;
	ForEachItem(r, [&](const STRUCT_ITEM& item) {
		STRUCT_ITEM it = item;
		h.Int(BASE_VisualItemCode(&it, r.Range(0, 1)));
		h.Int(BASE_VisualAnctCode(&it));
		char code[256]{};
		BASE_GetItemCode(&it, code);
		h.Bytes(code, sizeof(code));
	});
	return h.h;
}

uint64_t CaseCanEquipCarry()
{
	Lcg r(4); Hash h;
	for (STRUCT_MOB m : g_data.mobs)
	{
		for (int k = 0; k < 8; ++k)
		{
			STRUCT_ITEM it = RandomItem(r);
			for (int pos = 0; pos < MAX_EQUIP; ++pos)
				h.Int(BASE_CanEquip(&it, &m.CurrentScore, pos, m.Equip[0].sIndex, m.Equip, m.Equip[0].sIndex, (m.LearnedSkill[0] & 0x40000000) != 0));
			int err = 0;
			h.Int(BASE_CanCarry(&it, m.Carry, r.Range(0, 8), r.Range(0, 8), &err));
			h.Int(err);
		}
		STRUCT_ITEM cargo[MAX_CARGO]{};
		for (int k = 0; k < MAX_CARGO; ++k)
			cargo[k] = r.Range(0, 2) ? RandomItem(r) : STRUCT_ITEM{};
		STRUCT_ITEM it = RandomItem(r);
		h.Int(BASE_CanCargo(&it, cargo, r.Range(0, 8), r.Range(0, CARGOGRIDY - 1)));
	}
	return h.h;
}

uint64_t CaseMobScores()
{
	Lcg r(5); Hash h;
	for (STRUCT_MOB m : g_data.mobs)
	{
		STRUCT_MOBEXTRA e = RandomExtra(r);
		h.Int(BASE_GetBonusSkillPoint(&m, &e));
		h.Int(BASE_GetBonusScorePoint(&m, &e));
		h.Int(BASE_GetHpMp(&m, &e));
		h.Int(BASE_GetMobCheckSum(&m));
		for (int t = 0; t < 256; t += 5)
		{
			h.Int(BASE_GetMobAbility(&m, (unsigned char)t));
			h.Int(BASE_GetMaxAbility(&m, (unsigned char)t));
		}
		HashMob(h, m);
	}
	return h.h;
}

uint64_t CaseCurrentScore()
{
	Lcg r(6); Hash h;
	for (const STRUCT_MOB& mob : g_data.mobs)
	{
		for (int k = 0; k < 4; ++k)
		{
			STRUCT_MOB m = mob;
			STRUCT_MOBEXTRA e = RandomExtra(r);
			STRUCT_AFFECT aff[MAX_AFFECT]{};
			for (int a = 0; a < MAX_AFFECT; ++a)
			{
				if (k == 0 || r.Range(0, 2))
					continue;
				aff[a].Type = (unsigned char)r.Range(1, 60);
				aff[a].Level = (unsigned char)r.Range(0, 255);
				aff[a].Value = (unsigned short)r.Range(0, 400);
				aff[a].Time = (unsigned int)r.Range(0, 10000);
			}
			int expBonus = 0, forceMob = 0, accuracy = 0, absHp = 0, forceDamage = 0;
			BASE_GetCurrentScore(m, aff, &e, &expBonus, &forceMob, r.Range(0, 1), &accuracy, &absHp, &forceDamage);
			HashMob(h, m);
			h.Int(expBonus); h.Int(forceMob); h.Int(accuracy); h.Int(absHp); h.Int(forceDamage);
		}
	}
	return h.h;
}

uint64_t CaseCombatFormulas()
{
	Lcg r(7); Hash h;
	W2Srand(12345);
	const int nMobs = (int)g_data.mobs.size();
	// Atacante e defensor reais: cada mob contra outro sorteado.
	for (int i = 0; i < nMobs; ++i)
	{
		const STRUCT_SCORE a = g_data.mobs[i].CurrentScore;
		const STRUCT_SCORE d = g_data.mobs[r.Range(0, nMobs - 1)].CurrentScore;
		const int combat = r.Range(0, 30);
		h.Int(BASE_GetDamage(a.Damage, d.Ac, combat));
		h.Int(BASE_GetSkillDamage(a.Damage, d.Ac, combat));
		STRUCT_SCORE sa = a, sd = d;
		h.Int(BASE_GetHitRate(&sa, &sd));
		h.Int(BASE_GetAccuracyRate(&sa));
		h.Int(BASE_GetSpeed(&sa));
	}
	// Cada skill que o servidor trata, com o atacante sorteado entre os mobs reais.
	for (int skill = 0; skill < MAX_SKILLINDEX; ++skill)
	{
		for (int k = 0; k < 8; ++k)
		{
			STRUCT_MOB m = g_data.mobs[r.Range(0, nMobs - 1)];
			h.Int(BASE_GetManaSpent(skill, r.Range(0, 255), r.Range(0, 255)));
			h.Int(BASE_GetDamageRate(&m.CurrentScore, skill));
			h.Int(BASE_GetSkillDamage(skill, &m, r.Range(0, 3), r.Range(0, 3000), m.Equip[0].sIndex));
		}
	}
	for (STRUCT_MOB m : g_data.mobs)
	{
		unsigned short sp = (unsigned short)r.Range(0, 1023), cp = (unsigned short)r.Range(0, 1023);
		unsigned char dc[4]{};
		h.Int(BASE_GetDoubleCritical(&m, &sp, &cp, dc));
		h.Int(sp); h.Int(cp); h.Bytes(dc, sizeof(dc));
	}
	return h.h;
}

uint64_t CaseWorld()
{
	Lcg r(8); Hash h;
	for (int i = 0; i < 16000; ++i)
	{
		int x = r.Range(0, 4095), y = r.Range(0, 4095);
		h.Int(BASE_GetVillage(x, y));
		h.Int(BASE_GetArena(x, y));
		h.Int(BASE_GetGuild(x, y));
		h.Int(BASE_GetDistance(x, y, x + r.Range(-40, 40), y + r.Range(-40, 40)));
	}
	for (int i = 0; i < 70000; i += 7)
		h.Int(BASE_GetSubGuild(i));
	return h.h;
}

uint64_t CaseStrings()
{
	Lcg r(9); Hash h;
	static const char alphabet[] = "abcXYZ019_ -!@\xB0\xA1\xC8\xFE";
	for (int i = 0; i < 4000; ++i)
	{
		char s[32]{};
		int n = r.Range(0, 20);
		for (int k = 0; k < n; ++k)
			s[k] = alphabet[r.Range(0, (int)sizeof(alphabet) - 2)];
		char t[32];
		std::memcpy(t, s, sizeof(t));
		h.Int(BASE_CheckValidString(t));
		std::memcpy(t, s, sizeof(t));
		h.Int(BASE_GetEnglish(t));
		std::memcpy(t, s, sizeof(t));
		BASE_SpaceToUnderBar(t);
		h.Bytes(t, sizeof(t));
		BASE_UnderBarToSpace(t);
		h.Bytes(t, sizeof(t));
		h.Int(BASE_CheckHangul((unsigned short)r.Range(0, 65535)));
		h.Int(BASE_GetSum(s, sizeof(s)));
		h.Int(BASE_GetSum2(s, sizeof(s)));
	}
	return h.h;
}

struct Case
{
	const char* name;
	uint64_t (*fn)();
};

const Case kCases[] = {
	{ "ItemAbility", CaseItemAbility },
	{ "ItemSancAndAmount", CaseItemSancAndAmount },
	{ "VisualCodes", CaseVisualCodes },
	{ "CanEquipCarry", CaseCanEquipCarry },
	{ "MobScores", CaseMobScores },
	{ "CurrentScore", CaseCurrentScore },
	{ "CombatFormulas", CaseCombatFormulas },
	{ "World", CaseWorld },
	{ "Strings", CaseStrings },
};

struct Expected
{
	const char* name;
	uint64_t hash;
};

/// Valores gerados com o código de 2026-11-29 e os dados do data/MANIFEST da mesma data (WYD
/// Global 750), em ponto flutuante SSE2 (padrão do MSVC Win32; o mingw usa `-msse2 -mfpmath=sse`).
/// `World` e `Strings` não leem tabela e continuam com os valores da tag `pre-modularization`;
/// os outros foram regravados quando as entradas sintéticas deram lugar aos dados reais.
/// `MobScores`, `CurrentScore` e `CombatFormulas` foram regravados em 2026-11-30, com a Exp e o dano
/// dos monstros fora da curva corrigidos no NPC_STATS_FIX (tools/global_server_data.py); com a
/// árvore de antes da correção, os valores anteriores conferem.
const Expected kExpected[] = {
	{ "ItemAbility", 0x7b2ad29d5b56944cull },
	{ "ItemSancAndAmount", 0xbef6c597d5df770aull },
	{ "VisualCodes", 0x351d11e91b684a43ull },
	{ "CanEquipCarry", 0xc0f02aa3102dfcd2ull },
	{ "MobScores", 0x06dbb0dda15e8607ull },
	{ "CurrentScore", 0xd9fb1825ddd45059ull },
	{ "CombatFormulas", 0xc3f04ebbee892ba9ull },
	{ "World", 0x561789797a213c5eull },
	{ "Strings", 0x3beba7e089bbf0b7ull },
};

} // namespace

int main(int argc, char** argv)
{
	const bool print = argc > 2 && std::strcmp(argv[2], "--print") == 0;
	if (argc < 2 || (argc > 2 && !print))
	{
		std::fprintf(stderr, "uso: %s <árvore do global_server_data.py build> [--print]\n", argv[0]);
		return 2;
	}
	if (!Load(argv[1]))
		return 1;
	std::printf("w2pp_characterization_tests: %d itens, %d mobs\n", (int)g_data.items.size(), (int)g_data.mobs.size());
	int failures = 0;
	for (const Case& c : kCases)
	{
		// Cada caso parte do mesmo estado das tabelas: alguns BASE_* gravam em globais.
		ResetTables();
		uint64_t got = c.fn();
		if (print)
		{
			std::printf("\t{ \"%s\", 0x%016llxull },\n", c.name, (unsigned long long)got);
			continue;
		}
		uint64_t want = 0;
		for (const Expected& e : kExpected)
			if (std::strcmp(e.name, c.name) == 0)
				want = e.hash;
		if (got != want)
		{
			std::fprintf(stderr, "FALHA %s: hash 0x%016llx, esperado 0x%016llx\n", c.name,
				(unsigned long long)got, (unsigned long long)want);
			++failures;
		}
	}
	if (print)
		return 0;
	if (failures)
	{
		std::fprintf(stderr, "w2pp_characterization_tests: %d caso(s) divergente(s).\n", failures);
		return 1;
	}
	std::printf("w2pp_characterization_tests: %d casos conferem com a referencia.\n", (int)(sizeof(kCases) / sizeof(kCases[0])));
	return 0;
}
