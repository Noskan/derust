#include "core/pch.h"
#include "ui/QolHub.h"
#include "ui/tmclient_ui_ffi.h"
#include "gameplay/tmclient_gameplay_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "core/TimerManager.h"
#include "scene/TMObjectContainer.h"
#include "scene/TMFieldScene.h"
#include "entities/TMHuman.h"
#include "render/RenderDevice.h"
#include "common/Basedef.h"

#include <imgui.h>

#include <cstdio>
#include <cstring>

namespace
{
	constexpr const char* kLootConfigFile = "QolLootFilter.cfg";

	constexpr const char* kLootPresetLabels[QolHub::LOOT_PRESET_COUNT] = {
		"Coletar Tudo",
		"Farm D+ Arc+",
		"Endgame E/F",
	};

	constexpr const char* kGradeLabels[QolHub::LOOT_GRADE_COUNT] = {
		"A", "B", "C", "D", "E", "F",
	};

	constexpr const char* kQualityLabels[QolHub::LOOT_QUALITY_COUNT] = {
		"Normal", "Místico", "Arcano", "Lendário",
	};

	struct QolCategoryRowDef
	{
		unsigned short bit;
		const char* label;
		int helpIdx;
		const char* tooltip;
	};

	constexpr QolCategoryRowDef kLootCategories[7] = {
		{ QolHub::LOOT_CAT_WEAPONS, "Armas & Escudos", 1,
		  "Espadas, arcos, cajados, garras, lanças e escudos. Quando marcada, mantém apenas os itens das Grades A-F ativas abaixo e vende o resto." },
		{ QolHub::LOOT_CAT_ARMOR, "Armaduras", 2,
		  "Elmo, peito, calça, luva e bota. Respeita simultaneamente as Grades A-F e as Qualidades (Normal a Lendário) selecionadas abaixo." },
		{ QolHub::LOOT_CAT_ACCESSORIES, "Acessórios & Capas", 3,
		  "Anéis, braceletes, amuletos, brincos, orbs e capas. Respeita as Grades A-F selecionadas abaixo." },
		{ QolHub::LOOT_CAT_POTIONS, "Poções & Rações", 4,
		  "Poções de HP/MP, antídotos e rações de montaria. Quando desmarcada, descarta automaticamente para não lotar o inventário (não gera Gold)." },
		{ QolHub::LOOT_CAT_REFINE, "Poeiras & Minérios", 5,
		  "Poeira de Oriharucon, Poeira de Lactolerium, restos, safiras, minérios, joias e materiais de refinação/composição." },
		{ QolHub::LOOT_CAT_MOUNTS, "Montarias & Ovos", 6,
		  "Ovos, âmagos, crias e poções de crescimento/vida de montaria dropados em campo." },
		{ QolHub::LOOT_CAT_MISC, "Livros & Outros", 7,
		  "Livros de skill, pergaminhos comuns e demais drops fora das categorias especiais protegidas pelo servidor." },
	};

	constexpr const char* kCategoryLabels[static_cast<int>(QolTpCategory::Count)] = {
		"Cidades", "Quests", "Farm", "Bosses/Evt",
	};

	constexpr const char* kCategoryFullNames[static_cast<int>(QolTpCategory::Count)] = {
		"Cidade", "Quest (NPC / Entrada)", "Área de Farm", "Boss / Evento",
	};

	const ImVec4 kColGold(0.92f, 0.76f, 0.38f, 1.0f);
	const ImVec4 kColMuted(0.62f, 0.66f, 0.74f, 1.0f);
	const ImVec4 kColOk(0.42f, 0.88f, 0.56f, 1.0f);
	const ImVec4 kColErr(0.96f, 0.48f, 0.44f, 1.0f);
	const ImVec4 kColAmber(0.98f, 0.72f, 0.30f, 1.0f);
	const ImVec4 kColInfo(0.62f, 0.82f, 1.00f, 1.0f);

	void ReadPlayerFields(uint32_t& outCharId, int32_t& outHp, int32_t& outRawLevel, int16_t& outEquip0)
	{
		if (!g_pObjectManager)
		{
			outCharId = 0;
			outHp = 0;
			outRawLevel = 0;
			outEquip0 = 0;
			return;
		}
		outCharId = g_pObjectManager->m_dwCharID;
		outHp = g_pObjectManager->m_stMobData.CurrentScore.Hp;
		outRawLevel = g_pObjectManager->m_stMobData.CurrentScore.Level;
		outEquip0 = g_pObjectManager->m_stMobData.Equip[0].sIndex;
	}
}

QolHub::QolHub()
	: m_pEngine(tmclient_qol_create())
{
	std::memset(m_szSearch, 0, sizeof(m_szSearch));
}

QolHub::~QolHub()
{
	tmclient_qol_destroy(m_pEngine);
	m_pEngine = nullptr;
}

void QolHub::Reset()
{
	tmclient_qol_reset(m_pEngine);
}

