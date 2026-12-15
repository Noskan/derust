#include "core/pch.h"
#include "ui/MmoStyle.h"

#include "common/Basedef.h"
#include "core/TMGlobal.h"
#include "entities/TMHuman.h"
#include "render/RenderDevice.h"
#include "scene/TMFieldScene.h"
#include "ui/SControl.h"

#include <algorithm>
#include <cstdio>
#include <cstring>

namespace MmoStyle
{
namespace
{
	inline ImU32 Col32(int r, int g, int b, int a = 255)
	{
		return IM_COL32(r, g, b, a);
	}

	void ComputeAbsControlRect(const SControl* ctrl, float& outX, float& outY, float& outW, float& outH)
	{
		if (!ctrl)
		{
			outX = outY = outW = outH = 0.0f;
			return;
		}
		float x = ctrl->m_nPosX;
		float y = ctrl->m_nPosY;
		for (const TreeNode* p = ctrl->m_pTop; p != nullptr; p = p->m_pTop)
		{
			const auto* sc = static_cast<const SControl*>(p);
			x += sc->m_nPosX;
			y += sc->m_nPosY;
		}
		outX = x;
		outY = y;
		outW = ctrl->m_nWidth;
		outH = ctrl->m_nHeight;
	}

	void DrawCornerOrnament(ImDrawList* dl, ImVec2 corner, float dx, float dy, float len, ImU32 col)
	{
		dl->AddLine(corner, ImVec2(corner.x + dx * len, corner.y), col, 2.0f);
		dl->AddLine(corner, ImVec2(corner.x, corner.y + dy * len), col, 2.0f);
		// Pequeno rebite/losango metálico no canto interno
		const ImVec2 c(corner.x + dx * 4.5f, corner.y + dy * 4.5f);
		const float r = 2.0f;
		dl->AddQuadFilled(
			ImVec2(c.x, c.y - r),
			ImVec2(c.x + r, c.y),
			ImVec2(c.x, c.y + r),
			ImVec2(c.x - r, c.y),
			col);
	}

	void DrawQolStarIcon(ImDrawList* dl, ImVec2 center, float r, ImU32 fill, ImU32 edge)
	{
		// Estrela arcana de 4 pontas + núcleo brilhante
		ImVec2 pts[8] = {
			ImVec2(center.x, center.y - r),
			ImVec2(center.x + r * 0.30f, center.y - r * 0.30f),
			ImVec2(center.x + r, center.y),
			ImVec2(center.x + r * 0.30f, center.y + r * 0.30f),
			ImVec2(center.x, center.y + r),
			ImVec2(center.x - r * 0.30f, center.y + r * 0.30f),
			ImVec2(center.x - r, center.y),
			ImVec2(center.x - r * 0.30f, center.y - r * 0.30f),
		};
		dl->AddConvexPolyFilled(pts, 8, fill);
		dl->AddPolyline(pts, 8, edge, ImDrawFlags_Closed, 1.0f);
		dl->AddCircleFilled(center, r * 0.22f, Col32(255, 250, 224, 240));
	}

	void DrawMarketCoinIcon(ImDrawList* dl, ImVec2 center, float r, ImU32 fill, ImU32 edge)
	{
		// Moeda/brasão de comércio dourado com anel interno e losango central
		dl->AddCircleFilled(center, r, fill, 20);
		dl->AddCircle(center, r, edge, 20, 1.4f);
		dl->AddCircle(center, r * 0.68f, Col32(82, 54, 16, 210), 16, 1.0f);
		const float d = r * 0.38f;
		dl->AddQuadFilled(
			ImVec2(center.x, center.y - d),
			ImVec2(center.x + d * 0.85f, center.y),
			ImVec2(center.x, center.y + d),
			ImVec2(center.x - d * 0.85f, center.y),
			Col32(255, 244, 198, 240));
	}

