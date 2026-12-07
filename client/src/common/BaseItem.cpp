#include "core/pch.h"
#include "common/Basedef.h"
#include "common/tmclient_common_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "common/ItemEffect.h"

/// @file BaseItem.cpp
/// @brief Thin C++ wrappers delegating all 30 item refinement, ability, tooltip color,
///        grid, trade, and equipment functions to `#![forbid(unsafe_code)]` `tmclient-common`
///        via `services/tmclient-ffi`.

static_assert(sizeof(STRUCT_ITEM) == 8, "STRUCT_ITEM must be 8 bytes for tmclient-ffi");
static_assert(sizeof(STRUCT_ITEMLIST) == 140, "STRUCT_ITEMLIST must be 140 bytes for tmclient-ffi");
static_assert(sizeof(STRUCT_SCORE) == 48, "STRUCT_SCORE must be 48 bytes for tmclient-ffi");
static_assert(sizeof(STRUCT_REQ) == 6, "STRUCT_REQ must be 6 bytes for tmclient-ffi");

namespace
{
inline const uint8_t* ItemListBytes()
{
    return reinterpret_cast<const uint8_t*>(g_pItemList);
}
} // namespace

int BASE_GetItemSanc(STRUCT_ITEM* item)
{
    return tmclient_get_item_sanc(reinterpret_cast<const uint8_t*>(item));
}

int BASE_GetItemAbility(STRUCT_ITEM* item, char Type)
{
    return tmclient_get_item_ability(ItemListBytes(), reinterpret_cast<const uint8_t*>(item), static_cast<int8_t>(Type));
}

int BASE_GetSubGuild(int item)
{
    return tmclient_get_sub_guild(item);
}

unsigned int BASE_GetItemTenColor(STRUCT_ITEM* pItem)
{
    return tmclient_get_item_ten_color(reinterpret_cast<const uint8_t*>(pItem));
}

int BASE_GetItemColorEffect(STRUCT_ITEM* item)
{
    return tmclient_get_item_color_effect(reinterpret_cast<const uint8_t*>(item));
}

int BASE_GetStaticItemAbility(STRUCT_ITEM* item, char Type)
{
    return tmclient_get_static_item_ability(ItemListBytes(), reinterpret_cast<const uint8_t*>(item), static_cast<int8_t>(Type));
}

int BASE_GetItemAmount(STRUCT_ITEM* item)
{
    return tmclient_get_item_amount(reinterpret_cast<const uint8_t*>(item));
}

int BASE_CanCarry(STRUCT_ITEM* Carry, int pos)
{
    return tmclient_can_carry(reinterpret_cast<const uint8_t*>(Carry), pos);
}

int BASE_CanTrade(STRUCT_ITEM* Dest, STRUCT_ITEM* Carry, char* MyTrade, STRUCT_ITEM* OpponentTrade)
{
    return tmclient_can_trade(
        ItemListBytes(),
        reinterpret_cast<uint8_t*>(Dest),
        reinterpret_cast<const uint8_t*>(Carry),
        reinterpret_cast<const int8_t*>(MyTrade),
        reinterpret_cast<const uint8_t*>(OpponentTrade));
}

void BASE_ClearItem(STRUCT_ITEM* item)
{
    tmclient_clear_item(reinterpret_cast<uint8_t*>(item));
}

void BASE_SortTradeItem(STRUCT_ITEM* Item, int Type)
{
    tmclient_sort_trade_item(ItemListBytes(), reinterpret_cast<uint8_t*>(Item), Type);
}

int BASE_CanCargo(STRUCT_ITEM* item, STRUCT_ITEM* cargo, int DestX, int DestY)
{
    return tmclient_can_cargo(
        ItemListBytes(),
        reinterpret_cast<const uint8_t*>(item),
        reinterpret_cast<const uint8_t*>(cargo),
        DestX,
        DestY);
}

