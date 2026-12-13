/// @file tmproject_characterization_tests.cpp
/// @brief Testes de caracterização ("golden") das funções `BASE_*` do cliente (TMProject).
///
/// Mesmo método de `w2pp_characterization_tests.cpp`, com os dados reais do jogo:
/// - `g_pItemList`, `g_pSpell` e `g_pAttribute` pelos leitores do próprio cliente
///   (`BASE_ReadItemList`, `BASE_ReadSkillBin`, `BASE_InitializeAttribute`), dentro da camada que o
///   `tools/global_client_data.py build` monta de data/global, a mesma do pacote dos jogadores;
/// - o mapa de alturas: uma janela do `HeightMap.dat` do WYD Global em volta de Armia;
/// - a lista de palavrões: vazia, como o cliente fica com o `curse.bin` do Global (outro formato,
///   recusado em `ObjectManager::InitCurseList`);
/// - os mobs: os 4 BaseMob e os npc da árvore do servidor (`tools/global_server_data.py build`),
///   como o TMSrv os lê.
/// As entradas são cada item com nome, cada skill e cada mob real; o que é estado de jogo e não
/// dado (efeitos dinâmicos dos itens, posições, bolsas, textos) vem de um LCG de semente fixa. As
/// saídas vão para um hash FNV-1a de 64 bits, comparado com `kExpected`.
///
/// Ficam de fora as funções que leem rede, relógio ou dependem do dispositivo D3D e da janela
/// (`BASE_GetHttpRequest`, `BASE_GetWeekNumber`, `BASE_ScreenResize`, `BASE_Get3DTo2DPos`).
///
/// As entradas respeitam o domínio que o jogo garante. Fora dele, várias funções leem fora
/// dos limites (ver docs/BUGS_LATENTES.md) e o resultado passaria a depender do layout de
/// memória, não do código.
///
/// Uso: `tmproject_characterization_tests <camada> <data/global> <árvore do servidor> [--print]`
/// (--print imprime a tabela atual, para regravar `kExpected` após uma mudança intencional).

// Os headers do cliente dependem do header pré-compilado (Windows, D3D9), como nos fontes do cliente.
#include "core/pch.h"
#if !defined(_WIN32)
#include "platform/vfs.h"
#endif
#include "common/Basedef.h"
#include "common/ItemEffect.h"
#include "core/TMGlobal.h"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iterator>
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
	void Float(float f) { Bytes(&f, sizeof(f)); }
};

// A janela do mapa de alturas (g_HeightPosX/Y, g_HeightWidth/Height): Armia e o Campo de Treino.
const int kHeightPos = 2000;
const int kHeightSize = 256;
std::vector<char> g_height;

const unsigned char kEffects[] = { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 26, 27, 28, 42, 43, 44, 45, 46, 47, 48, 50,
	53, 54, 59, 60, 61, 62, 63, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 100, 101, 102, 103, 104, 105,
	106, 107, 108, 109, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127 };

/// @brief Os dados reais, carregados uma vez (Load) e restaurados antes de cada caso.
struct GameData
{
	std::vector<short> items;      // índices com nome no ItemList.bin da camada
	std::vector<STRUCT_MOB> mobs;  // BaseMob e npc da árvore do servidor
	STRUCT_ITEMLIST itemList[MAX_ITEMLIST];
	STRUCT_SPELL spell[MAX_SPELL_LIST];
	char attribute[1024][1024];
	std::vector<char> height;
};
GameData g_data;

bool Fail(const char* what, const std::string& detail)
{
	std::printf("tmproject_characterization_tests: %s %s\n", what, detail.c_str());
	return false;
}

/// @brief Lê um mob como o ReadMob do TMSrv: sizeof(STRUCT_MOB) bytes e BaseScore = CurrentScore.
bool ReadMobFile(const std::filesystem::path& path, STRUCT_MOB& mob)
{
	std::memset(&mob, 0, sizeof(mob));
	std::ifstream in(path, std::ios::binary);
	in.read(reinterpret_cast<char*>(&mob), sizeof(mob));
	if (in.gcount() <= 0)
		return Fail("não li o mob", path.u8string());
	mob.MobName[15] = 0;
	mob.BaseScore = mob.CurrentScore;
	return true;
}

/// @brief Os mobs de `dir`, por nome. O BaseSummon fica de fora: o gerador grava o apelido
/// Dragao_menor ao lado de Dragao_Menor, e no Windows (sem distinção de caixa) os dois são um só.
bool ReadMobDir(const std::filesystem::path& dir)
{
	std::vector<std::filesystem::path> files;
	std::error_code ec;
	for (const auto& e : std::filesystem::directory_iterator(dir, ec))
		if (e.is_regular_file())
			files.push_back(e.path());
	if (ec || files.empty())
		return Fail("sem mobs em", dir.u8string());
	std::sort(files.begin(), files.end());
	for (const auto& f : files)
	{
		STRUCT_MOB m;
		if (!ReadMobFile(f, m))
			return false;
		g_data.mobs.push_back(m);
	}
	return true;
}

