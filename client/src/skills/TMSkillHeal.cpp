#include "core/pch.h"
#include "skills/TMSkillHeal.h"
#include "scene/TMObject.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectParticle.h"
#include "entities/TMShade.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillHeal::TMSkillHeal(TMVector3 vecPosition, int nType, TMObject* pOwner) :
	TMEffect()
{
	m_nType = nType;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLifeTime = 2000;
	m_dwLastTime = 0;
	m_pOwner = pOwner;

	const int nCount = tmclient_vfx13_resolve_fps_particle_count(g_pDevice->m_fFPS, 12, 8, 5, 2);

	if (!g_bHideEffect)
	{
		auto pParticle = new TMEffectParticle(vecPosition, 0, nCount, 0.1f, 0xFF77AAFF, 0, 56, 1.0f, 1, TMVector3{}, 1000u);
		if (pParticle)
			g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);
	}

	auto pLightMap = new TMShade(4, 7, 1.0f);
	if (pLightMap)
	{
		pLightMap->SetColor(0x115588);
		pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pLightMap->SetPosition(TMVector2{ m_vecPosition.x, m_vecPosition.z });
		pLightMap->m_dwLifeTime = 3000;
		g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
	}

	if (g_pSoundManager && g_pSoundManager->GetSoundData(158))
		g_pSoundManager->GetSoundData(158)->Play();
}

TMSkillHeal::~TMSkillHeal()
{
}

int TMSkillHeal::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();
	if (!IsVisible())
		return 0;

	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);

	return 1;
}
