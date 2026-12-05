#pragma once

#include <cstddef>

struct MSG_QolLootFilter;
class SControlContainer;
class QolLayeredPanel;
class QolLayeredText;
class QolNativeButton;

/// Modulos (abas principais) disponiveis dentro do Hub de QoL `[F5]`.
enum class QolHubModule : int
{
	Teleport = 0,
	LootFilter = 1,
	Count = 2,
};

/// Categorias da Central de Teleporte (espelham `services/tmsrv-core/src/systems/qol_teleport.rs`).
enum class QolTpCategory : int
{
	City = 0,
	Quest = 1,
	Farm = 2,
	BossEvent = 3,
	Count = 4,
};

/// Metadados de exibicao de cada destino do Hub de QoL (coordenadas/regras autoritativas ficam no servidor).
struct QolTpDestination
{
	unsigned short id;
	QolTpCategory category;
	const char* name;
	int x;
	int y;
	int minLevel;
	bool dynamicKingdom;
	const char* badge;
	const char* descLine1;
	const char* descLine2;
	const char* descLine3;
};

/// Hub unificado de Qualidade de Vida (QoL) do cliente usando os paineis e botoes nativos do jogo.
///
/// - Janela principal: `UI/CommonBox.wyt` (Set 444), cards internos `NUI/popup.wyt` (Set 558),
///   botoes/abas `NUI/main.wyt` (Set 543) e botao fechar `UI/character2.wyt` (Set 237).
/// - Renderiza nas camadas dedicadas `30..31` (HUD) e `32..35` (janela do Hub), sempre acima
///   de HP/montaria/nomes (`0..29`) e abaixo de tooltips (`38`) e cursor (`39`).
class QolHub
{
public:
	static constexpr unsigned int CTRL_HUD_BTN = 95000;
	static constexpr unsigned int CTRL_ROOT_PANEL = 95001;
	static constexpr unsigned int CTRL_CLOSE_BTN = 95002;
	static constexpr unsigned int CTRL_MODULE_BASE = 95010;
	static constexpr unsigned int CTRL_TP_CAT_BASE = 95020;
	static constexpr unsigned int CTRL_ROW_BASE = 95030;
	static constexpr unsigned int CTRL_ACTION_BTN = 95045;
	static constexpr unsigned int CTRL_LOOT_PRESET_BASE = 95050;
	static constexpr unsigned int CTRL_LOOT_ROW_BASE = 95060;
	static constexpr unsigned int CTRL_LOOT_GRADE_BASE = 95070;
	static constexpr unsigned int CTRL_LOOT_QUALITY_BASE = 95080;

	static constexpr int MAX_VISIBLE_ROWS = 10;
	static constexpr int LOOT_PRESET_COUNT = 3;
	static constexpr int LOOT_ROW_COUNT = 8;
	static constexpr int LOOT_GRADE_COUNT = 6;
	static constexpr int LOOT_QUALITY_COUNT = 4;
	static constexpr unsigned int CLIENT_COOLDOWN_MS = 5000;

	// Bitmask de categorias do Filtro de Drop (espelha `qol_loot_filter.rs`).
	static constexpr unsigned short LOOT_CAT_WEAPONS = 1u << 0;
	static constexpr unsigned short LOOT_CAT_ARMOR = 1u << 1;
	static constexpr unsigned short LOOT_CAT_ACCESSORIES = 1u << 2;
	static constexpr unsigned short LOOT_CAT_POTIONS = 1u << 3;
	static constexpr unsigned short LOOT_CAT_REFINE = 1u << 4;
	static constexpr unsigned short LOOT_CAT_MOUNTS = 1u << 5;
	static constexpr unsigned short LOOT_CAT_MISC = 1u << 6;
	static constexpr unsigned short LOOT_CAT_ALL = 0x007Fu;

	// Bitmask de Grades A..F (`EF_ITEMLEVEL 1..6`).
	static constexpr unsigned char LOOT_GRADE_A = 1u << 0;
	static constexpr unsigned char LOOT_GRADE_B = 1u << 1;
	static constexpr unsigned char LOOT_GRADE_C = 1u << 2;
	static constexpr unsigned char LOOT_GRADE_D = 1u << 3;
	static constexpr unsigned char LOOT_GRADE_E = 1u << 4;
	static constexpr unsigned char LOOT_GRADE_F = 1u << 5;
	static constexpr unsigned char LOOT_GRADE_ALL = 0x3Fu;

	// Bitmask de Qualidades de Armaduras (`entry.grade 1..4`).
	static constexpr unsigned char LOOT_QUALITY_NORMAL = 1u << 0;
	static constexpr unsigned char LOOT_QUALITY_MYSTIC = 1u << 1;
	static constexpr unsigned char LOOT_QUALITY_ARCANE = 1u << 2;
	static constexpr unsigned char LOOT_QUALITY_LEGEND = 1u << 3;
	static constexpr unsigned char LOOT_QUALITY_ALL = 0x0Fu;

	QolHub();

	/// Cria os controles com os paineis nativos do jogo e registra no `SControlContainer`.
	void Init(SControlContainer* pContainer);

	/// Limpa referencias nao-proprietarias (a destruicao dos controles pertence ao container).
	void Reset();

	void SetVisible(int bVisible);
	void Toggle();
	int IsVisible() const;

