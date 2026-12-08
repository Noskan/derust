#include "core/pch.h"
#include "ui/SControl.h"
#include "entities/TMItem.h"
#include "scene/TMScene.h"
#include "skills/TMSkillMagicShield.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/TMEffectBillBoard2.h"
#include "effects/TMEffectCharge.h"
#include "effects/TMEffectMesh.h"
#include "effects/TMEffectMeshRotate.h"
#include "effects/TMEffectSkinMesh.h"
#include "entities/TMButterFly.h"
#include "entities/TMShade.h"
#include "entities/TMHuman.h"
#include "core/TMGlobal.h"
#include "ui/SControlContainer.h"
#include "effects/TMEffectSWSwing.h"
#include "scene/ObjectManager.h"
#include "render/TMCamera.h"
#include "render/TMMesh.h"
#include "world/TMGround.h"
#include "scene/TMFieldScene.h"
#include "scene/tmclient_scene_ffi.h"
#include <vector>
#include "effects/TMEffectParticle.h"
#include "core/TMLog.h"
#include "core/TMUtil.h"
#include "world/TMSky.h"
#include "scene/TMObjectContainer.h"
#include "render/TMLight.h"
#include "skills/TMSkillExplosion2.h"
#include "ui/SGrid.h"
#include "effects/TMEffectStart.h"
#include "skills/TMSkillTownPortal.h"
#include "effects/TMFireEffect.h"
#include "effects/TMEffectSpark.h"
#include "effects/TMEffectLevelUp.h"
#include "common/ItemEffect.h"
#include "render/TMFont3.h"
#include "skills/TMSkillJudgement.h"
#include "skills/TMSkillSlowSlash.h"
#include "skills/TMSkillHaste.h"
#include "skills/TMSkillSpeedUp.h"
#include "skills/TMSkillDoubleSwing.h"
#include "skills/TMSkillFreezeBlade.h"
#include "skills/TMSkillBash.h"
#include "skills/TMSkillMagicArrow.h"
#include "skills/TMSkillCure.h"
#include "skills/TMSkillHeal.h"
#include "skills/TMSkillFire.h"
#include "skills/TMSkillIceSpear.h"
#include "skills/TMSkillPoison.h"
#include "skills/TMSkillSpChange.h"
#include "entities/TMArrow.h"
#include "skills/TMSkillThunderBolt.h"
#include "effects/TMEffectDust.h"
#include "effects/TMEffectFirework.h"

/// @file TMHuman_Combat.cpp
/// @brief Movimentacao, calculo de rota (GetRoute), ataques, dano recebido (Punched) e affects locais.

void TMHuman::MoveTo(TMVector2 vecPos)
{
    if (!m_dwDelayDel && (vecPos.x != m_vecPosition.x || vecPos.y != m_vecPosition.y))
    {
        TMVector2 dPosition = vecPos - m_vecPosition;
        m_vecMoveToPos = vecPos;

        m_fWantAngle = (float)atan2f(dPosition.x, dPosition.y) + D3DXToRadian(90);

        if (m_fAngle < 0.0f)
            m_fAngle = m_fAngle + D3DXToRadian(360);
        else if (m_fAngle > D3DXToRadian(360))
            m_fAngle = m_fAngle - D3DXToRadian(360);

        m_fMoveToAngle = m_fAngle;
        if ((float)(m_fWantAngle - m_fMoveToAngle) < 0.0f && (float)(m_fWantAngle - m_fMoveToAngle) < -D3DXToRadian(180))
            m_fWantAngle = m_fWantAngle + D3DXToRadian(360);
        else if ((float)(m_fWantAngle - m_fMoveToAngle) > 0.0f && (float)(m_fWantAngle - m_fMoveToAngle) > D3DXToRadian(180))
            m_fWantAngle = m_fWantAngle - D3DXToRadian(360);
              
        m_vecFromPos = m_vecPosition;
        m_vecDPosition = m_vecMoveToPos - m_vecPosition;
        float fDistance = m_vecDPosition.DistanceFrom(TMVector2(0.0f, 0.0f));
        m_dwMoveToTime = g_pTimerManager->GetServerTime();
    }
}