	bool RenderStyledActionButton(
		const char* label,
		ImVec2 size,
		ImU32 topIdle, ImU32 botIdle,
		ImU32 topHover, ImU32 botHover,
		ImU32 topAct, ImU32 botAct,
		ImU32 borderIdle, ImU32 borderHover,
		ImU32 textCol)
	{
		ImGuiStyle& style = ImGui::GetStyle();
		const char* sep = std::strstr(label, "##");
		const char* displayEnd = sep ? sep : (label + std::strlen(label));
		const ImVec2 textSz = ImGui::CalcTextSize(label, displayEnd, false);

		float w = size.x > 0.0f ? size.x : (textSz.x + style.FramePadding.x * 2.0f + 16.0f);
		float h = size.y > 0.0f ? size.y : (textSz.y + style.FramePadding.y * 2.0f + 2.0f);

		const bool clicked = ImGui::InvisibleButton(label, ImVec2(w, h));
		const bool hovered = ImGui::IsItemHovered();
		const bool active = ImGui::IsItemActive();

		const ImVec2 p0 = ImGui::GetItemRectMin();
		const ImVec2 p1 = ImGui::GetItemRectMax();
		ImDrawList* dl = ImGui::GetWindowDrawList();

		const ImU32 cTop = active ? topAct : (hovered ? topHover : topIdle);
		const ImU32 cBot = active ? botAct : (hovered ? botHover : botIdle);
		const ImU32 cBrd = (hovered || active) ? borderHover : borderIdle;

		dl->AddRectFilledMultiColor(p0, p1, cTop, cTop, cBot, cBot);
		// Brilho superior biselado 1px
		dl->AddLine(
			ImVec2(p0.x + 2.0f, p0.y + 1.5f),
			ImVec2(p1.x - 2.0f, p0.y + 1.5f),
			Col32(255, 236, 178, hovered ? 120 : 65),
			1.0f);
		// Borda externa escura + borda dourada/rubi
		dl->AddRect(ImVec2(p0.x - 1.0f, p0.y - 1.0f), ImVec2(p1.x + 1.0f, p1.y + 1.0f), Col32(8, 7, 6, 220), 4.0f, 0, 1.0f);
		dl->AddRect(p0, p1, cBrd, 3.0f, 0, 1.3f);

		const ImVec2 tpos(
			p0.x + (w - textSz.x) * 0.5f,
			p0.y + (h - textSz.y) * 0.5f + (active ? 1.0f : 0.0f));
		// Sombra sutil do texto para leitura nítida estilo MMO
		dl->AddText(ImVec2(tpos.x + 1.0f, tpos.y + 1.0f), Col32(10, 8, 6, 220), label, displayEnd);
		dl->AddText(tpos, textCol, label, displayEnd);

		return clicked;
	}
} // namespace

void ApplyGlobalTheme()
{
	ImGui::StyleColorsDark();
	ImGuiStyle& s = ImGui::GetStyle();

	s.WindowRounding = 5.0f;
	s.ChildRounding = 4.0f;
	s.FrameRounding = 3.0f;
	s.PopupRounding = 4.0f;
	s.ScrollbarRounding = 3.0f;
	s.GrabRounding = 3.0f;
	s.TabRounding = 4.0f;

	s.WindowBorderSize = 1.5f;
	s.ChildBorderSize = 1.0f;
	s.PopupBorderSize = 1.5f;
	s.FrameBorderSize = 1.0f;
	s.TabBorderSize = 1.0f;

	s.WindowPadding = ImVec2(13.0f, 11.0f);
	s.FramePadding = ImVec2(8.0f, 5.0f);
	s.ItemSpacing = ImVec2(8.0f, 6.0f);
	s.ItemInnerSpacing = ImVec2(6.0f, 4.0f);
	s.IndentSpacing = 18.0f;
	s.ScrollbarSize = 12.0f;
	s.WindowTitleAlign = ImVec2(0.02f, 0.5f);

	ImVec4* c = s.Colors;
	// Texto
	c[ImGuiCol_Text]                 = ImVec4(0.94f, 0.91f, 0.84f, 1.00f);
	c[ImGuiCol_TextDisabled]         = ImVec4(0.54f, 0.50f, 0.44f, 1.00f);
	// Fundos (Obsidiana / Pedra Escura)
	c[ImGuiCol_WindowBg]             = ImVec4(0.055f, 0.055f, 0.075f, 0.965f);
	c[ImGuiCol_ChildBg]              = ImVec4(0.078f, 0.076f, 0.098f, 0.92f);
	c[ImGuiCol_PopupBg]              = ImVec4(0.070f, 0.066f, 0.086f, 0.98f);
	// Bordas (Ouro Envelhecido / Bronze)
	c[ImGuiCol_Border]               = ImVec4(0.55f, 0.42f, 0.20f, 0.85f);
	c[ImGuiCol_BorderShadow]         = ImVec4(0.00f, 0.00f, 0.00f, 0.55f);
	// Campos de entrada
	c[ImGuiCol_FrameBg]              = ImVec4(0.043f, 0.043f, 0.058f, 0.96f);
	c[ImGuiCol_FrameBgHovered]       = ImVec4(0.14f, 0.11f, 0.07f, 0.95f);
	c[ImGuiCol_FrameBgActive]        = ImVec4(0.20f, 0.15f, 0.08f, 1.00f);
	// Barra de título (Bronze / Ébano)
	c[ImGuiCol_TitleBg]              = ImVec4(0.10f, 0.08f, 0.05f, 0.98f);
	c[ImGuiCol_TitleBgActive]        = ImVec4(0.17f, 0.13f, 0.07f, 0.99f);
	c[ImGuiCol_TitleBgCollapsed]     = ImVec4(0.08f, 0.07f, 0.05f, 0.85f);
	c[ImGuiCol_MenuBarBg]            = ImVec4(0.09f, 0.08f, 0.06f, 1.00f);
	// Scrollbar
	c[ImGuiCol_ScrollbarBg]          = ImVec4(0.04f, 0.04f, 0.05f, 0.80f);
	c[ImGuiCol_ScrollbarGrab]        = ImVec4(0.36f, 0.27f, 0.13f, 0.90f);
	c[ImGuiCol_ScrollbarGrabHovered] = ImVec4(0.55f, 0.42f, 0.20f, 0.95f);
	c[ImGuiCol_ScrollbarGrabActive]  = ImVec4(0.75f, 0.58f, 0.27f, 1.00f);
	// Controles (Ouro Brilhante)
	c[ImGuiCol_CheckMark]            = ImVec4(0.95f, 0.78f, 0.36f, 1.00f);
	c[ImGuiCol_SliderGrab]           = ImVec4(0.74f, 0.56f, 0.24f, 0.95f);
	c[ImGuiCol_SliderGrabActive]     = ImVec4(0.95f, 0.78f, 0.36f, 1.00f);
	// Botões (Aço-Bronze)
	c[ImGuiCol_Button]               = ImVec4(0.145f, 0.122f, 0.092f, 0.95f);
	c[ImGuiCol_ButtonHovered]        = ImVec4(0.270f, 0.205f, 0.110f, 1.00f);
	c[ImGuiCol_ButtonActive]         = ImVec4(0.380f, 0.285f, 0.135f, 1.00f);
	// Headers / Selectables
	c[ImGuiCol_Header]               = ImVec4(0.24f, 0.18f, 0.09f, 0.82f);
	c[ImGuiCol_HeaderHovered]        = ImVec4(0.36f, 0.27f, 0.13f, 0.90f);
	c[ImGuiCol_HeaderActive]         = ImVec4(0.48f, 0.36f, 0.16f, 1.00f);
	// Separadores e Resize
	c[ImGuiCol_Separator]            = ImVec4(0.46f, 0.35f, 0.17f, 0.65f);
	c[ImGuiCol_SeparatorHovered]     = ImVec4(0.76f, 0.59f, 0.28f, 0.85f);
	c[ImGuiCol_SeparatorActive]      = ImVec4(0.92f, 0.74f, 0.36f, 1.00f);
	c[ImGuiCol_ResizeGrip]           = ImVec4(0.55f, 0.42f, 0.20f, 0.40f);
	c[ImGuiCol_ResizeGripHovered]    = ImVec4(0.80f, 0.62f, 0.28f, 0.78f);
	c[ImGuiCol_ResizeGripActive]     = ImVec4(0.95f, 0.78f, 0.36f, 0.95f);
	// Abas (Pergaminho escuro -> Bronze dourado ativo)
	c[ImGuiCol_Tab]                  = ImVec4(0.11f, 0.095f, 0.075f, 0.92f);
	c[ImGuiCol_TabHovered]           = ImVec4(0.29f, 0.22f, 0.11f, 0.96f);
	c[ImGuiCol_TabSelected]          = ImVec4(0.36f, 0.27f, 0.12f, 1.00f);
	c[ImGuiCol_TabSelectedOverline]  = ImVec4(0.95f, 0.78f, 0.36f, 1.00f);
	c[ImGuiCol_TabDimmed]            = ImVec4(0.08f, 0.07f, 0.06f, 0.90f);
	c[ImGuiCol_TabDimmedSelected]    = ImVec4(0.24f, 0.18f, 0.09f, 1.00f);
	// Tabelas
	c[ImGuiCol_TableHeaderBg]        = ImVec4(0.145f, 0.115f, 0.070f, 0.96f);
	c[ImGuiCol_TableBorderStrong]    = ImVec4(0.48f, 0.36f, 0.17f, 0.75f);
	c[ImGuiCol_TableBorderLight]     = ImVec4(0.30f, 0.23f, 0.12f, 0.45f);
	c[ImGuiCol_TableRowBg]           = ImVec4(0.00f, 0.00f, 0.00f, 0.00f);
	c[ImGuiCol_TableRowBgAlt]        = ImVec4(0.16f, 0.13f, 0.08f, 0.16f);
	// Seleção & Modal Dim
	c[ImGuiCol_TextSelectedBg]       = ImVec4(0.68f, 0.51f, 0.20f, 0.42f);
	c[ImGuiCol_NavHighlight]         = ImVec4(0.94f, 0.76f, 0.34f, 0.90f);
	c[ImGuiCol_ModalWindowDimBg]     = ImVec4(0.02f, 0.02f, 0.04f, 0.64f);
}

void DecorateWindowFrame()
{
	const ImVec2 pos = ImGui::GetWindowPos();
	const ImVec2 sz = ImGui::GetWindowSize();
	const ImVec2 p1(pos.x + sz.x, pos.y + sz.y);
	ImDrawList* dl = ImGui::GetWindowDrawList();

	dl->PushClipRectFullScreen();

	// Sombra externa suave + moldura interna fina dourada
	dl->AddRect(
		ImVec2(pos.x - 1.5f, pos.y - 1.5f),
		ImVec2(p1.x + 1.5f, p1.y + 1.5f),
		Col32(0, 0, 0, 175), 6.0f, 0, 2.5f);
	dl->AddRect(
		ImVec2(pos.x + 3.0f, pos.y + 3.0f),
		ImVec2(p1.x - 3.0f, p1.y - 3.0f),
		Col32(218, 174, 84, 62), 3.0f, 0, 1.0f);

	// Linha dourada ornamental separando a barra de título do corpo
	const float titleH = ImGui::GetFrameHeight();
	const float ty = pos.y + titleH;
	const float midX = pos.x + sz.x * 0.5f;
	dl->AddRectFilledMultiColor(
		ImVec2(pos.x + 6.0f, ty - 1.0f),
		ImVec2(midX, ty + 0.5f),
		Col32(235, 192, 92, 18), Col32(242, 202, 104, 225),
		Col32(242, 202, 104, 225), Col32(235, 192, 92, 18));
	dl->AddRectFilledMultiColor(
		ImVec2(midX, ty - 1.0f),
		ImVec2(p1.x - 6.0f, ty + 0.5f),
		Col32(242, 202, 104, 225), Col32(235, 192, 92, 18),
		Col32(235, 192, 92, 18), Col32(242, 202, 104, 225));

	// 4 cantoneiras ornamentais douradas nos vértices da janela
	const ImU32 goldCorner = Col32(238, 198, 104, 235);
	const float clen = 14.0f;
	DrawCornerOrnament(dl, ImVec2(pos.x + 1.0f, pos.y + 1.0f), +1.0f, +1.0f, clen, goldCorner);
	DrawCornerOrnament(dl, ImVec2(p1.x - 1.0f, pos.y + 1.0f), -1.0f, +1.0f, clen, goldCorner);
	DrawCornerOrnament(dl, ImVec2(pos.x + 1.0f, p1.y - 1.0f), +1.0f, -1.0f, clen, goldCorner);
	DrawCornerOrnament(dl, ImVec2(p1.x - 1.0f, p1.y - 1.0f), -1.0f, -1.0f, clen, goldCorner);

	dl->PopClipRect();
}

void Divider(float topPad, float bottomPad)
{
	if (topPad > 0.0f)
		ImGui::Dummy(ImVec2(0.0f, topPad));
	const ImVec2 p = ImGui::GetCursorScreenPos();
	const float w = ImGui::GetContentRegionAvail().x;
	const float midX = p.x + w * 0.5f;
	const float y = p.y + 2.0f;
	ImDrawList* dl = ImGui::GetWindowDrawList();

	dl->AddRectFilledMultiColor(
		ImVec2(p.x, y), ImVec2(midX - 6.0f, y + 1.2f),
		Col32(190, 146, 62, 12), Col32(226, 182, 86, 185),
		Col32(226, 182, 86, 185), Col32(190, 146, 62, 12));
	dl->AddRectFilledMultiColor(
		ImVec2(midX + 6.0f, y), ImVec2(p.x + w, y + 1.2f),
		Col32(226, 182, 86, 185), Col32(190, 146, 62, 12),
		Col32(190, 146, 62, 12), Col32(226, 182, 86, 185));
	// Losango dourado central
	dl->AddQuadFilled(
		ImVec2(midX, y - 2.5f),
		ImVec2(midX + 3.5f, y + 0.6f),
		ImVec2(midX, y + 3.7f),
		ImVec2(midX - 3.5f, y + 0.6f),
		Col32(238, 198, 102, 220));

	ImGui::Dummy(ImVec2(0.0f, 4.0f + bottomPad));
}

bool BeginBanner(const char* id, float height)
{
	ImGui::PushStyleColor(ImGuiCol_ChildBg, ImVec4(0.105f, 0.088f, 0.062f, 0.88f));
	ImGui::PushStyleColor(ImGuiCol_Border, ImVec4(0.65f, 0.49f, 0.22f, 0.78f));
	ImGui::PushStyleVar(ImGuiStyleVar_WindowPadding, ImVec2(10.0f, 7.0f));
	const bool open = ImGui::BeginChild(id, ImVec2(0.0f, height), ImGuiChildFlags_Borders, ImGuiWindowFlags_NoScrollbar | ImGuiWindowFlags_NoScrollWithMouse);
	if (open)
	{
		const ImVec2 p0 = ImGui::GetWindowPos();
		const ImVec2 sz = ImGui::GetWindowSize();
		ImDrawList* dl = ImGui::GetWindowDrawList();
		dl->AddLine(
			ImVec2(p0.x + 2.0f, p0.y + 1.5f),
			ImVec2(p0.x + sz.x - 2.0f, p0.y + 1.5f),
			Col32(255, 224, 142, 70), 1.0f);
	}
	return open;
}

void EndBanner()
{
	ImGui::EndChild();
	ImGui::PopStyleVar();
	ImGui::PopStyleColor(2);
}

bool PrimaryButton(const char* label, ImVec2 size)
{
	return RenderStyledActionButton(
		label, size,
		Col32(138, 98, 34, 245),  Col32(84, 56, 18, 250),
		Col32(178, 130, 46, 255), Col32(114, 78, 24, 255),
		Col32(116, 82, 26, 255),  Col32(72, 48, 14, 255),
		Col32(214, 168, 76, 230), Col32(252, 218, 128, 255),
		Col32(255, 245, 214, 255));
}

bool DangerButton(const char* label, ImVec2 size)
{
	return RenderStyledActionButton(
		label, size,
		Col32(106, 34, 34, 240),  Col32(64, 18, 20, 248),
		Col32(142, 44, 44, 255),  Col32(88, 24, 26, 255),
		Col32(92, 26, 26, 255),   Col32(54, 14, 16, 255),
		Col32(174, 82, 72, 220),  Col32(236, 126, 112, 255),
		Col32(255, 230, 224, 255));
}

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
	float height)
{
	const bool clicked = ImGui::InvisibleButton(id, ImVec2(width, height));
	const bool hovered = ImGui::IsItemHovered();
	const bool active = ImGui::IsItemActive();

	const ImVec2 p0 = ImGui::GetItemRectMin();
	const ImVec2 p1 = ImGui::GetItemRectMax();
	ImDrawList* dl = ImGui::GetWindowDrawList();

	// Gradiente metálico MMO (Obsidiana -> Bronze -> Ouro ativo)
	ImU32 topCol = Col32(50, 41, 29, 240);
	ImU32 botCol = Col32(21, 18, 16, 248);
	ImU32 brdCol = Col32(176, 138, 66, 225);

	if (isDimmed && !hovered && !isWindowOpen)
	{
		topCol = Col32(34, 32, 34, 215);
		botCol = Col32(16, 16, 20, 228);
		brdCol = Col32(114, 96, 66, 180);
	}
	if (isWindowOpen)
	{
		topCol = Col32(116, 84, 30, 250);
		botCol = Col32(58, 40, 14, 252);
		brdCol = Col32(248, 210, 114, 255);
	}
	else if (active)
	{
		topCol = Col32(94, 68, 24, 252);
		botCol = Col32(46, 32, 12, 255);
		brdCol = Col32(246, 208, 112, 255);
	}
	else if (hovered)
	{
		topCol = Col32(82, 62, 32, 250);
		botCol = Col32(38, 28, 16, 252);
		brdCol = Col32(236, 194, 98, 255);
	}

	// Sombra projetada + fundo gradiente
	dl->AddRectFilled(ImVec2(p0.x + 1.0f, p0.y + 2.0f), ImVec2(p1.x + 1.0f, p1.y + 2.0f), Col32(0, 0, 0, 140), 4.0f);
	dl->AddRectFilledMultiColor(p0, p1, topCol, topCol, botCol, botCol);

	// Filete biselado superior
	dl->AddLine(
		ImVec2(p0.x + 3.0f, p0.y + 1.5f),
		ImVec2(p1.x - 3.0f, p0.y + 1.5f),
		Col32(255, 232, 168, (hovered || isWindowOpen) ? 130 : 62),
		1.0f);

	// Moldura externa escura + borda dourada
	dl->AddRect(ImVec2(p0.x - 1.0f, p0.y - 1.0f), ImVec2(p1.x + 1.0f, p1.y + 1.0f), Col32(6, 5, 4, 235), 4.0f, 0, 1.2f);
	dl->AddRect(p0, p1, brdCol, 3.0f, 0, 1.4f);

	// Rebites dourados sutis nos 4 cantos
	const ImU32 rivet = (hovered || isWindowOpen) ? Col32(255, 224, 134, 240) : Col32(190, 150, 74, 185);
	dl->AddRectFilled(ImVec2(p0.x + 2.0f, p0.y + 2.0f), ImVec2(p0.x + 4.0f, p0.y + 4.0f), rivet);
	dl->AddRectFilled(ImVec2(p1.x - 4.0f, p0.y + 2.0f), ImVec2(p1.x - 2.0f, p0.y + 4.0f), rivet);
	dl->AddRectFilled(ImVec2(p0.x + 2.0f, p1.y - 4.0f), ImVec2(p0.x + 4.0f, p1.y - 2.0f), rivet);
	dl->AddRectFilled(ImVec2(p1.x - 4.0f, p1.y - 4.0f), ImVec2(p1.x - 2.0f, p1.y - 2.0f), rivet);

	// Ícone vetorial à esquerda
	const float iconR = std::min(7.5f, height * 0.25f);
	const ImVec2 iconCenter(p0.x + 14.0f, p0.y + height * 0.5f);
	const ImU32 iconFill = isStatusActive
		? Col32(96, 224, 136, 250)
		: (isDimmed && !hovered && !isWindowOpen ? Col32(160, 144, 114, 210) : Col32(238, 192, 82, 250));
	const ImU32 iconEdge = Col32(255, 240, 184, 230);
	if (icon == HudIcon::QolStar)
		DrawQolStarIcon(dl, iconCenter, iconR, iconFill, iconEdge);
	else
		DrawMarketCoinIcon(dl, iconCenter, iconR, iconFill, iconEdge);

	// Texto + tecla de atalho
	const ImVec2 lblSz = ImGui::CalcTextSize(label);
	const float textX = p0.x + 26.0f;
	const float textY = p0.y + (height - lblSz.y) * 0.5f + (active ? 0.5f : 0.0f);
	const ImU32 lblCol = (isDimmed && !hovered && !isWindowOpen)
		? Col32(188, 178, 160, 235)
		: Col32(250, 234, 188, 255);
	dl->AddText(ImVec2(textX + 1.0f, textY + 1.0f), Col32(6, 5, 4, 230), label);
	dl->AddText(ImVec2(textX, textY), lblCol, label);

	if (hotkey && hotkey[0] != '\0')
	{
		const ImVec2 hkSz = ImGui::CalcTextSize(hotkey);
		const float hkX = p1.x - hkSz.x - 8.0f;
		const float hkY = p0.y + (height - hkSz.y) * 0.5f;
		if (hkX > textX + lblSz.x + 4.0f)
		{
			dl->AddText(ImVec2(hkX, hkY), Col32(198, 168, 108, 195), hotkey);
		}
	}

	// Indicador verde de atividade (C.C / Filtro ativo no QoL) ou contador de entregas no Mercado
	if (badgeCount > 0)
	{
		char btxt[12];
		if (badgeCount > 99) std::snprintf(btxt, sizeof(btxt), "99+");
		else std::snprintf(btxt, sizeof(btxt), "%d", badgeCount);
		const ImVec2 bsz = ImGui::CalcTextSize(btxt);
		const float br = std::max(8.5f, bsz.x * 0.5f + 4.5f);
		const ImVec2 bc(p1.x - 4.0f, p0.y + 2.0f);
		dl->PushClipRectFullScreen();
		dl->AddCircleFilled(bc, br, Col32(34, 168, 86, 250), 16);
		dl->AddCircle(bc, br, Col32(218, 255, 224, 240), 16, 1.2f);
		dl->AddText(ImVec2(bc.x - bsz.x * 0.5f, bc.y - bsz.y * 0.5f), Col32(255, 255, 255, 255), btxt);
		dl->PopClipRect();
	}
	else if (isStatusActive)
	{
		const ImVec2 dot(p1.x - 6.0f, p0.y + 6.0f);
		dl->AddCircleFilled(dot, 3.2f, Col32(74, 230, 128, 255), 12);
		dl->AddCircle(dot, 3.8f, Col32(18, 52, 28, 230), 12, 1.0f);
	}

	return clicked;
}

