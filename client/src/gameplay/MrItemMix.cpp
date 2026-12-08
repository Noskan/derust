#include "core/pch.h"
#include "ui/SControlContainer.h"
#include "ui/SControl.h"
#include "gameplay/MrItemMix.h"
#include "gameplay/tmclient_gameplay_ffi.h"
#include "scene/TMFieldScene.h"
#include "core/TMGlobal.h"
#include "ui/SGrid.h"
#include "common/ItemEffect.h"
#include "core/TMUtil.h"

#include <cstring>

namespace
{
	void PackInvSnapshot(
		SGridControl** GridInvList,
		uint8_t (&outItems)[60 * 8],
		uint8_t (&outPresent)[60],
		uint32_t (&outColors)[60])
	{
		std::memset(outItems, 0, sizeof(outItems));
		std::memset(outPresent, 0, sizeof(outPresent));
		std::memset(outColors, 0, sizeof(outColors));
		if (!GridInvList)
			return;

		for (int page = 0; page < 4; ++page)
		{
			auto* grid = GridInvList[page];
			if (!grid)
				break;
			for (int y = 0; y < 3; ++y)
			{
				for (int x = 0; x < 5; ++x)
				{
					const int flat = page * 15 + y * 5 + x;
					SGridControlItem* gItem = grid->GetItem(x, y);
					if (gItem && gItem->m_pItem)
					{
						std::memcpy(&outItems[flat * 8], gItem->m_pItem, sizeof(STRUCT_ITEM));
						outPresent[flat] = 1;
						outColors[flat] = gItem->m_GCObj.dwColor;
					}
				}
			}
		}
	}

	void ApplyInvColors(SGridControl** GridInvList, const uint32_t (&colors)[60])
	{
		if (!GridInvList)
			return;

		for (int page = 0; page < 4; ++page)
		{
			auto* grid = GridInvList[page];
			if (!grid)
				break;
			for (int y = 0; y < 3; ++y)
			{
				for (int x = 0; x < 5; ++x)
				{
					SGridControlItem* gItem = grid->GetItem(x, y);
					if (gItem)
						gItem->m_GCObj.dwColor = colors[page * 15 + y * 5 + x];
				}
			}
		}
	}

	void PackNeedRefer(const STRUCT_REFER (&src)[8], uint32_t (&dst)[24])
	{
		for (int i = 0; i < 8; ++i)
		{
			dst[i * 3 + 0] = src[i].dindex;
			dst[i * 3 + 1] = src[i].dHavevolume;
			dst[i * 3 + 2] = static_cast<uint32_t>(src[i].bItemListrefer);
		}
	}

	void UnpackNeedRefer(const uint32_t (&src)[24], STRUCT_REFER (&dst)[8])
	{
		for (int i = 0; i < 8; ++i)
		{
			dst[i].dindex = src[i * 3 + 0];
			dst[i].dHavevolume = src[i * 3 + 1];
			dst[i].bItemListrefer = static_cast<int>(src[i * 3 + 2]);
		}
	}
}

CItemMix::CItemMix()
{
	m_NPCHead = 0;
	m_dNPCX = 0;
	m_dNPCY = 0;
	m_dResultIndex = -1;
	std::memset(&m_dResultIndexList, 0, sizeof(m_dResultIndexList));
	std::memset(&m_dResultSlotRecipe, 0, sizeof(m_dResultSlotRecipe));
	std::memset(&m_dNeedRefer, 0, sizeof(m_dNeedRefer));
	std::memset(&stNeed_itemList, 0, sizeof(stNeed_itemList));
	std::memset(&stResult_itemList, 0, sizeof(stResult_itemList));
	m_pControlContainer = nullptr;
	m_pGridInvList = nullptr;
	m_pMixPanel = nullptr;
	std::memset(&m_pGridResultItem, 0, sizeof(m_pGridResultItem));
	std::memset(&m_pGridNeedItem, 0, sizeof(m_pGridNeedItem));
	m_dwID = 0;
	m_stCombineItem = {};
	for (int i = 0; i < 8; ++i)
		m_stCombineItem.CarryPos[i] = -1;
	m_pRustMix = tmclient_mix_create();
}

