#include "core/pch.h"
#include "scene/TMFieldScene.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "audio/dsutil.h"
#include "audio/DirShow.h"
#include "ui/SControlContainer.h"
#include "ui/SGrid.h"
#include "ui/tmclient_ui_ffi.h"
#include "gameplay/Mission.h"
#include "gameplay/MrItemMix.h"
#include "world/TMGround.h"
#include "entities/TMHuman.h"
#include "scene/TMObjectContainer.h"
#include "render/TMCamera.h"
#include "world/TMSun.h"
#include "world/TMSky.h"
#include "world/TMSnow.h"
#include "world/TMRain.h"
#include "render/TMSkinMesh.h"
#include "effects/TMEffectMesh.h"
#include "effects/TMEffectBillBoard2.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMUtil.h"
#include "world/TMHouse.h"
#include "effects/TMEffectBillBoard4.h"
#include "skills/TMSkillMagicArrow.h"
#include "effects/TMEffectStart.h"
#include "skills/TMSkillJudgement.h"
#include "skills/TMSkillTownPortal.h"
#include "effects/TMEffectLevelUp.h"
#include "effects/TMEffectSkinMesh.h"
#include "common/ItemEffect.h"
#include "effects/TMEffectSWSwing.h"
#include "effects/TMEffectSpark.h"
#include "skills/TMSkillHolyTouch.h"
#include "effects/TMEffectParticle.h"
#include "skills/TMSkillMeteorStorm.h"
#include "skills/TMSkillThunderBolt.h"
#include "skills/TMSkillSlowSlash.h"
#include "skills/TMSkillMagicShield.h"
#include "skills/TMSkillFreezeBlade.h"
#include "entities/TMArrow.h"
#include "entities/TMShade.h"
#include "skills/TMSkillPoison.h"
#include "render/TMFont3.h"
#include "skills/TMSkillHeavenDust.h"
#include "skills/TMSkillFlash.h"
#include "entities/TMItem.h"
#include "entities/TMCannon.h"
#include "effects/TMEffectCharge.h"
#include "skills/TMSkillExplosion2.h"
#include "effects/TMEffectDust.h"
#include "world/TMGate.h"
#include <WinInet.h>

/// @file TMFieldScene_HUD.cpp
/// @brief HUD do campo: atributos/EXP do personagem (`UpdateScoreUI`), barra de skills,
///        câmera, modos de chat/PK/corrida, quadro de avisos, fogos de artifício, tempo de quest
///        e utilitários de texto do chat.
///
/// Extraído de `TMFieldScene_UI.cpp` na Fase 2 (Onda 4) sem alteração de comportamento.

