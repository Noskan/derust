#include "core/pch.h"
#include "skills/TMSkillThunderBolt.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "skills/TMSkillPoison.h"
#include "entities/TMShade.h"
#include "core/TMUtil.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillThunderBolt::TMSkillThunderBolt(TMVector3 vecPosition, int nType)
	: TMEffect()
{
	m_nType = nType;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLifeTime = 2000;

	uint32_t cols[3]{};
	tmclient_vfx13_resolve_thunder_bolt_colors(m_nType, cols);

	const TMVector3 boltPos(m_vecPosition.x, m_vecPosition.y - 1.0f, m_vecPosition.z);

	auto pThunder = new TMEffectBillBoard(45, m_dwLifeTime, 0.55f, 10.0f, 1.55f, 0.0f, 6, 80);
	if (pThunder)
	{
		pThunder->m_vecStartPos = pThunder->m_vecPosition = boltPos;
		pThunder->m_nFade = 0;
		pThunder->m_bStickGround = 1;
		pThunder->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pThunder->SetColor(cols[0]);
		g_pCurrentScene->m_pEffectContainer->AddChild(pThunder);
	}

	auto pThunder2 = new TMEffectBillBoard(45, m_dwLifeTime, 0.55f, 10.0f, 0.55f, 0.0f, 6, 80);
	if (pThunder2)
	{
		pThunder2->m_vecStartPos = pThunder2->m_vecPosition = boltPos;
		pThunder2->m_nFade = 0;
		pThunder2->m_bStickGround = 1;
		pThunder2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pThunder2->SetColor(cols[1]);
		g_pCurrentScene->m_pEffectContainer->AddChild(pThunder2);
	}

	auto pPoison = new TMSkillPoison(m_vecPosition, cols[0], 10, 1, 0);
	if (pPoison)
		g_pCurrentScene->m_pEffectContainer->AddChild(pPoison);

	auto pLightMap = new TMShade(4, 7, 1.0f);
	if (pLightMap)
	{
		pLightMap->SetColor(cols[2]);
		pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pLightMap->SetPosition(TMVector2(m_vecPosition.x, m_vecPosition.z));
		pLightMap->m_dwLifeTime = m_dwLifeTime;
		g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
	}

	GetSoundAndPlay(152, 0, 0);
}

TMSkillThunderBolt::~TMSkillThunderBolt()
{
}

int TMSkillThunderBolt::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();
	if (!IsVisible())
		return 0;

	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);

	return 1;
}