/// Move em direcao ao alvo e executa ataque ao atingir distancia valida.
void TMHuman::MoveAttack(TMHuman* pTarget)
{
    if (m_dwDelayDel)
        return;

    if (!pTarget)
        return;

    if ((pTarget->m_dwID < 0 || pTarget->m_dwID >= 1000) && pTarget->IsMerchant())
        return;

    auto pFocused = g_pCurrentScene->m_pMyHuman;
    if ((m_stScore.Merchant & 0xF) == 15 && m_cMantua > 0 && pFocused->m_cMantua > 0 && m_cMantua == pFocused->m_cMantua)
        return;

    if (m_cCantAttk)
        return;

    if (pTarget->m_nClass == 66 && pTarget->m_cShadow == 1 && !g_pCurrentScene->m_pMyHuman->m_JewelGlasses)
        return;

    if (IsInTown() == 1 || pTarget->IsInTown() == 1)
        return;

    if ((int)m_vecPosition.x >= 2362 && (int)m_vecPosition.x <= 2370 && (int)m_vecPosition.y >= 3927 && (int)m_vecPosition.y <= 3935)
        return;

    if (g_pCurrentScene->m_eSceneType != ESCENE_TYPE::ESCENE_FIELD)
        return;

    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    if (pScene->m_dwLastTeleport != 0 || pScene->m_dwLastTown != 0 || pScene->m_dwLastLogout != 0 || g_dwStartQuitGameTime != 0)
        return;

    if (!TMFieldScene::m_bPK && pTarget->m_cSummons == 1 && g_pObjectManager->m_usWarGuild == pTarget->m_usGuild && pTarget->m_usGuild && g_bCastleWar)
    {
        // TODO: check this later
        int isInPos = (int)m_vecPosition.x >> 7 <= 16 || (int)m_vecPosition.x >> 7 >= 20 || (int)m_vecPosition.y >> 7 <= 29;
        if (isInPos || (m_cMantua > 0 && pTarget->m_cMantua == m_cMantua))
            return;
    }

    if (!TMFieldScene::m_bPK)
    {
        if (!g_bCastleWar && ((int)m_vecPosition.x >> 7 <= 16 || (int)m_vecPosition.x >> 7 >= 20 || (int)m_vecPosition.y >> 7 <= 29))
        {
            if (pTarget->m_usGuild && g_pObjectManager->m_usWarGuild != pTarget->m_usGuild)
                return;

            if (pScene->m_cAutoAttack == 1)
            {
                if (g_pObjectManager->m_usWarGuild > 0 && g_pObjectManager->m_usWarGuild != pTarget->m_usGuild)
                {
                    if (pTarget->m_dwID > 0 && pTarget->m_dwID < 1000)
                        return;
                }
            }
        }
        else if (m_cMantua > 0 && pTarget->m_cMantua == m_cMantua)
        {
            return;
        }
    }

    unsigned dwServerTime = g_pTimerManager->GetServerTime();
    pScene->m_pTargetHuman = pTarget;

    int nSpecForce = 0;
    if (g_pObjectManager->m_stMobData.LearnedSkill[0] & 0x20000000)
    {
        nSpecForce = 1;
    }

    if (dwServerTime <= pScene->m_dwOldAttackTime + 1000)
        return;

    int nSX = (int)m_vecPosition.x;
    int nSY = (int)m_vecPosition.y;
    int nTX = (int)pTarget->m_vecPosition.x;
    int nTY = (int)pTarget->m_vecPosition.y;
    int nDistance = BASE_GetDistance(nSX, nSY, nTX, nTY);
    int nMobAttackRange = nSpecForce + BASE_GetMobAbility(&g_pObjectManager->m_stMobData, 27);

    BASE_GetHitPosition(nSX, nSY, &nTX, &nTY, (char*)pScene->m_HeightMapData, 8);
    if (pTarget->m_nClass == 56 && !pTarget->m_stLookInfo.FaceMesh)
    {
        nDistance -= 12;
        if (nDistance < 0)
            nDistance = 0;

        nTX = (int)pTarget->m_vecPosition.x;
        nTY = (int)pTarget->m_vecPosition.y;
    }

    auto pMobData = &g_pObjectManager->m_stMobData;
    static int nMotionIndex = 0;
    ++nMotionIndex;
    nMotionIndex %= 3;

    if (pTarget->m_cShadow == 1 && pTarget->m_nClass == 66 && !g_pCurrentScene->m_pMyHuman->m_JewelGlasses)
        return;

    if (nDistance <= nMobAttackRange && nTX == (int)pTarget->m_vecPosition.x && nTY == (int)pTarget->m_vecPosition.y)
    {
        MSG_Attack stAttack{};
        stAttack.Header.Type = MSG_Attack_One_Opcode;
        stAttack.Header.ID = m_dwID;
        stAttack.AttackerID = m_dwID;
        stAttack.PosX = (int)m_vecPosition.x;
        stAttack.PosY = (int)m_vecPosition.y;

        if (pScene->m_stMoveStop.NextX)
        {
            stAttack.PosX = pScene->m_stMoveStop.NextX;
            stAttack.PosY = pScene->m_stMoveStop.NextY;
        }

        stAttack.CurrentMp = -1;
        stAttack.SkillIndex = -1;
        stAttack.SkillParm = 0;
        stAttack.Motion = nMotionIndex + 4;

        if (BASE_GetItemAbility(&pMobData->Equip[6], 21) == 101)
            stAttack.SkillIndex = 151;
        else if (BASE_GetItemAbility(&pMobData->Equip[6], 21) == 102)
        {
            stAttack.SkillIndex = 152;
            if (g_pItemList[pMobData->Equip[6].sIndex].nIndexMesh == 871)
                stAttack.SkillParm = 0;
            else if (g_pItemList[pMobData->Equip[6].sIndex].nIndexMesh == 872)
                stAttack.SkillParm = 1;
        }
        else if (BASE_GetItemAbility(&pMobData->Equip[6], 21) == 103)
        {
            stAttack.SkillIndex = 153;
            switch (g_pItemList[pMobData->Equip[6].sIndex].nIndexMesh)
            {
            case 873:
                stAttack.SkillParm = 0;
                break;
            case 874:
                stAttack.SkillParm = 1;
                break;
            case 875:
                stAttack.SkillParm = 2;
                break;
            case 876:
                stAttack.SkillParm = 3;
                break;
            case 877:
                stAttack.SkillParm = 4;
                break;
            case 892:
                stAttack.SkillParm = 5;
                break;
            case 907:
                stAttack.SkillParm = 6;
                break;
            case 908:
                stAttack.SkillParm = 7;
                break;
            case 909:
                stAttack.SkillParm = 8;
                break;
            case 37:
                stAttack.SkillParm = 9;
                break;
            case 767:
                stAttack.SkillParm = 10;
                break;
            case 2814:
                stAttack.SkillParm = 11;
                break;
            }
        }
        else if (BASE_GetItemAbility(&pMobData->Equip[6], 21) == 104)
        {
            stAttack.SkillIndex = 104;
            if (g_pItemList[pMobData->Equip[6].sIndex].nIndexMesh == 878)
                stAttack.SkillParm = 0;
            else if (g_pItemList[pMobData->Equip[6].sIndex].nIndexMesh == 879)
                stAttack.SkillParm = 1;
        }

        stAttack.Dam[0].TargetID = pTarget->m_dwID;

        auto pHumanTarget = g_pObjectManager->GetHumanByID(stAttack.Dam[0].TargetID);
        if (pHumanTarget)
        {
            int nCritical = (unsigned char)g_pObjectManager->m_stMobData.Critical;
            stAttack.Dam[0].Damage = -2;
            stAttack.Progress = TMFieldScene::m_usProgress;

            BASE_GetDoubleCritical(&g_pObjectManager->m_stMobData, 0, &TMFieldScene::m_usProgress, &stAttack.DoubleCritical);

            stAttack.TargetX = (int)pHumanTarget->m_vecPosition.x;
            stAttack.TargetY = (int)pHumanTarget->m_vecPosition.y;

            int nSize = sizeof(MSG_Attack);
            if (pMobData->Class == 3 && pMobData->LearnedSkill[0] & 0x200000)
            {
                stAttack.Header.Type = MSG_Attack_Two_Opcode;
                nSize = sizeof(MSG_AttackTwo);
            }
            if (pMobData->Class == 3 && pMobData->LearnedSkill[0] & 0x40)
            {
                int nDX = (int)(pHumanTarget->m_vecPosition.x - pScene->m_pMyHuman->m_vecPosition.x);
                int nDY = (int)(pHumanTarget->m_vecPosition.y - pScene->m_pMyHuman->m_vecPosition.y);
                if (nDX > 0)
                    nDX = 1;
                else if (nDX < 0)
                    nDX = -1;
                if (nDY > 0)
                    nDY = 1;
                else if (nDY < 0)
                    nDY = -1;

                int TX = nDX + (int)pHumanTarget->m_vecPosition.x;
                int TY = nDY + (int)pHumanTarget->m_vecPosition.y;

                auto pNode = (TMHuman*)pScene->m_pHumanContainer->m_pDown;

                while (pNode->m_pNextLink != nullptr)
                {
                    if (pNode == pScene->m_pMyHuman || pNode == pHumanTarget || (int)pNode->m_vecPosition.x != TX || (int)pNode->m_vecPosition.y != TY)
                    {
                        pNode = (TMHuman*)pNode->m_pNextLink;
                        continue;
                    }

                    if (pNode->m_dwID > 0 && pNode->m_dwID < 1000)
                    {
                        if (!pNode->IsInPKZone() && pNode->m_bParty == 1)
                        {
                            pNode = (TMHuman*)pNode->m_pNextLink;
                            continue;
                        }
                        if (!TMFieldScene::m_bPK && g_pObjectManager->m_usWarGuild != pNode->m_usGuild && !g_bCastleWar)
                        {
                            pNode = (TMHuman*)pNode->m_pNextLink;
                            continue;
                        }
                        if (!TMFieldScene::m_bPK && pScene->m_pMyHuman->m_cMantua > 0 && pScene->m_pMyHuman->m_cMantua == pNode->m_cMantua && g_bCastleWar > 0)
                        {
                            pNode = (TMHuman*)pNode->m_pNextLink;
                            continue;
                        }
                        if (!TMFieldScene::m_bPK && g_bCastleWar > 0 && pScene->m_pMyHuman->m_cMantua == 3
                            && ((pNode->m_dwID > 0 && pNode->m_dwID < 1000) || pNode->m_cMantua > 0 && pNode->m_cMantua != 4))
                        {
                            pNode = (TMHuman*)pNode->m_pNextLink;
                            continue;
                        }
                        if (!TMFieldScene::m_bPK && g_bCastleWar > 0 && pNode->IsInCastleZone())
                        {
                            pNode = (TMHuman*)pNode->m_pNextLink;
                            continue;
                        }
                    }
                    else
                    {
                        if (!TMFieldScene::m_bPK && pNode->m_cSummons == 1 && (g_pObjectManager->m_usWarGuild != pNode->m_usGuild && pNode->m_usGuild)
                            || !pNode->m_usGuild)
                        {
                            pNode = (TMHuman*)pNode->m_pNextLink;
                            continue;
                        }
                    }

                    stAttack.Dam[1].TargetID = pNode->m_dwID;
                    stAttack.Dam[1].Damage = -2;
                    break;
                }

                if (pMobData->LearnedSkill[0] & 0x200000 || stAttack.Dam[1].Damage == -2)
                {
                    stAttack.Header.Type = MSG_Attack_Two_Opcode;
                    nSize = sizeof(MSG_AttackTwo);
                }
                else
                {
                    stAttack.Header.Type = MSG_Attack_One_Opcode;
                    nSize = sizeof(MSG_AttackOne);
                }
            }

            SendOneMessage((char*)&stAttack, nSize);

            MSG_Attack stAttackLocal{};
            memcpy((char*)&stAttackLocal, (char*)&stAttack, nSize);
            stAttackLocal.Header.ID = m_dwID;
            stAttackLocal.FlagLocal = 1;
            if (nSpecForce)
                stAttackLocal.DoubleCritical |= 4;

            stAttackLocal.Progress = stAttack.Progress;
            pScene->OnPacketEvent(stAttack.Header.Type, (char*)&stAttackLocal);
            pScene->m_dwOldAttackTime = dwServerTime;
            return;
        }
    }
    else if (pScene->m_cAutoAttack == 1 &&
        (m_eMotion == ECHAR_MOTION::ECMOTION_STAND01 || m_eMotion == ECHAR_MOTION::ECMOTION_STAND02) && !m_cCantMove &&
        (int)GetKeyState(16) >> 8 <= 0)
    {
        int nMoveSX = (int)m_vecPosition.x;
        int nMoveSY = (int)m_vecPosition.y;

        nTX = (int)pTarget->m_vecPosition.x;
        nTY = (int)pTarget->m_vecPosition.y;

        int nMoveDistance2 = BASE_GetDistance(nMoveSX, nMoveSY, nTX, nTY);
        int PlusX = 1;
        int PlusY = 1;
        if (nMoveSX > nTX)
            PlusX = -1;
        if (nMoveSY > nTY)
            PlusY = -1;

        int nBreak = 0;
        while (nMoveDistance2 > nMobAttackRange)
        {
            if (nBreak > 500)
                return;

            if (nMoveSX != nTX)
                nMoveSX += PlusX;

            if (nMoveSY != nTY)
                nMoveSY += PlusY;

            nMoveDistance2 = BASE_GetDistance(nMoveSX, nMoveSY, nTX, nTY);
            ++nBreak;
        }

        pScene->m_vecMyNext.x = nMoveSX;
        pScene->m_vecMyNext.y = nMoveSY;
        GetRoute(pScene->m_vecMyNext, 0, 0);
    }
}

