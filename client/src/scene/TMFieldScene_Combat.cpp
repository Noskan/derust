#include "core/pch.h"
#include "scene/TMFieldScene.h"
#include "scene/tmclient_combat_ffi.h"
#include "ui/tmclient_inventory_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "audio/dsutil.h"
#include "audio/DirShow.h"
#include "ui/SControlContainer.h"
#include "ui/SGrid.h"
#include "world/TMGround.h"
#include "entities/TMHuman.h"
#include "render/TMSkinMesh.h"
#include "render/MeshManager.h"
#include "effects/TMEffectSWSwing.h"
#include <vector>

/// @file TMFieldScene_Combat.cpp
/// @brief Humble View de combate tático (`SkillUse`, `MobAttack`, `MobMove*`, `MobStop`, `IncSkillSel`, `SetSkillColor`, `GetWeaponDamage`) delegando ao `tmclient-combat` (`#![forbid(unsafe_code)]`).

namespace {
int s_nCombatMotionIndex = 0;

void FillCombatStateFromScene(TMFieldScene* sc, TmCombatStateC& st)
{
	memset(&st, 0, sizeof(st));
	auto* me = sc->m_pMyHuman;
	if (me)
	{
		st.caster_id = me->m_dwID;
		st.caster_x = me->m_vecPosition.x;
		st.caster_y = me->m_vecPosition.y;
		st.caster_class = me->m_nClass;
		st.caster_head = me->m_sHeadIndex;
		st.caster_costume = me->m_sCostume;
		st.caster_guild = me->m_usGuild;
		st.caster_mantua = me->m_cMantua;
		st.caster_hide = me->m_cHide;
		st.caster_cant_attk = me->m_cCantAttk;
		st.caster_cant_move = me->m_cCantMove;
		st.caster_skill_black = static_cast<uint8_t>(me->m_bSkillBlack != 0);
		st.caster_party = static_cast<uint8_t>(me->m_bParty);
		st.caster_moving = static_cast<uint8_t>(me->m_bMoveing != 0);
		st.caster_sliding = static_cast<uint8_t>(me->m_bSliding == 1);
		st.caster_mount = me->m_cMount;
		st.caster_dilpunch = static_cast<uint8_t>(me->m_DilpunchJewel != 0);
		st.caster_jewel_glasses = static_cast<uint8_t>(me->m_JewelGlasses != 0);
		st.caster_last_move_stop = me->m_cLastMoveStop;
		st.caster_motion = static_cast<int32_t>(me->m_eMotion);
		st.caster_progress_rate = me->m_fProgressRate;
		st.last_send_target_x = me->m_LastSendTargetPos.x;
		st.last_send_target_y = me->m_LastSendTargetPos.y;
		st.vec_target_x = me->m_vecTargetPos.x;
		st.vec_target_y = me->m_vecTargetPos.y;
		st.old_move_packet_time = me->m_dwOldMovePacketTime;
		st.attack_dest_id = me->m_nAttackDestID;
		st.has_move_target = static_cast<uint8_t>(me->m_pMoveTargetHuman != nullptr);
		st.has_move_skill_target = static_cast<uint8_t>(me->m_pMoveSkillTargetHuman != nullptr);
	}
	st.pk_enabled = static_cast<uint8_t>(TMFieldScene::m_bPK != 0);
	st.castle_war = static_cast<uint8_t>(g_bCastleWar > 0);
	st.scene_id = static_cast<uint16_t>(sc->m_dwID);
	st.ally_guild = g_pObjectManager->m_usAllyGuild;
	st.war_guild = g_pObjectManager->m_usWarGuild;
	st.progress = TMFieldScene::m_usProgress;
	st.portal_visible = static_cast<uint8_t>(sc->m_pPotalPanel && sc->m_pPotalPanel->m_bVisible == 1);
	st.cargo_visible = static_cast<uint8_t>(
		(sc->m_pCargoPanel && sc->m_pCargoPanel->IsVisible() == 1)
		|| (sc->m_pCargoPanel1 && sc->m_pCargoPanel1->IsVisible() == 1));
	st.alt_pressed = static_cast<uint8_t>(g_pEventTranslator->m_bAlt == 1);
	st.left_btn_down = static_cast<uint8_t>(g_pEventTranslator->button[0] != 0);
	st.app_active = static_cast<uint8_t>(g_pApp && g_pApp->m_binactive != 0);
	st.has_ground = static_cast<uint8_t>(sc->m_pGround != nullptr);
	st.belt3_visible = static_cast<uint8_t>(sc->m_pGridSkillBelt3 && sc->m_pGridSkillBelt3->m_bVisible != 0);
	st.auto_attack = sc->m_cAutoAttack;
	st.my_sanc = sc->m_nMySanc;
	st.human_speed = g_nMyHumanSpeed;
	st.auto_trade_target_id = sc->m_stAutoTrade.TargetID;
	st.old_attack_time = sc->m_dwOldAttackTime;
	st.get_item_time = sc->m_dwGetItemTime;
	st.last_set_target_time = sc->m_dwLastSetTargetHuman;
	memcpy(st.skill_last_time, sc->m_dwSkillLastTime, sizeof(st.skill_last_time));
	st.move_stop_next_x = sc->m_stMoveStop.NextX;
	st.move_stop_next_y = sc->m_stMoveStop.NextY;
	st.move_stop_cur_x = sc->m_stMoveStop.CurrentX;
	st.move_stop_cur_y = sc->m_stMoveStop.CurrentY;
	st.move_stop_last_x = sc->m_stMoveStop.LastX;
	st.move_stop_last_y = sc->m_stMoveStop.LastY;
	st.vec_my_next_x = sc->m_vecMyNext.x;
	st.vec_my_next_y = sc->m_vecMyNext.y;
	memcpy(st.short_skills, g_pObjectManager->m_cShortSkill, sizeof(st.short_skills));
	st.select_short_skill = g_pObjectManager->m_cSelectShortSkill;
	st.auto_skill_num = sc->m_nAutoSkillNum;
	for (int j = 0; j < 10; ++j)
	{
		auto* b2 = sc->m_pGridSkillBelt2 ? sc->m_pGridSkillBelt2->GetItem(j, 0) : nullptr;
		st.belt2_has_item[j] = static_cast<uint8_t>(b2 != nullptr);
		st.belt2_tex_set[j] = b2 ? b2->m_GCObj.nTextureSetIndex : 199;
		auto* b3 = sc->m_pGridSkillBelt3 ? sc->m_pGridSkillBelt3->GetItem(j, 0) : nullptr;
		st.belt3_has_item[j] = static_cast<uint8_t>(b3 != nullptr);
		st.belt3_tex_set[j] = b3 ? b3->m_GCObj.nTextureSetIndex : 199;
	}
	st.motion_index = s_nCombatMotionIndex;
	st.last_stop_opcode = g_bLastStop;
	st.mouse_over_idx = -1;
	st.target_idx = -1;
	st.coin = g_pObjectManager->m_stMobData.Coin;
}

void WriteBackCombatState(TMFieldScene* sc, const TmCombatStateC& st, const std::vector<TMHuman*>& humanPtrs, bool syncHumanPtrs)
{
	auto* me = sc->m_pMyHuman;
	if (me)
	{
		me->m_bMoveing = st.caster_moving;
		me->m_cLastMoveStop = st.caster_last_move_stop;
		me->m_LastSendTargetPos = IVector2{st.last_send_target_x, st.last_send_target_y};
		me->m_vecTargetPos = IVector2{st.vec_target_x, st.vec_target_y};
		me->m_dwOldMovePacketTime = st.old_move_packet_time;
		me->m_nAttackDestID = st.attack_dest_id;
		if (!st.has_move_target)
			me->m_pMoveTargetHuman = nullptr;
		if (!st.has_move_skill_target)
			me->m_pMoveSkillTargetHuman = nullptr;
	}
	TMFieldScene::m_usProgress = st.progress;
	sc->m_dwOldAttackTime = st.old_attack_time;
	sc->m_dwLastSetTargetHuman = st.last_set_target_time;
	memcpy(sc->m_dwSkillLastTime, st.skill_last_time, sizeof(sc->m_dwSkillLastTime));
	sc->m_stMoveStop.NextX = st.move_stop_next_x;
	sc->m_stMoveStop.NextY = st.move_stop_next_y;
	sc->m_stMoveStop.CurrentX = st.move_stop_cur_x;
	sc->m_stMoveStop.CurrentY = st.move_stop_cur_y;
	sc->m_stMoveStop.LastX = st.move_stop_last_x;
	sc->m_stMoveStop.LastY = st.move_stop_last_y;
	sc->m_vecMyNext = IVector2{st.vec_my_next_x, st.vec_my_next_y};
	g_pObjectManager->m_cSelectShortSkill = st.select_short_skill;
	for (int j = 0; j < 10; ++j)
	{
		if (auto* b2 = sc->m_pGridSkillBelt2 ? sc->m_pGridSkillBelt2->GetItem(j, 0) : nullptr)
			b2->m_GCObj.nTextureSetIndex = st.belt2_tex_set[j];
		if (auto* b3 = sc->m_pGridSkillBelt3 ? sc->m_pGridSkillBelt3->GetItem(j, 0) : nullptr)
			b3->m_GCObj.nTextureSetIndex = st.belt3_tex_set[j];
	}
	s_nCombatMotionIndex = st.motion_index;
	g_bLastStop = st.last_stop_opcode;
	if (syncHumanPtrs)
	{
		sc->m_pMouseOverHuman = (st.mouse_over_idx >= 0 && static_cast<size_t>(st.mouse_over_idx) < humanPtrs.size())
			? humanPtrs[static_cast<size_t>(st.mouse_over_idx)]
			: nullptr;
		sc->m_pTargetHuman = (st.target_idx >= 0 && static_cast<size_t>(st.target_idx) < humanPtrs.size())
			? humanPtrs[static_cast<size_t>(st.target_idx)]
			: nullptr;
	}
}
} // namespace

