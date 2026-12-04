#include "core/pch.h"
#include "ui/QolHub.h"
#include "ui/SControl.h"
#include "ui/SControlContainer.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "core/TimerManager.h"
#include "audio/dsutil.h"
#include "scene/TMObjectContainer.h"
#include "scene/TMFieldScene.h"
#include "entities/TMHuman.h"
#include "render/RenderDevice.h"
#include "common/Basedef.h"

#include <cstdio>
#include <cstring>

namespace
{
	// Paleta medieval-escura harmonizada com o HUD classico do WYD.
	constexpr unsigned int COL_BG_WINDOW = 0xEA10141E;
	constexpr unsigned int COL_BG_HEADER = 0xF2171D2C;
	constexpr unsigned int COL_BG_SUBBAR = 0xDD141926;
	constexpr unsigned int COL_BG_CARD = 0xD8151B28;
	constexpr unsigned int COL_BORDER_GOLD = 0xCCB8943A;
	constexpr unsigned int COL_BORDER_SUBTLE = 0x8835415C;

	constexpr unsigned int COL_BTN_NORMAL = 0xCC1C2334;
	constexpr unsigned int COL_BTN_HOVER = 0xEE2B3650;
	constexpr unsigned int COL_BTN_PRESSED = 0xFF212B42;
	constexpr unsigned int COL_BTN_SELECTED = 0xEE2D3B59;
	constexpr unsigned int COL_BTN_DISABLED = 0x9920242E;

	constexpr unsigned int COL_ROW_EVEN = 0xAA171D2B;
	constexpr unsigned int COL_ROW_ODD = 0xAA131824;
	constexpr unsigned int COL_ROW_HOVER = 0xDD253048;
	constexpr unsigned int COL_ROW_SELECTED = 0xEE2F3F61;

	constexpr unsigned int COL_CTA_NORMAL = 0xEE1F6E4A;
	constexpr unsigned int COL_CTA_HOVER = 0xFF288B5D;
	constexpr unsigned int COL_CTA_PRESSED = 0xFF19583B;
	constexpr unsigned int COL_CTA_DISABLED = 0xBB2C313D;

	constexpr unsigned int COL_CLOSE_NORMAL = 0xCC7A2323;
	constexpr unsigned int COL_CLOSE_HOVER = 0xEEB33232;
	constexpr unsigned int COL_CLOSE_PRESSED = 0xFF5C1919;

	constexpr unsigned int COL_HUD_NORMAL = 0xCC161C2A;
	constexpr unsigned int COL_HUD_HOVER = 0xEE26324B;
	constexpr unsigned int COL_HUD_OPEN = 0xEE3B3318;

	constexpr unsigned int COL_TXT_GOLD = 0xFFFFD86B;
	constexpr unsigned int COL_TXT_WHITE = 0xFFF2F5FA;
	constexpr unsigned int COL_TXT_MUTED = 0xFFA4B0C6;
	constexpr unsigned int COL_TXT_OK = 0xFF7BE88C;
	constexpr unsigned int COL_TXT_ERR = 0xFFFF7A7A;
	constexpr unsigned int COL_TXT_INFO = 0xFF8CC8FF;