void TMHuman::MoveGet(TMItem* pTarget)
{
    if (m_dwDelayDel)
        return;

    if (!pTarget)
        return;

    if (g_pCurrentScene->m_eSceneType != ESCENE_TYPE::ESCENE_FIELD)
        return;

    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    unsigned int dwServerTime = g_pTimerManager->GetServerTime();
    pScene->m_pTargetItem = pTarget;

    if (dwServerTime <= pScene->m_dwGetItemTime + 1000)
        return;

    int nSX = (int)m_vecPosition.x;
    int nSY = (int)m_vecPosition.y;

    if (pScene->m_stMoveStop.NextX)
    {
        nSX = pScene->m_stMoveStop.NextX;
        nSY = pScene->m_stMoveStop.NextY;
    }

    int nTX = (int)pTarget->m_vecPosition.x;
    int nTY = (int)pTarget->m_vecPosition.y;
    int nDistance = BASE_GetDistance(nSX, nSY, nTX, nTY);
    BASE_GetHitPosition(nSX, nSY, &nTX, &nTY, (char*)pScene->m_HeightMapData, 8);

    if ((pTarget->m_stItem.sIndex == 1727 && m_stScore.Level < 1000) || pTarget->m_stItem.sIndex == 359 || (pTarget->m_stItem.sIndex >= 1733 && pTarget->m_stItem.sIndex <= 1736))
        return;

    if (nDistance > 1 ||
        nTX != (int)pTarget->m_vecPosition.x || nTY != (int)pTarget->m_vecPosition.y || m_LastSendTargetPos.x != (int)m_vecPosition.x || m_LastSendTargetPos.y != (int)m_vecPosition.y)
    {
        if (m_eMotion == ECHAR_MOTION::ECMOTION_STAND01 || m_eMotion == ECHAR_MOTION::ECMOTION_STAND02)
        {
            short sVal = GetKeyState(16);
            if ((sVal >> 8) <= 0)
            {
                pScene->m_vecMyNext.x = (int)pTarget->m_vecPosition.x;
                pScene->m_vecMyNext.y = (int)pTarget->m_vecPosition.y;
                GetRoute(pScene->m_vecMyNext, 0, 0);
            }
        }

        return;
    }

    auto pGrid = pScene->m_pGridInv;
    int nGridIndex = BASE_GetItemAbility(&pTarget->m_stItem, 33);
    if (nGridIndex > 7 || nGridIndex < 0)
        nGridIndex = 0;

    auto vecGrid = pGrid->CanAddItemInEmpty(g_pItemGridXY[nGridIndex][0],
        g_pItemGridXY[nGridIndex][1]);

    if (vecGrid.x <= -1 || vecGrid.y <= -1 && BASE_GetItemAbility(&pTarget->m_stItem, 38) != 2)
        return;

    if (pTarget->m_stItem.sIndex == 773 || pTarget->m_stItem.sIndex == 746)
        return;

    MSG_GetItem stGetItem{};
    stGetItem.Header.ID = m_dwID;
    stGetItem.Header.Type = MSG_GetItem_Opcode;
    stGetItem.ItemID = pTarget->m_dwID;
    stGetItem.DestType = 1;
    stGetItem.DestPos = vecGrid.x + 5 * vecGrid.y;
    stGetItem.GridX = (int)pTarget->m_vecPosition.x;
    stGetItem.GridY = (int)pTarget->m_vecPosition.y;
    SendOneMessage((char*)&stGetItem, sizeof(stGetItem));

    pScene->m_pTargetItem = 0;
    pScene->m_dwOldAttackTime = dwServerTime;
    pScene->m_dwGetItemTime = dwServerTime;
}

void TMHuman::Attack(ECHAR_MOTION eMotion, TMVector2 vecTarget, char cSkillIndex)
{
    if (m_dwDelayDel)
        return;

    m_vecAttTargetPos = TMVector2(0.0f, 0.0f);
    m_fTargetHeight = 0.5f;

    auto dPosition = vecTarget - m_vecPosition;

    if (m_nClass != 44)
        m_fWantAngle = atan2f(dPosition.x, dPosition.y) + D3DXToRadian(90);

    if (cSkillIndex >= 0 && cSkillIndex < 248)
    {
        m_bSkill = 1;
        m_nMotionIndex = 0;
        // A reconstrução tinha `Act1[i + m_cMount ? 3 : 0]`, que é `(i + m_cMount) ? 3 : 0`: todo
        // movimento depois do primeiro vinha da posição 3. O índice é i, deslocado 3 na montaria, como
        // no outro laço deste arquivo.
        for (int i = 0; i < 4; ++i)
        {
            if (m_nSkinMeshType == 1)
                m_eMotionBuffer[i] = (ECHAR_MOTION)(g_pSpell[cSkillIndex].Act2[i + (m_cMount ? 3 : 0)] - 1);
            else
                m_eMotionBuffer[i] = (ECHAR_MOTION)(g_pSpell[cSkillIndex].Act1[i + (m_cMount ? 3 : 0)] - 1);
        }

        m_eMotionBuffer[3] = ECHAR_MOTION::ECMOTION_NONE;
        SetAnimation(m_eMotionBuffer[m_nMotionIndex], 0);
        return;
    }

    if (eMotion != m_eMotion)
        SetAnimation(eMotion, 0);

    m_vecAttTargetPos = TMVector2((float)(m_vecPosition.x * 0.2f) + (float)(vecTarget.x * 0.80000001f),
        (float)(m_vecPosition.y * 0.2f) + (float)(vecTarget.y * 0.80000001f));
}