int TMFieldScene::ExecuteRustCombatAction(int mode, unsigned int wParam, D3DXVECTOR3 vec, unsigned int dwServerTime, int bMoving, TMHuman* pTarget)
{
	if (!m_pMyHuman)
		return 0;

	TmCombatStateC st{};
	FillCombatStateFromScene(this, st);

	std::vector<TMHuman*> humanPtrs;
	std::vector<TmCombatEntityC> entities;
	int targetIdx = -1;

	if (m_pHumanContainer)
	{
		for (auto* pNode = static_cast<TMHuman*>(m_pHumanContainer->m_pDown);
			pNode != nullptr;
			pNode = static_cast<TMHuman*>(pNode->m_pNextLink))
		{
			if (pNode == m_pMyHuman)
				continue;
			const int idx = static_cast<int>(entities.size());
			if (pNode == pTarget)
				targetIdx = idx;
			if (pNode == m_pMouseOverHuman)
				st.mouse_over_idx = idx;
			if (pNode == m_pTargetHuman)
				st.target_idx = idx;

			TmCombatEntityC ce{};
			ce.id = pNode->m_dwID;
			ce.pos_x = pNode->m_vecPosition.x;
			ce.pos_y = pNode->m_vecPosition.y;
			ce.height = pNode->m_fHeight;
			ce.class_id = pNode->m_nClass;
			ce.head_index = pNode->m_sHeadIndex;
			ce.face_mesh = pNode->m_stLookInfo.FaceMesh;
			ce.guild = pNode->m_usGuild;
			ce.mantua = pNode->m_cMantua;
			ce.summons = pNode->m_cSummons;
			ce.die = pNode->m_cDie;
			ce.shadow = pNode->m_cShadow;
			ce.party = static_cast<uint8_t>(pNode->m_bParty);
			ce.mouse_over = static_cast<uint8_t>(pNode->m_bMouseOver != 0);
			ce.merchant_nibble = static_cast<uint8_t>(pNode->m_stScore.Merchant & 0x0F);
			ce.has_trade_desc = static_cast<uint8_t>(pNode->m_TradeDesc[0] != 0);
			ce.in_castle_zone = static_cast<uint8_t>(pNode->IsInCastleZone() == 1);
			humanPtrs.push_back(pNode);
			entities.push_back(ce);
		}
	}

	std::vector<uint32_t> partyIds;
	if (m_pPartyList)
	{
		for (int k = 0; k < m_pPartyList->m_nNumItem; ++k)
		{
			if (auto* pPartyItem = static_cast<SListBoxPartyItem*>(m_pPartyList->m_pItemList[k]))
				partyIds.push_back(pPartyItem->m_dwCharID);
		}
	}

	const int origMouseOverIdx = st.mouse_over_idx;
	TmCombatEffectsC eff{};
	const int ret = tmclient_combat_execute_tactical(
		mode,
		&st,
		entities.empty() ? nullptr : entities.data(),
		entities.size(),
		partyIds.empty() ? nullptr : partyIds.data(),
		partyIds.size(),
		targetIdx,
		wParam,
		vec.x,
		vec.z,
		dwServerTime,
		bMoving != 0,
		reinterpret_cast<const uint8_t*>(&g_pObjectManager->m_stMobData),
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pSpell),
		g_HeightPosX,
		g_HeightPosY,
		g_HeightWidth,
		g_HeightHeight,
		reinterpret_cast<const int8_t*>(m_HeightMapData),
		reinterpret_cast<const uint8_t*>(g_pAttribute),
		&eff);

	WriteBackCombatState(this, st, humanPtrs, true);

	if (eff.clear_target_item)
		m_pTargetItem = nullptr;

	if (eff.toggle_mix_panel)
	{
		m_ItemMixClass.ResultItemListSet(0, 0, 0);
		if (m_ItemMixClass.m_pMixPanel)
			SetVisibleMixPanel(m_ItemMixClass.m_pMixPanel->m_bVisible == 0);
	}

	if (eff.panel_msg_index >= 0 && eff.panel_msg_index < MAX_STRING && m_pMessagePanel)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[eff.panel_msg_index], 1000);
		m_pMessagePanel->SetVisible(1, 1);
	}

	if (eff.chat_msg_index >= 0 && eff.chat_msg_index < MAX_STRING && m_pChatList)
	{
		if (auto* pMsg = new SListBoxItem(g_pMessageStringTable[eff.chat_msg_index], 0xFFFFAAAA, 0.0f, 0.0f, 230.0f, 16.0f, 0, 0x77777777, 1, 0))
			m_pChatList->AddItem(pMsg);
		GetSoundAndPlay(33, 0, 0);
	}

	for (int k = 0; k < eff.num_sent_pkts; ++k)
		SendOneMessage(reinterpret_cast<char*>(eff.sent_pkts[k]), eff.sent_pkt_lens[k]);

	if (eff.has_local_attack)
		OnPacketEvent(eff.local_attack_opcode, reinterpret_cast<char*>(eff.local_attack_168));

	if (eff.trigger_approach_route && m_pMyHuman)
	{
		const int approachIdx = (targetIdx >= 0) ? targetIdx : origMouseOverIdx;
		m_pMyHuman->SetSpeed(m_bMountDead);
		m_pTargetItem = nullptr;
		if (st.has_move_target && approachIdx >= 0 && static_cast<size_t>(approachIdx) < humanPtrs.size())
			m_pMyHuman->m_pMoveTargetHuman = humanPtrs[static_cast<size_t>(approachIdx)];
		if (st.has_move_skill_target && approachIdx >= 0 && static_cast<size_t>(approachIdx) < humanPtrs.size())
			m_pMyHuman->m_pMoveSkillTargetHuman = humanPtrs[static_cast<size_t>(approachIdx)];
		m_pMyHuman->GetRoute(m_vecMyNext, 12, 0);
	}

	if (eff.try_get_item_from_ground)
	{
		const int groundRet = GetItemFromGround(dwServerTime);
		if (!eff.ignore_ground_item_ret)
			return (mode == 2) ? static_cast<int>(groundRet == 1) : groundRet;
	}
	return ret;
}