	constexpr QolTpDestination kDestinations[] = {
		// --- Cidades (1..6) ---
		{ 1, QolTpCategory::City, "Armia", 2100, 2100, 1, false, "Livre",
		  "Cidade inicial e praca central.", "Acesso rapido a Kibita, Ferreiro", "e Mestre Grifo." },
		{ 2, QolTpCategory::City, "Azran", 2480, 1716, 1, false, "Livre",
		  "Praca central de Azran.", "Perto de Dragao de Azran, Jeffi,", "Shaman e Guarda Carga." },
		{ 3, QolTpCategory::City, "Erion", 2456, 2016, 1, false, "Livre",
		  "Praca central de Erion.", "Perto do Mestre de Montaria", "e NPCs de suporte." },
		{ 4, QolTpCategory::City, "Noatun", 1052, 1726, 1, false, "Livre",
		  "Cidade do Castelo de Noatun.", "Perto de GodGovernment, Perzen", "e Guarda Carga Angela." },
		{ 5, QolTpCategory::City, "Nippleheim (Gelo)", 3650, 3110, 1, false, "Livre",
		  "Cidade gelada de Nippleheim.", "Perto de Shany, Juli e acesso", "aos campos de Gelo." },
		{ 6, QolTpCategory::City, "Vila Kefra (Odin)", 3258, 1700, 1, false, "Livre",
		  "Continente Desconhecido.", "Acesso direto a Alquimista Odin,", "Uxmal e Urnammu." },

		// --- Quests: Entrada / NPC (10..16) ---
		{ 10, QolTpCategory::Quest, "Coveiro (Lv 40-115)", 2371, 2099, 1, false, "NPC",
		  "Leva ate o NPC Coveiro.", "Requer Vela do Coveiro e nivel", "40 a 115 (Mortal/Arch)." },
		{ 11, QolTpCategory::Quest, "Jardim de Deus (Lv 116-190)", 2221, 1714, 1, false, "NPC",
		  "Leva ate o NPC Jardineiro.", "Requer Colheita do Jardineiro", "e nivel 116 a 190." },
		{ 12, QolTpCategory::Quest, "Kaizen / Cav. Negro (191-265)", 454, 3908, 1, false, "NPC",
		  "Leva ate a Patrulha na Dungeon.", "Requer Cura do Batedor e nivel", "191 a 265 (Mortal/Arch)." },
		{ 13, QolTpCategory::Quest, "Hidra Imortal (Lv 266-320)", 668, 3766, 1, false, "NPC",
		  "Leva ate a Patrulha da Hidra.", "Requer Mana do Batedor e nivel", "266 a 320 (Mortal/Arch)." },
		{ 14, QolTpCategory::Quest, "Elfos / Infelicidade (321-350)", 1305, 4036, 1, false, "NPC",
		  "Leva ate o Guarda no Submundo.", "Requer Emblema do Guarda e", "nivel 321 a 350." },
		{ 15, QolTpCategory::Quest, "Lider Aprendiz (Formatura)", 1705, 1726, 1, false, "NPC",
		  "Leva ao NPC Lider Aprendiz.", "Quest de formatura e capa de", "aprendiz no Reino." },
		{ 16, QolTpCategory::Quest, "Mestre Haby (Armia)", 2148, 2070, 1, false, "NPC",
		  "Leva ao NPC Mestre Haby.", "Quest de reset de pontos e", "suporte de progressao." },

		// --- Farm (20..29) ---
		{ 20, QolTpCategory::Farm, "Cemiterio de Armia", 2370, 2106, 1, false, "Lv 1+",
		  "Area inicial fora de Armia.", "Otimo para niveis baixos e", "drop de itens iniciais." },
		{ 21, QolTpCategory::Farm, "Meio-Orc (Armia)", 2508, 2101, 30, false, "Lv 30+",
		  "Campo leste de Armia.", "Spot classico de Meio-Orcs", "fora da zona de Torre." },
		{ 22, QolTpCategory::Farm, "Ciclopes (Azran)", 2241, 1474, 60, false, "Lv 60+",
		  "Planicie de Azran.", "Ciclopes Sangrentos para", "up intermediario e gold." },
		{ 23, QolTpCategory::Farm, "Dungeon 1 (Cav. Caveira)", 724, 3781, 100, false, "Lv 100+",
		  "Primeiro andar da Dungeon.", "Cavaleiros Caveira e Golems", "para farm consistente." },
		{ 24, QolTpCategory::Farm, "Dungeon 2 (Golem de Fogo)", 959, 3813, 150, false, "Lv 150+",
		  "Segundo andar da Dungeon.", "Golems de Fogo e caminho para", "Dragon Lich." },
		{ 25, QolTpCategory::Farm, "Submundo 1 (Aquagolem)", 1333, 3994, 200, false, "Lv 200+",
		  "Primeiro andar do Submundo.", "Aquagolems e Cavaleiros", "Elfos Negros." },
		{ 26, QolTpCategory::Farm, "Submundo 2 (Morlock/Gorgon)", 1437, 3741, 250, false, "Lv 250+",
		  "Segundo andar do Submundo.", "Demo Gorgon e Morlocks para", "up avancado Mortal." },
		{ 27, QolTpCategory::Farm, "Deserto Kult (Tauron)", 1543, 1726, 280, false, "Lv 280+",
		  "Deserto de Kult.", "Taurons e Aranhas Inferno", "com bom drop de farm." },
		{ 28, QolTpCategory::Farm, "Kefra (Cropper / Lich)", 2367, 4024, 320, false, "Lv 320+",
		  "Territorio de Kefra.", "Horizon Cropper, Lich e", "Aranhas Douradas." },
		{ 29, QolTpCategory::Farm, "Gelo (Kalintz / Valquiria)", 3639, 2877, 350, false, "Lv 350+",
		  "Campos de Nippleheim.", "Homem/Mulher Kalintz e", "Valquirias (endgame)." },

		// --- Bosses & Eventos (30..34) ---
		{ 30, QolTpCategory::BossEvent, "Reino (Akelonia / Hekalotia)", 1702, 1726, 1, true, "Cla",
		  "Teleporta para seu Reino.", "Red (1690,1618), Blue", "(1690,1842) ou area neutra." },
		{ 31, QolTpCategory::BossEvent, "Hall do Kefra (Sobrevivente)", 2370, 3890, 300, false, "Lv 300+",
		  "Leva ate o NPC Sobrevivente.", "Ponto de acesso ao Hall", "do Boss Kefra." },
		{ 32, QolTpCategory::BossEvent, "Pista de Runas (NPC Uxmal)", 3293, 1695, 200, false, "Lv 200+",
		  "Leva ate o NPC Uxmal.", "Entrada da Pista de Runas", "(mantem regras e runas)." },
		{ 33, QolTpCategory::BossEvent, "Altar de Odin (Alq. Odin)", 3237, 1693, 200, false, "Lv 200+",
		  "Leva ao Alquimista Odin.", "Composicoes avancadas e", "acesso a Urnammu." },
		{ 34, QolTpCategory::BossEvent, "Castelo Zakum (Entrada)", 2244, 1276, 100, false, "Lv 100+",
		  "Leva ao NPC Leaky Zakum.", "Entrada para o desafio do", "Castelo Zakum." },
	};

	constexpr const char* kCategoryLabels[static_cast<int>(QolTpCategory::Count)] = {
		"Cidades",
		"Quests",
		"Farm",
		"Bosses/Evt",
	};

	constexpr const char* kCategoryFullNames[static_cast<int>(QolTpCategory::Count)] = {
		"Categoria: Cidade",
		"Categoria: Quest (NPC / Entrada)",
		"Categoria: Area de Farm",
		"Categoria: Boss / Evento",
	};

	void SetSafeText(SText* pText, const char* szSrc)
	{
		if (!pText)
			return;
		char buf[128]{};
		if (szSrc && szSrc[0])
			std::snprintf(buf, sizeof(buf), "%s", szSrc);
		else
			buf[0] = '\0';
		pText->SetText(buf, 0);
	}

