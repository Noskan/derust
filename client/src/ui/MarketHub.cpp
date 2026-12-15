#include "core/pch.h"
#include "ui/MarketHub.h"
#include "ui/MmoStyle.h"

#include "common/Basedef.h"
#include "common/ItemEffect.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "entities/TMHuman.h"
#include "protocol/Opcodes.h"
#include "render/RenderDevice.h"
#include "scene/ObjectManager.h"
#include "scene/TMFieldScene.h"
#include "ui/SControl.h"

#include <imgui.h>

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

namespace
{
	constexpr uint8_t kSubBrowseListings = 1;
	constexpr uint8_t kSubBrowseBuyOrders = 2;
	constexpr uint8_t kSubItemPriceStats = 3;
	constexpr uint8_t kSubMyDashboard = 4;
	constexpr uint8_t kSubCreateListing = 5;
	constexpr uint8_t kSubBuyListing = 6;
	constexpr uint8_t kSubCancelListing = 7;
	constexpr uint8_t kSubCreateBuyOrder = 8;
	constexpr uint8_t kSubFillBuyOrder = 9;
	constexpr uint8_t kSubCancelBuyOrder = 10;
	constexpr uint8_t kSubClaimDelivery = 11;
	constexpr uint8_t kSubDepositGold = 12;
	constexpr uint8_t kSubWithdrawGold = 13;
	constexpr uint8_t kSubNotifyPush = 15;

	constexpr uint8_t kSearchEmptySentinel = 0xFF;
	constexpr size_t kMaxSearchItems = 64;
	constexpr int64_t kMaxCoinCap = 2000000000LL;

	const ImVec4 kColGold(0.92f, 0.76f, 0.38f, 1.0f);
	const ImVec4 kColMuted(0.62f, 0.66f, 0.74f, 1.0f);
	const ImVec4 kColOk(0.42f, 0.88f, 0.56f, 1.0f);
	const ImVec4 kColErr(0.96f, 0.48f, 0.44f, 1.0f);
	const ImVec4 kColAmber(0.98f, 0.72f, 0.30f, 1.0f);
	const ImVec4 kColInfo(0.62f, 0.82f, 1.00f, 1.0f);
	const ImVec4 kColEpic(0.86f, 0.58f, 0.98f, 1.0f);

	constexpr const char* kCategoryNames[8] = {
		"Todas", "Armas", "Armaduras", "Acessórios", "Poções", "Refinação", "Montarias", "Diversos"
	};

	constexpr const char* kGradeNames[7] = {
		"Todas", "Grade A", "Grade B", "Grade C", "Grade D", "Grade E", "Grade F"
	};

	constexpr const char* kStatNames[7] = {
		"Qualquer", "Dano", "Mágico", "Crítico", "Defesa", "HP", "MP"
	};

	constexpr const char* kSortNames[4] = {
		"Menor Preço", "Maior Preço", "Maior Refinação", "Mais Recentes"
	};

	constexpr const char* kCityNames[5] = {
		"Armia", "Azran", "Erion", "Gelo / Karden", "Noatun"
	};

	constexpr uint16_t kDurationHours[3] = { 24, 48, 168 };
	constexpr const char* kDurationLabels[3] = { "24h", "48h", "7 dias" };

	// Little-endian wire writer/reader helpers matching services/dbsrv-core/src/protocol/market_wire.rs
	struct WireWriter
	{
		std::vector<uint8_t> buf;

		WireWriter(uint16_t opcode, uint16_t id)
		{
			buf.resize(12, 0);
			buf[4] = static_cast<uint8_t>(opcode & 0xFF);
			buf[5] = static_cast<uint8_t>((opcode >> 8) & 0xFF);
			buf[6] = static_cast<uint8_t>(id & 0xFF);
			buf[7] = static_cast<uint8_t>((id >> 8) & 0xFF);
		}

		void U8(uint8_t v) { buf.push_back(v); }
		void I8(int8_t v) { buf.push_back(static_cast<uint8_t>(v)); }
		void U16(uint16_t v)
		{
			buf.push_back(static_cast<uint8_t>(v & 0xFF));
			buf.push_back(static_cast<uint8_t>((v >> 8) & 0xFF));
		}
		void I16(int16_t v) { U16(static_cast<uint16_t>(v)); }
		void U32(uint32_t v)
		{
			for (int i = 0; i < 4; ++i)
				buf.push_back(static_cast<uint8_t>((v >> (i * 8)) & 0xFF));
		}
		void I32(int32_t v) { U32(static_cast<uint32_t>(v)); }
		void I64(int64_t v)
		{
			const uint64_t u = static_cast<uint64_t>(v);
			for (int i = 0; i < 8; ++i)
				buf.push_back(static_cast<uint8_t>((u >> (i * 8)) & 0xFF));
		}

		void Send()
		{
			if (buf.size() < 12 || buf.size() > 8192)
				return;
			const uint16_t sz = static_cast<uint16_t>(buf.size());
			buf[0] = static_cast<uint8_t>(sz & 0xFF);
			buf[1] = static_cast<uint8_t>((sz >> 8) & 0xFF);
			SendOneMessage(reinterpret_cast<char*>(buf.data()), static_cast<int>(buf.size()));
		}
	};

	struct WireReader
	{
		const uint8_t* data = nullptr;
		size_t len = 0;
		size_t pos = 0;

		bool Has(size_t n) const { return pos <= len && (len - pos) >= n; }
		bool U8(uint8_t& out)
		{
			if (!Has(1)) return false;
			out = data[pos++];
			return true;
		}
		bool I8(int8_t& out)
		{
			uint8_t u = 0;
			if (!U8(u)) return false;
			out = static_cast<int8_t>(u);
			return true;
		}
		bool U16(uint16_t& out)
		{
			if (!Has(2)) return false;
			out = static_cast<uint16_t>(data[pos]) | (static_cast<uint16_t>(data[pos + 1]) << 8);
			pos += 2;
			return true;
		}
		bool I16(int16_t& out)
		{
			uint16_t u = 0;
			if (!U16(u)) return false;
			out = static_cast<int16_t>(u);
			return true;
		}
		bool U32(uint32_t& out)
		{
			if (!Has(4)) return false;
			out = static_cast<uint32_t>(data[pos])
				| (static_cast<uint32_t>(data[pos + 1]) << 8)
				| (static_cast<uint32_t>(data[pos + 2]) << 16)
				| (static_cast<uint32_t>(data[pos + 3]) << 24);
			pos += 4;
			return true;
		}
		bool I64(int64_t& out)
		{
			if (!Has(8)) return false;
			uint64_t u = 0;
			for (int i = 0; i < 8; ++i)
				u |= static_cast<uint64_t>(data[pos + i]) << (i * 8);
			pos += 8;
			out = static_cast<int64_t>(u);
			return true;
		}
		bool Item(STRUCT_ITEM& out)
		{
			if (!Has(8)) return false;
			int16_t idx = 0;
			if (!I16(idx)) return false;
			out = {};
			out.sIndex = idx;
			for (int i = 0; i < 3; ++i)
			{
				out.stEffect[i].cEffect = data[pos++];
				out.stEffect[i].cValue = data[pos++];
			}
			return true;
		}
		bool FixedStr16(char out[17])
		{
			if (!Has(16)) return false;
			std::memcpy(out, data + pos, 16);
			out[16] = '\0';
			pos += 16;
			return true;
		}
	};

	bool ReadListingWire(WireReader& r, MarketHub::ListingEntry& e)
	{
		uint8_t stackFlag = 0;
		if (!r.I64(e.id) || !r.Item(e.item) || !r.U8(e.sanc) || !r.U8(e.grade) || !r.U8(e.category)
			|| !r.U8(stackFlag) || !r.U16(e.qtyLeft) || !r.I64(e.unitPrice) || !r.U32(e.expiresInSecs)
			|| !r.FixedStr16(e.sellerName))
			return false;
		e.isStackable = (stackFlag != 0);
		return true;
	}

	bool ReadBuyOrderWire(WireReader& r, MarketHub::BuyOrderEntry& e)
	{
		uint8_t pad = 0;
		return r.I64(e.id) && r.I16(e.itemIndex) && r.U8(e.category) && r.U8(pad)
			&& r.U16(e.quantity) && r.U16(e.quantityFilled) && r.I64(e.unitPrice)
			&& r.U32(e.expiresInSecs) && r.FixedStr16(e.buyerName);
	}

	bool ReadDeliveryWire(WireReader& r, MarketHub::DeliveryEntry& e)
	{
		return r.I64(e.id) && r.Item(e.item) && r.U16(e.quantity) && r.U8(e.sourceKind) && r.U32(e.ageSecs);
	}

	bool ReadSaleHistoryWire(WireReader& r, MarketHub::SaleHistoryEntry& e)
	{
		return r.I16(e.itemIndex) && r.U8(e.sanc) && r.U8(e.flags) && r.U16(e.quantity)
			&& r.I64(e.unitPrice) && r.I64(e.totalPrice) && r.U32(e.ageSecs);
	}