/// @brief Carrega as tabelas, o mapa de alturas e os mobs.
bool Load(const char* layer, const char* global, const char* tree)
{
	namespace fs = std::filesystem;
	const fs::path treeDir = fs::absolute(fs::u8path(tree));
	const fs::path heightPath = fs::absolute(fs::u8path(global)) / "HeightMap.dat";
	std::error_code ec;
	fs::current_path(fs::u8path(layer), ec);
	if (ec)
		return Fail("camada inexistente:", layer);
#if !defined(_WIN32)
	tm_vfs::init(".");
#endif
	if (!BASE_ReadItemList())
		return Fail("BASE_ReadItemList falhou em", layer);
	if (!BASE_ReadSkillBin())
		return Fail("BASE_ReadSkillBin falhou em", layer);
	// A camada acrescenta a soma ao AttributeMap.dat do Global, que não a tem.
	if (!BASE_InitializeAttribute())
		return Fail("BASE_InitializeAttribute: soma do Env/AttributeMap.dat não confere em", layer);
	for (int i = 1; i < MAX_ITEMLIST; ++i)
		if (g_pItemList[i].Name[0])
			g_data.items.push_back((short)i);
	if (g_data.items.size() < 1000)
		return Fail("ItemList.bin com poucos itens:", std::to_string(g_data.items.size()));

	std::ifstream hm(heightPath, std::ios::binary);
	std::vector<char> full(4096 * 4096);
	hm.read(full.data(), (std::streamsize)full.size());
	if (hm.gcount() != (std::streamsize)full.size())
		return Fail("HeightMap.dat curto:", heightPath.u8string());
	g_data.height.resize(kHeightSize * kHeightSize);
	for (int y = 0; y < kHeightSize; ++y)
		std::memcpy(&g_data.height[y * kHeightSize], &full[(kHeightPos + y) * 4096 + kHeightPos], kHeightSize);

	for (const char* cls : { "TK", "FM", "BM", "HT" })
	{
		STRUCT_MOB m;
		if (!ReadMobFile(treeDir / "DBSRV" / "Run" / "BaseMob" / cls, m))
			return false;
		g_data.mobs.push_back(m);
	}
	if (!ReadMobDir(treeDir / "TMSRV" / "Run" / "npc"))
		return false;

	std::memcpy(g_data.itemList, g_pItemList, sizeof(g_data.itemList));
	std::memcpy(g_data.spell, g_pSpell, sizeof(g_data.spell));
	std::memcpy(g_data.attribute, g_pAttribute, sizeof(g_data.attribute));
	return true;
}

/// @brief Volta tudo ao que foi carregado: alguns BASE_* gravam em globais.
void ResetTables()
{
	std::memcpy(g_pItemList, g_data.itemList, sizeof(g_data.itemList));
	std::memcpy(g_pSpell, g_data.spell, sizeof(g_data.spell));
	std::memcpy(g_pAttribute, g_data.attribute, sizeof(g_data.attribute));
	g_HeightPosX = kHeightPos;
	g_HeightPosY = kHeightPos;
	g_HeightWidth = kHeightSize;
	g_HeightHeight = kHeightSize;
	g_height = g_data.height;
	g_pCurseList.pCurseList = nullptr;
	g_pCurseList.dnum = 0;
	BASE_InitializeHitRate();
}

/// @brief Uma instância do item `index`, com efeitos dinâmicos sorteados (estado, não dado).
STRUCT_ITEM ItemInstance(Lcg& r, short index)
{
	STRUCT_ITEM it{};
	it.sIndex = index;
	for (int e = 0; e < 3; ++e)
	{
		it.stEffect[e].cEffect = kEffects[r.Range(0, (int)sizeof(kEffects) - 1)];
		it.stEffect[e].cValue = (unsigned char)r.Range(0, 255);
	}
	return it;
}

/// @brief Um item real sorteado, ou vazio (um em dez), com efeitos dinâmicos sorteados.
STRUCT_ITEM RandomItem(Lcg& r)
{
	if (r.Range(0, 9) == 0)
		return ItemInstance(r, 0);
	return ItemInstance(r, g_data.items[r.Range(0, (int)g_data.items.size() - 1)]);
}

/// @brief Cada item real com uma instância sorteada, e depois cada item do Equip e do Carry dos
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

const STRUCT_MOB& RandomMob(Lcg& r)
{
	return g_data.mobs[r.Range(0, (int)g_data.mobs.size() - 1)];
}

uint64_t CaseItemAbility()
{
	Lcg r(1);
	Hash h;
	ForEachItem(r, [&](const STRUCT_ITEM& item) {
		STRUCT_ITEM it = item;
		for (int t = 0; t < 128; ++t)
		{
			h.Int(BASE_GetItemAbility(&it, (char)t));
			h.Int(BASE_GetStaticItemAbility(&it, (char)t));
			h.Int(BASE_GetBonusItemAbility(&it, (char)t));
			h.Int(BASE_GetBonusItemAbilityNosanc(&it, (char)t));
			h.Int(BASE_GetItemAbilityNosanc(&it, (char)t));
		}
	});
	return h.h;
}