	float ComputeHubScale()
	{
		if (!g_pDevice)
			return 1.0f;
		float fScaleW = static_cast<float>(g_pDevice->m_dwScreenWidth) / 1024.0f;
		float fScaleH = static_cast<float>(g_pDevice->m_dwScreenHeight) / 768.0f;
		float fScale = (fScaleW < fScaleH) ? fScaleW : fScaleH;
		if (fScale < 0.88f)
			fScale = 0.88f;
		if (fScale > 1.32f)
			fScale = 1.32f;
		return fScale;
	}

	SPanel* CreateSolidPanel(float x, float y, float w, float h, unsigned int color)
	{
		auto* p = new SPanel(-2, 0.0f, 0.0f, 1.0f, 1.0f, color, RENDERCTRLTYPE::RENDER_IMAGE_STRETCH);
		p->SetRealPos(x, y);
		p->SetRealSize(w, h);
		p->m_bSelectEnable = 0;
		return p;
	}

	SText* CreateLabel(float x, float y, float w, float h, const char* text, unsigned int color, unsigned int align)
	{
		char buf[128]{};
		if (text && text[0])
			std::snprintf(buf, sizeof(buf), "%s", text);
		auto* p = new SText(-2, buf, color, 0.0f, 0.0f, 1.0f, 1.0f, 0, 0, SText::TEXT_TYPE_SHADOW, align);
		p->SetRealPos(x, y);
		p->SetRealSize(w, h);
		p->m_bSelectEnable = 0;
		return p;
	}

	void AddBorder(SPanel* parent, float w, float h, unsigned int color)
	{
		parent->AddChild(CreateSolidPanel(0.0f, 0.0f, w, 1.0f, color));
		parent->AddChild(CreateSolidPanel(0.0f, h - 1.0f, w, 1.0f, color));
		parent->AddChild(CreateSolidPanel(0.0f, 0.0f, 1.0f, h, color));
		parent->AddChild(CreateSolidPanel(w - 1.0f, 0.0f, 1.0f, h, color));
	}
}

/// Botao customizado do Hub de QoL:
/// - Evita o washout `0x01010101` de `SButton::Update` em botoes com texto embutido.
/// - Suporta paleta completa (normal/hover/pressed/selected/disabled), clique rapido e duplo clique.
class QolButton : public SButton
{
public:
	QolButton(
		unsigned int ctrlId,
		float x,
		float y,
		float w,
		float h,
		unsigned int normalCol,
		unsigned int hoverCol,
		unsigned int pressedCol,
		unsigned int selectedCol,
		unsigned int disabledCol,
		bool allowDoubleClick = false)
		: SButton(-2, 0.0f, 0.0f, 1.0f, 1.0f, normalCol, 1, nullptr)
		, m_dwNormalColor(normalCol)
		, m_dwHoverColor(hoverCol)
		, m_dwPressedColor(pressedCol)
		, m_dwSelectedColor(selectedCol)
		, m_dwDisabledColor(disabledCol)
		, m_bAllowDoubleClick(allowDoubleClick)
	{
		SetControlID(ctrlId);
		SetRealPos(x, y);
		SetRealSize(w, h);
		m_bPressed = 0;
		Update();
	}

	void SetColors(unsigned int normalCol, unsigned int hoverCol, unsigned int pressedCol, unsigned int selectedCol, unsigned int disabledCol)
	{
		m_dwNormalColor = normalCol;
		m_dwHoverColor = hoverCol;
		m_dwPressedColor = pressedCol;
		m_dwSelectedColor = selectedCol;
		m_dwDisabledColor = disabledCol;
		Update();
	}

	void Update() override
	{
		if (m_bEnable == 0)
			m_GCPanel.dwColor = m_dwDisabledColor;
		else if (m_bPressed == 1 && m_bOver == 1)
			m_GCPanel.dwColor = m_dwPressedColor;
		else if (m_bSelected == 1)
			m_GCPanel.dwColor = m_dwSelectedColor;
		else if (m_bOver == 1)
			m_GCPanel.dwColor = m_dwHoverColor;
		else
			m_GCPanel.dwColor = m_dwNormalColor;
	}

	int OnMouseEvent(unsigned int dwFlags, unsigned int /*wParam*/, int nX, int nY) override
	{
		if (m_bSelectEnable == 0 || m_bVisible == 0)
			return 0;

		m_bOver = PointInRect(nX, nY, m_nPosX, m_nPosY, m_nWidth, m_nHeight);

		switch (dwFlags)
		{
		case WM_LBUTTONDOWN:
			if (m_bOver == 1)
			{
				if (m_bEnable == 1)
					m_bPressed = 1;
				Update();
				return 1;
			}
			break;
		case WM_LBUTTONUP:
		{
			int wasPressed = m_bPressed;
			m_bPressed = 0;
			Update();
			if (m_bEnable == 1 && m_bOver == 1 && wasPressed == 1 && m_pEventListener != nullptr)
			{
				unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
				if (dwNow >= m_dwOldTime + 80 || dwNow < m_dwOldTime)
				{
					if (m_bSound == 1 && g_pSoundManager != nullptr)
					{
						if (auto* pSound = g_pSoundManager->GetSoundData(53))
							pSound->Play(0, 0);
					}
					m_dwOldTime = dwNow;
					m_pEventListener->OnControlEvent(m_dwControlID, 0);
				}
				return 1;
			}
			break;
		}
		case WM_LBUTTONDBLCLK:
			if (m_bAllowDoubleClick && m_bEnable == 1 && m_bOver == 1 && m_pEventListener != nullptr)
			{
				m_pEventListener->OnControlEvent(m_dwControlID, 1);
				return 1;
			}
			if (m_bOver == 1)
				return 1;
			break;
		case WM_MOUSEMOVE:
			Update();
			if (m_bOver == 1)
				return 1;
			break;
		default:
			break;
		}

		Update();
		return 0;
	}

private:
	unsigned int m_dwNormalColor;
	unsigned int m_dwHoverColor;
	unsigned int m_dwPressedColor;
	unsigned int m_dwSelectedColor;
	unsigned int m_dwDisabledColor;
	bool m_bAllowDoubleClick;
};