	/// Converte nome CP1252 do ItemList (trocando '_' por espaço) em UTF-8 limpo para ImGui.
	std::string ItemDisplayNameUtf8(int16_t itemIndex)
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
			{
				out.push_back(' ');
			}
			else if (c < 0x80)
			{
				out.push_back(static_cast<char>(c));
			}
			else
			{
				// Latin-1 / CP1252 common PT-BR letters (0xA0..0xFF map 1:1 to U+00A0..U+00FF)
				out.push_back(static_cast<char>(0xC0 | (c >> 6)));
				out.push_back(static_cast<char>(0x80 | (c & 0x3F)));
			}
		}
		return out;
	}

	/// Normaliza string UTF-8/CP1252 para busca sem acento e minúscula.
	std::string FoldSearchKey(const char* s)
	{
		std::string out;
		if (!s) return out;
		for (size_t i = 0; s[i] != '\0'; ++i)
		{
			const unsigned char c = static_cast<unsigned char>(s[i]);
			if (c == '_')
			{
				out.push_back(' ');
				continue;
			}
			if (c < 0x80)
			{
				out.push_back(static_cast<char>(std::tolower(c)));
				continue;
			}
			// UTF-8 2-byte Latin-1 supplement (0xC3 xx)
			if (c == 0xC3 && s[i + 1] != '\0')
			{
				const unsigned char c2 = static_cast<unsigned char>(s[++i]);
				switch (c2)
				{
				case 0x80: case 0x81: case 0x82: case 0x83: case 0x84:
				case 0xA0: case 0xA1: case 0xA2: case 0xA3: case 0xA4: out.push_back('a'); break;
				case 0x87: case 0xA7: out.push_back('c'); break;
				case 0x88: case 0x89: case 0x8A: case 0x8B:
				case 0xA8: case 0xA9: case 0xAA: case 0xAB: out.push_back('e'); break;
				case 0x8C: case 0x8D: case 0x8E: case 0x8F:
				case 0xAC: case 0xAD: case 0xAE: case 0xAF: out.push_back('i'); break;
				case 0x92: case 0x93: case 0x94: case 0x95: case 0x96:
				case 0xB2: case 0xB3: case 0xB4: case 0xB5: case 0xB6: out.push_back('o'); break;
				case 0x99: case 0x9A: case 0x9B: case 0x9C:
				case 0xB9: case 0xBA: case 0xBB: case 0xBC: out.push_back('u'); break;
				default: out.push_back(' '); break;
				}
				continue;
			}
			// Direct CP1252 accented byte
			switch (c)
			{
			case 0xC0: case 0xC1: case 0xC2: case 0xC3: case 0xC4:
			case 0xE0: case 0xE1: case 0xE2: case 0xE3: case 0xE4: out.push_back('a'); break;
			case 0xC7: case 0xE7: out.push_back('c'); break;
			case 0xC8: case 0xC9: case 0xCA: case 0xCB:
			case 0xE8: case 0xE9: case 0xEA: case 0xEB: out.push_back('e'); break;
			case 0xCC: case 0xCD: case 0xCE: case 0xCF:
			case 0xEC: case 0xED: case 0xEE: case 0xEF: out.push_back('i'); break;
			case 0xD2: case 0xD3: case 0xD4: case 0xD5: case 0xD6:
			case 0xF2: case 0xF3: case 0xF4: case 0xF5: case 0xF6: out.push_back('o'); break;
			case 0xD9: case 0xDA: case 0xDB: case 0xDC:
			case 0xF9: case 0xFA: case 0xFB: case 0xFC: out.push_back('u'); break;
			default: break;
			}
		}
		return out;
	}

	std::string FormatGoldDots(int64_t val)
	{
		bool neg = val < 0;
		uint64_t u = neg ? static_cast<uint64_t>(-val) : static_cast<uint64_t>(val);
		char raw[32];
		std::snprintf(raw, sizeof(raw), "%llu", static_cast<unsigned long long>(u));
		const size_t n = std::strlen(raw);
		std::string out;
		if (neg) out.push_back('-');
		for (size_t i = 0; i < n; ++i)
		{
			if (i > 0 && ((n - i) % 3 == 0))
				out.push_back('.');
			out.push_back(raw[i]);
		}
		return out;
	}

	std::string FormatGoldShort(int64_t val)
	{
		char buf[48];
		if (val >= 1000000000LL)
			std::snprintf(buf, sizeof(buf), "%.2f Bi", static_cast<double>(val) / 1e9);
		else if (val >= 1000000LL)
			std::snprintf(buf, sizeof(buf), "%.2f kk", static_cast<double>(val) / 1e6);
		else if (val >= 1000LL)
			std::snprintf(buf, sizeof(buf), "%.1f k", static_cast<double>(val) / 1e3);
		else
			std::snprintf(buf, sizeof(buf), "%lld", static_cast<long long>(val));
		return buf;
	}

	std::string FormatDurationShort(uint32_t secs)
	{
		char buf[32];
		if (secs >= 86400)
			std::snprintf(buf, sizeof(buf), "%ud %uh", secs / 86400, (secs % 86400) / 3600);
		else if (secs >= 3600)
			std::snprintf(buf, sizeof(buf), "%uh %um", secs / 3600, (secs % 3600) / 60);
		else if (secs >= 60)
			std::snprintf(buf, sizeof(buf), "%um", secs / 60);
		else
			std::snprintf(buf, sizeof(buf), "%us", secs);
		return buf;
	}

	/// Interpreta entrada humana de preço: "50kk", "2.5bi", "150k", "1.500.000", "200m".
	int64_t ParseGoldInput(const char* txt)
	{
		if (!txt) return 0;
		std::string s;
		for (size_t i = 0; txt[i] != '\0'; ++i)
		{
			unsigned char c = static_cast<unsigned char>(txt[i]);
			if (!std::isspace(c))
				s.push_back(static_cast<char>(std::tolower(c)));
		}
		if (s.empty()) return 0;

		double mult = 1.0;
		auto endsWith = [&](const char* suf) -> bool {
			const size_t sl = std::strlen(suf);
			return s.size() > sl && s.compare(s.size() - sl, sl, suf) == 0;
		};
		if (endsWith("bi") || endsWith("b") || endsWith("g"))
		{
			mult = 1e9;
			s.resize(s.size() - (endsWith("bi") ? 2 : 1));
		}
		else if (endsWith("kk"))
		{
			mult = 1e6;
			s.resize(s.size() - 2);
		}
		else if (endsWith("m"))
		{
			mult = 1e6;
			s.resize(s.size() - 1);
		}
		else if (endsWith("k"))
		{
			mult = 1e3;
			s.resize(s.size() - 1);
		}

		// Se mult == 1, remove separadores de milhar ('.' ou ',')
		if (mult == 1.0)
		{
			std::string digits;
			for (char c : s)
			{
				if (c >= '0' && c <= '9') digits.push_back(c);
			}
			if (digits.empty()) return 0;
			return std::strtoll(digits.c_str(), nullptr, 10);
		}
		for (char& c : s)
		{
			if (c == ',') c = '.';
		}
		const double num = std::strtod(s.c_str(), nullptr);
		if (num <= 0.0 || num * mult > 1e12) return 0;
		return static_cast<int64_t>(num * mult + 0.5);
	}

	int64_t CalcSalesTax(int64_t totalPrice, uint8_t taxPct)
	{
		if (totalPrice <= 0 || taxPct == 0) return 0;
		return (totalPrice * static_cast<int64_t>(taxPct)) / 100;
	}

	int DecodeSancClient(const STRUCT_ITEM& it)
	{
		for (int i = 0; i < 3; ++i)
		{
			if (it.stEffect[i].cEffect == EF_SANC)
			{
				const int v = it.stEffect[i].cValue;
				if (v <= 9) return v;
				if (v >= 230 && v <= 253) return 10 + (v - 230) / 4;
				if (v > 253) return 15;
				return 9;
			}
		}
		return 0;
	}

	int GetItemStackAmountClient(const STRUCT_ITEM& it)
	{
		for (int i = 0; i < 3; ++i)
		{
			if (it.stEffect[i].cEffect == EF_AMOUNT)
				return std::max(1, static_cast<int>(it.stEffect[i].cValue));
		}
		return 1;
	}

	bool IsItemStackableClient(const STRUCT_ITEM& it)
	{
		const int idx = it.sIndex;
		if (idx == 412 || idx == 413 || idx == 419 || idx == 420 || (idx >= 2390 && idx <= 2419))
			return true;
		for (int i = 0; i < 3; ++i)
		{
			if (it.stEffect[i].cEffect == EF_AMOUNT)
				return true;
		}
		if (idx > 0 && idx < MAX_ITEMLIST && g_pItemList[idx].nPos == 0)
		{
			STRUCT_ITEM copy = it;
			const int vol = BASE_GetItemAbility(&copy, EF_VOLATILE);
			if (vol == 1 || vol == 4 || vol == 5 || vol == 6 || vol == 9 || vol == 15 || vol == 93 || vol == 94)
				return true;
		}
		return false;
	}

	bool IsMarketRestrictedClient(int16_t idx)
	{
		return idx <= 0 || idx >= MAX_ITEMLIST
			|| idx == 508 || idx == 3993 || idx == 747 || idx == 509 || idx == 522
			|| (idx >= 526 && idx <= 531) || idx == 446;
	}

	bool IsTradeableClient(const STRUCT_ITEM& it)
	{
		if (IsMarketRestrictedClient(it.sIndex))
			return false;
		STRUCT_ITEM copy = it;
		if (BASE_GetItemAbility(&copy, EF_NOTRADE) != 0 || BASE_GetItemAbility(&copy, EF_KEYID) != 0)
			return false;
		for (int i = 0; i < 3; ++i)
		{
			if (it.stEffect[i].cEffect == EF_QUEST)
				return false;
		}
		return true;
	}

	bool IsBuyOrderEligibleClient(int16_t idx)
	{
		if (IsMarketRestrictedClient(idx)) return false;
		if (g_pItemList[idx].Name[0] == '\0') return false;
		if (g_pItemList[idx].nPos != 0) return false;
		STRUCT_ITEM dummy{};
		dummy.sIndex = idx;
		if (BASE_GetItemAbility(&dummy, EF_NOTRADE) != 0 || BASE_GetItemAbility(&dummy, EF_KEYID) != 0)
			return false;
		return true;
	}

	ImVec4 ColorForSanc(int sanc)
	{
		if (sanc >= 15) return kColEpic;
		if (sanc >= 12) return kColGold;
		if (sanc >= 9) return kColInfo;
		return ImVec4(0.94f, 0.95f, 0.98f, 1.0f);
	}

	std::string FormatEffectSummary(const STRUCT_ITEM& it)
	{
		std::string out;
		auto append = [&](const char* label, int val, const char* suffix = "") {
			if (val <= 0) return;
			if (!out.empty()) out += "  ";
			char buf[40];
			std::snprintf(buf, sizeof(buf), "%s +%d%s", label, val, suffix);
			out += buf;
		};
		for (int i = 0; i < 3; ++i)
		{
			const int ef = it.stEffect[i].cEffect;
			const int val = it.stEffect[i].cValue;
			if (ef == 0 || ef == EF_SANC || ef == EF_AMOUNT) continue;
			switch (ef)
			{
			case EF_DAMAGE: case EF_DAMAGEADD: case EF_DAMAGE2: append("Dano", val); break;
			case EF_MAGIC: case EF_MAGICADD: append("Mag", val, "%"); break;
			case EF_CRITICAL: case EF_CRITICAL2: append("Crit", val, "%"); break;
			case EF_AC: case EF_ACADD: case EF_ACADD2: append("Def", val); break;
			case EF_HP: case EF_HPADD: case EF_HPADD2: append("HP", val); break;
			case EF_MP: case EF_MPADD: case EF_MPADD2: append("MP", val); break;
			case EF_ATTSPEED: append("Vel.Atq", val); break;
			case EF_RUNSPEED: append("Vel.Mov", val); break;
			case EF_RESISTALL: append("Res.All", val); break;
			default:
			{
				char buf[24];
				std::snprintf(buf, sizeof(buf), "Ef%d:%d", ef, val);
				if (!out.empty()) out += "  ";
				out += buf;
				break;
			}
			}
		}
		return out;
	}

	void RenderItemTooltip(const STRUCT_ITEM& it, int sanc, int qty, int64_t unitPrice)
	{
		ImGui::BeginTooltip();
		const std::string name = ItemDisplayNameUtf8(it.sIndex);
		if (sanc > 0)
			ImGui::TextColored(ColorForSanc(sanc), "%s +%d", name.c_str(), sanc);
		else
			ImGui::TextColored(ColorForSanc(0), "%s", name.c_str());

		if (qty > 1)
			ImGui::TextColored(kColMuted, "Quantidade: %dx", qty);
		if (it.sIndex > 0 && it.sIndex < MAX_ITEMLIST)
		{
			const auto& def = g_pItemList[it.sIndex];
			if (def.nReqLvl > 0)
				ImGui::TextColored(kColMuted, "Nv. req: %d  FOR:%d INT:%d DES:%d CON:%d",
					def.nReqLvl, def.nReqStr, def.nReqInt, def.nReqDex, def.nReqCon);
		}
		const std::string fx = FormatEffectSummary(it);
		if (!fx.empty())
		{
			ImGui::Separator();
			ImGui::TextColored(kColOk, "%s", fx.c_str());
		}
		if (unitPrice > 0)
		{
			ImGui::Separator();
			ImGui::TextColored(kColGold, "Unitário: %s Gold (%s)",
				FormatGoldDots(unitPrice).c_str(), FormatGoldShort(unitPrice).c_str());
			if (qty > 1)
				ImGui::TextColored(kColAmber, "Lote (%dx): %s Gold", qty, FormatGoldDots(unitPrice * qty).c_str());
		}
		ImGui::EndTooltip();
	}

	/// Retorna `0..4` se o jogador estiver em uma cidade/zona segura (`g_pGuildZone`), ou `-1` fora.
	int GetCurrentVillage()
	{
		if (!g_pCurrentScene || g_pCurrentScene->GetSceneType() != ESCENE_TYPE::ESCENE_FIELD)
			return -1;
		auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
		if (!pField->m_pMyHuman)
			return -1;
		const int tx = static_cast<int>(pField->m_pMyHuman->m_vecPosition.x);
		const int ty = static_cast<int>(pField->m_pMyHuman->m_vecPosition.y);
		for (int v = 0; v < 5; ++v)
		{
			if (tx >= g_pGuildZone[v].vx1 && tx <= g_pGuildZone[v].vx2
				&& ty >= g_pGuildZone[v].vy1 && ty <= g_pGuildZone[v].vy2)
				return v;
		}
		return pField->m_pMyHuman->IsInTown() ? 0 : -1;
	}

	std::string Utf8ToCp1252(const char* utf8)
	{
		std::string out;
		if (!utf8) return out;
		out.reserve(std::strlen(utf8));
		for (size_t i = 0; utf8[i] != '\0'; ++i)
		{
			const unsigned char b0 = static_cast<unsigned char>(utf8[i]);
			if (b0 < 0x80)
			{
				out.push_back(static_cast<char>(b0));
			}
			else if ((b0 == 0xC2 || b0 == 0xC3) && utf8[i + 1] != '\0')
			{
				const unsigned char b1 = static_cast<unsigned char>(utf8[++i]);
				const uint32_t cp = ((b0 & 0x1Fu) << 6) | (b1 & 0x3Fu);
				out.push_back(static_cast<char>(cp & 0xFFu));
			}
			else if ((b0 & 0xE0) == 0xE0 && utf8[i + 1] != '\0' && utf8[i + 2] != '\0')
			{
				i += 2;
				out.push_back('?');
			}
			else
			{
				out.push_back(static_cast<char>(b0));
			}
		}
		return out;
	}

	void PrintChatNotice(const char* text, unsigned int color)
	{
		if (!g_pCurrentScene || g_pCurrentScene->GetSceneType() != ESCENE_TYPE::ESCENE_FIELD)
			return;
		auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
		if (pField->m_pChatList)
		{
			const std::string cp1252 = Utf8ToCp1252(text);
			pField->m_pChatList->AddWrappedText(cp1252.c_str(), color, 280.0f);
		}
	}

	void CollectMatchingItemIds(const char* query, bool buyOrderOnly, std::vector<int16_t>& outIds)
	{
		outIds.clear();
		const std::string needle = FoldSearchKey(query);
		if (needle.empty())
			return;
		for (int idx = 1; idx < MAX_ITEMLIST && outIds.size() < kMaxSearchItems; ++idx)
		{
			if (g_pItemList[idx].Name[0] == '\0')
				continue;
			if (buyOrderOnly && !IsBuyOrderEligibleClient(static_cast<int16_t>(idx)))
				continue;
			const std::string hay = FoldSearchKey(g_pItemList[idx].Name);
			if (hay.find(needle) != std::string::npos)
				outIds.push_back(static_cast<int16_t>(idx));
		}
	}

	const char* StatusErrorText(uint8_t st)
	{
		switch (st)
		{
		case 1: return "Anúncio ou ordem não encontrado (já vendido/cancelado).";
		case 2: return "Gold insuficiente (Cofre + Inventário).";
		case 3: return "Limite de anúncios/ordens ativos atingido.";
		case 4: return "Parâmetros inválidos para esta operação.";
		case 5: return "Você não pode comprar ou atender sua própria oferta.";
		case 6: return "O item selecionado não corresponde à ordem de compra.";
		case 7: return "Inventário sem espaço livre para resgatar o item.";
		case 8: return "O Mercado Global só pode ser usado dentro de uma cidade.";
		case 9: return "Aguarde a operação anterior concluir (ou feche o trade ativo).";
		case 11: return "Saldo ultrapassaria o limite de 2.000.000.000 Gold do inventário/baú.";
		case 12: return "Este item não é negociável no Mercado Global.";
		default: return "Erro temporário no servidor de mercado. Tente novamente.";
		}
	}

	const char* DeliverySourceLabel(uint8_t k)
	{
		switch (k)
		{
		case 0: return "Compra";
		case 1: return "Ordem Atendida";
		case 2: return "Cancelado";
		default: return "Expirado";
		}
	}
} // namespace

