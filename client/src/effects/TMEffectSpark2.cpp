#include "core/pch.h"
#include "scene/TMObject.h"
#include "effects/TMEffectBillBoard3.h"
#include "effects/TMEffectSpark2.h"
#include "render/TMSkinMesh.h"
#include "core/TMGlobal.h"
#include "render/CFrame.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectSpark2::TMEffectSpark2(TMObject* pTarget, unsigned int dwID, float fEffectStart, float fEffectLength, unsigned int dwColor, unsigned int dwColor2, float fWidth)
	: TMEffect(),
	m_pSpark{}
{
	m_dwCreateTime = g_pTimerManager->GetServerTime();
	m_pOwner = pTarget;
	m_dwSparkID = dwID;
	m_fEffectLength = fEffectLength;
	m_fRange = 1.0f;
	m_fWidth = fWidth;
	m_dwLifeTime = 900;
	m_dwColor = dwColor;
	m_dwColor2 = dwColor2;

	m_vecStartPos = TMVector3{ 0.0f, 0.0f, -fEffectStart };
	m_vecEndPos = TMVector3{ 0.0f, 0.0f, fEffectLength };

    for (int i = 0; i < 5; ++i)
    {
        m_pSpark[i] = new TMEffectBillBoard3(
            m_vecStartPos,
            m_vecEndPos,
            128,
            m_dwColor,
            1000,
            0.80000001f * m_fWidth,
            0.80000001f * m_fWidth);

        if (m_pSpark[i])
        {
            m_pSpark[i]->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            m_pSpark[i]->m_nFade = 1;
            g_pCurrentScene->m_pEffectContainer->AddChild(m_pSpark[i]);
        }
    }
}

TMEffectSpark2::~TMEffectSpark2()
{
}

int TMEffectSpark2::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    IsVisible();

    if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwCreateTime, m_dwLifeTime) != 0)
    {
        m_bVisible = 0;
        g_pObjectManager->DeleteObject(this);
    }
    else if (m_pOwner != nullptr && m_pOwner->m_pSkinMesh != nullptr && m_pOwner->m_pSkinMesh->m_pRoot != nullptr)
    {
        CFrame* pFrame = m_pOwner->m_pSkinMesh->m_pRoot->FindFrame(m_dwSparkID);
        if (pFrame != nullptr)
        {
            int32_t jitter[15]{};
            for (int i = 0; i < 4; ++i)
            {
                jitter[i * 3 + 0] = rand() % 9;
                jitter[i * 3 + 1] = rand() % 9;
                jitter[i * 3 + 2] = rand() % 9;
            }

            const float localStart[3]{ m_vecStartPos.x, m_vecStartPos.y, m_vecStartPos.z };
            const float localEnd[3]{ m_vecEndPos.x, m_vecEndPos.y, m_vecEndPos.z };
            const auto* matPtr = reinterpret_cast<const float*>(&pFrame->m_matCombined);

            TmVfx13SparkChainOutput chain{};
            tmclient_vfx13_step_spark2_bone_chain(localStart, localEnd, matPtr, m_fRange, jitter, &chain);

            for (int i = 0; i < 5; ++i)
            {
                if (m_pSpark[i])
                {
                    const TMVector3 sPos{ chain.seg_start[i][0], chain.seg_start[i][1], chain.seg_start[i][2] };
                    const TMVector3 ePos{ chain.seg_end[i][0], chain.seg_end[i][1], chain.seg_end[i][2] };
                    m_pSpark[i]->SetPosition(sPos, ePos);
                }
            }
        }
    }

	return 1;
}