QolHub::QolHub()
	: m_pContainer(nullptr)
	, m_pHudBtn(nullptr)
	, m_pHudBtnLabel(nullptr)
	, m_pRootPanel(nullptr)
	, m_pCloseBtn(nullptr)
	, m_pPlayerBadge(nullptr)
	, m_pHubTabTeleport(nullptr)
	, m_pDetailTitle(nullptr)
	, m_pDetailCategory(nullptr)
	, m_pDetailCoords(nullptr)
	, m_pDetailReq(nullptr)
	, m_pDetailStatus(nullptr)
	, m_pTeleportBtn(nullptr)
	, m_pTeleportBtnLabel(nullptr)
	, m_eActiveCategory(QolTpCategory::City)
	, m_nSelectedRow(0)
	, m_dwLastTeleportSent(0)
	, m_dwLastRefreshTick(0)
	, m_bInitialized(false)
{
	std::memset(m_pCatBtns, 0, sizeof(m_pCatBtns));
	std::memset(m_pCatUnderline, 0, sizeof(m_pCatUnderline));
	std::memset(m_pRowBtns, 0, sizeof(m_pRowBtns));
	std::memset(m_pRowNameTexts, 0, sizeof(m_pRowNameTexts));
	std::memset(m_pRowBadgeTexts, 0, sizeof(m_pRowBadgeTexts));
	std::memset(m_pDetailDesc, 0, sizeof(m_pDetailDesc));
}

void QolHub::Reset()
{
	m_pContainer = nullptr;
	m_pHudBtn = nullptr;
	m_pHudBtnLabel = nullptr;
	m_pRootPanel = nullptr;
	m_pCloseBtn = nullptr;
	m_pPlayerBadge = nullptr;
	m_pHubTabTeleport = nullptr;
	std::memset(m_pCatBtns, 0, sizeof(m_pCatBtns));
	std::memset(m_pCatUnderline, 0, sizeof(m_pCatUnderline));
	std::memset(m_pRowBtns, 0, sizeof(m_pRowBtns));
	std::memset(m_pRowNameTexts, 0, sizeof(m_pRowNameTexts));
	std::memset(m_pRowBadgeTexts, 0, sizeof(m_pRowBadgeTexts));
	m_pDetailTitle = nullptr;
	m_pDetailCategory = nullptr;
	m_pDetailCoords = nullptr;
	m_pDetailReq = nullptr;
	std::memset(m_pDetailDesc, 0, sizeof(m_pDetailDesc));
	m_pDetailStatus = nullptr;
	m_pTeleportBtn = nullptr;
	m_pTeleportBtnLabel = nullptr;
	m_dwLastTeleportSent = 0;
	m_dwLastRefreshTick = 0;
	m_bInitialized = false;
}