int BASE_CanEquip(STRUCT_ITEM* item, STRUCT_SCORE* score, int Pos, int Class, STRUCT_ITEM* pBaseEquip, int OriginalFace, bool hasSoulLimitSkill)
{
    return tmclient_can_equip(
        ItemListBytes(),
        reinterpret_cast<const uint8_t*>(item),
        reinterpret_cast<const uint8_t*>(score),
        Pos,
        Class,
        reinterpret_cast<const uint8_t*>(pBaseEquip),
        OriginalFace,
        hasSoulLimitSkill);
}

unsigned int BASE_GetItemColor(STRUCT_ITEM* item)
{
    return tmclient_get_item_color(ItemListBytes(), reinterpret_cast<const uint8_t*>(item));
}

int BASE_GetColorCount(unsigned int dwColor)
{
    return tmclient_get_color_count(dwColor);
}

int BASE_CanEquip_RecvRes(STRUCT_REQ* req, STRUCT_ITEM* item, STRUCT_SCORE* score, int Pos, int Class, STRUCT_ITEM* pBaseEquip, int OriginalFace)
{
    return tmclient_can_equip_recv_res(
        ItemListBytes(),
        reinterpret_cast<uint8_t*>(req),
        reinterpret_cast<const uint8_t*>(item),
        reinterpret_cast<const uint8_t*>(score),
        Pos,
        Class,
        reinterpret_cast<const uint8_t*>(pBaseEquip),
        OriginalFace);
}

int BASE_GetBonusItemAbilityNosanc(STRUCT_ITEM* item, char Type)
{
    return tmclient_get_bonus_item_ability_nosanc(reinterpret_cast<const uint8_t*>(item), static_cast<int8_t>(Type));
}

int BASE_GetBonusItemAbility(STRUCT_ITEM* item, char Type)
{
    return tmclient_get_bonus_item_ability(ItemListBytes(), reinterpret_cast<const uint8_t*>(item), static_cast<int8_t>(Type));
}

int BASE_GetItemAbilityNosanc(STRUCT_ITEM* item, char type)
{
    return tmclient_get_item_ability_nosanc(ItemListBytes(), reinterpret_cast<const uint8_t*>(item), static_cast<int8_t>(type));
}

unsigned int BASE_GetOptionColor(int nPos, unsigned int dwParam, int nValue)
{
    return tmclient_get_option_color(nPos, dwParam, nValue);
}

void BASE_SetItemAmount(STRUCT_ITEM* item, int amount)
{
    tmclient_set_item_amount(reinterpret_cast<uint8_t*>(item), amount);
}

int BASE_IsQuestStackItem(short sIndex)
{
    return tmclient_is_quest_stack_item(sIndex);
}

int BASE_GetMeshIndex(short sIndex)
{
    return tmclient_get_mesh_index(ItemListBytes(), sIndex);
}

bool BASE_CanRefine(STRUCT_ITEM* item)
{
    return tmclient_can_refine(reinterpret_cast<const uint8_t*>(item));
}

bool BASE_HasSancAdd(const STRUCT_BONUSEFFECT& effect)
{
    return tmclient_has_sanc_add(effect.cEffect, effect.cValue);
}

int BASE_GetSancEffValue(const STRUCT_ITEM& item)
{
    return tmclient_get_sanc_eff_value(reinterpret_cast<const uint8_t*>(&item));
}

int BASE_GetItemSancSuccess(STRUCT_ITEM* item)
{
    return tmclient_get_item_sanc_success(reinterpret_cast<const uint8_t*>(item));
}

int BASE_GetEffectValue(STRUCT_ITEM* item, int effect)
{
    return tmclient_get_effect_value(reinterpret_cast<const uint8_t*>(item), effect);
}

void BASE_ChangeOrAddEffectValue(STRUCT_ITEM* item, int effect, int value)
{
    tmclient_change_or_add_effect_value(reinterpret_cast<uint8_t*>(item), effect, value);
}

void BASE_RemoveEffect(STRUCT_ITEM* item, int effect)
{
    tmclient_remove_effect(reinterpret_cast<uint8_t*>(item), effect);
}