/// Atualiza os textos e barras de HUD (HP, MP, EXP, atributos, buffs e status do personagem).
void TMFieldScene::UpdateScoreUI(unsigned int unFlag)
{
	if (!g_pObjectManager || !m_pMyHuman)
		return;

	auto pMobData = &g_pObjectManager->m_stMobData;
	const int rawSlotIdx = static_cast<int>(g_pObjectManager->m_cSelectShortSkill);
	const int selSkill = (rawSlotIdx >= 0 && rawSlotIdx < 20)
		? static_cast<int>(g_pObjectManager->m_cShortSkill[rawSlotIdx])
		: -1;
	if (!(unFlag & 0x10) && selSkill >= 0 && selSkill < 248)
		SetMyHumanMagic();

	const int charSlot = static_cast<int>(g_pObjectManager->m_cCharacterSlot);
	const int16_t origFace = (charSlot >= 0 && charSlot < 4)
		? g_pObjectManager->m_stSelCharData.Equip[charSlot][0].sIndex
		: pMobData->Equip[0].sIndex;

	TmHudEvalInC inp{};
	inp.exp = pMobData->Exp;
	inp.un_flag = unFlag;
	inp.fake_exp = g_pObjectManager->m_nFakeExp;
	inp.rmb_count = g_pObjectManager->m_RMBCount;
	inp.cargo_coin = g_pObjectManager->m_nCargoCoin;
	inp.bet_coin = m_nBet;
	inp.weather = g_nWeather;
	inp.weapon_damage = GetWeaponDamage();
	inp.pos_x = static_cast<int32_t>(m_pMyHuman->m_vecPosition.x);
	inp.pos_y = static_cast<int32_t>(m_pMyHuman->m_vecPosition.y);
	inp.human_class = m_pMyHuman->m_nClass;
	inp.mount_skin_mesh_type = m_pMyHuman->m_nMountSkinMeshType;
	inp.current_max_speed = m_pMyHuman->m_fMaxSpeed;
	inp.total_kill = m_pMyHuman->m_nTotalKill;
	inp.orig_face_s_index = origFace;
	inp.helm_index = m_pMyHuman->m_sHelmIndex;
	inp.score_bonus = pMobData->ScoreBonus;
	inp.special_bonus = pMobData->SpecialBonus;
	inp.skill_bonus = pMobData->SkillBonus;
	for (int r = 0; r < 4; ++r)
		inp.resist[r] = pMobData->Resist[r];
	inp.select_short_skill = static_cast<int8_t>(g_pObjectManager->m_cSelectShortSkill);
	for (int s = 0; s < 20; ++s)
		inp.short_skills[s] = static_cast<int8_t>(g_pObjectManager->m_cShortSkill[s]);
	inp.mount_dead = m_bMountDead ? 1u : 0u;
	inp.only_move = m_pMyHuman->m_cOnlyMove ? 1u : 0u;
	inp.face_mesh = static_cast<uint8_t>(m_pMyHuman->m_stLookInfo.FaceMesh);
	inp.speed_up = static_cast<int8_t>(m_pMyHuman->m_cSpeedUp);
	inp.speed_down = static_cast<int8_t>(m_pMyHuman->m_cSpeedDown);
	inp.freeze = static_cast<int8_t>(m_pMyHuman->m_cFreeze);
	inp.has_mantua = (m_pMyHuman->m_pMantua != nullptr) ? 1u : 0u;
	inp.mantua_skin0 = m_pMyHuman->m_pMantua ? static_cast<uint8_t>(m_pMyHuman->m_pMantua->m_Look.Skin0) : 0u;
	inp.mounted = (m_pMyHuman->m_cMount == 1) ? 1u : 0u;
	inp.mount_mesh0 = static_cast<uint8_t>(m_pMyHuman->m_stMountLook.Mesh0);
	inp.running = g_bRunning ? 1u : 0u;

	TmHudEvalOutC out{};
	if (!tmclient_ui_eval_hud_score(
		reinterpret_cast<const uint8_t*>(pMobData),
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pSpell),
		&inp,
		&out))
	{
		return;
	}

	pMobData->CurrentScore.Hp = out.clamped_hp;
	if (m_pHPBar)
	{
		m_pHPBar->m_GCProgress.nTextureSetIndex = out.hp_bar_tex;
		m_pHPBar->Update();
		m_pHPBar->SetMaxProgress(out.max_hp);
		m_pHPBar->SetCurrentProgress(out.clamped_hp);
	}

	char szStr[128]{};
	snprintf(szStr, sizeof(szStr), "%d", out.clamped_hp);
	if (m_pCHP)
		m_pCHP->SetText(szStr, 0);
	if (m_pCIHP)
		m_pCIHP->SetText(szStr, 0);

	if (m_pMPBar)
	{
		m_pMPBar->SetMaxProgress(out.max_mp);
		m_pMPBar->SetCurrentProgress(out.mp);
	}
	snprintf(szStr, sizeof(szStr), "%d", out.mp);
	if (m_pCMP)
		m_pCMP->SetText(szStr, 0);
	if (m_pCIMP)
		m_pCIMP->SetText(szStr, 0);
	if (m_pMainCharName)
		m_pMainCharName->SetText(pMobData->MobName, 0);

	if (!out.has_exp_hud)
		return;

	pMobData->Class = out.resolved_class;

	snprintf(szStr, sizeof(szStr), "%lld", static_cast<long long>(pMobData->Exp));
	if (m_pCIEXP)
	{
		m_pCIEXP->m_cComma = 1;
		m_pCIEXP->SetText(szStr, 0);
	}

	snprintf(szStr, sizeof(szStr), g_pMessageStringTable[304], g_pObjectManager->m_nFakeExp, out.fake_exp_pct);
	if (m_pGridCharFace)
	{
		m_pGridCharFace->m_GCPanel.nTextureSetIndex = 541;
		m_pGridCharFace->m_GCPanel.nTextureIndex = out.char_face_tex_idx;
	}
	if (m_pCIFakeExp)
	{
		m_pCIFakeExp->SetText(szStr, 0);
		m_pCIFakeExp->SetTextColor(out.fake_exp_color);
	}
	if (m_pExpHold)
		m_pExpHold->SetVisible(out.exp_hold_visible ? 1 : 0);

	m_Level = out.display_level;
	snprintf(szStr, sizeof(szStr), "%d", out.display_level);
	if (m_pCLevel)
		m_pCLevel->SetText(szStr, 0);
	if (m_pMainInfo2_Lv)
		m_pMainInfo2_Lv->SetText(szStr, 0);

	snprintf(szStr, sizeof(szStr), "%lld", static_cast<long long>(out.next_level_exp));
	if (m_pCIEXPE)
	{
		m_pCIEXPE->m_cComma = 1;
		m_pCIEXPE->SetText(szStr, 0);
	}

	snprintf(szStr, sizeof(szStr), "%d", pMobData->ScoreBonus);
	if (m_pScBonus)
		m_pScBonus->SetText(szStr, 0);
	snprintf(szStr, sizeof(szStr), "%d", pMobData->SpecialBonus);
	if (m_pSpBonus)
		m_pSpBonus->SetText(szStr, 0);
	snprintf(szStr, sizeof(szStr), "%d", pMobData->SkillBonus);
	if (m_pSkBonus)
		m_pSkBonus->SetText(szStr, 0);

	char szMoney[64]{};
	char szRMoney[64]{};
	snprintf(szMoney, sizeof(szMoney), "%10d", pMobData->Coin);
	snprintf(szRMoney, sizeof(szRMoney), "%10d", g_pObjectManager->m_RMBCount);
	m_Coin = pMobData->Coin;
	m_RMB = g_pObjectManager->m_RMBCount;
	if (m_pMoney1)
	{
		m_pMoney1->m_cComma = 1;
		m_pMoney1->SetText(szMoney, 0);
	}
	if (m_pMoney4)
	{
		m_pMoney4->m_cComma = 1;
		m_pMoney4->SetText(szRMoney, 0);
	}
	if (m_pMoney2)
	{
		m_pMoney2->m_cComma = 1;
		m_pMoney2->SetText(szMoney, 0);
	}
	snprintf(szMoney, sizeof(szMoney), "%10d", pMobData->Coin - m_nBet);
	if (m_pMoney3)
	{
		m_pMoney3->m_cComma = 1;
		m_pMoney3->SetText(szMoney, 0);
	}

	char szNameTemp[128]{};
	snprintf(szNameTemp, sizeof(szNameTemp), "[%s]:%d", pMobData->MobName, static_cast<int>(strlen(pMobData->MobName)));
	if (m_pCIName)
		m_pCIName->SetText(szNameTemp, 1);

	char szValue[64]{};
	snprintf(szValue, sizeof(szValue), "%d", m_pMyHuman->m_nTotalKill);
	if (m_pMyHuman->m_pKillLabel)
		m_pMyHuman->m_pKillLabel->SetText(szValue, 0);
	if (m_pCIGuild)
	{
		m_pCIGuild->SetText(szValue, 0);
		m_pCIGuild->SetTextColor(0xFFAAAAAA);
	}

	const int clsIdx = out.resolved_class < 4 ? static_cast<int>(out.resolved_class) : 0;
	const int faceIdx = pMobData->Equip[0].sIndex;
	if (faceIdx >= 40)
	{
		if (m_pCIClass)
			m_pCIClass->SetText(const_cast<char*>("Monster"), 0);
		if (m_pCIClass2)
			m_pCIClass2->SetText(const_cast<char*>(" "), 0);
	}
	else if (faceIdx >= 0 && faceIdx % 10 >= 6)
	{
		const int baseCls = (faceIdx / 10 >= 0 && faceIdx / 10 < 4) ? (faceIdx / 10) : 0;
		if (m_pCIClass)
			m_pCIClass->SetText(g_pMessageStringTable[121 + clsIdx], 0);
		if (m_pCIClass2)
			m_pCIClass2->SetText(g_pMessageStringTable[121 + baseCls], 0);
	}
	else
	{
		if (m_pCIClass)
			m_pCIClass->SetText(g_pMessageStringTable[121 + clsIdx], 0);
		if (m_pCIClass2)
			m_pCIClass2->SetText(const_cast<char*>(" "), 0);
	}

	snprintf(szStr, sizeof(szStr), "%d", pMobData->CurrentScore.Str);
	if (m_pCIStr)
		m_pCIStr->SetText(szStr, 0);
	snprintf(szStr, sizeof(szStr), "%d", pMobData->CurrentScore.Int);
	if (m_pCIInt)
		m_pCIInt->SetText(szStr, 0);
	snprintf(szStr, sizeof(szStr), "%d", pMobData->CurrentScore.Dex);
	if (m_pCIDex)
		m_pCIDex->SetText(szStr, 0);
	snprintf(szStr, sizeof(szStr), "%d", pMobData->CurrentScore.Con);
	if (m_pCICon)
		m_pCICon->SetText(szStr, 0);

	SText* specialWidgets[4] = { m_pCISpecial1, m_pCISpecial2, m_pCISpecial3, m_pCISpecial4 };
	for (int s = 0; s < 4; ++s)
	{
		snprintf(szStr, sizeof(szStr), "%3d/%3d", pMobData->CurrentScore.Special[s], out.mastery_caps[s]);
		if (specialWidgets[s])
			specialWidgets[s]->SetText(szStr, 0);
	}

	for (int l = 0; l < 3; ++l)
	{
		if (m_pExpLamp[l])
			m_pExpLamp[l]->m_GCPanel.nTextureIndex = out.lamps[l];
	}
	for (int n = 0; n < 10; ++n)
	{
		if (m_pExpProgress[n])
		{
			m_pExpProgress[n]->SetMaxProgress(out.bars_max[n]);
			m_pExpProgress[n]->SetCurrentProgress(out.bars_cur[n]);
		}
	}

	if (!(unFlag & 1))
	{
		for (int i = 0; i < 24; ++i)
		{
			if (!m_pSkillSecGrid[i])
				continue;
			const int16_t want = out.sec_mortal[i];
			if (want < 0)
			{
				m_pSkillSecGrid[i]->Empty();
				continue;
			}
			auto* pOld = m_pSkillSecGrid[i]->GetItem(0, 0);
			if (pOld && pOld->GetItem() && pOld->GetItem()->sIndex == want)
				continue;
			m_pSkillSecGrid[i]->Empty();
			auto* pStructItem = new STRUCT_ITEM{};
			pStructItem->sIndex = want;
			if (auto* ipCtrlItem = new SGridControlItem(nullptr, pStructItem, 0.0f, 0.0f))
				m_pSkillSecGrid[i]->AddItemInEmpty(ipCtrlItem);
		}
		for (int i = 0; i < 12; ++i)
		{
			if (!m_pSkillSecGrid2[i])
				continue;
			const int16_t want = out.sec_sephira[i];
			if (want < 0)
			{
				m_pSkillSecGrid2[i]->Empty();
				continue;
			}
			auto* pOld = m_pSkillSecGrid2[i]->GetItem(0, 0);
			if (pOld && pOld->GetItem() && pOld->GetItem()->sIndex == want)
				continue;
			m_pSkillSecGrid2[i]->Empty();
			auto* pStructItem = new STRUCT_ITEM{};
			pStructItem->sIndex = want;
			if (auto* ipCtrlItem = new SGridControlItem(nullptr, pStructItem, 0.0f, 0.0f))
				m_pSkillSecGrid2[i]->AddItemInEmpty(ipCtrlItem);
		}
		if (m_pGridSkillBelt)
		{
			for (int i = 0; i < 8; ++i)
			{
				const int16_t want = out.belt_passive[i];
				auto* pCur = m_pGridSkillBelt->GetItem(i % 4, i / 4);
				const int16_t curIdx = (pCur && pCur->GetItem()) ? pCur->GetItem()->sIndex : -1;
				if (curIdx == want)
					continue;
				auto* pOldItem = m_pGridSkillBelt->PickupItem(i % 4, i / 4);
				if (want >= 0)
				{
					auto* pItem = new STRUCT_ITEM{};
					pItem->sIndex = want;
					m_pGridSkillBelt->AddItem(new SGridControlItem(nullptr, pItem, 0.0f, 0.0f), i % 4, i / 4);
				}
				if (g_pCursor && g_pCursor->m_pAttachedItem == pOldItem)
					g_pCursor->m_pAttachedItem = nullptr;
				SAFE_DELETE(pOldItem);
			}
		}
	}

	SPanel* slPanels[4] = { m_pSLPanel1, m_pSLPanel2, m_pSLPanel3, m_pSkillCover };
	for (auto* pPanel : slPanels)
	{
		if (!pPanel)
			continue;
		pPanel->SetVisible(out.sl_panel_visible ? 1 : 0);
		if (out.sl_panel_visible)
			pPanel->m_GCPanel.nTextureIndex = out.sl_panel_tex_idx;
	}

	SText* captionWidgets[7] = {
		m_pCISp1Caption, m_pCISp2Caption, m_pCISp3Caption, m_pCISp4Caption,
		m_pSkillSec1, m_pSkillSec2, m_pSkillSec3
	};
	for (int c = 0; c < 7; ++c)
	{
		if (captionWidgets[c])
			captionWidgets[c]->SetText(g_pMessageStringTable[out.caption_msg_indices[c]], 0);
	}

	snprintf(szStr, sizeof(szStr), "%d", pMobData->CurrentScore.Damage);
	if (m_pDamage)
		m_pDamage->SetText(szStr, 0);

	snprintf(szStr, sizeof(szStr), "%d", out.skill_damage);
	if (m_pSkillDam)
	{
		m_pSkillDam->SetText(szStr, 0);
		if (out.skill_dam_tinted)
			m_pSkillDam->SetTextColor(0xFFBBBBFF);
	}

	if (!m_pMyHuman->m_cOnlyMove)
		m_pMyHuman->m_fMaxSpeed = out.new_max_speed;

	snprintf(szStr, sizeof(szStr), "%d", out.speed_int);
	if (m_pSpeed)
		m_pSpeed->SetText(szStr, 0);

	snprintf(szStr, sizeof(szStr), "%d", pMobData->CurrentScore.Ac);
	if (m_pDefence)
		m_pDefence->SetText(szStr, 0);

	snprintf(szStr, sizeof(szStr), "%d%%", out.attack_speed_pct);
	if (m_pAttackSpeed)
		m_pAttackSpeed->SetText(szStr, 0);

	snprintf(szStr, sizeof(szStr), "%d.%d%%", out.critical_tenths / 10, out.critical_tenths % 10);
	if (m_pCritical)
		m_pCritical->SetText(szStr, 0);

	SText* resistWidgets[4] = { m_pRegist1, m_pRegist2, m_pRegist3, m_pRegist4 };
	for (int r = 0; r < 4; ++r)
	{
		snprintf(szStr, sizeof(szStr), "%d", out.resists_display[r]);
		if (resistWidgets[r])
			resistWidgets[r]->SetText(szStr, 0);
	}

	TmHudAffectsOutC affOut{};
	tmclient_ui_eval_affects_soa(
		m_pMyHuman->m_usAffect,
		reinterpret_cast<const uint8_t*>(m_pMyHuman->m_stAffect),
		m_nYear,
		m_nDays,
		&affOut);

	for (int i = 0; i < 32; ++i)
	{
		if (m_pAffectL[i])
		{
			const int t = affOut.label_type_idx[i];
			if (t >= 0 && t < 50)
				m_pAffectL[i]->SetText(g_pAffectTable[t], 0);
			else
				m_pAffectL[i]->SetText(const_cast<char*>(" "), 0);
		}
	}

	char szVal[64]{};
	for (int i = 0; i < 32; ++i)
	{
		if ((affOut.active_mask & (1u << i)) != 0)
		{
			if (m_pMyHuman->m_stAffect[i].Time < 1000000u)
				snprintf(szVal, sizeof(szVal), "%5u", m_pMyHuman->m_stAffect[i].Time);
			else if (affOut.is_rental[i])
				snprintf(szVal, sizeof(szVal), g_pMessageStringTable[291], affOut.rental_free_days[i]);

			if (i == 0 && m_pAffectL[0] && m_pAffect[0] && affOut.has_slot0_color)
				m_pAffect[0]->SetTextColor(affOut.slot0_food_color);

			if (m_pMiniPanel && m_pAffectIcon[i])
			{
				m_pAffectIcon[i]->m_GCPanel.nTextureIndex = affOut.icon_tex[i];
				m_pAffectIcon[i]->m_GCPanel.nLayer = 29;
			}
		}
		else
		{
			if (m_pAffectL[i])
				m_pAffectL[i]->SetVisible(0);
			if (m_pAffectIcon[i] && m_pMiniPanel)
			{
				m_pAffectIcon[i]->SetVisible(0);
				m_dwAffectBlinkTime[i] = 0;
			}
		}
	}

	if (m_pCargoCoin)
	{
		snprintf(szVal, sizeof(szVal), "%10d", g_pObjectManager->m_nCargoCoin);
		m_pCargoCoin->m_cComma = 1;
		m_pCargoCoin->SetText(szVal, 0);
		if (m_pMyCargoCoin)
			m_pMyCargoCoin->SetText(szVal, 0);
	}

	if (m_pKingDomFlag)
	{
		if (!out.kingdom_flag_visible)
		{
			m_pKingDomFlag->SetVisible(0);
		}
		else
		{
			char szTemp[256]{};
			m_pKingDomFlag->m_GCPanel.nTextureIndex = out.kingdom_flag_tex_idx;
			const int mantleIdx = pMobData->Equip[15].sIndex;
			if (m_pFlagDescText[0] && mantleIdx >= 0 && mantleIdx < MAX_ITEMLIST)
				m_pFlagDescText[0]->SetText(g_pItemList[mantleIdx].Name, 0);
			if (m_pFlagDescText[1])
			{
				snprintf(szTemp, sizeof(szTemp), "%s %d", g_pMessageStringTable[80], BASE_GetItemAbility(&pMobData->Equip[15], 3));
				m_pFlagDescText[1]->SetText(szTemp, 0);
			}
			if (m_pFlagDescText[2])
			{
				snprintf(szTemp, sizeof(szTemp), "%s %d", g_pMessageStringTable[81], BASE_GetItemAbility(&pMobData->Equip[15], 4));
				m_pFlagDescText[2]->SetText(szTemp, 0);
			}
			m_pKingDomFlag->SetVisible(1);
		}
	}

	if (m_pBtnMountRun)
	{
		if (out.mount_run_enabled)
		{
			m_pBtnMountRun->m_bEnable = 1;
			m_pBtnMountRun->m_bSelected = out.mount_run_selected ? 1 : 0;
		}
		else
		{
			m_pBtnMountRun->m_bEnable = 0;
		}
	}

	SetPosPKRun();
}