void QolHub::Init(SControlContainer* pContainer)
{
	if (!pContainer || !g_pDevice || m_bInitialized)
		return;

	m_pContainer = pContainer;

	const float s = ComputeHubScale();
	const float screenW = static_cast<float>(g_pDevice->m_dwScreenWidth);
	const float screenH = static_cast<float>(g_pDevice->m_dwScreenHeight);

	// 1. Botao compacto no HUD (canto superior direito, a esquerda do minimapa).
	const float hudW = 84.0f * s;
	const float hudH = 22.0f * s;
	const float minimapReserve = BASE_ScreenResize(146.0f);
	float hudX = screenW - minimapReserve - hudW - 8.0f * s;
	if (hudX < 8.0f)
		hudX = 8.0f;
	const float hudY = 8.0f * s;

	m_pHudBtn = new QolButton(
		CTRL_HUD_BTN, hudX, hudY, hudW, hudH,
		COL_HUD_NORMAL, COL_HUD_HOVER, COL_BTN_PRESSED, COL_HUD_OPEN, COL_BTN_DISABLED);
	m_pHudBtn->SetEventListener(pContainer);
	AddBorder(m_pHudBtn, hudW, hudH, COL_BORDER_GOLD);
	m_pHudBtnLabel = CreateLabel(0.0f, 0.0f, hudW, hudH, "QoL [F5]", COL_TXT_GOLD, SText::TEXT_ALIGN_CENTER);
	m_pHudBtn->AddChild(m_pHudBtnLabel);
	pContainer->AddItem(m_pHudBtn);

	// 2. Janela principal do Hub (centralizada e arrastavel pela barra de titulo).
	const float winW = 560.0f * s;
	const float winH = 416.0f * s;
	const float winX = (screenW - winW) * 0.5f;
	const float winY = (screenH - winH) * 0.5f;

	m_pRootPanel = new SPanel(-2, 0.0f, 0.0f, 1.0f, 1.0f, COL_BG_WINDOW, RENDERCTRLTYPE::RENDER_IMAGE_STRETCH);
	m_pRootPanel->SetControlID(CTRL_ROOT_PANEL);
	m_pRootPanel->SetRealPos(winX, winY);
	m_pRootPanel->SetRealSize(winW, winH);
	m_pRootPanel->m_bSelectEnable = 1;
	m_pRootPanel->m_bPickable = 1;
	AddBorder(m_pRootPanel, winW, winH, COL_BORDER_GOLD);

	// Barra de titulo (32px).
	const float headerH = 32.0f * s;
	m_pRootPanel->AddChild(CreateSolidPanel(1.0f, 1.0f, winW - 2.0f, headerH, COL_BG_HEADER));
	m_pRootPanel->AddChild(CreateSolidPanel(1.0f, headerH, winW - 2.0f, 1.0f, COL_BORDER_GOLD));
	m_pRootPanel->AddChild(CreateLabel(12.0f * s, 2.0f * s, 260.0f * s, headerH - 2.0f * s,
		"CENTRAL DE QUALIDADE DE VIDA", COL_TXT_GOLD, SText::TEXT_ALIGN_NOMARGINE));

	m_pPlayerBadge = CreateLabel(winW - 246.0f * s, 2.0f * s, 206.0f * s, headerH - 2.0f * s,
		"Lv. 1 | X:0 Y:0", COL_TXT_MUTED, SText::TEXT_ALIGN_RIGHT);
	m_pRootPanel->AddChild(m_pPlayerBadge);

	const float closeSize = 22.0f * s;
	m_pCloseBtn = new QolButton(
		CTRL_CLOSE_BTN, winW - closeSize - 6.0f * s, 5.0f * s, closeSize, closeSize,
		COL_CLOSE_NORMAL, COL_CLOSE_HOVER, COL_CLOSE_PRESSED, COL_CLOSE_HOVER, COL_BTN_DISABLED);
	m_pCloseBtn->SetEventListener(pContainer);
	m_pCloseBtn->AddChild(CreateLabel(0.0f, 0.0f, closeSize, closeSize, "X", COL_TXT_WHITE, SText::TEXT_ALIGN_CENTER));
	m_pRootPanel->AddChild(m_pCloseBtn);

	// Faixa de modulos do Hub (extensivel para futuras telas de QoL).
	const float hubBarY = headerH + 1.0f;
	const float hubBarH = 28.0f * s;
	m_pRootPanel->AddChild(CreateSolidPanel(1.0f, hubBarY, winW - 2.0f, hubBarH, COL_BG_SUBBAR));
	m_pRootPanel->AddChild(CreateSolidPanel(1.0f, hubBarY + hubBarH, winW - 2.0f, 1.0f, COL_BORDER_SUBTLE));

	const float hubTabW = 110.0f * s;
	m_pHubTabTeleport = new QolButton(
		CTRL_HUB_TAB_BASE, 10.0f * s, hubBarY + 3.0f * s, hubTabW, hubBarH - 6.0f * s,
		COL_BTN_NORMAL, COL_BTN_HOVER, COL_BTN_PRESSED, COL_BTN_SELECTED, COL_BTN_DISABLED);
	m_pHubTabTeleport->SetEventListener(pContainer);
	m_pHubTabTeleport->SetSelected(1);
	m_pHubTabTeleport->AddChild(CreateLabel(0.0f, 0.0f, hubTabW, hubBarH - 6.0f * s,
		"Teleporte", COL_TXT_GOLD, SText::TEXT_ALIGN_CENTER));
	m_pRootPanel->AddChild(m_pHubTabTeleport);

	m_pRootPanel->AddChild(CreateLabel(
		132.0f * s, hubBarY + 2.0f * s, winW - 144.0f * s, hubBarH - 4.0f * s,
		"Hub QoL  |  Proximos modulos: Quests, Eventos, Drops", COL_TXT_MUTED, SText::TEXT_ALIGN_NOMARGINE));

	// Abas de categoria do Teleporte (4 colunas).
	const float pad = 12.0f * s;
	const float catY = hubBarY + hubBarH + 9.0f * s;
	const float catH = 25.0f * s;
	const float catGap = 6.0f * s;
	const float catW = (winW - pad * 2.0f - catGap * 3.0f) / 4.0f;

	for (int i = 0; i < static_cast<int>(QolTpCategory::Count); ++i)
	{
		const float cx = pad + static_cast<float>(i) * (catW + catGap);
		auto* pBtn = new QolButton(
			CTRL_TP_CAT_BASE + static_cast<unsigned int>(i), cx, catY, catW, catH,
			COL_BTN_NORMAL, COL_BTN_HOVER, COL_BTN_PRESSED, COL_BTN_SELECTED, COL_BTN_DISABLED);
		pBtn->SetEventListener(pContainer);
		pBtn->AddChild(CreateLabel(0.0f, 0.0f, catW, catH, kCategoryLabels[i], COL_TXT_WHITE, SText::TEXT_ALIGN_CENTER));

		auto* pLine = CreateSolidPanel(0.0f, catH - 2.0f, catW, 2.0f, COL_BORDER_GOLD);
		pLine->SetVisible(0);
		pBtn->AddChild(pLine);

		m_pRootPanel->AddChild(pBtn);
		m_pCatBtns[i] = pBtn;
		m_pCatUnderline[i] = pLine;
	}

	// Corpo em 2 colunas: lista de destinos (esquerda) + card de detalhes (direita).
	const float bodyY = catY + catH + 10.0f * s;
	const float footerH = 24.0f * s;
	const float bodyH = winH - bodyY - footerH - 8.0f * s;

	const float listW = 310.0f * s;
	const float colGap = 10.0f * s;
	const float detailX = pad + listW + colGap;
	const float detailW = winW - detailX - pad;

	auto* pListBg = CreateSolidPanel(pad, bodyY, listW, bodyH, COL_BG_CARD);
	AddBorder(pListBg, listW, bodyH, COL_BORDER_SUBTLE);
	m_pRootPanel->AddChild(pListBg);

	const float rowH = (bodyH - 8.0f * s) / static_cast<float>(MAX_VISIBLE_ROWS);
	for (int i = 0; i < MAX_VISIBLE_ROWS; ++i)
	{
		const float ry = bodyY + 4.0f * s + static_cast<float>(i) * rowH;
		const unsigned int rowCol = (i % 2 == 0) ? COL_ROW_EVEN : COL_ROW_ODD;
		auto* pRow = new QolButton(
			CTRL_TP_ROW_BASE + static_cast<unsigned int>(i),
			pad + 4.0f * s, ry, listW - 8.0f * s, rowH - 2.0f,
			rowCol, COL_ROW_HOVER, COL_BTN_PRESSED, COL_ROW_SELECTED, COL_BTN_DISABLED, true);
		pRow->SetEventListener(pContainer);

		auto* pName = CreateLabel(6.0f * s, 0.0f, listW - 86.0f * s, rowH - 2.0f,
			"", COL_TXT_WHITE, SText::TEXT_ALIGN_NOMARGINE);
		auto* pBadge = CreateLabel(listW - 82.0f * s, 0.0f, 70.0f * s, rowH - 2.0f,
			"", COL_TXT_OK, SText::TEXT_ALIGN_RIGHT);
		pRow->AddChild(pName);
		pRow->AddChild(pBadge);

		m_pRootPanel->AddChild(pRow);
		m_pRowBtns[i] = pRow;
		m_pRowNameTexts[i] = pName;
		m_pRowBadgeTexts[i] = pBadge;
	}

	// Card de detalhes a direita.
	auto* pDetailCard = CreateSolidPanel(detailX, bodyY, detailW, bodyH, COL_BG_CARD);
	AddBorder(pDetailCard, detailW, bodyH, COL_BORDER_SUBTLE);
	m_pRootPanel->AddChild(pDetailCard);

	const float dPad = 10.0f * s;
	const float dInnerW = detailW - dPad * 2.0f;
	float curY = bodyY + 10.0f * s;

	m_pDetailTitle = CreateLabel(detailX + dPad, curY, dInnerW, 22.0f * s, "", COL_TXT_GOLD, SText::TEXT_ALIGN_NOMARGINE);
	m_pRootPanel->AddChild(m_pDetailTitle);
	curY += 24.0f * s;

	m_pRootPanel->AddChild(CreateSolidPanel(detailX + dPad, curY, dInnerW, 1.0f, COL_BORDER_SUBTLE));
	curY += 8.0f * s;

	m_pDetailCategory = CreateLabel(detailX + dPad, curY, dInnerW, 18.0f * s, "", COL_TXT_INFO, SText::TEXT_ALIGN_NOMARGINE);
	m_pRootPanel->AddChild(m_pDetailCategory);
	curY += 20.0f * s;

	m_pDetailCoords = CreateLabel(detailX + dPad, curY, dInnerW, 18.0f * s, "", COL_TXT_MUTED, SText::TEXT_ALIGN_NOMARGINE);
	m_pRootPanel->AddChild(m_pDetailCoords);
	curY += 20.0f * s;

	m_pDetailReq = CreateLabel(detailX + dPad, curY, dInnerW, 18.0f * s, "", COL_TXT_OK, SText::TEXT_ALIGN_NOMARGINE);
	m_pRootPanel->AddChild(m_pDetailReq);
	curY += 24.0f * s;

	for (int i = 0; i < 3; ++i)
	{
		m_pDetailDesc[i] = CreateLabel(detailX + dPad, curY, dInnerW, 17.0f * s, "", COL_TXT_WHITE, SText::TEXT_ALIGN_NOMARGINE);
		m_pRootPanel->AddChild(m_pDetailDesc[i]);
		curY += 18.0f * s;
	}

	const float ctaH = 30.0f * s;
	const float ctaY = bodyY + bodyH - ctaH - 10.0f * s;
	m_pDetailStatus = CreateLabel(detailX + dPad, ctaY - 22.0f * s, dInnerW, 18.0f * s,
		"Pronto para teleportar", COL_TXT_OK, SText::TEXT_ALIGN_CENTER);
	m_pRootPanel->AddChild(m_pDetailStatus);

	m_pTeleportBtn = new QolButton(
		CTRL_TP_ACTION_BTN, detailX + dPad, ctaY, dInnerW, ctaH,
		COL_CTA_NORMAL, COL_CTA_HOVER, COL_CTA_PRESSED, COL_CTA_HOVER, COL_CTA_DISABLED);
	m_pTeleportBtn->SetEventListener(pContainer);
	AddBorder(m_pTeleportBtn, dInnerW, ctaH, COL_BORDER_GOLD);
	m_pTeleportBtnLabel = CreateLabel(0.0f, 0.0f, dInnerW, ctaH, "TELEPORTAR", COL_TXT_WHITE, SText::TEXT_ALIGN_CENTER);
	m_pTeleportBtn->AddChild(m_pTeleportBtnLabel);
	m_pRootPanel->AddChild(m_pTeleportBtn);

	// Rodape de atalhos.
	const float footY = winH - footerH;
	m_pRootPanel->AddChild(CreateSolidPanel(1.0f, footY, winW - 2.0f, 1.0f, COL_BORDER_SUBTLE));
	m_pRootPanel->AddChild(CreateLabel(
		10.0f * s, footY + 2.0f * s, winW - 20.0f * s, footerH - 3.0f * s,
		"[F5] Abrir/Fechar   |   [ESC] Fechar   |   Duplo clique teleporta   |   Arraste pelo topo",
		COL_TXT_MUTED, SText::TEXT_ALIGN_CENTER));

	m_pRootPanel->SetVisible(0);
	pContainer->AddItem(m_pRootPanel);

	m_bInitialized = true;
	SelectCategory(QolTpCategory::City);
}

