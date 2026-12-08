#include "core/pch.h"
#include "ui/SGrid.h"
#include "ui/tmclient_inventory_ffi.h"
#include "core/TMGlobal.h"
#include "ui/SControlContainer.h"
#include "scene/TMFieldScene.h"
#include "core/TMUtil.h"

/// @file SGrid_Tooltip.cpp
/// @brief Humble View de tooltips de 14 linhas, destaques voláteis de drag-over e cápsulas (`tmclient-inventory`).

namespace
{
int SafeSelectedCharFace()
{
	if (!g_pObjectManager)
		return 0;
	const int slot = static_cast<int>(g_pObjectManager->m_cCharacterSlot);
	return (slot >= 0 && slot < 4) ? g_pObjectManager->m_stSelCharData.Equip[slot][0].sIndex : 0;
}

TMFieldScene* CurrentFieldScene()
{
	return (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD)
		? static_cast<TMFieldScene*>(g_pCurrentScene)
		: nullptr;
}
}

int SGridControl::MouseOver(int nCellX, int nCellY, int bPtInRect)
{
	auto pFScene = CurrentFieldScene();

	if (g_pCursor->GetStyle() != ECursorStyle::TMC_CURSOR_HAND)
	{
		if (g_pCursor->GetStyle() == ECursorStyle::TMC_CURSOR_PICKUP && g_pCursor->m_pAttachedItem)
		{
			if (g_pCurrentScene && g_pCurrentScene->m_pDescPanel)
				g_pCurrentScene->m_pDescPanel->SetVisible(0);

			auto* pAttached = g_pCursor->m_pAttachedItem;
			m_vecPickupedPos.x = nCellX;
			m_vecPickupedPos.y = nCellY;
			m_vecPickupedSize.x = pAttached->m_nCellWidth;
			m_vecPickupedSize.y = pAttached->m_nCellHeight;

			if (m_vecPickupedSize.x < 0 || m_vecPickupedSize.x > 16 || m_vecPickupedSize.y < 0 || m_vecPickupedSize.y > 16)
				return 2;

			if (pFScene && (pFScene->m_pGridInvList[0] == this || pFScene->m_pGridInvList[1] == this ||
				pFScene->m_pGridInvList[2] == this || pFScene->m_pGridInvList[3] == this ||
				pFScene->m_pCargoGrid == this))
			{
				const int gx = m_vecPickupedSize.x + nCellX;
				const int gy = m_vecPickupedSize.y + nCellY;
				if (gx > m_nColumnGridCount)
					m_vecPickupedSize.x -= gx - m_nColumnGridCount;
				if (gy > m_nRowGridCount)
					m_vecPickupedSize.y -= gy - m_nRowGridCount;
			}

			if (nCellX < 0 || nCellX >= m_nColumnGridCount || nCellY < 0 || nCellY >= m_nRowGridCount)
			{
				m_dwEnableColor = 0;
				return 2;
			}

			auto* pDst = GetItem(nCellX, nCellY);
			int16_t srcType = 1;
			int16_t srcPos = 0;
			if (pAttached->m_pGridControl)
			{
				srcType = CheckType(pAttached->m_pGridControl->m_eItemType, pAttached->m_pGridControl->m_eGridType);
				srcPos = CheckPos(pAttached->m_pGridControl->m_eItemType);
			}
			const int origFace = SafeSelectedCharFace();
			uint32_t outColor = 0;
			tmclient_evaluate_pickup_hover_raw(
				m_dwControlID,
				m_nRowGridCount,
				m_nColumnGridCount,
				static_cast<int32_t>(m_eItemType),
				static_cast<int32_t>(m_eGridType),
				nCellX,
				nCellY,
				(pDst && pDst->m_pItem) ? reinterpret_cast<const uint8_t*>(pDst->m_pItem) : nullptr,
				pAttached->m_pItem ? reinterpret_cast<const uint8_t*>(pAttached->m_pItem) : nullptr,
				pAttached->m_nCellWidth,
				pAttached->m_nCellHeight,
				srcType,
				srcPos,
				reinterpret_cast<const uint8_t*>(&g_pObjectManager->m_stMobData),
				origFace,
				reinterpret_cast<const uint8_t*>(g_pItemList),
				&outColor);
			m_dwEnableColor = outColor;

			if (pDst && pDst->m_pItem && pAttached->m_pItem
				&& BASE_GetItemAbility(pAttached->m_pItem, 38) == 190
				&& m_eGridType == TMEGRIDTYPE::GRID_DEFAULT)
			{
				m_vecPickupedPos.x = pDst->m_nCellIndexX;
				m_vecPickupedPos.y = pDst->m_nCellIndexY;
				m_vecPickupedSize.x = pDst->m_nCellWidth;
				m_vecPickupedSize.y = pDst->m_nCellHeight;
			}
		}
		return 2;
	}

	m_dwEnableColor = 0;
	m_vecPickupedPos = IVector2{0, 0};
	m_vecPickupedSize = IVector2{0, 0};
	if (!bPtInRect && g_pCurrentScene && g_pCurrentScene->m_pDescPanel)
		return 0;

	if (!pFScene)
		return 0;

	auto* pItem = GetItem(nCellX, nCellY);
	auto* pDescPanel = pFScene->m_pDescPanel;
	if (pDescPanel)
	{
		pDescPanel->SetAlwaysOnTop(0);
		pDescPanel->SetVisible(0);
	}
	if (pFScene->m_pParamText[13])
		pFScene->m_pParamText[13]->SetTextColor(0xFFFFFFFF);

	if (!pItem || !pItem->m_pItem || !pDescPanel)
		return 2;
	if (pItem->m_pItem->sIndex == 4998 || pItem->m_pItem->sIndex == 4999)
		return 1;

	const auto vecCursorPos = g_pCursor->GetPos();
	float nPosX = ((float)g_pDevice->m_dwScreenWidth <= ((pDescPanel->m_nWidth / 2.0f) + vecCursorPos.x))
		? ((float)g_pDevice->m_dwScreenWidth - pDescPanel->m_nWidth)
		: (vecCursorPos.x - (pDescPanel->m_nWidth / 2.0f));
	float nPosY = ((float)((g_pDevice->m_dwScreenHeight >> 1) - 30) <= vecCursorPos.y)
		? ((vecCursorPos.y - pDescPanel->m_nHeight) - (10.0f * RenderDevice::m_fHeightRatio))
		: ((30.0f * RenderDevice::m_fHeightRatio) + vecCursorPos.y);
	pDescPanel->SetRealPos(nPosX, nPosY);
	pDescPanel->SetVisible(1);

	const unsigned int dwServerTime = g_pTimerManager->GetServerTime();
	if (SGridControl::m_pLastMouseOverItem == pItem
		&& SGridControl::m_sLastMouseOverIndex == pItem->m_pItem->sIndex
		&& !SGridControl::m_bNeedUpdate)
	{
		if (pItem->m_pItem->sIndex < 3324 || pItem->m_pItem->sIndex > 3326)
			return 1;
		if (pFScene->m_dwNightmareTime > dwServerTime - 1000)
			return 1;
	}

	if (pItem->m_pItem->sIndex >= 11500 && pItem->m_pItem->sIndex < 11600)
	{
		const int itemId = pItem->m_pItem->sIndex - 11500;
		pFScene->m_pDescNameText->SetText(
			(itemId >= 50) ? g_pMessageStringTable[434] : pFScene->m_MissionClass.m_stMissionHelp[itemId].Name,
			0);
		pFScene->m_pDescNameText->SetTextColor(0x0FFAAAAFF);
		pFScene->m_pParamText[0]->SetText((char*)"                                 ", 0);
		pFScene->m_pParamText[1]->SetText((char*)"                                 ", 0);
		if (pFScene->m_MissionClass.m_stMissionHelp[itemId].Color[0])
		{
			for (int k = 0; k < 9; ++k)
			{
				if (pFScene->m_MissionClass.m_stMissionHelp[itemId].Help[k][0] != '\0')
				{
					pFScene->m_pParamText[k]->SetTextColor(pFScene->m_MissionClass.m_stMissionHelp[itemId].Color[k]);
					pFScene->m_pParamText[k]->SetText(pFScene->m_MissionClass.m_stMissionHelp[itemId].Help[k], 0);
				}
				else
				{
					pFScene->m_pParamText[k]->SetText((char*)"                            ", 0);
				}
			}
		}
		SGridControl::m_pLastMouseOverItem = pItem;
		SGridControl::m_sLastMouseOverIndex = pItem->m_pItem->sIndex;
		return 1;
	}

	int16_t repIndices[10]{};
	for (int nn = 0; nn < 10; ++nn)
		repIndices[nn] = pFScene->m_stRepurcharse[nn].stItem.sIndex;

	TmTooltipOutputC out{};
	out.nightmare_time = pFScene->m_dwNightmareTime;
	out.last_nightmare_time = pFScene->m_dwLastNightmareTime;
	out.nightmare_hms[0] = pFScene->m_NightmareTime.wHour;
	out.nightmare_hms[1] = pFScene->m_NightmareTime.wMonth;
	out.nightmare_hms[2] = pFScene->m_NightmareTime.wSecond;

	const int origFace = SafeSelectedCharFace();
	const float hx = pFScene->m_pMyHuman ? pFScene->m_pMyHuman->m_vecPosition.x : 0.0f;
	const float hy = pFScene->m_pMyHuman ? pFScene->m_pMyHuman->m_vecPosition.y : 0.0f;
	const uint16_t myId = pFScene->m_pMyHuman ? static_cast<uint16_t>(pFScene->m_pMyHuman->m_dwID) : 0;

	const int ret = tmclient_evaluate_tooltip_raw(
		m_dwControlID,
		static_cast<int32_t>(m_eGridType),
		m_nTradeMoney,
		reinterpret_cast<const uint8_t*>(pItem->m_pItem),
		bPtInRect != 0,
		reinterpret_cast<const uint8_t*>(&g_pObjectManager->m_stMobData),
		origFace,
		g_pObjectManager->m_stMobData.SkillBonus,
		g_pObjectManager->m_nTax,
		pFScene->m_nIsMP,
		pFScene->m_bIsUndoShoplist != 0,
		pFScene->m_bEventCouponOpen == 1,
		repIndices,
		dwServerTime,
		g_nWeather,
		hx,
		hy,
		myId,
		g_pObjectManager->m_dwCharID,
		pFScene->GetWeaponDamage(),
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pSpell),
		reinterpret_cast<const uint8_t*>(g_pItemHelp),
		reinterpret_cast<const uint8_t*>(g_pItemMixHelp),
		reinterpret_cast<const uint8_t*>(g_pObjectManager->m_stCapsuleInfo),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		&out);

	if (pFScene->m_pDescNameText)
	{
		pFScene->m_pDescNameText->SetText(out.name_text, 0);
		pFScene->m_pDescNameText->SetTextColor(out.name_color);
	}
	for (int i = 0; i < 14; ++i)
	{
		if (pFScene->m_pParamText[i])
		{
			pFScene->m_pParamText[i]->SetText(out.param_texts[i], 0);
			pFScene->m_pParamText[i]->SetTextColor(out.param_colors[i]);
		}
	}
	pFScene->m_dwNightmareTime = out.nightmare_time;
	pFScene->m_dwLastNightmareTime = out.last_nightmare_time;
	if (out.out_pkt_len > 0)
		SendOneMessage(reinterpret_cast<char*>(out.out_pkt_bytes), out.out_pkt_len);

	SGridControl::m_pLastMouseOverItem = pItem;
	SGridControl::m_sLastMouseOverIndex = pItem->m_pItem->sIndex;
	SGridControl::m_bNeedUpdate = 0;
	return ret;
}

