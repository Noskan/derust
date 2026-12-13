#include "core/pch.h"
#include "common/Basedef.h"

#include <cstddef>

// Verificado em Win32, Linux x86_64 e wasm32-unknown-emscripten.
#if !defined(_WIN64)
static_assert(sizeof(MSG_STANDARD) == 12, "MSG_STANDARD deve ter 12 bytes em Win32.");
static_assert(sizeof(MSG_QolTeleport) == 16, "MSG_QolTeleport deve ter 16 bytes em Win32.");
static_assert(offsetof(MSG_QolTeleport, DestId) == 12, "MSG_QolTeleport::DestId deve ficar em +12.");
static_assert(sizeof(MSG_QolLootFilter) == 28, "MSG_QolLootFilter deve ter 28 bytes em Win32.");
static_assert(offsetof(MSG_QolLootFilter, Enabled) == 12, "MSG_QolLootFilter::Enabled deve ficar em +12.");
static_assert(offsetof(MSG_QolLootFilter, GradeMask) == 13, "MSG_QolLootFilter::GradeMask deve ficar em +13.");
static_assert(offsetof(MSG_QolLootFilter, QualityMask) == 14, "MSG_QolLootFilter::QualityMask deve ficar em +14.");
static_assert(offsetof(MSG_QolLootFilter, CategoryMask) == 16, "MSG_QolLootFilter::CategoryMask deve ficar em +16.");
static_assert(offsetof(MSG_QolLootFilter, SoldCount) == 20, "MSG_QolLootFilter::SoldCount deve ficar em +20.");
static_assert(offsetof(MSG_QolLootFilter, GoldEarned) == 24, "MSG_QolLootFilter::GoldEarned deve ficar em +24.");
static_assert(sizeof(STRUCT_ITEM) == 8, "STRUCT_ITEM deve ter 8 bytes em Win32.");
static_assert(sizeof(STRUCT_SCORE) == 48, "STRUCT_SCORE deve ter 48 bytes em Win32.");
static_assert(sizeof(STRUCT_MOB) == 1024, "STRUCT_MOB deve ter 1024 bytes em Win32.");

// O Mixlist.bin do WYD Global (os deslocamentos medidos no arquivo; tests/scenario/sw_combine.cpp).
static_assert(sizeof(STRUCT_RESULT_ITEMLIST) == 2664, "receita do Mixlist.bin do Global: 2664 bytes.");
static_assert(offsetof(STRUCT_RESULT_ITEMLIST, dNPCHead) == 4, "Mixlist: a cabeça do NPC fica em +4.");
static_assert(offsetof(STRUCT_RESULT_ITEMLIST, pxy) == 8, "Mixlist: a posição do NPC fica em +8.");
static_assert(offsetof(STRUCT_RESULT_ITEMLIST, stItemInfor) == 16, "Mixlist: o resultado fica em +16.");
static_assert(offsetof(STRUCT_RESULT_ITEMLIST, sMSG) == 34, "Mixlist: o tipo de mensagem fica em +34.");
static_assert(offsetof(STRUCT_RESULT_ITEMLIST, dNeedItemList) == 36, "Mixlist: os ingredientes ficam em +36.");
static_assert(offsetof(STRUCT_RESULT_ITEMLIST, dCost) == 100, "Mixlist: o custo fica em +100.");
static_assert(sizeof(STRUCT_NEED_ITEMLIST) == 64, "grade do Mixlist.bin do Global: 64 bytes.");
static_assert(offsetof(STRUCT_NEED_ITEMLIST, Textnum) == 4, "Mixlist: o texto da grade fica em +4.");
static_assert(offsetof(STRUCT_NEED_ITEMLIST, dVolume) == 8, "Mixlist: a quantidade da grade fica em +8.");
static_assert(offsetof(STRUCT_NEED_ITEMLIST, stGridItem) == 12, "Mixlist: o item da grade fica em +12.");
static_assert(offsetof(STRUCT_NEED_ITEMLIST, dListIndexArry) == 24, "Mixlist: as faixas de índice ficam em +24.");
static_assert(offsetof(STRUCT_NEED_ITEMLIST, stOption) == 48, "Mixlist: as condições ficam em +48.");
#endif
