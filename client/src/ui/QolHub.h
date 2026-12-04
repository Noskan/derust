#pragma once

#include <cstddef>

class SControlContainer;
class QolLayeredPanel;
class QolLayeredText;
class QolNativeButton;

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
/// - Janela principal: `UI/CommonBox.wyt` (Set 444), card interno `NUI/popup.wyt` (Set 558),
///   botoes/abas `NUI/main.wyt` (Set 543) e botao fechar `UI/character2.wyt` (Set 237).
/// - Renderiza nas camadas dedicadas `UI_LAYER_OVERLAY_BASE..+3` (sempre acima de HP/montaria/nomes
///   e abaixo de tooltips/cursor).
class QolHub
{
public:
	static constexpr unsigned int CTRL_HUD_BTN = 95000;
	static constexpr unsigned int CTRL_ROOT_PANEL = 95001;
	static constexpr unsigned int CTRL_CLOSE_BTN = 95002;
	static constexpr unsigned int CTRL_TP_CAT_BASE = 95020;
	static constexpr unsigned int CTRL_TP_ROW_BASE = 95030;
	static constexpr unsigned int CTRL_TP_ACTION_BTN = 95045;

	static constexpr int MAX_VISIBLE_ROWS = 10;
	static constexpr unsigned int CLIENT_COOLDOWN_MS = 5000;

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

	/// Atualiza status de nivel/coordenadas/cooldown enquanto o Hub estiver aberto.
	void UpdatePeriodic(unsigned int dwServerTime);

private:
	void SelectCategory(QolTpCategory category);
	void SelectRow(int rowIndex);
	void RefreshAll(unsigned int dwServerTime);
	void RefreshDetails(unsigned int dwServerTime);
	void SendTeleportForSelection(unsigned int dwServerTime);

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
	QolNativeButton* m_pCloseBtn;
	QolLayeredText* m_pPlayerBadge;

	QolNativeButton* m_pCatBtns[static_cast<int>(QolTpCategory::Count)];
	QolLayeredText* m_pCatLabels[static_cast<int>(QolTpCategory::Count)];

	QolNativeButton* m_pRowBtns[MAX_VISIBLE_ROWS];
	QolLayeredText* m_pRowNameTexts[MAX_VISIBLE_ROWS];
	QolLayeredText* m_pRowBadgeTexts[MAX_VISIBLE_ROWS];

	QolLayeredText* m_pDetailTitle;
	QolLayeredText* m_pDetailCategory;
	QolLayeredText* m_pDetailCoords;
	QolLayeredText* m_pDetailReq;
	QolLayeredText* m_pDetailDesc[3];
	QolLayeredText* m_pDetailStatus;
	QolNativeButton* m_pTeleportBtn;
	QolLayeredText* m_pTeleportBtnLabel;

	QolTpCategory m_eActiveCategory;
	int m_nSelectedRow;
	unsigned int m_dwLastTeleportSent;
	unsigned int m_dwLastRefreshTick;
	bool m_bInitialized;
};