void TMFieldScene::UpdateSkillBelt()
{
	if (!g_pObjectManager)
		return;

	int16_t bar1[10]{};
	int16_t bar2[10]{};
	int8_t highlight = -1;
	tmclient_ui_eval_skill_belts(
		reinterpret_cast<const int8_t*>(g_pObjectManager->m_cShortSkill),
		static_cast<int8_t>(g_pObjectManager->m_cSelectShortSkill),
		bar1,
		bar2,
		&highlight);

	if (m_pGridSkillBelt2)
	{
		for (int i = 0; i < 10; ++i)
		{
			auto* pReturnItem2 = m_pGridSkillBelt2->PickupItem(i, 0);
			if (bar1[i] >= 0)
			{
				auto* pStructItem2 = new STRUCT_ITEM{};
				pStructItem2->sIndex = bar1[i];
				if (auto* pSkillItem = new SGridControlItem(nullptr, pStructItem2, 0.0f, 0.0f))
				{
					m_pGridSkillBelt2->AddSkillItem(pSkillItem, i, 0);
					if (highlight == i)
						pSkillItem->m_GCObj.nTextureSetIndex = 200;
				}
			}
			if (g_pCursor && g_pCursor->m_pAttachedItem == pReturnItem2)
				g_pCursor->m_pAttachedItem = nullptr;
			SAFE_DELETE(pReturnItem2);
		}
	}

	if (m_pGridSkillBelt3)
	{
		for (int i = 0; i < 10; ++i)
		{
			auto* pReturnItem3 = m_pGridSkillBelt3->PickupItem(i, 0);
			if (bar2[i] >= 0)
			{
				auto* pStructItem3 = new STRUCT_ITEM{};
				pStructItem3->sIndex = bar2[i];
				if (auto* pSkillItem = new SGridControlItem(nullptr, pStructItem3, 0.0f, 0.0f))
				{
					m_pGridSkillBelt3->AddSkillItem(pSkillItem, i, 0);
					if (highlight == i + 10)
						pSkillItem->m_GCObj.nTextureSetIndex = 200;
				}
			}
			if (g_pCursor && g_pCursor->m_pAttachedItem == pReturnItem3)
				g_pCursor->m_pAttachedItem = nullptr;
			SAFE_DELETE(pReturnItem3);
		}
	}
}

