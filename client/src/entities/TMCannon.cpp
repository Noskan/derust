#include "core/pch.h"
#include "entities/TMCannon.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMUtil.h"
#include "entities/TMShade.h"

TMCannon::TMCannon()
    : TMItem(),
    m_vecBasePosition{}
{
    m_dwLastFireTime = 0;
    m_fCannonHeight = 1.9f;
    m_fCannonLen = 1.0f;
    m_cAutoFire = 0;
    m_cFire = 0;
}

TMCannon::~TMCannon()
{
}

int TMCannon::FrameMove(unsigned int dwServerTime)
{
    if (!TMItem::FrameMove(dwServerTime))
        return 0;

    IsVisible();
    if (g_pTimerManager)
        dwServerTime = g_pTimerManager->GetServerTime();

    TmCannonStepInput stepIn{};
    stepIn.server_time_ms = dwServerTime;
    stepIn.last_fire_time_ms = m_dwLastFireTime;
    stepIn.obj_type = m_dwObjType;
    stepIn.base_pos_xy[0] = m_vecBasePosition.x;
    stepIn.base_pos_xy[1] = m_vecBasePosition.y;
    stepIn.cur_pos_xy[0] = m_vecPosition.x;
    stepIn.cur_pos_xy[1] = m_vecPosition.y;
    stepIn.sin_f = m_fSinF;
    stepIn.cos_f = m_fCosF;
    stepIn.fire_flag = static_cast<uint8_t>(m_cFire);
    stepIn.auto_fire = static_cast<uint8_t>(m_cAutoFire);
    stepIn.castle_war2 = static_cast<uint8_t>(g_bCastleWar2 != 0 ? 1 : 0);

    TmCannonStepOutput stepOut{};
    tmclient_entities_step_cannon_recoil(&stepIn, &stepOut);

    m_vecPosition.x = stepOut.pos_xy[0];
    m_vecPosition.y = stepOut.pos_xy[1];
    m_fCannonHeight = stepOut.cannon_height;
    m_fCannonLen = stepOut.cannon_len;

    if (stepOut.should_fire && g_pCurrentScene && g_pCurrentScene->m_pEffectContainer)
    {
        const TMVector3 muzzlePos{
            stepOut.pos_xy[0] + stepOut.muzzle_offset_xyz[0],
            m_fHeight + stepOut.muzzle_offset_xyz[1],
            stepOut.pos_xy[1] + stepOut.muzzle_offset_xyz[2]
        };

        auto pBill = new TMEffectBillBoard(56, 100, 1.0f, 1.0f, 1.0f, 0.0f, 1, 80);
        if (pBill)
        {
            pBill->m_vecPosition = muzzlePos;
            pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pBill->SetColor(0xFFFFEE55);
            g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
        }

        if (m_bVisible == 1 && g_pApp && g_pApp->m_nSound > 0)
            GetSoundAndPlay(307, 0, 0);

        auto pLightMap = new TMShade(4, 7, 1.0f);
        if (pLightMap)
        {
            pLightMap->SetColor(0x33443300);
            pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pLightMap->SetPosition(m_vecPosition);
            pLightMap->m_dwLifeTime = 1000;
            g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
        }

        if (!g_bHideEffect)
        {
            for (int i = 0; i < 4; ++i)
            {
                int nRand = rand() % 5;
                const float fSize = (static_cast<float>(nRand) * 0.3f) + 0.2f;
                auto pBill1 = new TMEffectBillBoard(0, 2000 - 400 * i, fSize, fSize, fSize, 0.001f, 1, 80);
                if (pBill1)
                {
                    pBill1->m_vecPosition = {
                        muzzlePos.x + (static_cast<float>(nRand) * 0.1f),
                        muzzlePos.y + (static_cast<float>(nRand) * 0.0099999998f),
                        muzzlePos.z + (static_cast<float>(nRand) * 0.1f)
                    };
                    pBill1->m_vecStartPos = pBill1->m_vecPosition;
                    pBill1->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pBill1->m_fParticleV = 0.0099999998f;
                    pBill1->m_fParticleH = 1.1f;
                    pBill1->m_nParticleType = 11;
                    pBill1->SetColor(0xFFFFEE55);
                    g_pCurrentScene->m_pEffectContainer->AddChild(pBill1);
                }

                if (i == 3)
                {
                    auto pBill2 = new TMEffectBillBoard(59, 2000 - 400 * i, fSize, fSize, fSize, 0.001f, 1, 80);
                    if (pBill2)
                    {
                        pBill2->m_vecPosition = {
                            muzzlePos.x - 0.0099999998f,
                            muzzlePos.y + (static_cast<float>(nRand) * 0.0099999998f),
                            muzzlePos.z - 0.0099999998f
                        };
                        pBill2->m_vecStartPos = pBill2->m_vecPosition;
                        pBill2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
                        pBill2->m_fParticleV = 0.0099999998f;
                        pBill2->m_fParticleH = 1.1f;
                        pBill2->m_nParticleType = 11;
                        if (g_pDevice->m_bSavage == 1 || g_pDevice->m_bIntel == 1)
                            pBill2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                        pBill2->SetColor(0xFFFFFFFF);
                        g_pCurrentScene->m_pEffectContainer->AddChild(pBill2);
                    }
                }
            }
        }
        m_dwLastFireTime = dwServerTime;
    }
    if (stepOut.clear_fire_flag)
        m_cFire = 0;
    return 1;
}

void TMCannon::SetAngle(float fYaw, float fPitch, float fRoll)
{
    TMObject::SetAngle(fYaw, fPitch, fRoll);
    m_fSinF = sinf(m_fAngle - D3DXToRadian(90));
    m_fCosF = cosf(m_fAngle - D3DXToRadian(90));
}

void TMCannon::SetPosition(float fX, float fY, float fZ)
{
    TmCannonStepInput stepIn{};
    stepIn.obj_type = m_dwObjType;
    TmCannonStepOutput stepOut{};
    tmclient_entities_step_cannon_recoil(&stepIn, &stepOut);
    m_fCannonHeight = stepOut.cannon_height;
    m_fCannonLen = stepOut.cannon_len;

    TMObject::SetPosition(fX, fY, fZ);
    m_vecBasePosition.x = fX;
    m_vecBasePosition.y = fZ;
}
