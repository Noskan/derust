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

/// @file TMHuman_Packets.cpp
/// @brief Handlers de pacotes de rede (OnPacket*) e montagem de equipamentos/cores recebidos do servidor.

/// Despacha pacotes de entidade recebidos para os handlers OnPacket* de TMHuman.
int TMHuman::OnPacketEvent(unsigned int dwCode, char* buf)
{
    if (m_dwDelayDel)
        return 0;

    if (buf == nullptr)
        return 0;

    MSG_STANDARD* pStandard = (MSG_STANDARD*)buf;

    if (pStandard->ID != m_dwID)
        return 0;

    if (pStandard->Type == MSG_Action_Opcode || pStandard->Type == MSG_Action_Stop_Opcode || pStandard->Type == MSG_Action2_Opcode)
    {
        MSG_Action* pAction = (MSG_Action*)buf;
        if (pAction->TargetX < 0 || pAction->TargetX > 5000 ||
            pAction->TargetY < 0 || pAction->TargetY > 5000)
        {
            LOG_WRITELOG("\nError Position [X:%d Y:%d] MSG Type : 0x%X\n", pAction->TargetX, pAction->TargetY, pAction->Header.Type);
        }

        if (pAction->Effect == 0 || pAction->Effect == 2)
            return OnPacketMove(pAction);
        else if (pAction->Effect == 7)
            return OnPacketChaosCube(pAction);
        else if (pAction->Effect >= 1)
            return OnPacketIllusion(pStandard);
        else
            return 1;
    }

    switch (pStandard->Type)
    {
    case 0x3CA:
        return OnPacketPremiumFireWork((MSG_STANDARD*)buf);
        break;
    case MSG_Motion_Opcode:
        return OnPacketFireWork(reinterpret_cast<MSG_Motion*>(buf));
        break;
    case MSG_RemoveMob_Opcode:
        return OnPacketRemoveMob((MSG_STANDARD*)buf);
        break;
    case MSG_SendItem_Opcode:
        return OnPacketSendItem((MSG_STANDARD*)buf);
        break;
    case MSG_UpdateEquip_Opcode:
        return OnPacketUpdateEquip((MSG_STANDARD*)buf);
        break;
    case MSG_UpdateAffect_Opcode:
        return OnPacketUpdateAffect((MSG_STANDARD*)buf);
        break;
    case MSG_UpdateScore_Opcode:
        return OnPacketUpdateScore((MSG_STANDARD*)buf);
        break;
    case MSG_SetHpMp_Opcode:
        return OnPacketSetHpMp(reinterpret_cast<MSG_SetHpMp*>(buf));
        break;
    case MSG_SetHpDam_Opcode:
        return OnPacketSetHpDam((MSG_STANDARD*)buf);
        break;
    case MSG_MessageChat_Opcode:
        return OnPacketMessageChat((MSG_STANDARD*)buf);
        break;
    case 0x105:
        return OnPacketMessageChat_Index((MSG_STANDARD*)buf);
        break;
    case 0x106:
        return OnPacketMessageChat_Param((MSG_STANDARD*)buf);
        break;
    case MSG_MessageWhisper_Opcode:
        return OnPacketMessageWhisper(reinterpret_cast<MSG_MessageWhisper*>(buf));
        break;
    case MSG_UpdateEtc_Opcode:
        return OnPacketUpdateEtc((MSG_STANDARD*)buf);
        break;
    case 0x3AF:
        return OnPacketUpdateCoin(reinterpret_cast<MSG_STANDARDPARM*>(buf));
        break;
    case 0x1CF:
        return OnPacketUpdateRMB(reinterpret_cast<MSG_STANDARDPARM*>(buf));
        break;
    case MSG_Trade_Opcode:
        return OnPacketTrade(reinterpret_cast<MSG_Trade*>(buf));
        break;
    case MSG_CloseTrade_Opcode:
        return OnPacketQuitTrade((MSG_STANDARD*)buf);
        break;
    case MSG_UpdateCarry_Opcode:
        return OnPacketCarry(reinterpret_cast<MSG_Carry*>(buf));
        break;
    case MSG_CNFCheck_Opcode:
        return OnPacketCNFCheck((MSG_STANDARD*)buf);
        break;
    case MSG_SetClan_Opcode:
        return OnPacketSetClan(reinterpret_cast<MSG_STANDARDPARM*>(buf));
        break;
    case MSG_ReqRanking_Opcode:
        return OnPacketReqRanking(reinterpret_cast<MSG_STANDARDPARM2*>(buf));
        break;
    case MSG_SendCastleState2_Opcode:
        return OnPacketVisualEffect((MSG_STANDARD*)buf);
        break;
    default:
        break;    
    }

    return 0;
}