void TMFieldScene::UpdateMyHuman()
{
	STRUCT_MOB* pMobData = &g_pObjectManager->m_stMobData;
	
	SANC_INFO stSancInfo{};
	memcpy(&stSancInfo, &m_pMyHuman->m_stOldSancInfo, sizeof(stSancInfo));

	m_pMyHuman->SetPacketMOBItem(&g_pObjectManager->m_stMobData);

	if ((unsigned char)stSancInfo.Sanc0 > 0 && pMobData->Equip[0].sIndex != 32)
		memcpy(&m_pMyHuman->m_stSancInfo, &stSancInfo, sizeof(stSancInfo));

	float fCon = (float)m_pMyHuman->m_stScore.Con;
	m_pMyHuman->SetCharHeight(fCon);
	m_pMyHuman->SetRace(pMobData->Equip[0].sIndex);

	int nWeaponTypeL = BASE_GetItemAbility(&pMobData->Equip[6], 21);
	if (nWeaponTypeL == 41)
	{
		m_pMyHuman->m_stLookInfo.RightMesh = m_pMyHuman->m_stLookInfo.LeftMesh;
		m_pMyHuman->m_stLookInfo.RightSkin = m_pMyHuman->m_stLookInfo.LeftSkin;
		m_pMyHuman->m_stSancInfo.Sanc6 = m_pMyHuman->m_stSancInfo.Sanc7;
		m_pMyHuman->m_stSancInfo.Legend6 = m_pMyHuman->m_stSancInfo.Legend7;
	}

	m_pMyHuman->InitObject();
	m_pMyHuman->CheckWeapon(pMobData->Equip[6].sIndex, pMobData->Equip[7].sIndex);
	m_pMyHuman->InitAngle(0.0f, m_pMyHuman->m_fAngle, 0.0f);

	m_pMyHuman->CheckAffect();
	SetSanc();
}