MarketHub::MarketHub()
{
	Reset();
}

MarketHub::~MarketHub() = default;

void MarketHub::Reset()
{
	m_bVisible = false;
	m_bDashboardLoaded = false;
	m_bClaimAllActive = false;
	m_cityTaxPct = 5;
	m_walletBalance = 0;
	std::memset(m_toastMsg, 0, sizeof(m_toastMsg));
	m_toastError = false;
	m_toastExpireMs = 0;
	m_buyPage = 0;
	m_buyTotal = 0;
	m_listings.clear();
	m_boPage = 0;
	m_boTotal = 0;
	m_buyOrders.clear();
	m_myListings.clear();
	m_myBuyOrders.clear();
	m_myDeliveries.clear();
	m_myHistory.clear();
	m_priceStats = {};
	m_sellSelectedSlot = -1;
	m_sellLastStatsItem = 0;
	m_openBuyModal = false;
	m_openNewBoModal = false;
	m_openFillBoModal = false;
	m_openWalletModal = false;
}

void MarketHub::SetVisible(int bVisible)
{
	const bool next = (bVisible != 0);
	if (next == m_bVisible)
		return;
	m_bVisible = next;
	if (m_bVisible)
	{
		SendMyDashboard();
		SendBrowseListings(0);
		SendBrowseBuyOrders(0);
	}
}

void MarketHub::ToggleFromMenu(int bInTown)
{
	if (m_bVisible)
	{
		SetVisible(0);
		return;
	}
	if (!bInTown && GetCurrentVillage() < 0)
	{
		PrintChatNotice("[Mercado] O Mercado Global só pode ser aberto dentro de uma cidade (Armia, Azran, Erion, Gelo ou Noatun).", 0xFFFFAA33u);
		return;
	}
	SetVisible(1);
}

void MarketHub::SetToast(const char* text, bool isError)
{
	std::snprintf(m_toastMsg, sizeof(m_toastMsg), "%s", text ? text : "");
	m_toastError = isError;
	m_toastExpireMs = m_lastServerTime + 6000u;
}

// ---------------------------------------------------------------- Packet Senders

void MarketHub::SendBrowseListings(uint16_t page)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubBrowseListings);
	w.U32(m_nextReqId++);
	w.I8(static_cast<int8_t>(m_buyCategory));
	w.I8(static_cast<int8_t>(m_buyGrade));
	w.I8(static_cast<int8_t>(m_buyMinSanc));
	w.U8(static_cast<uint8_t>(m_buyStatKind));
	w.I32(m_buyStatMin);
	w.I64(ParseGoldInput(m_buyMaxPrice));
	w.U8(static_cast<uint8_t>(m_buySort));
	w.U16(page);

	if (m_buySearch[0] == '\0')
	{
		w.U8(0);
	}
	else
	{
		std::vector<int16_t> ids;
		CollectMatchingItemIds(m_buySearch, false, ids);
		if (ids.empty())
		{
			w.U8(kSearchEmptySentinel);
		}
		else
		{
			w.U8(static_cast<uint8_t>(ids.size()));
			for (int16_t id : ids) w.I16(id);
		}
	}
	w.Send();
}

void MarketHub::SendBrowseBuyOrders(uint16_t page)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubBrowseBuyOrders);
	w.U32(m_nextReqId++);
	w.I8(static_cast<int8_t>(m_boCategory));
	w.U16(page);

	if (m_boSearch[0] == '\0')
	{
		w.U8(0);
	}
	else
	{
		std::vector<int16_t> ids;
		CollectMatchingItemIds(m_boSearch, true, ids);
		if (ids.empty())
		{
			w.U8(kSearchEmptySentinel);
		}
		else
		{
			w.U8(static_cast<uint8_t>(ids.size()));
			for (int16_t id : ids) w.I16(id);
		}
	}
	w.Send();
}

void MarketHub::SendPriceStats(int16_t itemIndex, int8_t sancOpt)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubItemPriceStats);
	w.U32(m_nextReqId++);
	w.I16(itemIndex);
	w.I8(sancOpt);
	w.Send();
}

void MarketHub::SendMyDashboard()
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubMyDashboard);
	w.U32(m_nextReqId++);
	w.Send();
}

void MarketHub::SendCreateListing(uint8_t source, uint8_t slot, uint16_t qty, int64_t unitPrice, uint16_t durationHours)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubCreateListing);
	w.U32(m_nextReqId++);
	w.U8(source);
	w.U8(slot);
	w.U16(qty);
	w.I64(unitPrice);
	w.U16(durationHours);
	w.Send();
}

void MarketHub::SendBuyListing(int64_t listingId, uint16_t qty, int32_t extraGold)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubBuyListing);
	w.U32(m_nextReqId++);
	w.I64(listingId);
	w.U16(qty);
	w.I32(extraGold);
	w.Send();
}

void MarketHub::SendCancelListing(int64_t listingId)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubCancelListing);
	w.U32(m_nextReqId++);
	w.I64(listingId);
	w.Send();
}

void MarketHub::SendCreateBuyOrder(int16_t itemIndex, uint16_t qty, int64_t unitPrice, uint16_t durationHours, int32_t extraGold)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubCreateBuyOrder);
	w.U32(m_nextReqId++);
	w.I16(itemIndex);
	w.U16(qty);
	w.I64(unitPrice);
	w.U16(durationHours);
	w.I32(extraGold);
	w.Send();
}

void MarketHub::SendFillBuyOrder(int64_t orderId, uint8_t source, uint8_t slot, uint16_t qty)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubFillBuyOrder);
	w.U32(m_nextReqId++);
	w.I64(orderId);
	w.U8(source);
	w.U8(slot);
	w.U16(qty);
	w.Send();
}

void MarketHub::SendCancelBuyOrder(int64_t orderId)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubCancelBuyOrder);
	w.U32(m_nextReqId++);
	w.I64(orderId);
	w.Send();
}

void MarketHub::SendClaimDelivery(int64_t deliveryId)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubClaimDelivery);
	w.U32(m_nextReqId++);
	w.I64(deliveryId);
	w.Send();
}

void MarketHub::SendDepositGold(uint8_t source, int32_t amount)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubDepositGold);
	w.U32(m_nextReqId++);
	w.U8(source);
	w.I32(amount);
	w.Send();
}

void MarketHub::SendWithdrawGold(uint8_t dest, int32_t amount)
{
	const uint16_t cid = g_pObjectManager ? static_cast<uint16_t>(g_pObjectManager->m_dwCharID) : 0;
	WireWriter w(MSG_MarketReq_Opcode, cid);
	w.U8(kSubWithdrawGold);
	w.U32(m_nextReqId++);
	w.U8(dest);
	w.I32(amount);
	w.Send();
}

// ---------------------------------------------------------------- Packet Receiver