int TMHuman::OnPacketMove(MSG_Action* pAction)
{
    if (pAction == nullptr)
        return 0;

    if (m_cDie == 1)
        return 1;

    TMFieldScene* pFScene = (g_pCurrentScene && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        ? static_cast<TMFieldScene*>(g_pCurrentScene)
        : nullptr;

    TmHumanMoveStateC st{};
    st.is_dead = static_cast<uint8_t>(m_cDie == 1);
    st.is_my_human = static_cast<uint8_t>(g_pCurrentScene && g_pCurrentScene->m_pMyHuman == this);
    st.is_field_scene = static_cast<uint8_t>(pFScene != nullptr);
    st.only_move = m_cOnlyMove;
    st.same_height = m_cSameHeight;
    st.sliding = m_bSliding;
    st.max_speed = m_fMaxSpeed;
    st.last_route_index = m_nLastRouteIndex;
    st.progress_rate = m_fProgressRate;
    st.target_x = m_vecTargetPos.x;
    st.target_y = m_vecTargetPos.y;
    st.max_route_index = m_nMaxRouteIndex;
    memcpy(st.route_bytes, m_cRouteBuffer, sizeof(st.route_bytes));
    memcpy(st.route_table, m_vecRouteBuffer, sizeof(st.route_table));

    int32_t moveStop4[4] = {
        pFScene ? pFScene->m_stMoveStop.LastX : 0,
        pFScene ? pFScene->m_stMoveStop.LastY : 0,
        pFScene ? pFScene->m_stMoveStop.NextX : 0,
        pFScene ? pFScene->m_stMoveStop.NextY : 0,
    };
    const int8_t* hmap = g_pCurrentScene ? reinterpret_cast<const int8_t*>(g_pCurrentScene->m_HeightMapData) : nullptr;

    const int32_t shouldMove = tmclient_scene_apply_packet_move(
        &st,
        pAction->PosX,
        pAction->PosY,
        pAction->Effect,
        pAction->Speed,
        reinterpret_cast<const uint8_t*>(pAction->Route),
        pAction->TargetX,
        pAction->TargetY,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        hmap,
        moveStop4);

    m_cOnlyMove = st.only_move;
    m_cSameHeight = st.same_height;
    m_bSliding = st.sliding;
    m_fMaxSpeed = st.max_speed;
    m_vecTargetPos.x = st.target_x;
    m_vecTargetPos.y = st.target_y;
    m_nMaxRouteIndex = st.max_route_index;
    memcpy(m_cRouteBuffer, st.route_bytes, sizeof(m_cRouteBuffer));
    memcpy(m_vecRouteBuffer, st.route_table, sizeof(m_vecRouteBuffer));

    if (pFScene)
    {
        pFScene->m_stMoveStop.LastX = moveStop4[0];
        pFScene->m_stMoveStop.LastY = moveStop4[1];
        pFScene->m_stMoveStop.NextX = moveStop4[2];
        pFScene->m_stMoveStop.NextY = moveStop4[3];
    }

    if (shouldMove)
    {
        MoveTo(m_vecRouteBuffer[1]);
        m_fMoveToAngle = m_fAngle;
        m_dwStartMoveTime = g_pTimerManager->GetServerTime();
    }

    return 1;
}

int TMHuman::OnPacketChaosCube(MSG_Action* pAction)
{
    m_cSameHeight = 1;
    m_vecStartPos.x = (int)m_vecPosition.x;
    m_vecStartPos.y = (int)m_vecPosition.y;
    m_vecTargetPos.x = pAction->TargetX;
    m_vecTargetPos.y = pAction->TargetY;

    for (int i = 0; i < 48; ++i)
    {
        m_vecRouteBuffer[i].x = (float)pAction->TargetX + 0.5f;
        m_vecRouteBuffer[i].y = (float)pAction->TargetY + 0.5f;
    }

    if (g_pCurrentScene->m_pMyHuman == this)
    {
        auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        {
            pScene->m_vecMyNext.x = pAction->TargetX;
            pScene->m_vecMyNext.y = pAction->TargetY;
            pScene->m_stMoveStop.NextX = pAction->TargetX;
            pScene->m_stMoveStop.NextY = pAction->TargetY;
        }

        m_LastSendTargetPos.x = pAction->TargetX;
        m_LastSendTargetPos.y = pAction->TargetY;
    }

    m_dwStartMoveTime = g_pTimerManager->GetServerTime();
    return 1;

}

int TMHuman::OnPacketIllusion(MSG_STANDARD* pStd)
{
    auto pAction = (MSG_Action*)pStd;
    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    if (!m_cHide && pStd->Type == MSG_Action2_Opcode)
    {
        g_pObjectManager->m_stMobData.CurrentScore.Mp -= g_pSpell[73].ManaSpent;
        bool bExpand = false;
        if (m_nClass == 4 || m_nClass == 8)
            bExpand = true;

        auto pEffect = new TMEffectSkinMesh(m_nSkinMeshType, TMVector3(0.0f, 0.0f, 0.0f), TMVector3(0.0f, 0.0f, 0.0f), 0, nullptr);

        if (m_cMount > 0 && m_pMount)
        {
            pEffect->m_nSkinMeshType = m_nMountSkinMeshType;
            memcpy(&pEffect->m_stLookInfo, &m_stMountLook, sizeof(m_stMountLook));
            pEffect->m_nSkinMeshType2 = m_nSkinMeshType;
            memcpy(&pEffect->m_stLookInfo2, &m_stLookInfo, sizeof(m_stLookInfo));
        }
        else
        {
            memcpy(&pEffect->m_stLookInfo, &m_stLookInfo, sizeof(m_stLookInfo));
        }

        pEffect->m_StartColor.r = 1.0f;
        pEffect->m_StartColor.g = 1.0f;
        pEffect->m_StartColor.b = 1.0f;
        pEffect->m_fScale = m_fScale;
        pEffect->InitObject(bExpand);
        pEffect->m_nFade = 1;
        pEffect->m_dwLifeTime = 3000;
        pEffect->InitPosition(m_vecPosition.x, m_fHeight + 0.1f, m_vecPosition.y);

        if (m_cMount > 0 && m_pMount)
        {
            if (pEffect->m_pSkinMesh)
                pEffect->m_pSkinMesh->SetAnimation(MeshManager::m_sAnimationArray[m_nSkinMeshType][m_nWeaponTypeIndex][g_MobAniTable[m_nMountSkinMeshType].dwAniTable[(int)m_eMotion]]);
            if (pEffect->m_pSkinMesh2)
                pEffect->m_pSkinMesh2->SetAnimation(MeshManager::m_sAnimationArray[m_nSkinMeshType][m_nWeaponTypeIndex][g_MobAniTable[m_nSkinMeshType].dwAniTable[(int)m_eMotion + 28]]);
        }
        else
        {
            pEffect->m_pSkinMesh->SetAnimation(MeshManager::m_sAnimationArray[m_nSkinMeshType][m_nWeaponTypeIndex][g_MobAniTable[m_nSkinMeshType].dwAniTable[(int)m_eMotion]]);
        }

        pEffect->m_fStartAngle = m_fAngle;
        pEffect->m_fAngle = pEffect->m_fStartAngle;
        if (m_nWeaponTypeL != 101)
            pEffect->m_fAngle = m_fAngle + D3DXToRadian(360);
        pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        pEffect->m_nMotionType = 0;

        g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
    }
    else if (!m_cHide && pAction->Effect != 5)
    {
        int nType = 1;
        if (pAction->Effect == 6)
            nType = 2;

        auto pPortal = new TMSkillTownPortal(TMVector3(m_vecPosition.x,
            m_fHeight + 0.050000001f, m_vecPosition.y), nType);

        g_pCurrentScene->m_pEffectContainer->AddChild(pPortal);
        _dwAttackDelay = g_pTimerManager->GetRealTime();
    }
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        auto pCamera = g_pObjectManager->m_pCamera;
        bool bDestIsDungeon = false;
        bool bNowIsDungeon = false;

        if ((int)pAction->TargetY >> 7 > 25)
        {
            bDestIsDungeon = true;
            pScene->m_bIsDungeon = 1;
        }
        else
            pScene->m_bIsDungeon = 0;

        if ((int)m_vecPosition.y >> 7 > 25)
            bNowIsDungeon = true;

        if (bDestIsDungeon == 1 && !bNowIsDungeon)
        {
            pCamera->m_fMaxCamLen = 11.0f;
            if (pCamera->m_fSightLength > 11.0f)
                pCamera->m_fSightLength = 11.0f;
        }
        else if (bNowIsDungeon == 1 && !bDestIsDungeon)
        {
            pCamera->m_fMaxCamLen = 15.0f;
            pCamera->m_fSightLength = pCamera->m_fSightLength + 4.0f;
            if (pCamera->m_fSightLength > 15.0f)
                pCamera->m_fSightLength = 15.0f;
        }
        if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        {
            int nNowX = (int)m_vecPosition.x;
            int nNowY = (int)m_vecPosition.y;
            bool bQuestEnd = false;
            bool bQuestStart = false;

            bQuestStart = nNowX >> 7 == 25
                && nNowY >> 7 == 13
                && (int)pAction->TargetX >> 7 >= 26
                && (int)pAction->TargetX >> 7 <= 30
                && (int)pAction->TargetY >> 7 >= 8
                && (int)pAction->TargetY >> 7 <= 12;

            if (bQuestStart)
                pScene->SetQuestStatus(1);
            else if (bQuestEnd == 1)
                pScene->SetQuestStatus(0);

            pScene->m_vecMyNext.x = pAction->TargetX;
            pScene->m_vecMyNext.y = pAction->TargetY;
            pScene->m_stMoveStop.NextX = pAction->TargetX;
            pScene->m_stMoveStop.NextY = pAction->TargetY;
        }
        m_LastSendTargetPos.x = pAction->TargetX;
        m_LastSendTargetPos.y = pAction->TargetY;
    }

    TMVector2 vecPosition{ (float)pAction->TargetX + 0.5f, (float)pAction->TargetY + 0.5f };

    InitPosition(vecPosition.x, static_cast<float>(pScene->GroundGetMask(vecPosition)), vecPosition.y);

    if (pScene->m_pMyHuman != this)
    {
        m_LastSendTargetPos.x = pAction->TargetX;
        m_LastSendTargetPos.y = pAction->TargetY;
    }
    else if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
    {
        pScene->m_vecMyNext.x = pAction->TargetX;
        pScene->m_vecMyNext.y = pAction->TargetY;
        pScene->m_stMoveStop.NextX = pAction->TargetX;
        pScene->m_stMoveStop.NextY = pAction->TargetY;
    }

    m_cDie = 0;
    if (!m_cHide && pAction->Effect != 5 && pStd->Type != 872)
    {
        if (m_nClass != 1 && m_nClass != 2 && m_nClass != 4 && m_nClass != 8 && m_nClass != 26)
        {
            auto pEffect = new TMEffectStart(
                TMVector3((float)pAction->TargetX + 0.5f, ((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) + 0.05f, (float)pAction->TargetY + 0.5f),
                1, nullptr);

            pScene->m_pEffectContainer->AddChild(pEffect);
        }
        else
        {
            auto pEffect = new TMEffectStart(
                TMVector3((float)pAction->TargetX + 0.5f, ((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) + 0.05f, (float)pAction->TargetY + 0.5f),
                0, nullptr);

            pScene->m_pEffectContainer->AddChild(pEffect);
        }

        if (g_pObjectManager->m_pCamera->m_pFocusedObject == this)
            GetSoundAndPlay(151, 0, 0);

        int nType = 1;
        if (pAction->Effect == 6)
            nType = 2;

        if (pAction->Effect == 6 && m_nClass == 62 && m_stLookInfo.FaceMesh == 2)
        {
            InitPosition(m_vecPosition.x, ((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) - 2.0f, m_vecPosition.y);
            TMVector3 vecPos{ m_vecPosition.x, ((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) + 0.2f, m_vecPosition.y };

            auto pJudgement = new TMSkillJudgement(vecPos, 4, 0.1f);

            pScene->m_pEffectContainer->AddChild(pJudgement);
        }
        else
        {
            auto pPartal = new TMSkillTownPortal(
                TMVector3((float)pAction->TargetX + 0.5f, ((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) + 0.05f, (float)pAction->TargetY + 0.5f),
                nType);

            pScene->m_pEffectContainer->AddChild(pPartal);
        }
    }

    if (pScene->m_pMyHuman == this)
    {
        auto pCamera = g_pObjectManager->m_pCamera;
        auto fHAngle = pCamera->m_fHorizonAngle;
        
        pScene->Warp();
        if (pStd->Type == MSG_Action2_Opcode)
            pCamera->m_fHorizonAngle = fHAngle;
        if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
            pScene->m_bLastMyAttr = BASE_GetAttr(pAction->TargetX, pAction->TargetY);

        InitPosition(vecPosition.x,
            (float)pScene->GroundGetMask(vecPosition) * 0.1f,
            vecPosition.y);
    }
    if (pStd->Type == MSG_Action2_Opcode)
    {
        SetAnimation(ECHAR_MOTION::ECMOTION_STAND02, 0);
        if (g_pObjectManager->m_pCamera->m_pFocusedObject == this)
            GetSoundAndPlay(175, 0, 0);
    }
    else
    {
        SetAnimation(ECHAR_MOTION::ECMOTION_LEVELUP, 0);
        if (!m_cHide)
        {
            auto pLevelUp = new TMEffectLevelUp(TMVector3(m_vecPosition.x, m_fHeight, m_vecPosition.y), 0);
            pScene->m_pEffectContainer->AddChild(pLevelUp);

            if (!m_cSummons)
            {
                auto pPortal = new TMSkillTownPortal(
                    TMVector3((float)pAction->TargetX + 0.5f, ((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) + 0.05f, (float)pAction->TargetY + 0.5f),
                    1);

                pScene->m_pEffectContainer->AddChild(pPortal);
            }
        }
    }

    m_bIgnoreHeight = 0;    
    if (pScene && pScene->m_pMyHuman == this && pScene->m_bAirMove == 1)
        pScene->AirMove_End();

    return 1;
}

int TMHuman::OnPacketFireWork(MSG_Motion* pStd)
{
	if (pStd->Motion == 100)
	{
		auto pFireWork = new TMEffectFireWork({ m_vecPosition.x, m_fHeight + 5.0f, m_vecPosition.y }, pStd->Parm);
		if (g_pCurrentScene->m_pEffectContainer)
			g_pCurrentScene->m_pEffectContainer->AddChild(pFireWork);
		return 1;
	}
	else if (pStd->Parm == 1)
	{
		if (m_nClass == 36 || m_nClass == 37)
			return 1;
		if (m_nClass == 39)
		{
			if (!(rand() % 2))
			{
				pStd->Motion = 16;
				if (m_bVisible == 1)
					GetSoundAndPlay(267, 0, 0);
			}

			SetMotion((ECHAR_MOTION)pStd->Motion, pStd->Direction);
			return 1;
		}
		if (m_nClass == 56 && !m_stLookInfo.FaceMesh)
		{
			SetMotion((ECHAR_MOTION)pStd->Motion, pStd->Direction);
			return 1;
		}
		if (m_nSkinMeshType == 0 || m_nSkinMeshType == 1 || m_nSkinMeshType == 21 || m_nSkinMeshType == 3)
		{
			SetMotion((ECHAR_MOTION)pStd->Motion, pStd->Direction);
			if (m_nClass == 4 && m_stLookInfo.FaceMesh == 15 && m_bVisible == 1)
				GetSoundAndPlay(300, 0, 0);

			return 1;
		}

		return 1;
	}

	if (pStd->Parm == 2)
		m_cDie = 0;
	if (pStd->Parm == 3)
	{
		auto pLevelUp = new TMEffectLevelUp({ m_vecPosition.x, m_fHeight, m_vecPosition.y }, 0);
		if (g_pCurrentScene->m_pEffectContainer)
			g_pCurrentScene->m_pEffectContainer->AddChild(pLevelUp);
	}
	if (pStd->Motion < 256)
	{
		if (g_pObjectManager->m_dwCharID == pStd->Header.ID)
			m_SendeMotion = ECHAR_MOTION::ECMOTION_NONE;

		auto eMotion = pStd->Motion;
		if ((m_dwID > 0 && m_dwID < 1000) &&
			(m_nSkinMeshType == 3 || m_nSkinMeshType == 8 || m_nSkinMeshType == 7 || m_nSkinMeshType == 25 || m_nSkinMeshType == 28) &&
			((int)eMotion > 14 && (int)eMotion < 25 || eMotion == 13))
		{
			eMotion -= 14;
		}

		SetMotion((ECHAR_MOTION)eMotion, pStd->Direction);
	}

	return 1;
}

int TMHuman::OnPacketPremiumFireWork(MSG_STANDARD* pStd)
{
	return 0;
}

int TMHuman::OnPacketRemoveMob(MSG_STANDARD* pStd)
{
    auto pRemoveMob = (MSG_RemoveMob*)pStd;
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        if (m_stScore.Hp <= 0 && !m_sFamCount)
            Die();

        return 1;
    }

    auto pScene = g_pCurrentScene;
    auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    if (pFScene && pFScene->m_pPGTPanel->IsVisible() == 1 && pFScene->m_pPGTOver && m_dwID == pFScene->m_pPGTOver->m_dwID)
        pFScene->m_pPGTPanel->SetVisible(0);

    if (pFScene && pFScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
    {
        if (m_dwID == pFScene->m_pGridShop->m_dwMerchantID && pFScene->m_pShopPanel->m_bVisible == 1)
            pFScene->SetVisibleShop(0);
        if (m_dwID == pFScene->m_dwHellStoreID && pFScene->m_pHellgateStore->m_bVisible == 1)
            pFScene->SetVisibleHellGateStore(0);

        if (m_dwID == pFScene->m_stAutoTrade.TargetID)
        {
            auto pPanel = (SPanel*)pFScene->m_pControlContainer->FindControl(646);
            if (pPanel)
            {
                if (pPanel->IsVisible() == 1)
                    pFScene->SetVisibleAutoTrade(0, 0);
            }
        }

        auto pPartyList = pFScene->m_pPartyList;
        if (pPartyList && pPartyList->m_nNumItem < 2 && m_bParty == 1)
        {
            pPartyList->Empty();
            m_bParty = 0;

            SAFE_DELETE(m_pInMiniMap);
            pFScene->m_pMyHuman->m_bParty = 0;
        }
        else if (pPartyList)
        {
            for (int i = 0; i < pPartyList->m_nNumItem; ++i)
            {
                auto pPartyItem = (SListBoxPartyItem*)pPartyList->m_pItemList[i];
                if (pPartyItem->m_dwCharID == m_dwID)
                {
                    auto pNode = g_pObjectManager->GetHumanByID(pPartyItem->m_dwCharID);
                    if (pNode)
                    {
                        pNode->m_bParty = 0;
                        SAFE_DELETE(m_pInMiniMap);
                    }
                    if (pPartyItem->m_nState == 2)
                    {
                        pPartyItem->m_nState = 4;
                        pPartyItem->m_GCText.dwColor = 0xFF777777;
                        pPartyItem->m_GCText.pFont->SetText(pPartyItem->m_GCText.strString, pPartyItem->m_GCText.dwColor, 0);
                    }
                    else if (!pPartyItem->m_nState)
                    {
                        pPartyItem->m_nState = 3;
                        pPartyItem->m_GCText.dwColor = 0xFF777777;
                        pPartyItem->m_GCText.pFont->SetText(pPartyItem->m_GCText.strString, pPartyItem->m_GCText.dwColor, 0);
                    }
                    break;
                }
            }
        }
    }
    if (m_nWillDie == -1)
    {
        if (!pRemoveMob->RemoveType)
        {
            if (g_pCurrentScene->m_pMyHuman != this)
                m_nWillDie = pRemoveMob->RemoveType;

            return 1;
        }
        if (pRemoveMob->RemoveType == 1 || m_nSkinMeshType == 37)
        {
            unsigned int dwServerTime = g_pTimerManager->GetServerTime();
            m_nWillDie = pRemoveMob->RemoveType;
            if (!m_dwDeadTime)
                m_dwDeadTime = dwServerTime;
            m_stScore.Hp = 0;
            Die();
            return 1;
        }
        if (pRemoveMob->RemoveType == 2)
        {
            m_nWillDie = pRemoveMob->RemoveType;

            TMVector3 vecStart{ m_vecPosition.x, (float)((float)pScene->GroundGetMask(m_vecPosition) * 0.1f) + 0.05f, m_vecPosition.y };
            if (!m_cHide)
            {
                if (m_nClass == 1 || m_nClass == 2 || m_nClass == 4 || m_nClass == 8 || m_nClass == 26)
                {
                    auto pEffect = new TMEffectStart(vecStart, 0, 0);
                    pScene->m_pEffectContainer->AddChild(pEffect);

                    auto pEffect2 = new TMEffectBillBoard2(1, 2000, 0.5f, 0.5f, 0.5f, 0.002f, 0);
                    pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect2->m_vecPosition = vecStart;
                    pScene->m_pEffectContainer->AddChild(pEffect2);
                }
                else if (m_nSkinMeshType == 21 || m_nSkinMeshType == 22 || m_nSkinMeshType == 23 || 
                    m_nSkinMeshType == 24 || m_nSkinMeshType == 2 || m_nSkinMeshType == 3 || m_nSkinMeshType == 4)
                {
                    auto pEffect = new TMEffectStart(vecStart, 1, 0);
                    pScene->m_pEffectContainer->AddChild(pEffect);
                }
                else if (m_nSkinMeshType == 20)
                {
                    auto pEffect = new TMEffectStart(vecStart, 1, 0);
                    pScene->m_pEffectContainer->AddChild(pEffect);
                }
            }

            if (!m_dwDeadTime)
                m_dwDeadTime = g_pTimerManager->GetServerTime() + 1000;
            
            if (static_cast<TMHuman*>(g_pObjectManager->m_pCamera->m_pFocusedObject) == this)
            {
                GetSoundAndPlay(4, 0, 0);
            }

            return 1;
        }

        if (m_nWillDie == 3)
        {
            if (g_pCurrentScene->m_pMyHuman != this)
                DelayDelete();

            return 1;
        }

        int nType = 1;

        if (m_dwID <= 0 || m_dwID >= 1000)
            nType = 3;

        if (!m_cHide)
        {
            auto pPortal = new TMSkillTownPortal(TMVector3(m_vecPosition.x, m_fHeight, m_vecPosition.y), nType);
            pScene->m_pEffectContainer->AddChild(pPortal);
        }

        if (pScene->m_pMyHuman != this)
            DelayDelete();
        return 1;
    }

    if (m_nWillDie == 1)
    {
        if (m_nWillDie == 1 && !m_dwDeadTime)
        {
            m_cDie = 0;
            Die();
            if (!m_dwDeadTime)
                m_dwDeadTime = g_pTimerManager->GetServerTime() + 1000;
        }
        return 1;
    }

    if (g_pCurrentScene->m_pMyHuman != this)
        DelayDelete();

    return 1;
}

int TMHuman::OnPacketSendItem(MSG_STANDARD* pStd)
{
    auto pSendItem = reinterpret_cast<MSG_SendItem*>(pStd);

    TMFieldScene* pFScene{};

    if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    if (pFScene)
        pFScene->Bag_View();

    auto pMobData = &g_pObjectManager->m_stMobData;

    if (pFScene && g_pCurrentScene->m_pMyHuman == this)
    {
        if (pSendItem->DestType == 0)
        {
            if (pSendItem->DestPos == 6 && BASE_GetItemAbility(&g_pObjectManager->m_stMobData.Equip[6], EF_WTYPE) == 41)
            {
                m_stLookInfo.RightMesh = 0;
                m_stLookInfo.RightSkin = 0;
            }

            memcpy(&pMobData->Equip[pSendItem->DestPos], &pSendItem->Item, sizeof(STRUCT_ITEM));

            if (pSendItem->DestPos)
                memcpy(&g_pObjectManager->m_stSelCharData.Equip[g_pObjectManager->m_cCharacterSlot][pSendItem->DestPos], &pSendItem->Item, sizeof(STRUCT_ITEM));

            SGridControl* pGridEquip[16]{};

            pGridEquip[1] = pFScene->m_pGridHelm;
            pGridEquip[2] = pFScene->m_pGridCoat;
            pGridEquip[3] = pFScene->m_pGridPants;
            pGridEquip[4] = pFScene->m_pGridGloves;
            pGridEquip[5] = pFScene->m_pGridBoots;
            pGridEquip[6] = pFScene->m_pGridLeft;
            pGridEquip[7] = pFScene->m_pGridRight;
            pGridEquip[8] = pFScene->m_pGridRing;
            pGridEquip[9] = pFScene->m_pGridNecklace;
            pGridEquip[10] = pFScene->m_pGridOrb;
            pGridEquip[11] = pFScene->m_pGridCabuncle;
            pGridEquip[12] = pFScene->m_pGridGuild;
            pGridEquip[13] = pFScene->m_pGridEvent;
            pGridEquip[14] = pFScene->m_pGridDRing;
            pGridEquip[15] = pFScene->m_pGridMantua;

            if (pSendItem->DestPos > 0 && pSendItem->DestPos < 16)
            {
                if (pGridEquip[pSendItem->DestPos] != nullptr)
                {
                    SGridControlItem* pItem = pGridEquip[pSendItem->DestPos]->PickupItem(0, 0);

                    if (g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pItem)
                        g_pCursor->m_pAttachedItem = nullptr;

                    delete pItem;
                }

                if (pSendItem->Item.sIndex > 0)
                {
                    auto pstItem = new STRUCT_ITEM();

                    if (pstItem)
                    {
                        memcpy(pstItem, &pMobData->Equip[pSendItem->DestPos], sizeof(STRUCT_ITEM));

                        auto pItem = new SGridControlItem(0, pstItem, 0.0f, 0.0f);

                        if (pItem)
                        {
                            if (pGridEquip[pSendItem->DestPos])
                            {
                                pGridEquip[pSendItem->DestPos]->Empty();
                                pGridEquip[pSendItem->DestPos]->AddItem(pItem, 0, 0);
                            }
                        }
                    }
                }
            }
        }
        else if (pSendItem->DestType == 1)
        {
            int32_t Page = 0, CellIndexX = 0, CellIndexY = 0;
            if (tmclient_scene_validate_slot_bank(1, pSendItem->DestPos, &Page, &CellIndexX, &CellIndexY) == 2)
            {
                memcpy(&pMobData->Carry[pSendItem->DestPos], &pSendItem->Item, sizeof(STRUCT_ITEM));
                memcpy(g_pObjectManager->m_stMobData.Carry, pMobData->Carry, sizeof(g_pObjectManager->m_stMobData.Carry));

                SGridControl* pGrid = pFScene->m_pGridInvList[Page];
                SGridControlItem* pOldGridItem = pGrid->PickupAtItem(CellIndexX, CellIndexY);
                if (g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pOldGridItem)
                    g_pCursor->DetachItem();
                delete pOldGridItem;

                if (pSendItem->Item.sIndex > 0)
                {
                    auto pstItem = new STRUCT_ITEM();
                    if (pstItem)
                    {
                        memcpy(pstItem, &pSendItem->Item, sizeof(STRUCT_ITEM));
                        auto pItem = new SGridControlItem(0, pstItem, 0.0f, 0.0f);
                        if (pItem)
                            pGrid->AddItem(pItem, CellIndexX, CellIndexY);
                    }
                }
            }
        }
        else if (pSendItem->DestType == 2)
        {
            int32_t Page = 0, CellIndexX = 0, CellIndexY = 0;
            if (tmclient_scene_validate_slot_bank(2, pSendItem->DestPos, &Page, &CellIndexX, &CellIndexY) == 3)
            {
                memcpy(&g_pObjectManager->m_stItemCargo[pSendItem->DestPos], &pSendItem->Item, sizeof(STRUCT_ITEM));
                auto pGrid = pFScene->m_pCargoGridList[Page];
                SGridControlItem* pOldGridItem = pGrid->PickupAtItem(CellIndexX, CellIndexY);
                if (g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pOldGridItem)
                    g_pCursor->DetachItem();
                delete pOldGridItem;

                if (pSendItem->Item.sIndex > 0)
                {
                    auto pstItem = new STRUCT_ITEM();
                    if (pstItem)
                    {
                        memcpy(pstItem, &pSendItem->Item, sizeof(STRUCT_ITEM));
                        auto pItem = new SGridControlItem(0, pstItem, 0.0f, 0.0f);
                        if (pItem)
                            pGrid->AddItem(pItem, CellIndexX, CellIndexY);
                    }
                }
            }
        }
    }

    SetPacketMOBItem(pMobData);
    SetCharHeight(static_cast<float>(m_stScore.Con));
    SetRace(pMobData->Equip[0].sIndex);

    if (m_nWeaponTypeL == 41)
    {
        m_stLookInfo.RightMesh = m_stLookInfo.LeftMesh;
        m_stLookInfo.RightSkin = m_stLookInfo.LeftSkin;
        m_stSancInfo.Sanc6 = m_stSancInfo.Sanc7;
        m_stSancInfo.Legend6 = m_stSancInfo.Legend7;
    }

    InitObject();
    CheckWeapon(pMobData->Equip[6].sIndex, pMobData->Equip[7].sIndex);
    InitAngle(0, m_fAngle, 0);

    if (m_cMount == 1)
    {
        int nMountHP = BASE_GetItemAbility(&pMobData->Equip[14], EF_MOUNTHP);

        m_pMountHPBar->SetCurrentProgress(nMountHP);

        if (pFScene)
        {
            pFScene->m_pMHPBar->SetCurrentProgress(nMountHP);

            char szMHP[32]{};
            sprintf_s(szMHP, "%d", nMountHP);

            pFScene->m_pCurrentMHPText->SetText(szMHP, 0);
        }
    }

    if (pFScene)
        pFScene->UpdateScoreUI(0);

    SGridControl::m_sLastMouseOverIndex = -1;
    return 1;
}

int TMHuman::OnPacketUpdateEquip(MSG_STANDARD* pStd)
{
    auto pEquip = reinterpret_cast<MSG_UpdateEquip*>(pStd);
    STRUCT_ITEM item{};
    item.sIndex = pEquip->sEquip[0] & 0xFFF;

    TMEffectParticle* pParticle = nullptr;
    if (m_stLookInfo.FaceMesh != g_pItemList[item.sIndex].nIndexMesh || BASE_GetItemAbility(&item, EF_CLASS) != m_nClass)
        pParticle = new TMEffectParticle(TMVector3{ m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y }, 1, 3, 3.0f, 0, 1, 56, 1.0f, 1, TMVector3{}, 1000u);

    if (pParticle)
        g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);

    if (g_pSoundManager && g_pSoundManager->GetSoundData(158))
        g_pSoundManager->GetSoundData(158)->Play();

    auto pLightMap = new TMShade(4, 7, 1.0f);

    if (pLightMap)
    {
        pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        pLightMap->SetPosition(m_vecPosition);
        pLightMap->m_dwLifeTime = 3000;
        pLightMap->SetColor(0xAAAAAAAA);
        g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
    }

    SetAnimation(ECHAR_MOTION::ECMOTION_LEVELUP, 0);

    if (!m_cHide)
    {
        auto pLevelUp = new TMEffectLevelUp(TMVector3{ m_vecPosition.x, m_fHeight, m_vecPosition.y }, 0);

        if (pLevelUp)
            g_pCurrentScene->m_pEffectContainer->AddChild(pLevelUp);
    }

    if (g_pCurrentScene->m_pMyHuman == this)
    {
        auto pMobData = &g_pObjectManager->m_stMobData;
        g_pObjectManager->m_stMobData.Equip[0].sIndex = pEquip->sEquip[0] & 0xFFF;

        if (m_cMount == 1)
        {
            int nMountHP = BASE_GetItemAbility(&pMobData->Equip[14], EF_MOUNTHP);
            m_pMountHPBar->SetCurrentProgress(nMountHP);
            auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
            if (g_pCurrentScene)
            {
                pFScene->m_pMHPBar->SetCurrentProgress(nMountHP);
                char szMHP[32] = { 0 };
                sprintf_s(szMHP, "%d", nMountHP);

                pFScene->m_pCurrentMHPText->SetText(szMHP, 0);
            }
        }
    }

    SetPacketEquipItem(pEquip->sEquip);

    if (pEquip->sEquip[14] & 0xFFF && ((pEquip->sEquip[14] & 0xFFF) < 3980) || (pEquip->sEquip[14] & 0xFFF) >= 3999)
        SetMountCostume(pEquip->Equip2[14]);

    SetColorItem(pEquip->Equip2);
    float fCon = static_cast<float>(m_stScore.Con);

    SetCharHeight(fCon);
    SetRace(pEquip->sEquip[0] & 0xFFF);

    tmclient_scene_mirror_dual_wield(
        reinterpret_cast<const uint8_t*>(g_pItemList),
        static_cast<int16_t>(pEquip->sEquip[6] & 0xFFF),
        &m_stLookInfo,
        &m_stSancInfo);

    InitObject();

    CheckWeapon(pEquip->sEquip[6] & 0xFFF, pEquip->sEquip[7] & 0xFFF);
    InitAngle(0.0f, m_fAngle, 0.0f);

    TMFieldScene* pScene = nullptr;
    if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        pScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    if (pScene)
        pScene->UpdateScoreUI(0);

    SGridControl::m_sLastMouseOverIndex = -1;
	return 1;
}

int TMHuman::OnPacketUpdateAffect(MSG_STANDARD* pStd)
{
    auto pUpdateAffect = reinterpret_cast<MSG_UpdateAffect*>(pStd);

    TMFieldScene* pFScene{};
    if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    if (pFScene && g_pCurrentScene->m_pMyHuman == this)
    {
        unsigned int dwServerTime = g_pTimerManager->GetServerTime();
        TmHumanAffectFlagsC flags{};
        const int32_t sendDay = tmclient_scene_update_affect(
            pUpdateAffect->Affect,
            m_stAffect,
            reinterpret_cast<uint32_t*>(pFScene->m_dwStartAffectTime),
            &flags,
            dwServerTime,
            pFScene->m_nYear,
            pFScene->m_nDays,
            reinterpret_cast<uint32_t*>(&pFScene->m_dwEventTime));

        m_DilpunchJewel = flags.dilpunch_jewel;
        m_MoonlightJewel = flags.moonlight_jewel;
        m_JewelGlasses = flags.jewel_glasses;
        m_BloodJewel = flags.blood_jewel;
        m_RedJewel = flags.red_jewel;

        if (sendDay)
        {
            MSG_MessageWhisper stWhisper{};
            stWhisper.Header.ID = g_pObjectManager->m_dwCharID;
            stWhisper.Header.Type = MSG_MessageWhisper_Opcode;
            sprintf_s(stWhisper.MobName, "day");
            SendOneMessage((char*)&stWhisper, sizeof(stWhisper));
        }

        pFScene->UpdateScoreUI(1u);
    }
    return 1;
}

int TMHuman::OnPacketUpdateScore(MSG_STANDARD* pStd)
{
    auto pUpdateScore = reinterpret_cast<MSG_UpdateScore*>(pStd);

    if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        static_cast<TMFieldScene*>(g_pCurrentScene)->Bag_View();

    m_cHide = m_dwID < 1000 == 1 && pUpdateScore->Score.Merchant & 1;
    
    if (m_dwID >= 1000 && pUpdateScore->ReqHp == 1)
    {
        TMHuman* pHuman = g_pObjectManager->GetHumanByID(m_dwID);

        if (pHuman != nullptr)
        {
            pHuman->m_BigHp = pHuman->m_usHP;
            pHuman->m_MaxBigHp = pHuman->m_usHP;
        }
    }

    TMFieldScene* pFScene{};

    if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    if (pFScene == nullptr)
        return 1;

    SListBox* pPartyList = pFScene->m_pPartyList;

    if (pPartyList != nullptr)
    {
        for (int i = 0; i < pPartyList->m_nNumItem; ++i)
        {
            auto pPartyItem = static_cast<SListBoxPartyItem*>(pPartyList->m_pItemList[i]);
            if (pPartyItem->m_dwCharID == m_dwID)
            {
                char szVal[32]{};

                sprintf_s(szVal, "%d", pUpdateScore->Score.Level + 1);

                pPartyItem->m_pLevelText->SetText(szVal, 0);

                if (pUpdateScore->Score.Hp > pUpdateScore->Score.MaxHp)
                    pUpdateScore->Score.Hp = pUpdateScore->Score.MaxHp;

                pPartyItem->m_pHpProgress->SetMaxProgress(pUpdateScore->Score.MaxHp);
                pPartyItem->m_pHpProgress->SetCurrentProgress(pUpdateScore->Score.Hp);
                break;
            }
        }
    }

    memcpy(&m_stScore, &pUpdateScore->Score, sizeof(m_stScore));

    if (g_pCurrentScene && g_pCurrentScene->m_pMyHuman == this)
    {
        if (g_pObjectManager->m_stMobData.CurrentScore.Level < pUpdateScore->Score.Level && Is2stClass() == 2)
        {
            auto pMobData = &g_pObjectManager->m_stMobData;
            if (pFScene->m_pLevelQuest[pMobData->CurrentScore.Level + 1])
            {
                if (g_nBattleMaster % 10 >= 6 && pUpdateScore->Score.Level >= 350 || g_nBattleMaster % 10 < 6 && pUpdateScore->Score.Level < 350)
                {
                    pFScene->m_pQuestMemo->SetVisible(1);

                    DWORD dwCol = 0xFFAAAAFF;

                    char szStr[128]{};

                    if (pFScene->m_pLevelQuest[pMobData->CurrentScore.Level + 1] == 100)
                        dwCol = pFScene->LoadMsgText4(
                            szStr,
                            sizeof szStr,
                            "UI\\QuestMessage.txt",
                            pMobData->CurrentScore.Level + 2,
                            pMobData->Equip[0].sIndex % 10);
                    else
                        sprintf_s(szStr, g_pMessageStringTable[307]);

                    if (dwCol != 0xFF000000)
                    {
                        pFScene->m_pMessagePanel->SetMessage(szStr, 3000);

                        auto pItem = new SListBoxItem(szStr, dwCol, 0.0f, 0.0f, 280.0f, 16.0f, 0, 0x77777777u, 1u, 0);
                        
                        if (pItem)
                            pFScene->m_pChatListnotice->AddItem(pItem);
                    }
                }
            }
        }
        memcpy(&g_pObjectManager->m_stMobData.CurrentScore, &pUpdateScore->Score, sizeof(STRUCT_SCORE));
        m_sGuildLevel = static_cast<unsigned char>(g_pObjectManager->m_stMobData.GuildLevel);
        g_pObjectManager->m_stMobData.Magic = static_cast<char>(pUpdateScore->Magic);
    }

    unsigned short usGuild = pUpdateScore->Guild;

    m_usGuild = usGuild;

    if (usGuild)
    {
        m_stGuildMark.bHideGuildmark = 0;
        m_stGuildMark.nGuild = usGuild & 0xFFF;
        m_stGuildMark.nSubGuild = BASE_GetSubGuild(m_sGuildLevel);
        m_stGuildMark.nGuildChannel = ((int)usGuild >> 12) & 0xF;
        m_stGuildMark.sGuildIndex = m_sGuildLevel;
        
        if (pFScene && !m_pAutoTradeDesc->IsVisible())
            pFScene->Guildmark_Create(&m_stGuildMark);
    }
    else
    {
        m_stGuildMark.bHideGuildmark = 1;
        m_stGuildMark.pGuildMark->SetVisible(0);
    }

    SetCharHeight(static_cast<float>(m_stScore.Con));

    if (m_nClass == 40)
        m_fScale *= (((float)m_stScore.Special[3] * 0.003f) + 1.0f);

    if (pFScene && g_pCurrentScene->m_pMyHuman == this)
    {
        DWORD dwServerTime = g_pTimerManager->GetServerTime();

        for (int l = 0; l < 32; ++l)
        {
            if ((((m_usAffect[l] & 0xFF) - 1) * 8
                + 4
                - (dwServerTime - pFScene->m_dwStartAffectTime[l]) / 1000)
                / 8 != (pUpdateScore->Affect[l] & 0xFF)
                || (int)m_usAffect[l] >> 8 != (int)pUpdateScore->Affect[l] >> 8)
            {
                memcpy(&m_usAffect[l], &pUpdateScore->Affect[l], sizeof(m_usAffect[l]));
                pFScene->m_dwStartAffectTime[l] = dwServerTime;
            }
        }
    }
    else
    {
        memcpy(m_usAffect, pUpdateScore->Affect, sizeof(m_usAffect));
    }

    if (this == g_pCurrentScene->m_pMyHuman)
    {
        g_pObjectManager->m_stMobData.Critical = pUpdateScore->Critical;
        g_pObjectManager->m_stMobData.SaveMana = pUpdateScore->SaveMana;
    }

    char oldShaow = m_cShadow;
    CheckAffect();
    UpdateScore(pUpdateScore->GuildLevel);

    if (this == g_pCurrentScene->m_pMyHuman && pFScene)
    {
        if (!m_cOnlyMove)
            SetSpeed(pFScene->m_bMountDead);
    }
    else if (!m_cOnlyMove)
    {
        SetSpeed(0);
    }

    if (g_pCurrentScene->m_pMyHuman == this)
    {
        auto pMobData = &g_pObjectManager->m_stMobData;

        memcpy(pMobData->Resist, pUpdateScore->Resist, sizeof(pMobData->Resist));

        g_pObjectManager->m_stSelCharData.Guild[g_pObjectManager->m_cCharacterSlot] = usGuild;

        if (!usGuild)
            g_pObjectManager->m_usWarGuild = -1;

        memcpy(&pMobData->CurrentScore, &pUpdateScore->Score, sizeof(pMobData->CurrentScore));

        if (m_cMount == 1)
        {
            int nMountHP = BASE_GetItemAbility(&pMobData->Equip[14], EF_MOUNTHP);
            m_pMountHPBar->SetCurrentProgress(nMountHP);
            
            if (pFScene)
            {
                pFScene->m_pMHPBar->SetCurrentProgress(nMountHP);

                if (nMountHP < 0)
                    nMountHP = 0;

                char szMHP[32]{};
                sprintf(szMHP, "%d", nMountHP);
                pFScene->m_pCurrentMHPText->SetText(szMHP, 0);
            }
        }

        if (pFScene)
        {
            pFScene->SetSanc();
            pFScene->m_nReqHP = pUpdateScore->ReqHp;
            pFScene->m_nReqMP = pUpdateScore->ReqMp;
        }

        if (pFScene)
            pFScene->UpdateScoreUI(0);
    }

    if (m_cMount && oldShaow != m_cShadow)
    {
        D3DXVECTOR3 m_vOldAngle{ m_pMount->m_vAngle };

        if (m_cShadow == 1)
        {
            memset(&m_stMountSanc, 0, sizeof(m_stMountSanc));
        }
        else
        {
            m_stMountSanc.Sanc0 = m_stOldMountSanc.Sanc0;
            m_stMountSanc.Sanc4 = m_stOldMountSanc.Sanc4;
            m_stMountSanc.Legend0 = m_stOldMountSanc.Legend0;
            m_stMountSanc.Legend4 = m_stOldMountSanc.Legend4;
        }
        UpdateMount();
        m_pMount->SetAngle(m_vOldAngle);
    }

    m_c8thSkill = pUpdateScore->LearnedSkill;

    if (oldShaow == 1 && !m_cShadow)
    {
        m_stSancInfo.Sanc0 = m_stOldSancInfo.Sanc0;
        m_stSancInfo.Sanc4 = m_stOldSancInfo.Sanc4;
        m_stSancInfo.Legend0 = m_stOldSancInfo.Legend0;
        m_stSancInfo.Legend4 = m_stOldSancInfo.Legend4;
        
        m_stColorInfo.Sanc0 = m_stOldColorInfo.Sanc0;
        m_stColorInfo.Sanc4 = m_stOldColorInfo.Sanc4;
        m_stColorInfo.Legend0 = m_stOldColorInfo.Legend0;
        m_stColorInfo.Legend4 = m_stOldColorInfo.Legend4;

        InitObject();

        if (g_pCurrentScene->m_pMyHuman == this)
        {
            CheckWeapon(
                g_pObjectManager->m_stMobData.Equip[6].sIndex, 
                g_pObjectManager->m_stMobData.Equip[7].sIndex);

            InitAngle(0, m_fAngle, 0);
        }
    }

    return 1;
}

int TMHuman::OnPacketSetHpMp(MSG_SetHpMp* pStd)
{
    if (g_pCurrentScene->GetSceneType() != ESCENE_TYPE::ESCENE_FIELD)
        return 1;

    m_stScore.Hp = pStd->Hp;
    m_stScore.Mp = pStd->Mp;
    
    auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    if (pFScene->m_cAutoAttack == 1 && pFScene->m_pTargetHuman == this && pStd->Hp <= 0)
        pFScene->m_pTargetHuman = 0;
    if (m_stScore.Hp >= m_stScore.MaxHp)
        m_stScore.Hp = m_stScore.MaxHp;

    m_pProgressBar->SetCurrentProgress(m_stScore.Hp);
    SetGuildBattleHPBar(m_stScore.Hp);
    SetGuildBattleLifeCount();

    if (pFScene->m_pMyHuman == this && !pFScene->m_bAirMove)
    {
        pFScene->m_nReqHP = pStd->ReqHp;
        pFScene->m_nReqMP = pStd->ReqMp;
        memcpy(&g_pObjectManager->m_stMobData.CurrentScore, &m_stScore, sizeof(m_stScore));
        if (pFScene->m_pHPBar)
            pFScene->m_pHPBar->SetCurrentProgress(m_stScore.Hp);
        if (pFScene->m_pMPBar)
            pFScene->m_pMPBar->SetCurrentProgress(m_stScore.Mp);

        if (m_pMountHPBar && pFScene->m_pMHPBar && pFScene->m_pMHPBarT)
            pFScene->m_pMHPBar->SetCurrentProgress(m_pMountHPBar->GetCurrentProgress());
        if (pFScene->m_pMainCharName)
            pFScene->m_pMainCharName->SetText(m_szName, 0);
        if (pFScene->m_pCurrentHPText)
        {
            char szHP[32]{};
            sprintf(szHP, "%d", m_stScore.Hp);
            if (pFScene->m_pCurrentHPText)
                pFScene->m_pCurrentHPText->SetText(szHP, 0);
        }
        if (pFScene->m_pMaxHPText)
        {
            char szHP[32]{};
            sprintf(szHP, "/ %d", m_stScore.MaxHp);
            if (pFScene->m_pMaxHPText)
                pFScene->m_pMaxHPText->SetText(szHP, 0);
        }
        if (pFScene->m_pCurrentMPText)
        {
            char szMP[32]{};
            sprintf(szMP, "%d", m_stScore.Mp);
            if (pFScene->m_pCurrentMPText)
                pFScene->m_pCurrentMPText->SetText(szMP, 0);
        }
        if (pFScene->m_pMaxMPText)
        {
            char szMP[32]{};
            sprintf(szMP, "/ %d", m_stScore.MaxMp);
            if (pFScene->m_pMaxMPText)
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
    }
    if (m_stScore.Hp > 0 && (m_cDie == 1 || m_eMotion == ECHAR_MOTION::ECMOTION_DEAD))
    {
        m_cDie = 0;
        SetAnimation(ECHAR_MOTION::ECMOTION_LEVELUP, 0);
    }

    return 1;
}

int TMHuman::OnPacketSetHpDam(MSG_STANDARD* pStd)
{
    auto pSetHpDam = (MSG_SetHpDam*)pStd;
    if (g_pCurrentScene->GetSceneType() != ESCENE_TYPE::ESCENE_FIELD)
        return 1;

    m_stScore.Hp = pSetHpDam->Hp;
    m_pProgressBar->SetCurrentProgress(pSetHpDam->Hp);
    SetGuildBattleHPBar(m_stScore.Hp);
    SetGuildBattleLifeCount();

    TMFont3* pFont = nullptr;
    unsigned int dwColor = 0xFFFFFF00;

    int nTX = 0;
    int nTY = 0;
    if (BASE_Get3DTo2DPos(m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y, &nTX, &nTY))
    {
        char szVal[128]{};

        if (pSetHpDam->Dam < 0)
        {
            if (g_pCurrentScene->m_pMyHuman == this)
            {
                dwColor = 0xFFFF0000;

                pFont = new TMFont3(szVal,
                    nTX,
                    nTY + (int)(RenderDevice::m_fHeightRatio * 80.0f),
                    dwColor,
                    2.0,
                    500,
                    1,
                    1500,
                    0,
                    4);
            }
            else
            {
                pFont = new TMFont3(szVal,
                    nTX,
                    nTY + (int)(RenderDevice::m_fHeightRatio * 80.0f),
                    dwColor,
                    2.0,
                    500,
                    1,
                    1500,
                    0,
                    3);
            }
        }
        else
        {
            dwColor = 0xFF5555FF;
            if (pSetHpDam->Dam)
            {
                sprintf(szVal, "+ %d", pSetHpDam->Dam);
                pFont = new TMFont3(szVal,
                    nTX,
                    nTY + (int)(RenderDevice::m_fHeightRatio * 80.0f),
                    dwColor,
                    2.0f,
                    500,
                    1,
                    1500,
                    0,
                    2);
            }
        }
    }

    auto pScene = g_pCurrentScene;

    BASE_Get3DTo2DPos(m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y, &nTX, &nTY);
    if (pFont)
        pScene->m_pExtraContainer->AddChild(pFont);
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        memcpy(&g_pObjectManager->m_stMobData.CurrentScore, &m_stScore, sizeof(m_stScore));
        auto pCurrentHPText = (SText*)pScene->m_pControlContainer->FindControl(65614);
        auto pHPBar = (SProgressBar*)pScene->m_pControlContainer->FindControl(65621);
        pHPBar->SetCurrentProgress(m_stScore.Hp);
        if (pCurrentHPText)
        {
            char szHP[32]{};
            sprintf(szHP, "%d", m_stScore.Hp);
            pCurrentHPText->SetText(szHP, 0);
        }
    }

    return 1;
}

int TMHuman::OnPacketMessageChat(MSG_STANDARD* pStd)
{
    auto pMsgChat = reinterpret_cast<MSG_MessageChat*>(pStd);

    pMsgChat->String[127] = 0;
    pMsgChat->String[126] = 0;

    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    if (!pScene->m_pChatGeneral)
        return 0;
    if (pScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD && !pScene->m_pChatGeneral->m_bSelected)
        return 1;

    auto pChatList = pScene->m_pChatList;
    int nIndex = 0;

    if (pMsgChat->String[0] == '*')
    {
        nIndex = 1;
        m_dwChatDelayTime = 10000;
    }
    else
        m_dwChatDelayTime = 3000;

    char szMsg[160]{};
    snprintf(szMsg, sizeof(szMsg), "[%s]> %s", m_szName, &pMsgChat->String[nIndex]);

    if (pChatList)
        pChatList->AddWrappedText(szMsg, 0xFFFFFFFF, 280.0f);

    pScene->m_dwChatTime = g_pTimerManager->GetServerTime();

    if (pMsgChat->String[0] != '=' && pMsgChat->String[0] != '-' && pMsgChat->String[0] != '@')
        SetChatMessage(&pMsgChat->String[nIndex]);

    return 1;
}

int TMHuman::OnPacketMessageChat_Index(MSG_STANDARD* pStd)
{
	return 0;
}

int TMHuman::OnPacketMessageChat_Param(MSG_STANDARD* pStd)
{
	return 0;
}

int TMHuman::OnPacketMessageWhisper(MSG_MessageWhisper* pMsg)
{
    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    
    SListBox* pChatList = pScene->m_pChatList;

    pMsg->MobName[15] = 0;
    pMsg->String[127] = 0;
    pMsg->String[126] = 0;

    int nIndex = 0;
    unsigned int dwColor = 0xFFFFFF00;
    int bDrawText = 1;

    char szMsg[160]{};

    if (pMsg->String[0] == '-' && pMsg->Color == 3)
    {
        if (pScene->m_pChatGuild && !pScene->m_pChatGuild->m_bSelected)
            bDrawText = 0;

        dwColor = 0xFFAAFFFF;

        nIndex = 1;
        if (pMsg->String[1] == '-')
        {
            dwColor = 0xFF00FFFF;
            nIndex = 2;
        }

        snprintf(szMsg, sizeof(szMsg), "[%s]> %s", pMsg->MobName, &pMsg->String[nIndex]);
    }
    else if (pMsg->Color == 7)
    {
        dwColor = 0xFFBBBBBB;
        snprintf(szMsg, sizeof(szMsg), "[%s]> %s", pMsg->MobName, pMsg->String);
    }
    else if (pMsg->String[0] == '=')
    {
        if (pScene->m_pPartyList && pScene->m_pPartyList->m_nNumItem > 1)
        {
            dwColor = 0xFFFF99FF;
            nIndex = 1;
        }
        snprintf(szMsg, sizeof(szMsg), "[%s]> %s", pMsg->MobName, &pMsg->String[nIndex]);
    }
    else if (pMsg->String[0] == '@')
    {
        if (pMsg->String[1] == '@')
        {
            dwColor = 0xF0F60AFF;
            nIndex = 2;
        }
        else
        {
            dwColor = 0xFF00AAFF;
            nIndex = 1;
        }
        snprintf(szMsg, sizeof(szMsg), "[%s]> %s", pMsg->MobName, &pMsg->String[nIndex]);
    }
    else if (pMsg->String[0] == '!')
    {
        _SYSTEMTIME sysTime;
        GetLocalTime(&sysTime);

        if (pScene->m_pHelpList[3] != nullptr)
        {
            pScene->m_pHelpList[3]->AddItem(new SListBoxItem(" ", 0xFFFFFFFF, 0.0f, 0.0f, 280.0f, 16.0f, 0, 0x77777777u, 1u, 0));

            char szHeader[128]{};
            snprintf(szHeader, sizeof(szHeader), g_pMessageStringTable[226], pMsg->MobName);

            char szTime[128]{};
            snprintf(szTime, sizeof(szTime), "%s [%02d:%02d:%02d]", szHeader, sysTime.wHour, sysTime.wMinute, sysTime.wSecond);
            pScene->m_pHelpList[3]->AddItem(new SListBoxItem(szTime, 0xFFFFFFFF, 0.0f, 0.0f, 280.0f, 16.0f, 0, 0x77777777u, 1u, 0));

            pScene->m_pHelpList[3]->AddWrappedText(&pMsg->String[1], 0xFFFFFFCC, 280.0f, 56);
        }

        if (pScene->m_pHelpMemo)
            pScene->m_pHelpMemo->SetVisible(1);
        if (g_pObjectManager)
            g_pObjectManager->m_bHasUnreadMemo = 1;

        return 1;
    }
    else
    {
        if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD && pScene->m_pChatWhisper && !pScene->m_pChatWhisper->m_bSelected)
            bDrawText = 0;

        snprintf(szMsg, sizeof(szMsg), "[%s] : %s> %s", pMsg->MobName, m_szName, pMsg->String);
    }

    if (!bDrawText)
        return 1;

    if (pChatList)
        pChatList->AddWrappedText(szMsg, dwColor, 280.0f);

    pScene->m_dwChatTime = g_pTimerManager->GetServerTime();
    return 1;
}

int TMHuman::OnPacketUpdateEtc(MSG_STANDARD* pStd)
{
    auto pUpdateEtc = reinterpret_cast<MSG_UpdateEtc*>(pStd);

    if (g_pCurrentScene->m_pMyHuman == this)
    {
        if (g_pObjectManager->m_stMobData.LearnedSkill != pUpdateEtc->LearnedSkill)
        {
            if (g_pSoundManager)
            {
                auto pSoundData = g_pSoundManager->GetSoundData(31);

                if (pSoundData)
                    pSoundData->Play(0, 0);
            }

            bool bChange{ false };

            for (int i = 0; i < 20; ++i)
            {
                int nBit = (unsigned char)g_pObjectManager->m_cShortSkill[i] - 24 * g_pObjectManager->m_stMobData.Class;
                
                if ((unsigned char)g_pObjectManager->m_cShortSkill[i] >= 96)
                    nBit = g_pObjectManager->m_cShortSkill[i] - 72;

                if (((1 << nBit) & pUpdateEtc->LearnedSkill[0]) != 1 << nBit)
                {
                    if ((unsigned char)g_pObjectManager->m_cShortSkill[i] < 24)
                    {
                        g_pObjectManager->m_cShortSkill[i] = -1;
                        bChange = true;
                    }
                }
            }

            if (bChange)
            {
                MSG_SetShortSkill stSetShortSkill{};
                stSetShortSkill.Header.ID = g_pCurrentScene->m_pMyHuman->m_dwID;
                stSetShortSkill.Header.Type = MSG_SetShortSkill_Opcode;
                
                memcpy(stSetShortSkill.Skill, g_pObjectManager->m_cShortSkill, sizeof(stSetShortSkill.Skill));
                
                for (int j = 0; j < 20; ++j)
                {
                    if (stSetShortSkill.Skill[j] >= 0 && stSetShortSkill.Skill[j] < 96)
                        stSetShortSkill.Skill[j] -= 24 * g_pObjectManager->m_stMobData.Class;

                    else if (stSetShortSkill.Skill[j] >= 105 && stSetShortSkill.Skill[j] < 153)
                        stSetShortSkill.Skill[j] -= 12 * g_pObjectManager->m_stMobData.Class;
                }
                SendOneMessage((char*)&stSetShortSkill, sizeof(stSetShortSkill));
            }
        }
        g_pObjectManager->m_stMobData.LearnedSkill[0] = pUpdateEtc->LearnedSkill[0];
        g_pObjectManager->m_stMobData.LearnedSkill[1] = pUpdateEtc->LearnedSkill[1];
        g_pObjectManager->m_stMobData.Exp = pUpdateEtc->Exp;
        g_pObjectManager->m_stMobData.ScoreBonus = pUpdateEtc->ScoreBonus;
        g_pObjectManager->m_stMobData.SpecialBonus = pUpdateEtc->SpecialBonus;
        g_pObjectManager->m_stMobData.SkillBonus = pUpdateEtc->SkillBonus;
        g_pObjectManager->m_stMobData.Coin = pUpdateEtc->Coin;
        g_pObjectManager->m_nFakeExp = pUpdateEtc->FakeExp;
        g_pObjectManager->m_stSelCharData.Coin[g_pObjectManager->m_cCharacterSlot] = pUpdateEtc->Coin;

        if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
            static_cast<TMFieldScene*>(g_pCurrentScene)->UpdateScoreUI(0);
    }
    return 1;
}

int TMHuman::OnPacketUpdateCoin(MSG_STANDARDPARM* pStd)
{
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        g_pObjectManager->m_stMobData.Coin = pStd->Parm;
        if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
            static_cast<TMFieldScene*>(g_pCurrentScene)->UpdateScoreUI(0);
    }

    return 1;
}

int TMHuman::OnPacketUpdateRMB(MSG_STANDARDPARM* pStd)
{
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        g_pObjectManager->m_RMBCount = pStd->Parm;
        if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
            static_cast<TMFieldScene*>(g_pCurrentScene)->UpdateScoreUI(0);
    }

    return 1;
}

int TMHuman::OnPacketTrade(MSG_Trade* pStd)
{
    if (g_pCurrentScene->m_pMyHuman != this || g_pCurrentScene->GetSceneType() != ESCENE_TYPE::ESCENE_FIELD)
        return 1;

    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    auto pOpCheckButton = (SButton*)g_pCurrentScene->m_pControlContainer->FindControl(601);
    pOpCheckButton->SetSelected((unsigned char)pStd->MyCheck);


    if (g_pObjectManager->m_stTrade.OpponentID || !pStd->OpponentID)
    {
        bool bChanged = false;

        SGridControl* pGridOp[15];
        for (int i = 0; i < 15; ++i)
        {
            pGridOp[i] = (SGridControl*)pScene->m_pControlContainer->FindControl(i + 8192);
            auto pPickedItem = pGridOp[i]->PickupItem(0, 0);
            if (pPickedItem && memcmp(pPickedItem->m_pItem, &pStd->Item[i], sizeof(STRUCT_ITEM)))
                bChanged = 1;
            if (!pPickedItem && pStd->Item[i].sIndex > 0)
                bChanged = 1;
            if (g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pPickedItem)
                g_pCursor->m_pAttachedItem = 0;
            
            SAFE_DELETE(pPickedItem);

            if (pStd->Item[i].sIndex > 0)
            {
                auto pstItem = new STRUCT_ITEM;
                if (pstItem)
                {
                    memcpy(pstItem, &pStd->Item[i], sizeof(STRUCT_ITEM));
                    pGridOp[i]->AddItem(new SGridControlItem(0, pstItem, 0.0f, 0.0f), 0, 0);
                }
            }
        }

        auto pOPGold = (SText*)pScene->m_pControlContainer->FindControl(603);

        char szGold[128]{};
        sprintf(szGold, "%10d", pStd->TradeMoney);
        if (bChanged == 1 || strcmp(szGold, pOPGold->GetText()))
        {
            auto pMyCheck = (SButton*)pScene->m_pControlContainer->FindControl(617);
            auto pOtherCheck = (SButton*)pScene->m_pControlContainer->FindControl(601);
            pMyCheck->m_bSelected = 0;
            pOtherCheck->m_bSelected = 0;

            pScene->m_dwLastCheckTime = g_pApp->m_pTimerManager->GetServerTime();
            g_pObjectManager->m_stTrade.MyCheck = pMyCheck->m_bSelected;
        }

        pOPGold->SetText(szGold, 0);
        if (!pScene->m_pControlContainer->FindControl(576)->IsVisible())
        {
            auto pTextMyName = (SText*)pScene->m_pControlContainer->FindControl(618);
            auto pTextOPName = (SText*)pScene->m_pControlContainer->FindControl(602);
            auto pNode = (TMHuman*)g_pObjectManager->GetHumanByID(pStd->OpponentID);
            if (pNode)
            {
                char szMyName[128]{};
                sprintf(szMyName, "[%s]:%d", m_szName, strlen(m_szName));
                char szOPName[128]{};
                sprintf(szOPName, "[%s]:%d", pNode->m_szName, strlen(pNode->m_szName));
                pTextMyName->SetText(szMyName, 1);
                pTextOPName->SetText(szOPName, 1);
                pScene->SetVisibleTrade(1);
            }
        }
        return 1;
    }

    auto pOpp = (TMHuman*)g_pObjectManager->GetHumanByID(pStd->OpponentID);
    if (pOpp)
    {
        char szMessage[128]{};
        sprintf(szMessage, g_pMessageStringTable[64], pOpp->m_szName, pOpp->m_stScore.Level + 1);
        pScene->m_pMessageBox->SetMessage(szMessage, 601, g_pMessageStringTable[28]);
        pScene->m_pMessageBox->m_dwArg = pStd->OpponentID;
        pScene->m_pMessageBox->SetVisible(1);
        g_pCursor->DetachItem();
        memcpy(&g_pObjectManager->m_stTrade, pStd, sizeof(g_pObjectManager->m_stTrade));
        g_pObjectManager->m_stTrade.OpponentID = 0;
        g_pObjectManager->m_stTrade.TradeMoney = 0;
    }

    return 1;
}

int TMHuman::OnPacketQuitTrade(MSG_STANDARD* pStd)
{
    if (g_pCurrentScene->m_pMyHuman == this)
    {
        g_pObjectManager->m_stTrade.OpponentID = 0;
        g_pObjectManager->m_stTrade.MyCheck = 0;
        SGridControl::m_sLastMouseOverIndex = -1;
        if (g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        {
            auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
            auto pTradePanel = g_pCurrentScene->m_pControlContainer->FindControl(576);
            auto pATradePanel = pScene->m_pControlContainer->FindControl(646);
            if (pTradePanel && pTradePanel->IsVisible() == 1)
                pScene->SetVisibleTrade(0);
            if (pATradePanel && pATradePanel->IsVisible() == 1)
                pScene->SetVisibleAutoTrade(0, 0);
        }
    }

    return 1;
}

int TMHuman::OnPacketCarry(MSG_Carry* pStd)
{
    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    if (pScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        pScene->Bag_View();

    if (pScene->m_pMyHuman == this)
    {
        //pScene->m_pControlContainer->FindControl(65554u);
        for (int nCarryIndex = 0; nCarryIndex < 63; ++nCarryIndex)
        {
            if (nCarryIndex / 15 < 4)
            {
                auto pPickupItem = pScene->m_pGridInvList[nCarryIndex / 15]->PickupAtItem(nCarryIndex % 15 % 5, nCarryIndex % 15 / 5);
                if (g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pPickupItem)
                    g_pCursor->m_pAttachedItem = 0;
                
                SAFE_DELETE(pPickupItem);
            }
        }

        pScene->m_pGridInvList[0]->Empty();
        pScene->m_pGridInvList[1]->Empty();
        pScene->m_pGridInvList[2]->Empty();
        pScene->m_pGridInvList[3]->Empty();
        memcpy(g_pObjectManager->m_stMobData.Carry, pStd->Carry, sizeof(pStd->Carry));

        for (int nCarryIndex = 0; nCarryIndex < 63; ++nCarryIndex)
        {
            if (pStd->Carry[nCarryIndex].sIndex > 40)
            {
                auto pItemCarry = new STRUCT_ITEM;
                if (pItemCarry)
                {
                    memset(pItemCarry, 0, sizeof(STRUCT_ITEM));
                    memcpy(pItemCarry, &pStd->Carry[nCarryIndex], sizeof(STRUCT_ITEM));                   
                    if (nCarryIndex / 15 < 4)
                        pScene->m_pGridInvList[nCarryIndex / 15]->AddItem(new SGridControlItem(0, pItemCarry, 0.0f, 0.0f), nCarryIndex % 15 % 5, nCarryIndex % 15 / 5);
                }
            }
        }

        g_pObjectManager->m_stMobData.Coin = pStd->Coin;
        g_pObjectManager->m_stTrade.OpponentID = 0;
        g_pObjectManager->m_stTrade.MyCheck = 0;
        if (pScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
        {
            pScene->SetVisibleTrade(0);
            pScene->SetVisibleInventory();
        }

        pScene->UpdateScoreUI(0);
    }

	return 1;
}

int TMHuman::OnPacketCNFCheck(MSG_STANDARD* pStd)
{
    auto pMyCheckButton = (SButton*)g_pCurrentScene->m_pControlContainer->FindControl(617);
    pMyCheckButton->m_bSelected = 1;
	return 1;
}

int TMHuman::OnPacketSetClan(MSG_STANDARDPARM* pStd)
{
    if (pStd->Parm == 4)
    {
        m_pNameLabel->m_GCBorder.dwColor = 0x5500AA00;
        m_pNameLabel->m_cBorder = 1;
        m_cSummons = 1;
    }
    else
    {
       m_cSummons = 0;
    }

    return 1;
}

int TMHuman::OnPacketReqRanking(MSG_STANDARDPARM2* pStd)
{
    auto pHuman = (TMHuman*)g_pObjectManager->GetHumanByID(pStd->Parm1);
    if (pHuman)
    {
        const static char szVS[4][16] = {
            "1 : 1",
            "5 : 5",
            "10 : 10",
            "All : All"
        };

        char szTemp[128]{};
        sprintf(szTemp, g_pMessageStringTable[153], pHuman->m_szName, szVS[pStd->Parm2 % 4]);

        auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        pScene->m_pMessageBox->SetMessage(szTemp, 927, g_pMessageStringTable[154]);
        pScene->m_pMessageBox->SetVisible(1);
        pScene->m_pMessageBox->m_dwArg = pStd->Parm1;
    }

    return 1;
}

int TMHuman::OnPacketVisualEffect(MSG_STANDARD* pStd)
{
    auto pParam = reinterpret_cast<MSG_STANDARDPARM*>(pStd);
    if (pParam->Parm == 1)
    {
        auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        unsigned dwLightColor = 0xFFFFFFFF;
        for (int i = -1; i < 2; ++i)
        {
            auto pEffect = new TMEffectMesh(506, dwLightColor, 0.0f, 0);
            if (pEffect)
            {
                pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pEffect->m_cShine = 1;
                pEffect->m_dwCycleTime = 3000;
                pEffect->m_dwLifeTime = 8000;
                pEffect->m_fScaleH = 1.0f;
                pEffect->m_fScaleV = 2.5f;
                pEffect->m_vecPosition = TMVector3(((float)i * 0.2f) + m_vecPosition.x,
                    m_fHeight,
                    ((float)i * 0.2f) + m_vecPosition.y);

                pScene->m_pEffectContainer->AddChild(pEffect);
            }
        }
        auto pLightShade = new TMShade(3, 118, 1.0);
        if (pLightShade)
        {
            pLightShade->m_dwLifeTime = 8000;
            pLightShade->SetColor(dwLightColor);
            pLightShade->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pLightShade->SetPosition(TMVector2(m_vecPosition.x, m_vecPosition.y));
            pScene->m_pEffectContainer->AddChild(pLightShade);
        }
        GetSoundAndPlay(1, 0, 0);
    }

    return 1;
}

/// Decodifica equipamentos visuais e montaria recebidos em MSG_CreateMob (`tmclient-scene`).
void TMHuman::SetPacketMOBItem(STRUCT_MOB* pMobData)
{
    if (m_dwDelayDel || !pMobData)
        return;

    TMFieldScene* pFScene = (g_pCurrentScene && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
        ? static_cast<TMFieldScene*>(g_pCurrentScene)
        : nullptr;
    const bool isMyHuman = (g_pCurrentScene && g_pCurrentScene->m_pMyHuman == this);

    TmResolvedHumanEquipC res{};
    if (!tmclient_scene_resolve_packet_mob_item(
            reinterpret_cast<const uint8_t*>(g_pItemList),
            reinterpret_cast<const uint8_t*>(pMobData->Equip),
            m_nTotalKill,
            m_cMount,
            m_sMantuaIndex,
            m_wMantuaSkin,
            m_ucMantuaLegend,
            m_ucMantuaSanc,
            static_cast<uint8_t>(isMyHuman && pFScene != nullptr),
            &res))
    {
        return;
    }

    m_sHeadIndex = res.head_index;
    m_sHelmIndex = res.helm_index;
    m_citizen = res.citizen;
    m_cLegend = res.legend;
    m_stLookInfo = res.look;
    m_sMantuaIndex = res.mantua_index;
    m_wMantuaSkin = res.mantua_skin;
    m_cMantua = res.mantua;
    m_ucMantuaLegend = res.mantua_legend;
    m_ucMantuaSanc = res.mantua_sanc;
    m_sFamiliar = res.familiar;
    m_sCostume = res.costume;
    m_sFamCount = res.fam_count;
    m_cDamageRate = res.damage_rate;
    m_stSancInfo = res.sanc_info;
    m_stColorInfo = res.color_info;

    SetGuildBattleLifeCount();

    const int tempIndex = pMobData->Equip[14].sIndex;
    const bool inMountRange = (tempIndex >= 2360 && tempIndex < 2390)
        || (tempIndex >= 3980 && tempIndex < 3999)
        || (tempIndex >= 2960 && tempIndex < 3000);

    if (res.mounted)
    {
        m_cMount = 1;
        m_cLastMount = res.last_mount;
        m_nMountSkinMeshType = res.mount_skin_mesh_type;
        m_sMountIndex = res.mount_index;
        m_fMountScale = res.mount_scale;
        m_stMountLook.Mesh0 = res.mount_look.mesh0;
        m_stMountLook.Skin0 = res.mount_look.skin0;
        m_stMountLook.Mesh1 = res.mount_look.mesh1;
        m_stMountLook.Skin1 = res.mount_look.skin1;
        m_stMountLook.Mesh2 = res.mount_look.mesh2;
        m_stMountLook.Skin2 = res.mount_look.skin2;
        m_stMountSanc.Sanc0 = res.mount_sanc.sanc0;
        m_stMountSanc.Sanc1 = res.mount_sanc.sanc1;
        m_stMountSanc.Sanc2 = res.mount_sanc.sanc2;

        if (res.play_sound_276 && g_pSoundManager)
        {
            auto pSoundData = g_pSoundManager->GetSoundData(276);
            if (pSoundData && !pSoundData->IsSoundPlaying())
                pSoundData->Play();
        }

        if (m_pMountHPBar)
        {
            m_pMountHPBar->SetMaxProgress(res.mount_max_hp);
            m_pMountHPBar->SetCurrentProgress(res.mount_hp);
        }
        auto* pSceneAny = static_cast<TMFieldScene*>(g_pCurrentScene);
        if (pSceneAny)
        {
            pSceneAny->m_pMHPBar->SetMaxProgress(res.mount_max_hp);
            pSceneAny->m_pMHPBar->SetCurrentProgress(res.mount_hp);
            char szMHP[32]{};
            sprintf(szMHP, "%d", res.mount_max_hp);
            pSceneAny->m_pMaxMHPText->SetText(szMHP, 0);
            sprintf(szMHP, "%d", res.mount_hp);
            pSceneAny->m_pCurrentMHPText->SetText(szMHP, 0);
        }
    }
    else
    {
        m_cMount = 0;
        if (!inMountRange)
        {
            auto* pSceneAny = static_cast<TMFieldScene*>(g_pCurrentScene);
            if (pSceneAny && !pSceneAny->m_bAirMove)
            {
                pSceneAny->m_pMaxMHPText->SetText(const_cast<char*>("0"), 0);
                pSceneAny->m_pCurrentMHPText->SetText(const_cast<char*>("0"), 0);
            }
            if (pSceneAny)
                pSceneAny->m_pMHPBar->SetCurrentProgress(0);
        }
    }

    if (isMyHuman && pFScene)
        pFScene->m_bMountDead = res.mount_dead;

    m_stOldSancInfo = m_stSancInfo;
    m_stOldColorInfo = m_stColorInfo;
    m_stOldMountSanc = m_stMountSanc;
}

void TMHuman::SetPacketEquipItem(unsigned short* sEquip)
{
    if (m_dwDelayDel || !sEquip)
        return;

    TmResolvedHumanEquipC res{};
    res.citizen = m_citizen;
    res.look = m_stLookInfo;
    res.color_info = m_stColorInfo;
    res.mantua_index = m_sMantuaIndex;
    res.mantua_skin = m_wMantuaSkin;
    res.mantua_legend = m_ucMantuaLegend;
    res.mantua_sanc = m_ucMantuaSanc;
    res.mounted = m_cMount;
    res.last_mount = m_cLastMount;
    res.mount_skin_mesh_type = m_nMountSkinMeshType;
    res.mount_index = m_sMountIndex;
    res.mount_scale = m_fMountScale;
    res.mount_look = { m_stMountLook.Mesh0, m_stMountLook.Skin0, m_stMountLook.Mesh1, m_stMountLook.Skin1, m_stMountLook.Mesh2, m_stMountLook.Skin2 };
    res.mount_sanc = { m_stMountSanc.Sanc0, m_stMountSanc.Sanc1, m_stMountSanc.Sanc2 };
    res.mount_old_sanc = { m_stOldMountSanc.Sanc0, m_stOldMountSanc.Sanc1, m_stOldMountSanc.Sanc2 };

    if (!tmclient_scene_resolve_packet_equip_item(
            reinterpret_cast<const uint8_t*>(g_pItemList),
            sEquip,
            m_nTotalKill,
            &res))
    {
        return;
    }

    m_sHeadIndex = res.head_index;
    m_sHelmIndex = res.helm_index;
    m_cLegend = res.legend;
    m_stLookInfo = res.look;
    m_sMantuaIndex = res.mantua_index;
    m_wMantuaSkin = res.mantua_skin;
    m_cMantua = res.mantua;
    m_ucMantuaLegend = res.mantua_legend;
    m_ucMantuaSanc = res.mantua_sanc;
    m_sCostume = res.costume;
    m_sFamiliar = res.familiar;
    m_sFamCount = res.fam_count;
    m_cDamageRate = res.damage_rate;
    m_stSancInfo = res.sanc_info;

    if (g_pCurrentScene && g_pCurrentScene->m_pMyHuman == this)
        g_pObjectManager->m_stMobData.Equip[0].stEffect[0].cValue = m_stSancInfo.Sanc0;

    SetGuildBattleLifeCount();

    if (res.mounted)
    {
        m_cMount = 1;
        m_nMountSkinMeshType = res.mount_skin_mesh_type;
        m_sMountIndex = res.mount_index;
        m_fMountScale = res.mount_scale;
        m_stMountLook.Mesh0 = res.mount_look.mesh0;
        m_stMountLook.Skin0 = res.mount_look.skin0;
        m_stMountLook.Mesh1 = res.mount_look.mesh1;
        m_stMountLook.Skin1 = res.mount_look.skin1;
        m_stMountLook.Mesh2 = res.mount_look.mesh2;
        m_stMountLook.Skin2 = res.mount_look.skin2;
        m_stMountSanc.Sanc0 = res.mount_sanc.sanc0;
        m_stMountSanc.Sanc1 = res.mount_sanc.sanc1;
        m_stMountSanc.Sanc2 = res.mount_sanc.sanc2;
    }
    else
    {
        m_cMount = 0;
    }

    m_stOldSancInfo = m_stSancInfo;
    m_stOldColorInfo = m_stColorInfo;
    m_stOldMountSanc = m_stMountSanc;
}

void TMHuman::SetColorItem(char* sEquip2)
{
    if (!m_dwDelayDel && sEquip2)
    {
        tmclient_scene_apply_color_item(
            &m_stSancInfo,
            &m_stColorInfo,
            reinterpret_cast<const uint8_t*>(sEquip2));
    }
}
