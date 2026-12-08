#include "core/pch.h"
#include "entities/TMShade.h"
#include "scene/TMObject.h"
#include "effects/TMEffectBillBoard3.h"
#include "effects/TMEffectSpark.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectSpark::TMEffectSpark(TMVector3 vecStart, TMObject* pTarget, TMVector3 vecEnd, unsigned int dwColor, unsigned int dwColor2, unsigned int dwLifeTime, float fWidth, int nSparkCount, float fProgress) :
	TMEffect(),
	m_pSpark{},
	m_pShade{},
	m_vecStartPos{ vecStart },
	m_vecEndPos{ vecEnd }
{
	m_dwCreateTime = g_pTimerManager->GetServerTime();
	m_pOwner = pTarget;
	m_fRange = 1.0f;
	m_fWidth = fWidth;
	m_dwColor = dwColor;
	m_dwColor2 = dwColor2;
	m_nSparkCount = tmclient_vfx13_clamp_spark_count(nSparkCount);

	m_vecPosition = vecStart;

	if (m_pOwner)
		m_vecEndPos = TMVector3{ m_pOwner->m_vecPosition.x, m_pOwner->m_fHeight + 1.0f, m_pOwner->m_vecPosition.y };

	m_dwLifeTime = tmclient_vfx13_safe_spark_lifetime(dwLifeTime);

	TMVector3 vecTemp1{ m_vecStartPos };
	TMVector3 vecTemp2
	{
		((1.0f - fProgress) * m_vecStartPos.x) + (m_vecEndPos.x * fProgress),
		((1.0f - fProgress) * m_vecStartPos.y) + (m_vecEndPos.y * fProgress),
		((1.0f - fProgress) * m_vecStartPos.z) + (m_vecEndPos.z * fProgress)
	};

	for (int i = 0; i < m_nSparkCount; ++i)
	{
		m_pSpark[i] = new TMEffectBillBoard3(vecTemp1, vecTemp2, 128, m_dwColor, dwLifeTime, 0.80000001f * m_fWidth, 0.80000001f * m_fWidth);

		if (m_pSpark[i])
		{
			m_pSpark[i]->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
			m_pSpark[i]->m_vertex2[0].tv = 1;

			vecTemp1 = vecTemp2;
			const float fStepProgress = static_cast<float>(i + 1) / static_cast<float>(m_nSparkCount);

			vecTemp2 = TMVector3{
				((1.0f - fStepProgress) * m_vecStartPos.x) + (m_vecEndPos.x * fStepProgress),
				((1.0f - fStepProgress) * m_vecStartPos.y) + (m_vecEndPos.y * fStepProgress),
				((1.0f - fStepProgress) * m_vecStartPos.z) + (m_vecEndPos.z * fStepProgress)
			};

			g_pCurrentScene->m_pEffectContainer->AddChild(m_pSpark[i]);

			if (pTarget)
			{
				m_pShade[i] = new TMShade(3, 7, 1.0f);

				if (m_pShade[i])
				{
					m_pShade[i]->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
					m_pShade[i]->SetColor(m_dwColor2);
					m_pShade[i]->SetPosition(TMVector2{ vecTemp1.x, vecTemp1.z });
					m_pShade[i]->m_dwLifeTime = dwLifeTime;

					g_pCurrentScene->m_pEffectContainer->AddChild(m_pShade[i]);
				}
			}
		}
	}

	if (pTarget && g_pSoundManager)
	{
		auto pSoundData = g_pSoundManager->GetSoundData(178);
		if (pSoundData && !pSoundData->IsSoundPlaying())
			pSoundData->Play(0, 0);
	}
}

TMEffectSpark::~TMEffectSpark()
{
}

int TMEffectSpark::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();
	IsVisible();

	if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwCreateTime, m_dwLifeTime) != 0)
	{
		m_bVisible = 0;
		g_pObjectManager->DeleteObject(this);
	}
	else
	{
		if (m_pOwner)
			m_vecEndPos = TMVector3{ m_pOwner->m_vecPosition.x, m_pOwner->m_fHeight + 1.0f, m_pOwner->m_vecPosition.y };

		const int safeCount = tmclient_vfx13_clamp_spark_count(m_nSparkCount);
		int32_t jitter[15]{};
		for (int i = 0; i < safeCount - 1; ++i)
		{
			jitter[i * 3 + 0] = rand() % 9;
			jitter[i * 3 + 1] = rand() % 9;
			jitter[i * 3 + 2] = rand() % 9;
		}

		const float startArr[3]{ m_vecStartPos.x, m_vecStartPos.y, m_vecStartPos.z };
		const float endArr[3]{ m_vecEndPos.x, m_vecEndPos.y, m_vecEndPos.z };
		TmVfx13SparkChainOutput chain{};
		tmclient_vfx13_step_spark_chain(startArr, endArr, safeCount, m_fRange, jitter, &chain);

		for (int i = 0; i < chain.count; ++i)
		{
			if (m_pSpark[i])
			{
				const TMVector3 sPos{ chain.seg_start[i][0], chain.seg_start[i][1], chain.seg_start[i][2] };
				const TMVector3 ePos{ chain.seg_end[i][0], chain.seg_end[i][1], chain.seg_end[i][2] };
				m_pSpark[i]->SetPosition(sPos, ePos);

				if (m_pOwner && m_pShade[i])
					m_pShade[i]->SetPosition(TMVector2{ chain.shade_xz[i][0], chain.shade_xz[i][1] });
			}
		}
	}
	return 1;
}

int TMEffectSpark::SetLifeTime(unsigned int dwLifeTime)
{
	m_dwLifeTime = dwLifeTime;
	const int safeCount = tmclient_vfx13_clamp_spark_count(m_nSparkCount);
	for (int i = 0; i < safeCount; ++i)
	{
		if (m_pSpark[i])
			m_pSpark[i]->m_dwCreateTime = dwLifeTime;
	}
	return 1;
}