void TMFieldScene::SetMyHumanExp(long long unExp, int nFakeExp)
{
	auto pMobData = &g_pObjectManager->m_stMobData;

	long long nExp = unExp - pMobData->Exp;
	int nFExp = g_pObjectManager->m_nFakeExp - nFakeExp;

	if (nExp == 0 && nFExp == 0)
		return;

	pMobData->Exp = unExp;
	g_pObjectManager->m_nFakeExp = nFakeExp;

	memcpy(&m_pMyHuman->m_stScore, &pMobData->CurrentScore, sizeof(pMobData->CurrentScore));

	UpdateScoreUI(0);

	int nTX = 0;
	int nTY = 0;
	if (nExp >= 0 && BASE_Get3DTo2DPos(m_pMyHuman->m_vecPosition.x, m_pMyHuman->m_fHeight + 1.0f, m_pMyHuman->m_vecPosition.y, &nTX, &nTY))
	{
		char szStr[128]{};
		sprintf(szStr, "Exp +%d", static_cast<unsigned int>(nExp));

		m_pExtraContainer->AddChild(new TMFont3(szStr, nTX, nTY + (int)(RenderDevice::m_fHeightRatio * 80.0f), 0xFFFF8866, 0.5f, 0, 1, 1200, 0, 1));

		sprintf(szStr, g_pMessageStringTable[148], nExp);
		if (!m_bShowExp)
		{
			if (m_pChatListnotice)
				m_pChatListnotice->AddItem(new SListBoxItem(szStr, 0xFFCCAAFF, 0.0f, 0.0f, 300.0f, 16.0f, 0, 0x77777777, 1, 0));
		}
	}
	if (nFExp > 0 && BASE_Get3DTo2DPos(m_pMyHuman->m_vecPosition.x, m_pMyHuman->m_fHeight + 1.0f, m_pMyHuman->m_vecPosition.y, &nTX, &nTY))
	{
		char szStr[128]{};
		sprintf(szStr, "Cp -%d", nFExp);

		m_pExtraContainer->AddChild(new TMFont3(szStr, nTX, nTY + (int)(RenderDevice::m_fHeightRatio * 80.0f), 0xFFFF8866, 1.0f, 0, 1, 1500, 0, 1));

		sprintf(szStr, g_pMessageStringTable[305], nFExp);
		if (!m_bShowExp)
		{
			if (m_pChatListnotice)
				m_pChatListnotice->AddItem(new SListBoxItem(szStr, 0xFFCCAAFF, 0.0f, 0.0f, 300.0f, 16.0f, 0, 0x77777777, 1, 0));
		}
	}
}

void TMFieldScene::SetAutoOption(int nIndex, char* szString)
{
}

void TMFieldScene::SetAutoSkillNum(int nCount)
{
	m_nAutoSkillNum = nCount;

	if (m_pAutoSkillPanel)
	{
		for (int i = 1; i <= 10; ++i)
		{
			if (i > nCount)
				m_pAutoSkillPanelChild[i - 1]->SetVisible(0);
			else
				m_pAutoSkillPanelChild[i - 1]->SetVisible(1);
		}
	}
}

void TMFieldScene::SetCameraView()
{
	SetCameraViewMode(-1);
}

void TMFieldScene::SetCameraViewMode(int targetMode)
{
	if (!g_pObjectManager || !g_pObjectManager->m_pCamera)
		return;

	auto* pCamera = g_pObjectManager->m_pCamera;
	if (pCamera->m_dwSetTime)
		return;

	auto* pFocused = pCamera->GetFocusedObject();
	const int32_t posX = pFocused ? static_cast<int32_t>(pFocused->m_vecPosition.x)
		: (m_pMyHuman ? static_cast<int32_t>(m_pMyHuman->m_vecPosition.x) : 0);
	const int32_t posY = pFocused ? static_cast<int32_t>(pFocused->m_vecPosition.y)
		: (m_pMyHuman ? static_cast<int32_t>(m_pMyHuman->m_vecPosition.y) : 0);

	TmCameraPresetC cam{};
	if (!tmclient_ui_eval_camera(
		m_nCameraMode,
		targetMode,
		m_bIsDungeon,
		posX,
		posY,
		pCamera->m_fMaxCamLen,
		&cam))
	{
		return;
	}

	m_nCameraMode = cam.new_mode;
	pCamera->m_nQuaterView = 0;
	pCamera->m_fVerticalAngle = cam.vertical_angle;
	pCamera->m_fHorizonAngle = cam.horizon_angle;
	pCamera->m_fSightLength = cam.sight_length;
	pCamera->m_fWantLength = cam.sight_length;
	pCamera->m_fCamHeight = cam.cam_height;
	if (g_pDevice)
		g_pDevice->m_bFog = 1;
	if (m_pSky)
		m_pSky->m_bVisible = 0;
	m_bQuater = 0;

	if (m_pControlContainer)
	{
		if (auto* pBtnCamera = static_cast<SButton*>(m_pControlContainer->FindControl(308)))
			pBtnCamera->SetSelected(m_bQuater);
	}
}

void TMFieldScene::InitCameraView()
{
	auto pCamera = g_pObjectManager->m_pCamera;
	pCamera->m_nQuaterView = 0;
	pCamera->m_fVerticalAngle = -0.78539819f;
	pCamera->m_fSightLength = pCamera->m_fMaxCamLen;
	pCamera->m_fWantLength = pCamera->m_fMaxCamLen;
	pCamera->m_fCamHeight = 0.33000001f;
	pCamera->m_fHorizonAngle = 0.78539819f;
	g_pDevice->m_bFog = 1;
	m_pSky->m_bVisible = 0;
	m_bQuater = 0;
	m_bTab = 0;
	pCamera->EarthQuake(10);
}

void TMFieldScene::SetPK()
{
	TMFieldScene::m_bPK = TMFieldScene::m_bPK == 0;

	m_PkButton->SetSelected(TMFieldScene::m_bPK == 0);
	m_PkButton->Update();

	auto pBtnPK = (SButton*)m_pControlContainer->FindControl(306);
	MSG_STANDARDPARM stParam{};
	stParam.Header.ID = g_pObjectManager->m_dwCharID;
	stParam.Header.Type = MSG_SetPKMode_Opcode;
	stParam.Parm = TMFieldScene::m_bPK;
	SendOneMessage((char*)&stParam, sizeof(stParam));

	if (pBtnPK)
		pBtnPK->SetSelected(TMFieldScene::m_bPK);
}

void TMFieldScene::SetAutoTarget()
{
	m_cAutoAttack = m_cAutoAttack == 0;

	auto pBtnAuto = static_cast<SButton*>(m_pControlContainer->FindControl(312u));

	if (m_cAutoAttack == 0)
		m_pTargetHuman = nullptr;

	if (pBtnAuto)
		pBtnAuto->SetSelected(m_cAutoAttack);

	m_pAutoSkillPanel->SetVisible(m_cAutoAttack);
}

void TMFieldScene::SetWhisper(char cOn)
{
	m_cWhisper = cOn;
	const int bSelected = cOn ? 1 : 0;

	if (m_pChatWhisper)
	{
		m_pChatWhisper->m_bSelected = bSelected;
		m_pChatWhisper->Update();
	}
	if (m_pChatWhisper_C)
	{
		m_pChatWhisper_C->m_bSelected = !bSelected;
		m_pChatWhisper_C->Update();
	}
}

void TMFieldScene::SetPartyChat(char cOn)
{
	const int bSelected = cOn ? 1 : 0;

	if (m_pChatParty)
	{
		m_pChatParty->m_bSelected = bSelected;
		m_pChatParty->Update();
	}
	if (m_pChatParty_C)
	{
		m_pChatParty_C->m_bSelected = !bSelected;
		m_pChatParty_C->Update();
	}
}

void TMFieldScene::SetGuildChat(char cOn)
{
	const int bSelected = cOn ? 1 : 0;

	if (m_pChatGuild)
	{
		m_pChatGuild->m_bSelected = bSelected;
		m_pChatGuild->Update();
	}
	if (m_pChatGuild_C)
	{
		m_pChatGuild_C->m_bSelected = !bSelected;
		m_pChatGuild_C->Update();
	}
}

void TMFieldScene::SetKingDomChat(char cOn)
{
	const int bSelected = cOn ? 1 : 0;

	if (m_pKingDomGuild)
	{
		m_pKingDomGuild->m_bSelected = bSelected;
		m_pKingDomGuild->Update();
	}
}

