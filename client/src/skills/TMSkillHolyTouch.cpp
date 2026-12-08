#include "core/pch.h"
#include "skills/TMSkillHolyTouch.h"
#include "core/TMGlobal.h"
#include "entities/TMShade.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/TMEffectBillBoard2.h"
#include "effects/TMEffectParticle.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillHolyTouch::TMSkillHolyTouch(TMVector3 vecPosition, int nType)
	:TMEffect()
{
	m_nType = nType;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_fAngle = 0.0f;

	TmVfx13HolyTouchConfig cfg{};
	tmclient_vfx13_resolve_holy_touch(nType, &cfg);

	if (cfg.spawn_pillars != 0)
	{
		for (int i = 0; i < 4; ++i)
		{
			float offsetXz[2]{};
			tmclient_vfx13_get_quad_pillar_offset(i, offsetXz);

			auto pBill = new TMEffectBillBoard(54, 400 * i + 1500, 0.80000001f, 0.80000001f, 0.80000001f, 0.0f, 1, 80);
			if (pBill)
			{
				pBill->m_vecPosition = { offsetXz[0] + m_vecPosition.x, m_vecPosition.y - 1.0f, offsetXz[1] + m_vecPosition.z };
				pBill->m_fScaleVelY = static_cast<float>(i) * 0.001f + 0.002f;
				pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
				pBill->m_bStickGround = 1;
				g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
			}
		}

		auto pEffect2 = new TMEffectBillBoard(55, 2000u, 0.0099999998f, 0.0099999998f, 0.0099999998f, 0.003f, 0);
		if (pEffect2)
		{
			pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
			pEffect2->m_vecPosition = m_vecPosition;
			pEffect2->m_vecPosition.y += 0.1f;
			g_pCurrentScene->m_pEffectContainer->AddChild(pEffect2);
		}
	}

	auto pEffect20 = new TMEffectBillBoard2(2, 2000u, 2.0f, 2.0f, 2.0f, 0.0020000001f, 0);
	if (pEffect20)
	{
		pEffect20->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pEffect20->m_vecPosition = m_vecPosition;
		pEffect20->m_bSlope = 1;
		pEffect20->m_vecPosition.y += 0.30f;
		pEffect20->SetColor(cfg.ring_color);
		g_pCurrentScene->m_pEffectContainer->AddChild(pEffect20);
	}

	auto pLightMap = new TMShade(4, 7, 1.0f);
	if (pLightMap)
	{
		pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });
		pLightMap->m_dwLifeTime = 3000;
		pLightMap->SetColor(cfg.shade_color);
		g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
	}

	if (cfg.spawn_particles != 0)
	{
		auto pParticle = new TMEffectParticle(vecPosition, 0, 10, 0.05f, 0xFFFFFFFF, 0, 56, 1.0f, 1, {}, 1000u);
		if (pParticle)
			g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);
	}

	m_dwLifeTime = 1000;

	if (g_pSoundManager && g_pSoundManager->GetSoundData(cfg.sound_index))
		g_pSoundManager->GetSoundData(cfg.sound_index)->Play(0, 0);
}

TMSkillHolyTouch::~TMSkillHolyTouch()
{
}

int TMSkillHolyTouch::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();

	if (!IsVisible())
		return 0;

	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);

	return 1;
}