uint64_t CaseItemSancAndColor()
{
	Lcg r(2);
	Hash h;
	ForEachItem(r, [&](const STRUCT_ITEM& item) {
		STRUCT_ITEM it = item;
		h.Int(BASE_GetItemSanc(&it));
		h.Int(BASE_GetItemTenColor(&it));
		h.Int(BASE_GetItemColorEffect(&it));
		unsigned int color = BASE_GetItemColor(&it);
		h.Int(color);
		h.Int(BASE_GetColorCount(color));
		uint32_t c_lo = r.Next();
		uint32_t c_hi = r.Next();
		h.Int(BASE_GetColorCount(c_lo | (c_hi << 24)));
		h.Int(BASE_GetItemSancSuccess(&it));
		h.Int(BASE_GetSancEffValue(it));
		h.Int(BASE_HasSancAdd(it.stEffect[r.Range(0, 2)]));
		h.Int(BASE_CanRefine(&it));
		h.Int(BASE_GetItemAmount(&it));
		h.Int(BASE_GetEffectValue(&it, kEffects[r.Range(0, (int)sizeof(kEffects) - 1)]));
		h.Int(BASE_GetSubGuild(r.Range(-2, 12)));
		h.Int(BASE_GetMeshIndex(it.sIndex));
		int oc_c = r.Range(0, 255);
		unsigned int oc_b = (unsigned int)kEffects[r.Range(0, (int)sizeof(kEffects) - 1)];
		int oc_a = r.Range(0, 255);
		h.Int(BASE_GetOptionColor(oc_a, oc_b, oc_c));

		STRUCT_ITEM copy = it;
		BASE_SetItemAmount(&copy, r.Range(0, 300));
		h.Bytes(&copy, sizeof(copy));
		copy = it;
		int ch_val = r.Range(0, 300);
		unsigned char ch_eff = kEffects[r.Range(0, (int)sizeof(kEffects) - 1)];
		BASE_ChangeOrAddEffectValue(&copy, ch_eff, ch_val);
		h.Bytes(&copy, sizeof(copy));
		copy = it;
		BASE_RemoveEffect(&copy, it.stEffect[r.Range(0, 2)].cEffect);
		h.Bytes(&copy, sizeof(copy));
		copy = it;
		BASE_ClearItem(&copy);
		h.Bytes(&copy, sizeof(copy));
	});
	return h.h;
}

uint64_t CaseEquipCarryTrade()
{
	Lcg r(3);
	Hash h;
	for (const STRUCT_MOB& real : g_data.mobs)
	{
		for (int k = 0; k < 4; ++k)
		{
			STRUCT_MOB mob = real;
			STRUCT_ITEM it = RandomItem(r);
			STRUCT_SCORE score = RandomMob(r).CurrentScore;
			int pos = r.Range(-1, 15);
			int cls = r.Range(0, 3);
			int face = r.Range(0, 40);
			bool soul = r.Range(0, 1) != 0;
			h.Int(BASE_CanEquip(&it, &score, pos, cls, mob.Equip, face, soul));

			STRUCT_REQ req{};
			h.Int(BASE_CanEquip_RecvRes(&req, &it, &score, pos, cls, mob.Equip, face));
			h.Bytes(&req, sizeof(req));

			// As bolsas são estado do personagem: com e sem.
			if (r.Range(0, 3) == 0)
				mob.Carry[60].sIndex = 3467;
			if (r.Range(0, 3) == 0)
				mob.Carry[61].sIndex = 3467;
			h.Int(BASE_CanCarry(mob.Carry, r.Range(0, MAX_CARRY - 1)));

			STRUCT_ITEM cargo[MAX_CARGO]{};
			for (int i = 0; i < MAX_CARGO; ++i)
				cargo[i] = r.Range(0, 2) ? RandomItem(r) : STRUCT_ITEM{};
			int cargo_y = r.Range(0, 13);
			int cargo_x = r.Range(0, 8);
			h.Int(BASE_CanCargo(&it, cargo, cargo_x, cargo_y));

			// Domínio do jogo: cada entrada de MyTrade é um slot do inventário (CanTrade não valida).
			char myTrade[MAX_TRADE];
			for (int i = 0; i < MAX_TRADE; ++i)
				myTrade[i] = (char)r.Range(0, MAX_CARRY - 1);
			STRUCT_ITEM opponent[MAX_TRADE];
			for (int i = 0; i < MAX_TRADE; ++i)
				opponent[i] = RandomItem(r);
			STRUCT_ITEM dest[MAX_CARRY]{};
			h.Int(BASE_CanTrade(dest, mob.Carry, myTrade, opponent));
			h.Bytes(dest, sizeof(dest));

			BASE_SortTradeItem(opponent, r.Range(0, 1) ? EF_GRID : EF_LEVEL);
			h.Bytes(opponent, sizeof(opponent));
		}
	}
	return h.h;
}

uint64_t CaseCombat()
{
	Lcg r(4);
	Hash h;
	std::srand(1234);
	for (const STRUCT_MOB& real : g_data.mobs)
	{
		STRUCT_MOB mob = real;
		const STRUCT_SCORE& def = RandomMob(r).CurrentScore;
		h.Int(BASE_GetSpeed(&mob.CurrentScore));
		h.Int(BASE_GetSkillDamage(mob.CurrentScore.Damage, def.Ac, r.Range(-5, 30)));
		for (int t = 0; t < 128; t += 3)
		{
			h.Int(BASE_GetMobAbility(&mob, (char)t));
			h.Int(BASE_GetMaxAbility(&mob, (char)t));
		}
		unsigned short sp = (unsigned short)r.Range(0, 2000);
		unsigned short cp = (unsigned short)r.Range(0, 2000);
		char dc = 0;
		h.Int(BASE_GetDoubleCritical(&mob, r.Range(0, 1) ? &sp : nullptr, &cp, &dc));
		h.Int(sp);
		h.Int(cp);
		h.Int(dc);
	}
	// Cada skill da tabela, com o atacante sorteado entre os mobs reais.
	for (int skill = 0; skill < MAX_SPELL_LIST; ++skill)
	{
		for (int k = 0; k < 4; ++k)
		{
			STRUCT_MOB mob = RandomMob(r);
			int ms_b = r.Range(0, 255);
			int ms_a = r.Range(0, 100);
			h.Int(BASE_GetManaSpent(skill, ms_a, ms_b));
			int sd_c = r.Range(0, 40);
			int sd_b = r.Range(0, 3000);
			int sd_a = r.Range(0, 3);
			h.Int(BASE_GetSkillDamage(skill, &mob, sd_a, sd_b, sd_c));
		}
	}
	return h.h;
}

