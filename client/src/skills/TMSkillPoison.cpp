#include "core/pch.h"
#include "skills/TMSkillPoison.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMUtil.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillPoison::TMSkillPoison(TMVector3 vecPosition, unsigned int dwColor, int nCount, int bSound, int nType)
	: TMEffect()
{
	m_nType = 0;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLifeTime = 3000;

	if (!g_bHideEffect)
	{
		for (int i = 0; i < nCount; ++i)
		{
			const float s = tmclient_vfx13_resolve_poison_scale(nType, rand() % 5);
			auto mpBill = new TMEffectBillBoard(0, 400 * i + 1500, s, s, s, 0.001f, 1, 80);
			if (mpBill)
			{
				const float iZ = ((float)(rand() % 10 - 5) * 0.1f) + m_vecPosition.z;
				const float iY = m_vecPosition.y;
				const int nRand = rand();
				mpBill->m_vecPosition = TMVector3(((float)(nRand % 10 - 5) * 0.1f) + m_vecPosition.x, iY, iZ);
				mpBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
				mpBill->m_bStickGround = 1;
				mpBill->SetColor(dwColor);
				g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
			}
		}
	}

	if (bSound)
		GetSoundAndPlay(156, 0, 0);
}

TMSkillPoison::~TMSkillPoison()
{
}

int TMSkillPoison::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();
	if (!IsVisible())
		return 0;

	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);

	return 1;
}