void MarketHub::OnPacketMarketResp(const MSG_STANDARD* pStd)
{
	if (!pStd || pStd->Size < 28)
		return;

	WireReader r;
	r.data = reinterpret_cast<const uint8_t*>(pStd);
	r.len = static_cast<size_t>(pStd->Size);
	r.pos = 12;

	uint8_t subOp = 0, status = 0, taxPct = 5, reserved = 0;
	uint32_t reqId = 0;
	int64_t wallet = -1;
	if (!r.U8(subOp) || !r.U8(status) || !r.U8(taxPct) || !r.U8(reserved) || !r.U32(reqId) || !r.I64(wallet))
		return;

	if (taxPct > 0)
		m_cityTaxPct = taxPct;
	if (wallet >= 0)
		m_walletBalance = wallet;

	if (subOp == kSubNotifyPush)
	{
		uint8_t kind = 0, sanc = 0;
		int16_t itemIdx = 0;
		uint16_t qty = 0;
		int64_t amt = 0;
		if (r.U8(kind) && r.U8(sanc) && r.I16(itemIdx) && r.U16(qty) && r.I64(amt))
		{
			char msg[192];
			const std::string name = ItemDisplayNameUtf8(itemIdx);
			if (kind == 0)
				std::snprintf(msg, sizeof(msg), "Venda concluída: %ux %s (+%s Gold no Cofre)!",
					qty, name.c_str(), FormatGoldShort(amt).c_str());
			else
				std::snprintf(msg, sizeof(msg), "Ordem de Compra atendida: %ux %s pronto em Resgates!",
					qty, name.c_str());
			SetToast(msg, false);
			if (m_bVisible)
				SendMyDashboard();
		}
		return;
	}

	if (status != 0)
	{
		m_bClaimAllActive = false;
		SetToast(StatusErrorText(status), true);
		return;
	}

	switch (subOp)
	{
	case kSubBrowseListings:
	{
		uint32_t total = 0;
		uint16_t page = 0, count = 0;
		if (!r.U32(total) || !r.U16(page) || !r.U16(count)) return;
		m_buyTotal = total;
		m_buyPage = page;
		m_listings.clear();
		m_listings.reserve(count);
		for (uint16_t i = 0; i < count; ++i)
		{
			ListingEntry e{};
			if (!ReadListingWire(r, e)) break;
			m_listings.push_back(e);
		}
		break;
	}
	case kSubBrowseBuyOrders:
	{
		uint32_t total = 0;
		uint16_t page = 0, count = 0;
		if (!r.U32(total) || !r.U16(page) || !r.U16(count)) return;
		m_boTotal = total;
		m_boPage = page;
		m_buyOrders.clear();
		m_buyOrders.reserve(count);
		for (uint16_t i = 0; i < count; ++i)
		{
			BuyOrderEntry e{};
			if (!ReadBuyOrderWire(r, e)) break;
			m_buyOrders.push_back(e);
		}
		break;
	}
	case kSubItemPriceStats:
	{
		PriceStatsData st{};
		uint8_t pad = 0;
		uint16_t rc = 0;
		if (!r.I16(st.itemIndex) || !r.I8(st.sancFilter) || !r.U8(pad)
			|| !r.I64(st.lowestActivePrice) || !r.U32(st.activeListingCount)
			|| !r.I64(st.highestBuyOrderPrice) || !r.I64(st.highestBuyOrderId)
			|| !r.U32(st.highestBuyOrderRemaining) || !r.I64(st.avgPrice7d)
			|| !r.I64(st.avgPrice30d) || !r.U32(st.volume7d) || !r.U16(rc))
			return;
		st.recentSales.reserve(rc);
		for (uint16_t i = 0; i < rc; ++i)
		{
			SaleHistoryEntry h{};
			if (!ReadSaleHistoryWire(r, h)) break;
			st.recentSales.push_back(h);
		}
		st.valid = true;
		m_priceStats = std::move(st);
		break;
	}
	case kSubMyDashboard:
	{
		uint16_t nl = 0, nb = 0, nd = 0, nh = 0;
		if (!r.U16(nl) || !r.U16(nb) || !r.U16(nd) || !r.U16(nh)) return;
		m_myListings.clear(); m_myListings.reserve(nl);
		for (uint16_t i = 0; i < nl; ++i) { ListingEntry e{}; if (!ReadListingWire(r, e)) break; m_myListings.push_back(e); }
		m_myBuyOrders.clear(); m_myBuyOrders.reserve(nb);
		for (uint16_t i = 0; i < nb; ++i) { BuyOrderEntry e{}; if (!ReadBuyOrderWire(r, e)) break; m_myBuyOrders.push_back(e); }
		m_myDeliveries.clear(); m_myDeliveries.reserve(nd);
		for (uint16_t i = 0; i < nd; ++i) { DeliveryEntry e{}; if (!ReadDeliveryWire(r, e)) break; m_myDeliveries.push_back(e); }
		m_myHistory.clear(); m_myHistory.reserve(nh);
		for (uint16_t i = 0; i < nh; ++i) { SaleHistoryEntry e{}; if (!ReadSaleHistoryWire(r, e)) break; m_myHistory.push_back(e); }
		m_bDashboardLoaded = true;
		if (m_bClaimAllActive)
		{
			if (!m_myDeliveries.empty())
				SendClaimDelivery(m_myDeliveries.front().id);
			else
			{
				m_bClaimAllActive = false;
				SetToast("Todos os itens disponíveis foram resgatados!", false);
			}
		}
		break;
	}
	case kSubCreateListing:
		SetToast("Anúncio publicado no Mercado Global!", false);
		m_sellSelectedSlot = -1;
		SendMyDashboard();
		SendBrowseListings(m_buyPage);
		break;
	case kSubBuyListing:
		SetToast("Compra concluída! Resgate o item na aba 'Meus Anúncios & Resgates'.", false);
		SendMyDashboard();
		SendBrowseListings(m_buyPage);
		break;
	case kSubCancelListing:
		SetToast("Anúncio cancelado. Item devolvido para 'Resgates'.", false);
		SendMyDashboard();
		SendBrowseListings(m_buyPage);
		break;
	case kSubCreateBuyOrder:
		SetToast("Ordem de Compra criada! Gold reservado em custódia.", false);
		SendMyDashboard();
		SendBrowseBuyOrders(m_boPage);
		break;
	case kSubFillBuyOrder:
		SetToast("Venda instantânea concluída! Gold creditado no Cofre do Mercado.", false);
		m_sellSelectedSlot = -1;
		SendMyDashboard();
		SendBrowseBuyOrders(m_boPage);
		break;
	case kSubCancelBuyOrder:
		SetToast("Ordem cancelada. Saldo restante estornado para o Cofre.", false);
		SendMyDashboard();
		SendBrowseBuyOrders(m_boPage);
		break;
	case kSubClaimDelivery:
		if (!m_bClaimAllActive)
			SetToast("Item resgatado para o seu inventário!", false);
		SendMyDashboard();
		break;
	case kSubDepositGold:
		SetToast("Depósito realizado no Cofre do Mercado!", false);
		SendMyDashboard();
		break;
	case kSubWithdrawGold:
		SetToast("Saque concluído do Cofre do Mercado!", false);
		SendMyDashboard();
		break;
	default:
		break;
	}
}

// ---------------------------------------------------------------- Rendering

void MarketHub::RenderImGui(unsigned int dwServerTime)
{
	m_lastServerTime = dwServerTime;
	if (!g_pDevice)
		return;

	if (!m_bVisible)
		return;

	const int village = GetCurrentVillage();
	const float screenW = static_cast<float>(g_pDevice->m_dwScreenWidth);
	const float screenH = static_cast<float>(g_pDevice->m_dwScreenHeight);
	const float initW = std::min(900.0f, std::max(720.0f, screenW - 48.0f));
	const float initH = std::min(590.0f, std::max(450.0f, screenH - 96.0f));
	ImGui::SetNextWindowSize(ImVec2(initW, initH), ImGuiCond_FirstUseEver);
	ImGui::SetNextWindowSizeConstraints(ImVec2(720.0f, 440.0f), ImVec2(screenW - 20.0f, screenH - 20.0f));
	ImGui::SetNextWindowPos(ImVec2(screenW * 0.5f, screenH * 0.5f), ImGuiCond_FirstUseEver, ImVec2(0.5f, 0.5f));

	bool openFlag = true;
	if (ImGui::Begin("Mercado Global [F6]###MarketHubWindow", &openFlag, ImGuiWindowFlags_NoCollapse))
	{
		MmoStyle::DecorateWindowFrame();
		RenderHeaderBar(village, dwServerTime);

		if (village < 0)
		{
			ImGui::PushStyleColor(ImGuiCol_Text, kColErr);
			ImGui::TextWrapped("Você saiu da cidade. Retorne para Armia, Azran, Erion, Gelo ou Noatun para negociar no Mercado Global.");
			ImGui::PopStyleColor();
			ImGui::Separator();
		}

		if (ImGui::BeginTabBar("MarketMainTabs"))
		{
			if (ImGui::BeginTabItem("Comprar"))
			{
				RenderBuyTab(village);
				ImGui::EndTabItem();
			}
			if (ImGui::BeginTabItem("Vender"))
			{
				RenderSellTab(village);
				ImGui::EndTabItem();
			}
			if (ImGui::BeginTabItem("Ordens de Compra"))
			{
				RenderBuyOrdersTab(village);
				ImGui::EndTabItem();
			}
			char myTabLabel[64];
			if (!m_myDeliveries.empty())
				std::snprintf(myTabLabel, sizeof(myTabLabel), "Meus Anúncios & Resgates (%zu)###MyMarketTab", m_myDeliveries.size());
			else
				std::snprintf(myTabLabel, sizeof(myTabLabel), "Meus Anúncios & Resgates###MyMarketTab");
			if (ImGui::BeginTabItem(myTabLabel))
			{
				RenderMyTab(village);
				ImGui::EndTabItem();
			}
			ImGui::EndTabBar();
		}

		RenderModals(village);
	}
	ImGui::End();

	if (!openFlag)
		SetVisible(0);
}

void MarketHub::RenderHeaderBar(int village, unsigned int dwServerTime)
{
	const char* cityName = (village >= 0 && village < 5) ? kCityNames[village] : "Fora de Cidade";
	const int64_t invCoin = g_pObjectManager ? static_cast<int64_t>(g_pObjectManager->m_stMobData.Coin) : 0;
	const int64_t cargoCoin = g_pObjectManager ? static_cast<int64_t>(g_pObjectManager->m_nCargoCoin) : 0;
	const bool showToast = (m_toastMsg[0] != '\0' && dwServerTime < m_toastExpireMs);

	if (MmoStyle::BeginBanner("##MarketHeaderBanner", showToast ? 82.0f : 62.0f))
	{
		ImGui::TextColored(village >= 0 ? kColGold : kColErr, "%s", cityName);
		ImGui::SameLine();
		ImGui::TextColored(kColMuted, "• Imposto da Cidade: %u%% na venda (revertido à guilda)", m_cityTaxPct);

		ImGui::SameLine(ImGui::GetContentRegionAvail().x - 86.0f);
		if (ImGui::SmallButton("Atualizar"))
		{
			SendMyDashboard();
			SendBrowseListings(m_buyPage);
			SendBrowseBuyOrders(m_boPage);
		}

		// Segunda linha: Cofre + Inventário + Baú + botões Depositar/Sacar
		ImGui::TextColored(kColGold, "Cofre do Mercado: %s Gold (%s)",
			FormatGoldDots(m_walletBalance).c_str(), FormatGoldShort(m_walletBalance).c_str());
		ImGui::SameLine(0.0f, 12.0f);
		if (ImGui::SmallButton("+ Depositar"))
		{
			m_openWalletModal = true;
			m_walletModalWithdraw = false;
			m_walletModalSource = 0;
			m_walletAmountBuf[0] = '\0';
		}
		ImGui::SameLine();
		if (ImGui::SmallButton("- Sacar"))
		{
			m_openWalletModal = true;
			m_walletModalWithdraw = true;
			m_walletModalSource = 0;
			m_walletAmountBuf[0] = '\0';
		}
		ImGui::SameLine(0.0f, 16.0f);
		ImGui::TextColored(kColMuted, "Inv: %s | Baú: %s",
			FormatGoldShort(invCoin).c_str(), FormatGoldShort(cargoCoin).c_str());

		if (showToast)
		{
			ImGui::TextColored(m_toastError ? kColErr : kColOk, "%s", m_toastMsg);
		}
	}
	MmoStyle::EndBanner();
	MmoStyle::Divider(2.0f, 4.0f);
}

// ---------------------------------------------------------------- Tab 1: Comprar

