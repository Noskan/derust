/// @file sw_combine.cpp
/// @brief Varreduras de refinação e de composição (docs/TESTES.md, T3).
///
/// refine: a taxa de cada refinação, em 10 mil tentativas, confere com o SancRate.txt lido aqui (e
///   não pelo servidor: era a linha `Âmago` gravando nas taxas de `PO`). Caso `<pedra>.+<refinação>`
///   (PO e PL num equipamento) e `AMAGO.L<nível>` (montaria). O sorteio é `W2Rand() % 100 <= taxa`
///   (`% 101` no Âmago), então a chance é a da tabela mais um ponto, como no original. A taxa que a
///   tabela não lista é a do Basedef.cpp (kDefault). Uma taxa 0 pede que a pedra não seja gasta.
///
/// combine: cada receita que o painel de composição do cliente oferece (o Mixlist.bin que o
///   tools/global_client_data.py grava na camada do cliente, das receitas do Global com as do TMSrv)
///   sai no servidor: o _MSG_CombineComplete vem com 1 (saiu) ou 2 (falhou no sorteio), não com 0
///   (recusa) nem em silêncio. Caso `r<receita>`, com as dos NPCs e as da skill de alquimia (cabeça
///   0). Os itens são os que o painel junta (CItemMix::CheckInv): o item da lista de cada vaga, ou
///   cada uma das alternativas, com a refinação que a receita pede; a grade com EF_AMOUNT pede a pilha
///   e a quantidade sem ele pede itens soltos, cada um na vaga seguinte. A vaga "qualquer
///   equipamento" tenta um representante de cada tipo do ItemList, todos na mesma posição quando a
///   receita tem mais de uma. Tenta com mortal, arch, celestial e sub no nível máximo e com o arch
///   nos níveis da Lindy, com gold e EXP. A receita precisa de resultado (o painel mostra o ícone dele
///   e escolhe a receita pela vaga) e de caber nas 8 vagas; o submenu (Access 2) precisa das receitas
///   da cabeça que ele abre.
#include <algorithm>
#include <cmath>
#include <cstring>
#include <fstream>
#include <map>
#include <random>
#include <set>
#include <sstream>
#include <tuple>

#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"

using namespace sc;