CItemMix::~CItemMix()
{
	tmclient_mix_destroy(m_pRustMix);
	m_pRustMix = nullptr;
}

int CItemMix::Read_RMixListFile(const char* /*filename*/)
{
	return 0;
}

int CItemMix::Read_NMixListFile(const char* /*filename*/)
{
	return 0;
}

void CItemMix::TakeItResource(SControlContainer* ControlContainer, unsigned short CharID)
{
	m_pControlContainer = ControlContainer;
	m_dwID = CharID;
	m_pMixPanel = m_pControlContainer
		? static_cast<SPanel*>(m_pControlContainer->FindControl(81921))
		: nullptr;

	if (m_pMixPanel)
	{
		m_pMixPanel->SetPos(RenderDevice::m_fWidthRatio * 160.0f, RenderDevice::m_fHeightRatio * 35.0f);
		m_pMixPanel->SetVisible(0);
	}

	for (int i = 0; i < 24; ++i)
	{
		m_pGridResultItem[i] = m_pControlContainer
			? static_cast<SGridControl*>(m_pControlContainer->FindControl(i + 81924))
			: nullptr;
		if (m_pGridResultItem[i])
			m_pGridResultItem[i]->m_eGridType = TMEGRIDTYPE::GRID_DEFAULT;
	}
	for (int i = 0; i < 8; ++i)
	{
		m_pGridNeedItem[i] = m_pControlContainer
			? static_cast<SGridControl*>(m_pControlContainer->FindControl(i + 81981))
			: nullptr;
		if (m_pGridNeedItem[i])
			m_pGridNeedItem[i]->m_eGridType = TMEGRIDTYPE::GRID_DEFAULT;
	}

	if (m_pControlContainer)
	{
		auto* Cost = static_cast<SText*>(m_pControlContainer->FindControl(81948));
		if (Cost)
			Cost->SetTextColor(0xFF000000);
	}

	std::memset(&m_stCombineItem, 0, sizeof(m_stCombineItem));
	for (int i = 0; i < 8; ++i)
		m_stCombineItem.CarryPos[i] = -1;
	m_stCombineItem.Header.ID = CharID;
	tmclient_mix_take_resource(m_pRustMix, CharID);
}

void CItemMix::ResultItemListSet(unsigned int Head, int X, int Y)
{
	m_NPCHead = Head;
	m_dNPCX = static_cast<unsigned int>(X);
	m_dNPCY = static_cast<unsigned int>(Y);

	ClearGridList();
	std::memset(m_dResultIndexList, 0, sizeof(m_dResultIndexList));
	std::memset(m_dResultSlotRecipe, 0, sizeof(m_dResultSlotRecipe));

	uint8_t slotItems[24 * 8]{};
	int32_t slotCount = 0;
	tmclient_mix_result_list_set(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		Head,
		X,
		Y,
		IsValidSkill(87) == 1 ? 1 : 0,
		m_dResultIndexList,
		m_dResultSlotRecipe,
		slotItems,
		&slotCount);

	for (int k = 0; k < slotCount && k < 24; ++k)
	{
		if (m_pGridResultItem[k])
		{
			auto* pstItem = new STRUCT_ITEM();
			std::memcpy(pstItem, &slotItems[k * 8], sizeof(STRUCT_ITEM));
			m_pGridResultItem[k]->m_eGridType = TMEGRIDTYPE::GRID_ITEMMIXRESULT;
			m_pGridResultItem[k]->AddItem(new SGridControlItem(0, pstItem, 0.0f, 0.0f), 0, 0);
		}
	}

	std::memset(&m_stCombineItem, 0, sizeof(m_stCombineItem));
	for (int i = 0; i < 8; ++i)
		m_stCombineItem.CarryPos[i] = -1;
}

