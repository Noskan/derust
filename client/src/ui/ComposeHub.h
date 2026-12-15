#pragma once

#include <cstdint>

/// Identificador dos 9 sistemas/NPCs de composição suportados pelo TMSrv.
enum class ComposeNpc : int
{
	None = 0,
	Compositor = 1, // Azran (19,13) head 54 — 0x3A6 Ancient
	Aylin = 2,      // Azran (19,13) head 55 — 0x3B5 Refinação +10
	Agatha = 3,     // Azran (19,13) head 56 — 0x3BA Transf. Adicional Arch
	Tiny = 4,       // Gelo (28,24) head 68 — 0x3C0 Transf. Arma Arch
	Shany = 5,      // Gelo (28,24) head 67 — 0x2C4 Pedra Espiritual [F]
	Lindy = 6,      // Noatun (13,13) head 67 — 0x2C3 Destrave Arch 355/370
	Ehre = 7,       // Erion (19,15) head 68 — 0x2D3 Composições & Soul
	Odin = 8,       // Vila Kefra (25,13) head 67 — 0x2D2 Forja Celestial & Runas
	Alquimia = 9,   // Dedekinto (25,13) head 66 / Skill Caçadora — 0x2E1 Alquimia
};

/// Janela unificada de Forja & Composição em estilo MMO (MmoStyle),
/// substituindo as janelas legadas inconsistentes (NewItemMix / Mix4 / Mix8)
/// e cobrindo 100% das receitas reais validadas pelo TMSrv.
class ComposeHub
{
public:
	ComposeHub();
	~ComposeHub();

	void Reset();
	void Open(ComposeNpc npc);
	void Close();
	int IsVisible() const { return m_bVisible; }

	/// Retorno do servidor (MSG_CombineComplete: 0=inválido, 1=sucesso, 2=falha).
	void OnCombineComplete(int resultCode);

	/// Renderiza a janela ImGui no tema MMO quando visível.
	void RenderImGui(unsigned int dwServerTime);

private:
	void SelectRecipe(int recipeIdx);
	void ClearSlots();
	void AutoFillSlots();
	void SyncSlotsWithInventory();
	void SendCombinePacket();

	int m_bVisible = 0;
	ComposeNpc m_npc = ComposeNpc::None;
	int m_selectedRecipe = 0;
	int m_selectedSoul = 0;      // Sub-seletor da Soul na Ehre (0..9)
	int m_activePickerSlot = -1; // Slot atualmente aberto para escolha manual (-1 = nenhum)
	int m_boundCarrySlot[8] = { -1, -1, -1, -1, -1, -1, -1, -1 };

	bool m_bPending = false;
	bool m_bArmedConfirm = false;
	unsigned int m_dwArmedAt = 0;

	char m_statusMsg[192] = {};
	int m_statusKind = 0; // 0=none, 1=ok, 2=err, 3=info
	unsigned int m_statusUntil = 0;
};