	/// Trata cliques e duplo-cliques nos controles do Hub (`idwEvent == 0` clique, `1` duplo-clique).
	int OnControlEvent(unsigned int idwControlID, unsigned int idwEvent);

	/// Atualiza status de nivel/coordenadas/cooldown e sincroniza filtro salvo ao entrar em campo.
	void UpdatePeriodic(unsigned int dwServerTime);

	/// Processa confirmacao e estatisticas ao vivo de `MSG_QolLootFilter` (`0x3F1`) vindas do servidor.
	void OnPacketLootFilter(const MSG_QolLootFilter* pPkt);

private:
	void SelectModule(QolHubModule mod);
	void SelectCategory(QolTpCategory category);
	void SelectRow(int rowIndex);
	void ApplyLootPreset(int presetIndex);
	void HandleLootRowClick(int rowIndex);
	void HandleLootGradeClick(int gradeIndex);
	void HandleLootQualityClick(int qualityIndex);
	void RefreshAll(unsigned int dwServerTime);
	void RefreshTeleportView(unsigned int dwServerTime);
	void RefreshTeleportDetails(unsigned int dwServerTime);
	void RefreshLootView();
	void RefreshLootDetails();
	void SendTeleportForSelection(unsigned int dwServerTime);
	void SendLootFilterSync(unsigned char flags);
	void LoadLootConfigLocal();
	void SaveLootConfigLocal() const;

	const QolTpDestination* GetCategoryDestination(QolTpCategory category, int rowIndex) const;
	int GetCategoryCount(QolTpCategory category) const;
	bool IsPlayerEvolved() const;
	int GetPlayerDisplayLevel() const;
	bool IsPlayerAlive() const;
	bool CanTeleportTo(const QolTpDestination* dest, unsigned int dwServerTime, char* outReason, size_t outReasonLen) const;

	SControlContainer* m_pContainer;
	QolNativeButton* m_pHudBtn;
	QolLayeredText* m_pHudBtnLabel;

	QolLayeredPanel* m_pRootPanel;
	QolLayeredText* m_pTitleText;
	QolNativeButton* m_pCloseBtn;
	QolLayeredText* m_pPlayerBadge;

	QolNativeButton* m_pModuleBtns[static_cast<int>(QolHubModule::Count)];
	QolLayeredText* m_pModuleLabels[static_cast<int>(QolHubModule::Count)];

	QolNativeButton* m_pCatBtns[static_cast<int>(QolTpCategory::Count)];
	QolLayeredText* m_pCatLabels[static_cast<int>(QolTpCategory::Count)];

	QolNativeButton* m_pLootPresetBtns[LOOT_PRESET_COUNT];
	QolLayeredText* m_pLootPresetLabels[LOOT_PRESET_COUNT];

	// Linhas do Teleporte (10 slots).
	QolNativeButton* m_pRowBtns[MAX_VISIBLE_ROWS];
	QolLayeredText* m_pRowNameTexts[MAX_VISIBLE_ROWS];
	QolLayeredText* m_pRowBadgeTexts[MAX_VISIBLE_ROWS];

	// Controles do Filtro de Drop: 8 linhas (chave geral + 7 categorias) + chips Grade A-F + chips Qualidade.
	QolNativeButton* m_pLootRowBtns[LOOT_ROW_COUNT];
	QolLayeredText* m_pLootRowNames[LOOT_ROW_COUNT];
	QolLayeredText* m_pLootRowBadges[LOOT_ROW_COUNT];
	QolLayeredText* m_pGradeSectionLabel;
	QolNativeButton* m_pGradeBtns[LOOT_GRADE_COUNT];
	QolLayeredText* m_pGradeLabels[LOOT_GRADE_COUNT];
	QolLayeredText* m_pQualitySectionLabel;
	QolNativeButton* m_pQualityBtns[LOOT_QUALITY_COUNT];
	QolLayeredText* m_pQualityLabels[LOOT_QUALITY_COUNT];

	// Coluna direita compartilhada (3 cards popup.wyt).
	QolLayeredText* m_pDetailTitle;
	QolLayeredText* m_pDetailCategory;
	QolLayeredText* m_pDetailCoords;
	QolLayeredText* m_pDetailReq;
	QolLayeredText* m_pDetailDesc[3];
	QolLayeredText* m_pDetailStatus;
	QolLayeredText* m_pBotHint1;
	QolLayeredText* m_pBotHint2;

	QolNativeButton* m_pActionBtn;
	QolLayeredText* m_pActionBtnLabel;
	QolLayeredText* m_pFooterLeft;

	QolHubModule m_eActiveModule;
	QolTpCategory m_eActiveCategory;
	int m_nSelectedRow;
	int m_nLootFocusIdx; // 0..7 = loot rows, 8 = Grades A-F, 9 = Qualidades
	unsigned int m_dwLastTeleportSent;
	unsigned int m_dwLastRefreshTick;
	bool m_bInitialized;

	// Estado do Filtro de Drop & Auto-Venda (persistido em `QolLootFilter.cfg` + sincronizado com o TMSrv).
	bool m_bLootEnabled;
	unsigned short m_wLootCategoryMask;
	unsigned char m_cLootGradeMask;
	unsigned char m_cLootQualityMask;
	unsigned int m_dwLootSoldCount;
	unsigned int m_dwLootGoldEarned;
	bool m_bLootSynced;
	bool m_bLootHasLocalConfig;
};