namespace
{

// ---------------------------------------------------------------------------------------------
// Refinação
// ---------------------------------------------------------------------------------------------

constexpr int kTries = 10000;

/// A tabela do Basedef.cpp (g_pSancRate), para as taxas que o SancRate.txt não lista.
constexpr int kDefault[3][12] = {
	{ 100, 100, 100, 85, 70, 40, 10, 0, 0, 0, 0, 0 },
	{ 100, 100, 100, 100, 100, 80, 70, 70, 50, 60, 0, 0 },
	{ 100, 80, 60, 40, 20, 10, 10, 10, 5, 5, 5, 5 },
};
const char* const kStone[3] = { "PO", "PL", "AMAGO" };

/// O SancRate.txt do mundo (o mesmo que o servidor lê), lido sem o código do servidor:
/// `<pedra> <índice> <taxa>`; o nome do Âmago vem em CP1252, UTF-8 ou sem acento.
std::map<int, int> g_file[3];

bool ReadSancRate()
{
	std::ifstream in("../../Common/Settings/SancRate.txt", std::ios::binary);
	if (!in)
		return false;
	std::string line;
	while (std::getline(in, line))
	{
		std::istringstream ls(line);
		std::string name;
		int idx = 0, rate = 0;
		if (!(ls >> name >> idx >> rate))
			continue;
		std::string ascii;
		for (const char ch : name)
			if (static_cast<unsigned char>(ch) < 0x80)
				ascii += static_cast<char>(std::toupper(static_cast<unsigned char>(ch)));
		const int stone = ascii == "PO" ? 0 : ascii == "PL" ? 1 : ascii == "MAGO" || ascii == "AMAGO" ? 2 : -1;
		if (stone >= 0 && idx >= 0 && idx < 12)
			g_file[stone][idx] = rate;
	}
	return true;
}

int TableRate(int stone, int idx)
{
	const auto it = g_file[stone].find(idx);
	return it != g_file[stone].end() ? it->second : kDefault[stone][idx];
}

/// Confere `hits` em kTries contra a chance `p`: 4,5 desvios mais meio ponto.
bool WithinTolerance(int hits, double p)
{
	const double want = kTries * p;
	const double sd = std::sqrt(kTries * p * (1 - p));
	return std::fabs(hits - want) <= 4.5 * sd + kTries * 0.005;
}

/// Uma arma simples para refinar: sem nível de item (o g_pSancGrade), sem trava de refinação, mortal.
int PlainWeapon()
{
	for (int i = 1; i < MAX_ITEMLIST; i++)
	{
		const STRUCT_ITEMLIST& d = g_pItemList[i];
		if (!d.Name[0] || d.nPos != 64 || d.nReqLvl > 100)
			continue;
		STRUCT_ITEM it{};
		it.sIndex = static_cast<short>(i);
		if (BASE_GetItemAbility(&it, EF_ITEMLEVEL) || BASE_GetStaticItemAbility(&it, EF_NOSANC) || BASE_GetItemAbility(&it, EF_MOBTYPE))
			continue;
		return i;
	}
	return 0;
}

/// PO e PL num equipamento na vaga 6: a refinação `sanc` vira `sanc + 1`.
void RefineStone(Player& p, int stone, int arma)
{
	const int stoneItem = stone == 0 ? 412 : 413;
	for (int sanc = 0; sanc <= 8; sanc++)
	{
		const std::string key = std::string(kStone[stone]) + ".+" + std::to_string(sanc);
		CaseRan();
		const int rate = TableRate(stone, sanc + 1);
		const double want = rate <= 0 ? 0.0 : std::min(rate + 1, 100) / 100.0;
		int hits = 0, kept = 0;
		std::string last;
		for (int t = 0; t < kTries; t++)
		{
			STRUCT_ITEM dest = Item(arma, EF_SANC, 0);	// o BASE_SetItemSanc só muda um EF_SANC que já existe
			BASE_SetItemSanc(&dest, sanc, 0);
			p.MOB().Equip[6] = dest;
			p.MOB().Carry[0] = Item(stoneItem);
			p.Clear();
			p.UseItem(0, ITEM_PLACE_EQUIP, 6);
			if (BASE_GetItemSanc(&p.MOB().Equip[6]) > sanc)
				hits++;
			if (p.MOB().Carry[0].sIndex == stoneItem)
				kept++;
			if (t == 0 && !p.Texts().empty())
				last = p.Texts().back();
		}
		Note("%s: %d de %d (a tabela dá %d%%, chance %.0f%%), pedra devolvida %d vezes; %s", key.c_str(), hits, kTries, rate, want * 100, kept,
			last.c_str());
		if (want == 0)
			CASE_CHECK(key, kept == kTries, "%s em +%d: a taxa é 0 e a pedra foi gasta %d vezes em %d (%s)", g_pItemList[stoneItem].Name, sanc,
				kTries - kept, kTries, last.c_str());
		else
			CASE_CHECK(key, WithinTolerance(hits, want), "%s em +%d: %d de %d (%.2f%%); a tabela dá %d%%, chance de %.0f%%", g_pItemList[stoneItem].Name,
				sanc, hits, kTries, 100.0 * hits / kTries, rate, want * 100);
	}
}

/// Âmago na montaria adulta (vaga 14): o nível (stEffect[1].cEffect) sobe com a taxa do nível / 10.
void RefineAmago(Player& p)
{
	constexpr int mount = 2360, amago = 2390;	// o mesmo índice de montaria (mountIndex == amgIndex)
	for (int idx = 0; idx < 12; idx++)
	{
		const int level = idx * 10;
		const std::string key = "AMAGO.L" + std::to_string(level);
		CaseRan();
		const int rate = TableRate(2, idx);
		const double want = rate <= 0 ? 0.0 : std::min(rate + 1, 101) / 101.0;
		int hits = 0;
		for (int t = 0; t < kTries; t++)
		{
			STRUCT_ITEM m = Item(mount);
			m.stEffect[0].sValue = 20000;
			m.stEffect[1].cEffect = static_cast<unsigned char>(level);
			m.stEffect[1].cValue = 1;
			m.stEffect[2].cEffect = 100;
			p.MOB().Equip[14] = m;
			p.MOB().Carry[0] = Item(amago);
			p.Clear();
			p.UseItem(0, ITEM_PLACE_EQUIP, 14);
			if (p.MOB().Equip[14].sIndex == mount && static_cast<unsigned char>(p.MOB().Equip[14].stEffect[1].cEffect) > level)
				hits++;
		}
		Note("%s: %d de %d (a tabela dá %d%%, chance %.1f%%)", key.c_str(), hits, kTries, rate, want * 100);
		CASE_CHECK(key, WithinTolerance(hits, want), "%s na montaria nível %d: %d de %d (%.2f%%); a tabela dá %d%%, chance de %.1f%%",
			g_pItemList[amago].Name, level, hits, kTries, 100.0 * hits / kTries, rate, want * 100);
	}
}

// ---------------------------------------------------------------------------------------------
// Composição: o Mixlist.bin do Global
// ---------------------------------------------------------------------------------------------

// O arquivo: 200 receitas de 2664 bytes e 200 vagas de 64, os deslocamentos medidos (a struct do
// cliente, STRUCT_RESULT_ITEMLIST, é do cliente Win32; os static_assert dela conferem os mesmos).
// O +0 de cada receita é a posição dela, também nas vazias.
constexpr int kRecipes = 200, kRecipeSize = 2664, kGrids = 200, kGridSize = 64;

struct Need
{
	int access = 0, index = 0;
};

struct Recipe
{
	int idx = 0;
	unsigned head = 0;
	int x = 0, y = 0;
	short result = 0;
	unsigned short msg = 0;
	Need needs[8];
	unsigned cost = 0;
};

struct Grid
{
	unsigned volume = 0;
	STRUCT_ITEM item{};		// o índice e os efeitos pedidos (a refinação, EF_SANC)
	std::vector<int> alt;	// as alternativas da vaga
};

std::vector<Recipe> g_recipes;
Grid g_grid[kGrids];

template <class T> T At(const std::string& b, size_t off)
{
	T v{};
	std::memcpy(&v, b.data() + off, sizeof(T));
	return v;
}

bool ReadMixlist(std::string& why)
{
	const std::string path = DERUST_CLIENT_MIXLIST;
	std::ifstream in(path, std::ios::binary);
	const std::string b((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
	if (b.size() != static_cast<size_t>(kRecipes * kRecipeSize + kGrids * kGridSize))
	{
		why = path + ": " + std::to_string(b.size()) + " bytes, esperava " + std::to_string(kRecipes * kRecipeSize + kGrids * kGridSize);
		return false;
	}
	for (int i = 0; i < kGrids; i++)
	{
		const size_t o = static_cast<size_t>(kRecipes) * kRecipeSize + static_cast<size_t>(i) * kGridSize;
		Grid& g = g_grid[i];
		g.volume = At<unsigned>(b, o + 8);
		std::memcpy(&g.item, b.data() + o + 12, sizeof(STRUCT_ITEM));
		for (int k = 0; k < 6; k++)
			if (const unsigned a = At<unsigned>(b, o + 24 + 4 * k); a > 0 && a < MAX_ITEMLIST)
				if (std::find(g.alt.begin(), g.alt.end(), static_cast<int>(a)) == g.alt.end())
					g.alt.push_back(static_cast<int>(a));
	}
	for (int i = 0; i < kRecipes; i++)
	{
		const size_t o = static_cast<size_t>(i) * kRecipeSize;
		Recipe r;
		r.idx = At<int>(b, o);
		r.head = At<unsigned>(b, o + 4);
		if (b.find_first_not_of('\0', o + 4) >= o + kRecipeSize)
			continue;	// vazia
		r.x = At<int>(b, o + 8);
		r.y = At<int>(b, o + 12);
		r.result = At<short>(b, o + 16);
		r.msg = At<unsigned short>(b, o + 34);
		for (int k = 0; k < 8; k++)
			r.needs[k] = { At<int>(b, o + 36 + 8 * k), At<int>(b, o + 40 + 8 * k) };
		r.cost = At<unsigned>(b, o + 100);
		g_recipes.push_back(r);
	}
	return true;
}

/// Os representantes de equipamento para a vaga "qualquer equipamento": um item por combinação do
/// que as receitas conferem (posição, tipo de mob, tipo e nível de item, grau, nUnique e classe).
std::vector<int> g_pool;

void BuildPool()
{
	std::set<std::tuple<int, int, int, int, int, int, int>> seen;
	for (int i = 1; i < MAX_ITEMLIST; i++)
	{
		const STRUCT_ITEMLIST& d = g_pItemList[i];
		if (!d.Name[0] || d.nPos <= 1 || d.nPos >= 16384)
			continue;
		STRUCT_ITEM it{};
		it.sIndex = static_cast<short>(i);
		if (BASE_GetStaticItemAbility(&it, EF_NOSANC))
			continue;
		const auto k = std::make_tuple(d.nPos, BASE_GetItemAbility(&it, EF_MOBTYPE), BASE_GetItemAbility(&it, EF_ITEMTYPE), BASE_GetItemAbility(&it, EF_ITEMLEVEL),
			d.nGrade, d.nUnique, BASE_GetItemAbility(&it, EF_CLASS));
		if (seen.insert(k).second)
			g_pool.push_back(i);
	}
}

/// Uma vaga da composição: as opções de item (vazia: qualquer equipamento, com `generic`).
struct Slot
{
	std::vector<STRUCT_ITEM> options;
	STRUCT_ITEM generic{};	// os efeitos pedidos para o equipamento qualquer
	bool any = false;
	int dim = 0;			// a vaga da receita: as cópias de uma quantidade separada levam o mesmo item
};

/// O submenu da receita (Access 2: a cabeça das receitas que ele abre), ou 0.
unsigned Submenu(const Recipe& r)
{
	for (const Need& n : r.needs)
		if (n.access == 2)
			return static_cast<unsigned>(n.index);
	return 0;
}

/// As vagas da receita como o painel as junta: a quantidade de uma grade sem EF_AMOUNT em itens
/// soltos, um por vaga; a grade com EF_AMOUNT pede a pilha (o item dela já traz a quantidade).
std::vector<Slot> Shape(const Recipe& r, std::string& desc)
{
	std::vector<Slot> slots;
	for (int k = 0; k < 8; k++)
	{
		const Need& n = r.needs[k];
		if ((!n.access && !n.index) || n.access == 2)
			continue;	// vazia, ou o submenu (Submenu)
		Slot s;
		s.dim = k;
		int volume = 1;
		if (!n.access)
		{
			s.options.push_back(Item(n.index));
			desc += std::string(desc.empty() ? "" : " + ") + g_pItemList[n.index].Name;
		}
		else if (n.index > 0 && n.index < kGrids)
		{
			const Grid& g = g_grid[n.index];
			volume = std::max(1u, g.volume);
			std::vector<int> idx;
			if (g.item.sIndex > 0)
				idx.push_back(g.item.sIndex);
			else
				idx = g.alt;
			for (const int i : idx)
			{
				STRUCT_ITEM it = g.item;
				it.sIndex = static_cast<short>(i);
				s.options.push_back(it);
			}
			const int sanc = BASE_GetItemSanc(const_cast<STRUCT_ITEM*>(&g.item));
			std::string what = idx.empty() ? std::string("equipamento") : std::string(g_pItemList[idx[0]].Name) + (idx.size() > 1 ? "/..." : "");
			if (sanc)
				what += " +" + std::to_string(sanc);
			if (volume > 1)
				what = std::to_string(volume) + "x " + what;
			desc += (desc.empty() ? "" : " + ") + what;
			if (idx.empty())
			{
				s.any = true;
				s.generic = g.item;
			}
		}
		for (int v = 0; v < volume; v++)
			slots.push_back(s);
	}
	return slots;
}

const char* HandlerName(unsigned short msg)
{
	switch (msg & 0xFF)
	{
	case 166: return "CombineItem";
	case 181: return "Ailyn";
	case 186: return "Agatha";
	case 192: return "Tiny";
	case 195: return "Lindy";
	case 196: return "Shany";
	case 210: return "Odin";
	case 211: return "Ehre";
	case 212: return "Extracao";
	case 225: return "Alquimia";
	case 226: return "Odin2";
	default: return "sem handler";
	}
}

struct Profile
{
	const char* name;
	int classMaster;
	int level;	// o mostrado no jogo; 0 é o máximo
	int cls;	// a classe (0 TK ... 3 HT)
};
// O arch em 355 e 370: o desbloqueio da Lindy só sai no nível 354 ou 369 do servidor. A caçadora:
// a alquimia (a skill do painel de cabeça 0) só sai com a classe 3.
const Profile kProfiles[] = { { "celestial", CELESTIAL, 0, 0 }, { "mortal", MORTAL, 0, 0 }, { "arch", ARCH, 0, 0 }, { "sub", SCELESTIAL, 0, 0 },
	{ "arch 355", ARCH, 355, 0 }, { "arch 370", ARCH, 370, 0 }, { "caçadora", CELESTIAL, 0, 3 } };

constexpr long kMaxTries = 50000;	// por receita, forma e personagem

/// Uma tentativa: os itens nas vagas 0.., a mensagem do painel; o Parm do _MSG_CombineComplete
/// (-1 sem resposta).
int Try(Player& p, unsigned short msg, const std::vector<STRUCT_ITEM>& items, const STRUCT_MOB& snap, const STRUCT_MOBEXTRA& extra)
{
	p.MOB() = snap;
	p.Mob().extra = extra;
	for (int s = 0; s < MAX_CARRY; s++)
		p.MOB().Carry[s] = STRUCT_ITEM{};
	MSG_CombineItem m{};
	m.Type = static_cast<short>(msg);
	std::memset(m.InvenPos, -1, sizeof(m.InvenPos));
	for (size_t i = 0; i < items.size() && i < MAX_COMBINE; i++)
	{
		p.MOB().Carry[i] = items[i];
		m.Item[i] = items[i];
		m.InvenPos[i] = static_cast<char>(i);
	}
	p.Clear();
	p.Send(m);
	const Packet* c = p.Last(_MSG_CombineComplete);
	return c ? c->As<MSG_STANDARDPARM>().Parm : -1;
}

/// Procura uma combinação que saia. Sem vaga "qualquer equipamento", percorre todas; com ela,
/// sorteia (semente fixa pela receita): metade das vezes as vagas "qualquer" na mesma posição.
/// Devolve o Parm da que saiu (1 ou 2), o último visto, ou -1 quando o servidor não responde.
int Search(Player& p, const Recipe& r, const std::vector<Slot>& slots, const STRUCT_MOB& snap, const STRUCT_MOBEXTRA& extra, long& tries,
	std::string& lastText)
{
	std::map<int, const Slot*> dims;	// uma escolha por vaga da receita
	for (const Slot& s : slots)
		dims.emplace(s.dim, &s);
	bool any = false;
	long product = 1;
	for (const auto& [d, s] : dims)
	{
		any = any || s->any;
		if (!s->any)
			product = std::min<long>(product * static_cast<long>(std::max<size_t>(1, s->options.size())), kMaxTries + 1);
	}
	std::map<int, std::vector<int>> byPos;
	for (const int i : g_pool)
		byPos[g_pItemList[i].nPos].push_back(i);
	std::vector<const std::vector<int>*> groups;
	for (const auto& [pos, g] : byPos)
		groups.push_back(&g);

	std::mt19937 rng(static_cast<unsigned>(r.idx) * 7919u + 17u);
	std::map<int, size_t> at;	// o odômetro das vagas fixas, sem "qualquer"
	for (const auto& [d, s] : dims)
		at[d] = 0;
	int last = -1;
	const long limit = any ? kMaxTries : std::min<long>(product, kMaxTries);
	for (long t = 0; t < limit; t++)
	{
		const std::vector<int>* group = groups[rng() % groups.size()];
		const bool samePos = rng() % 2 == 0;
		std::map<int, STRUCT_ITEM> pick;
		for (const auto& [d, s] : dims)
		{
			if (s->any)
			{
				const std::vector<int>& from = samePos ? *group : g_pool;
				STRUCT_ITEM it = s->generic;
				it.sIndex = static_cast<short>(from[rng() % from.size()]);
				pick[d] = it;
			}
			else
				pick[d] = s->options[any ? rng() % s->options.size() : at[d]];
		}
		if (!any)
			for (auto& [d, i] : at)
				if (++i < dims[d]->options.size())
					break;
				else
					i = 0;
		std::vector<STRUCT_ITEM> items;
		for (const Slot& s : slots)
			items.push_back(pick[s.dim]);
		last = Try(p, r.msg, items, snap, extra);
		tries++;
		if (!p.Texts().empty())
			lastText = p.Texts().back();
		if (last == 1 || last == 2 || last == -1)
			return last;	// saiu, ou o servidor não responde (nenhuma outra combinação muda isso)
	}
	return last;
}

Player& LoginProfile(const Profile& prof)
{
	Char c;
	c.cls = prof.cls;
	c.level = prof.level ? prof.level : MAX_LEVEL + 1;
	c.coin = 2000000000;
	c.emptyCarry = true;
	c.edit = [cm = prof.classMaster](STRUCT_MOB& mob, STRUCT_MOBEXTRA& extra) {
		extra.ClassMaster = static_cast<short>(cm);
		extra.Fame = 10;	// a Lindy em 370 gasta 1
		mob.Exp = g_pNextLevel[MAX_LEVEL];
		mob.BaseScore.Str = mob.BaseScore.Int = mob.BaseScore.Dex = mob.BaseScore.Con = 2000;
	};
	return Login(c);
}

}  // namespace

SWEEP(refine)
{
	REQUIRE_MSG(ReadSancRate(), "sem o SancRate.txt do mundo");
	const int arma = PlainWeapon();
	REQUIRE_MSG(arma, "nenhuma arma simples no ItemList para refinar");
	Note("arma: %d %s", arma, g_pItemList[arma].Name);
	Char c;
	c.level = MAX_LEVEL + 1;
	c.emptyCarry = true;
	Player& p = Login(c);
	RefineStone(p, 0, arma);
	RefineStone(p, 1, arma);
	RefineAmago(p);
}

SWEEP(combine)
{
	std::string why;
	REQUIRE_MSG(ReadMixlist(why), "%s", why.c_str());
	BuildPool();
	Note("%zu receitas no Mixlist, %zu representantes de equipamento", g_recipes.size(), g_pool.size());

	int ok = 0;
	for (const Recipe& r : g_recipes)
	{
		const std::string key = "r" + std::to_string(r.idx);
		CaseRan();
		std::string desc;
		const std::vector<Slot> slots = Shape(r, desc);
		const std::string result = r.result > 0 && r.result < MAX_ITEMLIST ? g_pItemList[r.result].Name : "?";
		if (!r.msg)
		{
			CaseFail(key, "NPC %u (%d,%d): a receita (%s) não tem tipo de mensagem; o painel manda o tipo 0", r.head, r.x, r.y, desc.c_str());
			continue;
		}
		if (r.result <= 0 || r.result >= MAX_ITEMLIST)
		{
			CaseFail(key, "NPC %u (%d,%d), %s: sem resultado (%d), o painel não mostra a receita", r.head, r.x, r.y, desc.c_str(), r.result);
			continue;
		}
		if (const unsigned sub = Submenu(r))
		{
			const bool has = std::any_of(g_recipes.begin(), g_recipes.end(), [&](const Recipe& o) { return o.head == sub && !o.x && !o.y; });
			CASE_CHECK(key, has, "NPC %u (%d,%d): o submenu abre as receitas da cabeça %u, e não há nenhuma", r.head, r.x, r.y, sub);
			if (has)
				ok++;
			continue;
		}
		if (slots.empty() || slots.size() > MAX_COMBINE)
		{
			CaseFail(key, "NPC %u (%d,%d), %s (%s): o painel junta %zu itens, e são %d vagas", r.head, r.x, r.y, result.c_str(), desc.c_str(),
				slots.size(), MAX_COMBINE);
			continue;
		}
		int got = -1;
		long tries = 0;
		std::string text, who;
		for (const Profile& prof : kProfiles)
		{
			Player& p = LoginProfile(prof);
			const STRUCT_MOB snap = p.MOB();
			const STRUCT_MOBEXTRA extra = p.Mob().extra;
			got = Search(p, r, slots, snap, extra, tries, text);
			if (p.Online())
				Logout(p);
			who = prof.name;
			if (got == 1 || got == 2 || got == -1)
				break;
		}
		if (got == 1 || got == 2)
		{
			ok++;
			Note("%s: NPC %u (%d,%d) %s -> %s: sai (%s, %ld tentativas)", key.c_str(), r.head, r.x, r.y, HandlerName(r.msg), result.c_str(), who.c_str(),
				tries);
			continue;
		}
		if (got == -1)
			CaseFail(key, "NPC %u (%d,%d), %s (%s): o servidor não responde ao tipo 0x%x (%s)", r.head, r.x, r.y, result.c_str(), desc.c_str(), r.msg,
				HandlerName(r.msg));
		else
			CaseFail(key, "NPC %u (%d,%d), %s (%s): o %s recusa todas as %ld combinações (%s)", r.head, r.x, r.y, result.c_str(), desc.c_str(), HandlerName(r.msg),
				tries, text.c_str());
	}
	Note("%d de %zu receitas saem", ok, g_recipes.size());
}
