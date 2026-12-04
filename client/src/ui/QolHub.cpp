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
	// TextureSet indices nativos do cliente (UITextureSetList.txt, negativos para RenderRectTex com alpha):
	//  -444: UI/CommonBox.wyt     (492x420, janela padrao com banner de titulo, faixa de abas e botao inferior)
	//  -558: NUI/popup.wyt        (255x63,  moldura bronze interna `newUI_emptyPanel`)
	//  -543: NUI/main.wyt         (58x18,   botao bronze em relevo `char_message_check`)
	//  -237: UI/character2.wyt    (19x17,   botao fechar [X] nativo `close_btn2` com 5 estados)
	constexpr int TEX_COMMON_BOX = -444;
	constexpr int TEX_DETAIL_FRAME = -558;
	constexpr int TEX_BRONZE_BTN = -543;
	constexpr int TEX_CLOSE_BTN = -237;

	// Camadas dedicadas de overlay (sempre acima de HUD/HP/montaria/nomes em 0..29 e abaixo de tooltips 38 / cursor 39).
	// O botao no HUD fica em 30..31 para nao se sobrepor a janela do Hub (32..35) caso o jogador a arraste para o canto.
	constexpr int LAYER_HUD_BG = UI_LAYER_NORMAL_MAX + 1;       // 30
	constexpr int LAYER_HUD_TEXT = UI_LAYER_NORMAL_MAX + 2;     // 31
	constexpr int LAYER_HUB_BG = UI_LAYER_OVERLAY_BASE;         // 32
	constexpr int LAYER_HUB_CARD = UI_LAYER_OVERLAY_BASE + 1;   // 33
	constexpr int LAYER_HUB_CTRL = UI_LAYER_OVERLAY_BASE + 2;   // 34
	constexpr int LAYER_HUB_TEXT = UI_LAYER_OVERLAY_BASE + 3;   // 35

	// Cores de texto de alto contraste harmonizadas com o bronze/pedra do CommonBox.wyt.
	constexpr unsigned int COL_TXT_GOLD = 0xFFFFE082;
	constexpr unsigned int COL_TXT_WHITE = 0xFFF5EFE2;
	constexpr unsigned int COL_TXT_CREAM = 0xFFE2D4BC;
	constexpr unsigned int COL_TXT_MUTED = 0xFFB8AA94;
	constexpr unsigned int COL_TXT_DISABLED = 0xFF8C8274;
	constexpr unsigned int COL_TXT_OK = 0xFF7BE88C;
	constexpr unsigned int COL_TXT_AMBER = 0xFFFFC857;
	constexpr unsigned int COL_TXT_ERR = 0xFFFF7A7A;
	constexpr unsigned int COL_TXT_INFO = 0xFFAAD4FF;

	constexpr const char* kLootConfigFile = "QolLootFilter.cfg";

	constexpr const char* kModuleLabels[static_cast<int>(QolHubModule::Count)] = {
		"Teleporte",
		"Filtro de Drop",
	};

	constexpr const char* kLootPresetLabels[QolHub::LOOT_PRESET_COUNT] = {
		"Coletar Tudo",
		"Farm Limpo",
		"So Raros+",
	};

	struct QolLootRowInfo
	{
		const char* label;
		const char* subtitle;
		const char* desc1;
		const char* desc2;
		const char* desc3;
	};

	constexpr QolLootRowInfo kLootRows[QolHub::MAX_VISIBLE_ROWS] = {
		{ "Filtro de Drop", "Chave geral do filtro",
		  "Liga ou desliga o filtro de", "drop com auto-venda NPC para", "todos os mobs derrotados." },
		{ "Armas & Escudos", "Categoria: Equipamento",
		  "Espadas, arcos, cajados,", "garras, lancas e escudos.", "Bloqueados viram Gold NPC." },
		{ "Armaduras", "Categoria: Equipamento",
		  "Elmo, peito, calca, luva e", "bota de todas as classes.", "Bloqueados viram Gold NPC." },
		{ "Acessorios & Capas", "Categoria: Equipamento",
		  "Aneis, braceletes, amuletos,", "orbs, brincos, capas e", "medalhas dropadas por mobs." },
		{ "Pocoes & Racoes", "Categoria: Consumivel",
		  "Pocoes de HP/MP, antidotos e", "racoes de montaria. Pocoes", "nao geram Gold (apenas limpam)." },
		{ "Poeiras & Minerios", "Categoria: Refinacao",
		  "Poeira de Ori/Lac, restos,", "safiras, minerios, joias e", "itens de refinacao/composicao." },
		{ "Montarias & Ovos", "Categoria: Montaria",
		  "Ovos, amagos, crias e pocoes", "de crescimento/vida de", "montaria dropados em campo." },
		{ "Livros & Outros", "Categoria: Diversos",
		  "Livros de skill, pergaminhos", "comuns e demais drops fora", "das categorias protegidas." },
		{ "Qualidade Equips", "Regra de Equipamentos",
		  "TODOS: pega qualquer equip.", "SO C/ ADD: exige adicional/+1.", "SO RAROS+: Arch/Anct/E/+7." },
		{ "Proteger Raros/Arch", "Trava de Seguranca",
		  "Quando ATIVO, nunca vende", "equips Arch, Anct, Classe E", "ou +7+ mesmo desligados." },
	};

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
		{ 11, QolTpCategory::Quest, "Jardim de Deus (116-190)", 2221, 1714, 1, false, "NPC",
		  "Leva ate o NPC Jardineiro.", "Requer Colheita do Jardineiro", "e nivel 116 a 190." },
		{ 12, QolTpCategory::Quest, "Kaizen / Cav. Negro", 454, 3908, 1, false, "NPC",
		  "Leva ate a Patrulha na Dungeon.", "Requer Cura do Batedor e nivel", "191 a 265 (Mortal/Arch)." },
		{ 13, QolTpCategory::Quest, "Hidra Imortal (266-320)", 668, 3766, 1, false, "NPC",
		  "Leva ate a Patrulha da Hidra.", "Requer Mana do Batedor e nivel", "266 a 320 (Mortal/Arch)." },
		{ 14, QolTpCategory::Quest, "Elfos / Infelicidade", 1305, 4036, 1, false, "NPC",
		  "Leva ate o Guarda no Submundo.", "Requer Emblema do Guarda e", "nivel 321 a 350." },
		{ 15, QolTpCategory::Quest, "Lider Aprendiz", 1705, 1726, 1, false, "NPC",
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
		{ 23, QolTpCategory::Farm, "Dungeon 1 (Caveiras)", 724, 3781, 100, false, "Lv 100+",
		  "Primeiro andar da Dungeon.", "Cavaleiros Caveira e Golems", "para farm consistente." },
		{ 24, QolTpCategory::Farm, "Dungeon 2 (Golem Fogo)", 959, 3813, 150, false, "Lv 150+",
		  "Segundo andar da Dungeon.", "Golems de Fogo e caminho para", "Dragon Lich." },
		{ 25, QolTpCategory::Farm, "Submundo 1 (Aquagolem)", 1333, 3994, 200, false, "Lv 200+",
		  "Primeiro andar do Submundo.", "Aquagolems e Cavaleiros", "Elfos Negros." },
		{ 26, QolTpCategory::Farm, "Submundo 2 (Morlock)", 1437, 3741, 250, false, "Lv 250+",
		  "Segundo andar do Submundo.", "Demo Gorgon e Morlocks para", "up avancado Mortal." },
		{ 27, QolTpCategory::Farm, "Deserto Kult (Tauron)", 1543, 1726, 280, false, "Lv 280+",
		  "Deserto de Kult.", "Taurons e Aranhas Inferno", "com bom drop de farm." },
		{ 28, QolTpCategory::Farm, "Kefra (Cropper / Lich)", 2367, 4024, 320, false, "Lv 320+",
		  "Territorio de Kefra.", "Horizon Cropper, Lich e", "Aranhas Douradas." },
		{ 29, QolTpCategory::Farm, "Gelo (Kalintz / Valq.)", 3639, 2877, 350, false, "Lv 350+",
		  "Campos de Nippleheim.", "Homem/Mulher Kalintz e", "Valquirias (endgame)." },

		// --- Bosses & Eventos (30..34) ---
		{ 30, QolTpCategory::BossEvent, "Reino (Cla)", 1702, 1726, 1, true, "Cla",
		  "Teleporta para seu Reino.", "Red (1690,1618), Blue", "(1690,1842) ou area neutra." },
		{ 31, QolTpCategory::BossEvent, "Hall do Kefra (NPC)", 2370, 3890, 300, false, "Lv 300+",
		  "Leva ate o NPC Sobrevivente.", "Ponto de acesso ao Hall", "do Boss Kefra." },
		{ 32, QolTpCategory::BossEvent, "Pista de Runas (Uxmal)", 3293, 1695, 200, false, "Lv 200+",
		  "Leva ate o NPC Uxmal.", "Entrada da Pista de Runas", "(mantem regras e runas)." },
		{ 33, QolTpCategory::BossEvent, "Altar de Odin", 3237, 1693, 200, false, "Lv 200+",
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
		"Cidade",
		"Quest (NPC / Entrada)",
		"Area de Farm",
		"Boss / Evento",
	};

	float ComputeHubScale()
	{
		if (!g_pDevice)
			return 1.0f;
		float fScaleW = static_cast<float>(g_pDevice->m_dwScreenWidth) / 1024.0f;
		float fScaleH = static_cast<float>(g_pDevice->m_dwScreenHeight) / 768.0f;
		float fScale = (fScaleW < fScaleH) ? fScaleW : fScaleH;
		if (fScale < 0.92f)
			fScale = 0.92f;
		if (fScale > 1.32f)
			fScale = 1.32f;
		return fScale;
	}

	void FormatUintWithDots(unsigned int value, char* outBuf, size_t outLen)
	{
		char raw[32]{};
		std::snprintf(raw, sizeof(raw), "%u", value);
		const size_t len = std::strlen(raw);
		size_t pos = 0;
		for (size_t i = 0; i < len && pos + 1 < outLen; ++i)
		{
			if (i > 0 && ((len - i) % 3) == 0 && pos + 1 < outLen)
				outBuf[pos++] = '.';
			outBuf[pos++] = raw[i];
		}
		if (outLen > 0)
			outBuf[pos] = '\0';
	}

	unsigned short LootRowCategoryBit(int rowIndex)
	{
		switch (rowIndex)
		{
		case 1: return QolHub::LOOT_CAT_WEAPONS;
		case 2: return QolHub::LOOT_CAT_ARMOR;
		case 3: return QolHub::LOOT_CAT_ACCESSORIES;
		case 4: return QolHub::LOOT_CAT_POTIONS;
		case 5: return QolHub::LOOT_CAT_REFINE;
		case 6: return QolHub::LOOT_CAT_MOUNTS;
		case 7: return QolHub::LOOT_CAT_MISC;
		default: return 0;
		}
	}

	const char* EquipQualityShortLabel(unsigned char quality)
	{
		switch (quality)
		{
		case QolHub::EQUIP_QUALITY_WITH_BONUS: return "SO C/ ADD";
		case QolHub::EQUIP_QUALITY_RARE_ONLY: return "SO RAROS+";
		default: return "TODOS";
		}
	}
}