void SGridControl::UpdateCapsuleInfo(int nIndex)
{
	if (!SGridControl::m_bNeedUpdate || nIndex < 0 || nIndex > 11)
		return;
	auto* pFScene = CurrentFieldScene();
	if (!pFScene)
		return;

	const uint32_t cidx = g_pObjectManager->m_stCapsuleInfo[nIndex].CIndex;
	STRUCT_ITEM capItem{};
	capItem.sIndex = 3443;
	capItem.stEffect[0].cEffect = 59;
	capItem.stEffect[0].cValue = static_cast<char>((cidx >> 8) & 0xFF);
	capItem.stEffect[1].cValue = static_cast<char>(cidx & 0xFF);

	TmTooltipOutputC out{};
	tmclient_evaluate_tooltip_raw(
		m_dwControlID,
		static_cast<int32_t>(m_eGridType),
		m_nTradeMoney,
		reinterpret_cast<const uint8_t*>(&capItem),
		true,
		reinterpret_cast<const uint8_t*>(&g_pObjectManager->m_stMobData),
		0,
		0,
		0,
		0,
		false,
		false,
		nullptr,
		0,
		0,
		0.0f,
		0.0f,
		0,
		0,
		0,
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pSpell),
		reinterpret_cast<const uint8_t*>(g_pItemHelp),
		reinterpret_cast<const uint8_t*>(g_pItemMixHelp),
		reinterpret_cast<const uint8_t*>(g_pObjectManager->m_stCapsuleInfo),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		&out);

	if (pFScene->m_pDescNameText)
	{
		pFScene->m_pDescNameText->SetText(out.name_text, 0);
		pFScene->m_pDescNameText->SetTextColor(out.name_color);
	}
	for (int i = 0; i < 10; ++i)
	{
		if (pFScene->m_pParamText[i])
		{
			pFScene->m_pParamText[i]->SetText(out.param_texts[i], 0);
			pFScene->m_pParamText[i]->SetTextColor(out.param_colors[i]);
		}
	}
}