uint64_t CaseWorld()
{
	Lcg r(5);
	Hash h;
	const int lo = kHeightPos + 40;
	const int hi = kHeightPos + kHeightSize - 40;
	for (int n = 0; n < 12000; ++n)
	{
		h.Int(BASE_DefineSkinMeshType(r.Range(-1, 40)));
		int ms_b = r.Range(0, 10);
		int ms_a = r.Range(0, 40);
		h.Float(BASE_GetMountScale(ms_a, ms_b));
		int d_y2 = r.Range(0, 4095);
		int d_x2 = r.Range(0, 4095);
		int d_y1 = r.Range(0, 4095);
		int d_x1 = r.Range(0, 4095);
		h.Int(BASE_GetDistance(d_x1, d_y1, d_x2, d_y2));
		int x1 = r.Range(0, 4095), y1 = r.Range(0, 4095);
		int d_dy = r.Range(-8, 8);
		int d_dx = r.Range(-8, 8);
		h.Int(BASE_GetDistance(x1, y1, x1 + d_dx, y1 + d_dy));
		int v_y = r.Range(0, 4095);
		int v_x = r.Range(0, 4095);
		h.Int(BASE_GetVillage(v_x, v_y));
		int a_y = r.Range(-10, 4200);
		int a_x = r.Range(-10, 4200);
		h.Int(BASE_GetAttribute(a_x, a_y));
		// Domínio: GetAttr não valida e coordenadas negativas leem fora de g_pAttribute.
		int at_y = r.Range(0, 8191);
		int at_x = r.Range(0, 8191);
		h.Int(BASE_GetAttr(at_x, at_y));
		int lz_y = r.Range(0, 4095);
		int lz_x = r.Range(0, 4095);
		h.Int(BASE_IsInLowZone(lz_x, lz_y));

		int sx = r.Range(lo, hi), sy = r.Range(lo, hi);
		int tx = sx + r.Range(-30, 30), ty = sy + r.Range(-30, 30);
		char route[24];
		int rtx = tx, rty = ty;
		int rt_b = r.Range(1, 30);
		int rt_a = r.Range(0, 30);
		h.Int(BASE_GetRoute(sx, sy, &rtx, &rty, route, rt_a, g_height.data(), rt_b));
		h.Bytes(route, sizeof(route));
		h.Int(rtx);
		h.Int(rty);

		int htx = tx, hty = ty;
		BASE_GetHitPosition(sx, sy, &htx, &hty, g_height.data(), r.Range(1, 30));
		h.Int(htx);
		h.Int(hty);
		htx = tx;
		hty = ty;
		BASE_GetHitPosition2(sx, sy, &htx, &hty, g_height.data(), r.Range(1, 30));
		h.Int(htx);
		h.Int(hty);

		char bits[16]{};
		BASE_SetBit(bits, r.Range(0, 127));
		BASE_SetBit(bits, r.Range(0, 127));
		h.Bytes(bits, sizeof(bits));
	}

	std::vector<char> height = g_height;
	for (int n = 0; n < 3000; ++n)
	{
		int u_g = r.Range(-20, 60);
		int u_f = r.Range(0, 3);
		int u_e = r.Range(kHeightPos - 4, kHeightPos + kHeightSize + 4);
		int u_d = r.Range(kHeightPos - 4, kHeightPos + kHeightSize + 4);
		int u_c = r.Range(0, 3);
		int u_b = r.Range(0, 3);
		int u_a = r.Range(-1, 10);
		h.Int(BASE_UpdateItem2(u_a, u_b, u_c, u_d, u_e, height.data(), u_f, u_g));
	}
	h.Bytes(height.data(), height.size());
	return h.h;
}

uint64_t CaseStrings()
{
	Lcg r(6);
	Hash h;
	static const char alphabet[] = "abcqwezAZ09-_ !\xb0\xc1";
	for (int n = 0; n < 12000; ++n)
	{
		char s[64]{};
		int len = r.Range(0, 20);
		for (int i = 0; i < len; ++i)
			s[i] = alphabet[r.Range(0, (int)sizeof(alphabet) - 2)];
		h.Int(BASE_GetSum(s, len));
		h.Int(BASE_GetSum2(s, len));
		h.Int(BASE_CheckValidString(s));
		h.Int(BASE_CheckChatValid(s));

		char u[64];
		std::memcpy(u, s, sizeof(u));
		BASE_UnderBarToSpace(u);
		h.Bytes(u, sizeof(u));

		// TransCurse usa CharNext/CharPrev: só ASCII, para não depender da página de código.
		char c[128]{};
		int clen = r.Range(0, 30);
		static const char ascii[] = "abcqwez xyz";
		for (int i = 0; i < clen; ++i)
			c[i] = ascii[r.Range(0, (int)sizeof(ascii) - 2)];
		h.Int(BASE_TransCurse(c) == c);
		h.Bytes(c, sizeof(c));
	}
	return h.h;
}

