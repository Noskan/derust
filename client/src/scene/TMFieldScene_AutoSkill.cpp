#include "core/pch.h"
#include "scene/TMFieldScene.h"
#include "core/TMGlobal.h"

/// @file TMFieldScene_AutoSkill.cpp
/// @brief Humble View de `AutoSkillUse`, delegando toda a seleção de alvo, PK/guilda/cone/AoE e pacotes ao `tmclient-combat` (Safe Rust SoA).

int TMFieldScene::AutoSkillUse(int /*nX*/, int /*nY*/, D3DXVECTOR3 vec, unsigned int dwServerTime, int bMoving, TMHuman* pTarget)
{
	if (!m_pMyHuman)
		return 0;
	if (g_pApp && g_pApp->m_pTimerManager)
		dwServerTime = g_pApp->m_pTimerManager->GetServerTime();
	m_pTargetItem = nullptr;
	return ExecuteRustCombatAction(0, 0, vec, dwServerTime, bMoving, pTarget);
}