int TMFieldScene::SkillUse(int /*nX*/, int /*nY*/, D3DXVECTOR3 vec, unsigned int dwServerTime, int bMoving, TMHuman* pTarget)
{
	if (!m_pMyHuman)
		return 0;
	if (g_pApp && g_pApp->m_pTimerManager)
		dwServerTime = g_pApp->m_pTimerManager->GetServerTime();
	return ExecuteRustCombatAction(1, 0, vec, dwServerTime, bMoving, pTarget);
}

int TMFieldScene::MobAttack(unsigned int wParam, D3DXVECTOR3 vec, unsigned int dwServerTime)
{
	if (!m_pMyHuman)
		return 0;
	return ExecuteRustCombatAction(2, wParam, vec, dwServerTime, 0, m_pMouseOverHuman);
}

int TMFieldScene::MobMove(D3DXVECTOR3 vec, unsigned int dwServerTime)
{
	if (!m_pMyHuman)
		return 0;
	if (static_cast<int>(m_pMyHuman->m_eMotion) >= 4 && static_cast<int>(m_pMyHuman->m_eMotion) <= 9 && m_pMyHuman->m_pSkinMesh)
	{
		unsigned int dwMod = MeshManager::m_BoneAnimationList[m_pMyHuman->m_nSkinMeshType].numAniCut[m_pMyHuman->m_pSkinMesh->m_nAniIndex];
		if (dwMod > 2)
			dwMod -= 2;
		if (g_pEventTranslator->button[0] && dwServerTime < m_pMyHuman->m_dwStartAnimationTime + 4 * dwMod * m_pMyHuman->m_pSkinMesh->m_dwFPS)
			return 0;
	}

	TmCombatStateC st{};
	FillCombatStateFromScene(this, st);
	int32_t triggerRoute = 0;
	const int ret = tmclient_combat_mob_move(&st, vec.x, vec.y, vec.z, dwServerTime, false, &triggerRoute);
	if (m_pGround && vec.y >= -5000.0f && ret == 1)
		m_pMyHuman->SetSpeed(m_bMountDead);
	std::vector<TMHuman*> emptyPtrs;
	WriteBackCombatState(this, st, emptyPtrs, false);
	if (triggerRoute)
	{
		m_pMyHuman->GetRoute(m_vecMyNext, 0, 0);
		m_pTargetHuman = nullptr;
		m_pMouseOverHuman = nullptr;
		m_pTargetItem = nullptr;
		m_pAutoTarget = nullptr;
		if (m_AutoPostionUse == 1)
		{
			m_AutoStartPointX = m_vecMyNext.x;
			m_AutoStartPointY = m_vecMyNext.y;
		}
	}
	return ret;
}