void TMFieldScene::SetMyHumanMagic()
{
	;
}

void TMFieldScene::InitBoard()
{
	if (m_pGMsgPanel)
	{
		SListBoxBoardItem* pBoardItem = new SListBoxBoardItem((char*)"0",
			g_pMessageStringTable[176],
			g_pMessageStringTable[177],
			g_pMessageStringTable[178],
			g_pMessageStringTable[179],
			g_pMessageStringTable[180],
			0x5588FFFFu,
			1);

		pBoardItem->SetControlID(824);
		pBoardItem->SetPos(4.0f, 28.0f);
		m_pGMsgListPanel->AddChild(pBoardItem);

		m_pButtonBox = new SButtonBox(4.0f, 320.0f, 500.0f, 16.0f, 1, 10, 1, 1, 10, 1, 10);
		m_pButtonBox->SetControlID(826);
		m_pButtonBox->SetEventListener(m_pControlContainer ? m_pControlContainer : nullptr);

		m_pGMsgListPanel->AddChild(m_pButtonBox);
		m_pGMsgPanel->SetVisible(0);
	}

	m_pHelpPanel = (SPanel*)m_pControlContainer->FindControl(864);
	if (m_pHelpPanel)
	{
		m_pHelpText = (SText*)m_pControlContainer->FindControl(865);
		m_pHelpButton[0] = (SButton*)m_pControlContainer->FindControl(867);
		m_pHelpList[0] = (SListBox*)m_pControlContainer->FindControl(868);
		m_pHelpButton[1] = (SButton*)m_pControlContainer->FindControl(869);
		m_pHelpList[1] = (SListBox*)m_pControlContainer->FindControl(870);
		m_pHelpButton[2] = (SButton*)m_pControlContainer->FindControl(871);
		m_pHelpList[2] = (SListBox*)m_pControlContainer->FindControl(872);
		m_pHelpButton[3] = (SButton*)m_pControlContainer->FindControl(873);
		m_pHelpList[3] = (SListBox*)m_pControlContainer->FindControl(874);
		m_pHelpMemo = (SButton*)m_pControlContainer->FindControl(875);
		m_pHelpSummon = (SButton*)m_pControlContainer->FindControl(878);

		m_pHelpSummon->m_cAlwaysAlt = 1;
		m_pHelpSummon->m_cBlink = 1;

		m_pHelpSummon->m_pAltText->SetPos(-26.0f * RenderDevice::m_fWidthRatio,
			-17.0f * RenderDevice::m_fHeightRatio);
		m_pHelpMemo->m_pAltText->SetPos(-26.0f * RenderDevice::m_fWidthRatio,
			-17.0f * RenderDevice::m_fHeightRatio);

		m_pHelpSummon->m_cAlwaysAlt = 0;
		m_pHelpMemo->m_nPosX = (float)(665.0f * RenderDevice::m_fWidthRatio)
			+ m_pMainInfo1->m_nPosX;
		m_pHelpMemo->m_nPosY = m_pMainInfo1->m_nPosY
			- (float)(105.0f * RenderDevice::m_fHeightRatio);
		m_pHelpMemo->m_cBlink = 1;
		m_pHelpSummon->m_nPosX = (float)(616.0f * RenderDevice::m_fWidthRatio)
			+ m_pMainInfo1->m_nPosX;
		m_pHelpSummon->m_nPosY = m_pMainInfo1->m_nPosY
			- (float)(90.0f * RenderDevice::m_fHeightRatio);

		LoadMsgText(m_pHelpList[0], (char*)"UI\\interface.txt");
		LoadMsgText(m_pHelpList[1], (char*)"UI\\command.txt");
		LoadMsgText(m_pHelpList[2], (char*)"UI\\etc.txt");

		if (m_pHelpList[1])
			m_pHelpList[1]->SetVisible(0);
		if (m_pHelpList[2])
			m_pHelpList[2]->SetVisible(0);
		if (m_pHelpList[3])
			m_pHelpList[3]->SetVisible(0);
		if (m_pHelpMemo)
			m_pHelpMemo->SetVisible(0);
		if (m_pHelpSummon)
			m_pHelpSummon->SetVisible(0);

		m_pHelpPanel->SetVisible(0);
		m_pHelpPanel->SetPos(((float)g_pDevice->m_dwScreenWidth * 0.5f) - (m_pHelpPanel->m_nWidth * 0.5f),
			((float)g_pDevice->m_dwScreenHeight * 0.5f) - (m_pHelpPanel->m_nHeight * 0.6f));

		m_pHelpInterface = (SPanel*)m_pControlContainer->FindControl(6067);
		for (int i = 0; i < 3; ++i)
		{
			m_pHelpInterfacePanel[i] = (SPanel*)m_pControlContainer->FindControl(i + 6064);
			m_pHelpInterfaceList[i] = (SListBox*)m_pControlContainer->FindControl(i + 6074);
			if (i > 0)
				m_pHelpInterfacePanel[i]->SetVisible(0);
		}
		LoadMsgText(m_pHelpInterfaceList[0], (char*)"UI\\interface1.txt");
		LoadMsgText(m_pHelpInterfaceList[1], (char*)"UI\\interface2.txt");
		LoadMsgText(m_pHelpInterfaceList[2], (char*)"UI\\interface3.txt");
		m_nCurrInterfacePanelIndex = 0;
	}	

	m_pQuestPanel = (SPanel*)m_pControlContainer->FindControl(1054256);
	if (m_pQuestPanel)
	{
		m_pQuestButton[0] = (SButton*)m_pControlContainer->FindControl(1054259);
		m_pQuestList[0] = (SListBox*)m_pControlContainer->FindControl(1054260);
		m_pQuestContentList[0] = (SListBox*)m_pControlContainer->FindControl(1054261);
		m_pQuestButton[1] = (SButton*)m_pControlContainer->FindControl(1054262);
		m_pQuestList[1] = (SListBox*)m_pControlContainer->FindControl(1054263);
		m_pQuestContentList[1] = (SListBox*)m_pControlContainer->FindControl(1054264);
		m_pQuestButton[2] = (SButton*)m_pControlContainer->FindControl(1054265);
		m_pQuestList[2] = (SListBox*)m_pControlContainer->FindControl(1054266);
		m_pQuestContentList[2] = (SListBox*)m_pControlContainer->FindControl(1054267);
		m_pQuestButton[3] = (SButton*)m_pControlContainer->FindControl(1054268);
		m_pQuestList[3] = (SListBox*)m_pControlContainer->FindControl(1054269);
		m_pQuestContentList[3] = (SListBox*)m_pControlContainer->FindControl(1054271);

		if (m_pQuestList[0])
			m_pQuestList[0]->SetVisible(0);
		if (m_pQuestList[1])
			m_pQuestList[1]->SetVisible(0);
		if (m_pQuestList[2])
			m_pQuestList[2]->SetVisible(0);
		if (m_pQuestList[3])
			m_pQuestList[3]->SetVisible(0);

		if (m_pQuestContentList[0])
			m_pQuestContentList[0]->SetVisible(0);
		if (m_pQuestContentList[1])
			m_pQuestContentList[1]->SetVisible(0);
		if (m_pQuestContentList[2])
			m_pQuestContentList[2]->SetVisible(0);
		if (m_pQuestContentList[3])
			m_pQuestContentList[3]->SetVisible(0);

		m_pQuestPanel->SetVisible(0);

		m_pQuestList[0]->SetEventListener(m_pControlContainer ? m_pControlContainer : nullptr);
		m_pQuestList[1]->SetEventListener(m_pControlContainer ? m_pControlContainer : nullptr);
		m_pQuestList[2]->SetEventListener(m_pControlContainer ? m_pControlContainer : nullptr);
		m_pQuestList[3]->SetEventListener(m_pControlContainer ? m_pControlContainer : nullptr);

		m_pQuestPanel->SetPos(((float)g_pDevice->m_dwScreenWidth * 0.5f) - (m_pQuestPanel->m_nWidth * 0.5f),
			((float)g_pDevice->m_dwScreenHeight * 0.5f) - (m_pQuestPanel->m_nHeight * 0.6f));

		memset(m_pLevelQuest, 0, sizeof(m_pLevelQuest));

		LoadMsgLevel(m_pLevelQuest, "UI\\QuestSubjects.txt", 97);
		LoadMsgLevel(m_pLevelQuest, "UI\\QuestSubjects2.txt", 98);
		LoadMsgLevel(m_pLevelQuest, "UI\\QuestSubjects3.txt", 99);
		LoadMsgLevel(m_pLevelQuest, "UI\\QuestSubjects4.txt", 101);
		LoadMsgLevel(m_pLevelQuest, "UI\\QuestMessage.txt", 100);

		m_pQuestMemo = (SButton*)m_pControlContainer->FindControl(1054273);
		m_pQuestMemo->m_cAlwaysAlt = 1;
		m_pQuestMemo->m_cBlink = 1;

		m_pQuestMemo->m_pAltText->SetPos(-20.0f, -10.0f);

		m_pQuestMemo->m_nPosX = (float)(700.0f * RenderDevice::m_fWidthRatio)
			+ m_pMainInfo1->m_nPosX;
		m_pQuestMemo->m_nPosY = m_pMainInfo1->m_nPosY
			- (float)(105.0f * RenderDevice::m_fHeightRatio);

		if (!g_pObjectManager->m_stMobData.CurrentScore.Level)
		{
			const STRUCT_MOB* pMobData = &g_pObjectManager->m_stMobData;
			LoadMsgText3(m_pQuestList[0], 
				(char*)"UI\\QuestSubjects.txt",	
				g_pObjectManager->m_stMobData.CurrentScore.Level + 1, 
				g_pObjectManager->m_stMobData.Equip[0].sIndex % 10);
			LoadMsgText3(m_pQuestList[1],
				(char*)"UI\\QuestSubjects2.txt",
				pMobData->CurrentScore.Level + 1,
				pMobData->Equip[0].sIndex % 10);
			LoadMsgText3(m_pQuestList[2],
				(char*)"UI\\QuestSubjects3.txt",
				pMobData->CurrentScore.Level + 1,
				pMobData->Equip[0].sIndex % 10);
			LoadMsgText3(m_pQuestList[3],
				(char*)"UI\\QuestSubjects4.txt",
				pMobData->CurrentScore.Level + 1,
				pMobData->Equip[0].sIndex % 10);

			m_pQuestMemo->SetVisible(1);

			char szStr[128]{};
			unsigned int dwCol = 0xFFAAAAFF;
			if (m_pLevelQuest[pMobData->CurrentScore.Level] == 100)
				dwCol = LoadMsgText4(					
					szStr,
					sizeof szStr,
					(char*)"UI\\QuestMessage.txt",
					pMobData->CurrentScore.Level + 1,
					pMobData->Equip[0].sIndex % 10);
			else
				sprintf(szStr, g_pMessageStringTable[307]);

			SListBoxItem* pChatItem = new SListBoxItem(szStr, dwCol, 0.0f, 0.0f, 300.0f, 16.0f, 0, 0x77777777, 1, 0);

			if (pChatItem && m_pChatList)
				m_pChatList->AddItem(pChatItem);
		}
		else if (m_pQuestMemo)
		{
			m_pQuestMemo->SetVisible(0);
		}
	}

	auto asText = [&](unsigned int id) -> SText* {
		SControl* c = m_pControlContainer->FindControl(id);
		return (c && c->m_eCtrlType == CONTROL_TYPE::CTRL_TYPE_TEXT) ? static_cast<SText*>(c) : nullptr;
	};
	m_pPotalPanel = (SPanel*)m_pControlContainer->FindControl(12544);
	m_pPotalList = (SListBox*)m_pControlContainer->FindControl(12545);
	if (asText(12549) != nullptr)
	{
		// Legacy layout (12549..12552 = SText)
		m_pPotalText = asText(12549);
		m_pPotalText1 = asText(12550);
		m_pPotalText2 = asText(12551);
		m_pPotalText3 = asText(12552);
	}
	else
	{
		// Global FieldScene2.bin layout (12548/12549=SButton, 12550=SPanel, 12551/12552/12553/12560=SText)
		m_pPotalText = asText(12551);
		m_pPotalText1 = asText(12552);
		m_pPotalText2 = asText(12553);
		m_pPotalText3 = asText(12560);
	}

	m_pPotalPanel->SetPos(((float)g_pDevice->m_dwScreenWidth * 0.5f) - (m_pQuestPanel->m_nWidth * 0.5f),
		((float)g_pDevice->m_dwScreenHeight * 0.5f) - (m_pQuestPanel->m_nHeight * 0.6f));

	if (m_pPotalList)
	{
		m_pPotalList->SetEventListener(m_pControlContainer ? m_pControlContainer : nullptr);
	}

	if (m_pPotalPanel)
		m_pPotalPanel->SetVisible(0);

	for (int j = 0; j < 4; ++j)
	{
		m_pQuestList[j]->SetSize(200.0f, m_pQuestList[j]->m_nHeight);
		m_pQuestContentList[j]->SetSize(300.0f, m_pQuestContentList[j]->m_nHeight);
	}
}