void TMHuman::Attack(ECHAR_MOTION eMotion, TMHuman* pTarget, short cSkillIndex)
{
    if (m_dwDelayDel)
        return;

    if (!pTarget)
        return;

    auto dPosition = pTarget->m_vecPosition - m_vecPosition;
    m_fTargetHeight = 0.5f;

    float fW = TMHuman::m_vecPickSize[pTarget->m_nSkinMeshType].x;
    float fH = TMHuman::m_vecPickSize[pTarget->m_nSkinMeshType].y;

    m_fTargetHeight = (float)(sqrtf((float)(fW * fW) + (float)(fH * fH)) * pTarget->m_fScale) * 0.30000001f;

    if (m_fTargetHeight > 2.0f)
        m_fTargetHeight = 2.0f;
    if (pTarget != this && m_nClass != 44)
        m_fWantAngle = atan2f(dPosition.x, dPosition.y) + D3DXToRadian(90);

    m_nSkillIndex = cSkillIndex;

    if (cSkillIndex >= 0 && cSkillIndex <= 103 || cSkillIndex >= 200 && cSkillIndex < 248)
    {
        m_bSkill = 1;
        m_nMotionIndex = 0;
        m_nMotionCount = 0;

        for (int i = 0; i < 4; ++i)
        {
            if (m_nSkinMeshType == 1)
            {
                m_eMotionBuffer[i] = (ECHAR_MOTION)(g_pSpell[cSkillIndex].Act2[i + (m_cMount ? 3 : 0)] - 1);
                if ((int)m_eMotionBuffer[i] > 0)
                    ++m_nMotionCount;
            }
            else
            {
                m_eMotionBuffer[i] = (ECHAR_MOTION)(g_pSpell[cSkillIndex].Act1[i + (m_cMount ? 3 : 0)] - 1);
                if ((int)m_eMotionBuffer[i] > 0)
                    ++m_nMotionCount;
            }
        }

        m_eMotionBuffer[3] = ECHAR_MOTION::ECMOTION_NONE;
        SetAnimation(ECHAR_MOTION::ECMOTION_STAND02, 1);
        SetAnimation(m_eMotionBuffer[m_nMotionIndex], 0);
        m_nSkillIndex = -1;
        return;
    }

    if (eMotion != m_eMotion)
    {
        if (g_pCurrentScene->m_pMyHuman == this)
            SetAnimation(eMotion, 0);
        else if (m_nClass == 66 && 
            m_eMotion != ECHAR_MOTION::ECMOTION_ATTACK04 && m_eMotion != ECHAR_MOTION::ECMOTION_ATTACK05 && m_eMotion != ECHAR_MOTION::ECMOTION_ATTACK06 ||
            m_nClass != 66)
        {
            SetAnimation(eMotion, 0);
        }
        m_nSkillIndex = -1;
    }

    if (pTarget->m_nClass == 56 && !pTarget->m_stLookInfo.FaceMesh)
    {
        m_vecAttTargetPos = TMVector2((float)(m_vecPosition.x * 0.60000002f) + (float)(pTarget->m_vecPosition.x * 0.40000001f),
            (float)(m_vecPosition.y * 0.60000002f) + (float)(pTarget->m_vecPosition.y * 0.40000001f));
    }
    else
    {
        m_vecAttTargetPos = TMVector2((float)(m_vecPosition.x * 0.2f) + (float)(pTarget->m_vecPosition.x * 0.80000001f),
            (float)(m_vecPosition.y * 0.2f) + (float)(pTarget->m_vecPosition.y * 0.80000001f));
    }
}