int TMFieldScene::MobMove2(TMVector2 vec, unsigned int dwServerTime)
{
	if (!m_pMyHuman)
		return 1;
	if (!m_pMyHuman->m_cMount
		&& m_pMyHuman->m_eMotion != ECHAR_MOTION::ECMOTION_NONE
		&& m_pMyHuman->m_eMotion == ECHAR_MOTION::ECMOTION_STAND01
		&& m_pMyHuman->m_eMotion != ECHAR_MOTION::ECMOTION_STAND02
		&& m_pMyHuman->m_eMotion != ECHAR_MOTION::ECMOTION_WALK
		&& m_pMyHuman->m_eMotion != ECHAR_MOTION::ECMOTION_RUN
		&& m_pMyHuman->m_eMotion != ECHAR_MOTION::ECMOTION_LEVELUP)
	{
		return 1;
	}
	if (static_cast<int>(m_pMyHuman->m_eMotion) >= 4 && static_cast<int>(m_pMyHuman->m_eMotion) <= 9 && m_pMyHuman->m_pSkinMesh)
	{
		unsigned int dwMod = MeshManager::m_BoneAnimationList[m_pMyHuman->m_nSkinMeshType].numAniCut[m_pMyHuman->m_pSkinMesh->m_nAniIndex];
		if (dwMod > 2)
			dwMod -= 2;
		if (g_pEventTranslator->button[0] && dwServerTime < m_pMyHuman->m_dwStartAnimationTime + 4 * dwMod * m_pMyHuman->m_pSkinMesh->m_dwFPS)
			return 1;
	}

	TmCombatStateC st{};
	FillCombatStateFromScene(this, st);
	int32_t triggerRoute = 0;
	const int ret = tmclient_combat_mob_move(&st, vec.x, 0.0f, vec.y, dwServerTime, true, &triggerRoute);
	if (m_pGround)
		m_pMyHuman->SetSpeed(m_bMountDead);
	std::vector<TMHuman*> emptyPtrs;
	WriteBackCombatState(this, st, emptyPtrs, false);
	if (triggerRoute)
	{
		m_pMyHuman->GetRoute(m_vecMyNext, 0, 0);
		m_pTargetHuman = nullptr;
		m_pMouseOverHuman = nullptr;
		m_pTargetItem = nullptr;
		m_pAutoTarget = nullptr;
		if (m_AutoPostionUse == 1)
		{
			m_AutoStartPointX = m_vecMyNext.x;
			m_AutoStartPointY = m_vecMyNext.y;
		}
	}
	return ret;
}