void RenderHudDock(TMFieldScene* pField)
{
	if (!pField || !g_pDevice)
		return;

	const float screenW = static_cast<float>(g_pDevice->m_dwScreenWidth);
	const float screenH = static_cast<float>(g_pDevice->m_dwScreenHeight);

	// Dimensões responsivas dos dois botões lado a lado
	const bool compact = (screenW <= 900.0f);
	const float btnH = compact ? 26.0f : 29.0f;
	const float btnW = compact ? 110.0f : 122.0f;
	const float gap = 5.0f;
	const float padX = 6.0f;
	const float padY = 5.0f;
	const float dockW = btnW + padX * 2.0f;
	const float dockH = btnH * 2.0f + gap + padY * 2.0f;

	// Empilha os dois botões e alinha à direita acima da barra inferior / botão Menu,
	// deixando o log de XP / sistema (m_pSysMsgList / m_pChatListnotice) completamente livre.
	float leftX = screenW - dockW - 8.0f;
	float anchorBottomY = screenH - BASE_ScreenResize(78.0f);

	if (pField->m_pMiniBtn)
	{
		float bx = 0.0f, by = 0.0f, bw = 0.0f, bh = 0.0f;
		ComputeAbsControlRect(pField->m_pMiniBtn, bx, by, bw, bh);
		if (bw > 4.0f && bh > 4.0f)
		{
			anchorBottomY = by - 8.0f;
			if (pField->m_pMainInfo1)
			{
				float mx = 0.0f, my = 0.0f, mw = 0.0f, mh = 0.0f;
				ComputeAbsControlRect(pField->m_pMainInfo1, mx, my, mw, mh);
				if (my > 60.0f && my < screenH)
					anchorBottomY = std::min(anchorBottomY, my - 6.0f);
			}
		}
	}

	leftX = std::clamp(leftX, 8.0f, std::max(8.0f, screenW - dockW - 8.0f));
	float topY = anchorBottomY - dockH;

	// Se o painel popup do Menu (m_pMiniPanel) estiver aberto e sobrepor, sobe o dock logo acima dele
	if (pField->m_pMiniPanel && pField->m_pMiniPanel->IsVisible())
	{
		float px = 0.0f, py = 0.0f, pw = 0.0f, ph = 0.0f;
		ComputeAbsControlRect(pField->m_pMiniPanel, px, py, pw, ph);
		const bool xOverlap = (leftX < px + pw + 4.0f) && (leftX + dockW > px - 4.0f);
		const bool yOverlap = (topY < py + ph + 4.0f) && (topY + dockH > py - 4.0f);
		if (xOverlap && yOverlap)
			topY = py - dockH - 6.0f;
	}
	topY = std::clamp(topY, 8.0f, std::max(8.0f, screenH - dockH - 8.0f));

	ImGui::SetNextWindowPos(ImVec2(leftX, topY), ImGuiCond_Always);
	ImGui::SetNextWindowSize(ImVec2(dockW, dockH), ImGuiCond_Always);
	ImGui::PushStyleVar(ImGuiStyleVar_WindowPadding, ImVec2(padX, padY));
	ImGui::PushStyleVar(ImGuiStyleVar_ItemSpacing, ImVec2(0.0f, gap));
	ImGui::PushStyleVar(ImGuiStyleVar_WindowRounding, 5.0f);
	ImGui::PushStyleVar(ImGuiStyleVar_WindowBorderSize, 1.2f);
	ImGui::PushStyleColor(ImGuiCol_WindowBg, ImVec4(0.048f, 0.044f, 0.052f, 0.86f));
	ImGui::PushStyleColor(ImGuiCol_Border, ImVec4(0.62f, 0.48f, 0.22f, 0.80f));

	const ImGuiWindowFlags dockFlags =
		ImGuiWindowFlags_NoDecoration |
		ImGuiWindowFlags_NoSavedSettings |
		ImGuiWindowFlags_NoFocusOnAppearing |
		ImGuiWindowFlags_NoNav |
		ImGuiWindowFlags_NoMove |
		ImGuiWindowFlags_NoScrollbar |
		ImGuiWindowFlags_NoScrollWithMouse;

	if (ImGui::Begin("##MmoHudDock", nullptr, dockFlags))
	{
		// Detalhe sutil de brilho no topo da placa do dock
		const ImVec2 wp0 = ImGui::GetWindowPos();
		const ImVec2 wsz = ImGui::GetWindowSize();
		ImGui::GetWindowDrawList()->AddLine(
			ImVec2(wp0.x + 6.0f, wp0.y + 1.0f),
			ImVec2(wp0.x + wsz.x - 6.0f, wp0.y + 1.0f),
			Col32(246, 206, 114, 90), 1.0f);

		int lootEnabled = 0;
		char qolTip[192]{};
		pField->m_QolHub.GetHudStatus(lootEnabled, qolTip, sizeof(qolTip));
		const bool qolActive = (g_GameAuto != 0 || lootEnabled != 0);

		if (HudIconButton(
			"##HudQolBtn", "QoL", "F5", HudIcon::QolStar,
			0, pField->m_QolHub.IsVisible() != 0, qolActive, false, btnW, btnH))
		{
			pField->m_QolHub.Toggle();
		}
		if (ImGui::IsItemHovered())
		{
			ImGui::SetTooltip("%s", qolTip[0] != '\0' ? qolTip : "Hub de Qualidade de Vida [F5]");
		}

		const bool inTown = (pField->m_pMyHuman != nullptr && pField->m_pMyHuman->IsInTown() != 0);
		const int pendingDeliv = pField->m_MarketHub.GetPendingDeliveriesCount();
		if (HudIconButton(
			"##HudMarketBtn", "Mercado", "F6", HudIcon::MarketCoin,
			pendingDeliv, pField->m_MarketHub.IsVisible() != 0, pendingDeliv > 0, !inTown && pendingDeliv == 0, btnW, btnH))
		{
			pField->m_MarketHub.ToggleFromMenu(inTown ? 1 : 0);
		}
		if (ImGui::IsItemHovered())
		{
			if (pendingDeliv > 0)
				ImGui::SetTooltip("Mercado Global [F6]\n%d item(ns) aguardando resgate na Caixa de Entregas!", pendingDeliv);
			else if (inTown)
				ImGui::SetTooltip("Mercado Global Offline [F6]\nComprar, anunciar e criar ordens sem ficar AFK.");
			else
				ImGui::SetTooltip("Mercado Global Offline [F6]\nDisponível dentro das cidades (Armia, Azran, Erion, Gelo ou Noatun).");
		}
	}
	ImGui::End();

	ImGui::PopStyleColor(2);
	ImGui::PopStyleVar(4);
}
} // namespace MmoStyle