void CItemMix::SelectResult(SGridControl* pGrid, int ItemIndex)
{
	for (int k = 0; k < 24; ++k)
	{
		if (m_pGridResultItem[k] == pGrid && m_dResultSlotRecipe[k])
		{
			Set_NeedItemRecipe(static_cast<int>(m_dResultSlotRecipe[k]));
			return;
		}
	}
	Set_NeedItemList(ItemIndex);
}

void CItemMix::Set_NeedItemList(int Index)
{
	const int32_t rec = tmclient_mix_find_recipe_by_item(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		m_NPCHead,
		static_cast<int32_t>(m_dNPCX),
		static_cast<int32_t>(m_dNPCY),
		Index);
	if (rec > 0)
		Set_NeedItemRecipe(rec);
	else
		ClearNeedGridList();
}

void CItemMix::Set_NeedItemRecipe(int i)
{
	ClearNeedGridList();
	if (i <= 0 || i >= MAX_MIX_RESULT)
		return;

	int16_t outResIdx = -1;
	uint32_t referRaw[24]{};
	uint8_t needItems[8 * 8]{};
	uint8_t needPresent[8]{};
	uint32_t submenuHead = 0;

	tmclient_mix_prepare_recipe(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		i,
		&outResIdx,
		referRaw,
		needItems,
		needPresent,
		&submenuHead);

	m_dResultIndex = outResIdx;
	UnpackNeedRefer(referRaw, m_dNeedRefer);

	if (submenuHead != 0)
	{
		auto* pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
		if (pFScene != nullptr)
		{
			const int wasHidden = (pFScene->m_ItemMixClass.m_pMixPanel && pFScene->m_ItemMixClass.m_pMixPanel->m_bVisible == 0) ? 1 : 0;
			pFScene->SetVisibleMixPanel(wasHidden);
			pFScene->m_ItemMixClass.ResultItemListSet(submenuHead, 0, 0);
			const int nowHidden = (pFScene->m_ItemMixClass.m_pMixPanel && pFScene->m_ItemMixClass.m_pMixPanel->m_bVisible == 0) ? 1 : 0;
			pFScene->SetVisibleMixPanel(nowHidden);
		}
		return;
	}

	for (int j = 0; j < 8; ++j)
	{
		if (needPresent[j] && m_pGridNeedItem[j])
		{
			auto* pstItem = new STRUCT_ITEM();
			std::memcpy(pstItem, &needItems[j * 8], sizeof(STRUCT_ITEM));
			m_pGridNeedItem[j]->AddItem(new SGridControlItem(0, pstItem, 0.0f, 0.0f), 0, 0);
			m_pGridNeedItem[j]->m_eGridType = TMEGRIDTYPE::GRID_ITEMMIXNEED;
		}
	}
}

void CItemMix::ClearGridList()
{
	ClearResultGridList();
	ClearNeedGridList();
	std::memset(m_dNeedRefer, 0, sizeof(m_dNeedRefer));
	for (int i = 0; i < 8; ++i)
		m_stCombineItem.CarryPos[i] = -1;
	tmclient_mix_clear_all(m_pRustMix);
}

void CItemMix::ClearResultGridList()
{
	m_dResultIndex = -1;
	for (int i = 0; i < 24; ++i)
	{
		SGridControlItem* pPickedItem = m_pGridResultItem[i] ? m_pGridResultItem[i]->PickupItem(0, 0) : nullptr;
		if (g_pCursor && g_pCursor->m_pAttachedItem && pPickedItem && g_pCursor->m_pAttachedItem == pPickedItem)
			g_pCursor->m_pAttachedItem = nullptr;
		delete pPickedItem;
	}
	if (m_pControlContainer)
	{
		for (int i = 0; i < 24; ++i)
		{
			m_pGridResultItem[i] = static_cast<SGridControl*>(m_pControlContainer->FindControl(i + G_ITEM_MIX_RESULT_1));
			if (m_pGridResultItem[i])
				m_pGridResultItem[i]->m_eGridType = TMEGRIDTYPE::GRID_DEFAULT;
		}
	}
}

