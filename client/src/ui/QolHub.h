#pragma once

#include <cstddef>

class SControlContainer;
class SPanel;
class SText;
class QolButton;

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

/// Hub unificado de Qualidade de Vida (QoL) do cliente.
///
/// - Botao compacto no HUD (`QoL [F5]`) + atalho de teclado `F5` (e `ESC` para fechar).
/// - Estrutura em abas de modulo no topo (com `Teleporte` ativo e espaco pronto para futuras
///   telas de QoL: Quests, Eventos, Droplist) e sub-abas por categoria de destino.
/// - Todos os controles sao registrados no `SControlContainer` da cena (que detem o ciclo de vida).
class QolHub
{
public:
	static constexpr unsigned int CTRL_HUD_BTN = 95000;
	static constexpr unsigned int CTRL_ROOT_PANEL = 95001;
	static constexpr unsigned int CTRL_CLOSE_BTN = 95002;
	static constexpr unsigned int CTRL_HUB_TAB_BASE = 95010;
	static constexpr unsigned int CTRL_TP_CAT_BASE = 95020;
	static constexpr unsigned int CTRL_TP_ROW_BASE = 95030;
	static constexpr unsigned int CTRL_TP_ACTION_BTN = 95045;

	static constexpr int MAX_VISIBLE_ROWS = 10;
	static constexpr unsigned int CLIENT_COOLDOWN_MS = 5000;

	QolHub();

	/// Cria os controles programaticamente e registra no `SControlContainer`.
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
	QolButton* m_pHudBtn;
	SText* m_pHudBtnLabel;

	SPanel* m_pRootPanel;
	QolButton* m_pCloseBtn;
	SText* m_pPlayerBadge;

	QolButton* m_pHubTabTeleport;
	QolButton* m_pCatBtns[static_cast<int>(QolTpCategory::Count)];
	SPanel* m_pCatUnderline[static_cast<int>(QolTpCategory::Count)];

	QolButton* m_pRowBtns[MAX_VISIBLE_ROWS];
	SText* m_pRowNameTexts[MAX_VISIBLE_ROWS];
	SText* m_pRowBadgeTexts[MAX_VISIBLE_ROWS];

	SText* m_pDetailTitle;
	SText* m_pDetailCategory;
	SText* m_pDetailCoords;
	SText* m_pDetailReq;
	SText* m_pDetailDesc[3];
	SText* m_pDetailStatus;
	QolButton* m_pTeleportBtn;
	SText* m_pTeleportBtnLabel;

	QolTpCategory m_eActiveCategory;
	int m_nSelectedRow;
	unsigned int m_dwLastTeleportSent;
	unsigned int m_dwLastRefreshTick;
	bool m_bInitialized;
};
