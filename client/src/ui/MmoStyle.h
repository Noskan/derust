#pragma once

#include <imgui.h>

class TMFieldScene;

/// Tema e componentes visuais estilo MMORPG medieval-fantasia (Obsidiana, Bronze & Ouro Antigo)
/// compartilhados entre o dock HUD (acima do botão Menu), o Hub QoL [F5] e o Mercado Global [F6].
namespace MmoStyle
{
	enum class HudIcon : int
	{
		QolStar = 0,
		MarketCoin = 1,
	};

	/// Aplica o tema global MMO (Obsidiana/Bronze/Ouro) no ImGuiStyle ativo.
	void ApplyGlobalTheme();

	/// Desenha moldura dupla, linha dourada sob o título e cantoneiras ornamentais na janela ImGui atual.
	void DecorateWindowFrame();

	/// Separador horizontal ornamental dourado com degradê nas bordas e losango central.
	void Divider(float topPad = 4.0f, float bottomPad = 6.0f);

	/// Inicia uma faixa de cabeçalho em bronze/obsidiana com borda dourada e brilho superior.
	bool BeginBanner(const char* id, float height);
	void EndBanner();

	/// Botão de ação principal estilo MMO (gradiente dourado-bronze, borda brilhante, bisel 3D).
	bool PrimaryButton(const char* label, ImVec2 size = ImVec2(0.0f, 0.0f));

	/// Botão secundário/destrutivo estilo MMO (carmesim escuro com borda rubi-bronze).
	bool DangerButton(const char* label, ImVec2 size = ImVec2(0.0f, 0.0f));

	/// Botão compacto estilo MMO com ícone vetorial, hotkey e badge opcional.
	bool HudIconButton(
		const char* id,
		const char* label,
		const char* hotkey,
		HudIcon icon,
		int badgeCount,
		bool isWindowOpen,
		bool isStatusActive,
		bool isDimmed,
		float width,
		float height);

	/// Renderiza o dock unificado com os botões QoL [F5] e Mercado [F6] empilhados à direita acima da barra inferior.
	void RenderHudDock(TMFieldScene* pField);
} // namespace MmoStyle
