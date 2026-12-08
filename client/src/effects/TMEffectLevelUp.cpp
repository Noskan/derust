#include "core/pch.h"
#include "effects/TMEffectLevelUp.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/TMEffectBillBoard2.h"
#include "entities/TMShade.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectLevelUp::TMEffectLevelUp(TMVector3 vecPosition, int nType)
	: TMEffect()
{
	m_nType = nType;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();

	TmVfx13LevelUpConfig cfg{};
	tmclient_vfx13_resolve_levelup(nType, &cfg);

	if (!g_bHideEffect)
	{
		if (cfg.spawn_burst != 0)
		{
			const float fSize = 0.1f;
			for (int i = 0; i < 8; ++i)
			{
				auto pParticle = new TMEffectBillBoard(56,
					300 * i + 2000,
					((float)(i % 2) * fSize) + 0.1f,
					((float)(i % 2) * fSize) + 0.1f,
					((float)(i % 2) * fSize) + 0.1f,
					0.0f,
					1,
					80);

				if (pParticle)
				{
					pParticle->m_fParticleH = 0.5f;
					pParticle->m_fParticleV = 1.5f;
					pParticle->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
					pParticle->m_nParticleType = 3;

					const float iZ = ((float)(rand() % 5 - 3) * 0.2f) + vecPosition.z;
					const float iY = vecPosition.y + 0.3f;
					pParticle->m_vecStartPos = TMVector3(((float)(rand() % 5 - 3) * 0.2f) + vecPosition.x, iY, iZ);
					pParticle->m_vecPosition = pParticle->m_vecStartPos;
					pParticle->SetColor(cfg.burst_color);

					g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);
				}
			}
		}

		for (int j = 0; j < 4; ++j)
		{
			float offsetXz[2]{};
			tmclient_vfx13_get_quad_pillar_offset(j, offsetXz);

			auto pBill = new TMEffectBillBoard(cfg.pillar_tex,
				400 * j + 1500,
				0.8f,
				0.8f,
				0.8f,
				0.0f,
				1,
				80);

			if (pBill)
			{
				pBill->m_vecPosition = TMVector3(offsetXz[0] + m_vecPosition.x,
					m_vecPosition.y - 1.0f,
					offsetXz[1] + m_vecPosition.z);

				pBill->m_fScaleVelY = ((float)j * 0.001f) + 0.002f;
				pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
				pBill->m_bStickGround = 1;
				pBill->SetColor(cfg.primary_color);
				g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
			}
		}
	}

	auto pEffect2 = new TMEffectBillBoard2(cfg.ring_tex,
		2000,
		0.0099999998f,
		0.0099999998f,
		0.0099999998f,
		0.0020000001f,
		0);
	if (pEffect2)
	{
		pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pEffect2->m_vecPosition = m_vecPosition;
		pEffect2->m_vecPosition.y = pEffect2->m_vecPosition.y + 0.1f;
		pEffect2->SetColor(cfg.primary_color);
		g_pCurrentScene->m_pEffectContainer->AddChild(pEffect2);
	}

	auto pEffect20 = new TMEffectBillBoard2(2, 2000, 2.0f, 2.0f, 2.0f, 0.0f, 0);
	if (pEffect20)
	{
		pEffect20->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pEffect20->m_vecPosition = m_vecPosition;
		pEffect20->m_bSlope = 1;
		pEffect20->m_vecPosition.y = pEffect20->m_vecPosition.y + 0.30000001f;
		pEffect20->SetColor(0xFF555555);
		g_pCurrentScene->m_pEffectContainer->AddChild(pEffect20);
	}

	auto pLightMap = new TMShade(4, 7, 1.0f);
	if (pLightMap)
	{
		pLightMap->SetColor(cfg.shade_color);
		pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		pLightMap->SetPosition(TMVector2(m_vecPosition.x, m_vecPosition.z));
		pLightMap->m_dwLifeTime = 3000;
		g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
	}

	m_dwLifeTime = 1000;
}

TMEffectLevelUp::~TMEffectLevelUp()
{
}

int TMEffectLevelUp::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();

	IsVisible();
	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);

	return 1;
}