void TMFieldScene::IncSkillSel()
{
	TmCombatStateC st{};
	FillCombatStateFromScene(this, st);
	tmclient_combat_inc_skill_sel(&st);
	std::vector<TMHuman*> emptyPtrs;
	WriteBackCombatState(this, st, emptyPtrs, false);
}

void TMFieldScene::SetShortSkill(int nIndex, SGridControlItem* pGridItem)
{
	if (!pGridItem || !pGridItem->m_pItem || IsPassiveSkill(pGridItem->m_pItem->sIndex) || nIndex < 0 || nIndex >= 20)
		return;

	auto* pBelt = (nIndex < 10) ? m_pGridSkillBelt2 : m_pGridSkillBelt3;
	const int slotX = (nIndex < 10) ? nIndex : (nIndex - 10);
	auto* pReturnItem = pBelt ? pBelt->PickupItem(slotX, 0) : nullptr;
	auto* pNewItem = new STRUCT_ITEM(*pGridItem->m_pItem);
	auto* pNewGridItem = new SGridControlItem(nullptr, pNewItem, 0.0f, 0.0f);
	if (pBelt)
		pBelt->AddItem(pNewGridItem, slotX, 0);
	if (g_pObjectManager->m_cSelectShortSkill == nIndex)
		pNewGridItem->m_GCObj.nTextureSetIndex = 200;
	g_pCursor->DetachItem();
	SAFE_DELETE(pReturnItem);

	const int sidx = pGridItem->m_pItem->sIndex;
	if (sidx >= 0 && sidx < MAX_ITEMLIST)
		g_pObjectManager->m_cShortSkill[nIndex] = static_cast<char>(g_pItemList[sidx].nIndexTexture);

	uint8_t rawPkt[36]{};
	const int pktLen = tmclient_encode_inventory_packet(
		5,
		m_pMyHuman ? static_cast<uint16_t>(m_pMyHuman->m_dwID) : 0,
		g_pObjectManager->m_stMobData.Class,
		0,
		0,
		0,
		0,
		reinterpret_cast<const uint8_t*>(g_pObjectManager->m_cShortSkill),
		rawPkt);
	if (pktLen == 32)
		SendOneMessage(reinterpret_cast<char*>(rawPkt), 32);
	GetSoundAndPlay(31, 0, 0);
}