/// Painel texturizado nativo que sempre renderiza numa camada fixa de overlay (`32..35`).
class QolLayeredPanel : public SPanel
{
public:
	QolLayeredPanel(int texSetIdx, float x, float y, float w, float h, unsigned int color, int fixedLayer)
		: SPanel(texSetIdx, 0.0f, 0.0f, 1.0f, 1.0f, color, RENDERCTRLTYPE::RENDER_IMAGE_STRETCH)
		, m_nFixedLayer(fixedLayer)
	{
		SetRealPos(x, y);
		SetRealSize(w, h);
	}

	void FrameMove2(stGeomList* pDrawList, TMVector2 ivParentPos, int /*inParentLayer*/, int nFlag) override
	{
		SPanel::FrameMove2(pDrawList, ivParentPos, m_nFixedLayer, nFlag);
	}

private:
	int m_nFixedLayer;
};

/// Texto com camada fixa de overlay e cor direta (sem o escurecimento de `m_nBright > 58`).
class QolLayeredText : public SText
{
public:
	QolLayeredText(float x, float y, float w, float h, const char* text, unsigned int color, unsigned int align, int fixedLayer)
		: SText(-2, "", color, 0.0f, 0.0f, 1.0f, 1.0f, 0, 0, SText::TEXT_TYPE_SHADOW, align)
		, m_nFixedLayer(fixedLayer)
	{
		SetRealPos(x, y);
		SetRealSize(w, h);
		m_bSelectEnable = 0;
		SetDirectText(text, color);
	}

	void SetDirectText(const char* szSrc, unsigned int color)
	{
		char buf[128]{};
		if (szSrc && szSrc[0])
			std::snprintf(buf, sizeof(buf), "%s", szSrc);
		const bool colorChanged = (m_GCText.dwColor != color);
		m_GCText.dwColor = color;
		m_Font.m_dwColor = color;
		SetText(buf, 0);
		if (colorChanged)
			m_Font.SetText(m_GCText.strString, color, 0);
	}

	void SetDirectColor(unsigned int color)
	{
		m_GCText.dwColor = color;
		m_Font.m_dwColor = color;
		m_Font.SetText(m_GCText.strString, color, 0);
	}

	void FrameMove2(stGeomList* pDrawList, TMVector2 ivParentPos, int /*inParentLayer*/, int nFlag) override
	{
		SText::FrameMove2(pDrawList, ivParentPos, m_nFixedLayer, nFlag);
	}

private:
	int m_nFixedLayer;
};

/// Botao usando sprites nativos `.wyt` (`RenderRectTex` via `texSetIdx < -2`) em camada fixa.
class QolNativeButton : public SButton
{
public:
	QolNativeButton(
		unsigned int ctrlId,
		int texSetIdx,
		float x,
		float y,
		float w,
		float h,
		int fixedLayer,
		unsigned int normalAlphaColor,
		unsigned int hoverAlphaColor,
		unsigned int pressedAlphaColor,
		unsigned int selectedAlphaColor,
		unsigned int disabledAlphaColor,
		bool multiFrameSprite = false,
		bool allowDoubleClick = false)
		: SButton(texSetIdx, 0.0f, 0.0f, 1.0f, 1.0f, normalAlphaColor, 1, nullptr)
		, m_nFixedLayer(fixedLayer)
		, m_dwNormalColor(normalAlphaColor)
		, m_dwHoverColor(hoverAlphaColor)
		, m_dwPressedColor(pressedAlphaColor)
		, m_dwSelectedColor(selectedAlphaColor)
		, m_dwDisabledColor(disabledAlphaColor)
		, m_bMultiFrameSprite(multiFrameSprite)
		, m_bAllowDoubleClick(allowDoubleClick)
	{
		SetControlID(ctrlId);
		SetRealPos(x, y);
		SetRealSize(w, h);
		m_bPressed = 0;
		Update();
	}