int TMFieldScene::LoadMsgText(SListBox* pListBox, char* szFileName)
{
	FILE* fp = nullptr;
	fopen_s(&fp, szFileName, "rt");

	if (!fp)
		return 0;
	if (!pListBox)
		return 0;

	char szCol[7]{};

	char szTemp[256]{};
	char szText[256]{};

	unsigned int dwCol = 0;

	for (int i = 0; i < 100 && fgets(szTemp, 256, fp); ++i)
	{
		strncpy(szCol, szTemp, 6);
		sscanf(szCol, "%x", &dwCol);

		auto szRet = strstr(szTemp, "\n");
		if (szRet)
			szRet[0] = 0;

		if (szTemp[6] == ' ')
		{
			sprintf(szText, "%s", &szTemp[6]);
			pListBox->AddItem(new SListBoxItem(szText, dwCol | 0xFF000000, 0.0f, 0.0f, 400.0f, 16.0f, 0, 0x77777777, 1u, 0));
		}
	}
	if (pListBox->m_pScrollBar)
		pListBox->m_pScrollBar->SetCurrentPos(0);

	fclose(fp);
	return 1;
}

void TMFieldScene::SetPosPKRun()
{
	;
}

void TMFieldScene::SetRunMode()
{
	if (m_pMyHuman->m_cMount == 1 && 
		(m_pMyHuman->m_nMountSkinMeshType == 31 || m_pMyHuman->m_nMountSkinMeshType == 40 || m_pMyHuman->m_nMountSkinMeshType == 20 && 
		 m_pMyHuman->m_stMountLook.Mesh0 != 7 || m_pMyHuman->m_nMountSkinMeshType == 39))
	{
		g_bRunning = g_bRunning == 0;
		UpdateScoreUI(0);
	}
}

