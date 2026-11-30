/// @file sw_shops.cpp
/// @brief Varredura das lojas (docs/TESTES.md, T3): cada NPC com loja (Merchant 1) manda a lista
///        que bate com o inventário dele, e cada item da lista é comprado com dinheiro de sobra, pelo
///        preço do ItemList mais o imposto da cidade. Item de preço 0 sai de graça: são as armas do
///        Galford no Campo de Treino e os itens de quest da Aki e da Ruti, com preço 0 também no
///        ItemList do cliente.
///
/// Casos: `<NPC>.<gerador>` (a lista) e `<NPC>.<gerador>/<item>` (a compra).
#include "Scenario.h"
#include "common/ItemEffect.h"

using namespace sc;

namespace
{

/// Itens que a compra recusa de propósito: os de guilda pedem guilda (ou o contador de medalhas), os
/// de doação pedem a doação.
bool NeedsSomethingElse(const STRUCT_ITEM& item)
{
	const int i = item.sIndex;
	if (i == 508 || i == 509 || i == 446 || (i >= 526 && i <= 531))
		return true;
	STRUCT_ITEM copy = item;
	return BASE_GetItemAbility(&copy, EF_DONATE) > 0;
}

}  // namespace

SWEEP(shops)
{
	Char c;
	c.coin = 2000000000;
	c.emptyCarry = true;
	Player& p = Login(c);
	int shops = 0;
	for (int npc = MAX_USER; npc < MAX_MOB; npc++)
	{
		if (pMob[npc].Mode == MOB_EMPTY || pMob[npc].MOB.Merchant != 1)
			continue;
		const std::string key = MobKey(npc);
		shops++;
		CaseRan();
		if (!p.TryTeleport(pMob[npc].TargetX + 1, pMob[npc].TargetY + 1))
		{
			CaseFail(key, "%s em %d,%d: sem casa livre em volta para chegar", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY);
			continue;
		}
		p.Clear();
		p.OpenShop(npc);
		const Packet* list = p.Last(_MSG_ShopList);
		if (!list)
		{
			CaseFail(key, "%s em %d,%d não mandou a lista da loja", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY);
			continue;
		}
		const MSG_ShopList sl = list->As<MSG_ShopList>();
		int listed = 0;
		for (int i = 0; i < MAX_SHOPLIST; i++)
		{
			// A vaga i da lista é o Carry[(i % 9) + (i / 9) * 27] do NPC (SendShopList).
			const int pos = (i % 9) + (i / 9) * MAX_SHOPLIST;
			const STRUCT_ITEM sold = pMob[npc].MOB.Carry[pos];
			CASE_CHECK(key, sl.List[i].sIndex == sold.sIndex, "%s: a vaga %d da lista tem o item %d, o inventário o %d", pMob[npc].MOB.MobName, i,
				sl.List[i].sIndex, sold.sIndex);
			if (sold.sIndex <= 0 || sold.sIndex >= MAX_ITEMLIST)
				continue;
			listed++;
			const std::string item = key + "/" + std::to_string(sold.sIndex);
			const char* name = g_pItemList[sold.sIndex].Name;
			CaseRan();
			if (NeedsSomethingElse(sold))
				continue;

			p.MOB().Carry[0] = STRUCT_ITEM{};
			p.MOB().Coin = 2000000000;
			const int before = p.MOB().Coin;
			const int price = g_pItemList[sold.sIndex].nPrice;
			p.Clear();
			p.Buy(npc, pos, 0);
			if (pMob[npc].Mode == MOB_EMPTY)
				break;	// mercador temporário que some depois da venda
			if (p.MOB().Carry[0].sIndex != sold.sIndex)
			{
				const char* why = p.Texts().empty() ? "sem mensagem" : p.Texts().back().c_str();
				CaseFail(item, "%s não vendeu %s (preço %d): %s", pMob[npc].MOB.MobName, name, price, why);
				continue;
			}
			const int paid = before - p.MOB().Coin;
			CASE_CHECK(item, paid >= price && paid <= price + price * 30 / 100 + 1, "%s vendeu %s por %d (preço %d, imposto até 30%%)",
				pMob[npc].MOB.MobName, name, paid, price);
		}
		CASE_CHECK(key, listed > 0, "%s em %d,%d tem loja vazia", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY);
	}
	REQUIRE_MSG(shops > 0, "nenhuma loja no mundo");
	Note("%d lojas", shops);
}