/// @brief Entradas fora do domínio do jogo que antes liam ou gravavam fora de uma tabela.
/// @details Conferidas com valores exatos (definidos pela correção), não por hash. Ver a seção
/// "Corrigidos" de docs/BUGS_LATENTES.md.
int CheckOutOfDomainInputs()
{
	int failures = 0;
	auto check = [&](bool ok, const char* what) {
		if (!ok)
		{
			std::printf("FALHA fora do dominio: %s\n", what);
			++failures;
		}
	};

	// sIndex == MAX_ITEMLIST: a guarda era `> MAX_ITEMLIST` e lia g_pItemList[MAX_ITEMLIST].
	STRUCT_ITEM last{};
	last.sIndex = MAX_ITEMLIST;
	last.stEffect[0].cEffect = EF_DAMAGE;
	last.stEffect[0].cValue = 50;
	for (int t = 0; t < 128; ++t)
	{
		if (BASE_GetItemAbility(&last, (char)t) || BASE_GetStaticItemAbility(&last, (char)t) ||
			BASE_GetBonusItemAbility(&last, (char)t) || BASE_GetBonusItemAbilityNosanc(&last, (char)t))
		{
			check(false, "habilidade de item com sIndex == MAX_ITEMLIST");
			break;
		}
	}

	// Coordenada negativa: o resto da divisão ficava negativo.
	check(BASE_GetAttr(-4, 100) == 0, "BASE_GetAttr(-4, 100)");
	check(BASE_GetAttr(100, -4) == 0, "BASE_GetAttr(100, -4)");
	check(BASE_GetAttr(100, 100) == g_pAttribute[25][25], "BASE_GetAttr(100, 100)");

	// MyTrade com -1 (slot vazio): antes limpava Dest[255], fora do inventário.
	STRUCT_ITEM carry[MAX_CARRY]{};
	for (int i = 0; i < MAX_CARRY; ++i)
		carry[i].sIndex = (short)(i < 30 ? 1 + i : 0);
	char myTrade[MAX_TRADE];
	std::memset(myTrade, -1, sizeof(myTrade));
	myTrade[0] = 3;
	STRUCT_ITEM opponent[MAX_TRADE]{};
	STRUCT_ITEM dest[MAX_CARRY]{};
	check(BASE_CanTrade(dest, carry, myTrade, opponent) == 1, "BASE_CanTrade com -1");
	check(dest[3].sIndex == 0 && dest[4].sIndex == 5 && dest[0].sIndex == 1, "BASE_CanTrade limpa só os slots marcados");

	// EF_GRID fora de 0..7 num item do baú: vale como item de uma célula (o resultado de
	// BASE_CanCargo do cliente é sempre 1; o que se confere aqui é não ler além de g_pItemGrid).
	STRUCT_ITEMLIST saved = g_pItemList[2];
	g_pItemList[2].stEffect[0].sEffect = EF_GRID;
	g_pItemList[2].stEffect[0].sValue = 200;
	STRUCT_ITEM cargo[MAX_CARGO]{};
	cargo[9].sIndex = 2;
	check(BASE_CanCargo(&cargo[9], cargo, 0, 0) == 1, "BASE_CanCargo com EF_GRID 200");
	g_pItemList[2] = saved;

	return failures;
}

/// @brief Página de status dos canais (serv00.htm do DBSrv) lida por BASE_ParseUserCount.
/// @details O sscanf_s anterior usava "%d\\n" (barra invertida literal no formato) e só lia o
/// primeiro número. A linha k é a contagem do canal k + 1, depois vêm semana e dia do castelo.
int CheckUserCountPage()
{
	int failures = 0;
	auto check = [&](bool ok, const char* what) {
		if (!ok)
		{
			std::printf("FALHA pagina de status: %s\n", what);
			++failures;
		}
	};

	int count[MAX_SERVERNUMBER];
	int week = 0;
	int day = 0;

	const char* page = "12\n-1\n7\n-1\n-1\n-1\n-1\n-1\n-1\n3\n";
	check(BASE_ParseUserCount(page, count, MAX_SERVERNUMBER, &week, &day) == MAX_SERVER, "conta os dez canais");
	check(count[0] == -1, "posição 0 sem canal");
	check(count[1] == 12 && count[2] == -1 && count[3] == 7 && count[10] == 3, "canal k + 1 na linha k");
	check(week == -1 && day == -1, "sem semana e dia");

	const char* full = "1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\n10\r\n4\r\n2\r\n";
	check(BASE_ParseUserCount(full, count, MAX_SERVERNUMBER, &week, &day) == MAX_SERVER + 2, "doze números com CRLF");
	check(count[1] == 1 && count[10] == 10 && week == 4 && day == 2, "semana e dia depois dos canais");

	check(BASE_ParseUserCount("2\n", count, MAX_SERVERNUMBER, nullptr, nullptr) == 1, "página curta");
	check(count[1] == 2 && count[2] == -1 && count[10] == -1, "o que falta fica -1");

	check(BASE_ParseUserCount("", count, MAX_SERVERNUMBER, &week, &day) == 0, "página vazia");
	check(BASE_ParseUserCount("<html>", count, MAX_SERVERNUMBER, &week, &day) == 0 && count[1] == -1, "página de erro HTTP");
	check(BASE_ParseUserCount(nullptr, count, MAX_SERVERNUMBER, nullptr, nullptr) == 0, "sem página");

	return failures;
}

