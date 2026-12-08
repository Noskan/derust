#include "core/pch.h"
#include "core/TMUtil.h"
#include "ui/SControlContainer.h"
#include "ui/SControl.h"
#include "gameplay/Mission.h"
#include "scene/tmclient_session_panels_ffi.h"
#include "core/TMGlobal.h"
#include "ui/SGrid.h"

#include <cstring>

static_assert(sizeof(MSG_Mission) == 88, "MSG_Mission must match Rust 88-byte wire packet");
static_assert(sizeof(STRUCT_MISSIONITEM) == sizeof(TmW11MissionVolumeSlot), "STRUCT_MISSIONITEM C ABI mismatch");

CMission::CMission()
{
    m_pControlContainer = nullptr;
    m_pGridInvList = nullptr;
    m_pMissionPanel = nullptr;
    std::memset(m_pGridResultItem, 0, sizeof(m_pGridResultItem));
    std::memset(m_pGridNeedItem, 0, sizeof(m_pGridNeedItem));
    std::memset(m_stMissionHelp, 0, sizeof(m_stMissionHelp));
    m_dwID = 0;
    std::memset(&m_stCombineItem, 0, sizeof(m_stCombineItem));
    for (int i = 0; i < 8; ++i)
        m_stCombineItem.CarryPos[i] = -1;
    m_sMissionIndex = -1;
    std::memset(m_dVolume, 0, sizeof(m_dVolume));
}

CMission::~CMission()
{
}

void CMission::ResultItemListSet()
{
}

void CMission::Set_NeedItemList(int Index)
{
    if (Index >= -1 && Index < 100)
        m_sMissionIndex = static_cast<short>(Index);
}

void CMission::ResultItemHelpSet()
{
}

void CMission::TakeItResource(SControlContainer* ControlContainer, unsigned short CharID)
{
    m_pControlContainer = ControlContainer;
    m_dwID = CharID;

    TmW11MissionResourceInit initCfg{};
    tmclient_w11_init_mission_resource(
        CharID,
        RenderDevice::m_fWidthRatio,
        RenderDevice::m_fHeightRatio,
        MSG_CombineItemTiny_Opcode,
        &initCfg,
        reinterpret_cast<uint8_t*>(&m_stCombineItem),
        sizeof(m_stCombineItem));

    if (!m_pControlContainer)
    {
        m_pMissionPanel = nullptr;
        return;
    }

    m_pMissionPanel = static_cast<SPanel*>(m_pControlContainer->FindControl(86017));
    if (m_pMissionPanel != nullptr)
    {
        m_pMissionPanel->SetPos(initCfg.panel_pos_x, initCfg.panel_pos_y);
        m_pMissionPanel->SetVisible(0);
    }

    for (int i = 0; i < 24; ++i)
    {
        m_pGridResultItem[i] = static_cast<SGridControl*>(m_pControlContainer->FindControl(i + 86020));
        if (m_pGridResultItem[i] != nullptr)
            m_pGridResultItem[i]->m_eGridType = TMEGRIDTYPE::GRID_DEFAULT;
    }
    for (int i = 0; i < 8; ++i)
    {
        m_pGridNeedItem[i] = static_cast<SGridControl*>(m_pControlContainer->FindControl(i + 86077));
        if (m_pGridNeedItem[i] != nullptr)
            m_pGridNeedItem[i]->m_eGridType = TMEGRIDTYPE::GRID_DEFAULT;
    }

    SText* Cost = static_cast<SText*>(m_pControlContainer->FindControl(81948));
    if (Cost != nullptr)
        Cost->SetTextColor(initCfg.cost_text_color);
}

void CMission::InvClear(SGridControl** GridInvList)
{
    m_pGridInvList = GridInvList;
}

void CMission::CheckInv(SGridControl** GridInvList)
{
    m_pGridInvList = GridInvList;
}

void CMission::ClickInvItem(SGridControlItem* pItem, SGridControl** GridInvList, short Sourpage)
{
    m_pGridInvList = GridInvList;
}

void CMission::ClearGridList()
{
    ClearResultGridList();
    ClearNeedGridList();
    for (int i = 0; i < 8; ++i)
        m_stCombineItem.CarryPos[i] = -1;
}

void CMission::ClearResultGridList()
{
    for (int i = 0; i < 24; ++i)
    {
        SGridControlItem* pPicked = m_pGridResultItem[i] ? m_pGridResultItem[i]->PickupItem(0, 0) : nullptr;
        if (g_pCursor && g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pPicked)
            g_pCursor->m_pAttachedItem = nullptr;
        SAFE_DELETE(pPicked);
    }
}

void CMission::ClearNeedGridList()
{
    for (int i = 0; i < 8; ++i)
    {
        SGridControlItem* pPicked = m_pGridNeedItem[i] ? m_pGridNeedItem[i]->PickupItem(0, 0) : nullptr;
        if (g_pCursor && g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pPicked)
            g_pCursor->m_pAttachedItem = nullptr;
        SAFE_DELETE(pPicked);
    }
    std::memset(m_dVolume, 0, sizeof(m_dVolume));
}

void CMission::SetTextList()
{
}

void CMission::DoCombine(SMessagePanel* MessagePanel, SGridControl** GridInvList, int Class, int Lev, int Coin)
{
    m_pGridInvList = GridInvList;
    const int32_t params[6] = { Class, 0, Lev, 0, Coin, 0 };
    MSG_Mission validated{};
    const int32_t rc = tmclient_w11_validate_mission_combine(
        m_dwID,
        MSG_CombineItemTiny_Opcode,
        static_cast<int32_t>(m_sMissionIndex),
        params,
        reinterpret_cast<const uint8_t*>(&m_stCombineItem.Item[0]),
        reinterpret_cast<const int8_t*>(&m_stCombineItem.CarryPos[0]),
        reinterpret_cast<const TmW11MissionVolumeSlot*>(&m_dVolume[0]),
        reinterpret_cast<uint8_t*>(&validated),
        sizeof(validated));

    if (rc == 1)
    {
        m_stCombineItem = validated;
        SendOneMessage(reinterpret_cast<char*>(&m_stCombineItem), sizeof(m_stCombineItem));
    }
    else if (MessagePanel != nullptr)
    {
        MessagePanel->SetMessage(g_pMessageStringTable[274], 2000);
        MessagePanel->SetVisible(1, 1);
    }
}