	void FrameMove2(stGeomList* pDrawList, TMVector2 ivParentPos, int /*inParentLayer*/, int nFlag) override
	{
		SPanel::FrameMove2(pDrawList, ivParentPos, m_nFixedLayer, nFlag);
	}

	void Update() override
	{
		if (m_bEnable == 0)
		{
			m_GCPanel.nTextureIndex = m_bMultiFrameSprite ? 4 : 0;
			m_GCPanel.dwColor = m_dwDisabledColor;
		}
		else if (m_bPressed == 1 && m_bOver == 1)
		{
			m_GCPanel.nTextureIndex = m_bMultiFrameSprite ? 2 : 0;
			m_GCPanel.dwColor = m_dwPressedColor;
		}
		else if (m_bSelected == 1)
		{
			m_GCPanel.nTextureIndex = m_bMultiFrameSprite ? 1 : 0;
			m_GCPanel.dwColor = m_dwSelectedColor;
		}
		else if (m_bOver == 1)
		{
			m_GCPanel.nTextureIndex = m_bMultiFrameSprite ? 1 : 0;
			m_GCPanel.dwColor = m_dwHoverColor;
		}
		else
		{
			m_GCPanel.nTextureIndex = 0;
			m_GCPanel.dwColor = m_dwNormalColor;
		}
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
	int m_nFixedLayer;
	unsigned int m_dwNormalColor;
	unsigned int m_dwHoverColor;
	unsigned int m_dwPressedColor;
	unsigned int m_dwSelectedColor;
	unsigned int m_dwDisabledColor;
	bool m_bMultiFrameSprite;
	bool m_bAllowDoubleClick;
};

QolHub::QolHub()
	: m_pContainer(nullptr)
	, m_pHudBtn(nullptr)
	, m_pHudBtnLabel(nullptr)
	, m_pRootPanel(nullptr)
	, m_pTitleText(nullptr)
	, m_pCloseBtn(nullptr)
	, m_pPlayerBadge(nullptr)
	, m_pDetailTitle(nullptr)
	, m_pDetailCategory(nullptr)
	, m_pDetailCoords(nullptr)
	, m_pDetailReq(nullptr)
	, m_pDetailStatus(nullptr)
	, m_pBotHint1(nullptr)
	, m_pBotHint2(nullptr)
	, m_pActionBtn(nullptr)
	, m_pActionBtnLabel(nullptr)
	, m_pFooterLeft(nullptr)
	, m_eActiveModule(QolHubModule::Teleport)
	, m_eActiveCategory(QolTpCategory::City)
	, m_nSelectedRow(0)
	, m_nLootSelectedRow(0)
	, m_dwLastTeleportSent(0)
	, m_dwLastRefreshTick(0)
	, m_bInitialized(false)
	, m_bLootEnabled(false)
	, m_wLootCategoryMask(LOOT_CAT_ALL)
	, m_cLootEquipQuality(EQUIP_QUALITY_ALL)
	, m_bLootProtectRare(true)
	, m_dwLootSoldCount(0)
	, m_dwLootGoldEarned(0)
	, m_bLootSynced(false)
	, m_bLootHasLocalConfig(false)
{
	std::memset(m_pModuleBtns, 0, sizeof(m_pModuleBtns));
	std::memset(m_pModuleLabels, 0, sizeof(m_pModuleLabels));
	std::memset(m_pCatBtns, 0, sizeof(m_pCatBtns));
	std::memset(m_pCatLabels, 0, sizeof(m_pCatLabels));
	std::memset(m_pLootPresetBtns, 0, sizeof(m_pLootPresetBtns));
	std::memset(m_pLootPresetLabels, 0, sizeof(m_pLootPresetLabels));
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
	m_pTitleText = nullptr;
	m_pCloseBtn = nullptr;
	m_pPlayerBadge = nullptr;
	std::memset(m_pModuleBtns, 0, sizeof(m_pModuleBtns));
	std::memset(m_pModuleLabels, 0, sizeof(m_pModuleLabels));
	std::memset(m_pCatBtns, 0, sizeof(m_pCatBtns));
	std::memset(m_pCatLabels, 0, sizeof(m_pCatLabels));
	std::memset(m_pLootPresetBtns, 0, sizeof(m_pLootPresetBtns));
	std::memset(m_pLootPresetLabels, 0, sizeof(m_pLootPresetLabels));
	std::memset(m_pRowBtns, 0, sizeof(m_pRowBtns));
	std::memset(m_pRowNameTexts, 0, sizeof(m_pRowNameTexts));
	std::memset(m_pRowBadgeTexts, 0, sizeof(m_pRowBadgeTexts));
	m_pDetailTitle = nullptr;
	m_pDetailCategory = nullptr;
	m_pDetailCoords = nullptr;
	m_pDetailReq = nullptr;
	std::memset(m_pDetailDesc, 0, sizeof(m_pDetailDesc));
	m_pDetailStatus = nullptr;
	m_pBotHint1 = nullptr;
	m_pBotHint2 = nullptr;
	m_pActionBtn = nullptr;
	m_pActionBtnLabel = nullptr;
	m_pFooterLeft = nullptr;
	m_dwLastTeleportSent = 0;
	m_dwLastRefreshTick = 0;
	m_dwLootSoldCount = 0;
	m_dwLootGoldEarned = 0;
	m_bLootSynced = false;
	m_bInitialized = false;
}

void QolHub::Init(SControlContainer* pContainer)
{
	if (!pContainer || !g_pDevice || m_bInitialized)
		return;

	m_pContainer = pContainer;
	LoadLootConfigLocal();

	const float s = ComputeHubScale();
	const float screenW = static_cast<float>(g_pDevice->m_dwScreenWidth);
	const float screenH = static_cast<float>(g_pDevice->m_dwScreenHeight);

	// 1. Botao compacto no HUD (sprite bronze nativo NUI/main.wyt Set 543, ao lado do minimapa).
	const float hudW = 80.0f * s;
	const float hudH = 22.0f * s;
	const float minimapReserve = BASE_ScreenResize(146.0f);
	float hudX = screenW - minimapReserve - hudW - 8.0f * s;
	if (hudX < 8.0f)
		hudX = 8.0f;
	const float hudY = 8.0f * s;

	m_pHudBtn = new QolNativeButton(
		CTRL_HUD_BTN, TEX_BRONZE_BTN, hudX, hudY, hudW, hudH, LAYER_HUD_BG,
		0xE8FFFFFF, 0xFFFFFFFF, 0xCCFFFFFF, 0xFFFFFFFF, 0x77FFFFFF);
	m_pHudBtn->SetEventListener(pContainer);
	m_pHudBtnLabel = new QolLayeredText(0.0f, 0.0f, hudW, hudH, "QoL [F5]", COL_TXT_GOLD, SText::TEXT_ALIGN_CENTER, LAYER_HUD_TEXT);
	m_pHudBtn->AddChild(m_pHudBtnLabel);
	pContainer->AddItem(m_pHudBtn);

	// 2. Janela principal nativa (`UI/CommonBox.wyt`, proporcao original 492x420).
	const float winW = 492.0f * s;
	const float winH = 420.0f * s;
	const float winX = (screenW - winW) * 0.5f;
	const float winY = (screenH - winH) * 0.5f;

	m_pRootPanel = new QolLayeredPanel(TEX_COMMON_BOX, winX, winY, winW, winH, 0xFFFFFFFF, LAYER_HUB_BG);
	m_pRootPanel->SetControlID(CTRL_ROOT_PANEL);
	m_pRootPanel->m_bSelectEnable = 1;
	m_pRootPanel->m_bPickable = 1;

	// Titulo centralizado dentro do banner bronze superior de `CommonBox.wyt` (x=140..352, y=2..24).
	m_pTitleText = new QolLayeredText(
		140.0f * s, 2.0f * s, 212.0f * s, 22.0f * s,
		"CENTRAL DE TELEPORTE", COL_TXT_GOLD, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pTitleText);

	// Badge do jogador a esquerda do banner.
	m_pPlayerBadge = new QolLayeredText(
		12.0f * s, 6.0f * s, 126.0f * s, 18.0f * s,
		"Lv.1  0,0", COL_TXT_CREAM, SText::TEXT_ALIGN_NOMARGINE, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pPlayerBadge);

	// Botao fechar [X] nativo (`UI/character2.wyt` Set 237, 19x17) no canto superior direito.
	m_pCloseBtn = new QolNativeButton(
		CTRL_CLOSE_BTN, TEX_CLOSE_BTN, 462.0f * s, 6.0f * s, 19.0f * s, 17.0f * s, LAYER_HUB_CTRL,
		0xFFFFFFFF, 0xFFFFFFFF, 0xDDFFFFFF, 0xFFFFFFFF, 0x77FFFFFF, true, false);
	m_pCloseBtn->SetEventListener(pContainer);
	m_pRootPanel->AddChild(m_pCloseBtn);

	// 3. Abas principais de modulo na faixa superior nativa de `CommonBox.wyt` (y=28..47): Teleporte | Filtro de Drop.
	const float modW = 229.0f * s;
	const float modH = 19.0f * s;
	const float modGap = 8.0f * s;
	const float modStartX = 13.0f * s;
	const float modY = 28.0f * s;

	for (int i = 0; i < static_cast<int>(QolHubModule::Count); ++i)
	{
		const float mx = modStartX + static_cast<float>(i) * (modW + modGap);
		auto* pBtn = new QolNativeButton(
			CTRL_MODULE_BASE + static_cast<unsigned int>(i), TEX_BRONZE_BTN,
			mx, modY, modW, modH, LAYER_HUB_CTRL,
			0x78FFFFFF, 0xCCFFFFFF, 0xEEFFFFFF, 0xFFFFFFFF, 0x55FFFFFF);
		pBtn->SetEventListener(pContainer);
		m_pRootPanel->AddChild(pBtn);
		m_pModuleBtns[i] = pBtn;

		auto* pLbl = new QolLayeredText(mx, modY, modW, modH, kModuleLabels[i], COL_TXT_CREAM, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
		m_pRootPanel->AddChild(pLbl);
		m_pModuleLabels[i] = pLbl;
	}

	// 4a. Sub-abas de categoria do Teleporte (y=53..71, visiveis apenas no modulo Teleporte).
	const float subY = 53.0f * s;
	const float subH = 18.0f * s;
	const float catW = 112.0f * s;
	const float catGap = 6.0f * s;
	const float catStartX = 13.0f * s;

	for (int i = 0; i < static_cast<int>(QolTpCategory::Count); ++i)
	{
		const float cx = catStartX + static_cast<float>(i) * (catW + catGap);
		auto* pBtn = new QolNativeButton(
			CTRL_TP_CAT_BASE + static_cast<unsigned int>(i), TEX_BRONZE_BTN,
			cx, subY, catW, subH, LAYER_HUB_CTRL,
			0x68FFFFFF, 0xC0FFFFFF, 0xEEFFFFFF, 0xFFFFFFFF, 0x55FFFFFF);
		pBtn->SetEventListener(pContainer);
		m_pRootPanel->AddChild(pBtn);
		m_pCatBtns[i] = pBtn;

		auto* pLbl = new QolLayeredText(cx, subY, catW, subH, kCategoryLabels[i], COL_TXT_CREAM, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
		m_pRootPanel->AddChild(pLbl);
		m_pCatLabels[i] = pLbl;
	}

	// 4b. Presets rapidos do Filtro de Drop (y=53..71, visiveis apenas no modulo Filtro de Drop).
	const float preW = 150.0f * s;
	const float preGap = 8.0f * s;
	const float preStartX = 13.0f * s;

	for (int i = 0; i < LOOT_PRESET_COUNT; ++i)
	{
		const float px = preStartX + static_cast<float>(i) * (preW + preGap);
		auto* pBtn = new QolNativeButton(
			CTRL_LOOT_PRESET_BASE + static_cast<unsigned int>(i), TEX_BRONZE_BTN,
			px, subY, preW, subH, LAYER_HUB_CTRL,
			0x80FFFFFF, 0xD8FFFFFF, 0xFFFFFFFF, 0xFFFFFFFF, 0x55FFFFFF);
		pBtn->SetEventListener(pContainer);
		m_pRootPanel->AddChild(pBtn);
		m_pLootPresetBtns[i] = pBtn;

		auto* pLbl = new QolLayeredText(px, subY, preW, subH, kLootPresetLabels[i], COL_TXT_CREAM, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
		m_pRootPanel->AddChild(pLbl);
		m_pLootPresetLabels[i] = pLbl;
	}

	// 5. Coluna esquerda compartilhada: 10 linhas (destinos de Teleporte ou regras do Filtro de Drop).
	const float listX = 14.0f * s;
	const float listY = 76.0f * s;
	const float listW = 264.0f * s;
	const float rowStep = 30.0f * s;
	const float rowH = 26.0f * s;

	for (int i = 0; i < MAX_VISIBLE_ROWS; ++i)
	{
		const float ry = listY + static_cast<float>(i) * rowStep;
		auto* pRow = new QolNativeButton(
			CTRL_ROW_BASE + static_cast<unsigned int>(i), TEX_BRONZE_BTN,
			listX, ry, listW, rowH, LAYER_HUB_CTRL,
			0x28FFFFFF, 0xAAFFFFFF, 0xCCFFFFFF, 0xFFFFFFFF, 0x20FFFFFF, false, true);
		pRow->SetEventListener(pContainer);
		m_pRootPanel->AddChild(pRow);
		m_pRowBtns[i] = pRow;

		auto* pName = new QolLayeredText(
			listX + 8.0f * s, ry, 176.0f * s, rowH, "", COL_TXT_WHITE, SText::TEXT_ALIGN_NOMARGINE, LAYER_HUB_TEXT);
		auto* pBadge = new QolLayeredText(
			listX + 186.0f * s, ry, 72.0f * s, rowH, "", COL_TXT_OK, SText::TEXT_ALIGN_RIGHT, LAYER_HUB_TEXT);
		m_pRootPanel->AddChild(pName);
		m_pRootPanel->AddChild(pBadge);
		m_pRowNameTexts[i] = pName;
		m_pRowBadgeTexts[i] = pBadge;
	}

	// 6. Coluna direita compartilhada: 3 cards bronze nativos (`NUI/popup.wyt` Set 558, proporcao natural sem distorcer bordas).
	const float cardX = 286.0f * s;
	const float cardY = 76.0f * s;
	const float cardW = 192.0f * s;
	const float cardGap = 6.0f * s;
	const float topCardH = 84.0f * s;
	const float midCardY = cardY + topCardH + cardGap;
	const float midCardH = 120.0f * s;
	const float botCardY = midCardY + midCardH + cardGap;
	const float botCardH = 84.0f * s;

	auto* pTopCard = new QolLayeredPanel(TEX_DETAIL_FRAME, cardX, cardY, cardW, topCardH, 0xFFFFFFFF, LAYER_HUB_CARD);
	pTopCard->m_bSelectEnable = 0;
	m_pRootPanel->AddChild(pTopCard);

	auto* pMidCard = new QolLayeredPanel(TEX_DETAIL_FRAME, cardX, midCardY, cardW, midCardH, 0xFFFFFFFF, LAYER_HUB_CARD);
	pMidCard->m_bSelectEnable = 0;
	m_pRootPanel->AddChild(pMidCard);

	auto* pBotCard = new QolLayeredPanel(TEX_DETAIL_FRAME, cardX, botCardY, cardW, botCardH, 0xFFFFFFFF, LAYER_HUB_CARD);
	pBotCard->m_bSelectEnable = 0;
	m_pRootPanel->AddChild(pBotCard);

	const float dx = cardX + 12.0f * s;
	const float dw = cardW - 24.0f * s;

	m_pDetailTitle = new QolLayeredText(dx, cardY + 10.0f * s, dw, 22.0f * s, "", COL_TXT_GOLD, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pDetailCategory = new QolLayeredText(dx, cardY + 34.0f * s, dw, 18.0f * s, "", COL_TXT_INFO, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pDetailCoords = new QolLayeredText(dx, cardY + 56.0f * s, dw, 18.0f * s, "", COL_TXT_CREAM, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pDetailTitle);
	m_pRootPanel->AddChild(m_pDetailCategory);
	m_pRootPanel->AddChild(m_pDetailCoords);

	m_pDetailReq = new QolLayeredText(dx, midCardY + 10.0f * s, dw, 20.0f * s, "", COL_TXT_OK, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pDetailReq);

	for (int i = 0; i < 3; ++i)
	{
		m_pDetailDesc[i] = new QolLayeredText(
			dx, midCardY + (38.0f + static_cast<float>(i) * 22.0f) * s, dw, 20.0f * s,
			"", COL_TXT_WHITE, SText::TEXT_ALIGN_NOMARGINE, LAYER_HUB_TEXT);
		m_pRootPanel->AddChild(m_pDetailDesc[i]);
	}

	m_pDetailStatus = new QolLayeredText(
		dx, botCardY + 12.0f * s, dw, 20.0f * s,
		"Pronto para teleportar", COL_TXT_OK, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pDetailStatus);

	m_pBotHint1 = new QolLayeredText(
		dx, botCardY + 36.0f * s, dw, 18.0f * s,
		"Duplo clique teleporta", COL_TXT_MUTED, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pBotHint2 = new QolLayeredText(
		dx, botCardY + 56.0f * s, dw, 18.0f * s,
		"[F5] / [ESC] fechar", COL_TXT_MUTED, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pBotHint1);
	m_pRootPanel->AddChild(m_pBotHint2);

	// 7. Botao principal central sobre o botao bronze inferior do `CommonBox.wyt` (x=185..307, y=389..411).
	const float ctaX = 185.0f * s;
	const float ctaY = 389.0f * s;
	const float ctaW = 122.0f * s;
	const float ctaH = 22.0f * s;

	m_pActionBtn = new QolNativeButton(
		CTRL_ACTION_BTN, TEX_BRONZE_BTN, ctaX, ctaY, ctaW, ctaH, LAYER_HUB_CTRL,
		0xE0FFFFFF, 0xFFFFFFFF, 0xBBFFFFFF, 0xFFFFFFFF, 0x55FFFFFF);
	m_pActionBtn->SetEventListener(pContainer);
	m_pRootPanel->AddChild(m_pActionBtn);

	m_pActionBtnLabel = new QolLayeredText(
		ctaX, ctaY, ctaW, ctaH, "TELEPORTAR", COL_TXT_GOLD, SText::TEXT_ALIGN_CENTER, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pActionBtnLabel);

	// Rodape lateral (discreto, na faixa inferior nativa de `CommonBox.wyt`).
	m_pFooterLeft = new QolLayeredText(
		16.0f * s, 391.0f * s, 160.0f * s, 18.0f * s,
		"Hub QoL  |  Teleporte", COL_TXT_MUTED, SText::TEXT_ALIGN_NOMARGINE, LAYER_HUB_TEXT);
	m_pRootPanel->AddChild(m_pFooterLeft);

	m_pRootPanel->AddChild(new QolLayeredText(
		314.0f * s, 391.0f * s, 162.0f * s, 18.0f * s,
		"Arraste pelo topo", COL_TXT_MUTED, SText::TEXT_ALIGN_RIGHT, LAYER_HUB_TEXT));

	m_pRootPanel->SetVisible(0);
	pContainer->AddItem(m_pRootPanel);

	m_bInitialized = true;
	SelectModule(QolHubModule::Teleport);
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

	if (idwControlID >= CTRL_MODULE_BASE &&
		idwControlID < CTRL_MODULE_BASE + static_cast<unsigned int>(QolHubModule::Count))
	{
		SelectModule(static_cast<QolHubModule>(idwControlID - CTRL_MODULE_BASE));
		return 1;
	}

	if (idwControlID >= CTRL_TP_CAT_BASE &&
		idwControlID < CTRL_TP_CAT_BASE + static_cast<unsigned int>(QolTpCategory::Count))
	{
		SelectCategory(static_cast<QolTpCategory>(idwControlID - CTRL_TP_CAT_BASE));
		return 1;
	}

	if (idwControlID >= CTRL_LOOT_PRESET_BASE &&
		idwControlID < CTRL_LOOT_PRESET_BASE + static_cast<unsigned int>(LOOT_PRESET_COUNT))
	{
		ApplyLootPreset(static_cast<int>(idwControlID - CTRL_LOOT_PRESET_BASE));
		return 1;
	}

	if (idwControlID >= CTRL_ROW_BASE &&
		idwControlID < CTRL_ROW_BASE + static_cast<unsigned int>(MAX_VISIBLE_ROWS))
	{
		const int row = static_cast<int>(idwControlID - CTRL_ROW_BASE);
		if (m_eActiveModule == QolHubModule::Teleport)
		{
			SelectRow(row);
			if (idwEvent == 1)
			{
				unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
				SendTeleportForSelection(dwNow);
			}
		}
		else
		{
			HandleLootRowClick(row);
		}
		return 1;
	}

	if (idwControlID == CTRL_ACTION_BTN)
	{
		if (m_eActiveModule == QolHubModule::Teleport)
		{
			unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
			SendTeleportForSelection(dwNow);
		}
		else
		{
			m_dwLootSoldCount = 0;
			m_dwLootGoldEarned = 0;
			SendLootFilterSync(1);
			RefreshLootView();
		}
		return 1;
	}

	return 0;
}

void QolHub::UpdatePeriodic(unsigned int dwServerTime)
{
	if (!m_bInitialized)
		return;

	// Assim que o personagem estiver em campo, reenvia automaticamente o filtro salvo em `QolLootFilter.cfg`.
	if (!m_bLootSynced && m_bLootHasLocalConfig && g_pObjectManager && g_pObjectManager->m_dwCharID != 0 &&
		g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
	{
		auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
		if (pField->m_pMyHuman)
		{
			m_bLootSynced = true;
			SendLootFilterSync(0);
		}
	}

	if (!IsVisible())
		return;

	if (dwServerTime >= m_dwLastRefreshTick + 250 || dwServerTime < m_dwLastRefreshTick)
	{
		m_dwLastRefreshTick = dwServerTime;
		RefreshAll(dwServerTime);
	}
}

void QolHub::OnPacketLootFilter(const MSG_QolLootFilter* pPkt)
{
	if (!pPkt)
		return;

	m_bLootEnabled = (pPkt->Enabled != 0);
	m_cLootEquipQuality = (pPkt->EquipQuality <= EQUIP_QUALITY_RARE_ONLY) ? pPkt->EquipQuality : EQUIP_QUALITY_ALL;
	m_bLootProtectRare = (pPkt->ProtectRare != 0);
	m_wLootCategoryMask = static_cast<unsigned short>(pPkt->CategoryMask & LOOT_CAT_ALL);
	m_dwLootSoldCount = pPkt->SoldCount;
	m_dwLootGoldEarned = pPkt->GoldEarned;
	m_bLootSynced = true;

	if (m_bInitialized && IsVisible() && m_eActiveModule == QolHubModule::LootFilter)
		RefreshLootView();
}

void QolHub::SelectModule(QolHubModule mod)
{
	m_eActiveModule = mod;
	const bool isTp = (mod == QolHubModule::Teleport);

	for (int i = 0; i < static_cast<int>(QolHubModule::Count); ++i)
	{
		const bool active = (i == static_cast<int>(mod));
		if (m_pModuleBtns[i])
		{
			m_pModuleBtns[i]->SetSelected(active ? 1 : 0);
			m_pModuleBtns[i]->Update();
		}
		if (m_pModuleLabels[i])
			m_pModuleLabels[i]->SetDirectColor(active ? COL_TXT_GOLD : COL_TXT_CREAM);
	}

	for (int i = 0; i < static_cast<int>(QolTpCategory::Count); ++i)
	{
		if (m_pCatBtns[i])
			m_pCatBtns[i]->SetVisible(isTp ? 1 : 0);
		if (m_pCatLabels[i])
			m_pCatLabels[i]->SetVisible(isTp ? 1 : 0);
	}

	for (int i = 0; i < LOOT_PRESET_COUNT; ++i)
	{
		if (m_pLootPresetBtns[i])
			m_pLootPresetBtns[i]->SetVisible(isTp ? 0 : 1);
		if (m_pLootPresetLabels[i])
			m_pLootPresetLabels[i]->SetVisible(isTp ? 0 : 1);
	}

	if (m_pTitleText)
		m_pTitleText->SetDirectText(isTp ? "CENTRAL DE TELEPORTE" : "FILTRO DE DROP", COL_TXT_GOLD);
	if (m_pFooterLeft)
		m_pFooterLeft->SetDirectText(isTp ? "Hub QoL  |  Teleporte" : "Hub QoL  |  Auto-Venda", COL_TXT_MUTED);

	if (isTp)
		SelectCategory(m_eActiveCategory);
	else
	{
		unsigned int dwNow = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
		RefreshAll(dwNow);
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
		if (m_pCatLabels[i])
			m_pCatLabels[i]->SetDirectColor(active ? COL_TXT_GOLD : COL_TXT_CREAM);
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

void QolHub::ApplyLootPreset(int presetIndex)
{
	switch (presetIndex)
	{
	case 0: // Coletar Tudo
		m_bLootEnabled = false;
		m_wLootCategoryMask = LOOT_CAT_ALL;
		m_cLootEquipQuality = EQUIP_QUALITY_ALL;
		m_bLootProtectRare = true;
		break;
	case 1: // Farm Limpo (vende pocoes, misc e equips sem adicional; mantem refines, montarias, bonus e raros)
		m_bLootEnabled = true;
		m_wLootCategoryMask = static_cast<unsigned short>(
			LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_ACCESSORIES | LOOT_CAT_REFINE | LOOT_CAT_MOUNTS);
		m_cLootEquipQuality = EQUIP_QUALITY_WITH_BONUS;
		m_bLootProtectRare = true;
		break;
	case 2: // So Raros+ (vende tudo exceto Arch/Anct/E/+7, Poeiras/Minerios, Montarias/Ovos e Quests/Evt)
		m_bLootEnabled = true;
		m_wLootCategoryMask = static_cast<unsigned short>(
			LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_ACCESSORIES | LOOT_CAT_REFINE | LOOT_CAT_MOUNTS);
		m_cLootEquipQuality = EQUIP_QUALITY_RARE_ONLY;
		m_bLootProtectRare = true;
		break;
	default:
		return;
	}

	m_bLootHasLocalConfig = true;
	SaveLootConfigLocal();
	SendLootFilterSync(0);
	RefreshLootView();
}

void QolHub::HandleLootRowClick(int rowIndex)
{
	if (rowIndex < 0 || rowIndex >= MAX_VISIBLE_ROWS)
		return;

	m_nLootSelectedRow = rowIndex;
	if (rowIndex == 0)
	{
		m_bLootEnabled = !m_bLootEnabled;
	}
	else if (rowIndex >= 1 && rowIndex <= 7)
	{
		const unsigned short bit = LootRowCategoryBit(rowIndex);
		m_wLootCategoryMask = static_cast<unsigned short>((m_wLootCategoryMask ^ bit) & LOOT_CAT_ALL);
	}
	else if (rowIndex == 8)
	{
		m_cLootEquipQuality = static_cast<unsigned char>((m_cLootEquipQuality + 1) % 3);
	}
	else if (rowIndex == 9)
	{
		m_bLootProtectRare = !m_bLootProtectRare;
	}

	m_bLootHasLocalConfig = true;
	SaveLootConfigLocal();
	SendLootFilterSync(0);
	RefreshLootView();
}

void QolHub::RefreshAll(unsigned int dwServerTime)
{
	if (!m_bInitialized)
		return;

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
			std::snprintf(badgeBuf, sizeof(badgeBuf), "Lv.%d+ %d,%d", lvl, px, py);
		else
			std::snprintf(badgeBuf, sizeof(badgeBuf), "Lv.%d  %d,%d", lvl, px, py);
		m_pPlayerBadge->SetDirectText(badgeBuf, COL_TXT_CREAM);
	}

	if (m_eActiveModule == QolHubModule::Teleport)
		RefreshTeleportView(dwServerTime);
	else
		RefreshLootView();
}

void QolHub::RefreshTeleportView(unsigned int dwServerTime)
{
	const int count = GetCategoryCount(m_eActiveCategory);
	if (m_nSelectedRow >= count)
		m_nSelectedRow = (count > 0) ? 0 : -1;

	const int playerLvl = GetPlayerDisplayLevel();
	const bool evolved = IsPlayerEvolved();

	for (int i = 0; i < MAX_VISIBLE_ROWS; ++i)
	{
		const QolTpDestination* dest = GetCategoryDestination(m_eActiveCategory, i);
		const bool visible = (dest != nullptr);
		if (m_pRowBtns[i])
		{
			m_pRowBtns[i]->SetVisible(visible ? 1 : 0);
			if (visible)
			{
				m_pRowBtns[i]->SetSelected((i == m_nSelectedRow) ? 1 : 0);
				m_pRowBtns[i]->Update();
			}
		}
		if (m_pRowNameTexts[i])
			m_pRowNameTexts[i]->SetVisible(visible ? 1 : 0);
		if (m_pRowBadgeTexts[i])
			m_pRowBadgeTexts[i]->SetVisible(visible ? 1 : 0);

		if (!visible)
			continue;

		const bool meetsLevel = evolved || playerLvl >= dest->minLevel;
		if (m_pRowNameTexts[i])
			m_pRowNameTexts[i]->SetDirectText(dest->name, (i == m_nSelectedRow) ? COL_TXT_GOLD : COL_TXT_WHITE);
		if (m_pRowBadgeTexts[i])
			m_pRowBadgeTexts[i]->SetDirectText(dest->badge, meetsLevel ? COL_TXT_OK : COL_TXT_ERR);
	}

	RefreshTeleportDetails(dwServerTime);
}

void QolHub::RefreshTeleportDetails(unsigned int dwServerTime)
{
	const QolTpDestination* dest = GetCategoryDestination(m_eActiveCategory, m_nSelectedRow);
	if (!dest)
		return;

	if (m_pDetailTitle)
		m_pDetailTitle->SetDirectText(dest->name, COL_TXT_GOLD);
	if (m_pDetailCategory)
		m_pDetailCategory->SetDirectText(kCategoryFullNames[static_cast<int>(dest->category)], COL_TXT_INFO);

	char coordBuf[64]{};
	if (dest->dynamicKingdom)
		std::snprintf(coordBuf, sizeof(coordBuf), "Destino: Dinamico (Cla)");
	else
		std::snprintf(coordBuf, sizeof(coordBuf), "Coords: X:%d  Y:%d", dest->x, dest->y);
	if (m_pDetailCoords)
		m_pDetailCoords->SetDirectText(coordBuf, COL_TXT_CREAM);

	char reqBuf[64]{};
	const bool meetsLevel = IsPlayerEvolved() || GetPlayerDisplayLevel() >= dest->minLevel;
	if (dest->minLevel <= 1)
		std::snprintf(reqBuf, sizeof(reqBuf), "Requisito: Livre (0 gold)");
	else
		std::snprintf(reqBuf, sizeof(reqBuf), "Requisito: Lv %d+ / Arch+", dest->minLevel);
	if (m_pDetailReq)
		m_pDetailReq->SetDirectText(reqBuf, meetsLevel ? COL_TXT_OK : COL_TXT_ERR);

	if (m_pDetailDesc[0])
		m_pDetailDesc[0]->SetDirectText(dest->descLine1, COL_TXT_WHITE);
	if (m_pDetailDesc[1])
		m_pDetailDesc[1]->SetDirectText(dest->descLine2, COL_TXT_WHITE);
	if (m_pDetailDesc[2])
		m_pDetailDesc[2]->SetDirectText(dest->descLine3, COL_TXT_WHITE);

	char statusBuf[64]{};
	const bool canTp = CanTeleportTo(dest, dwServerTime, statusBuf, sizeof(statusBuf));
	if (m_pDetailStatus)
		m_pDetailStatus->SetDirectText(statusBuf, canTp ? COL_TXT_OK : COL_TXT_ERR);
	if (m_pBotHint1)
		m_pBotHint1->SetDirectText("Duplo clique teleporta", COL_TXT_MUTED);
	if (m_pBotHint2)
		m_pBotHint2->SetDirectText("[F5] / [ESC] fechar", COL_TXT_MUTED);

	if (m_pActionBtn)
	{
		m_pActionBtn->SetEnable(canTp ? 1 : 0);
		m_pActionBtn->Update();
	}
	if (m_pActionBtnLabel)
		m_pActionBtnLabel->SetDirectText("TELEPORTAR", canTp ? COL_TXT_GOLD : COL_TXT_DISABLED);
}

void QolHub::RefreshLootView()
{
	// Destaca preset se a configuracao atual coincidir exatamente.
	const bool isPreset0 = (!m_bLootEnabled && m_wLootCategoryMask == LOOT_CAT_ALL && m_cLootEquipQuality == EQUIP_QUALITY_ALL);
	const unsigned short farmMask = static_cast<unsigned short>(
		LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_ACCESSORIES | LOOT_CAT_REFINE | LOOT_CAT_MOUNTS);
	const bool isPreset1 = (m_bLootEnabled && m_wLootCategoryMask == farmMask && m_cLootEquipQuality == EQUIP_QUALITY_WITH_BONUS && m_bLootProtectRare);
	const bool isPreset2 = (m_bLootEnabled && m_wLootCategoryMask == farmMask && m_cLootEquipQuality == EQUIP_QUALITY_RARE_ONLY && m_bLootProtectRare);
	const bool presetMatch[LOOT_PRESET_COUNT] = { isPreset0, isPreset1, isPreset2 };

	for (int i = 0; i < LOOT_PRESET_COUNT; ++i)
	{
		if (m_pLootPresetBtns[i])
		{
			m_pLootPresetBtns[i]->SetSelected(presetMatch[i] ? 1 : 0);
			m_pLootPresetBtns[i]->Update();
		}
		if (m_pLootPresetLabels[i])
			m_pLootPresetLabels[i]->SetDirectColor(presetMatch[i] ? COL_TXT_GOLD : COL_TXT_CREAM);
	}

	for (int i = 0; i < MAX_VISIBLE_ROWS; ++i)
	{
		if (m_pRowBtns[i])
		{
			m_pRowBtns[i]->SetVisible(1);
			m_pRowBtns[i]->SetSelected((i == m_nLootSelectedRow) ? 1 : 0);
			m_pRowBtns[i]->Update();
		}
		if (m_pRowNameTexts[i])
		{
			m_pRowNameTexts[i]->SetVisible(1);
			m_pRowNameTexts[i]->SetDirectText(kLootRows[i].label, (i == m_nLootSelectedRow) ? COL_TXT_GOLD : COL_TXT_WHITE);
		}
		if (m_pRowBadgeTexts[i])
		{
			m_pRowBadgeTexts[i]->SetVisible(1);
			const char* badge = "";
			unsigned int badgeCol = COL_TXT_OK;
			if (i == 0)
			{
				badge = m_bLootEnabled ? "ATIVADO" : "DESLIG.";
				badgeCol = m_bLootEnabled ? COL_TXT_OK : COL_TXT_ERR;
			}
			else if (i >= 1 && i <= 7)
			{
				const bool keep = (m_wLootCategoryMask & LootRowCategoryBit(i)) != 0;
				if (keep)
				{
					badge = "COLETAR";
					badgeCol = m_bLootEnabled ? COL_TXT_OK : COL_TXT_MUTED;
				}
				else if (i == 4)
				{
					badge = "IGNORAR";
					badgeCol = m_bLootEnabled ? COL_TXT_ERR : COL_TXT_MUTED;
				}
				else
				{
					badge = "VENDER";
					badgeCol = m_bLootEnabled ? COL_TXT_AMBER : COL_TXT_MUTED;
				}
			}
			else if (i == 8)
			{
				badge = EquipQualityShortLabel(m_cLootEquipQuality);
				if (!m_bLootEnabled)
					badgeCol = COL_TXT_MUTED;
				else if (m_cLootEquipQuality == EQUIP_QUALITY_ALL)
					badgeCol = COL_TXT_CREAM;
				else if (m_cLootEquipQuality == EQUIP_QUALITY_WITH_BONUS)
					badgeCol = COL_TXT_INFO;
				else
					badgeCol = COL_TXT_AMBER;
			}
			else if (i == 9)
			{
				badge = m_bLootProtectRare ? "ATIVO" : "DESLIG.";
				badgeCol = m_bLootProtectRare ? COL_TXT_OK : COL_TXT_ERR;
			}
			m_pRowBadgeTexts[i]->SetDirectText(badge, badgeCol);
		}
	}

	RefreshLootDetails();
}

void QolHub::RefreshLootDetails()
{
	const int row = (m_nLootSelectedRow >= 0 && m_nLootSelectedRow < MAX_VISIBLE_ROWS) ? m_nLootSelectedRow : 0;
	const QolLootRowInfo& info = kLootRows[row];

	if (m_pDetailTitle)
		m_pDetailTitle->SetDirectText(info.label, COL_TXT_GOLD);
	if (m_pDetailCategory)
		m_pDetailCategory->SetDirectText(info.subtitle, COL_TXT_INFO);
	if (m_pDetailCoords)
		m_pDetailCoords->SetDirectText(
			m_bLootEnabled ? "Filtro: ATIVO (Auto-Venda)" : "Filtro: DESATIVADO",
			m_bLootEnabled ? COL_TXT_OK : COL_TXT_ERR);

	if (m_pDetailReq)
		m_pDetailReq->SetDirectText("Quests/Eventos: Protegidos", COL_TXT_OK);
	if (m_pDetailDesc[0])
		m_pDetailDesc[0]->SetDirectText(info.desc1, COL_TXT_WHITE);
	if (m_pDetailDesc[1])
		m_pDetailDesc[1]->SetDirectText(info.desc2, COL_TXT_WHITE);
	if (m_pDetailDesc[2])
		m_pDetailDesc[2]->SetDirectText(info.desc3, COL_TXT_WHITE);

	if (m_pDetailStatus)
		m_pDetailStatus->SetDirectText("Resumo da Sessao", COL_TXT_GOLD);

	char soldBuf[64]{};
	char soldNum[32]{};
	FormatUintWithDots(m_dwLootSoldCount, soldNum, sizeof(soldNum));
	std::snprintf(soldBuf, sizeof(soldBuf), "Vendidos: %s itens", soldNum);
	if (m_pBotHint1)
		m_pBotHint1->SetDirectText(soldBuf, COL_TXT_CREAM);

	char goldBuf[64]{};
	char goldNum[32]{};
	FormatUintWithDots(m_dwLootGoldEarned, goldNum, sizeof(goldNum));
	std::snprintf(goldBuf, sizeof(goldBuf), "Gold ganho: +%s", goldNum);
	if (m_pBotHint2)
		m_pBotHint2->SetDirectText(goldBuf, (m_dwLootGoldEarned > 0) ? COL_TXT_AMBER : COL_TXT_MUTED);

	const bool canResetStats = (m_dwLootSoldCount > 0 || m_dwLootGoldEarned > 0);
	if (m_pActionBtn)
	{
		m_pActionBtn->SetEnable(canResetStats ? 1 : 0);
		m_pActionBtn->Update();
	}
	if (m_pActionBtnLabel)
		m_pActionBtnLabel->SetDirectText("ZERAR STATS", canResetStats ? COL_TXT_GOLD : COL_TXT_DISABLED);
}

void QolHub::SendTeleportForSelection(unsigned int dwServerTime)
{
	const QolTpDestination* dest = GetCategoryDestination(m_eActiveCategory, m_nSelectedRow);
	if (!dest || !g_pObjectManager)
		return;

	char reasonBuf[64]{};
	if (!CanTeleportTo(dest, dwServerTime, reasonBuf, sizeof(reasonBuf)))
	{
		RefreshTeleportDetails(dwServerTime);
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

void QolHub::SendLootFilterSync(unsigned char flags)
{
	if (!g_pObjectManager || g_pObjectManager->m_dwCharID == 0)
		return;

	MSG_QolLootFilter pkt{};
	pkt.Header.Size = sizeof(MSG_QolLootFilter);
	pkt.Header.Type = MSG_QolLootFilter_Opcode;
	pkt.Header.ID = static_cast<unsigned short>(g_pObjectManager->m_dwCharID);
	pkt.Enabled = m_bLootEnabled ? 1 : 0;
	pkt.EquipQuality = m_cLootEquipQuality;
	pkt.ProtectRare = m_bLootProtectRare ? 1 : 0;
	pkt.Flags = flags;
	pkt.CategoryMask = static_cast<unsigned short>(m_wLootCategoryMask & LOOT_CAT_ALL);
	pkt.Reserved = 0;
	pkt.SoldCount = 0;
	pkt.GoldEarned = 0;

	SendOneMessage(reinterpret_cast<char*>(&pkt), sizeof(pkt));
}

void QolHub::LoadLootConfigLocal()
{
	FILE* fp = std::fopen(kLootConfigFile, "rt");
	if (!fp)
		return;

	char line[128]{};
	while (std::fgets(line, sizeof(line), fp))
	{
		unsigned int val = 0;
		if (std::sscanf(line, "enabled=%u", &val) == 1)
			m_bLootEnabled = (val != 0);
		else if (std::sscanf(line, "category_mask=%u", &val) == 1)
			m_wLootCategoryMask = static_cast<unsigned short>(val & LOOT_CAT_ALL);
		else if (std::sscanf(line, "equip_quality=%u", &val) == 1)
			m_cLootEquipQuality = (val <= EQUIP_QUALITY_RARE_ONLY) ? static_cast<unsigned char>(val) : EQUIP_QUALITY_ALL;
		else if (std::sscanf(line, "protect_rare=%u", &val) == 1)
			m_bLootProtectRare = (val != 0);
	}
	std::fclose(fp);
	m_bLootHasLocalConfig = true;
}

void QolHub::SaveLootConfigLocal() const
{
	FILE* fp = std::fopen(kLootConfigFile, "wt");
	if (!fp)
		return;

	std::fprintf(fp, "enabled=%u\n", m_bLootEnabled ? 1u : 0u);
	std::fprintf(fp, "category_mask=%u\n", static_cast<unsigned int>(m_wLootCategoryMask & LOOT_CAT_ALL));
	std::fprintf(fp, "equip_quality=%u\n", static_cast<unsigned int>(m_cLootEquipQuality));
	std::fprintf(fp, "protect_rare=%u\n", m_bLootProtectRare ? 1u : 0u);
	std::fclose(fp);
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