void MarketHub::RenderBuyTab(int village)
{
	bool triggerSearch = false;

	ImGui::SetNextItemWidth(220.0f);
	if (ImGui::InputTextWithHint("##BuySearch", "Buscar item pelo nome...", m_buySearch, sizeof(m_buySearch),
		ImGuiInputTextFlags_EnterReturnsTrue))
		triggerSearch = true;

	ImGui::SameLine();
	int catIdx = m_buyCategory + 1;
	ImGui::SetNextItemWidth(115.0f);
	if (ImGui::Combo("##BuyCat", &catIdx, kCategoryNames, 8))
	{
		m_buyCategory = catIdx - 1;
		triggerSearch = true;
	}

	ImGui::SameLine();
	int gradeIdx = (m_buyGrade < 1) ? 0 : m_buyGrade;
	ImGui::SetNextItemWidth(92.0f);
	if (ImGui::Combo("##BuyGrade", &gradeIdx, kGradeNames, 7))
	{
		m_buyGrade = (gradeIdx == 0) ? -1 : gradeIdx;
		triggerSearch = true;
	}

	ImGui::SameLine();
	ImGui::SetNextItemWidth(85.0f);
	const char* sancPreview = (m_buyMinSanc < 0) ? "Ref. ≥ *" : nullptr;
	char sancBuf[16];
	if (!sancPreview)
	{
		std::snprintf(sancBuf, sizeof(sancBuf), "Ref. ≥ +%d", m_buyMinSanc);
		sancPreview = sancBuf;
	}
	if (ImGui::BeginCombo("##BuySanc", sancPreview))
	{
		if (ImGui::Selectable("Qualquer", m_buyMinSanc < 0)) { m_buyMinSanc = -1; triggerSearch = true; }
		for (int s = 0; s <= 15; ++s)
		{
			char opt[16];
			std::snprintf(opt, sizeof(opt), "+%d ou mais", s);
			if (ImGui::Selectable(opt, m_buyMinSanc == s)) { m_buyMinSanc = s; triggerSearch = true; }
		}
		ImGui::EndCombo();
	}

	ImGui::SameLine();
	ImGui::SetNextItemWidth(135.0f);
	if (ImGui::Combo("##BuySort", &m_buySort, kSortNames, 4))
		triggerSearch = true;

	// Linha 2 de filtros: Adicional + mínimo + Preço máx + Buscar/Limpar
	ImGui::SetNextItemWidth(110.0f);
	if (ImGui::Combo("Adic.##BuyStat", &m_buyStatKind, kStatNames, 7))
		triggerSearch = true;
	ImGui::SameLine();
	ImGui::SetNextItemWidth(72.0f);
	if (ImGui::InputInt("≥##BuyStatMin", &m_buyStatMin, 0, 0))
		m_buyStatMin = std::max(0, m_buyStatMin);

	ImGui::SameLine(0.0f, 14.0f);
	ImGui::SetNextItemWidth(130.0f);
	if (ImGui::InputTextWithHint("##BuyMaxPrice", "Preço máx (ex: 500kk)", m_buyMaxPrice, sizeof(m_buyMaxPrice),
		ImGuiInputTextFlags_EnterReturnsTrue))
		triggerSearch = true;

	ImGui::SameLine();
	if (ImGui::Button("Buscar"))
		triggerSearch = true;
	ImGui::SameLine();
	if (ImGui::Button("Limpar"))
	{
		m_buySearch[0] = '\0';
		m_buyCategory = -1;
		m_buyGrade = -1;
		m_buyMinSanc = -1;
		m_buyStatKind = 0;
		m_buyStatMin = 0;
		m_buyMaxPrice[0] = '\0';
		m_buySort = 0;
		triggerSearch = true;
	}

	if (triggerSearch)
		SendBrowseListings(0);

	ImGui::Spacing();
	const float footerH = 34.0f;
	const ImGuiTableFlags tflags = ImGuiTableFlags_BordersInnerH | ImGuiTableFlags_RowBg |
		ImGuiTableFlags_ScrollY | ImGuiTableFlags_SizingStretchProp;

	if (ImGui::BeginTable("MarketListingsTbl", 6, tflags, ImVec2(0.0f, ImGui::GetContentRegionAvail().y - footerH)))
	{
		ImGui::TableSetupScrollFreeze(0, 1);
		ImGui::TableSetupColumn("Item", ImGuiTableColumnFlags_WidthStretch, 2.2f);
		ImGui::TableSetupColumn("Atributos", ImGuiTableColumnFlags_WidthStretch, 2.0f);
		ImGui::TableSetupColumn("Preço Unit.", ImGuiTableColumnFlags_WidthFixed, 128.0f);
		ImGui::TableSetupColumn("Vendedor", ImGuiTableColumnFlags_WidthFixed, 108.0f);
		ImGui::TableSetupColumn("Restante", ImGuiTableColumnFlags_WidthFixed, 68.0f);
		ImGui::TableSetupColumn("Ação", ImGuiTableColumnFlags_WidthFixed, 82.0f);
		ImGui::TableHeadersRow();

		for (size_t i = 0; i < m_listings.size(); ++i)
		{
			const auto& row = m_listings[i];
			ImGui::TableNextRow();
			ImGui::PushID(static_cast<int>(i));

			ImGui::TableSetColumnIndex(0);
			const std::string name = ItemDisplayNameUtf8(row.item.sIndex);
			char label[128];
			if (row.sanc > 0)
				std::snprintf(label, sizeof(label), "%s +%u", name.c_str(), row.sanc);
			else if (row.isStackable || row.qtyLeft > 1)
				std::snprintf(label, sizeof(label), "%s (x%u)", name.c_str(), row.qtyLeft);
			else
				std::snprintf(label, sizeof(label), "%s", name.c_str());

			ImGui::TextColored(ColorForSanc(row.sanc), "%s", label);
			if (ImGui::IsItemHovered())
				RenderItemTooltip(row.item, row.sanc, row.qtyLeft, row.unitPrice);

			ImGui::TableSetColumnIndex(1);
			const std::string fx = FormatEffectSummary(row.item);
			ImGui::TextColored(fx.empty() ? kColMuted : kColOk, "%s", fx.empty() ? "-" : fx.c_str());

			ImGui::TableSetColumnIndex(2);
			ImGui::TextColored(kColGold, "%s", FormatGoldShort(row.unitPrice).c_str());
			if (ImGui::IsItemHovered())
				ImGui::SetTooltip("%s Gold", FormatGoldDots(row.unitPrice).c_str());

			ImGui::TableSetColumnIndex(3);
			ImGui::TextUnformatted(row.sellerName);

			ImGui::TableSetColumnIndex(4);
			ImGui::TextColored(kColMuted, "%s", FormatDurationShort(row.expiresInSecs).c_str());

			ImGui::TableSetColumnIndex(5);
			ImGui::BeginDisabled(village < 0);
			if (ImGui::SmallButton("Comprar"))
			{
				m_modalListing = row;
				m_modalBuyQty = row.isStackable ? static_cast<int>(row.qtyLeft) : 1;
				m_openBuyModal = true;
			}
			ImGui::EndDisabled();

			ImGui::PopID();
		}
		ImGui::EndTable();
	}

	// Paginação
	const uint32_t totalPages = (m_buyTotal + 19) / 20;
	ImGui::BeginDisabled(m_buyPage == 0);
	if (ImGui::SmallButton("< Anterior"))
		SendBrowseListings(m_buyPage - 1);
	ImGui::EndDisabled();
	ImGui::SameLine();
	ImGui::TextColored(kColMuted, "Página %u de %u  (%u anúncios ativos)",
		m_buyPage + 1, std::max(1u, totalPages), m_buyTotal);
	ImGui::SameLine();
	ImGui::BeginDisabled(m_buyPage + 1 >= totalPages);
	if (ImGui::SmallButton("Próxima >"))
		SendBrowseListings(m_buyPage + 1);
	ImGui::EndDisabled();
}

// ---------------------------------------------------------------- Tab 2: Vender