void CItemMix::ClearNeedGridList()
{
	for (int i = 0; i < 8; ++i)
	{
		SGridControlItem* pPickedItem = m_pGridNeedItem[i] ? m_pGridNeedItem[i]->PickupItem(0, 0) : nullptr;
		if (g_pCursor && g_pCursor->m_pAttachedItem && pPickedItem && g_pCursor->m_pAttachedItem == pPickedItem)
			g_pCursor->m_pAttachedItem = nullptr;
		delete pPickedItem;
	}
	std::memset(m_dNeedRefer, 0, sizeof(m_dNeedRefer));
	if (!m_pControlContainer)
		return;

	for (int i = 0; i < 8; ++i)
	{
		m_pGridNeedItem[i] = static_cast<SGridControl*>(m_pControlContainer->FindControl(G_ITEM_MIX_NEED_1 + i));
		if (m_pGridNeedItem[i])
			m_pGridNeedItem[i]->m_eGridType = TMEGRIDTYPE::GRID_DEFAULT;

		auto* pName = static_cast<SText*>(m_pControlContainer->FindControl(T_ITEM_MIX_NAME_1 + i));
		auto* pVolume = static_cast<SText*>(m_pControlContainer->FindControl(T_ITEM_MIX_VOLUME_1 + i));
		if (pName)
			pName->SetText(const_cast<char*>(""), 0);
		if (pVolume)
			pVolume->SetText(const_cast<char*>(""), 0);
	}
	auto* pCost = static_cast<SText*>(m_pControlContainer->FindControl(T_ITEM_MIX_MONEY));
	if (pCost)
		pCost->SetText(const_cast<char*>(""), 0);
}

void CItemMix::InvClear(SGridControl** GridInvList)
{
	m_pGridInvList = GridInvList;
	std::memset(&m_stCombineItem, 0, sizeof(m_stCombineItem));
	for (int i = 0; i < 8; ++i)
		m_stCombineItem.CarryPos[i] = -1;

	if (!m_pGridInvList)
		return;
	for (int i = 0; i < 4; ++i)
	{
		auto* pGridInv = m_pGridInvList[i];
		if (!pGridInv)
			break;
		for (int nY = 0; nY < 3; ++nY)
		{
			for (int nX = 0; nX < 5; ++nX)
			{
				auto* pItem = pGridInv->GetItem(nX, nY);
				if (pItem)
					pItem->m_GCObj.dwColor = 0xFFFFFFFFu;
			}
		}
	}
}

void CItemMix::CheckInv(SGridControl** GridInvList)
{
	m_pGridInvList = GridInvList;
	InvClear(m_pGridInvList);

	uint32_t referRaw[24]{};
	PackNeedRefer(m_dNeedRefer, referRaw);

	uint8_t invItems[60 * 8]{};
	uint8_t invPresent[60]{};
	uint32_t invColors[60]{};
	PackInvSnapshot(m_pGridInvList, invItems, invPresent, invColors);

	tmclient_mix_check_inv(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		referRaw,
		m_dResultIndex,
		invItems,
		invPresent,
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		invColors,
		reinterpret_cast<uint8_t*>(&m_stCombineItem));

	UnpackNeedRefer(referRaw, m_dNeedRefer);
	ApplyInvColors(m_pGridInvList, invColors);
	SetTextList();
}

