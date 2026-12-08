#include "core/pch.h"
#include "common/Basedef.h"
#include "common/tmclient_common_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "common/ItemEffect.h"
#include <cstdlib>

/// @file BaseCombat.cpp
/// @brief Thin C++ wrappers delegating all 12 client combat, skill validation, mana,
///        damage, mob ability, and double-critical functions to Safe Rust `tmclient-common`.

static_assert(sizeof(STRUCT_MOB) == 1024, "STRUCT_MOB must be 1024 bytes for tmclient-ffi");
static_assert(sizeof(STRUCT_SPELL) == 96, "STRUCT_SPELL must be 96 bytes for tmclient-ffi");

namespace
{
inline const uint8_t* SpellBytes()
{
    return reinterpret_cast<const uint8_t*>(g_pSpell);
}

inline const uint8_t* ItemBytes()
{
    return reinterpret_cast<const uint8_t*>(g_pItemList);
}
} // namespace

int BASE_GetSpeed(STRUCT_SCORE* score)
{
    return tmclient_get_speed(reinterpret_cast<const uint8_t*>(score));
}

int IsSkill(int nSkillIndex)
{
    return tmclient_is_skill(nSkillIndex);
}

int GetSkillIndex(int nSkillIndex)
{
    return tmclient_get_skill_index(nSkillIndex);
}

int IsValidSkill(int nSkillIndex)
{
    const auto& learned = g_pObjectManager->m_stMobData.LearnedSkill;
    return tmclient_is_valid_skill(nSkillIndex, learned[0], learned[1]);
}

int IsValidClassSkill(int nSkillIndex)
{
    const auto& mob = g_pObjectManager->m_stMobData;
    return tmclient_is_valid_class_skill(nSkillIndex, mob.Class, mob.LearnedSkill[0]);
}

int BASE_GetManaSpent(int SkillNumber, int SaveMana, int Special)
{
    return tmclient_get_mana_spent(SpellBytes(), SkillNumber, SaveMana, Special);
}

int BASE_GetSkillDamage(int dam, int ac, int combat)
{
    return tmclient_get_skill_damage_pvp(dam, ac, combat, rand());
}

int BASE_GetSkillDamage(int skillnum, STRUCT_MOB* mob, int weather, int weapondamage, int OriginalFace)
{
    return tmclient_get_skill_damage_spell(
        SpellBytes(),
        skillnum,
        reinterpret_cast<const uint8_t*>(mob),
        weather,
        weapondamage,
        OriginalFace);
}

int BASE_GetMobAbility(STRUCT_MOB* mob, char Type)
{
    return tmclient_get_mob_ability(ItemBytes(), reinterpret_cast<const uint8_t*>(mob), static_cast<int8_t>(Type));
}

int BASE_GetMaxAbility(STRUCT_MOB* mob, char Type)
{
    return tmclient_get_max_ability(ItemBytes(), reinterpret_cast<const uint8_t*>(mob), static_cast<int8_t>(Type));
}

int BASE_GetDoubleCritical(STRUCT_MOB* mob, unsigned short* sProgress, unsigned short* cProgress, char* bDoubleCritical)
{
    return tmclient_get_double_critical(
        g_pHitRate,
        reinterpret_cast<const uint8_t*>(mob),
        sProgress,
        cProgress,
        reinterpret_cast<int8_t*>(bDoubleCritical));
}

int IsPassiveSkill(int nSkillIndex)
{
    return tmclient_is_passive_skill(SpellBytes(), nSkillIndex);
}