void MarketHub::RenderSellTab(int village)
{
	if (!g_pObjectManager)
		return;

	const float totalW = ImGui::GetContentRegionAvail().x;
	const float leftW = totalW * 0.44f;

	ImGui::BeginChild("MarketSellLeft", ImVec2(leftW, 0.0f), true);
	if (ImGui::RadioButton("Inventário", m_sellSource == 0)) { m_sellSource = 0; m_sellSelectedSlot = -1; }
	ImGui::SameLine();
	if (ImGui::RadioButton("Baú (Cargo)", m_sellSource == 1)) { m_sellSource = 1; m_sellSelectedSlot = -1; }
	ImGui::Separator();

	const STRUCT_ITEM* items = (m_sellSource == 0) ? g_pObjectManager->m_stMobData.Carry : g_pObjectManager->m_stItemCargo;
	const int maxSlots = (m_sellSource == 0) ? 60 : 128;

	int shown = 0;
	for (int s = 0; s < maxSlots; ++s)
	{
		const STRUCT_ITEM& it = items[s];
		if (it.sIndex <= 0 || !IsTradeableClient(it))
			continue;
		++shown;
		const int sanc = DecodeSancClient(it);
		const int qty = IsItemStackableClient(it) ? GetItemStackAmountClient(it) : 1;
		const std::string name = ItemDisplayNameUtf8(it.sIndex);
		char line[140];
		if (sanc > 0)
			std::snprintf(line, sizeof(line), "[%02d] %s +%d", s + 1, name.c_str(), sanc);
		else if (qty > 1)
			std::snprintf(line, sizeof(line), "[%02d] %s x%d", s + 1, name.c_str(), qty);
		else
			std::snprintf(line, sizeof(line), "[%02d] %s", s + 1, name.c_str());

		const bool selected = (m_sellSelectedSlot == s);
		ImGui::PushStyleColor(ImGuiCol_Text, ColorForSanc(sanc));
		if (ImGui::Selectable(line, selected))
		{
			m_sellSelectedSlot = s;
			m_sellQty = qty;
			const int8_t sancOpt = IsItemStackableClient(it) ? -1 : static_cast<int8_t>(sanc);
			if (m_sellLastStatsItem != it.sIndex || m_sellLastStatsSanc != sancOpt)
			{
				m_sellLastStatsItem = it.sIndex;
				m_sellLastStatsSanc = sancOpt;
				SendPriceStats(it.sIndex, sancOpt);
			}
		}
		ImGui::PopStyleColor();
		if (ImGui::IsItemHovered())
			RenderItemTooltip(it, sanc, qty, 0);
	}
	if (shown == 0)
		ImGui::TextColored(kColMuted, "Nenhum item negociável encontrado aqui.");
	ImGui::EndChild();

	ImGui::SameLine();

	ImGui::BeginChild("MarketSellRight", ImVec2(0.0f, 0.0f), true);
	if (m_sellSelectedSlot < 0 || m_sellSelectedSlot >= maxSlots || items[m_sellSelectedSlot].sIndex <= 0)
	{
		ImGui::TextColored(kColMuted, "Selecione um item à esquerda para ver o histórico de preços e criar um anúncio.");
		ImGui::EndChild();
		return;
	}

	const STRUCT_ITEM& sel = items[m_sellSelectedSlot];
	const int sanc = DecodeSancClient(sel);
	const bool stackable = IsItemStackableClient(sel);
	const int availQty = stackable ? GetItemStackAmountClient(sel) : 1;
	m_sellQty = std::clamp(m_sellQty, 1, availQty);

	const std::string name = ItemDisplayNameUtf8(sel.sIndex);
	if (sanc > 0)
		ImGui::TextColored(ColorForSanc(sanc), "%s +%d", name.c_str(), sanc);
	else
		ImGui::TextColored(ColorForSanc(0), "%s (disponível: %d)", name.c_str(), availQty);

	const std::string fx = FormatEffectSummary(sel);
	if (!fx.empty())
		ImGui::TextColored(kColOk, "%s", fx.c_str());

	ImGui::Separator();
	ImGui::TextColored(kColGold, "Inteligência de Preço");

	if (m_priceStats.valid && m_priceStats.itemIndex == sel.sIndex)
	{
		ImGui::Text("Menor anúncio ativo: %s (%u ativos)",
			m_priceStats.lowestActivePrice > 0 ? FormatGoldDots(m_priceStats.lowestActivePrice).c_str() : "Nenhum",
			m_priceStats.activeListingCount);
		ImGui::Text("Média 7d: %s  |  Média 30d: %s  (vol 7d: %u)",
			m_priceStats.avgPrice7d > 0 ? FormatGoldShort(m_priceStats.avgPrice7d).c_str() : "-",
			m_priceStats.avgPrice30d > 0 ? FormatGoldShort(m_priceStats.avgPrice30d).c_str() : "-",
			m_priceStats.volume7d);

		// Venda instantânea em Ordem de Compra (se aplicável)
		if (IsBuyOrderEligibleClient(sel.sIndex) && m_priceStats.highestBuyOrderId > 0 && m_priceStats.highestBuyOrderPrice > 0)
		{
			const int maxInstant = std::min(availQty, static_cast<int>(m_priceStats.highestBuyOrderRemaining));
			if (maxInstant > 0)
			{
				const int sellNowQty = std::min(m_sellQty, maxInstant);
				const int64_t gross = m_priceStats.highestBuyOrderPrice * sellNowQty;
				const int64_t net = gross - CalcSalesTax(gross, m_cityTaxPct);
				ImGui::Spacing();
				ImGui::PushStyleColor(ImGuiCol_ChildBg, ImVec4(0.10f, 0.22f, 0.14f, 0.65f));
				ImGui::BeginChild("InstantSellBox", ImVec2(0.0f, 64.0f), true);
				ImGui::TextColored(kColOk, "Venda Instantânea disponível! (Ordem #%lld)",
					static_cast<long long>(m_priceStats.highestBuyOrderId));
				ImGui::Text("Melhor oferta: %s/un (restam %u) • Recebe líquido: %s",
					FormatGoldShort(m_priceStats.highestBuyOrderPrice).c_str(),
					m_priceStats.highestBuyOrderRemaining,
					FormatGoldShort(net).c_str());
				ImGui::SameLine();
				ImGui::BeginDisabled(village < 0);
				if (ImGui::SmallButton("Vender Agora"))
				{
					SendFillBuyOrder(
						m_priceStats.highestBuyOrderId,
						static_cast<uint8_t>(m_sellSource),
						static_cast<uint8_t>(m_sellSelectedSlot),
						static_cast<uint16_t>(sellNowQty));
				}
				ImGui::EndDisabled();
				ImGui::EndChild();
				ImGui::PopStyleColor();
			}
		}

		if (!m_priceStats.recentSales.empty())
		{
			ImGui::Spacing();
			ImGui::TextColored(kColMuted, "Últimas vendas:");
			const size_t lim = std::min<size_t>(5, m_priceStats.recentSales.size());
			for (size_t i = 0; i < lim; ++i)
			{
				const auto& s = m_priceStats.recentSales[i];
				ImGui::TextColored(kColMuted, "  • %ux por %s/un (%s atrás)",
					s.quantity, FormatGoldShort(s.unitPrice).c_str(), FormatDurationShort(s.ageSecs).c_str());
			}
		}
	}
	else
	{
		ImGui::TextColored(kColMuted, "Carregando estatísticas de mercado...");
	}

	ImGui::Separator();
	ImGui::TextColored(kColGold, "Anunciar a Preço Fixo");

	if (stackable)
	{
		ImGui::SetNextItemWidth(120.0f);
		ImGui::InputInt("Quantidade", &m_sellQty);
		m_sellQty = std::clamp(m_sellQty, 1, availQty);
	}

	ImGui::SetNextItemWidth(200.0f);
	ImGui::InputTextWithHint("Preço Unitário", "ex: 50kk ou 2.5bi", m_sellPriceBuf, sizeof(m_sellPriceBuf));

	if (m_priceStats.valid && m_priceStats.itemIndex == sel.sIndex)
	{
		if (m_priceStats.lowestActivePrice > 0)
		{
			if (ImGui::SmallButton("-5% menor"))
			{
				const int64_t v = std::max(1LL, (m_priceStats.lowestActivePrice * 95) / 100);
				std::snprintf(m_sellPriceBuf, sizeof(m_sellPriceBuf), "%lld", static_cast<long long>(v));
			}
			ImGui::SameLine();
			if (ImGui::SmallButton("Igual menor"))
				std::snprintf(m_sellPriceBuf, sizeof(m_sellPriceBuf), "%lld", static_cast<long long>(m_priceStats.lowestActivePrice));
			ImGui::SameLine();
		}
		if (m_priceStats.avgPrice7d > 0)
		{
			if (ImGui::SmallButton("Média 7d"))
				std::snprintf(m_sellPriceBuf, sizeof(m_sellPriceBuf), "%lld", static_cast<long long>(m_priceStats.avgPrice7d));
		}
	}

	ImGui::Text("Duração:");
	for (int d = 0; d < 3; ++d)
	{
		ImGui::SameLine();
		if (ImGui::RadioButton(kDurationLabels[d], m_sellDurationIdx == d))
			m_sellDurationIdx = d;
	}

	const int64_t unitPrice = ParseGoldInput(m_sellPriceBuf);
	const int64_t grossTotal = unitPrice * static_cast<int64_t>(m_sellQty);
	const int64_t tax = CalcSalesTax(grossTotal, m_cityTaxPct);
	const int64_t net = std::max(0LL, grossTotal - tax);

	if (unitPrice > 0)
	{
		ImGui::Spacing();
		ImGui::Text("Total Bruto: %s Gold (%s)", FormatGoldDots(grossTotal).c_str(), FormatGoldShort(grossTotal).c_str());
		ImGui::TextColored(kColMuted, "Imposto da Cidade (%u%% na venda): %s Gold", m_cityTaxPct, FormatGoldDots(tax).c_str());
		ImGui::TextColored(kColOk, "Você recebe líquido no Cofre: %s Gold", FormatGoldDots(net).c_str());
	}

	ImGui::Spacing();
	const bool canPublish = (village >= 0 && unitPrice > 0);
	ImGui::BeginDisabled(!canPublish);
	if (MmoStyle::PrimaryButton("Publicar Anúncio", ImVec2(190.0f, 32.0f)))
	{
		SendCreateListing(
			static_cast<uint8_t>(m_sellSource),
			static_cast<uint8_t>(m_sellSelectedSlot),
			static_cast<uint16_t>(m_sellQty),
			unitPrice,
			kDurationHours[m_sellDurationIdx]);
	}
	ImGui::EndDisabled();

	ImGui::EndChild();
}

// ---------------------------------------------------------------- Tab 3: Ordens de Compra

void MarketHub::RenderBuyOrdersTab(int village)
{
	bool trigger = false;
	ImGui::SetNextItemWidth(220.0f);
	if (ImGui::InputTextWithHint("##BoSearch", "Buscar material/consumível...", m_boSearch, sizeof(m_boSearch),
		ImGuiInputTextFlags_EnterReturnsTrue))
		trigger = true;
	ImGui::SameLine();
	int catIdx = m_boCategory + 1;
	ImGui::SetNextItemWidth(120.0f);
	if (ImGui::Combo("##BoCat", &catIdx, kCategoryNames, 8))
	{
		m_boCategory = catIdx - 1;
		trigger = true;
	}
	ImGui::SameLine();
	if (ImGui::Button("Buscar##Bo"))
		trigger = true;

	ImGui::SameLine(ImGui::GetContentRegionAvail().x - 180.0f);
	ImGui::BeginDisabled(village < 0);
	if (MmoStyle::PrimaryButton("+ Nova Ordem de Compra", ImVec2(178.0f, 26.0f)))
		m_openNewBoModal = true;
	ImGui::EndDisabled();

	if (trigger)
		SendBrowseBuyOrders(0);

	ImGui::Spacing();
	const float footerH = 34.0f;
	const ImGuiTableFlags tflags = ImGuiTableFlags_BordersInnerH | ImGuiTableFlags_RowBg |
		ImGuiTableFlags_ScrollY | ImGuiTableFlags_SizingStretchProp;

	if (ImGui::BeginTable("MarketBuyOrdersTbl", 6, tflags, ImVec2(0.0f, ImGui::GetContentRegionAvail().y - footerH)))
	{
		ImGui::TableSetupScrollFreeze(0, 1);
		ImGui::TableSetupColumn("Item", ImGuiTableColumnFlags_WidthStretch, 2.2f);
		ImGui::TableSetupColumn("Progresso", ImGuiTableColumnFlags_WidthFixed, 100.0f);
		ImGui::TableSetupColumn("Oferta Unit.", ImGuiTableColumnFlags_WidthFixed, 128.0f);
		ImGui::TableSetupColumn("Comprador", ImGuiTableColumnFlags_WidthFixed, 110.0f);
		ImGui::TableSetupColumn("Restante", ImGuiTableColumnFlags_WidthFixed, 68.0f);
		ImGui::TableSetupColumn("Ação", ImGuiTableColumnFlags_WidthFixed, 92.0f);
		ImGui::TableHeadersRow();

		for (size_t i = 0; i < m_buyOrders.size(); ++i)
		{
			const auto& o = m_buyOrders[i];
			ImGui::TableNextRow();
			ImGui::PushID(static_cast<int>(i));

			ImGui::TableSetColumnIndex(0);
			ImGui::TextColored(kColInfo, "%s", ItemDisplayNameUtf8(o.itemIndex).c_str());

			ImGui::TableSetColumnIndex(1);
			const int rem = std::max(0, static_cast<int>(o.quantity) - static_cast<int>(o.quantityFilled));
			ImGui::Text("%u / %u", o.quantityFilled, o.quantity);

			ImGui::TableSetColumnIndex(2);
			ImGui::TextColored(kColGold, "%s", FormatGoldShort(o.unitPrice).c_str());
			if (ImGui::IsItemHovered())
				ImGui::SetTooltip("%s Gold por unidade", FormatGoldDots(o.unitPrice).c_str());

			ImGui::TableSetColumnIndex(3);
			ImGui::TextUnformatted(o.buyerName);

			ImGui::TableSetColumnIndex(4);
			ImGui::TextColored(kColMuted, "%s", FormatDurationShort(o.expiresInSecs).c_str());

			// Localiza se o jogador possui o item no inventário ou baú
			int foundSrc = -1, foundSlot = -1, foundAvail = 0;
			if (g_pObjectManager && rem > 0)
			{
				for (int s = 0; s < 60; ++s)
				{
					const auto& it = g_pObjectManager->m_stMobData.Carry[s];
					if (it.sIndex == o.itemIndex && IsTradeableClient(it))
					{
						foundSrc = 0; foundSlot = s; foundAvail = GetItemStackAmountClient(it); break;
					}
				}
				if (foundSlot < 0)
				{
					for (int s = 0; s < 128; ++s)
					{
						const auto& it = g_pObjectManager->m_stItemCargo[s];
						if (it.sIndex == o.itemIndex && IsTradeableClient(it))
						{
							foundSrc = 1; foundSlot = s; foundAvail = GetItemStackAmountClient(it); break;
						}
					}
				}
			}

			ImGui::TableSetColumnIndex(5);
			ImGui::BeginDisabled(village < 0 || foundSlot < 0);
			if (ImGui::SmallButton("Atender"))
			{
				m_modalFillBo = o;
				m_fillBoSource = foundSrc;
				m_fillBoSlot = foundSlot;
				m_fillBoQty = std::min(foundAvail, rem);
				m_openFillBoModal = true;
			}
			ImGui::EndDisabled();

			ImGui::PopID();
		}
		ImGui::EndTable();
	}

	const uint32_t totalPages = (m_boTotal + 19) / 20;
	ImGui::BeginDisabled(m_boPage == 0);
	if (ImGui::SmallButton("< Anterior##Bo")) SendBrowseBuyOrders(m_boPage - 1);
	ImGui::EndDisabled();
	ImGui::SameLine();
	ImGui::TextColored(kColMuted, "Página %u de %u  (%u ordens ativas)",
		m_boPage + 1, std::max(1u, totalPages), m_boTotal);
	ImGui::SameLine();
	ImGui::BeginDisabled(m_boPage + 1 >= totalPages);
	if (ImGui::SmallButton("Próxima >##Bo")) SendBrowseBuyOrders(m_boPage + 1);
	ImGui::EndDisabled();
}