void CItemMix::SetTextList()
{
	if (!m_pControlContainer)
		return;

	uint32_t referRaw[24]{};
	PackNeedRefer(m_dNeedRefer, referRaw);

	uint8_t names[8][128]{};
	uint32_t nameColors[8]{};
	uint8_t vols[8][32]{};
	uint32_t volColors[8]{};
	uint8_t costBuf[32]{};
	uint8_t costComma = 1;

	tmclient_mix_format_texts(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		referRaw,
		m_dResultIndex,
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		&names[0][0],
		nameColors,
		&vols[0][0],
		volColors,
		costBuf,
		&costComma);

	auto* pCost = static_cast<SText*>(m_pControlContainer->FindControl(T_ITEM_MIX_MONEY));
	if (pCost)
	{
		pCost->m_cComma = static_cast<char>(costComma);
		pCost->SetText(reinterpret_cast<char*>(costBuf), 0);
	}

	for (int i = 0; i < 8; ++i)
	{
		auto* pName = static_cast<SText*>(m_pControlContainer->FindControl(T_ITEM_MIX_NAME_1 + i));
		auto* pVolume = static_cast<SText*>(m_pControlContainer->FindControl(T_ITEM_MIX_VOLUME_1 + i));
		if (pName)
		{
			pName->SetText(reinterpret_cast<char*>(names[i]), 0);
			pName->SetTextColor(nameColors[i]);
		}
		if (pVolume)
		{
			pVolume->SetText(reinterpret_cast<char*>(vols[i]), 0);
			pVolume->SetTextColor(volColors[i]);
		}
	}
}

void CItemMix::ClickInvItem(SGridControlItem* pItem, SGridControl** GridInvList, short Sourpage)
{
	if (m_dResultIndex == -1 || !pItem || !pItem->m_pItem)
		return;
	if (GridInvList)
		m_pGridInvList = GridInvList;
	if (!m_pGridInvList)
		return;

	uint32_t referRaw[24]{};
	PackNeedRefer(m_dNeedRefer, referRaw);

	uint8_t slotPresent[8]{};
	for (int i = 0; i < 8; ++i)
		slotPresent[i] = (m_pGridNeedItem[i] && m_pGridNeedItem[i]->m_pItemList[0] != nullptr) ? 1 : 0;

	uint8_t invItems[60 * 8]{};
	uint8_t invPresent[60]{};
	uint32_t invColors[60]{};
	PackInvSnapshot(m_pGridInvList, invItems, invPresent, invColors);

	int32_t boundSlot = -1;
	STRUCT_ITEM boundItem{};
	const int32_t matched = tmclient_mix_click_inv_item(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		referRaw,
		slotPresent,
		m_dResultIndex,
		invItems,
		invColors,
		invPresent,
		reinterpret_cast<uint8_t*>(&m_stCombineItem),
		Sourpage,
		pItem->m_nCellIndexY,
		pItem->m_nCellIndexX,
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		&boundSlot,
		reinterpret_cast<uint8_t*>(&boundItem));

	if (matched && boundSlot >= 0 && boundSlot < 8)
	{
		UnpackNeedRefer(referRaw, m_dNeedRefer);
		ApplyInvColors(m_pGridInvList, invColors);
		if (m_pGridNeedItem[boundSlot])
		{
			auto* newItem = new STRUCT_ITEM(boundItem);
			m_pGridNeedItem[boundSlot]->AddItem(new SGridControlItem(nullptr, newItem, 0.0f, 0.0f), 0, 0);
		}
		SetTextList();
	}
}

void CItemMix::DoCombine(SMessagePanel* MessagePanel, SGridControl** GridInvList, int Coin)
{
	uint32_t referRaw[24]{};
	PackNeedRefer(m_dNeedRefer, referRaw);

	uint8_t invItems[60 * 8]{};
	uint8_t invPresent[60]{};
	uint32_t invColors[60]{};
	PackInvSnapshot(GridInvList, invItems, invPresent, invColors);

	uint8_t errMsg[128]{};
	const int32_t ok = tmclient_mix_do_combine(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		referRaw,
		m_dResultIndex,
		m_NPCHead,
		m_dNPCX,
		m_dNPCY,
		invItems,
		invPresent,
		reinterpret_cast<uint8_t*>(&m_stCombineItem),
		Coin,
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		errMsg);

	if (ok)
	{
		SendOneMessage(reinterpret_cast<char*>(&m_stCombineItem), sizeof(m_stCombineItem));
	}
	else if (MessagePanel)
	{
		MessagePanel->SetMessage(reinterpret_cast<char*>(errMsg), 2000u);
		MessagePanel->SetVisible(1, 1);
	}
}