void TMHuman::Punched(int nDamage, TMVector2 vecFrom)
{
    if (m_dwDelayDel)
        return;

    if (m_eMotion != ECHAR_MOTION::ECMOTION_STRIKE)
    {
        int nBlood = GetBloodColor();
        if (m_eMotion != ECHAR_MOTION::ECMOTION_DIE)
        {
            float Tvalue = 0.2f;
            int Trand = 10;
            if (m_nClass == 66)
            {
                Tvalue = 0.8f;
                Trand = 30;
            }

            float fDam = 0.0f;
            if (m_stScore.Hp <= 0)
                fDam = (float)nDamage;
            else
                fDam = (float)nDamage / (float)m_stScore.Hp;

            if ((fDam > Tvalue || !(rand() % Trand) && (int)fDam > 0) && m_stScore.Hp > 0)
            {
                if (g_pCurrentScene->m_pMyHuman == this)
                {
                    unsigned int dwTime = g_pTimerManager->GetServerTime();
                    if (((int)m_eMotion < 4 || (int)m_eMotion > 9 || !(rand() % 5)) && dwTime - m_dwStartAnimationTime > 0x258)
                    {
                        TMHuman::SetAnimation(ECHAR_MOTION::ECMOTION_STRIKE, 0);
                    }
                }
                else
                {
                    TMHuman::SetAnimation(ECHAR_MOTION::ECMOTION_STRIKE, 0);
                }
            }
            if (fDam > 0.1f)
            {
                float fSize = (float)(TMHuman::m_vecPickSize[m_nSkinMeshType].y * m_fScale) + 1.01f;

                auto pDamageEffect = new TMEffectBillBoard(119,
                    500,
                    1.5f * fSize,
                    1.5f * fSize,
                    1.5f * fSize,
                    0.002f,
                    1,
                    80);

                pDamageEffect->m_vecPosition = TMVector3(m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y);

                if (g_pDevice->m_bSavage == 1 || g_pDevice->m_bIntel == 1)
                    pDamageEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                if (nBlood == 56)
                    pDamageEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;

                g_pCurrentScene->AddChild(pDamageEffect);
            }
        }
    }

    if (m_stScore.Hp < 0)
        m_stScore.Hp = 0;
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        if (pFScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        {
            if (pFScene->m_pMainCharName)
                pFScene->m_pMainCharName->SetText(m_szName, 0);
            if (pFScene->m_pCurrentHPText)
            {
                char szHP[32]{};
                sprintf(szHP, "%d", m_stScore.Hp);
                pFScene->m_pCurrentHPText->SetText(szHP, 0);
            }
            if (pFScene->m_pMaxHPText)
            {
                char szHP[32]{};
                sprintf(szHP, "/ %d", m_stScore.MaxHp);
                pFScene->m_pMaxHPText->SetText(szHP, 0);
            }
            if (pFScene->m_pCurrentMPText)
            {
                char szMP[32]{};
                sprintf(szMP, "%d", m_stScore.Mp);
                pFScene->m_pCurrentMPText->SetText(szMP, 0);
            }
            if (pFScene->m_pMaxMPText)
            {
                char szMP[32]{};
                sprintf(szMP, "/ %d", m_stScore.MaxMp);
                pFScene->m_pMaxMPText->SetText(szMP, 0);
            }
            if (pFScene->m_pCurrentMHPText && m_pMountHPBar)
            {
                int nHP = m_pMountHPBar->GetCurrentProgress();
                if (!m_cMount)
                    nHP = 0;

                char szMHP[32]{};
                sprintf(szMHP, "%d", nHP);
                pFScene->m_pCurrentMHPText->SetText(szMHP, 0);
            }
            if (pFScene->m_pMaxMHPText && m_pMountHPBar)
            {
                int nMaxHP = m_pMountHPBar->GetMaxProgress();
                if (!m_cMount)
                    nMaxHP = 0;

                char szMHP[32]{};
                sprintf(szMHP, "%d", nMaxHP);
                pFScene->m_pMaxMHPText->SetText(szMHP, 0);
            }
            if (pFScene->m_pHPBar)
                pFScene->m_pHPBar->SetMaxProgress(m_stScore.MaxHp);
            if (pFScene->m_pMPBar)
            {
                pFScene->m_pMPBar->SetMaxProgress(m_stScore.MaxMp);
                pFScene->m_pMPBar->SetCurrentProgress(m_stScore.Mp);
            }
            if (m_pMountHPBar && pFScene->m_pMHPBar && pFScene->m_pMHPBarT)
            {
                pFScene->m_pMHPBar->SetMaxProgress(m_pMountHPBar->GetMaxProgress());
                pFScene->m_pMHPBar->SetCurrentProgress(m_pMountHPBar->GetCurrentProgress());
            }
        }
        return;
    }

    if (m_MaxBigHp)
        m_pProgressBar->SetCurrentProgress(m_BigHp);
    else
        m_pProgressBar->SetCurrentProgress(m_stScore.Hp);

    SetGuildBattleHPBar(m_stScore.Hp);
    SetGuildBattleLifeCount();

    auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    if (pFScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
    {
        if (pFScene->m_pInfoText)
            pFScene->m_pInfoText->SetText(m_szName, 1);
    }
}

void TMHuman::Punched(int nDamage, TMHuman* pFrom)
{
    if (m_dwDelayDel || !pFrom)
        return;

    float fDam = 0.0f;
    if (m_stScore.Hp <= 0)
        fDam = (float)nDamage;
    else
        fDam = (float)nDamage / (float)m_stScore.Hp;

    int nBlood = GetBloodColor();
    if ((fDam > 0.2f || !(rand() % 10) && (int)fDam > 0) && m_stScore.Hp > 0)
    {
        if (g_pCurrentScene->m_pMyHuman == this)
        {
            unsigned int dwTime = g_pTimerManager->GetServerTime();
            if (((int)m_eMotion < 4 || (int)m_eMotion > 9 || !(rand() % 5)) && dwTime - m_dwStartAnimationTime > 600)
            {
                SetAnimation(ECHAR_MOTION::ECMOTION_STRIKE, 0);
            }
        }
        else
        {
            SetAnimation(ECHAR_MOTION::ECMOTION_STRIKE, 0);
        }
    }
    if (fDam > 0.1f)
    {
        float fSize = (float)(TMHuman::m_vecPickSize[m_nSkinMeshType].y * m_fScale) + 0.0099999998f;

        auto pDamageEffect = new TMEffectBillBoard(nBlood,
            600,
            0.1f * fSize,
            0.1f * fSize,
            0.1f * fSize,
            0.0049999999f,
            1,
            80);

        pDamageEffect->m_vecPosition = TMVector3(m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y);

        if (g_pDevice->m_bSavage == 1 || g_pDevice->m_bIntel == 1)
            pDamageEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        if (nBlood == 56)
            pDamageEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;

        g_pCurrentScene->AddChild(pDamageEffect);
    }

    if (m_stScore.Hp < 0)
        m_stScore.Hp = 0;
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        if (pFScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        {
            if (pFScene->m_pMainCharName)
                pFScene->m_pMainCharName->SetText(m_szName, 0);
            if (pFScene->m_pCurrentHPText)
            {
                char szHP[32]{};
                sprintf(szHP, "%d", m_stScore.Hp);
                pFScene->m_pCurrentHPText->SetText(szHP, 0);
            }
            if (pFScene->m_pMaxHPText)
            {
                char szHP[32]{};
                sprintf(szHP, "/ %d", m_stScore.MaxHp);
                pFScene->m_pMaxHPText->SetText(szHP, 0);
            }
            if (pFScene->m_pCurrentMPText)
            {
                char szMP[32]{};
                sprintf(szMP, "%d", m_stScore.Mp);
                pFScene->m_pCurrentMPText->SetText(szMP, 0);
            }
            if (pFScene->m_pMaxMPText)
            {
                char szMP[32]{};
                sprintf(szMP, "/ %d", m_stScore.MaxMp);
                pFScene->m_pMaxMPText->SetText(szMP, 0);
            }
            if (pFScene->m_pCurrentMHPText && m_pMountHPBar)
            {
                int nHP = m_pMountHPBar->GetCurrentProgress();
                if (!m_cMount)
                    nHP = 0;

                char szMHP[32]{};
                sprintf(szMHP, "%d", nHP);
                pFScene->m_pCurrentMHPText->SetText(szMHP, 0);
            }
            if (pFScene->m_pMaxMHPText && m_pMountHPBar)
            {
                int nMaxHP = m_pMountHPBar->GetMaxProgress();
                if (!m_cMount)
                    nMaxHP = 0;

                char szMHP[32]{};
                sprintf(szMHP, "%d", nMaxHP);
                pFScene->m_pMaxMHPText->SetText(szMHP, 0);
            }
            if (pFScene->m_pHPBar)
                pFScene->m_pHPBar->SetMaxProgress(m_stScore.MaxHp);
            if (pFScene->m_pMPBar)
            {
                pFScene->m_pMPBar->SetMaxProgress(m_stScore.MaxMp);
                pFScene->m_pMPBar->SetCurrentProgress(m_stScore.Mp);
            }
            if (m_pMountHPBar && pFScene->m_pMHPBar && pFScene->m_pMHPBarT)
            {
                pFScene->m_pMHPBar->SetMaxProgress(m_pMountHPBar->GetMaxProgress());
                pFScene->m_pMHPBar->SetCurrentProgress(m_pMountHPBar->GetCurrentProgress());
            }
        }
        return;
    }
   
    auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    if (pFScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
    {
        m_pProgressBar->SetCurrentProgress(m_stScore.Hp);
        SetGuildBattleHPBar(m_stScore.Hp);
        SetGuildBattleLifeCount();

        if (pFScene->m_pInfoText)
            pFScene->m_pInfoText->SetText(m_szName, 1);
    }
}

void TMHuman::Fire(TMObject* pTarget, int nSkill)
{
    if (m_dwDelayDel)
        return;

    if (m_vecTempPos[0].x == 0.0f && m_vecTempPos[0].y == 0.0f && m_vecTempPos[0].z == 0.0f)
    {
        m_vecTempPos[0].x = m_vecPosition.x;
        m_vecTempPos[0].y = m_fHeight + 1.5f;
        m_vecTempPos[0].z = m_vecPosition.y;
    }

    if (nSkill == 0)
    {
        if (m_nSkinMeshType == 20 && (!m_stLookInfo.HelmMesh || m_stLookInfo.HelmMesh == 2) || m_nClass == 35)
        {
            auto pBreathFire = new TMFireEffect(m_vecTempPos[0], pTarget, 42);

            m_dwBreathStartTime = pBreathFire->m_dwCreateTime;
            m_dwBreathLifeTime = pBreathFire->m_dwLifeTime;

            g_pCurrentScene->AddChild(pBreathFire);
        }
    }
    else if (nSkill == 1)
    {
        auto pEffect = new TMEffectSpark(m_vecTempPos[0], pTarget, TMVector3(0.0f, 0.0f, 0.0f), 0xFFFF3300, 0xFF551100, 1000, 1.0f, 5, 0.0);
        pEffect->m_fRange = 0.5f;

        g_pCurrentScene->AddChild(pEffect);
    }
}

void TMHuman::Die()
{
    if (m_dwDelayDel)
        return;

    if (g_pCurrentScene->m_pMyHuman == this && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
    {
        auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        pScene->m_pTargetHuman = 0;
    }

    if ((int)m_wAttackerID > 0)
    {
        auto pAttacker = g_pObjectManager->GetHumanByID(m_wAttackerID);
        if (pAttacker)
        {
            if (pAttacker->m_cLifeDrain == 1)
            {
                // Dead code aparently
                /*
                 TMVector3 vecStart{ m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y };
                 TMEffectBillBoard* pFire = nullptr;
                 */
            }
        }
    }

    if (m_cDie == 1)
        return;

    int nStartRouteIndex = m_nLastRouteIndex;
    if (m_fProgressRate > 0.5f)
        nStartRouteIndex = m_nLastRouteIndex + 1;

    for (int i = nStartRouteIndex + 1; i < 48; ++i)
        m_vecRouteBuffer[i] = m_vecRouteBuffer[nStartRouteIndex];

    SetAnimation(ECHAR_MOTION::ECMOTION_DIE, 0);

    if (m_nClass == 44)
    {
        TMVector3 vecPos{ m_vecPosition.x, m_fHeight + 2.0f, m_vecPosition.y };
        auto pParticle = new TMEffectParticle(vecPos, 4, 12, 0.05f, 0xFFFFAA00, 0, 56, 1.0, 1, TMVector3(0.0f, 0.0f, 0.0f), 1000);

        g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);

        unsigned int dwColor = 0x44444444;
        auto pExplosion = new TMSkillExplosion2(vecPos, 0, 1.0f, 210, dwColor);

        g_pCurrentScene->m_pEffectContainer->AddChild(pExplosion);

        auto pBill = new TMEffectBillBoard(59, 2500, 0.2f, 0.2f, 0.2f, 0.003f, 1, 80);
        pBill->m_vecStartPos = pBill->m_vecPosition = vecPos;
        pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
        if (g_pDevice->m_bSavage == 1 || g_pDevice->m_bIntel == 1)
            pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        pBill->SetColor(0xFFFFFFFF);

        g_pCurrentScene->m_pEffectContainer->AddChild(pBill);

        GetSoundAndPlay(309, 0, 0);
    }

    m_cPoison = 0;
    m_cHaste = 0;
    m_cAssert = 0;
    m_cFreeze = 0;
    m_cSlowSlash = 0;
    m_cSpeedUp = 0;
    m_cSpeedDown = 0;
    m_cShield = 0;
    m_cCancel = 0;
    m_cAurora = 0;
    m_cWeapon = 0;
    m_cSKillAmp = 0;
    m_cLighten = 0;
    m_cWaste = 0;

    SetAvatar(0);
    if (m_pInMiniMap)
        m_pInMiniMap->SetVisible(0);

    if (g_pCurrentScene->m_pMyHuman == this && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
    {
        auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        pFScene->m_dwLastDeadTime = g_pTimerManager->GetServerTime();
    }

    m_cSummons = 0;
    m_cDie = 1;
    m_vecTempPos[0].x = m_vecPosition.x;
    m_vecTempPos[0].y = m_fHeight + 1.5f;
    m_vecTempPos[0].z = m_vecPosition.y;

    g_pObjectManager->DeleteObject(m_pShade);
    m_pShade = nullptr;

    if (m_nClass == 56 && !m_stLookInfo.FaceMesh)
        StartKhepraDieEffect();
}

void TMHuman::Stand()
{
    if (m_dwDelayDel)
        return;

    char szBuffer[48]{};
    int nStartRouteIndex = m_nLastRouteIndex + 1;
    if (m_fProgressRate > 0.5f)
        nStartRouteIndex = m_nLastRouteIndex + 2;

    int nX = (int)m_vecRouteBuffer[nStartRouteIndex].x;
    int nY = (int)m_vecRouteBuffer[nStartRouteIndex].y;
    for (int i = nStartRouteIndex; i < 48; ++i)
    {
        m_vecRouteBuffer[i].x = (float)nX;
        m_vecRouteBuffer[i].y = (float)nY;
    }
}

void TMHuman::OnlyMove(int nX, int nY, int nLocal)
{
    if (m_dwDelayDel)
        return;

    if (m_vecTargetPos.x == nX && m_vecTargetPos.y == nY)
        return;

    MSG_Action stAction{};
    stAction.Header.ID = m_dwID;
    stAction.PosX = nX;
    stAction.PosY = nY;
    stAction.Effect = 0;
    stAction.Header.Type = MSG_Action_Opcode;
    if (g_pCurrentScene->m_pMyHuman == this)
        stAction.Speed = g_nMyHumanSpeed;
    else
        stAction.Speed = (int)m_fMaxSpeed;

    stAction.TargetX = nX;
    stAction.TargetY = nY;

    if (!nLocal || nLocal == 2)
    {
        auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        pFScene->m_stMoveStop.LastX = stAction.PosX;
        pFScene->m_stMoveStop.LastY = stAction.PosY;
        pFScene->m_stMoveStop.NextX = stAction.TargetX;
        pFScene->m_stMoveStop.NextY = stAction.TargetY;
        SendOneMessage((char*)&stAction, sizeof(stAction));
    }
    if (!nLocal || nLocal == 1)
        OnPacketEvent(876, (char*)&stAction);
}

int TMHuman::IsGoMore()
{	
    if (m_dwDelayDel)
        return 0;

    if (m_vecRouteBuffer[m_nLastRouteIndex].x != m_vecRouteBuffer[m_nLastRouteIndex + 1].x || 
        m_vecRouteBuffer[m_nLastRouteIndex].y != m_vecRouteBuffer[m_nLastRouteIndex + 1].y)
    {
        return 1;
    }

    return 0;
}

void TMHuman::SetWantAngle(float fAngle)
{
    if (m_dwDelayDel)
        return;
    if (m_nClass == 44)
        fAngle = D3DXToRadian(180);

    m_fWantAngle = fAngle;
    m_fMoveToAngle = m_fAngle;
}

namespace {
int32_t GroundGetMaskCallback(void* ctx, int32_t gx, int32_t gy)
{
    auto* pScene = static_cast<TMScene*>(ctx);
    return pScene ? pScene->GroundGetMask(TMVector2(static_cast<float>(gx), static_cast<float>(gy))) : 0;
}

uint8_t BuildVisibleEntityFlags(TMHuman* h)
{
    uint8_t flags = 0;
    if (h->m_cDie == 1) flags |= (1u << 0);
    if (h->m_cHide == 1) flags |= (1u << 1);
    if (h->m_cShadow == 1) flags |= (1u << 2);
    if (h->m_cSummons == 1) flags |= (1u << 3);
    if (h->m_bParty) flags |= (1u << 4);
    if (h->IsMerchant()) flags |= (1u << 5);
    if (h->IsInPKZone()) flags |= (1u << 6);
    if (h->IsInCastleZone()) flags |= (1u << 7);
    return flags;
}
} // namespace

/// Calcula caminho ate a celula destino evitando obstaculos no mapa de altura (`tmclient-scene`).
void TMHuman::GetRoute(IVector2 vecTarget, int nCount, int bStop)
{
    (void)nCount;
    if (m_dwDelayDel || !g_pCurrentScene)
        return;

    TMScene* pScene = g_pCurrentScene;
    const bool isField = (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD);
    TMFieldScene* pFScene = isField ? static_cast<TMFieldScene*>(pScene) : nullptr;
    const unsigned int dwServerTime = g_pTimerManager->GetServerTime();

    bool recentQuitOrTeleport = false;
    if (this == pScene->m_pMyHuman && pFScene)
    {
        recentQuitOrTeleport = !(dwServerTime >= g_dwStartQuitGameTime + 6000
            && dwServerTime >= pFScene->m_dwLastLogout + 6000
            && dwServerTime >= pFScene->m_dwLastSelServer + 6000
            && dwServerTime >= pFScene->m_dwLastTown + 6000
            && dwServerTime >= pFScene->m_dwLastTeleport + 6000);
    }

    int32_t sceneCode = 3;
    if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELECT_SERVER)
        sceneCode = 1;
    else if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR)
        sceneCode = 2;
    else if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_DEMO)
        sceneCode = 4;

    std::vector<int32_t> occXY;
    if (sceneCode != 4 && pScene->m_pHumanContainer)
    {
        for (TMHuman* pNode = static_cast<TMHuman*>(pScene->m_pHumanContainer->m_pDown);
            pNode && pNode->m_pNextLink;
            pNode = static_cast<TMHuman*>(pNode->m_pNextLink))
        {
            if (!pNode->m_cDie)
            {
                occXY.push_back(static_cast<int32_t>(pNode->m_vecRouteBuffer[47].x));
                occXY.push_back(static_cast<int32_t>(pNode->m_vecRouteBuffer[47].y));
            }
        }
    }

    TmGetRouteIoC io{};
    io.entity_id = static_cast<uint16_t>(m_dwID);
    io.last_stop_opcode = static_cast<uint16_t>(g_bLastStop);
    io.is_my_human = static_cast<uint8_t>(this == pScene->m_pMyHuman);
    io.has_recent_quit_or_teleport_6s = static_cast<uint8_t>(recentQuitOrTeleport);
    io.last_move_stop = m_cLastMoveStop;
    io.scene_type = sceneCode;
    io.pos_x = m_vecPosition.x;
    io.pos_y = m_vecPosition.y;
    io.max_speed = m_fMaxSpeed;
    io.my_human_speed = g_nMyHumanSpeed;
    io.progress_rate = m_fProgressRate;
    io.last_route_index = m_nLastRouteIndex;
    io.cur_target_x = m_vecTargetPos.x;
    io.cur_target_y = m_vecTargetPos.y;
    io.last_send_target_x = m_LastSendTargetPos.x;
    io.last_send_target_y = m_LastSendTargetPos.y;
    io.old_move_packet_time = m_dwOldMovePacketTime;
    if (pFScene)
    {
        io.vec_my_next_x = pFScene->m_vecMyNext.x;
        io.vec_my_next_y = pFScene->m_vecMyNext.y;
        io.move_stop_last_x = pFScene->m_stMoveStop.LastX;
        io.move_stop_last_y = pFScene->m_stMoveStop.LastY;
        io.move_stop_next_x = pFScene->m_stMoveStop.NextX;
        io.move_stop_next_y = pFScene->m_stMoveStop.NextY;
    }

    tmclient_scene_plan_get_route(
        &io,
        reinterpret_cast<uint8_t*>(m_cRouteBuffer),
        m_vecRouteBuffer,
        vecTarget.x,
        vecTarget.y,
        bStop,
        dwServerTime,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(pScene->m_HeightMapData),
        occXY.empty() ? nullptr : occXY.data(),
        occXY.size() / 2,
        pScene,
        &GroundGetMaskCallback);

    m_cLastMoveStop = io.last_move_stop;
    m_LastSendTargetPos.x = io.last_send_target_x;
    m_LastSendTargetPos.y = io.last_send_target_y;
    m_dwOldMovePacketTime = io.old_move_packet_time;
    g_bLastStop = io.last_stop_opcode;
    if (pFScene)
    {
        pFScene->m_vecMyNext.x = io.vec_my_next_x;
        pFScene->m_vecMyNext.y = io.vec_my_next_y;
        pFScene->m_stMoveStop.LastX = io.move_stop_last_x;
        pFScene->m_stMoveStop.LastY = io.move_stop_last_y;
        pFScene->m_stMoveStop.NextX = io.move_stop_next_x;
        pFScene->m_stMoveStop.NextY = io.move_stop_next_y;
    }

    if (io.fire_scene_action)
    {
        pScene->OnPacketEvent(MSG_Action_Opcode, reinterpret_cast<char*>(io.action_pkt52));
        if (io.has_wire_pkt)
            SendOneMessage(reinterpret_cast<char*>(io.wire_pkt52), 52);
    }
    else
    {
        if (io.has_wire_pkt)
            SendOneMessage(reinterpret_cast<char*>(io.wire_pkt52), 52);
        if (io.fire_self_action)
            OnPacketEvent(MSG_Action_Opcode, reinterpret_cast<char*>(io.action_pkt52));
    }
}

