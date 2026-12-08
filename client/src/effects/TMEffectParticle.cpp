#include "core/pch.h"
#include "effects/TMEffectParticle.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectParticle::TMEffectParticle(TMVector3 vecPosition, int nType, int nCount, float fSize, unsigned int dwColor, int bRand, int nTextureIndex, float fRadius, int bBright, TMVector3 vecDir, unsigned int dwLifeTime)
{
	m_dwLifeTime = dwLifeTime;
	m_fAngle = 0.0f;
	m_vecPosition = vecPosition;
	m_nType = nType;
	m_dwStartTime = g_pTimerManager->GetServerTime();

	for (int i = 0; i < nCount; ++i)
	{
		unsigned int dwTime = 300u * static_cast<unsigned int>(i) + 2000u;
		if (m_nType == 4)
			dwTime = 300u * static_cast<unsigned int>(i) + 1000u;

		auto pParticle = new TMEffectBillBoard(
			nTextureIndex,
			dwTime,
			((float)(i % 2) * fSize) + 0.1f,
			((float)(i % 2) * fSize) + 0.1f,
			((float)(i % 2) * fSize) + 0.1f,
			0.0f,
			1,
			80);

		if (pParticle)
		{
			pParticle->m_fParticleH = ((float)(i % 3) * 0.050000001f) + 0.1f;
			pParticle->m_efAlphaType = static_cast<EEFFECT_ALPHATYPE>(bBright == 1);

			switch (m_nType)
			{
			case 0:
			case 1:
				pParticle->m_nParticleType = nType + i % 2 + 1;
				break;
			case 2:
				pParticle->m_nParticleType = 1;
				pParticle->m_fParticleV = -3.0f;
				break;
			case 3:
				pParticle->m_nParticleType = 1;
				pParticle->m_fParticleV = 3.0f;
				break;
			case 4:
				pParticle->m_nParticleType = 2;
				pParticle->m_fParticleV = 5.0f;
				break;
			case 5:
			{
				pParticle->m_nFade = 4;
				pParticle->m_nParticleType = 13;
				const float yawRad = static_cast<float>(rand() % 300 + 700) * 0.001f;
				const float rollRad = ((static_cast<float>(rand() % 365) / 365.0f) * 3.1415927f) * 2.0f;
				const float axisArr[3]{ vecDir.x, vecDir.y, vecDir.z };
				float dirOut[3]{};
				tmclient_vfx13_eval_particle_cone_dir(axisArr, yawRad, rollRad, dirOut);
				pParticle->m_vecDir = TMVector3{ dirOut[0], dirOut[1], dirOut[2] };
				pParticle->m_fVel = static_cast<float>(rand() % 1000) * 0.001f;
				pParticle->m_dwLifeTime = dwLifeTime;
			}
			break;
			}

			pParticle->m_vecStartPos = TMVector3{
				(((float)(rand() % 5 - 3) * 0.30000001f) * fRadius) + vecPosition.x,
				((float)(rand() % 5 - 3) * 0.1f) + vecPosition.y,
				(((float)(rand() % 5 - 3) * 0.30000001f) * fRadius) + vecPosition.z
			};

			pParticle->m_vecPosition = pParticle->m_vecStartPos;

			if (m_nType == 5)
			{
				pParticle->m_vecStartPos = TMVector3{ vecPosition.x, vecPosition.y, vecPosition.z };
				pParticle->m_vecPosition = pParticle->m_vecStartPos;
			}

			if (bRand)
				pParticle->SetColor(tmclient_vfx13_resolve_particle_palette(static_cast<uint32_t>(rand())));
			else
				pParticle->SetColor(dwColor);

			g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);
		}
	}
}

TMEffectParticle::~TMEffectParticle()
{
}

int TMEffectParticle::Render()
{
	return 1;
}

int TMEffectParticle::IsVisible()
{
	m_fRadius = 5.0f;
	return TMEffect::IsVisible();
}

int TMEffectParticle::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();
	IsVisible();
	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
		g_pObjectManager->DeleteObject(this);
	return 1;
}