/// @brief Leitores de itemhelp.dat / Mixhelp.dat (8 dígitos AARRGGBB, bounds) e coordenadas de itemicon%02d.wyt.
int CheckItemHelpAndIcon()
{
	int failures = 0;
	auto check = [&](bool ok, const char* what) {
		if (!ok)
		{
			std::printf("FALHA itemhelp/icone: %s\n", what);
			++failures;
		}
	};

	unsigned int col = 0;
	char helpText[128]{};
	check(ParseItemHelpLine("FFFFFFFF Cura 50 de HP\r\n", &col, helpText, sizeof(helpText)) &&
		col == 0xFFFFFFFFu && std::strcmp(helpText, "Cura 50 de HP") == 0, "linha 8-hex branca");
	check(ParseItemHelpLine("FFFF0000 Atalho: Tecla Q.\n", &col, helpText, sizeof(helpText)) &&
		col == 0xFFFF0000u && std::strcmp(helpText, "Atalho: Tecla Q.") == 0, "linha 8-hex vermelha");
	check(ParseItemHelpLine("CC00CCFF Arenas\r\n", &col, helpText, sizeof(helpText)) &&
		col == 0xCC00CCFFu && std::strcmp(helpText, "Arenas") == 0, "linha 8-hex preserva alfa e azul");
	check(ParseItemHelpLine("FFAA00 Texto\r\n", &col, helpText, sizeof(helpText)) &&
		col == 0xFFFFAA00u && std::strcmp(helpText, "Texto") == 0, "linha 6-hex legada");

	if (FILE* fp = std::tmpfile())
	{
		std::fputs(
			"10034 2\n"
			"CC00CCFF Fora do limite\n"
			"FFFFFFFF L2\n"
			"FFFFFFFF L3\n"
			"FFFFFFFF L4\n"
			"FFFFFFFF L5\n"
			"FFFFFFFF L6\n"
			"FFFFFFFF L7\n"
			"FFFFFFFF L8\n"
			"FFFFFFFF L9\n"
			"400 \r\n"
			"FFFFFFFF Cura 50 de HP\r\n"
			"FFFF0000 Atalho\r\n"
			"FFFFFFFF \r\n"
			"FFFFFFFF \r\n"
			"FFFFFFFF \r\n"
			"FFFFFFFF \r\n"
			"FFFFFFFF \r\n"
			"FFFFFFFF \r\n"
			"FFFFFFFF \r\n",
			fp);
		std::rewind(fp);
		std::vector<STRUCT_ITEMHELP> table(6500);
		check(ReadItemHelpStream(fp, table.data(), 6500) == 2, "ReadItemHelpStream le dois blocos");
		check(table[400].Color[0] == 0xFFFFFFFFu && std::strcmp(table[400].Help[0], "Cura 50 de HP") == 0,
			"ReadItemHelpStream nao desalinha apos indice >= 6500");
		check(table[400].Color[1] == 0xFFFF0000u && std::strcmp(table[400].Help[1], "Atalho") == 0,
			"ReadItemHelpStream segunda linha");
		std::fclose(fp);
	}
	else
	{
		check(false, "tmpfile para itemhelp");
	}

	if (FILE* fp = std::tmpfile())
	{
		std::fputs(
			"Comb_II 10000 72\n"
			"FFFFFFFF Desc 1\n"
			"FFFF0000 Aviso\n"
			"FFFFFFFF \n"
			"FFFFFFFF \n"
			"FFFFFFFF \n"
			"FFFFFFFF \n"
			"FFFFFFFF \n"
			"FFFFFFFF \n"
			"FFFFFFFF \n",
			fp);
		std::rewind(fp);
		std::vector<STRUCT_MIXHELP> mixTable(11500);
		check(ReadMixHelpStream(fp, mixTable.data(), 11500) == 1, "ReadMixHelpStream le bloco");
		check(mixTable[10000].Icon == 72 && std::strcmp(mixTable[10000].Name, "Comb_II") == 0,
			"ReadMixHelpStream nome e icone");
		check(mixTable[10000].Color[1] == 0xFFFF0000u && std::strcmp(mixTable[10000].Help[1], "Aviso") == 0,
			"ReadMixHelpStream cor hex");
		std::fclose(fp);
	}
	else
	{
		check(false, "tmpfile para Mixhelp");
	}

	int sheet = 0, sx = 0, sy = 0, sz = 0;
	check(!GetItemIconSheetCoord(-1, 1000, &sheet, &sx, &sy, &sz), "icone 0 (indice -1) recusado");
	check(GetItemIconSheetCoord(0, 1000, &sheet, &sx, &sy, &sz) && sheet == 1 && sx == 0 && sy == 0 && sz == 100,
		"icone 1 em folha 1000x1000");
	check(GetItemIconSheetCoord(143, 1000, &sheet, &sx, &sy, &sz) && sheet == 2 && sx == 300 && sy == 400 && sz == 100,
		"icone 144 em folha 2");
	check(GetItemIconSheetCoord(1347, 1000, &sheet, &sx, &sy, &sz) && sheet == 14 && sx == 700 && sy == 400 && sz == 100,
		"icone 1348 em folha 14");
	check(GetItemIconSheetCoord(9016, 1000, &sheet, &sx, &sy, &sz) && sheet == 91 && sx == 600 && sy == 100 && sz == 100,
		"icone 9017 em folha 91");
	check(GetItemIconSheetCoord(11, 350, &sheet, &sx, &sy, &sz) && sheet == 1 && sx == 35 && sy == 35 && sz == 35,
		"icone legado 35x35");

	return failures;
}

