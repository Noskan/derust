#include "core/pch.h"
#include "ui/ComposeHub.h"
#include "ui/MmoStyle.h"

#include "common/Basedef.h"
#include "common/ItemEffect.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "entities/TMHuman.h"
#include "protocol/Opcodes.h"
#include "scene/ObjectManager.h"
#include "scene/TMFieldScene.h"

#include <imgui.h>

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace
{
	constexpr char kEfPos = 17;
	constexpr char kEfItemLevel = 87;
	constexpr char kEfMobType = 112;
	constexpr char kEfItemType = 113;

	const ImVec4 kColGold(0.94f, 0.78f, 0.40f, 1.0f);
	const ImVec4 kColMuted(0.62f, 0.66f, 0.74f, 1.0f);
	const ImVec4 kColOk(0.42f, 0.88f, 0.56f, 1.0f);
	const ImVec4 kColErr(0.96f, 0.48f, 0.44f, 1.0f);
	const ImVec4 kColAmber(0.98f, 0.74f, 0.32f, 1.0f);
	const ImVec4 kColInfo(0.64f, 0.84f, 1.00f, 1.0f);
	const ImVec4 kColEpic(0.86f, 0.60f, 0.98f, 1.0f);

	struct SoulOption
	{
		const char* label;
		const char* desc;
		int16_t jewels[3];
	};

	// Ordem idêntica a `resolve_ehre_soul` em services/tmsrv-core/src/systems/combine_ehre.rs.
	constexpr SoulOption kSoulOptions[10] = {
		{ "FOR + CON", "Força e Constituição (3× Diamante)", { 2441, 2441, 2441 } },
		{ "INT + CON", "Inteligência e Constituição (3× Esmeralda)", { 2442, 2442, 2442 } },
		{ "DES + CON", "Destreza e Constituição (3× Coral)", { 2443, 2443, 2443 } },
		{ "FOR + DES", "Força e Destreza (3× Garnet)", { 2444, 2444, 2444 } },
		{ "INT + DES", "Inteligência e Destreza (Diamante + Esmeralda + Coral)", { 2441, 2442, 2443 } },
		{ "CON + DES", "Constituição e Destreza (Diamante + Coral + Garnet)", { 2441, 2443, 2444 } },
		{ "FOR (Puro)", "Bônus focado em Força (Esmeralda + Coral + Garnet)", { 2442, 2443, 2444 } },
		{ "INT (Puro)", "Bônus focado em Inteligência (Esmeralda + Diamante + Coral)", { 2442, 2441, 2443 } },
		{ "CON (Puro)", "Bônus focado em Constituição (Coral + Esmeralda + Garnet)", { 2443, 2442, 2444 } },
		{ "DES (Puro)", "Bônus focado em Destreza (Garnet + Diamante + Coral)", { 2444, 2441, 2443 } },
	};

	enum class SlotKind : int
	{
		ExactItem = 0,       // item.sIndex == itemId (opcionalmente minAmount / minSanc / maxSanc)
		ExactPair,           // item.sIndex == itemId || item.sIndex == itemId2
		ExactTriple,         // itemId / itemId2 / itemId3
		RangeItem,           // itemId <= sIndex <= itemId2
		AnctBase,            // Slot 0 Compositor: unique 41..49, extra > 0, mobtype != 3
		AnctBonusItem,       // Slots 2..5 Compositor (opcionais): pos != 0, itemlevel >= slot0, sanc 7..9
		AylinBase0,          // Slot 0 Aylin: equipável (pos 2|4|8|16|32|64|128|192), sanc >= 9
		AylinBase1,          // Slot 1 Aylin: mesmo sIndex do slot 0, sanc >= 9
		AylinJewel,          // Slots 3..6 Aylin: joia da grade do slot 0 (ou 4 iguais)
		AgathaArch0,         // Slot 0 Agatha: EF_MOBTYPE == 1 (Arch), sanc >= 9
		AgathaMortal1,       // Slot 1 Agatha: EF_ITEMTYPE == 0 || 2, EF_ITEMLEVEL >= 4, mesmo pos do slot 0, sanc >= 9
		TinyArchWeapon0,     // Slot 0 Tiny: EF_MOBTYPE == 1, EF_ITEMLEVEL == 6, arma ((pos & 0x3F)==0 && pos!=0), sanc >= 9
		TinyMortalWeapon1,   // Slot 1 Tiny: unique/10>=4, EF_ITEMLEVEL==6, mesmo pos e unique (ou 45/48), sanc >= 9
		TinySacrifice2,      // Slot 2 Tiny: qualquer equip (pos != 0), sanc >= 9
		EhreSanc9NonBlessed, // Slot 2 Ehre (PO x10): sanc >= 9 && sIndex != 3338
		EhreSoulJewel,       // Slots 0..2 Ehre (Soul): usa kSoulOptions[selectedSoul].jewels[slotIdx]
		OdinSealed0,         // Slot 0 Odin (Celestial): sanc >= 9 (se slot 1 preenchido, sIndex == slot1.extra)
		OdinArch15,          // Slot 1 Odin (Celestial): sanc == 15 && extra > 0 (se slot 0 preenchido, extra == slot0.sIndex)
		OdinFuel,            // Slots 0..1 Odin (+12..+15): Pacote 10 PL (413 x10) OU Emblema Proteção (4043)
		OdinTarget11to14,    // Slot 2 Odin (+12..+15): pos em 2|4|8|16|32|64|128|192, sanc 11..14, mobtype != 3
		OdinCatalyst,        // Slots 3..6 Odin (+12..+15): Pedra Secreta (5334..5337) ou Ref. Abençoada (3338)
		ExtracaoArmor,       // Slot 0 Extração (0x2D4): armadura Mortal (pos 2|4|8|16|32, mobtype==0, itemlevel<5, sanc>=9)
	};

	struct SlotSpec
	{
		const char* label;
		SlotKind kind;
		int16_t itemId = 0;
		int16_t itemId2 = 0;
		int16_t itemId3 = 0;
		int minSanc = 0;
		int maxSanc = 99;
		int minAmount = 0;
		bool optional = false;
	};

	enum class RecipeId : int
	{
		CompositorAnct = 0,
		AylinPlus10,
		AgathaTransfer,
		TinyTransfer,
		ShanySpiritF,
		LindyLv355,
		LindyLv370,
		EhreOriPack,
		EhreMysteryStone,
		EhreSpiritF,
		EhreAmunra,
		EhreBlessedRef,
		EhreMountCostume,
		EhreRemoveCostume,
		EhreSoul,
		OdinCelestialItem,
		OdinSanc12to15,
		OdinClueOfRunes,
		OdinUnlockLv40,
		OdinFuryStone,
		OdinSecretWater,
		OdinSecretEarth,
		OdinSecretSun,
		OdinSecretWind,
		OdinCrystalSeed,
		OdinCelestialCape,
		AlqDilpunch,
		AlqMoonlight,
		AlqEagleEye,
		AlqRecovery,
		AlqBlood,
		AlqShield,
		AlqPower,
		AlqJewelBag,
		AlqPoint,
		AlqMana,
		AlqExtracao,
	};

	struct RecipeDef
	{
		RecipeId id;
		ComposeNpc npc;
		uint16_t opcode;
		const char* title;
		const char* category;
		const char* summary;
		const char* riskNote;
		int64_t goldCost;
		int64_t expCost;
		bool highRisk;
		bool allowStacked4127;
		int slotCount;
		SlotSpec slots[8];
	};

	// Helpers de leitura do ItemList e inventário (espelhando TMSrv 1:1).
	std::string ItemNameUtf8(int16_t itemIndex)
	{
		if (itemIndex <= 0 || itemIndex >= MAX_ITEMLIST)
		{
			char tmp[32];
			std::snprintf(tmp, sizeof(tmp), "Item #%d", static_cast<int>(itemIndex));
			return tmp;
		}
		const char* raw = g_pItemList[itemIndex].Name;
		if (!raw || raw[0] == '\0')
		{
			char tmp[32];
			std::snprintf(tmp, sizeof(tmp), "Item #%d", static_cast<int>(itemIndex));
			return tmp;
		}
		std::string out;
		out.reserve(64);
		for (int i = 0; i < 64 && raw[i] != '\0'; ++i)
		{
			const unsigned char c = static_cast<unsigned char>(raw[i]);
			if (c == '_')
				out.push_back(' ');
			else if (c < 0x80)
				out.push_back(static_cast<char>(c));
			else
			{
				out.push_back(static_cast<char>(0xC0 | (c >> 6)));
				out.push_back(static_cast<char>(0x80 | (c & 0x3F)));
			}
		}
		return out;
	}

	std::string FormatGoldDots(int64_t value)
	{
		const bool neg = value < 0;
		const unsigned long long absVal = static_cast<unsigned long long>(neg ? -value : value);
		char raw[32];
		std::snprintf(raw, sizeof(raw), "%llu", absVal);
		const size_t len = std::strlen(raw);
		std::string out;
		if (neg)
			out.push_back('-');
		for (size_t i = 0; i < len; ++i)
		{
			if (i > 0 && ((len - i) % 3) == 0)
				out.push_back('.');
			out.push_back(raw[i]);
		}
		return out;
	}

	bool IsCarrySlotUsable(const STRUCT_ITEM* carry, int slot)
	{
		if (!carry || slot < 0 || slot >= MAX_VISIBLE_CARRY)
			return false;
		if (slot < 30)
			return true;
		if (slot < 45)
			return carry[60].sIndex == 3467;
		return carry[61].sIndex == 3467;
	}

	int GetItemSancSafe(const STRUCT_ITEM& it)
	{
		STRUCT_ITEM copy = it;
		return BASE_GetItemSanc(&copy);
	}

	int GetItemAmountSafe(const STRUCT_ITEM& it)
	{
		STRUCT_ITEM copy = it;
		const int amt = BASE_GetItemAmount(&copy);
		return amt > 0 ? amt : 1;
	}

	int GetItemAbilitySafe(const STRUCT_ITEM& it, char ef)
	{
		STRUCT_ITEM copy = it;
		return BASE_GetItemAbility(&copy, ef);
	}

	int GetItemAbilityNosancSafe(const STRUCT_ITEM& it, char ef)
	{
		STRUCT_ITEM copy = it;
		return BASE_GetItemAbilityNosanc(&copy, ef);
	}

	bool IsValidEquipPosForUpgrade(int pos)
	{
		return pos == 2 || pos == 4 || pos == 8 || pos == 16 || pos == 32 || pos == 64 || pos == 128 || pos == 192;
	}

	int16_t ExpectedAylinJewelForGrade(int grade)
	{
		switch (grade)
		{
		case 5: return 2441; // Diamante
		case 6: return 2442; // Esmeralda
		case 7: return 2443; // Coral
		case 8: return 2444; // Garnet
		default: return 0;
		}
	}

	const char* JewelName(int16_t id)
	{
		switch (id)
		{
		case 2441: return "Diamante (2441)";
		case 2442: return "Esmeralda (2442)";
		case 2443: return "Coral (2443)";
		case 2444: return "Garnet (2444)";
		default: return "Joia";
		}
	}

	std::string FormatEffectSummary(const STRUCT_ITEM& it)
	{
		std::string out;
		auto append = [&](const char* label, int val, const char* suffix = "") {
			if (val <= 0) return;
			if (!out.empty()) out += " ";
			char buf[40];
			std::snprintf(buf, sizeof(buf), "%s+%d%s", label, val, suffix);
			out += buf;
		};
		for (int i = 0; i < 3; ++i)
		{
			const int ef = static_cast<unsigned char>(it.stEffect[i].cEffect);
			const int val = static_cast<unsigned char>(it.stEffect[i].cValue);
			if (ef == 0 || ef == EF_SANC || ef == EF_AMOUNT || (ef >= 116 && ef <= 125))
				continue;
			switch (ef)
			{
			case EF_DAMAGE: case EF_DAMAGEADD: case EF_DAMAGE2: append("DN", val); break;
			case EF_MAGIC: case EF_MAGICADD: append("MG", val, "%"); break;
			case EF_CRITICAL: case EF_CRITICAL2: append("Crit", val, "%"); break;
			case EF_AC: case EF_ACADD: case EF_ACADD2: append("Def", val); break;
			case EF_HP: case EF_HPADD: case EF_HPADD2: append("HP", val); break;
			case EF_MP: case EF_MPADD: case EF_MPADD2: append("MP", val); break;
			case EF_ATTSPEED: append("VelAtq", val); break;
			case EF_RUNSPEED: append("VelMov", val); break;
			case EF_RESISTALL: append("Res", val); break;
			default: break;
			}
		}
		return out;
	}

	std::string FormatCarryItemLabel(int carrySlot, const STRUCT_ITEM& it)
	{
		const std::string name = ItemNameUtf8(it.sIndex);
		const int sanc = GetItemSancSafe(it);
		const int amt = GetItemAmountSafe(it);
		const std::string fx = FormatEffectSummary(it);
		char buf[160];
		if (sanc > 0)
			std::snprintf(buf, sizeof(buf), "[Slot %02d] %s +%d", carrySlot + 1, name.c_str(), sanc);
		else if (amt > 1)
			std::snprintf(buf, sizeof(buf), "[Slot %02d] %s (x%d)", carrySlot + 1, name.c_str(), amt);
		else
			std::snprintf(buf, sizeof(buf), "[Slot %02d] %s", carrySlot + 1, name.c_str());
		std::string out(buf);
		if (!fx.empty())
		{
			out += "  [";
			out += fx;
			out += "]";
		}
		return out;
	}

	ImVec4 ColorForSanc(int sanc)
	{
		if (sanc >= 12) return kColEpic;
		if (sanc >= 10) return kColGold;
		if (sanc >= 7) return kColInfo;
		return ImVec4(0.92f, 0.93f, 0.96f, 1.0f);
	}

	// Tabela completa de todas as 36 receitas suportadas pelo TMSrv (espelhando combine/*.rs 1:1).
	const RecipeDef kRecipes[] = {
		// ======================== 1. COMPOSITOR (0x3A6) ========================
		{
			RecipeId::CompositorAnct, ComposeNpc::Compositor, MSG_CombineItem_Opcode,
			"Composição Ancient", "Ancient",
			"Transforma uma arma ou armadura em Ancient (+7) usando uma Joia (Diamante, Esmeralda, Coral ou Garnet). Adicione até 4 itens +7/+8/+9 do mesmo nível ou superior para aumentar a chance.",
			"Na falha, todos os itens colocados são consumidos. No sucesso, o item vira Ancient +7.",
			0, 0, true, false, 6,
			{
				{ "Item Base (Arma/Armadura)", SlotKind::AnctBase, 0, 0, 0, 0, 99, 0, false },
				{ "Joia (Diamante / Esmeralda / Coral / Garnet)", SlotKind::RangeItem, 2441, 2444, 0, 0, 99, 0, false },
				{ "Bônus 1 (+7=+2% · +8=+4% · +9=+10%)", SlotKind::AnctBonusItem, 0, 0, 0, 7, 9, 0, true },
				{ "Bônus 2 (+7=+2% · +8=+4% · +9=+10%)", SlotKind::AnctBonusItem, 0, 0, 0, 7, 9, 0, true },
				{ "Bônus 3 (+7=+2% · +8=+4% · +9=+10%)", SlotKind::AnctBonusItem, 0, 0, 0, 7, 9, 0, true },
				{ "Bônus 4 (+7=+2% · +8=+4% · +9=+10%)", SlotKind::AnctBonusItem, 0, 0, 0, 7, 9, 0, true },
			}
		},

		// ======================== 2. AYLIN (0x3B5) ========================
		{
			RecipeId::AylinPlus10, ComposeNpc::Aylin, MSG_CombineItemAilyn_Opcode,
			"Refinação para +10", "Refinação",
			"Combina 2 itens idênticos +9 com 1 Pedra Sábia e 4 Joias da cor correspondente para refinar para +10. Os adicionais preservados no resultado vêm do Slot 2.",
			"Custo: 50.000.000 Gold. Na falha, os 2 itens +9 são PRESERVADOS (consome Pedra Sábia, 4 joias e Gold).",
			50000000LL, 0, true, false, 7,
			{
				{ "Item Principal (+9)", SlotKind::AylinBase0, 0, 0, 0, 9, 9, 0, false },
				{ "Item Idêntico (+9 — define os adicionais)", SlotKind::AylinBase1, 0, 0, 0, 9, 9, 0, false },
				{ "Pedra Sábia", SlotKind::ExactItem, 1774, 0, 0, 0, 99, 0, false },
				{ "Joia 1 (da grade do item)", SlotKind::AylinJewel, 2441, 2444, 0, 0, 99, 0, false },
				{ "Joia 2 (da grade do item)", SlotKind::AylinJewel, 2441, 2444, 0, 0, 99, 0, false },
				{ "Joia 3 (da grade do item)", SlotKind::AylinJewel, 2441, 2444, 0, 0, 99, 0, false },
				{ "Joia 4 (da grade do item)", SlotKind::AylinJewel, 2441, 2444, 0, 0, 99, 0, false },
			}
		},

		// ======================== 3. AGATHA (0x3BA) ========================
		{
			RecipeId::AgathaTransfer, ComposeNpc::Agatha, MSG_CombineItemAgatha_Opcode,
			"Transferir Adicional (Mortal → Arch)", "Arch",
			"Transfere os adicionais de um equipamento Mortal (Grau D ou E +9) para um item Arch +9 do mesmo tipo/slot usando 4 Pedras da Luz. O item Arch resultante fica +7.",
			"Na falha, o item Arch (Slot 1) e as 4 Pedras da Luz são DESTRUÍDOS; o item Mortal (Slot 2) é preservado.",
			0, 0, true, false, 6,
			{
				{ "Item Arch Destino (+9)", SlotKind::AgathaArch0, 0, 0, 0, 9, 99, 0, false },
				{ "Item Mortal Doador (+9, mesmo slot)", SlotKind::AgathaMortal1, 0, 0, 0, 9, 99, 0, false },
				{ "Pedra da Luz (1/4)", SlotKind::ExactItem, 3140, 0, 0, 0, 99, 0, false },
				{ "Pedra da Luz (2/4)", SlotKind::ExactItem, 3140, 0, 0, 0, 99, 0, false },
				{ "Pedra da Luz (3/4)", SlotKind::ExactItem, 3140, 0, 0, 0, 99, 0, false },
				{ "Pedra da Luz (4/4)", SlotKind::ExactItem, 3140, 0, 0, 0, 99, 0, false },
			}
		},

		// ======================== 4. TINY (0x3C0) ========================
		{
			RecipeId::TinyTransfer, ComposeNpc::Tiny, MSG_CombineItemTiny_Opcode,
			"Transferir Adicional de Arma Arch", "Arch",
			"Transfere os adicionais de uma arma Mortal (Grau E +9) para uma arma Arch (+9) da mesma classe/tipo, sacrificando 1 equipamento +9 adicional. A arma Arch resultante fica +7.",
			"Requer 100.000.000 Gold (cobrado no sucesso). Na falha, a Arma Arch (Slot 1) e o item sacrifício (Slot 3) são DESTRUÍDOS.",
			100000000LL, 0, true, false, 3,
			{
				{ "Arma Arch Destino (+9, Grau E)", SlotKind::TinyArchWeapon0, 0, 0, 0, 9, 99, 0, false },
				{ "Arma Mortal Doadora (+9, mesmo tipo)", SlotKind::TinyMortalWeapon1, 0, 0, 0, 9, 99, 0, false },
				{ "Equipamento Sacrifício (+9)", SlotKind::TinySacrifice2, 0, 0, 0, 9, 99, 0, false },
			}
		},

		// ======================== 5. SHANY (0x2C4) ========================
		{
			RecipeId::ShanySpiritF, ComposeNpc::Shany, MSG_CombineItemShany_Opcode,
			"Compor Pedra Espiritual [F]", "Espiritual",
			"Cria uma Pedra Espiritual [F] (ID 633) a partir de 2 Pedras Espirituais [E] +9, 1 Pedra Espiritual [E]/[F] adicional e 4 Poeiras de Lac. Exige Arch Lv 356+ ou Celestial.",
			"Chance base: 20%. Na falha, todos os itens colocados são consumidos.",
			0, 0, true, false, 7,
			{
				{ "Pedra Espiritual [E] +9 (1/2)", SlotKind::ExactPair, 540, 541, 0, 9, 99, 0, false },
				{ "Pedra Espiritual [E] +9 (2/2)", SlotKind::ExactPair, 540, 541, 0, 9, 99, 0, false },
				{ "Pedra Espiritual [E] ou [F]", SlotKind::ExactTriple, 540, 541, 633, 0, 99, 0, false },
				{ "Poeira de Lac (1/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (2/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (3/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (4/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
			}
		},

		// ======================== 6. LINDY (0x2C3) ========================
		{
			RecipeId::LindyLv355, ComposeNpc::Lindy, MSG_CombineItemLindy_Opcode,
			"Destrave Arch · Nível 355", "Destrave",
			"Desbloqueia a progressão do Arch no Nível 355 e equipa automaticamente a Capa do Reino correspondente. Chance garantida (100%).",
			"Exige personagem Arch exatamente no Nível 355 (ainda não destravado).",
			0, 0, false, true, 7,
			{
				{ "Pacote 10× Poeira de Lac (1/2)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 10, false },
				{ "Pacote 10× Poeira de Lac (2/2)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 10, false },
				{ "Pergaminho Selado", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (1/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (2/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (3/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (4/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::LindyLv370, ComposeNpc::Lindy, MSG_CombineItemLindy_Opcode,
			"Destrave Arch · Nível 370", "Destrave",
			"Desbloqueia a progressão final do Arch no Nível 370 (até o 400). Consome 1 ponto de Fama. Chance garantida (100%).",
			"Exige personagem Arch exatamente no Nível 370 e ao menos 1 ponto de Fama.",
			0, 0, false, true, 7,
			{
				{ "Pacote 10× Poeira de Lac (1/2)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 10, false },
				{ "Pacote 10× Poeira de Lac (2/2)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 10, false },
				{ "Pergaminho Selado", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (1/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (2/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (3/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (4/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
			}
		},

		// ======================== 7. EHRE (0x2D3) ========================
		{
			RecipeId::EhreOriPack, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Pacote de Oriharucon (10×)", "Consumível",
			"Converte 2 Safiras e 1 equipamento qualquer +9 (exceto Refinação Abençoada) em um pacote com 10 Poeiras de Oriharucon. Chance: 100%.",
			"Todos os 3 itens colocados são consumidos para gerar 10× Poeira de Oriharucon.",
			0, 0, false, false, 3,
			{
				{ "Safira (1/2)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
				{ "Safira (2/2)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
				{ "Qualquer item +9 (exceto Ref. Abençoada)", SlotKind::EhreSanc9NonBlessed, 0, 0, 0, 9, 99, 0, false },
			}
		},
		{
			RecipeId::EhreMysteryStone, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Pedra Misteriosa (10×)", "Consumível",
			"Combina 2 Runas quaisquer com 1 Pacote de 10 Poeiras de Lac para criar 10 Pedras Misteriosas (ID 4148). Chance: 100%.",
			"Consome as 2 Runas e o pacote de 10 Poeiras de Lac.",
			0, 0, false, false, 3,
			{
				{ "Runa qualquer (1/2)", SlotKind::RangeItem, 5110, 5133, 0, 0, 99, 0, false },
				{ "Runa qualquer (2/2)", SlotKind::RangeItem, 5110, 5133, 0, 0, 99, 0, false },
				{ "Pacote 10× Poeira de Lac", SlotKind::ExactItem, 413, 0, 0, 0, 99, 10, false },
			}
		},
		{
			RecipeId::EhreSpiritF, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Aprimorar Pedra Espiritual [F]", "Pedras",
			"Aplica bônus de MP (+2% por 661), HP (+2% por 662) ou Crítico (+10 por 663) em uma Pedra Espiritual [F] +9. A pedra resultante volta para +7.",
			"Chance: 40%. Na falha, todos os 3 itens (incluindo a Pedra Espiritual [F]) são consumidos.",
			0, 0, true, false, 3,
			{
				{ "Joia Espiritual (661 MP / 662 HP / 663 Crít.)", SlotKind::RangeItem, 661, 663, 0, 0, 99, 0, false },
				{ "Joia Espiritual (661 MP / 662 HP / 663 Crít.)", SlotKind::RangeItem, 661, 663, 0, 0, 99, 0, false },
				{ "Pedra Espiritual [F] (+9)", SlotKind::ExactItem, 633, 0, 0, 9, 99, 0, false },
			}
		},
		{
			RecipeId::EhreAmunra, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Aprimorar Pedra Amunra", "Pedras",
			"Aplica bônus de MP (661), HP (662) ou Crítico (663) em uma Pedra Amunra +9. A pedra resultante volta para +7.",
			"Chance: 10%. Na falha, todos os 3 itens (incluindo a Pedra Amunra) são consumidos.",
			0, 0, true, false, 3,
			{
				{ "Joia Espiritual (661 MP / 662 HP / 663 Crít.)", SlotKind::RangeItem, 661, 663, 0, 0, 99, 0, false },
				{ "Joia Espiritual (661 MP / 662 HP / 663 Crít.)", SlotKind::RangeItem, 661, 663, 0, 0, 99, 0, false },
				{ "Pedra Amunra (+9)", SlotKind::ExactItem, 3464, 0, 0, 9, 99, 0, false },
			}
		},
		{
			RecipeId::EhreBlessedRef, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Refinar Refinação Abençoada", "Celestial",
			"Sobe +1 na refinação de uma Refinação Abençoada (+0 até +9). Exige Celestial/Sub Nível 40+ e consome 5.000.000 de EXP. Chance escala de 30% até 100% no Lv 191+.",
			"Consome 2 Safiras e 5.000.000 EXP. Na falha, a Refinação Abençoada é PRESERVADA.",
			0, 5000000LL, true, false, 3,
			{
				{ "Safira (1/2)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
				{ "Safira (2/2)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
				{ "Refinação Abençoada (+0 a +8)", SlotKind::ExactItem, 3338, 0, 0, 0, 8, 0, false },
			}
		},
		{
			RecipeId::EhreMountCostume, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Aplicar Traje de Montaria", "Montaria",
			"Aplica o visual de um Traje de Montaria (IDs 4190–4199) diretamente na sua montaria. Chance: 100%.",
			"Custo: 1.000.000 Gold. O traje é consumido e aplicado na montaria.",
			1000000LL, 0, false, false, 2,
			{
				{ "Montaria (2360–2389)", SlotKind::RangeItem, 2360, 2389, 0, 0, 99, 0, false },
				{ "Traje de Montaria (4190–4199)", SlotKind::RangeItem, 4190, 4199, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::EhreRemoveCostume, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Remover Traje de Montaria", "Montaria",
			"Remove o traje visual aplicado em uma montaria usando um Removedor de Traje (ID 4899). Chance: 100%.",
			"Custo: 1.000.000 Gold.",
			1000000LL, 0, false, false, 2,
			{
				{ "Montaria (2360–2389)", SlotKind::RangeItem, 2360, 2389, 0, 0, 99, 0, false },
				{ "Removedor de Traje (4899)", SlotKind::ExactItem, 4899, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::EhreSoul, ComposeNpc::Ehre, MSG_CombineItemEhre_Opcode,
			"Configurar Soul (Limite da Alma)", "Soul",
			"Define a distribuição de atributos da skill Soul escolhendo abaixo qual combinação deseja. Os 3 slots exigem as 3 joias na ordem exata. Chance: 100%.",
			"As 3 joias são consumidas imediatamente ao configurar a Soul.",
			0, 0, false, false, 3,
			{
				{ "1ª Joia da Soul", SlotKind::EhreSoulJewel, 0, 0, 0, 0, 99, 0, false },
				{ "2ª Joia da Soul", SlotKind::EhreSoulJewel, 0, 0, 0, 0, 99, 0, false },
				{ "3ª Joia da Soul", SlotKind::EhreSoulJewel, 0, 0, 0, 0, 99, 0, false },
			}
		},

		// ======================== 8. ALQUIMISTA ODIN (0x2D2) ========================
		{
			RecipeId::OdinCelestialItem, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Forjar Item Celestial", "Celestial",
			"Evolui um Item Arch +15 para Celestial (+0) usando o Item Selado correspondente +9, 1 Pedra Lunar (ou Joia da Escuridão) e as 4 Pedras Secretas (Água, Terra, Sol, Vento).",
			"Chance: 5%. Na falha, o Item Arch +15 (Slot 2) é PRESERVADO; os demais itens são consumidos.",
			0, 0, true, true, 7,
			{
				{ "Item Selado correspondente (+9)", SlotKind::OdinSealed0, 0, 0, 0, 9, 99, 0, false },
				{ "Item Arch (+15)", SlotKind::OdinArch15, 0, 0, 0, 15, 15, 0, false },
				{ "Pedra Lunar (542) ou Joia Escuridão (772)", SlotKind::ExactPair, 542, 772, 0, 0, 99, 0, false },
				{ "Pedra Secreta · Água (5334)", SlotKind::ExactItem, 5334, 0, 0, 0, 99, 0, false },
				{ "Pedra Secreta · Terra (5335)", SlotKind::ExactItem, 5335, 0, 0, 0, 99, 0, false },
				{ "Pedra Secreta · Sol (5336)", SlotKind::ExactItem, 5336, 0, 0, 0, 99, 0, false },
				{ "Pedra Secreta · Vento (5337)", SlotKind::ExactItem, 5337, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinSanc12to15, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Refinação +12 até +15", "Refinação",
			"Refina equipamentos de +11 até +15 usando 2× Pacotes de 10 PL (ou 2× Emblema de Proteção 4043) e 4 catalisadores (Refinação Abençoada 3338 ou as 4 Pedras Secretas juntas).",
			"Na falha, a refinação volta -1 (em itens Arch com chance <=9%, pode quebrar sem 2× Emblema 4043).",
			0, 0, true, true, 7,
			{
				{ "Combustível 1 (Pacote 10 PL ou Emblema 4043)", SlotKind::OdinFuel, 413, 4043, 0, 0, 99, 10, false },
				{ "Combustível 2 (Pacote 10 PL ou Emblema 4043)", SlotKind::OdinFuel, 413, 4043, 0, 0, 99, 10, false },
				{ "Equipamento (+11 a +14)", SlotKind::OdinTarget11to14, 0, 0, 0, 11, 14, 0, false },
				{ "Catalisador 1 (Ref. Abençoada ou Pedra Secreta)", SlotKind::OdinCatalyst, 3338, 5334, 5337, 0, 99, 0, false },
				{ "Catalisador 2 (Ref. Abençoada ou Pedra Secreta)", SlotKind::OdinCatalyst, 3338, 5334, 5337, 0, 99, 0, false },
				{ "Catalisador 3 (Ref. Abençoada ou Pedra Secreta)", SlotKind::OdinCatalyst, 3338, 5334, 5337, 0, 99, 0, false },
				{ "Catalisador 4 (Ref. Abençoada ou Pedra Secreta)", SlotKind::OdinCatalyst, 3338, 5334, 5337, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinClueOfRunes, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Pista de Runas", "Runas",
			"Cria 1 Pista de Runas (ID 5134) combinando 7 Poeiras de Lac. Chance: 100%.",
			"Consome 7 Poeiras de Lac.",
			0, 0, false, true, 7,
			{
				{ "Poeira de Lac (1/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (2/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (3/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (4/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (5/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (6/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (7/7)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinUnlockLv40, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Destrave Celestial · Nível 40", "Destrave",
			"Desbloqueia o nível do Celestial no Nível 40 usando 2 Pergaminhos Selados, 1 Selo Mágico e 4 Runas específicas. Chance: 100%.",
			"Exige personagem Celestial exatamente no Nível 40 (ainda não destravado).",
			0, 0, false, true, 7,
			{
				{ "Pergaminho Selado (1/2)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Pergaminho Selado (2/2)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Selo Mágico (5135)", SlotKind::ExactItem, 5135, 0, 0, 0, 99, 0, false },
				{ "Runa #5113", SlotKind::ExactItem, 5113, 0, 0, 0, 99, 0, false },
				{ "Runa #5129", SlotKind::ExactItem, 5129, 0, 0, 0, 99, 0, false },
				{ "Runa #5112", SlotKind::ExactItem, 5112, 0, 0, 0, 99, 0, false },
				{ "Runa #5110", SlotKind::ExactItem, 5110, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinFuryStone, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Pedra da Fúria", "Runas",
			"Combina as 7 Runas específicas na ordem exata para forjar a Pedra da Fúria (ID 3020). Chance: 100%.",
			"Consome as 7 Runas.",
			0, 0, false, true, 7,
			{
				{ "1ª Runa (#5125)", SlotKind::ExactItem, 5125, 0, 0, 0, 99, 0, false },
				{ "2ª Runa (#5115)", SlotKind::ExactItem, 5115, 0, 0, 0, 99, 0, false },
				{ "3ª Runa (#5111)", SlotKind::ExactItem, 5111, 0, 0, 0, 99, 0, false },
				{ "4ª Runa (#5112)", SlotKind::ExactItem, 5112, 0, 0, 0, 99, 0, false },
				{ "5ª Runa (#5120)", SlotKind::ExactItem, 5120, 0, 0, 0, 99, 0, false },
				{ "6ª Runa (#5128)", SlotKind::ExactItem, 5128, 0, 0, 0, 99, 0, false },
				{ "7ª Runa (#5119)", SlotKind::ExactItem, 5119, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinSecretWater, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Pedra Secreta · Água", "Pedra Secreta",
			"Combina as 7 Runas da Água para criar a Pedra Secreta Água (ID 5334). Chance: 100%.",
			"Consome as 7 Runas.",
			0, 0, false, true, 7,
			{
				{ "1ª Runa (#5126)", SlotKind::ExactItem, 5126, 0, 0, 0, 99, 0, false },
				{ "2ª Runa (#5127)", SlotKind::ExactItem, 5127, 0, 0, 0, 99, 0, false },
				{ "3ª Runa (#5121)", SlotKind::ExactItem, 5121, 0, 0, 0, 99, 0, false },
				{ "4ª Runa (#5114)", SlotKind::ExactItem, 5114, 0, 0, 0, 99, 0, false },
				{ "5ª Runa (#5125)", SlotKind::ExactItem, 5125, 0, 0, 0, 99, 0, false },
				{ "6ª Runa (#5111)", SlotKind::ExactItem, 5111, 0, 0, 0, 99, 0, false },
				{ "7ª Runa (#5118)", SlotKind::ExactItem, 5118, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinSecretEarth, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Pedra Secreta · Terra", "Pedra Secreta",
			"Combina as 7 Runas da Terra para criar a Pedra Secreta Terra (ID 5335). Chance: 100%.",
			"Consome as 7 Runas.",
			0, 0, false, true, 7,
			{
				{ "1ª Runa (#5131)", SlotKind::ExactItem, 5131, 0, 0, 0, 99, 0, false },
				{ "2ª Runa (#5113)", SlotKind::ExactItem, 5113, 0, 0, 0, 99, 0, false },
				{ "3ª Runa (#5115)", SlotKind::ExactItem, 5115, 0, 0, 0, 99, 0, false },
				{ "4ª Runa (#5116)", SlotKind::ExactItem, 5116, 0, 0, 0, 99, 0, false },
				{ "5ª Runa (#5125)", SlotKind::ExactItem, 5125, 0, 0, 0, 99, 0, false },
				{ "6ª Runa (#5112)", SlotKind::ExactItem, 5112, 0, 0, 0, 99, 0, false },
				{ "7ª Runa (#5114)", SlotKind::ExactItem, 5114, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinSecretSun, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Pedra Secreta · Sol", "Pedra Secreta",
			"Combina as 7 Runas do Sol para criar a Pedra Secreta Sol (ID 5336). Chance: 100%.",
			"Consome as 7 Runas.",
			0, 0, false, true, 7,
			{
				{ "1ª Runa (#5110)", SlotKind::ExactItem, 5110, 0, 0, 0, 99, 0, false },
				{ "2ª Runa (#5124)", SlotKind::ExactItem, 5124, 0, 0, 0, 99, 0, false },
				{ "3ª Runa (#5117)", SlotKind::ExactItem, 5117, 0, 0, 0, 99, 0, false },
				{ "4ª Runa (#5129)", SlotKind::ExactItem, 5129, 0, 0, 0, 99, 0, false },
				{ "5ª Runa (#5114)", SlotKind::ExactItem, 5114, 0, 0, 0, 99, 0, false },
				{ "6ª Runa (#5125)", SlotKind::ExactItem, 5125, 0, 0, 0, 99, 0, false },
				{ "7ª Runa (#5128)", SlotKind::ExactItem, 5128, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinSecretWind, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Pedra Secreta · Vento", "Pedra Secreta",
			"Combina as 7 Runas do Vento para criar a Pedra Secreta Vento (ID 5337). Chance: 100%.",
			"Consome as 7 Runas.",
			0, 0, false, true, 7,
			{
				{ "1ª Runa (#5122)", SlotKind::ExactItem, 5122, 0, 0, 0, 99, 0, false },
				{ "2ª Runa (#5119)", SlotKind::ExactItem, 5119, 0, 0, 0, 99, 0, false },
				{ "3ª Runa (#5132)", SlotKind::ExactItem, 5132, 0, 0, 0, 99, 0, false },
				{ "4ª Runa (#5120)", SlotKind::ExactItem, 5120, 0, 0, 0, 99, 0, false },
				{ "5ª Runa (#5130)", SlotKind::ExactItem, 5130, 0, 0, 0, 99, 0, false },
				{ "6ª Runa (#5133)", SlotKind::ExactItem, 5133, 0, 0, 0, 99, 0, false },
				{ "7ª Runa (#5123)", SlotKind::ExactItem, 5123, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinCrystalSeed, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Semente de Cristal", "Pedras",
			"Combina as 7 Pedras Elementais (IDs 421 a 427) para gerar 1 Semente de Cristal (ID 4032). Chance: 100%.",
			"Consome as 7 Pedras Elementais.",
			0, 0, false, true, 7,
			{
				{ "Pedra Elemental #421", SlotKind::ExactItem, 421, 0, 0, 0, 99, 0, false },
				{ "Pedra Elemental #422", SlotKind::ExactItem, 422, 0, 0, 0, 99, 0, false },
				{ "Pedra Elemental #423", SlotKind::ExactItem, 423, 0, 0, 0, 99, 0, false },
				{ "Pedra Elemental #424", SlotKind::ExactItem, 424, 0, 0, 0, 99, 0, false },
				{ "Pedra Elemental #425", SlotKind::ExactItem, 425, 0, 0, 0, 99, 0, false },
				{ "Pedra Elemental #426", SlotKind::ExactItem, 426, 0, 0, 0, 99, 0, false },
				{ "Pedra Elemental #427", SlotKind::ExactItem, 427, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::OdinCelestialCape, ComposeNpc::Odin, MSG_CombineItemOdin_Opcode,
			"Refinar Capa Celestial (+0→+9)", "Celestial",
			"Aumenta +1 na refinação da Capa Celestial equipada (até +9). Exige personagem Celestial/Sub com capa equipada < +9. Chance: 100%.",
			"Consome 2 Pergaminhos Selados, 1 Selo Mágico e 4 Poeiras de Lac.",
			0, 0, false, true, 7,
			{
				{ "Pergaminho Selado (1/2)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Pergaminho Selado (2/2)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Selo Mágico (5135)", SlotKind::ExactItem, 5135, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (1/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (2/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (3/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Poeira de Lac (4/4)", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
			}
		},

		// ======================== 9. ALQUIMIA / DEDEKINTO (0x2E1) ========================
		{
			RecipeId::AlqDilpunch, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia da Precisão (#3200)", "Alquimia HT",
			"Forja a Joia #3200 usando 1 Poeira de Lac, 1 Diamante e 1 Esmeralda. Chance escala com a linhagem de Alquimia da Caçadora.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Poeira de Lac", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Diamante", SlotKind::ExactItem, 2441, 0, 0, 0, 99, 0, false },
				{ "Esmeralda", SlotKind::ExactItem, 2442, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqMoonlight, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia da Luz Lunar (#3201)", "Alquimia HT",
			"Forja a Joia #3201 usando 1 Poeira de Lac, 1 Coral e 1 Esmeralda.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Poeira de Lac", SlotKind::ExactItem, 413, 0, 0, 0, 99, 0, false },
				{ "Coral", SlotKind::ExactItem, 2443, 0, 0, 0, 99, 0, false },
				{ "Esmeralda", SlotKind::ExactItem, 2442, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqEagleEye, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia Olho de Águia (#3202)", "Alquimia HT",
			"Forja a Joia #3202 usando 3 Pergaminhos Selados.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Pergaminho Selado (1/3)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Pergaminho Selado (2/3)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Pergaminho Selado (3/3)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqRecovery, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia da Recuperação (#3203)", "Alquimia HT",
			"Forja a Joia #3203 usando 2 Pergaminhos Selados e 1 Safira.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Pergaminho Selado (1/2)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Pergaminho Selado (2/2)", SlotKind::ExactItem, 4127, 0, 0, 0, 99, 0, false },
				{ "Safira", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqBlood, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia do Sangue (#3204)", "Alquimia HT",
			"Forja a Joia #3204 usando 1 Poeira de Oriharucon, 1 Diamante e 1 Garnet.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Poeira de Oriharucon", SlotKind::ExactItem, 412, 0, 0, 0, 99, 0, false },
				{ "Diamante", SlotKind::ExactItem, 2441, 0, 0, 0, 99, 0, false },
				{ "Garnet", SlotKind::ExactItem, 2444, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqShield, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia do Escudo (#3205)", "Alquimia HT",
			"Forja a Joia #3205 usando 1 Poeira de Oriharucon, 1 Garnet e 1 Coral.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Poeira de Oriharucon", SlotKind::ExactItem, 412, 0, 0, 0, 99, 0, false },
				{ "Garnet", SlotKind::ExactItem, 2444, 0, 0, 0, 99, 0, false },
				{ "Coral", SlotKind::ExactItem, 2443, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqPower, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia do Poder (#3206)", "Alquimia HT",
			"Forja a Joia #3206 usando Item #612 (+9), 1 Diamante e 1 Esmeralda.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Acessório #612 (+9)", SlotKind::ExactItem, 612, 0, 0, 9, 99, 0, false },
				{ "Diamante", SlotKind::ExactItem, 2441, 0, 0, 0, 99, 0, false },
				{ "Esmeralda", SlotKind::ExactItem, 2442, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqJewelBag, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Bolsa de Joias (#3207)", "Alquimia HT",
			"Forja a Bolsa de Joias (#3207) usando os 4 itens #612, #613, #614 e #615.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 4,
			{
				{ "Item #612", SlotKind::ExactItem, 612, 0, 0, 0, 99, 0, false },
				{ "Item #613", SlotKind::ExactItem, 613, 0, 0, 0, 99, 0, false },
				{ "Item #614", SlotKind::ExactItem, 614, 0, 0, 0, 99, 0, false },
				{ "Item #615", SlotKind::ExactItem, 615, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqPoint, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia de Pontos (#3208)", "Alquimia HT",
			"Forja a Joia #3208 usando Item #614 (+9), 1 Coral e 1 Garnet.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 3,
			{
				{ "Acessório #614 (+9)", SlotKind::ExactItem, 614, 0, 0, 9, 99, 0, false },
				{ "Coral", SlotKind::ExactItem, 2443, 0, 0, 0, 99, 0, false },
				{ "Garnet", SlotKind::ExactItem, 2444, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqMana, ComposeNpc::Alquimia, MSG_CombineItemAlquimia_Opcode,
			"Joia da Mana (#3209)", "Alquimia HT",
			"Forja a Joia #3209 usando Item #615 (+9) e 3 Safiras.",
			"Exclusivo para classe Caçadora (HT). Na falha, os ingredientes são consumidos.",
			0, 0, false, true, 4,
			{
				{ "Acessório #615 (+9)", SlotKind::ExactItem, 615, 0, 0, 9, 99, 0, false },
				{ "Safira (1/3)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
				{ "Safira (2/3)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
				{ "Safira (3/3)", SlotKind::ExactItem, 697, 0, 0, 0, 99, 0, false },
			}
		},
		{
			RecipeId::AlqExtracao, ComposeNpc::Alquimia, MSG_CombineItemExtracao_Opcode,
			"Extração de Armadura", "Alquimia HT",
			"Extrai os adicionais de uma armadura Mortal +9 (Grau A até D — Elmo, Peito, Calça, Luva ou Bota) usando 1 Pedra Sábia, criando uma Extração (3021..3025).",
			"ALTO RISCO: Na falha, a armadura +9 e a Pedra Sábia são destruídas. A 1ª Pedra Sábia do inventário é consumida.",
			0, 0, true, false, 2,
			{
				{ "Armadura Mortal +9 (Grau A–D)", SlotKind::ExtracaoArmor, 0, 0, 0, 9, 99, 0, false },
				{ "Pedra Sábia (1774)", SlotKind::ExactItem, 1774, 0, 0, 0, 99, 0, false },
			}
		},
	};

	constexpr int kRecipeCount = static_cast<int>(sizeof(kRecipes) / sizeof(kRecipes[0]));

	const char* NpcTitle(ComposeNpc npc)
	{
		switch (npc)
		{
		case ComposeNpc::Compositor: return "Compositor · Forja Ancient (Azran)";
		case ComposeNpc::Aylin:      return "Aylin · Refinação +10 (Azran)";
		case ComposeNpc::Agatha:     return "Agatha · Transferência Arch (Azran)";
		case ComposeNpc::Tiny:       return "Tiny · Transferência de Arma Arch (Gelo)";
		case ComposeNpc::Shany:      return "Shany · Pedra Espiritual [F] (Gelo)";
		case ComposeNpc::Lindy:      return "Lindy · Destrave Arch (Noatun)";
		case ComposeNpc::Ehre:       return "Ehre · Composições & Soul (Erion)";
		case ComposeNpc::Odin:       return "Alquimista Odin · Forja Celestial & Runas (Kefra)";
		case ComposeNpc::Alquimia:   return "Alquimia · Joias de Caçadora (Dedekinto)";
		default:                     return "Forja & Composição";
		}
	}

	const char* NpcSubtitle(ComposeNpc npc)
	{
		switch (npc)
		{
		case ComposeNpc::Compositor: return "Transforme armas e armaduras em Ancient escolhendo a Joia e itens de bônus.";
		case ComposeNpc::Aylin:      return "Eleve equipamentos +9 para +10 com Pedra Sábia e 4 Joias da grade.";
		case ComposeNpc::Agatha:     return "Transfira adicionais de equipamentos Mortais (D/E +9) para itens Arch +9.";
		case ComposeNpc::Tiny:       return "Transfira adicionais de armas Mortais (Grau E +9) para armas Arch +9.";
		case ComposeNpc::Shany:      return "Funda Pedras Espirituais [E] +9 para forjar Pedra Espiritual [F].";
		case ComposeNpc::Lindy:      return "Desbloqueie os limites de nível 355 e 370 para personagens Arch.";
		case ComposeNpc::Ehre:       return "Pacotes de Ori/Misteriosa, Pedras Espirituais/Amunra, Trajes e Soul.";
		case ComposeNpc::Odin:       return "Forja Celestial, Refinação +12 a +15, Destrave Lv 40, Runas e Capa.";
		case ComposeNpc::Alquimia:   return "Receitas de Alquimia exclusivas da classe Caçadora (HT).";
		default:                     return "";
		}
	}

	/// Conta quantas vezes um slot de inventário já está vinculado a outros slots da receita.
	int CountCarryUsage(const int (&bound)[8], int carrySlot, int ignoreSlotIdx)
	{
		int n = 0;
		for (int i = 0; i < 8; ++i)
		{
			if (i != ignoreSlotIdx && bound[i] == carrySlot)
				++n;
		}
		return n;
	}

	/// Verifica se `carry[carrySlot]` satisfaz exatamente as regras do `TMSrv` para `rec.slots[slotIdx]`.
	bool ItemMatchesSlot(
		const RecipeDef& rec,
		int slotIdx,
		int carrySlot,
		const STRUCT_ITEM* carry,
		const int (&bound)[8],
		int selectedSoul)
	{
		if (!carry || !IsCarrySlotUsable(carry, carrySlot))
			return false;

		const STRUCT_ITEM& it = carry[carrySlot];
		if (it.sIndex <= 0 || it.sIndex >= MAX_ITEMLIST || it.sIndex == 747)
			return false;

		const int usedElsewhere = CountCarryUsage(bound, carrySlot, slotIdx);
		if (usedElsewhere > 0)
		{
			// O TMSrv só suporta reutilizar o mesmo slot empilhado para Pergaminho Selado (4127).
			if (!(rec.allowStacked4127 && it.sIndex == 4127 && GetItemAmountSafe(it) > usedElsewhere))
				return false;
		}

		const SlotSpec& sp = rec.slots[slotIdx];
		const int sanc = GetItemSancSafe(it);
		const int amt = GetItemAmountSafe(it);
		if (sanc < sp.minSanc || sanc > sp.maxSanc)
			return false;
		if (sp.minAmount > 0 && amt < sp.minAmount)
			return false;

		const STRUCT_ITEMLIST& meta = g_pItemList[it.sIndex];

		// Helper para obter item já vinculado em outro slot (se houver).
		auto boundItem = [&](int other) -> const STRUCT_ITEM* {
			if (other < 0 || other >= 8) return nullptr;
			const int cs = bound[other];
			if (cs < 0 || cs >= MAX_VISIBLE_CARRY || carry[cs].sIndex <= 0)
				return nullptr;
			return &carry[cs];
		};

		switch (sp.kind)
		{
		case SlotKind::ExactItem:
			return it.sIndex == sp.itemId;
		case SlotKind::ExactPair:
			return it.sIndex == sp.itemId || it.sIndex == sp.itemId2;
		case SlotKind::ExactTriple:
			return it.sIndex == sp.itemId || it.sIndex == sp.itemId2 || it.sIndex == sp.itemId3;
		case SlotKind::RangeItem:
			return it.sIndex >= sp.itemId && it.sIndex <= sp.itemId2;

		case SlotKind::AnctBase:
			return meta.nUnique >= 41 && meta.nUnique <= 49 && meta.nExtra > 0
				&& GetItemAbilitySafe(it, kEfMobType) != 3;

		case SlotKind::AnctBonusItem:
		{
			if (GetItemAbilitySafe(it, kEfPos) == 0)
				return false;
			if (sanc < 7 || sanc > 9)
				return false;
			if (const STRUCT_ITEM* b0 = boundItem(0))
			{
				if (GetItemAbilitySafe(*b0, kEfItemLevel) > GetItemAbilitySafe(it, kEfItemLevel))
					return false;
			}
			return true;
		}

		case SlotKind::AylinBase0:
			return IsValidEquipPosForUpgrade(meta.nPos);

		case SlotKind::AylinBase1:
		{
			if (!IsValidEquipPosForUpgrade(meta.nPos))
				return false;
			if (const STRUCT_ITEM* b0 = boundItem(0))
				return it.sIndex == b0->sIndex;
			return true;
		}

		case SlotKind::AylinJewel:
		{
			if (it.sIndex < 2441 || it.sIndex > 2444)
				return false;
			if (const STRUCT_ITEM* b0 = boundItem(0))
			{
				const int16_t expected = ExpectedAylinJewelForGrade(g_pItemList[b0->sIndex].nGrade);
				if (expected != 0)
					return it.sIndex == expected;
			}
			if (slotIdx > 3)
			{
				if (const STRUCT_ITEM* b3 = boundItem(3))
					return it.sIndex == b3->sIndex;
			}
			return true;
		}

		case SlotKind::AgathaArch0:
			return GetItemAbilitySafe(it, kEfMobType) == 1 && meta.nPos != 0;

		case SlotKind::AgathaMortal1:
		{
			const int dtype = GetItemAbilitySafe(it, kEfItemType);
			if (dtype != 0 && dtype != 2)
				return false;
			if (GetItemAbilitySafe(it, kEfItemLevel) < 4)
				return false;
			if (const STRUCT_ITEM* b0 = boundItem(0))
				return g_pItemList[b0->sIndex].nPos == meta.nPos;
			return meta.nPos != 0;
		}

		case SlotKind::TinyArchWeapon0:
			return GetItemAbilitySafe(it, kEfMobType) == 1
				&& GetItemAbilitySafe(it, kEfItemLevel) == 6
				&& meta.nPos != 0
				&& (meta.nPos & 0x3F) == 0;

		case SlotKind::TinyMortalWeapon1:
		{
			if (meta.nUnique / 10 < 4 || GetItemAbilitySafe(it, kEfItemLevel) != 6)
				return false;
			if (const STRUCT_ITEM* b0 = boundItem(0))
			{
				const STRUCT_ITEMLIST& m0 = g_pItemList[b0->sIndex];
				if (m0.nPos != meta.nPos)
					return false;
				if (m0.nUnique != meta.nUnique && !(m0.nUnique == 45 && meta.nUnique == 48))
					return false;
			}
			return true;
		}

		case SlotKind::TinySacrifice2:
			return meta.nPos != 0;

		case SlotKind::EhreSanc9NonBlessed:
			return it.sIndex != 3338 && sanc >= 9;

		case SlotKind::EhreSoulJewel:
		{
			const int sIdx = std::clamp(selectedSoul, 0, 9);
			if (slotIdx < 0 || slotIdx >= 3)
				return false;
			return it.sIndex == kSoulOptions[sIdx].jewels[slotIdx];
		}

		case SlotKind::OdinSealed0:
		{
			if (sanc < 9)
				return false;
			if (const STRUCT_ITEM* b1 = boundItem(1))
				return it.sIndex == g_pItemList[b1->sIndex].nExtra;
			return true;
		}

		case SlotKind::OdinArch15:
		{
			if (sanc != 15 || meta.nExtra <= 0)
				return false;
			if (const STRUCT_ITEM* b0 = boundItem(0))
				return meta.nExtra == b0->sIndex;
			return true;
		}

		case SlotKind::OdinFuel:
		{
			const bool isPl10 = (it.sIndex == 413 && amt >= 10);
			const bool isProtect = (it.sIndex == 4043);
			if (!isPl10 && !isProtect)
				return false;
			const int other = (slotIdx == 0) ? 1 : 0;
			if (const STRUCT_ITEM* bo = boundItem(other))
				return bo->sIndex == it.sIndex;
			return true;
		}

		case SlotKind::OdinTarget11to14:
			return IsValidEquipPosForUpgrade(meta.nPos)
				&& sanc >= 11 && sanc <= 14
				&& GetItemAbilitySafe(it, kEfMobType) != 3;

		case SlotKind::OdinCatalyst:
			return it.sIndex == 3338 || (it.sIndex >= 5334 && it.sIndex <= 5337);

		case SlotKind::ExtracaoArmor:
		{
			const int pos = meta.nPos;
			return (pos == 2 || pos == 4 || pos == 8 || pos == 16 || pos == 32)
				&& GetItemAbilitySafe(it, kEfMobType) == 0
				&& GetItemAbilitySafe(it, kEfItemLevel) < 5
				&& sanc >= 9;
		}
		}
		return false;
	}

	bool IsSlotAutoFillDeterministic(const SlotSpec& sp)
	{
		switch (sp.kind)
		{
		case SlotKind::ExactItem:
		case SlotKind::ExactPair:
		case SlotKind::ExactTriple:
		case SlotKind::EhreSoulJewel:
		case SlotKind::AylinJewel:
			return true;
		default:
			return false;
		}
	}

	/// Checa requisitos de personagem (classe, evolução, nível, gold, EXP, capa, limites de bônus) no cliente.
	std::string CheckPrereqs(const RecipeDef& rec, const STRUCT_ITEM* carry, const int (&bound)[8])
	{
		if (!g_pObjectManager)
			return "Personagem não carregado.";

		const STRUCT_MOB& mob = g_pObjectManager->m_stMobData;
		auto* pField = (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
			? static_cast<TMFieldScene*>(g_pCurrentScene)
			: nullptr;
		const int classMaster = (pField && pField->m_pMyHuman) ? pField->m_pMyHuman->Is2stClass() : 0; // 0=Mortal, 1=Arch, 2=Celestial/Sub
		const int lv0 = static_cast<int>(mob.CurrentScore.Level);

		if (rec.goldCost > 0 && static_cast<int64_t>(mob.Coin) < rec.goldCost)
			return "Gold insuficiente (precisa de " + FormatGoldDots(rec.goldCost) + " Gold).";

		if (rec.expCost > 0 && static_cast<int64_t>(mob.Exp) < rec.expCost)
			return "EXP insuficiente (precisa de " + FormatGoldDots(rec.expCost) + " EXP).";

		switch (rec.id)
		{
		case RecipeId::ShanySpiritF:
			if (classMaster == 0 || (classMaster == 1 && lv0 < 355))
				return "Exige personagem Arch Nível 356+ ou Celestial/Sub.";
			break;
		case RecipeId::LindyLv355:
			if (classMaster != 1 || lv0 != 354)
				return "Exige personagem Arch exatamente no Nível 355.";
			break;
		case RecipeId::LindyLv370:
			if (classMaster != 1 || lv0 != 369)
				return "Exige personagem Arch exatamente no Nível 370 (e 1 de Fama).";
			break;
		case RecipeId::EhreBlessedRef:
			if (classMaster < 2 || lv0 < 39)
				return "Exige personagem Celestial/Sub Nível 40+.";
			break;
		case RecipeId::EhreSpiritF:
		case RecipeId::EhreAmunra:
			if (bound[2] >= 0 && carry)
			{
				const STRUCT_ITEM& st = carry[bound[2]];
				const int hp = GetItemAbilityNosancSafe(st, EF_HPADD2);
				const int mp = GetItemAbilityNosancSafe(st, EF_MPADD2);
				const int cr = GetItemAbilityNosancSafe(st, EF_CRITICAL2);
				if (hp >= 20 || mp >= 20 || cr >= 100
					|| (hp >= 10 && mp >= 10)
					|| (hp >= 10 && cr >= 50)
					|| (mp >= 10 && cr >= 50))
				{
					return "Esta pedra já atingiu o limite máximo de bônus.";
				}
			}
			break;
		case RecipeId::OdinUnlockLv40:
			if (classMaster < 2 || lv0 != 39)
				return "Exige personagem Celestial exatamente no Nível 40.";
			break;
		case RecipeId::OdinCelestialCape:
			if (classMaster < 2)
				return "Exige personagem Celestial ou Sub-Celestial.";
			if (mob.Equip[15].sIndex <= 0 || GetItemSancSafe(mob.Equip[15]) >= 9)
				return "Exige uma Capa equipada com refinação menor que +9.";
			break;
		case RecipeId::OdinSanc12to15:
			if (carry)
			{
				bool has[4] = { false, false, false, false };
				bool anySec = false;
				for (int i = 3; i < 7; ++i)
				{
					if (bound[i] >= 0)
					{
						const int16_t idx = carry[bound[i]].sIndex;
						if (idx >= 5334 && idx <= 5337)
						{
							has[idx - 5334] = true;
							anySec = true;
						}
					}
				}
				if (anySec && !(has[0] && has[1] && has[2] && has[3]))
					return "Ao usar Pedra Secreta, os 4 slots devem ter Água, Terra, Sol e Vento juntas.";
			}
			break;
		default:
			if (rec.npc == ComposeNpc::Alquimia && mob.Class != 3)
				return "Receitas de Alquimia são exclusivas da classe Caçadora (HT).";
			break;
		}
		return {};
	}

	/// Estima a taxa de sucesso exibida ao jogador usando os padrões do `CompRate.txt` do servidor.
	std::string FormatChanceText(const RecipeDef& rec, const STRUCT_ITEM* carry, const int (&bound)[8])
	{
		switch (rec.id)
		{
		case RecipeId::CompositorAnct:
		{
			int rate = 1;
			if (carry)
			{
				for (int i = 2; i < 6; ++i)
				{
					if (bound[i] >= 0)
					{
						const int s = GetItemSancSafe(carry[bound[i]]);
						if (s == 7) rate += 2;
						else if (s == 8) rate += 4;
						else if (s == 9) rate += 10;
					}
				}
			}
			char b[48];
			std::snprintf(b, sizeof(b), "%d%% (base 1%% + bônus)", rate);
			return b;
		}
		case RecipeId::AylinPlus10:
			return "41% (base 1% + 4×10%)";
		case RecipeId::AgathaTransfer:
		{
			if (carry && bound[1] >= 0)
			{
				const STRUCT_ITEM& donor = carry[bound[1]];
				const int grade = g_pItemList[donor.sIndex].nGrade;
				const int il = GetItemAbilitySafe(donor, kEfItemLevel);
				const int rate = 15 + grade * 5 + (il == 5 ? 30 : 1);
				char b[48];
				std::snprintf(b, sizeof(b), "%d%%", std::min(rate, 100));
				return b;
			}
			return "16%–70% (varia por Grau/Grade)";
		}
		case RecipeId::TinyTransfer:
			return "45% (base 15% + 30%)";
		case RecipeId::ShanySpiritF:
			return "20%";
		case RecipeId::LindyLv355:
		case RecipeId::LindyLv370:
		case RecipeId::EhreOriPack:
		case RecipeId::EhreMysteryStone:
		case RecipeId::EhreMountCostume:
		case RecipeId::EhreRemoveCostume:
		case RecipeId::EhreSoul:
		case RecipeId::OdinClueOfRunes:
		case RecipeId::OdinUnlockLv40:
		case RecipeId::OdinFuryStone:
		case RecipeId::OdinSecretWater:
		case RecipeId::OdinSecretEarth:
		case RecipeId::OdinSecretSun:
		case RecipeId::OdinSecretWind:
		case RecipeId::OdinCrystalSeed:
		case RecipeId::OdinCelestialCape:
			return "100%";
		case RecipeId::EhreSpiritF:
			return "40%";
		case RecipeId::EhreAmunra:
			return "10%";
		case RecipeId::EhreBlessedRef:
		{
			const int lv = g_pObjectManager ? static_cast<int>(g_pObjectManager->m_stMobData.CurrentScore.Level) : 0;
			int rate = 30;
			if (lv >= 190) rate = 100;
			else if (lv >= 180) rate = 70;
			else if (lv >= 170) rate = 50;
			else if (lv >= 160) rate = 40;
			else if (lv >= 150) rate = 35;
			char b[48];
			std::snprintf(b, sizeof(b), "%d%% (pelo seu nível Celestial)", rate);
			return b;
		}
		case RecipeId::OdinCelestialItem:
			return "5%";
		case RecipeId::OdinSanc12to15:
		{
			if (carry && bound[2] >= 0)
			{
				static constexpr int kRefBonus[11] = { 2, 3, 4, 5, 6, 7, 8, 9, 12, 15, 15 };
				int rate = 1;
				for (int i = 3; i < 7; ++i)
				{
					if (bound[i] < 0) continue;
					const STRUCT_ITEM& c = carry[bound[i]];
					if (c.sIndex >= 5334 && c.sIndex <= 5337)
						rate += 1;
					else if (c.sIndex == 3338)
					{
						const int s = std::clamp(GetItemSancSafe(c), 0, 10);
						rate += kRefBonus[s];
					}
				}
				const int ts = GetItemSancSafe(carry[bound[2]]);
				if (ts == 12) rate -= 2;
				else if (ts == 13) rate -= 3;
				else if (ts == 14) rate -= 4;
				else if (ts == 15) rate -= 5;
				if (rate < 1) rate = 1;
				char b[48];
				std::snprintf(b, sizeof(b), "~%d%% (estimado)", rate);
				return b;
			}
			return "Varia por Ref. Abençoada e nível";
		}
		default:
			if (rec.npc == ComposeNpc::Alquimia && g_pObjectManager)
			{
				const int sp2 = static_cast<int>(g_pObjectManager->m_stMobData.CurrentScore.Special[2]);
				const int rate = std::clamp((sp2 + 1) / 6, 0, 100);
				char b[48];
				std::snprintf(b, sizeof(b), "%d%% (linhagem Alquimia)", rate);
				return b;
			}
			return "Conforme servidor";
		}
	}

	std::vector<int> RecipesForNpc(ComposeNpc npc)
	{
		std::vector<int> out;
		for (int i = 0; i < kRecipeCount; ++i)
		{
			if (kRecipes[i].npc == npc)
				out.push_back(i);
		}
		return out;
	}

	/// Verifica rapidamente se o inventário atual possui itens para preencher todos os slots obrigatórios da receita.
	bool CanCraftRecipeNow(const RecipeDef& rec, const STRUCT_ITEM* carry, int selectedSoul)
	{
		if (!carry)
			return false;
		constexpr int kEmptyBound[8] = { -1, -1, -1, -1, -1, -1, -1, -1 };
		if (!CheckPrereqs(rec, carry, kEmptyBound).empty())
			return false;

		int simBound[8] = { -1, -1, -1, -1, -1, -1, -1, -1 };
		for (int s = 0; s < rec.slotCount; ++s)
		{
			if (rec.slots[s].optional)
				continue;
			bool found = false;
			for (int c = 0; c < MAX_VISIBLE_CARRY; ++c)
			{
				if (ItemMatchesSlot(rec, s, c, carry, simBound, selectedSoul))
				{
					simBound[s] = c;
					found = true;
					break;
				}
			}
			if (!found)
				return false;
		}
		return CheckPrereqs(rec, carry, simBound).empty();
	}
} // namespace

ComposeHub::ComposeHub() = default;
ComposeHub::~ComposeHub() = default;

void ComposeHub::Reset()
{
	m_bVisible = 0;
	m_npc = ComposeNpc::None;
	m_selectedRecipe = 0;
	m_selectedSoul = 0;
	m_activePickerSlot = -1;
	ClearSlots();
	m_bPending = false;
	m_bArmedConfirm = false;
	m_statusMsg[0] = '\0';
	m_statusKind = 0;
	m_statusUntil = 0;
}

void ComposeHub::Open(ComposeNpc npc)
{
	if (npc == ComposeNpc::None)
		return;

	const auto list = RecipesForNpc(npc);
	if (list.empty())
		return;

	const bool sameNpc = (m_bVisible == 1 && m_npc == npc);
	m_npc = npc;
	m_bVisible = 1;
	if (!sameNpc)
	{
		m_statusMsg[0] = '\0';
		m_statusKind = 0;
		SelectRecipe(list[0]);
	}
}

void ComposeHub::Close()
{
	m_bVisible = 0;
	m_activePickerSlot = -1;
	m_bArmedConfirm = false;
	ClearSlots();
}

void ComposeHub::SelectRecipe(int recipeIdx)
{
	if (recipeIdx < 0 || recipeIdx >= kRecipeCount)
		return;
	m_selectedRecipe = recipeIdx;
	m_activePickerSlot = -1;
	m_bArmedConfirm = false;
	ClearSlots();
	AutoFillSlots();
}

void ComposeHub::ClearSlots()
{
	for (int i = 0; i < 8; ++i)
		m_boundCarrySlot[i] = -1;
	m_bArmedConfirm = false;
}

void ComposeHub::AutoFillSlots()
{
	if (!g_pObjectManager || m_selectedRecipe < 0 || m_selectedRecipe >= kRecipeCount)
		return;

	const RecipeDef& rec = kRecipes[m_selectedRecipe];
	const STRUCT_ITEM* carry = g_pObjectManager->m_stMobData.Carry;

	for (int s = 0; s < rec.slotCount; ++s)
	{
		if (m_boundCarrySlot[s] >= 0 || rec.slots[s].optional)
			continue;
		if (!IsSlotAutoFillDeterministic(rec.slots[s]))
			continue;
		for (int c = 0; c < MAX_VISIBLE_CARRY; ++c)
		{
			if (ItemMatchesSlot(rec, s, c, carry, m_boundCarrySlot, m_selectedSoul))
			{
				m_boundCarrySlot[s] = c;
				break;
			}
		}
	}
}

void ComposeHub::SyncSlotsWithInventory()
{
	if (!g_pObjectManager || m_selectedRecipe < 0 || m_selectedRecipe >= kRecipeCount)
		return;

	const RecipeDef& rec = kRecipes[m_selectedRecipe];
	const STRUCT_ITEM* carry = g_pObjectManager->m_stMobData.Carry;
	for (int s = 0; s < rec.slotCount; ++s)
	{
		const int cs = m_boundCarrySlot[s];
		if (cs < 0)
			continue;
		if (!ItemMatchesSlot(rec, s, cs, carry, m_boundCarrySlot, m_selectedSoul))
		{
			m_boundCarrySlot[s] = -1;
			m_bArmedConfirm = false;
		}
	}
}

void ComposeHub::OnCombineComplete(int resultCode)
{
	m_bPending = false;
	m_bArmedConfirm = false;
	ClearSlots();

	if (resultCode == 1)
	{
		std::snprintf(m_statusMsg, sizeof(m_statusMsg), "Composição concluída com sucesso! Confira seu inventário.");
		m_statusKind = 1;
	}
	else if (resultCode == 2)
	{
		std::snprintf(m_statusMsg, sizeof(m_statusMsg), "A composição falhou.");
		m_statusKind = 2;
	}
	else
	{
		std::snprintf(m_statusMsg, sizeof(m_statusMsg), "Combinação recusada pelo servidor (verifique requisitos e slots).");
		m_statusKind = 2;
	}
	m_statusUntil = g_pTimerManager ? (g_pTimerManager->GetServerTime() + 7000u) : 0u;
	if (m_bVisible)
		AutoFillSlots();
}

void ComposeHub::SendCombinePacket()
{
	if (!g_pObjectManager || m_selectedRecipe < 0 || m_selectedRecipe >= kRecipeCount)
		return;

	const RecipeDef& rec = kRecipes[m_selectedRecipe];
	const STRUCT_ITEM* carry = g_pObjectManager->m_stMobData.Carry;

	if (rec.id == RecipeId::AlqExtracao)
	{
		const int armorSlot = m_boundCarrySlot[0];
		const int stoneSlot = m_boundCarrySlot[1];
		if (armorSlot < 0 || stoneSlot < 0)
			return;
		if (!ItemMatchesSlot(rec, 0, armorSlot, carry, m_boundCarrySlot, m_selectedSoul)
			|| !ItemMatchesSlot(rec, 1, stoneSlot, carry, m_boundCarrySlot, m_selectedSoul))
		{
			return;
		}

		MSG_Sell pkt{};
		pkt.Header.Size = sizeof(MSG_Sell);
		pkt.Header.Type = MSG_CombineItemExtracao_Opcode;
		pkt.Header.ID = static_cast<unsigned short>(g_pObjectManager->m_dwCharID);
		pkt.TargetID = 0;
		pkt.MyType = 0;
		pkt.MyPos = static_cast<short>(armorSlot);
		SendOneMessage(reinterpret_cast<char*>(&pkt), static_cast<int>(sizeof(pkt)));
		m_bPending = true;
		m_bArmedConfirm = false;
		std::snprintf(m_statusMsg, sizeof(m_statusMsg), "Enviando extração para o servidor...");
		m_statusKind = 3;
		m_statusUntil = g_pTimerManager ? (g_pTimerManager->GetServerTime() + 5000u) : 0u;
		return;
	}

	MSG_CombineItem pkt{};
	pkt.Header.Size = sizeof(MSG_CombineItem);
	pkt.Header.Type = rec.opcode;
	pkt.Header.ID = static_cast<unsigned short>(g_pObjectManager->m_dwCharID);
	for (int i = 0; i < 8; ++i)
		pkt.CarryPos[i] = -1;

	for (int s = 0; s < rec.slotCount; ++s)
	{
		const int cs = m_boundCarrySlot[s];
		if (cs < 0)
		{
			if (!rec.slots[s].optional)
				return;
			continue;
		}
		if (!ItemMatchesSlot(rec, s, cs, carry, m_boundCarrySlot, m_selectedSoul))
			return;
		pkt.Item[s] = carry[cs];
		pkt.CarryPos[s] = static_cast<char>(cs);
	}

	SendOneMessage(reinterpret_cast<char*>(&pkt), static_cast<int>(sizeof(pkt)));
	m_bPending = true;
	m_bArmedConfirm = false;
	std::snprintf(m_statusMsg, sizeof(m_statusMsg), "Enviando composição para o servidor...");
	m_statusKind = 3;
	m_statusUntil = g_pTimerManager ? (g_pTimerManager->GetServerTime() + 5000u) : 0u;
}

void ComposeHub::RenderImGui(unsigned int dwServerTime)
{
	if (!m_bVisible || m_npc == ComposeNpc::None || !g_pObjectManager)
		return;

	SyncSlotsWithInventory();
	if (m_bArmedConfirm && dwServerTime > m_dwArmedAt + 5000u)
		m_bArmedConfirm = false;
	if (m_statusUntil != 0 && dwServerTime > m_statusUntil && !m_bPending)
	{
		m_statusMsg[0] = '\0';
		m_statusKind = 0;
		m_statusUntil = 0;
	}

	const ImGuiViewport* vp = ImGui::GetMainViewport();
	const float winW = std::min(780.0f, std::max(540.0f, vp->WorkSize.x - 40.0f));
	const float winH = std::min(510.0f, std::max(400.0f, vp->WorkSize.y - 54.0f));
	ImGui::SetNextWindowPos(
		ImVec2(vp->WorkPos.x + (vp->WorkSize.x - winW) * 0.5f,
		       vp->WorkPos.y + (vp->WorkSize.y - winH) * 0.5f),
		ImGuiCond_Appearing);
	ImGui::SetNextWindowSize(ImVec2(winW, winH), ImGuiCond_Appearing);
	ImGui::SetNextWindowSizeConstraints(ImVec2(540.0f, 380.0f), ImVec2(vp->WorkSize.x - 20.0f, vp->WorkSize.y - 20.0f));

	char titleBuf[128];
	std::snprintf(titleBuf, sizeof(titleBuf), "%s###ComposeHubWindow", NpcTitle(m_npc));
	bool openFlag = true;
	if (!ImGui::Begin(titleBuf, &openFlag, ImGuiWindowFlags_NoCollapse))
	{
		ImGui::End();
		if (!openFlag)
			Close();
		return;
	}
	MmoStyle::DecorateWindowFrame();

	const STRUCT_ITEM* carry = g_pObjectManager->m_stMobData.Carry;
	const int64_t playerGold = static_cast<int64_t>(g_pObjectManager->m_stMobData.Coin);
	const auto npcRecipes = RecipesForNpc(m_npc);
	if (m_selectedRecipe < 0 || m_selectedRecipe >= kRecipeCount || kRecipes[m_selectedRecipe].npc != m_npc)
		SelectRecipe(npcRecipes[0]);

	const RecipeDef& rec = kRecipes[m_selectedRecipe];

	// 1) Faixa de cabeçalho MMO
	if (MmoStyle::BeginBanner("ComposeBanner", 52.0f))
	{
		ImGui::TextColored(kColGold, "%s", NpcSubtitle(m_npc));
		const std::string goldStr = "Seu Gold: " + FormatGoldDots(playerGold);
		ImGui::TextColored(
			(rec.goldCost > 0 && playerGold < rec.goldCost) ? kColErr : kColOk,
			"%s", goldStr.c_str());
		const float btnsW = ImGui::CalcTextSize("Auto-Preencher").x + ImGui::CalcTextSize("Limpar").x + 36.0f;
		ImGui::SameLine();
		const float targetX = std::max(ImGui::GetCursorPosX() + 12.0f, ImGui::GetWindowWidth() - btnsW - 10.0f);
		ImGui::SetCursorPosX(targetX);
		if (ImGui::SmallButton("Auto-Preencher"))
			AutoFillSlots();
		ImGui::SameLine();
		if (ImGui::SmallButton("Limpar"))
		{
			ClearSlots();
			m_activePickerSlot = -1;
		}
	}
	MmoStyle::EndBanner();

	if (m_statusMsg[0] != '\0')
	{
		const ImVec4 col = (m_statusKind == 1) ? kColOk : (m_statusKind == 2 ? kColErr : kColInfo);
		ImGui::TextColored(col, "%s", m_statusMsg);
	}

	MmoStyle::Divider(2.0f, 6.0f);

	const bool showSidebar = npcRecipes.size() > 1;
	const float availW = ImGui::GetContentRegionAvail().x;
	const float leftW = showSidebar ? std::clamp(availW * 0.31f, 200.0f, 250.0f) : 0.0f;

	// 2) Coluna esquerda: lista de receitas do NPC (quando o NPC tem mais de 1 receita)
	if (showSidebar)
	{
		ImGui::BeginChild("ComposeRecipeList", ImVec2(leftW, 0.0f), true);
		ImGui::TextColored(kColGold, "RECEITAS (%d)", static_cast<int>(npcRecipes.size()));
		MmoStyle::Divider(2.0f, 6.0f);

		for (int rIdx : npcRecipes)
		{
			const RecipeDef& r = kRecipes[rIdx];
			const bool ready = CanCraftRecipeNow(r, carry, m_selectedSoul);
			const bool selected = (rIdx == m_selectedRecipe);
			char rowLabel[128];
			std::snprintf(rowLabel, sizeof(rowLabel), "%s %s##rec_%d", ready ? "[OK]" : " - ", r.title, rIdx);
			ImGui::PushStyleColor(ImGuiCol_Text, ready ? kColOk : (selected ? kColGold : ImVec4(0.86f, 0.88f, 0.92f, 1.0f)));
			if (ImGui::Selectable(rowLabel, selected))
				SelectRecipe(rIdx);
			ImGui::PopStyleColor();
		}
		ImGui::EndChild();
		ImGui::SameLine();
	}

	// 3) Coluna principal: bancada da receita selecionada
	ImGui::BeginChild("ComposeWorkbench", ImVec2(0.0f, 0.0f), true);

	ImGui::TextColored(kColGold, "%s", rec.title);
	ImGui::SameLine();
	ImGui::TextColored(kColMuted, "[%s]", rec.category);
	ImGui::TextWrapped("%s", rec.summary);

	// Sub-seletor explícito de Soul na Ehre
	if (rec.id == RecipeId::EhreSoul)
	{
		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Escolha a combinação de Soul desejada:");
		ImGui::SetNextItemWidth(std::min(340.0f, ImGui::GetContentRegionAvail().x));
		if (ImGui::BeginCombo("##SoulSelect", kSoulOptions[m_selectedSoul].label))
		{
			for (int i = 0; i < 10; ++i)
			{
				const bool isSel = (i == m_selectedSoul);
				char optBuf[128];
				std::snprintf(optBuf, sizeof(optBuf), "%s — %s", kSoulOptions[i].label, kSoulOptions[i].desc);
				if (ImGui::Selectable(optBuf, isSel))
				{
					m_selectedSoul = i;
					ClearSlots();
					AutoFillSlots();
				}
				if (isSel)
					ImGui::SetItemDefaultFocus();
			}
			ImGui::EndCombo();
		}
		ImGui::TextColored(kColInfo, "%s", kSoulOptions[m_selectedSoul].desc);
	}

	// Métricas rápidas: Chance + Custo
	ImGui::Spacing();
	const std::string chanceText = FormatChanceText(rec, carry, m_boundCarrySlot);
	ImGui::TextColored(kColInfo, "Chance: %s", chanceText.c_str());
	if (rec.goldCost > 0)
	{
		ImGui::SameLine(0.0f, 18.0f);
		ImGui::TextColored(
			playerGold >= rec.goldCost ? kColGold : kColErr,
			"Custo: %s Gold", FormatGoldDots(rec.goldCost).c_str());
	}
	if (rec.expCost > 0)
	{
		ImGui::SameLine(0.0f, 18.0f);
		ImGui::TextColored(kColAmber, "Consome: %s EXP", FormatGoldDots(rec.expCost).c_str());
	}

	MmoStyle::Divider(3.0f, 5.0f);

	// Lista de slots de ingredientes
	int filledRequired = 0;
	int totalRequired = 0;
	const float footerH = 82.0f;
	const float slotsAreaH = std::max(140.0f, ImGui::GetContentRegionAvail().y - footerH);

	ImGui::BeginChild("ComposeSlotsScroll", ImVec2(0.0f, slotsAreaH), false);
	for (int s = 0; s < rec.slotCount; ++s)
	{
		const SlotSpec& sp = rec.slots[s];
		if (!sp.optional)
			++totalRequired;

		const int cs = m_boundCarrySlot[s];
		const bool hasItem = (cs >= 0 && cs < MAX_VISIBLE_CARRY && carry[cs].sIndex > 0);
		if (hasItem && !sp.optional)
			++filledRequired;

		ImGui::PushID(s);

		// Rótulo dinâmico para receitas com nomes dependentes (ex.: Soul / Aylin Joias / Runas)
		std::string slotTitle = sp.label;
		if (sp.kind == SlotKind::EhreSoulJewel)
		{
			slotTitle = std::string(sp.label) + ": " + JewelName(kSoulOptions[m_selectedSoul].jewels[s]);
		}
		else if (sp.kind == SlotKind::AylinJewel && m_boundCarrySlot[0] >= 0)
		{
			const int16_t expJ = ExpectedAylinJewelForGrade(g_pItemList[carry[m_boundCarrySlot[0]].sIndex].nGrade);
			if (expJ != 0)
				slotTitle = std::string("Joia ") + std::to_string(s - 2) + ": " + JewelName(expJ);
		}
		else if (sp.kind == SlotKind::ExactItem && sp.itemId >= 421 && sp.itemId <= 5337)
		{
			const std::string iname = ItemNameUtf8(sp.itemId);
			if (sp.minAmount > 1)
				slotTitle = iname + " (x" + std::to_string(sp.minAmount) + "+)";
			else
				slotTitle = std::string(sp.label) + " — " + iname;
		}

		// Contagem de candidatos elegíveis no inventário
		int eligibleCount = 0;
		for (int c = 0; c < MAX_VISIBLE_CARRY; ++c)
		{
			if (ItemMatchesSlot(rec, s, c, carry, m_boundCarrySlot, m_selectedSoul))
				++eligibleCount;
		}

		ImGui::AlignTextToFramePadding();
		ImGui::TextColored(hasItem ? kColOk : (sp.optional ? kColMuted : kColAmber),
			"Slot %d%s:", s + 1, sp.optional ? " (opc.)" : "");
		ImGui::SameLine();

		if (hasItem)
		{
			const std::string itemLbl = FormatCarryItemLabel(cs, carry[cs]);
			ImGui::TextColored(ColorForSanc(GetItemSancSafe(carry[cs])), "%s", itemLbl.c_str());
			ImGui::SameLine();
			if (ImGui::SmallButton("Trocar"))
				m_activePickerSlot = (m_activePickerSlot == s) ? -1 : s;
			ImGui::SameLine();
			if (ImGui::SmallButton("X"))
			{
				m_boundCarrySlot[s] = -1;
				m_bArmedConfirm = false;
				if (m_activePickerSlot == s)
					m_activePickerSlot = -1;
			}
		}
		else
		{
			ImGui::TextColored(kColMuted, "%s", slotTitle.c_str());
			ImGui::SameLine();
			char pickBtn[48];
			if (eligibleCount > 0)
				std::snprintf(pickBtn, sizeof(pickBtn), "Escolher (%d)", eligibleCount);
			else
				std::snprintf(pickBtn, sizeof(pickBtn), "Sem item");
			if (eligibleCount == 0)
				ImGui::BeginDisabled();
			if (ImGui::SmallButton(pickBtn))
				m_activePickerSlot = (m_activePickerSlot == s) ? -1 : s;
			if (eligibleCount == 0)
				ImGui::EndDisabled();
		}

		// Seletor inline filtrado dos itens elegíveis do inventário para este slot
		if (m_activePickerSlot == s)
		{
			ImGui::Indent(14.0f);
			ImGui::BeginChild("SlotPicker", ImVec2(0.0f, 108.0f), true);
			ImGui::TextColored(kColGold, "Selecione do inventário para o Slot %d (%s):", s + 1, slotTitle.c_str());
			int shown = 0;
			for (int c = 0; c < MAX_VISIBLE_CARRY; ++c)
			{
				if (!ItemMatchesSlot(rec, s, c, carry, m_boundCarrySlot, m_selectedSoul))
					continue;
				++shown;
				const std::string lbl = FormatCarryItemLabel(c, carry[c]);
				const bool isCur = (m_boundCarrySlot[s] == c);
				ImGui::PushStyleColor(ImGuiCol_Text, ColorForSanc(GetItemSancSafe(carry[c])));
				if (ImGui::Selectable(lbl.c_str(), isCur))
				{
					m_boundCarrySlot[s] = c;
					m_activePickerSlot = -1;
					m_bArmedConfirm = false;
					// Se escolheu Slot 0 (ex.: Aylin / Compositor / Agatha / Tiny), tenta auto-preencher os dependentes!
					if (s == 0)
						AutoFillSlots();
				}
				ImGui::PopStyleColor();
			}
			if (shown == 0)
				ImGui::TextColored(kColMuted, "Nenhum item elegível no inventário.");
			ImGui::EndChild();
			ImGui::Unindent(14.0f);
		}

		ImGui::PopID();
	}
	ImGui::EndChild();

	MmoStyle::Divider(2.0f, 5.0f);

	// Rodapé: aviso de risco + validação + botão principal MMO
	const std::string prereqErr = CheckPrereqs(rec, carry, m_boundCarrySlot);
	const bool allRequiredFilled = (filledRequired == totalRequired);
	const bool canSubmit = !m_bPending && allRequiredFilled && prereqErr.empty();

	if (!prereqErr.empty())
		ImGui::TextColored(kColErr, "Atenção: %s", prereqErr.c_str());
	else if (rec.riskNote && rec.riskNote[0] != '\0')
		ImGui::TextColored(rec.highRisk ? kColAmber : kColMuted, "%s", rec.riskNote);

	ImGui::Spacing();
	if (!canSubmit)
		ImGui::BeginDisabled();

	const char* btnText = m_bPending
		? "Processando..."
		: (m_bArmedConfirm
			? "CLIQUE NOVAMENTE PARA CONFIRMAR"
			: (allRequiredFilled ? "COMBINAR AGORA" : "PREENCHA OS SLOTS OBRIGATÓRIOS"));

	const ImVec2 btnSize(std::min(300.0f, ImGui::GetContentRegionAvail().x), 32.0f);
	const bool clicked = m_bArmedConfirm
		? MmoStyle::DangerButton(btnText, btnSize)
		: MmoStyle::PrimaryButton(btnText, btnSize);

	if (clicked && canSubmit)
	{
		if (rec.highRisk && !m_bArmedConfirm)
		{
			m_bArmedConfirm = true;
			m_dwArmedAt = dwServerTime;
		}
		else
		{
			SendCombinePacket();
		}
	}

	if (!canSubmit)
		ImGui::EndDisabled();

	ImGui::EndChild();
	ImGui::End();

	if (!openFlag)
		Close();
}
