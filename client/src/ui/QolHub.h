#pragma once

#include <cstddef>

struct MSG_QolLootFilter;
class SControlContainer;
struct TmQolEngine;

/// Modulos (abas principais) disponiveis dentro do Hub de QoL `[F5]`.
enum class QolHubModule : int
{
	Teleport = 0,
	LootFilter = 1,
	CombatControl = 2,
	VisualOptions = 3,
	Count = 4,
};

/// Categorias da Central de Teleporte (espelham `services/tmclient-gameplay/src/qol_catalog.rs`).
enum class QolTpCategory : int
{
	City = 0,
	Quest = 1,
	Farm = 2,
	BossEvent = 3,
	Count = 4,
};

/// Hub unificado de Qualidade de Vida (QoL) do cliente: Humble View em Dear ImGui sobre DirectX 9
/// apoiada pelo motor `#![forbid(unsafe_code)]` em `services/tmclient-gameplay`.
class QolHub
{
public:
	static constexpr int LOOT_PRESET_COUNT = 3;
	static constexpr int LOOT_ROW_COUNT = 8;
	static constexpr int LOOT_GRADE_COUNT = 6;
	static constexpr int LOOT_QUALITY_COUNT = 4;
	static constexpr unsigned int CLIENT_COOLDOWN_MS = 5000;

	static constexpr unsigned short LOOT_CAT_WEAPONS = 1u << 0;
	static constexpr unsigned short LOOT_CAT_ARMOR = 1u << 1;
	static constexpr unsigned short LOOT_CAT_ACCESSORIES = 1u << 2;
	static constexpr unsigned short LOOT_CAT_POTIONS = 1u << 3;
	static constexpr unsigned short LOOT_CAT_REFINE = 1u << 4;
	static constexpr unsigned short LOOT_CAT_MOUNTS = 1u << 5;
	static constexpr unsigned short LOOT_CAT_MISC = 1u << 6;
	static constexpr unsigned short LOOT_CAT_ALL = 0x007Fu;

	static constexpr unsigned char LOOT_GRADE_A = 1u << 0;
	static constexpr unsigned char LOOT_GRADE_B = 1u << 1;
	static constexpr unsigned char LOOT_GRADE_C = 1u << 2;
	static constexpr unsigned char LOOT_GRADE_D = 1u << 3;
	static constexpr unsigned char LOOT_GRADE_E = 1u << 4;
	static constexpr unsigned char LOOT_GRADE_F = 1u << 5;
	static constexpr unsigned char LOOT_GRADE_ALL = 0x3Fu;

	static constexpr unsigned char LOOT_QUALITY_NORMAL = 1u << 0;
	static constexpr unsigned char LOOT_QUALITY_MYSTIC = 1u << 1;
	static constexpr unsigned char LOOT_QUALITY_ARCANE = 1u << 2;
	static constexpr unsigned char LOOT_QUALITY_LEGEND = 1u << 3;
	static constexpr unsigned char LOOT_QUALITY_ALL = 0x0Fu;

	QolHub();
	~QolHub();

	void Init(SControlContainer* pContainer);
	void Reset();

	void SetVisible(int bVisible);
	void OpenModule(QolHubModule mod);
	void Toggle();
	int IsVisible() const;

	int OnControlEvent(unsigned int idwControlID, unsigned int idwEvent);
	void UpdatePeriodic(unsigned int dwServerTime);
	void OnPacketLootFilter(const MSG_QolLootFilter* pPkt);

	/// Consulta estado resumido (filtro ativo e tooltip) para o dock HUD estilo MMO.
	void GetHudStatus(int& outLootEnabled, char* outTooltip, std::size_t tooltipCap) const;

	/// Renderiza (quando visivel) a janela principal em Dear ImGui com visual MMO.
	void RenderImGui(unsigned int dwServerTime);

private:
	void RenderTeleportTab(unsigned int dwServerTime);
	void RenderLootFilterTab();
	void RenderCombatControlTab();
	void RenderVisualOptionsTab();
	void DispatchLootMutation(int kind, int arg, int keep, int helpIdx);

	TmQolEngine* m_pEngine;
	char m_szSearch[64];
	int m_pendingTab = -1;
};