void QolHub::SetVisible(int bVisible)
{
	if (!m_bInitialized || !m_pRootPanel)
		return;

	m_pRootPanel->SetVisible(bVisible ? 1 : 0);
	if (m_pHudBtn)
	{
		m_pHudBtn->SetSelected(bVisible ? 1 : 0);
		m_pHudBtn->Update();
	}

	if (bVisible)
	{
		unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
		RefreshAll(dwNow);
	}
}

void QolHub::Toggle()
{
	SetVisible(IsVisible() ? 0 : 1);
}

int QolHub::IsVisible() const
{
	return (m_pRootPanel && m_pRootPanel->IsVisible()) ? 1 : 0;
}

int QolHub::OnControlEvent(unsigned int idwControlID, unsigned int idwEvent)
{
	if (!m_bInitialized)
		return 0;

	if (idwControlID == CTRL_HUD_BTN)
	{
		Toggle();
		return 1;
	}

	if (idwControlID == CTRL_CLOSE_BTN)
	{
		SetVisible(0);
		return 1;
	}

	if (idwControlID == CTRL_HUB_TAB_BASE)
	{
		return 1;
	}

	if (idwControlID >= CTRL_TP_CAT_BASE &&
		idwControlID < CTRL_TP_CAT_BASE + static_cast<unsigned int>(QolTpCategory::Count))
	{
		SelectCategory(static_cast<QolTpCategory>(idwControlID - CTRL_TP_CAT_BASE));
		return 1;
	}

	if (idwControlID >= CTRL_TP_ROW_BASE &&
		idwControlID < CTRL_TP_ROW_BASE + static_cast<unsigned int>(MAX_VISIBLE_ROWS))
	{
		const int row = static_cast<int>(idwControlID - CTRL_TP_ROW_BASE);
		SelectRow(row);
		if (idwEvent == 1)
		{
			unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
			SendTeleportForSelection(dwNow);
		}
		return 1;
	}

	if (idwControlID == CTRL_TP_ACTION_BTN)
	{
		unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
		SendTeleportForSelection(dwNow);
		return 1;
	}

	return 0;
}