void TMFieldScene::SetSkillColor(TMHuman* pAttacker, char cSkillIndex)
{
	if (!pAttacker || !pAttacker->m_pSkinMesh)
		return;
	uint32_t dwTex = 221;
	int32_t bHide = 0;
	if (!tmclient_combat_skill_color(
			pAttacker->m_dwID,
			pAttacker->m_sHeadIndex,
			cSkillIndex,
			DS_SOUND_MANAGER::m_nMusicIndex,
			&dwTex,
			&bHide))
	{
		return;
	}
	if (pAttacker->m_pSkinMesh->m_pSwingEffect[0])
	{
		pAttacker->m_pSkinMesh->m_pSwingEffect[0]->m_dwSWTextureIndex = dwTex;
		if (pAttacker->m_dwID > 0 && pAttacker->m_dwID < 1000)
			pAttacker->m_pSkinMesh->m_pSwingEffect[0]->m_bHide = bHide;
		if (pAttacker->m_pSkinMesh->m_pSwingEffect[1])
		{
			pAttacker->m_pSkinMesh->m_pSwingEffect[1]->m_dwSWTextureIndex = dwTex;
			if (pAttacker->m_dwID > 0 && pAttacker->m_dwID < 1000)
				pAttacker->m_pSkinMesh->m_pSwingEffect[1]->m_bHide = bHide;
		}
	}
}

int TMFieldScene::GetWeaponDamage()
{
	return tmclient_combat_weapon_damage(
		reinterpret_cast<const uint8_t*>(&g_pObjectManager->m_stMobData),
		reinterpret_cast<const uint8_t*>(g_pItemList));
}

void TMFieldScene::MobStop(D3DXVECTOR3 vec)
{
	if (!m_pMyHuman)
		return;
	TmCombatStateC st{};
	FillCombatStateFromScene(this, st);
	const unsigned int svTime = g_pTimerManager ? g_pTimerManager->GetServerTime() : 0;
	const float gox = m_pGround ? m_pGround->m_vecOffset.x : -100000.0f;
	const float goy = m_pGround ? m_pGround->m_vecOffset.y : -100000.0f;
	const int8_t* gmask = m_pGround ? reinterpret_cast<const int8_t*>(&m_pGround->m_pMaskData[0][0]) : nullptr;

	uint8_t pkt52[52]{};
	const int sent = tmclient_combat_mob_stop(
		&st,
		vec.x,
		vec.z,
		svTime,
		g_HeightPosX,
		g_HeightPosY,
		g_HeightWidth,
		g_HeightHeight,
		reinterpret_cast<const int8_t*>(m_HeightMapData),
		gox,
		goy,
		gmask,
		pkt52);
	std::vector<TMHuman*> emptyPtrs;
	WriteBackCombatState(this, st, emptyPtrs, false);
	if (sent == 1)
	{
		SendOneMessage(reinterpret_cast<char*>(pkt52), 52);
		m_pMyHuman->OnPacketEvent(MSG_Action_Stop_Opcode, reinterpret_cast<char*>(pkt52));
	}
}