int CItemMix::IsSameItem(STRUCT_MYITEM* Item1, STRUCT_ITEM* Item2, short deep)
{
	return tmclient_mix_is_same_myitem(
		reinterpret_cast<const uint8_t*>(Item1),
		reinterpret_cast<const uint8_t*>(Item2),
		deep);
}

int CItemMix::IsSameItem(STRUCT_ITEM* Item1, STRUCT_ITEM* Item2, short deep)
{
	return tmclient_mix_is_same_item(
		reinterpret_cast<const uint8_t*>(Item1),
		reinterpret_cast<const uint8_t*>(Item2),
		deep);
}

int CItemMix::IsItemOption_Satisfaction(int index, STRUCT_ITEM* item)
{
	return tmclient_mix_is_item_option_satisfaction(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		index,
		reinterpret_cast<const uint8_t*>(item),
		reinterpret_cast<const uint8_t*>(g_pItemList));
}

void CItemMix::Read_MixListFile()
{
	BASE_ReadMixList();
}

void CItemMix::BASE_ReadMixList()
{
	if (!::BASE_ReadMixList(".\\Mixlist.bin", stResult_itemList, stNeed_itemList))
	{
		MessageBoxA(0, "Can't read Mixlist.bin (WYD Global format expected)", "ERROR", 0);
		return;
	}
	tmclient_mix_sync_tables(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList));
}

STRUCT_NEED_ITEMLIST& CItemMix::NeedAt(int index)
{
	static STRUCT_NEED_ITEMLIST s_empty;
	if (index < 0 || index >= MAX_MIX_NEED)
	{
		s_empty = {};
		return s_empty;
	}
	return stNeed_itemList[index];
}

void CItemMix::BASE_WriteMixItemList()
{
	FILE* fp = nullptr;
	fopen_s(&fp, ".\\Mixlist.bin", "wb");
	if (fp == nullptr)
	{
		MessageBoxA(0, "Can't generate Mixlist.bin file", "ERROR", 0);
		return;
	}
	fwrite(stResult_itemList, sizeof(stResult_itemList), 1, fp);
	fwrite(stNeed_itemList, sizeof(stNeed_itemList), 1, fp);
	fclose(fp);
}

int CItemMix::MYGetItemSanc(STRUCT_MYITEM* item)
{
	return tmclient_mix_my_get_item_sanc(reinterpret_cast<const uint8_t*>(item));
}

int CItemMix::HardCode(SMessagePanel* MessagePanel, SGridControl** GridInvList)
{
	const int coin = (m_dResultIndex >= 0 && m_dResultIndex < MAX_MIX_RESULT)
		? static_cast<int>(stResult_itemList[m_dResultIndex].dCost)
		: 0;
	uint32_t referRaw[24]{};
	PackNeedRefer(m_dNeedRefer, referRaw);

	uint8_t invItems[60 * 8]{};
	uint8_t invPresent[60]{};
	uint32_t invColors[60]{};
	PackInvSnapshot(GridInvList, invItems, invPresent, invColors);

	MSG_CombineItem copyPkt = m_stCombineItem;
	uint8_t errMsg[128]{};
	const int32_t ok = tmclient_mix_do_combine(
		m_pRustMix,
		reinterpret_cast<const uint8_t*>(stResult_itemList),
		reinterpret_cast<const uint8_t*>(stNeed_itemList),
		referRaw,
		m_dResultIndex,
		m_NPCHead,
		m_dNPCX,
		m_dNPCY,
		invItems,
		invPresent,
		reinterpret_cast<uint8_t*>(&copyPkt),
		coin,
		reinterpret_cast<const uint8_t*>(g_pItemList),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable),
		errMsg);

	if (!ok && MessagePanel)
	{
		MessagePanel->SetMessage(reinterpret_cast<char*>(errMsg), 2000u);
		MessagePanel->SetVisible(1, 1);
	}
	return ok;
}