void QolHub::UpdatePeriodic(unsigned int dwServerTime)
{
	if (!m_bInitialized || !IsVisible())
		return;

	if (dwServerTime >= m_dwLastRefreshTick + 250 || dwServerTime < m_dwLastRefreshTick)
	{
		m_dwLastRefreshTick = dwServerTime;
		RefreshAll(dwServerTime);
	}
}

void QolHub::SelectCategory(QolTpCategory category)
{
	m_eActiveCategory = category;
	m_nSelectedRow = 0;

	for (int i = 0; i < static_cast<int>(QolTpCategory::Count); ++i)
	{
		const bool active = (i == static_cast<int>(category));
		if (m_pCatBtns[i])
		{
			m_pCatBtns[i]->SetSelected(active ? 1 : 0);
			m_pCatBtns[i]->Update();
		}
		if (m_pCatUnderline[i])
			m_pCatUnderline[i]->SetVisible(active ? 1 : 0);
	}

	unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
	RefreshAll(dwNow);
}

void QolHub::SelectRow(int rowIndex)
{
	const int count = GetCategoryCount(m_eActiveCategory);
	if (rowIndex < 0 || rowIndex >= count)
		return;

	m_nSelectedRow = rowIndex;
	unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
	RefreshAll(dwNow);
}

void QolHub::RefreshAll(unsigned int dwServerTime)
{
	if (!m_bInitialized)
		return;

	// Atualiza badge do jogador no cabecalho.
	if (m_pPlayerBadge)
	{
		int lvl = GetPlayerDisplayLevel();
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
		char badgeBuf[64]{};
		if (IsPlayerEvolved())
			std::snprintf(badgeBuf, sizeof(badgeBuf), "Lv.%d [Arch+] | %d,%d", lvl, px, py);
		else
			std::snprintf(badgeBuf, sizeof(badgeBuf), "Lv.%d | %d,%d", lvl, px, py);
		SetSafeText(m_pPlayerBadge, badgeBuf);
	}

	const int count = GetCategoryCount(m_eActiveCategory);
	if (m_nSelectedRow >= count)
		m_nSelectedRow = (count > 0) ? 0 : -1;

	const int playerLvl = GetPlayerDisplayLevel();
	const bool evolved = IsPlayerEvolved();

	for (int i = 0; i < MAX_VISIBLE_ROWS; ++i)
	{
		if (!m_pRowBtns[i])
			continue;

		const QolTpDestination* dest = GetCategoryDestination(m_eActiveCategory, i);
		if (!dest)
		{
			m_pRowBtns[i]->SetVisible(0);
			continue;
		}

		m_pRowBtns[i]->SetVisible(1);
		m_pRowBtns[i]->SetSelected((i == m_nSelectedRow) ? 1 : 0);
		m_pRowBtns[i]->Update();

		SetSafeText(m_pRowNameTexts[i], dest->name);
		SetSafeText(m_pRowBadgeTexts[i], dest->badge);

		const bool meetsLevel = evolved || playerLvl >= dest->minLevel;
		if (m_pRowNameTexts[i])
			m_pRowNameTexts[i]->SetTextColor((i == m_nSelectedRow) ? COL_TXT_GOLD : COL_TXT_WHITE);
		if (m_pRowBadgeTexts[i])
			m_pRowBadgeTexts[i]->SetTextColor(meetsLevel ? COL_TXT_OK : COL_TXT_ERR);
	}

	RefreshDetails(dwServerTime);
}