int CheckChatWrap()
{
	int failures = 0;
	auto check = [&](bool cond, const char* msg) {
		if (!cond)
		{
			std::printf("FALHA wrap: %s\n", msg);
			++failures;
		}
	};

	char lines[4][128]{};
	check(BASE_WrapChatText("", 42, lines, 4) == 0, "string vazia");
	check(BASE_WrapChatText(nullptr, 42, lines, 4) == 0, "nullptr");

	check(BASE_WrapChatText("Oi", 42, lines, 4) == 1 && std::strcmp(lines[0], "Oi") == 0, "mensagem curta");

	const char exact42[] = "123456789012345678901234567890123456789012";
	check(BASE_WrapChatText(exact42, 42, lines, 4) == 1 && std::strcmp(lines[0], exact42) == 0, "exatos 42 bytes");

	const char multi[] = "[Noskan]> Esta mensagem longa deve quebrar no espaco certinho";
	int n = BASE_WrapChatText(multi, 42, lines, 4);
	check(n == 2, "quebra em espaco produz 2 linhas");
	check(std::strlen(lines[0]) <= 42 && std::strlen(lines[1]) <= 42, "linhas cabem no limite 42");
	std::string rejoined = std::string(lines[0]) + " " + std::string(lines[1]);
	check(rejoined == multi, "conteudo preservado na quebra por espaco");

	const char unbroken[] = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBCCCCCC";
	n = BASE_WrapChatText(unbroken, 42, lines, 4);
	check(n == 3 && std::strlen(lines[0]) == 42 && std::strlen(lines[1]) == 42 && std::strlen(lines[2]) == 6,
		"string sem espaco 90 bytes divide 42+42+6");
	check(std::string(lines[0]) + lines[1] + lines[2] == unbroken, "conteudo sem espaco preservado");

	// Bytes CP1252 acentuados (>= 0x80) atravessando os indices 41/42 nao podem ser corrompidos
	const char ptbr[] = "1234567890123456789012345678901234567890\xe1\xe3\xe7\xe9\xf3\xfa";
	n = BASE_WrapChatText(ptbr, 42, lines, 4);
	check(n == 2 && std::strlen(lines[0]) == 42 && std::strlen(lines[1]) == 4, "CP1252 acentuado corta em 42+4");
	check(std::string(lines[0]) + lines[1] == ptbr, "CP1252 acentuado preservado byte a byte");

	check(BASE_WrapChatText(unbroken, 10, lines, 2) == 2, "respeita limite nMaxLines");

	return failures;
}

int CheckQuestStackParity()
{
	int failures = 0;
	auto check = [&](bool cond, const char* msg)
	{
		if (!cond)
		{
			std::fprintf(stderr, "CheckQuestStackParity FALHOU: %s\n", msg);
			++failures;
		}
	};

	for (short id = 4038; id <= 4042; ++id)
		check(BASE_IsQuestStackItem(id) == TRUE, "4038..4042 stackavel no cliente");
	for (short id = 4117; id <= 4122; ++id)
		check(BASE_IsQuestStackItem(id) == TRUE, "4117..4122 stackavel no cliente");
	check(BASE_IsQuestStackItem(4127) == TRUE, "4127 stackavel no cliente");
	check(BASE_IsQuestStackItem(4080) == FALSE, "4080 nao stackavel");
	check(BASE_IsQuestStackItem(4081) == FALSE, "4081 nao stackavel");
	check(BASE_IsQuestStackItem(413) == FALSE, "413 nao eh quest stack");

	return failures;
}

struct Case
{
	const char* name;
	uint64_t (*fn)();
};

const Case kCases[] = {
	{ "ItemAbility", CaseItemAbility },
	{ "ItemSancAndColor", CaseItemSancAndColor },
	{ "EquipCarryTrade", CaseEquipCarryTrade },
	{ "Combat", CaseCombat },
	{ "World", CaseWorld },
	{ "Strings", CaseStrings },
};

/// Valores gerados com o código de 2026-11-29 e os dados do data/MANIFEST da mesma data (WYD
/// Global 750), em ponto flutuante SSE2 (padrão do MSVC Win32; o mingw usa `-msse2 -mfpmath=sse`).
/// Regravados quando as tabelas sintéticas deram lugar aos dados reais; antes, os valores eram os
/// da tag `pre-modularization`.
const struct
{
	const char* name;
	uint64_t hash;
} kExpected[] = {
	{ "ItemAbility", 0xe2307c7f33aaee6eull },
	{ "ItemSancAndColor", 0x720eb78ba916d592ull },
	{ "EquipCarryTrade", 0x37b87041bab251ffull },
	{ "Combat", 0xe225d601d0dff549ull },
	{ "World", 0xb008c8beae61cbc6ull },
	{ "Strings", 0x7215a73b45e7c280ull },
};

} // namespace