void TMFieldScene::UpdateFireWorkButton(int nIndex)
{
	if (nIndex >= 0 && nIndex <= 99 && m_pFireWorkPanel)
	{
		if (m_pFireWorkButton[nIndex])
		{
			m_pFireWorkButton[nIndex]->m_bSelected = m_pFireWorkButton[nIndex]->m_bSelected == 0;
			m_pFireWorkButton[nIndex]->Update();
		}
	}
}

void TMFieldScene::ClearFireWork()
{
	if (m_pFireWorkPanel)
	{
		for (int i = 0; i < 100; ++i)
		{
			m_pFireWorkButton[i]->m_bSelected = 0;
			m_pFireWorkButton[i]->Update();
		}
	}
}

void TMFieldScene::DrawCustomFireWork(int nIndex)
{
	// This func is funny haha xD
}

void TMFieldScene::TotoSelect()
{
}

void TMFieldScene::TotoBuy()
{
}

void TMFieldScene::TotoClose()
{
}

void TMFieldScene::SetQuestStatus(bool bStart)
{
	if (bStart == 1)
		m_dwQuestStartTime = timeGetTime();
	else
		m_dwQuestStartTime = 0;

	m_pQuestRemainTime->SetVisible(bStart);
}

void TMFieldScene::UpdateQuestTime()
{
	if (m_dwQuestStartTime)
	{
		int nLeftSecond = 900 - (timeGetTime() - m_dwQuestStartTime) / 1000;

		char strText[128]{};
		sprintf(strText, "[%02d:%02d]", nLeftSecond / 60, nLeftSecond % 60);

		m_pQuestRemainTime->SetText(strText, 0);
		if (!m_pQuestRemainTime->IsVisible())
			m_pQuestRemainTime->SetVisible(1);
	}
}

void TMFieldScene::SetButtonTextXY(SButton* pButton)
{
	if (m_pSystemPanel && pButton)
	{
		TMVector2 vecXY{};
		auto vec = pButton->GetPos();

		int nLen = strlen(pButton->m_GCPanel.pFont->m_szString);
		if (RenderDevice::m_fWidthRatio == 0.80000001f)
		{
			vecXY.x = 43.0f - ((float)(nLen - 1) * 3.0f);
			vecXY.y = 2.0f;
		}
		else if (RenderDevice::m_fWidthRatio == 1.28f)
		{
			vecXY.x = 66.0f - ((float)(nLen - 1) * 4.0f);
			vecXY.y = 5.0f;
		}
		else if (RenderDevice::m_fWidthRatio == 1.6f)
		{
			vecXY.x = 75.0f - ((float)(nLen - 1) * 5.0f);
			vecXY.y = 5.0f;
		}
		else if (RenderDevice::m_fWidthRatio == 2.0f)
		{
			vecXY.x = 90.0f - ((float)(nLen - 1) * 5.0f);
			vecXY.y = 5.0f;
		}

		pButton->m_GCPanel.pFont->m_nPosX = (int)((m_pSystemPanel->m_nPosX + vec.x) + vecXY.x);
		pButton->m_GCPanel.pFont->m_nPosY = (int)((m_pSystemPanel->m_nPosY + vec.y) + vecXY.y);
	}
}

void TMFieldScene::SysMsgChat(char* str)
{
	auto pEdit = m_pEditChat;
	auto pChatList = m_pChatListnotice;

	pChatList->AddItem(new SListBoxItem(str, 0xFFFFAAAA, 0.0f, 0.0f, 300.0f, 16.0f, 0, 0x77777777, 1, 0));
	pEdit->SetText((char*)"");

	m_pControlContainer->SetFocusedControl(nullptr);
	if (g_pObjectManager->m_bTvControl != 1)
		pEdit->SetText((char*)"");
}

void TMFieldScene::GetTimeString(char* szVal, int sTime, int nTime, int i)
{
	if (nTime >= 1000000)
	{
		int add = m_pMyHuman->m_stAffect[i].Time / 1000000;
		int Year = m_pMyHuman->m_stAffect[i].Time % 1000000 / 10000;
		int nYearDay = 365;
		if (!(Year % 4))
			nYearDay = 366;

		int nDafaultDay = 0;
		switch (add)
		{
		case 4:
			nDafaultDay = 7;
			break;
		case 5:
			nDafaultDay = 15;
			break;
		case 6:
			nDafaultDay = 30;
			break;
		}

		if (add)
			sprintf(szVal, g_pMessageStringTable[291], nDafaultDay - nYearDay * (m_nYear - Year) - (m_nDays - m_pMyHuman->m_stAffect[i].Time % 10000));
	}
	else if (sTime > 86400)
		sprintf(szVal, g_pMessageStringTable[291], sTime / 86400);
	else if (sTime > 3600)
		sprintf(szVal, g_pMessageStringTable[292], sTime / 3600);
	else if (sTime <= 600)
		sprintf(szVal, "%5d", sTime);
	else
		sprintf(szVal, g_pMessageStringTable[293], sTime / 60);
}

int TMFieldScene::StrByteCheck(char* szString)
{
	int value = 0;
	int byteCheck = 0;
	for (size_t i = 0; i < strlen(szString); ++i)
	{
		if (szString[i] >= 'A' && szString[i] <= 'z')
			++value;
		else if (byteCheck == 1)
		{
			++value;
			byteCheck = 0;
		}
		else
			byteCheck = 1;
	}

	return value;
}

void TMFieldScene::NewCCMode()
{
	;
}

void TMFieldScene::InsertInChatList(SListBox* pChatList, STRUCT_MOB *pMobData, SEditableText* pEditChat, unsigned int dwColor, int colorId, unsigned int startId)
{
	MSG_MessageWhisper stMsgWhisper{};
	stMsgWhisper.Header.ID = g_pObjectManager->m_dwCharID;
	stMsgWhisper.Header.Type = MSG_MessageWhisper_Opcode;
	stMsgWhisper.Color = colorId;

	sprintf(stMsgWhisper.MobName, "");
	snprintf(stMsgWhisper.String, sizeof(stMsgWhisper.String), "%s", pEditChat->GetText());
	BASE_TransCurse(stMsgWhisper.String);

	pEditChat->SetText((char*)"");

	SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));

	const size_t nMsgLen = strlen(stMsgWhisper.String);
	const char* szBody = (startId <= nMsgLen) ? &stMsgWhisper.String[startId] : "";
	char istrText[160]{};
	snprintf(istrText, sizeof(istrText), "[%s]> %s", pMobData->MobName, szBody);
	if (pChatList)
		pChatList->AddWrappedText(istrText, dwColor, 280.0f);
}