void QolHub::RefreshDetails(unsigned int dwServerTime)
{
	const QolTpDestination* dest = GetCategoryDestination(m_eActiveCategory, m_nSelectedRow);
	if (!dest)
		return;

	SetSafeText(m_pDetailTitle, dest->name);
	SetSafeText(m_pDetailCategory, kCategoryFullNames[static_cast<int>(dest->category)]);

	char coordBuf[64]{};
	if (dest->dynamicKingdom)
		std::snprintf(coordBuf, sizeof(coordBuf), "Destino: Dinamico pelo Cla");
	else
		std::snprintf(coordBuf, sizeof(coordBuf), "Coordenadas: X:%d  Y:%d", dest->x, dest->y);
	SetSafeText(m_pDetailCoords, coordBuf);

	char reqBuf[64]{};
	const bool meetsLevel = IsPlayerEvolved() || GetPlayerDisplayLevel() >= dest->minLevel;
	if (dest->minLevel <= 1)
		std::snprintf(reqBuf, sizeof(reqBuf), "Requisito: Livre (0 gold)");
	else
		std::snprintf(reqBuf, sizeof(reqBuf), "Requisito: Lv %d+ (ou Arch+)", dest->minLevel);
	SetSafeText(m_pDetailReq, reqBuf);
	if (m_pDetailReq)
		m_pDetailReq->SetTextColor(meetsLevel ? COL_TXT_OK : COL_TXT_ERR);

	SetSafeText(m_pDetailDesc[0], dest->descLine1);
	SetSafeText(m_pDetailDesc[1], dest->descLine2);
	SetSafeText(m_pDetailDesc[2], dest->descLine3);

	char statusBuf[64]{};
	const bool canTp = CanTeleportTo(dest, dwServerTime, statusBuf, sizeof(statusBuf));
	SetSafeText(m_pDetailStatus, statusBuf);
	if (m_pDetailStatus)
		m_pDetailStatus->SetTextColor(canTp ? COL_TXT_OK : COL_TXT_ERR);

	if (m_pTeleportBtn)
	{
		m_pTeleportBtn->SetEnable(canTp ? 1 : 0);
		m_pTeleportBtn->Update();
	}
	if (m_pTeleportBtnLabel)
		m_pTeleportBtnLabel->SetTextColor(canTp ? COL_TXT_WHITE : COL_TXT_MUTED);
}

void QolHub::SendTeleportForSelection(unsigned int dwServerTime)
{
	const QolTpDestination* dest = GetCategoryDestination(m_eActiveCategory, m_nSelectedRow);
	if (!dest || !g_pObjectManager)
		return;

	char reasonBuf[64]{};
	if (!CanTeleportTo(dest, dwServerTime, reasonBuf, sizeof(reasonBuf)))
	{
		RefreshDetails(dwServerTime);
		return;
	}

	MSG_QolTeleport pkt{};
	pkt.Header.Size = sizeof(MSG_QolTeleport);
	pkt.Header.Type = MSG_QolTeleport_Opcode;
	pkt.Header.ID = static_cast<unsigned short>(g_pObjectManager->m_dwCharID);
	pkt.DestId = dest->id;
	pkt.Reserved = 0;

	SendOneMessage(reinterpret_cast<char*>(&pkt), sizeof(pkt));
	m_dwLastTeleportSent = dwServerTime;
	SetVisible(0);
}

const QolTpDestination* QolHub::GetCategoryDestination(QolTpCategory category, int rowIndex) const
{
	if (rowIndex < 0)
		return nullptr;

	int found = 0;
	for (const auto& dest : kDestinations)
	{
		if (dest.category == category)
		{
			if (found == rowIndex)
				return &dest;
			++found;
		}
	}
	return nullptr;
}

int QolHub::GetCategoryCount(QolTpCategory category) const
{
	int count = 0;
	for (const auto& dest : kDestinations)
	{
		if (dest.category == category)
			++count;
	}
	return count;
}

bool QolHub::IsPlayerEvolved() const
{
	if (!g_pObjectManager)
		return false;
	const int face = g_pObjectManager->m_stMobData.Equip[0].sIndex;
	return face >= 0 && face < 40 && (face % 10) >= 6;
}

int QolHub::GetPlayerDisplayLevel() const
{
	if (!g_pObjectManager)
		return 1;
	int raw = g_pObjectManager->m_stMobData.CurrentScore.Level;
	return (raw >= 0) ? (raw + 1) : 1;
}

bool QolHub::IsPlayerAlive() const
{
	if (!g_pObjectManager)
		return false;
	return g_pObjectManager->m_stMobData.CurrentScore.Hp > 0;
}

bool QolHub::CanTeleportTo(const QolTpDestination* dest, unsigned int dwServerTime, char* outReason, size_t outReasonLen) const
{
	if (!dest)
	{
		std::snprintf(outReason, outReasonLen, "Selecione um destino");
		return false;
	}
	if (!IsPlayerAlive())
	{
		std::snprintf(outReason, outReasonLen, "Personagem morto");
		return false;
	}

	const int displayLvl = GetPlayerDisplayLevel();
	const bool isGm = displayLvl >= 1001;
	if (!isGm)
	{
		if (!IsPlayerEvolved() && displayLvl < dest->minLevel)
		{
			std::snprintf(outReason, outReasonLen, "Nivel minimo: %d", dest->minLevel);
			return false;
		}
		if (m_dwLastTeleportSent != 0 && dwServerTime >= m_dwLastTeleportSent)
		{
			const unsigned int elapsed = dwServerTime - m_dwLastTeleportSent;
			if (elapsed < CLIENT_COOLDOWN_MS)
			{
				const unsigned int rem = (CLIENT_COOLDOWN_MS - elapsed + 999) / 1000;
				std::snprintf(outReason, outReasonLen, "Aguarde %us...", rem);
				return false;
			}
		}
	}

	std::snprintf(outReason, outReasonLen, "Pronto para teleportar");
	return true;
}