// ---------------------------------------------------------------- Tab 4: Meus Anúncios & Resgates

void MarketHub::RenderMyTab(int village)
{
	ImGui::BeginChild("MyMarketScroll", ImVec2(0.0f, 0.0f), false);

	// 1. Caixa de Entregas (Resgates)
	ImGui::TextColored(kColOk, "Caixa de Entregas / Resgates (%zu)", m_myDeliveries.size());
	if (!m_myDeliveries.empty())
	{
		ImGui::SameLine(0.0f, 16.0f);
		ImGui::BeginDisabled(village < 0 || m_bClaimAllActive);
		if (ImGui::SmallButton("Resgatar Tudo"))
		{
			m_bClaimAllActive = true;
			SendClaimDelivery(m_myDeliveries.front().id);
		}
		ImGui::EndDisabled();

		if (ImGui::BeginTable("MyDeliveriesTbl", 4, ImGuiTableFlags_BordersInnerH | ImGuiTableFlags_RowBg))
		{
			ImGui::TableSetupColumn("Item", ImGuiTableColumnFlags_WidthStretch, 2.4f);
			ImGui::TableSetupColumn("Origem", ImGuiTableColumnFlags_WidthFixed, 120.0f);
			ImGui::TableSetupColumn("Há", ImGuiTableColumnFlags_WidthFixed, 76.0f);
			ImGui::TableSetupColumn("Ação", ImGuiTableColumnFlags_WidthFixed, 90.0f);
			ImGui::TableHeadersRow();
			for (size_t i = 0; i < m_myDeliveries.size(); ++i)
			{
				const auto& d = m_myDeliveries[i];
				ImGui::TableNextRow();
				ImGui::PushID(static_cast<int>(i));
				const int sanc = DecodeSancClient(d.item);
				const std::string name = ItemDisplayNameUtf8(d.item.sIndex);
				ImGui::TableSetColumnIndex(0);
				if (sanc > 0)
					ImGui::TextColored(ColorForSanc(sanc), "%s +%d", name.c_str(), sanc);
				else if (d.quantity > 1)
					ImGui::Text("%s x%u", name.c_str(), d.quantity);
				else
					ImGui::TextUnformatted(name.c_str());
				if (ImGui::IsItemHovered())
					RenderItemTooltip(d.item, sanc, d.quantity, 0);

				ImGui::TableSetColumnIndex(1);
				ImGui::TextColored(kColMuted, "%s", DeliverySourceLabel(d.sourceKind));
				ImGui::TableSetColumnIndex(2);
				ImGui::TextColored(kColMuted, "%s", FormatDurationShort(d.ageSecs).c_str());
				ImGui::TableSetColumnIndex(3);
				ImGui::BeginDisabled(village < 0);
				if (ImGui::SmallButton("Resgatar"))
				{
					m_bClaimAllActive = false;
					SendClaimDelivery(d.id);
				}
				ImGui::EndDisabled();
				ImGui::PopID();
			}
			ImGui::EndTable();
		}
	}
	else
	{
		ImGui::TextColored(kColMuted, "Nenhum item pendente para resgate.");
	}

	ImGui::Spacing();
	ImGui::Separator();

	// 2. Meus Anúncios Ativos
	ImGui::TextColored(kColGold, "Meus Anúncios Ativos (%zu / 20)", m_myListings.size());
	if (!m_myListings.empty())
	{
		if (ImGui::BeginTable("MyListingsTbl", 4, ImGuiTableFlags_BordersInnerH | ImGuiTableFlags_RowBg))
		{
			ImGui::TableSetupColumn("Item", ImGuiTableColumnFlags_WidthStretch, 2.4f);
			ImGui::TableSetupColumn("Preço Unit.", ImGuiTableColumnFlags_WidthFixed, 130.0f);
			ImGui::TableSetupColumn("Restante", ImGuiTableColumnFlags_WidthFixed, 76.0f);
			ImGui::TableSetupColumn("Ação", ImGuiTableColumnFlags_WidthFixed, 90.0f);
			ImGui::TableHeadersRow();
			for (size_t i = 0; i < m_myListings.size(); ++i)
			{
				const auto& r = m_myListings[i];
				ImGui::TableNextRow();
				ImGui::PushID(1000 + static_cast<int>(i));
				const std::string name = ItemDisplayNameUtf8(r.item.sIndex);
				ImGui::TableSetColumnIndex(0);
				if (r.sanc > 0)
					ImGui::TextColored(ColorForSanc(r.sanc), "%s +%u", name.c_str(), r.sanc);
				else
					ImGui::Text("%s (x%u)", name.c_str(), r.qtyLeft);
				ImGui::TableSetColumnIndex(1);
				ImGui::TextColored(kColGold, "%s", FormatGoldShort(r.unitPrice).c_str());
				ImGui::TableSetColumnIndex(2);
				ImGui::TextColored(kColMuted, "%s", FormatDurationShort(r.expiresInSecs).c_str());
				ImGui::TableSetColumnIndex(3);
				ImGui::BeginDisabled(village < 0);
				if (ImGui::SmallButton("Cancelar"))
					SendCancelListing(r.id);
				ImGui::EndDisabled();
				ImGui::PopID();
			}
			ImGui::EndTable();
		}
	}
	else
	{
		ImGui::TextColored(kColMuted, "Você não possui anúncios ativos.");
	}

	ImGui::Spacing();
	ImGui::Separator();

	// 3. Minhas Ordens de Compra
	ImGui::TextColored(kColInfo, "Minhas Ordens de Compra (%zu / 10)", m_myBuyOrders.size());
	if (!m_myBuyOrders.empty())
	{
		if (ImGui::BeginTable("MyOrdersTbl", 4, ImGuiTableFlags_BordersInnerH | ImGuiTableFlags_RowBg))
		{
			ImGui::TableSetupColumn("Item", ImGuiTableColumnFlags_WidthStretch, 2.2f);
			ImGui::TableSetupColumn("Progresso", ImGuiTableColumnFlags_WidthFixed, 100.0f);
			ImGui::TableSetupColumn("Oferta Unit.", ImGuiTableColumnFlags_WidthFixed, 130.0f);
			ImGui::TableSetupColumn("Ação", ImGuiTableColumnFlags_WidthFixed, 120.0f);
			ImGui::TableHeadersRow();
			for (size_t i = 0; i < m_myBuyOrders.size(); ++i)
			{
				const auto& o = m_myBuyOrders[i];
				ImGui::TableNextRow();
				ImGui::PushID(2000 + static_cast<int>(i));
				ImGui::TableSetColumnIndex(0);
				ImGui::TextUnformatted(ItemDisplayNameUtf8(o.itemIndex).c_str());
				ImGui::TableSetColumnIndex(1);
				ImGui::Text("%u / %u", o.quantityFilled, o.quantity);
				ImGui::TableSetColumnIndex(2);
				ImGui::TextColored(kColGold, "%s", FormatGoldShort(o.unitPrice).c_str());
				ImGui::TableSetColumnIndex(3);
				ImGui::BeginDisabled(village < 0);
				if (ImGui::SmallButton("Cancelar & Estornar"))
					SendCancelBuyOrder(o.id);
				ImGui::EndDisabled();
				ImGui::PopID();
			}
			ImGui::EndTable();
		}
	}
	else
	{
		ImGui::TextColored(kColMuted, "Você não possui ordens de compra ativas.");
	}

	ImGui::Spacing();
	ImGui::Separator();

	// 4. Histórico Pessoal Recente
	ImGui::TextColored(kColMuted, "Histórico Recente (%zu)", m_myHistory.size());
	if (!m_myHistory.empty() && ImGui::BeginTable("MyHistoryTbl", 5, ImGuiTableFlags_BordersInnerH | ImGuiTableFlags_RowBg))
	{
		ImGui::TableSetupColumn("Tipo", ImGuiTableColumnFlags_WidthFixed, 76.0f);
		ImGui::TableSetupColumn("Item", ImGuiTableColumnFlags_WidthStretch, 2.2f);
		ImGui::TableSetupColumn("Qtd", ImGuiTableColumnFlags_WidthFixed, 54.0f);
		ImGui::TableSetupColumn("Total", ImGuiTableColumnFlags_WidthFixed, 128.0f);
		ImGui::TableSetupColumn("Há", ImGuiTableColumnFlags_WidthFixed, 70.0f);
		ImGui::TableHeadersRow();
		for (const auto& h : m_myHistory)
		{
			const bool isSeller = (h.flags & (1u << 1)) != 0;
			ImGui::TableNextRow();
			ImGui::TableSetColumnIndex(0);
			ImGui::TextColored(isSeller ? kColOk : kColInfo, "%s", isSeller ? "Venda" : "Compra");
			ImGui::TableSetColumnIndex(1);
			const std::string name = ItemDisplayNameUtf8(h.itemIndex);
			if (h.sanc > 0) ImGui::Text("%s +%u", name.c_str(), h.sanc);
			else ImGui::TextUnformatted(name.c_str());
			ImGui::TableSetColumnIndex(2);
			ImGui::Text("%u", h.quantity);
			ImGui::TableSetColumnIndex(3);
			ImGui::TextColored(kColGold, "%s", FormatGoldShort(h.totalPrice).c_str());
			ImGui::TableSetColumnIndex(4);
			ImGui::TextColored(kColMuted, "%s", FormatDurationShort(h.ageSecs).c_str());
		}
		ImGui::EndTable();
	}

	ImGui::EndChild();
}

// ---------------------------------------------------------------- Modals