void TMHuman::GenerateRouteTable(int nSX, int nSY, char* pRouteBuffer, TMVector2* pRouteTable, int* pMaxRouteIndex)
{
    if (m_dwDelayDel != 0 || !pRouteBuffer || !pRouteTable)
        return;

    const int32_t maxIdx = tmclient_scene_generate_route_table(
        nSX,
        nSY,
        reinterpret_cast<const uint8_t*>(pRouteBuffer),
        48,
        pRouteTable);
    if (pMaxRouteIndex)
        *pMaxRouteIndex = maxIdx;
}

int TMHuman::StraightRouteTable(int nSX, int nSY, int nTargetX, int nTargetY, TMVector2* pRouteTable, int* pMaxRouteIndex, int distance, char* pHeight, int MH)
{
    (void)distance;
    if (m_dwDelayDel || !pRouteTable || !pHeight)
        return 0;

    const int32_t nMax = tmclient_scene_straight_route_table(
        m_vecPosition.x,
        m_vecPosition.y,
        nSX,
        nSY,
        nTargetX,
        nTargetY,
        pRouteTable,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(pHeight),
        MH);
    if (nMax <= 0)
        return 0;

    if (pMaxRouteIndex)
        *pMaxRouteIndex = nMax;
    m_cSameHeight = 2;
    return 1;
}