void QolHub::Init(SControlContainer* /*pContainer*/)
{
	if (tmclient_qol_is_initialized(m_pEngine))
		return;

#if defined(_WIN32)
	FILE* fp = std::fopen(kLootConfigFile, "rb");
#else
	FILE* fp = tm_vfs::fopen_vfs(kLootConfigFile, "rb");
#endif
	if (!fp)
	{
		tmclient_qol_init(m_pEngine, nullptr, 0);
		return;
	}
	uint8_t cfgBuf[512]{};
	const size_t got = std::fread(cfgBuf, 1, sizeof(cfgBuf), fp);
	std::fclose(fp);
	tmclient_qol_init(m_pEngine, cfgBuf, got);
}

void QolHub::SetVisible(int bVisible)
{
	tmclient_qol_set_visible(m_pEngine, bVisible);
}

void QolHub::Toggle()
{
	tmclient_qol_toggle(m_pEngine);
}

int QolHub::IsVisible() const
{
	return tmclient_qol_is_visible(m_pEngine);
}

int QolHub::OnControlEvent(unsigned int /*idwControlID*/, unsigned int /*idwEvent*/)
{
	return 0;
}

void QolHub::UpdatePeriodic(unsigned int /*dwServerTime*/)
{
	const uint32_t charId = g_pObjectManager ? g_pObjectManager->m_dwCharID : 0u;
	bool inFieldWithHuman = false;
	if (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
	{
		auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
		inFieldWithHuman = (pField->m_pMyHuman != nullptr);
	}

	uint8_t pkt28[28]{};
	if (tmclient_qol_update_periodic(m_pEngine, charId, inFieldWithHuman ? 1 : 0, pkt28))
		SendOneMessage(reinterpret_cast<char*>(pkt28), sizeof(pkt28));
}

void QolHub::OnPacketLootFilter(const MSG_QolLootFilter* pPkt)
{
	if (!pPkt)
		return;
	tmclient_qol_on_packet_loot_filter(m_pEngine, reinterpret_cast<const uint8_t*>(pPkt));
}

void QolHub::DispatchLootMutation(int kind, int arg, int keep, int helpIdx)
{
	const uint32_t charId = g_pObjectManager ? g_pObjectManager->m_dwCharID : 0u;
	uint8_t cfgBuf[128]{};
	size_t cfgLen = 0;
	uint8_t pkt28[28]{};
	int32_t hasPkt = 0;

	if (!tmclient_qol_mutate_loot(m_pEngine, kind, arg, keep, helpIdx, charId, cfgBuf, &cfgLen, pkt28, &hasPkt))
		return;

	if (cfgLen > 0)
	{
#if defined(_WIN32)
		if (FILE* fp = std::fopen(kLootConfigFile, "wt"))
#else
		if (FILE* fp = tm_vfs::fopen_vfs(kLootConfigFile, "wt"))
#endif
		{
			std::fwrite(cfgBuf, 1, cfgLen, fp);
			std::fclose(fp);
#if !defined(_WIN32)
			tm_vfs::persist_file(kLootConfigFile);
#endif
		}
	}
	if (hasPkt)
		SendOneMessage(reinterpret_cast<char*>(pkt28), sizeof(pkt28));
}

void QolHub::RenderHudButton()
{
	if (!g_pDevice)
		return;

	const float screenW = static_cast<float>(g_pDevice->m_dwScreenWidth);
	const float minimapReserve = BASE_ScreenResize(148.0f);
	float posX = screenW - minimapReserve - 8.0f;
	if (posX < 96.0f)
		posX = 96.0f;

	ImGui::SetNextWindowPos(ImVec2(posX, 8.0f), ImGuiCond_Always, ImVec2(1.0f, 0.0f));
	ImGui::PushStyleVar(ImGuiStyleVar_WindowPadding, ImVec2(6.0f, 4.0f));
	ImGui::PushStyleColor(ImGuiCol_WindowBg, ImVec4(0.06f, 0.07f, 0.10f, 0.82f));

	const ImGuiWindowFlags hudFlags =
		ImGuiWindowFlags_NoDecoration |
		ImGuiWindowFlags_AlwaysAutoResize |
		ImGuiWindowFlags_NoSavedSettings |
		ImGuiWindowFlags_NoFocusOnAppearing |
		ImGuiWindowFlags_NoNav |
		ImGuiWindowFlags_NoMove;

	int32_t lootEnabled = 0;
	uint8_t tooltipBuf[160]{};
	tmclient_qol_format_hud(m_pEngine, &lootEnabled, tooltipBuf, sizeof(tooltipBuf));

	if (ImGui::Begin("##QolHudOverlay", nullptr, hudFlags))
	{
		const char* hudLabel = "QoL [F5]";
		if (g_GameAuto != 0 && lootEnabled)
			hudLabel = "QoL [F5] • C.C + Filtro";
		else if (g_GameAuto != 0)
			hudLabel = "QoL [F5] • C.C ON";
		else if (lootEnabled)
			hudLabel = "QoL [F5] • Filtro ON";

		ImGui::PushStyleColor(ImGuiCol_Text, kColGold);
		if (ImGui::Button(hudLabel))
			Toggle();
		ImGui::PopStyleColor();

		if (ImGui::IsItemHovered())
			ImGui::SetTooltip("%s", reinterpret_cast<const char*>(tooltipBuf));
	}
	ImGui::End();

	ImGui::PopStyleColor();
	ImGui::PopStyleVar();
}

void QolHub::RenderImGui(unsigned int dwServerTime)
{
	if (!tmclient_qol_is_initialized(m_pEngine) || !g_pDevice)
		return;

	RenderHudButton();

	if (!IsVisible())
		return;

	const float screenW = static_cast<float>(g_pDevice->m_dwScreenWidth);
	const float screenH = static_cast<float>(g_pDevice->m_dwScreenHeight);
	ImGui::SetNextWindowSize(ImVec2(680.0f, 470.0f), ImGuiCond_FirstUseEver);
	ImGui::SetNextWindowSizeConstraints(ImVec2(580.0f, 410.0f), ImVec2(900.0f, 680.0f));
	ImGui::SetNextWindowPos(ImVec2(screenW * 0.5f, screenH * 0.5f), ImGuiCond_FirstUseEver, ImVec2(0.5f, 0.5f));

	bool openFlag = true;
	if (ImGui::Begin("Hub de Qualidade de Vida [F5]###QolHubWindow", &openFlag, ImGuiWindowFlags_NoCollapse))
	{
		uint32_t charId = 0;
		int32_t hp = 0;
		int32_t rawLvl = 0;
		int16_t equip0 = 0;
		ReadPlayerFields(charId, hp, rawLvl, equip0);

		int32_t displayLvl = 1;
		int32_t isEvolved = 0;
		tmclient_qol_player_info(rawLvl, hp, equip0, &displayLvl, &isEvolved);

		int px = 0;
		int py = 0;
		if (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
		{
			auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
			if (pField->m_pMyHuman)
			{
				px = static_cast<int>(pField->m_pMyHuman->m_vecPosition.x);
				py = static_cast<int>(pField->m_pMyHuman->m_vecPosition.y);
			}
		}

		ImGui::TextColored(
			kColGold,
			isEvolved ? "Personagem: Lv.%d+ (Evoluído)" : "Personagem: Lv.%d",
			displayLvl);
		ImGui::SameLine(0.0f, 18.0f);
		ImGui::TextColored(kColMuted, "Posição: %d, %d", px, py);
		ImGui::Separator();

		if (ImGui::BeginTabBar("QolMainTabs"))
		{
			if (ImGui::BeginTabItem("Central de Teleporte"))
			{
				RenderTeleportTab(dwServerTime);
				ImGui::EndTabItem();
			}
			if (ImGui::BeginTabItem("Filtro de Drop & Auto-Venda"))
			{
				RenderLootFilterTab();
				ImGui::EndTabItem();
			}
			if (ImGui::BeginTabItem("Controle de Combate (C.C)"))
			{
				RenderCombatControlTab();
				ImGui::EndTabItem();
			}
			if (ImGui::BeginTabItem("Opções & Visual"))
			{
				RenderVisualOptionsTab();
				ImGui::EndTabItem();
			}
			ImGui::EndTabBar();
		}
	}
	ImGui::End();
	if (!openFlag)
		SetVisible(0);
}

void QolHub::RenderTeleportTab(unsigned int dwServerTime)
{
	uint32_t charId = 0;
	int32_t hp = 0;
	int32_t rawLvl = 0;
	int16_t equip0 = 0;
	ReadPlayerFields(charId, hp, rawLvl, equip0);

	ImGui::SetNextItemWidth(250.0f);
	ImGui::InputTextWithHint("##tp_search", "Buscar destino (ex.: Kefra, Dungeon)...", m_szSearch, sizeof(m_szSearch));
	if (m_szSearch[0] != '\0')
	{
		ImGui::SameLine();
		if (ImGui::SmallButton("Limpar"))
			m_szSearch[0] = '\0';
	}

	int32_t catFilter = tmclient_qol_get_category_filter(m_pEngine);
	ImGui::Spacing();
	if (ImGui::RadioButton("Todas", catFilter == -1))
		catFilter = -1;
	for (int c = 0; c < static_cast<int>(QolTpCategory::Count); ++c)
	{
		ImGui::SameLine();
		if (ImGui::RadioButton(kCategoryLabels[c], catFilter == c))
			catFilter = c;
	}
	tmclient_qol_set_tp_filter(m_pEngine, catFilter, m_szSearch);

	ImGui::Spacing();

	const float availW = ImGui::GetContentRegionAvail().x;
	const float availH = ImGui::GetContentRegionAvail().y;
	const float leftW = availW * 0.53f;

	uint8_t visIndices[28]{};
	uint16_t selectedId = 1;
	const size_t visCount = tmclient_qol_filter_destinations(m_pEngine, visIndices, &selectedId);

	uint16_t doubleClickedId = 0;
	if (ImGui::BeginChild("TpListChild", ImVec2(leftW, availH), ImGuiChildFlags_Borders))
	{
		const ImGuiTableFlags tableFlags =
			ImGuiTableFlags_RowBg |
			ImGuiTableFlags_BordersInnerH |
			ImGuiTableFlags_ScrollY |
			ImGuiTableFlags_SizingStretchProp;

		if (ImGui::BeginTable("TpDestTable", 2, tableFlags))
		{
			ImGui::TableSetupScrollFreeze(0, 1);
			ImGui::TableSetupColumn("Destino", ImGuiTableColumnFlags_WidthStretch, 0.74f);
			ImGui::TableSetupColumn("Req.", ImGuiTableColumnFlags_WidthStretch, 0.26f);
			ImGui::TableHeadersRow();

			uint16_t firstVisibleId = 0;
			bool selectedVisible = false;

			for (size_t i = 0; i < visCount; ++i)
			{
				TmQolDestMeta meta{};
				if (!tmclient_qol_get_dest_by_index(visIndices[i], &meta))
					continue;

				if (firstVisibleId == 0)
					firstVisibleId = meta.id;
				if (meta.id == selectedId)
					selectedVisible = true;

				uint8_t tmpReason[64]{};
				const bool canGo = tmclient_qol_eval_teleport(
					m_pEngine, meta.id, charId, hp, rawLvl, equip0, dwServerTime,
					tmpReason, sizeof(tmpReason), nullptr) != 0;
				const bool isSelected = (meta.id == selectedId);

				ImGui::TableNextRow();
				ImGui::TableSetColumnIndex(0);
				ImGui::PushID(static_cast<int>(meta.id));
				if (ImGui::Selectable(
					reinterpret_cast<const char*>(meta.name),
					isSelected,
					ImGuiSelectableFlags_SpanAllColumns | ImGuiSelectableFlags_AllowDoubleClick))
				{
					selectedId = meta.id;
					if (ImGui::IsMouseDoubleClicked(0) && canGo)
						doubleClickedId = meta.id;
				}
				ImGui::TableSetColumnIndex(1);
				ImGui::TextColored(canGo ? kColOk : kColErr, "%s", reinterpret_cast<const char*>(meta.badge));
				ImGui::PopID();
			}

			if (!selectedVisible && firstVisibleId != 0)
				selectedId = firstVisibleId;
			tmclient_qol_set_selected_dest(m_pEngine, selectedId);

			ImGui::EndTable();
		}
	}
	ImGui::EndChild();

	if (doubleClickedId != 0 && g_pObjectManager)
	{
		uint8_t pkt16[16]{};
		if (tmclient_qol_try_teleport(m_pEngine, doubleClickedId, charId, hp, rawLvl, equip0, dwServerTime, pkt16))
			SendOneMessage(reinterpret_cast<char*>(pkt16), sizeof(pkt16));
		return;
	}

	ImGui::SameLine();

	if (ImGui::BeginChild("TpDetailChild", ImVec2(0.0f, availH), ImGuiChildFlags_Borders))
	{
		TmQolDestMeta sel{};
		if (!tmclient_qol_get_dest_by_id(m_pEngine, selectedId, &sel))
		{
			ImGui::TextColored(kColMuted, "Nenhum destino encontrado para o filtro atual.");
		}
		else
		{
			ImGui::TextColored(kColGold, "%s", reinterpret_cast<const char*>(sel.name));
			if (sel.category >= 0 && sel.category < static_cast<int>(QolTpCategory::Count))
				ImGui::TextColored(kColInfo, "%s", kCategoryFullNames[sel.category]);

			ImGui::Separator();
			if (sel.dynamic_kingdom)
				ImGui::Text("Coordenadas: Dinâmicas (Reino)");
			else
				ImGui::Text("Coordenadas: %d, %d", sel.x, sel.y);

			if (sel.min_level <= 1)
				ImGui::TextColored(kColOk, "Requisito: Livre");
			else
				ImGui::Text("Requisito: Nível %d+ (ou Evoluído)", sel.min_level);

			ImGui::Spacing();
			ImGui::TextWrapped("%s", reinterpret_cast<const char*>(sel.desc_joined));
			ImGui::Spacing();
			ImGui::Separator();

			uint8_t reasonBuf[64]{};
			int32_t cooldownPermille = -1;
			const bool canTp = tmclient_qol_eval_teleport(
				m_pEngine, sel.id, charId, hp, rawLvl, equip0, dwServerTime,
				reasonBuf, sizeof(reasonBuf), &cooldownPermille) != 0;

			ImGui::TextColored(canTp ? kColOk : kColAmber, "%s", reinterpret_cast<const char*>(reasonBuf));
			if (cooldownPermille >= 0)
				ImGui::ProgressBar(static_cast<float>(cooldownPermille) / 1000.0f, ImVec2(-1.0f, 6.0f), "");

			ImGui::Spacing();
			ImGui::BeginDisabled(!canTp);
			ImGui::PushStyleColor(ImGuiCol_Button, ImVec4(0.76f, 0.58f, 0.22f, 1.0f));
			ImGui::PushStyleColor(ImGuiCol_ButtonHovered, ImVec4(0.86f, 0.68f, 0.30f, 1.0f));
			ImGui::PushStyleColor(ImGuiCol_ButtonActive, ImVec4(0.64f, 0.48f, 0.16f, 1.0f));
			ImGui::PushStyleColor(ImGuiCol_Text, ImVec4(0.08f, 0.05f, 0.01f, 1.0f));
			if (ImGui::Button("TELEPORTAR", ImVec2(-1.0f, 34.0f)) && g_pObjectManager)
			{
				uint8_t pkt16[16]{};
				if (tmclient_qol_try_teleport(m_pEngine, sel.id, charId, hp, rawLvl, equip0, dwServerTime, pkt16))
					SendOneMessage(reinterpret_cast<char*>(pkt16), sizeof(pkt16));
			}
			ImGui::PopStyleColor(4);
			ImGui::EndDisabled();

			ImGui::Spacing();
			ImGui::TextColored(kColMuted, "Dica: duplo-clique na lista teleporta direto.");
		}
	}
	ImGui::EndChild();
}

void QolHub::RenderLootFilterTab()
{
	int32_t enabledInt = 0;
	uint16_t catMask = 0;
	uint8_t gradeMask = 0;
	uint8_t qualMask = 0;
	uint32_t soldCount = 0;
	uint32_t goldEarned = 0;
	int32_t focusIdx = 0;
	uint8_t gradeSum[48]{};
	uint8_t qualSum[64]{};
	uint8_t soldNum[32]{};
	uint8_t goldNum[32]{};
	uint8_t helpTitle[64]{};
	uint8_t helpDesc[256]{};

	tmclient_qol_get_loot_view(
		m_pEngine, &enabledInt, &catMask, &gradeMask, &qualMask,
		&soldCount, &goldEarned, &focusIdx,
		gradeSum, qualSum, soldNum, goldNum, helpTitle, helpDesc);

	bool enabled = (enabledInt != 0);
	if (ImGui::Checkbox("Ativar Filtro de Drop & Auto-Venda NPC", &enabled))
		DispatchLootMutation(0, 0, enabled ? 1 : 0, 0);
	if (ImGui::IsItemHovered())
		tmclient_qol_set_loot_focus(m_pEngine, 0);

	ImGui::SameLine(0.0f, 18.0f);
	ImGui::TextColored(kColMuted, "Presets:");
	for (int p = 0; p < LOOT_PRESET_COUNT; ++p)
	{
		ImGui::SameLine();
		if (ImGui::SmallButton(kLootPresetLabels[p]))
			DispatchLootMutation(1, p, 0, 0);
	}

	ImGui::Spacing();

	const float availW = ImGui::GetContentRegionAvail().x;
	const float availH = ImGui::GetContentRegionAvail().y;
	const float leftW = availW * 0.56f;

	if (ImGui::BeginChild("LootRulesChild", ImVec2(leftW, availH), ImGuiChildFlags_Borders))
	{
		ImGui::TextColored(kColGold, "Categorias Coletadas (desmarcadas = auto-venda / limpar)");
		ImGui::Separator();

		for (const auto& cat : kLootCategories)
		{
			bool keep = (catMask & cat.bit) != 0;
			if (ImGui::Checkbox(cat.label, &keep))
				DispatchLootMutation(2, static_cast<int>(cat.bit), keep ? 1 : 0, cat.helpIdx);
			if (ImGui::IsItemHovered())
			{
				tmclient_qol_set_loot_focus(m_pEngine, cat.helpIdx);
				ImGui::SetTooltip("%s", cat.tooltip);
			}
			ImGui::SameLine(ImGui::GetWindowContentRegionMax().x - 68.0f);
			ImGui::TextColored(keep ? kColOk : kColAmber, keep ? "Coletar" : (cat.bit == LOOT_CAT_POTIONS ? "Limpar" : "Vender"));
		}

		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Grades Mantidas (Armas, Armaduras e Acessórios)");
		ImGui::Separator();
		for (int g = 0; g < LOOT_GRADE_COUNT; ++g)
		{
			if (g > 0)
				ImGui::SameLine(0.0f, 12.0f);
			bool keepGrade = (gradeMask & (1u << g)) != 0;
			ImGui::PushID(100 + g);
			if (ImGui::Checkbox(kGradeLabels[g], &keepGrade))
				DispatchLootMutation(3, g, keepGrade ? 1 : 0, 8);
			if (ImGui::IsItemHovered())
				tmclient_qol_set_loot_focus(m_pEngine, 8);
			ImGui::PopID();
		}

		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Qualidade de Armadura");
		ImGui::Separator();
		const ImVec4 qualCols[LOOT_QUALITY_COUNT] = {
			ImVec4(0.92f, 0.92f, 0.94f, 1.0f), kColInfo, kColGold, kColAmber,
		};
		for (int q = 0; q < LOOT_QUALITY_COUNT; ++q)
		{
			if (q == 2)
				ImGui::Spacing();
			else if (q > 0)
				ImGui::SameLine(148.0f);

			bool keepQual = (qualMask & (1u << q)) != 0;
			ImGui::PushID(200 + q);
			ImGui::PushStyleColor(ImGuiCol_Text, qualCols[q]);
			if (ImGui::Checkbox(kQualityLabels[q], &keepQual))
				DispatchLootMutation(4, q, keepQual ? 1 : 0, 9);
			ImGui::PopStyleColor();
			if (ImGui::IsItemHovered())
				tmclient_qol_set_loot_focus(m_pEngine, 9);
			ImGui::PopID();
		}
	}
	ImGui::EndChild();

	ImGui::SameLine();

	// Re-fetch updated summaries if a checkbox/preset was clicked above in the same frame.
	tmclient_qol_get_loot_view(
		m_pEngine, &enabledInt, &catMask, &gradeMask, &qualMask,
		&soldCount, &goldEarned, &focusIdx,
		gradeSum, qualSum, soldNum, goldNum, helpTitle, helpDesc);

	if (ImGui::BeginChild("LootStatsChild", ImVec2(0.0f, availH), ImGuiChildFlags_Borders))
	{
		ImGui::TextColored(
			enabledInt ? kColOk : kColMuted,
			enabledInt ? "• Filtro ATIVO no servidor" : "• Filtro DESATIVADO (coletando tudo)");
		ImGui::Text("%s", reinterpret_cast<const char*>(gradeSum));
		ImGui::Text("%s", reinterpret_cast<const char*>(qualSum));

		ImGui::Spacing();
		ImGui::Separator();

		ImGui::TextColored(kColGold, "%s", reinterpret_cast<const char*>(helpTitle));
		ImGui::TextWrapped("%s", reinterpret_cast<const char*>(helpDesc));

		ImGui::Spacing();
		ImGui::Separator();

		ImGui::TextColored(kColGold, "Estatísticas da Sessão");
		ImGui::Text("Itens filtrados: %s", reinterpret_cast<const char*>(soldNum));
		ImGui::TextColored(goldEarned > 0 ? kColAmber : kColMuted, "Gold ganho: +%s", reinterpret_cast<const char*>(goldNum));

		ImGui::Spacing();
		const bool canReset = (soldCount > 0 || goldEarned > 0);
		ImGui::BeginDisabled(!canReset);
		if (ImGui::Button("ZERAR ESTATÍSTICAS", ImVec2(-1.0f, 30.0f)))
			DispatchLootMutation(5, 0, 0, 0);
		ImGui::EndDisabled();
	}
	ImGui::EndChild();
}

void QolHub::RenderCombatControlTab()
{
	TMFieldScene* pField = nullptr;
	if (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
		pField = static_cast<TMFieldScene*>(g_pCurrentScene);

	if (!pField)
	{
		ImGui::TextColored(kColMuted, "O Controle de Combate (C.C) fica disponível ao entrar em campo.");
		return;
	}

	const float availW = ImGui::GetContentRegionAvail().x;
	const float availH = ImGui::GetContentRegionAvail().y;
	const float leftW = availW * 0.52f;

	if (ImGui::BeginChild("CcModesChild", ImVec2(leftW, availH), ImGuiChildFlags_Borders))
	{
		ImGui::TextColored(kColGold, "Modo de Macro / Automação");
		ImGui::Separator();

		constexpr const char* kAutoLabels[4] = {
			"Desligado (Manual)",
			"Macro Físico (Ataque Básico)",
			"Macro Mágico / Skills (Barra Ativa)",
			"Somente Auto-Loot (Coletar Drops)",
		};
		for (int m = 0; m < 4; ++m)
		{
			if (ImGui::RadioButton(kAutoLabels[m], g_GameAuto == m))
				pField->ApplyCCMutation(2, m, true, false);
		}

		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Modo de Posicionamento");
		ImGui::Separator();

		constexpr const char* kPosLabels[3] = {
			"Contínua / Livre (Explorar Mapa)",
			"Área / Retornar à Âncora (Spot)",
			"Fixa / Imóvel (Não Andar)",
		};
		for (int p = 0; p < 3; ++p)
		{
			if (ImGui::RadioButton(kPosLabels[p], pField->m_AutoPostionUse == p))
				pField->ApplyCCMutation(4, p, true, true);
		}

		if (pField->m_AutoPostionUse == 1)
		{
			ImGui::TextColored(
				kColInfo,
				"Âncora atual: (%d, %d)",
				pField->m_AutoStartPointX,
				pField->m_AutoStartPointY);
			ImGui::SameLine();
			if (ImGui::SmallButton("Ancorar Posição Atual"))
				pField->ApplyCCMutation(4, 1, true, true);
		}

		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Modo de Auto-Poção & Barra de Skills");
		ImGui::Separator();

		constexpr const char* kPotLabels[4] = { "Padrão (Todos)", "HP", "MP", "HP + MP" };
		for (int pm = 0; pm < 4; ++pm)
		{
			if (pm > 0)
				ImGui::SameLine(0.0f, 10.0f);
			if (ImGui::RadioButton(kPotLabels[pm], pField->m_AutoHpMp == pm))
				pField->ApplyCCMutation(10, pm, false, false);
		}

		ImGui::Spacing();
		if (ImGui::RadioButton("Barra 1 (Slots 1..10)", pField->m_bSkillBeltSwitch == 0))
			pField->SetSkillBeltPage(0);
		ImGui::SameLine(0.0f, 14.0f);
		if (ImGui::RadioButton("Barra 2 (Slots 11..20)", pField->m_bSkillBeltSwitch != 0))
			pField->SetSkillBeltPage(1);
	}
	ImGui::EndChild();

	ImGui::SameLine();

	if (ImGui::BeginChild("CcThresholdsChild", ImVec2(0.0f, availH), ImGuiChildFlags_Borders))
	{
		ImGui::TextColored(kColGold, "Limiar de Poção de HP (%)");
		ImGui::Separator();

		int hpPct = g_GameAuto_hpValue;
		ImGui::SetNextItemWidth(-1.0f);
		if (ImGui::SliderInt("##cc_hp_slider", &hpPct, 0, 90, hpPct == 0 ? "Desativado (0%%)" : "%d%% de HP"))
			pField->ApplyCCMutation(6, hpPct, false, false);

		constexpr int kPresets[5] = { 0, 30, 50, 70, 90 };
		constexpr const char* kPresetNames[5] = { "OFF", "30%", "50%", "70%", "90%" };
		for (int i = 0; i < 5; ++i)
		{
			if (i > 0)
				ImGui::SameLine(0.0f, 6.0f);
			ImGui::PushID(300 + i);
			if (ImGui::SmallButton(kPresetNames[i]))
				pField->ApplyCCMutation(6, kPresets[i], false, true);
			ImGui::PopID();
		}

		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Ração Automática de Montaria (%)");
		ImGui::Separator();

		int mountPct = g_GameAuto_mountValue;
		ImGui::SetNextItemWidth(-1.0f);
		if (ImGui::SliderInt("##cc_mount_slider", &mountPct, 0, 90, mountPct == 0 ? "Desativado (0%%)" : "%d%% de HP Montaria"))
			pField->ApplyCCMutation(8, mountPct, false, false);

		for (int i = 0; i < 5; ++i)
		{
			if (i > 0)
				ImGui::SameLine(0.0f, 6.0f);
			ImGui::PushID(400 + i);
			if (ImGui::SmallButton(kPresetNames[i]))
				pField->ApplyCCMutation(8, kPresets[i], false, true);
			ImGui::PopID();
		}

		ImGui::Spacing();
		ImGui::Separator();
		ImGui::TextColored(kColGold, "Telemetria Tática em Tempo Real");

		const bool isActive = (g_GameAuto != 0);
		ImGui::TextColored(
			isActive ? kColOk : kColMuted,
			isActive ? "• Automação C.C ATIVA" : "• Automação C.C em espera (Manual)");

		if (pField->m_pAutoTarget && pField->m_pAutoTarget->m_szName[0] != '\0')
		{
			ImGui::TextColored(
				kColAmber,
				"Alvo atual: %s (#%u)",
				pField->m_pAutoTarget->m_szName,
				pField->m_pAutoTarget->m_dwID);
		}
		else
		{
			ImGui::TextColored(kColMuted, "Alvo atual: Nenhum");
		}

		if (pField->m_pMyHuman && pField->m_AutoPostionUse == 1 && pField->m_AutoStartPointX > 0)
		{
			const int dx = static_cast<int>(pField->m_pMyHuman->m_vecPosition.x) - pField->m_AutoStartPointX;
			const int dy = static_cast<int>(pField->m_pMyHuman->m_vecPosition.y) - pField->m_AutoStartPointY;
			const int dist = BASE_GetDistance(
				static_cast<int>(pField->m_pMyHuman->m_vecPosition.x),
				static_cast<int>(pField->m_pMyHuman->m_vecPosition.y),
				pField->m_AutoStartPointX,
				pField->m_AutoStartPointY);
			ImGui::Text("Distância da âncora: %d tiles (%+d, %+d)", dist, dx, dy);
		}

		ImGui::Spacing();
		if (g_GameAuto != 0)
		{
			if (ImGui::Button("PARAR AUTOMAÇÃO C.C", ImVec2(-1.0f, 30.0f)))
				pField->ApplyCCMutation(2, 0, false, false);
		}
		else
		{
			if (ImGui::Button("INICIAR MACRO DE SKILL", ImVec2(-1.0f, 30.0f)))
				pField->ApplyCCMutation(2, 2, true, false);
		}
	}
	ImGui::EndChild();
}

void QolHub::RenderVisualOptionsTab()
{
	TMFieldScene* pField = nullptr;
	if (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
		pField = static_cast<TMFieldScene*>(g_pCurrentScene);

	const float availW = ImGui::GetContentRegionAvail().x;
	const float availH = ImGui::GetContentRegionAvail().y;
	const float leftW = availW * 0.50f;

	if (ImGui::BeginChild("VisEffectsChild", ImVec2(leftW, availH), ImGuiChildFlags_Borders))
	{
		ImGui::TextColored(kColGold, "Desempenho & Efeitos Gráficos");
		ImGui::Separator();

		if (g_pDevice)
		{
			bool drawFps = (g_pDevice->m_bDrawFPS != 0);
			if (ImGui::Checkbox("Exibir Contador de FPS no HUD", &drawFps))
			{
				g_pDevice->m_bDrawFPS = drawFps ? 1 : 0;
				if (pField)
					pField->UpdateScoreUI(0);
			}

			bool showParticles = (g_pDevice->m_bShowEffects != 0 && g_bHideEffect == 0);
			if (ImGui::Checkbox("Renderizar Partículas & Efeitos 3D", &showParticles))
			{
				g_pDevice->m_bShowEffects = showParticles ? 1 : 0;
				g_bHideEffect = showParticles ? 0 : 1;
			}
		}

		bool showBuffAuras = (g_bHideSkillBuffEffect == 0 && g_bHideSkillBuffEffect2 == 0);
		if (ImGui::Checkbox("Exibir Auras de Buffs Contínuos", &showBuffAuras))
		{
			g_bHideSkillBuffEffect = showBuffAuras ? 0 : 1;
			g_bHideSkillBuffEffect2 = showBuffAuras ? 0 : 1;
		}

		if (pField)
		{
			bool showExpNotices = (pField->m_bShowExp == 0);
			if (ImGui::Checkbox("Mostrar Avisos de EXP / CP no Chat", &showExpNotices))
				pField->m_bShowExp = showExpNotices ? 0 : 1;
		}

		ImGui::Spacing();
		ImGui::TextColored(kColGold, "Perfis Rápidos");
		ImGui::Separator();

		if (ImGui::Button("Qualidade Máxima", ImVec2(-1.0f, 28.0f)))
		{
			if (g_pDevice)
				g_pDevice->m_bShowEffects = 1;
			g_bHideEffect = 0;
			g_bHideSkillBuffEffect = 0;
			g_bHideSkillBuffEffect2 = 0;
		}
		if (ImGui::Button("Modo Guerra / Alto FPS (Limpo)", ImVec2(-1.0f, 28.0f)))
		{
			if (g_pDevice)
			{
				g_pDevice->m_bDrawFPS = 1;
				g_pDevice->m_bShowEffects = 0;
			}
			g_bHideEffect = 1;
			g_bHideSkillBuffEffect = 1;
			g_bHideSkillBuffEffect2 = 1;
			if (pField)
				pField->UpdateScoreUI(0);
		}
	}
	ImGui::EndChild();

	ImGui::SameLine();

	if (ImGui::BeginChild("VisCamChatChild", ImVec2(0.0f, availH), ImGuiChildFlags_Borders))
	{
		ImGui::TextColored(kColGold, "Ângulo de Câmera 3D");
		ImGui::Separator();

		if (!pField)
		{
			ImGui::TextColored(kColMuted, "Disponível em campo.");
		}
		else
		{
			const bool inDungeon = (pField->m_bIsDungeon == 1);
			if (ImGui::RadioButton("Câmera 1: Panorâmica (Distante)", pField->m_nCameraMode == 0))
				pField->SetCameraViewMode(0);

			ImGui::BeginDisabled(inDungeon);
			if (ImGui::RadioButton("Câmera 2: Média (Padrão)", pField->m_nCameraMode == 1))
				pField->SetCameraViewMode(1);
			ImGui::EndDisabled();
			if (inDungeon && ImGui::IsItemHovered(ImGuiHoveredFlags_AllowWhenDisabled))
				ImGui::SetTooltip("Desativada automaticamente dentro de dungeons.");

			if (ImGui::RadioButton("Câmera 3: Próxima (Imersiva)", pField->m_nCameraMode == 2))
				pField->SetCameraViewMode(2);

			if (ImGui::SmallButton("Alternar Câmera"))
				pField->SetCameraView();

			ImGui::Spacing();
			ImGui::TextColored(kColGold, "Opacidade do Fundo do Chat");
			ImGui::Separator();

			constexpr const char* kBackdropLabels[5] = {
				"Suave (40%)",
				"Médio (53%)",
				"Forte (67%)",
				"Sólido (100%)",
				"Transparente (0%)",
			};
			int curStep = pField->GetChatBackdropStep();
			for (int s = 0; s < 5; ++s)
			{
				if (ImGui::RadioButton(kBackdropLabels[s], curStep == s))
					pField->SetChatBackdropStep(s);
			}
		}
	}
	ImGui::EndChild();
}