void MarketHub::RenderModals(int village)
{
	const int64_t invCoin = g_pObjectManager ? static_cast<int64_t>(g_pObjectManager->m_stMobData.Coin) : 0;
	const int64_t cargoCoin = g_pObjectManager ? static_cast<int64_t>(g_pObjectManager->m_nCargoCoin) : 0;

	// 1. Modal de Confirmação de Compra
	if (m_openBuyModal)
	{
		ImGui::OpenPopup("Confirmar Compra###MarketBuyModal");
		m_openBuyModal = false;
	}
	if (ImGui::BeginPopupModal("Confirmar Compra###MarketBuyModal", nullptr, ImGuiWindowFlags_AlwaysAutoResize))
	{
		const std::string name = ItemDisplayNameUtf8(m_modalListing.item.sIndex);
		ImGui::TextColored(ColorForSanc(m_modalListing.sanc), "%s%s",
			name.c_str(), m_modalListing.sanc > 0 ? (" +" + std::to_string(m_modalListing.sanc)).c_str() : "");
		ImGui::TextColored(kColMuted, "Vendedor: %s", m_modalListing.sellerName);
		if (m_modalListing.isStackable && m_modalListing.qtyLeft > 1)
		{
			ImGui::SetNextItemWidth(130.0f);
			ImGui::InputInt("Quantidade", &m_modalBuyQty);
			m_modalBuyQty = std::clamp(m_modalBuyQty, 1, static_cast<int>(m_modalListing.qtyLeft));
		}
		else
		{
			m_modalBuyQty = std::max(1, static_cast<int>(m_modalListing.qtyLeft));
		}

		const int64_t total = m_modalListing.unitPrice * static_cast<int64_t>(m_modalBuyQty);
		const int64_t fromWallet = std::min(m_walletBalance, total);
		const int64_t needFromInv = std::max(0LL, total - fromWallet);
		const bool enough = (needFromInv <= invCoin);

		ImGui::Separator();
		ImGui::TextColored(kColGold, "Total: %s Gold (%s)", FormatGoldDots(total).c_str(), FormatGoldShort(total).c_str());
		ImGui::Text("Do Cofre: %s  |  Do Inventário: %s",
			FormatGoldShort(fromWallet).c_str(), FormatGoldShort(needFromInv).c_str());
		if (!enough)
			ImGui::TextColored(kColErr, "Gold insuficiente! Deposite mais no Cofre ou traga no Inventário.");

		ImGui::Spacing();
		ImGui::BeginDisabled(village < 0 || !enough);
		if (MmoStyle::PrimaryButton("Confirmar Compra", ImVec2(165.0f, 28.0f)))
		{
			SendBuyListing(m_modalListing.id, static_cast<uint16_t>(m_modalBuyQty), static_cast<int32_t>(needFromInv));
			ImGui::CloseCurrentPopup();
		}
		ImGui::EndDisabled();
		ImGui::SameLine();
		if (MmoStyle::DangerButton("Cancelar", ImVec2(104.0f, 28.0f)))
			ImGui::CloseCurrentPopup();
		ImGui::EndPopup();
	}

	// 2. Modal Nova Ordem de Compra
	if (m_openNewBoModal)
	{
		ImGui::OpenPopup("Nova Ordem de Compra###MarketNewBoModal");
		m_openNewBoModal = false;
	}
	if (ImGui::BeginPopupModal("Nova Ordem de Compra###MarketNewBoModal", nullptr, ImGuiWindowFlags_AlwaysAutoResize))
	{
		ImGui::TextColored(kColMuted, "Procure um material/consumível empilhável:");
		ImGui::SetNextItemWidth(280.0f);
		ImGui::InputTextWithHint("##NewBoFilter", "ex: Poeira de Lac, Âmago, Resto...", m_newBoItemSearch, sizeof(m_newBoItemSearch));

		std::vector<int16_t> matches;
		if (m_newBoItemSearch[0] != '\0')
			CollectMatchingItemIds(m_newBoItemSearch, true, matches);
		else
			matches = { 413, 412, 419, 420, 697, 2390, 2391, 2392, 2393, 2394, 2395, 2396, 2397, 2398, 2399, 2400 };

		ImGui::BeginChild("NewBoItemList", ImVec2(320.0f, 120.0f), true);
		for (int16_t idx : matches)
		{
			if (!IsBuyOrderEligibleClient(idx)) continue;
			const std::string label = ItemDisplayNameUtf8(idx) + " (#" + std::to_string(idx) + ")";
			if (ImGui::Selectable(label.c_str(), m_newBoItemIndex == idx))
				m_newBoItemIndex = idx;
		}
		ImGui::EndChild();

		ImGui::TextColored(kColInfo, "Selecionado: %s", ItemDisplayNameUtf8(m_newBoItemIndex).c_str());
		ImGui::SetNextItemWidth(130.0f);
		ImGui::InputInt("Quantidade (1..1000)", &m_newBoQty);
		m_newBoQty = std::clamp(m_newBoQty, 1, 1000);
		ImGui::SetNextItemWidth(180.0f);
		ImGui::InputTextWithHint("Preço Unitário", "ex: 1.8kk", m_newBoPriceBuf, sizeof(m_newBoPriceBuf));
		for (int d = 0; d < 3; ++d)
		{
			if (d > 0) ImGui::SameLine();
			if (ImGui::RadioButton((std::string(kDurationLabels[d]) + "##NewBoDur").c_str(), m_newBoDurationIdx == d))
				m_newBoDurationIdx = d;
		}

		const int64_t unit = ParseGoldInput(m_newBoPriceBuf);
		const int64_t escrow = unit * static_cast<int64_t>(m_newBoQty);
		const int64_t fromWallet = std::min(m_walletBalance, escrow);
		const int64_t needInv = std::max(0LL, escrow - fromWallet);
		const bool enough = (unit > 0 && needInv <= invCoin);

		if (unit > 0)
		{
			ImGui::Separator();
			ImGui::TextColored(kColGold, "Custódia Total: %s Gold (%s)",
				FormatGoldDots(escrow).c_str(), FormatGoldShort(escrow).c_str());
			ImGui::Text("Cofre: %s | Inventário: %s", FormatGoldShort(fromWallet).c_str(), FormatGoldShort(needInv).c_str());
		}

		ImGui::Spacing();
		ImGui::BeginDisabled(village < 0 || !enough);
		if (MmoStyle::PrimaryButton("Criar Ordem", ImVec2(150.0f, 28.0f)))
		{
			SendCreateBuyOrder(m_newBoItemIndex, static_cast<uint16_t>(m_newBoQty), unit,
				kDurationHours[m_newBoDurationIdx], static_cast<int32_t>(needInv));
			ImGui::CloseCurrentPopup();
		}
		ImGui::EndDisabled();
		ImGui::SameLine();
		if (MmoStyle::DangerButton("Cancelar##NewBo", ImVec2(104.0f, 28.0f)))
			ImGui::CloseCurrentPopup();
		ImGui::EndPopup();
	}

	// 3. Modal Atender Ordem de Compra
	if (m_openFillBoModal)
	{
		ImGui::OpenPopup("Atender Ordem de Compra###MarketFillBoModal");
		m_openFillBoModal = false;
	}
	if (ImGui::BeginPopupModal("Atender Ordem de Compra###MarketFillBoModal", nullptr, ImGuiWindowFlags_AlwaysAutoResize))
	{
		const int rem = std::max(1, static_cast<int>(m_modalFillBo.quantity) - static_cast<int>(m_modalFillBo.quantityFilled));
		int avail = 1;
		if (g_pObjectManager && m_fillBoSlot >= 0)
		{
			const STRUCT_ITEM& it = (m_fillBoSource == 0)
				? g_pObjectManager->m_stMobData.Carry[m_fillBoSlot]
				: g_pObjectManager->m_stItemCargo[m_fillBoSlot];
			avail = GetItemStackAmountClient(it);
		}
		const int maxQ = std::max(1, std::min(rem, avail));
		m_fillBoQty = std::clamp(m_fillBoQty, 1, maxQ);

		ImGui::TextColored(kColInfo, "%s  (Ordem de %s)",
			ItemDisplayNameUtf8(m_modalFillBo.itemIndex).c_str(), m_modalFillBo.buyerName);
		ImGui::SetNextItemWidth(130.0f);
		ImGui::InputInt("Quantidade a vender", &m_fillBoQty);
		m_fillBoQty = std::clamp(m_fillBoQty, 1, maxQ);

		const int64_t gross = m_modalFillBo.unitPrice * static_cast<int64_t>(m_fillBoQty);
		const int64_t tax = CalcSalesTax(gross, m_cityTaxPct);
		const int64_t net = gross - tax;
		ImGui::Text("Bruto: %s  |  Imposto (%u%%): %s", FormatGoldShort(gross).c_str(), m_cityTaxPct, FormatGoldShort(tax).c_str());
		ImGui::TextColored(kColOk, "Você recebe no Cofre: %s Gold", FormatGoldDots(net).c_str());

		ImGui::Spacing();
		ImGui::BeginDisabled(village < 0 || m_fillBoSlot < 0);
		if (MmoStyle::PrimaryButton("Vender Agora", ImVec2(150.0f, 28.0f)))
		{
			SendFillBuyOrder(m_modalFillBo.id, static_cast<uint8_t>(m_fillBoSource),
				static_cast<uint8_t>(m_fillBoSlot), static_cast<uint16_t>(m_fillBoQty));
			ImGui::CloseCurrentPopup();
		}
		ImGui::EndDisabled();
		ImGui::SameLine();
		if (MmoStyle::DangerButton("Cancelar##FillBo", ImVec2(104.0f, 28.0f)))
			ImGui::CloseCurrentPopup();
		ImGui::EndPopup();
	}

	// 4. Modal Cofre do Mercado (Depositar / Sacar)
	if (m_openWalletModal)
	{
		ImGui::OpenPopup("Cofre do Mercado###MarketWalletModal");
		m_openWalletModal = false;
	}
	if (ImGui::BeginPopupModal("Cofre do Mercado###MarketWalletModal", nullptr, ImGuiWindowFlags_AlwaysAutoResize))
	{
		ImGui::TextColored(kColGold, "%s", m_walletModalWithdraw ? "Sacar Gold do Cofre" : "Depositar Gold no Cofre");
		ImGui::Text("Saldo no Cofre: %s Gold", FormatGoldDots(m_walletBalance).c_str());
		if (ImGui::RadioButton("Inventário##W", m_walletModalSource == 0)) m_walletModalSource = 0;
		ImGui::SameLine();
		if (ImGui::RadioButton("Baú (Cargo)##W", m_walletModalSource == 1)) m_walletModalSource = 1;

		const int64_t targetCoin = (m_walletModalSource == 0) ? invCoin : cargoCoin;
		const int64_t maxPossible = m_walletModalWithdraw
			? std::min(m_walletBalance, std::max(0LL, kMaxCoinCap - targetCoin))
			: targetCoin;

		ImGui::TextColored(kColMuted, "Máximo nesta transferência: %s Gold", FormatGoldDots(maxPossible).c_str());
		ImGui::SetNextItemWidth(200.0f);
		ImGui::InputTextWithHint("Valor", "ex: 100kk, 1bi", m_walletAmountBuf, sizeof(m_walletAmountBuf));

		auto presetBtn = [&](const char* lbl, int64_t v) {
			if (ImGui::SmallButton(lbl))
				std::snprintf(m_walletAmountBuf, sizeof(m_walletAmountBuf), "%lld", static_cast<long long>(std::min(v, maxPossible)));
		};
		presetBtn("10kk", 10000000LL); ImGui::SameLine();
		presetBtn("100kk", 100000000LL); ImGui::SameLine();
		presetBtn("500kk", 500000000LL); ImGui::SameLine();
		presetBtn("1Bi", 1000000000LL); ImGui::SameLine();
		presetBtn("Máx", maxPossible);

		const int64_t amt = ParseGoldInput(m_walletAmountBuf);
		const bool ok = (village >= 0 && amt > 0 && amt <= maxPossible && amt <= kMaxCoinCap);

		ImGui::Spacing();
		ImGui::BeginDisabled(!ok);
		if (MmoStyle::PrimaryButton(m_walletModalWithdraw ? "Sacar" : "Depositar", ImVec2(140.0f, 28.0f)))
		{
			if (m_walletModalWithdraw)
				SendWithdrawGold(static_cast<uint8_t>(m_walletModalSource), static_cast<int32_t>(amt));
			else
				SendDepositGold(static_cast<uint8_t>(m_walletModalSource), static_cast<int32_t>(amt));
			ImGui::CloseCurrentPopup();
		}
		ImGui::EndDisabled();
		ImGui::SameLine();
		if (MmoStyle::DangerButton("Fechar##W", ImVec2(100.0f, 28.0f)))
			ImGui::CloseCurrentPopup();
		ImGui::EndPopup();
	}
}
