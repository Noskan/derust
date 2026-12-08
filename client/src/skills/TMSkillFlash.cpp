#include "core/pch.h"
#include "skills/TMSkillFlash.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/TMEffectBillBoard2.h"
#include "entities/TMShade.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillFlash::TMSkillFlash(TMVector3 vecPosition, int nType)
	: TMEffect()
{
	m_nType = nType;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();

	for (int i = 0; i < 4; ++i)
	{
		float offsetXz[2]{};
		tmclient_vfx13_get_quad_pillar_offset(i, offsetXz);

		auto pBill = new TMEffectBillBoard(58, 400 * i + 1500, 0.60f, 0.80f, 0.60f, 0.0f, 1, 80);
		if (pBill)
		{
			pBill->m_vecPosition = TMVector3{ offsetXz[0] + m_vecPosition.x, m_vecPosition.y, offsetXz[1] + m_vecPosition.z };
			pBill->m_fScaleVelY = (float)i * 0.001f + 0.002f;
			pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
			pBill->m_bStickGround = 1;
			pBill->SetColor(0xFFFFFF9Cu);

			g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
		}
	}

	auto pEffect2 = new TMEffectBillBoard2(93, 2000u, 0.009f, 0.009f, 0.009f, 0.002f, 0);
	if (pEffect2)
	{
		pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pEffect2->m_vecPosition = m_vecPosition;
		pEffect2->m_vecPosition.y += 0.1f;

		g_pCurrentScene->m_pEffectContainer->AddChild(pEffect2);
	}

	auto pEffect20 = new TMEffectBillBoard2(2, 2000u, 2.0f, 2.0f, 2.0f, 0.002f, 0);
	if (pEffect20)
	{
		pEffect20->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pEffect20->m_vecPosition = m_vecPosition;
		pEffect20->m_bSlope = 1;
		pEffect20->m_vecPosition.y += 0.30f;
		pEffect20->SetColor(0xFFAAAAAA);

		g_pCurrentScene->m_pEffectContainer->AddChild(pEffect20);
	}

	auto pLightMap = new TMShade(4, 7, 1.0f);
	if (pLightMap)
	{
		pLightMap->SetColor(0x55555555);
		pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pLightMap->SetPosition(TMVector2{ m_vecPosition.x, m_vecPosition.z });
		pLightMap->m_dwLifeTime = 3000;

		g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
	}

	m_dwLifeTime = 1000;

	if (g_pSoundManager && g_pSoundManager->GetSoundData(159))
		g_pSoundManager->GetSoundData(159)->Play();
}

TMSkillFlash::~TMSkillFlash()
{
}

int TMSkillFlash::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();

	if (!IsVisible())
		return 0;

	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);

	return 1;
}