/// @brief O BASE_ReadMixList lê o Mixlist.bin da camada (o do Global com as receitas do TMSrv) com
///        os deslocamentos medidos no arquivo do Global (os de tests/scenario/sw_combine.cpp),
///        receita a receita e grade a grade, e recusa um arquivo de outro tamanho (o formato de 100
///        receitas que a estrutura reconstruída esperava).
int CheckMixList(const std::filesystem::path& file)
{
	int failures = 0;
	auto fail = [&](const char* what, int i)
	{
		std::printf("FALHA mixlist: %s (registro %d)\n", what, i);
		++failures;
	};
	std::ifstream in(file, std::ios::binary);
	const std::string b((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
	auto i32 = [&](size_t o) { int32_t v; std::memcpy(&v, b.data() + o, 4); return (int)v; };
	auto u16 = [&](size_t o) { uint16_t v; std::memcpy(&v, b.data() + o, 2); return v; };
	static STRUCT_RESULT_ITEMLIST res[MAX_MIX_RESULT];
	static STRUCT_NEED_ITEMLIST need[MAX_MIX_NEED];
	if (b.size() != sizeof res + sizeof need || !BASE_ReadMixList(file.string().c_str(), res, need))
	{
		fail("o arquivo não tem o tamanho do formato do Global ou o BASE_ReadMixList o recusou", -1);
		return failures;
	}
	int recipes = 0, grids = 0;
	for (int i = 0; i < MAX_MIX_RESULT; ++i)
	{
		const size_t o = (size_t)i * 2664;
		const STRUCT_RESULT_ITEMLIST& r = res[i];
		recipes += r.sMSG != 0;
		if (r.dIndex != i32(o) || (int)r.dNPCHead != i32(o + 4) || r.pxy.X != i32(o + 8) || r.pxy.Y != i32(o + 12))
			fail("posição, cabeça ou coordenadas da receita", i);
		if ((uint16_t)r.stItemInfor.sIndex != u16(o + 16))
			fail("resultado", i);
		if (r.sMSG != u16(o + 34))
			fail("tipo de mensagem", i);
		for (int k = 0; k < 8; ++k)
			if (r.dNeedItemList[k].Access != i32(o + 36 + 8 * k) || r.dNeedItemList[k].dINDEX != i32(o + 40 + 8 * k))
				fail("ingrediente", i);
		if ((int)r.dCost != i32(o + 100))
			fail("custo", i);
	}
	for (int i = 0; i < MAX_MIX_NEED; ++i)
	{
		const size_t o = sizeof res + (size_t)i * 64;
		const STRUCT_NEED_ITEMLIST& g = need[i];
		grids += g.stGridItem.sIndex != 0 || g.dListIndexArry[0] != 0;
		if (g.Textnum != i32(o + 4) || (int)g.dVolume != i32(o + 8))
			fail("texto ou quantidade da grade", i);
		if (std::memcmp(&g.stGridItem, b.data() + o + 12, sizeof(STRUCT_ITEM)) != 0)
			fail("item da grade", i);
		for (int k = 0; k < 6; ++k)
			if ((int)g.dListIndexArry[k] != i32(o + 24 + 4 * k))
				fail("faixas de índice da grade", i);
		if ((int)g.stOption.dClass[0] != i32(o + 48) || (int)g.stOption.dPOS[1] != i32(o + 60))
			fail("condições da grade", i);
	}
	if (!recipes || !grids)
		fail("nenhuma receita ou nenhuma grade", -1);

	const std::filesystem::path shortFile = std::filesystem::temp_directory_path() / "derust_mixlist_100.bin";
	{
		std::ofstream out(shortFile, std::ios::binary);
		out.write(b.data(), 100 * 2656 + 100 * 64);
	}
	if (BASE_ReadMixList(shortFile.string().c_str(), res, need) || res[1].dNPCHead || need[1].dVolume)
		fail("o arquivo de 100 receitas não foi recusado com as tabelas zeradas", -1);
	std::filesystem::remove(shortFile);
	std::printf("mixlist: %d receitas e %d grades conferidas\n", recipes, grids);
	return failures;
}

int main(int argc, char** argv)
{
	const bool print = argc > 4 && std::strcmp(argv[4], "--print") == 0;
	if (argc < 4 || (argc > 4 && !print))
	{
		std::printf("uso: %s <camada> <data/global> <árvore do servidor> [--print]\n", argv[0]);
		return 2;
	}
	if (!Load(argv[1], argv[2], argv[3]))
		return 1;
	std::printf("tmproject_characterization_tests: %d itens, %d mobs\n", (int)g_data.items.size(), (int)g_data.mobs.size());
	ResetTables();
	int failures = print ? 0 : CheckOutOfDomainInputs() + CheckUserCountPage() + CheckItemHelpAndIcon() + CheckChatWrap() + CheckQuestStackParity()
		+ CheckMixList(std::filesystem::path(argv[1]) / "Mixlist.bin");
	for (size_t i = 0; i < sizeof(kCases) / sizeof(kCases[0]); ++i)
	{
		ResetTables();
		uint64_t got = kCases[i].fn();
		if (print)
		{
			std::printf("\t{ \"%s\", 0x%016llxull },\n", kCases[i].name, (unsigned long long)got);
			continue;
		}
		if (got != kExpected[i].hash)
		{
			std::printf("FALHA %s: hash 0x%016llx, esperado 0x%016llx\n", kCases[i].name, (unsigned long long)got,
				(unsigned long long)kExpected[i].hash);
			++failures;
		}
	}
	if (print)
		return 0;
	if (failures)
	{
		std::printf("tmproject_characterization_tests: %d caso(s) divergente(s).\n", failures);
		return 1;
	}
	std::printf("tmproject_characterization_tests: %zu casos conferem com a referencia.\n",
		sizeof(kCases) / sizeof(kCases[0]));
	return 0;
}