int TMHuman::ChangeRouteBuffer(int nSX, int nSY, TMVector2* pRouteTable, int* pMaxRouteIndex)
{
    (void)pMaxRouteIndex;
    if (!g_pCurrentScene || !pRouteTable)
        return 0;

    return tmclient_scene_change_route_buffer(
        nSX,
        nSY,
        pRouteTable,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(g_pCurrentScene->m_HeightMapData));
}

/// Atualiza estado visual e timers dos buffs/debuffs (affects) da entidade (`tmclient-scene`).
void TMHuman::CheckAffect()
{
    if (m_dwDelayDel || !m_pSkinMesh)
        return;

    TmHumanAffectFlagsC flags{};
    flags.dodge = m_cDodge;
    flags.speed_up = m_cSpeedUp;
    flags.dilpunch_jewel = m_DilpunchJewel;
    flags.moonlight_jewel = m_MoonlightJewel;
    flags.jewel_glasses = m_JewelGlasses;
    flags.blood_jewel = m_BloodJewel;
    flags.red_jewel = m_RedJewel;

    tmclient_scene_check_affect(
        m_usAffect,
        m_stAffect,
        m_nClass,
        m_stLookInfo.FaceMesh,
        m_sLeftIndex,
        m_sRightIndex,
        m_cHasShield,
        &flags);

    m_cPoison = flags.poison;
    m_cHaste = flags.haste;
    m_cAssert = flags.assert_flag;
    m_cFreeze = flags.freeze;
    m_cSlowSlash = flags.slow_slash;
    m_cPowerUp = flags.power_up;
    m_cSpeedUp = flags.speed_up;
    m_cSpeedDown = flags.speed_down;
    m_cShield = flags.shield;
    m_cCancel = flags.cancel;
    m_cAurora = flags.aurora;
    m_cWeapon = flags.weapon;
    m_cSKillAmp = flags.skill_amp;
    m_cLighten = flags.lighten;
    m_cWaste = flags.waste;
    m_cProtector = flags.protector;
    m_cEnchant = flags.enchant;
    m_cShadow = flags.shadow;
    m_cLifeDrain = flags.life_drain;
    m_cDodge = flags.dodge;
    m_cHuntersVision = flags.hunters_vision;
    m_cOverExp = flags.over_exp;
    m_cGodCos = flags.god_cos;
    m_cManaControl = flags.mana_control;
    m_cImmunity = flags.immunity;
    m_cArmorClass = flags.armor_class;
    m_cCoinArmor = flags.coin_armor;
    m_cElimental = flags.elimental;
    m_cCantMove = flags.cant_move;
    m_cCriticalArmor = flags.critical_armor;
    m_cSoul = flags.soul;
    m_cCantAttk = flags.cant_attk;
    m_bShield2 = flags.shield2;
    m_DilpunchJewel = flags.dilpunch_jewel;
    m_bSkillBlack = flags.skill_black;
    SetAvatar(flags.avatar);

    for (int side = 0; side < 2; ++side)
    {
        if (auto* sw = m_pSkinMesh->m_pSwingEffect[side])
        {
            sw->m_cArmorClass = m_cArmorClass;
            sw->m_cAssert = m_cAssert;
            sw->m_bEnchant = m_cEnchant;
            sw->m_nHandEffect = flags.swing_hand_effect;
            sw->m_cMagicWeapon = (side == 0) ? flags.swing_magic_right : flags.swing_magic_left;
        }
    }

    TMFieldScene* pFScene = (g_pCurrentScene && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        ? static_cast<TMFieldScene*>(g_pCurrentScene)
        : nullptr;

    if (g_pCurrentScene && g_pCurrentScene->m_pMyHuman == this && pFScene)
    {
        pFScene->UpdateScoreUI(0);
        if (!m_cOnlyMove)
            SetSpeed(pFScene->m_bMountDead);
    }
    else if (!m_cOnlyMove)
    {
        SetSpeed(0);
    }
}

void TMHuman::SetSpeed(int bMountDead)
{
    m_fMaxSpeed = (float)BASE_GetSpeed(&m_stScore);
    if (g_pCurrentScene->m_pMyHuman == this)
        g_nMyHumanSpeed = (int)m_fMaxSpeed;
}

/// Controla ataque automatico continuo contra o alvo em foco (`tmclient-scene`).
int TMHuman::MAutoAttack(TMHuman* pTarget, int mode)
{
    if (!pTarget || !g_pCurrentScene)
        return 0;
    if (g_pCurrentScene->m_eSceneType != ESCENE_TYPE::ESCENE_FIELD)
    {
        g_GameAuto = 0;
        return 0;
    }

    auto* pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    const unsigned int dwServerTime = g_pTimerManager->GetServerTime();
    static uint8_t s_motionIndex = 0;

    TmAutoHuntStateC st{};
    st.human_attack_delay = _dwAttackDelay;
    st.old_attack_time = pScene->m_dwOldAttackTime;
    st.progress = TMFieldScene::m_usProgress;
    st.motion_index = s_motionIndex;
    st.vec_my_next_x = pScene->m_vecMyNext.x;
    st.vec_my_next_y = pScene->m_vecMyNext.y;

    TmAutoHuntCtxC ctx{};
    ctx.my_id = m_dwID;
    ctx.scene_id = static_cast<uint16_t>(pScene->m_dwID);
    ctx.war_guild = g_pObjectManager->m_usWarGuild;
    ctx.my_x = static_cast<int32_t>(m_vecPosition.x);
    ctx.my_y = static_cast<int32_t>(m_vecPosition.y);
    ctx.last_send_target_x = m_LastSendTargetPos.x;
    ctx.last_send_target_y = m_LastSendTargetPos.y;
    ctx.move_stop_next_x = pScene->m_stMoveStop.NextX;
    ctx.move_stop_next_y = pScene->m_stMoveStop.NextY;
    ctx.server_time = dwServerTime;
    ctx.my_mantua = (pScene->m_pMyHuman && pScene->m_pMyHuman != this && m_cMantua != pScene->m_pMyHuman->m_cMantua)
        ? 0
        : m_cMantua;
    ctx.my_merchant_nibble = static_cast<uint8_t>(m_stScore.Merchant & 0xF);
    ctx.my_delay_del = static_cast<uint8_t>(m_dwDelayDel != 0);
    ctx.my_jewel_glasses = static_cast<uint8_t>(pScene->m_pMyHuman && pScene->m_pMyHuman->m_JewelGlasses != 0);
    ctx.pk_enabled = static_cast<uint8_t>(TMFieldScene::m_bPK != 0);
    ctx.castle_war = static_cast<uint8_t>(g_bCastleWar != 0);
    ctx.shift_held = static_cast<uint8_t>((GetKeyState(VK_SHIFT) >> 8) > 0);

    TmVisibleHumanEntityC tgtC{};
    tgtC.id = pTarget->m_dwID;
    tgtC.x = static_cast<int32_t>(pTarget->m_vecPosition.x);
    tgtC.y = static_cast<int32_t>(pTarget->m_vecPosition.y);
    tgtC.class_id = pTarget->m_nClass;
    tgtC.head_index = pTarget->m_sHeadIndex;
    tgtC.guild = pTarget->m_usGuild;
    tgtC.mantua = pTarget->m_cMantua;
    tgtC.flags = BuildVisibleEntityFlags(pTarget);

    std::vector<TmVisibleHumanEntityC> ents;
    if (pScene->m_pHumanContainer)
    {
        for (auto* pNode = static_cast<TMHuman*>(pScene->m_pHumanContainer->m_pDown);
            pNode && pNode->m_pNextLink;
            pNode = static_cast<TMHuman*>(pNode->m_pNextLink))
        {
            TmVisibleHumanEntityC e{};
            e.id = pNode->m_dwID;
            e.x = static_cast<int32_t>(pNode->m_vecPosition.x);
            e.y = static_cast<int32_t>(pNode->m_vecPosition.y);
            e.class_id = pNode->m_nClass;
            e.head_index = pNode->m_sHeadIndex;
            e.guild = pNode->m_usGuild;
            e.mantua = pNode->m_cMantua;
            e.flags = BuildVisibleEntityFlags(pNode);
            ents.push_back(e);
        }
    }

    uint8_t wire168[168]{};
    uint8_t local168[168]{};
    int32_t wireLen = 0;

    const int32_t res = tmclient_scene_mauto_attack(
        &st,
        &ctx,
        &tgtC,
        ents.empty() ? nullptr : ents.data(),
        ents.size(),
        static_cast<uint8_t>(mode != 0),
        reinterpret_cast<const uint8_t*>(&g_pObjectManager->m_stMobData),
        reinterpret_cast<const uint8_t*>(g_pItemList),
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(pScene->m_HeightMapData),
        wire168,
        &wireLen,
        local168);

    _dwAttackDelay = st.human_attack_delay;
    s_motionIndex = st.motion_index;
    TMFieldScene::m_usProgress = st.progress;
    pScene->m_dwOldAttackTime = st.old_attack_time;

    if (res == 1)
    {
        if (!g_pObjectManager->GetHumanByID(pTarget->m_dwID))
            return 0;
        SendOneMessage(reinterpret_cast<char*>(wire168), wireLen);
        pScene->OnPacketEvent(MSG_Attack_One_Opcode, reinterpret_cast<char*>(local168));
        return 1;
    }
    if (res == 2)
    {
        pScene->m_vecMyNext.x = st.vec_my_next_x;
        pScene->m_vecMyNext.y = st.vec_my_next_y;
        GetRoute(pScene->m_vecMyNext, 0, 0);
        return 2;
    }
    return 0;
}
