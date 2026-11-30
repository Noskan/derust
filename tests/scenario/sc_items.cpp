/// @file sc_items.cpp
/// @brief Cenários de itens: drop de monstro, loja, uso de item.
#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"

using namespace sc;

/// O drop de monstro: o Carry[11] de um monstro cai sempre (droprate 1 em MobKilled_Drops.cpp)
/// quando é um item que pode cair, e vai para o inventário de quem abateu (o drop no chão está
/// desligado: PutItem). Nos dados de hoje só os Liches de quest (nível 399 e acima) têm o Carry[11];
/// o cenário usa o de menor nível e tira o dano, o HP e o divisor de dano (Equip[13]) dele,
/// porque o assunto é o drop.
SCENARIO(items_monster_drop_carry11)
{
	int target = 0, best = 1 << 30;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		const STRUCT_ITEM& it = pMob[i].MOB.Carry[11];
		const int level = pMob[i].MOB.CurrentScore.Level;
		if (pMob[i].Mode != MOB_EMPTY && pMob[i].MOB.Merchant == 0 && pMob[i].MOB.CurrentScore.Hp > 0
			&& it.sIndex > 390 && it.sIndex < MAX_ITEMLIST && it.sIndex != 454 && pMob[i].GenerateIndex > 0 && level < best)
		{
			target = i;
			best = level;
		}
	}
	REQUIRE_MSG(target, "nenhum monstro no mundo com Carry[11] que pode cair");
	const int item = pMob[target].MOB.Carry[11].sIndex;
	Note("%s: Equip[13] %d (o item que divide o dano: 786, 1936, 1937)", pMob[target].MOB.MobName, pMob[target].MOB.Equip[13].sIndex);
	pMob[target].MOB.Equip[13] = STRUCT_ITEM{};
	pMob[target].MOB.CurrentScore.Hp = 1;
	pMob[target].MOB.CurrentScore.Damage = 0;
	pMob[target].MOB.CurrentScore.Int = 0;
	pMob[target].MOB.Magic = 0;

	Char c;
	c.level = 350;
	c.emptyCarry = true;
	Player& p = Login(c);
	p.MOB().CurrentScore.Hp = p.MOB().CurrentScore.MaxHp;
	p.Teleport(pMob[target].TargetX + 1, pMob[target].TargetY);
	REQUIRE_MSG(p.Kill(target), "%s (%d) não morreu (hp %d; jogador hp %d)", pMob[target].MOB.MobName, target,
		pMob[target].MOB.CurrentScore.Hp, p.MOB().CurrentScore.Hp);
	const int slot = p.FindCarry(item);
	CHECK_MSG(slot >= 0, "%s não deixou %s (%d) no inventário", pMob[target].MOB.MobName, g_pItemList[item].Name, item);
	CHECK(p.Got(_MSG_SendItem));
	bool dayLog = false;
	for (const Packet& r : DBRequests())
		dayLog = dayLog || (r.Type() == _MSG_DBItemDayLog && r.As<MSG_STANDARDPARM>().Parm == item);
	CHECK_MSG(dayLog, "o drop não foi para o DayLog do DBSrv");
	Note("%s (nível %d) deixou %s", pMob[target].MOB.MobName, best, g_pItemList[item].Name);
}

namespace
{

/// A loja (Merchant 1) mais perto de (x, y) com algum item à venda.
int NearestShop(int x, int y)
{
	int best = 0, bestDist = 1 << 30;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		if (pMob[i].Mode == MOB_EMPTY || pMob[i].MOB.Merchant != 1)
			continue;
		bool hasItem = false;
		for (int s = 0; s < MAX_CARRY; s++)
			hasItem = hasItem || pMob[i].MOB.Carry[s].sIndex > 0;
		const int d = std::abs(pMob[i].TargetX - x) + std::abs(pMob[i].TargetY - y);
		if (hasItem && d < bestDist)
		{
			best = i;
			bestDist = d;
		}
	}
	return best;
}

}  // namespace

/// Compra na loja mais perto do nascimento: a lista da loja (_MSG_ShopList) mostra o inventário do
/// NPC, e a compra cobra o preço do ItemList com o imposto da cidade e põe o item na vaga pedida.
SCENARIO(items_shop_list_and_buy)
{
	Char c;
	c.coin = 2000000000;
	c.emptyCarry = true;
	Player& p = Login(c);
	const int npc = NearestShop(p.X(), p.Y());
	REQUIRE_MSG(npc, "nenhuma loja no mundo");
	p.Teleport(pMob[npc].TargetX + 1, pMob[npc].TargetY + 1);
	p.Clear();
	p.OpenShop(npc);
	const Packet* list = p.Last(_MSG_ShopList);
	REQUIRE_MSG(list, "a loja %s não mandou a lista", pMob[npc].MOB.MobName);
	const MSG_ShopList sl = list->As<MSG_ShopList>();
	// A vaga i da lista é o Carry[(i % 9) + (i / 9) * 27] do NPC (SendShopList).
	int shopSlot = -1, npcPos = -1;
	for (int i = 0; i < MAX_SHOPLIST && shopSlot < 0; i++)
	{
		const int pos = (i % 9) + (i / 9) * MAX_SHOPLIST;
		CHECK_EQ(sl.List[i].sIndex, pMob[npc].MOB.Carry[pos].sIndex);
		if (sl.List[i].sIndex > 0 && g_pItemList[sl.List[i].sIndex].nPrice > 0)
		{
			shopSlot = i;
			npcPos = pos;
		}
	}
	REQUIRE_MSG(shopSlot >= 0, "a loja %s não vende nada com preço", pMob[npc].MOB.MobName);
	const int item = sl.List[shopSlot].sIndex;
	const int coinBefore = p.MOB().Coin;
	const int price = g_pItemList[item].nPrice;

	p.Buy(npc, npcPos, 0);
	CHECK_EQ(p.MOB().Carry[0].sIndex, item);
	const int paid = coinBefore - p.MOB().Coin;
	CHECK_MSG(paid >= price && paid <= price + price * 30 / 100 + 1, "pagou %d por %s (preço %d, imposto até 30%%)", paid, g_pItemList[item].Name, price);
	CHECK(p.Got(_MSG_SendItem));
	Note("%s vendeu %s por %d (preço %d)", pMob[npc].MOB.MobName, g_pItemList[item].Name, paid, price);

	// Sem dinheiro: recusada, com o aviso.
	p.MOB().Coin = 0;
	p.Clear();
	p.Buy(npc, npcPos, 1);
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
	CHECK(p.SawMessage(_NN_Not_Enough_Money));
}

/// Uma poção do BaseMob (a pilha de 5 Healing_Potion(S) em Carry[1]): usar cura e gasta uma.
SCENARIO(items_use_potion_heals)
{
	Player& p = Login();
	REQUIRE_MSG(p.MOB().Carry[1].sIndex == 400, "o BaseMob TK não tem a poção 400 em Carry[1]");
	const int amount = BASE_GetItemAmount(&p.MOB().Carry[1]);
	p.MOB().CurrentScore.Hp = 1;
	p.User().ReqHp = 1;
	Step(2000);
	p.UseItem(1);
	CHECK(p.MOB().CurrentScore.Hp > 1 || p.User().ReqHp > 1);
	if (amount > 1)
		CHECK_EQ(BASE_GetItemAmount(&p.MOB().Carry[1]), amount - 1);
	else
		CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
}

namespace
{

/// O primeiro item do ItemList com EF_VOLATILE igual a `vol` (o tipo de uso no _MSG_UseItem).
int ItemWithVolatile(int vol)
{
	for (int i = 1; i < MAX_ITEMLIST; i++)
		for (const STRUCT_STATICEFFECT& e : g_pItemList[i].stEffect)
			if (e.sEffect == EF_VOLATILE && e.sValue == vol)
				return i;
	return 0;
}

int CountDB(short type)
{
	int n = 0;
	for (const Packet& r : DBRequests())
		n += r.Type() == type;
	return n;
}

}  // namespace

/// O baú guarda e devolve dinheiro (pUser.Coin), com as recusas de valor acima do que se tem.
SCENARIO(items_cargo_deposit_withdraw)
{
	Char c;
	c.coin = 1000;
	Player& p = Login(c);
	p.SendParm(_MSG_Deposit, 400);
	CHECK_EQ(p.MOB().Coin, 600);
	CHECK_EQ(p.User().Coin, 400);
	CHECK(p.Got(_MSG_UpdateCargoCoin, [](const Packet& m) { return m.As<MSG_STANDARDPARM>().Parm == 400; }));

	p.Clear();
	p.SendParm(_MSG_Deposit, 601);
	CHECK(p.SawMessage(_NN_Cant_Deposit_That_Much));
	CHECK_EQ(p.MOB().Coin, 600);

	p.SendParm(_MSG_Withdraw, 150);
	CHECK_EQ(p.MOB().Coin, 750);
	CHECK_EQ(p.User().Coin, 250);
	p.Clear();
	p.SendParm(_MSG_Withdraw, 251);
	CHECK(p.SawMessage(_NN_Cant_Withdraw_That_Much));
	CHECK_EQ(p.User().Coin, 250);

	// O baú volta da base no relogin (o Coin da conta no _MSG_SavingQuit).
	Player& q = Relogin(p);
	CHECK_EQ(q.User().Coin, 250);
	CHECK_EQ(q.MOB().Coin, 750);
}

/// Apagar um item do inventário: some, sem resposta.
SCENARIO(items_delete_item)
{
	Player& p = Login();
	REQUIRE(p.MOB().Carry[1].sIndex > 0);
	MSG_DeleteItem m{};
	m.Type = _MSG_DeleteItem;
	m.Slot = 1;
	m.sIndex = p.MOB().Carry[1].sIndex;
	p.Clear();
	p.Send(m);
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
	CHECK_EQ(p.User().Mode, USER_PLAY);
}

/// Jogar no chão está desligado (gameconfig, isDropItem 0): o aviso, e o item fica.
/// O uso que o servidor recusa sem mexer no item devolve a vaga ao cliente, que já tinha tirado uma
/// unidade por conta própria (achado da varredura de itens, sw_items.cpp).
SCENARIO(items_use_refused_resends_slot)
{
	const int shovel = ItemByName("Shovel");
	REQUIRE_MSG(shovel > 0, "sem a Shovel no ItemList");
	Char c;
	c.emptyCarry = true;
	c.carry.push_back({ 0, Item(shovel) });
	Player& p = Login(c);
	REQUIRE(p.MOB().Carry[0].sIndex == shovel);
	p.Clear();
	p.UseItem(0, ITEM_PLACE_CARRY, 0);
	CHECK_EQ(p.MOB().Carry[0].sIndex, shovel);
	const Packet* up = p.Last(_MSG_SendItem, [](const Packet& e) {
		const MSG_SendItem s = e.As<MSG_SendItem>();
		return s.DestType == ITEM_PLACE_CARRY && s.DestPos == 0;
	});
	REQUIRE_MSG(up, "o uso recusado não reenviou a vaga");
	CHECK_EQ(up->As<MSG_SendItem>().Item.sIndex, shovel);
}

SCENARIO(items_drop_disabled)
{
	REQUIRE_MSG(isDropItem == 0, "o gameconfig liga o drop no chão (isDropItem %d)", isDropItem);
	Player& p = Login();
	const STRUCT_ITEM before = p.MOB().Carry[1];
	MSG_DropItem m{};
	m.Type = _MSG_DropItem;
	m.SourType = ITEM_PLACE_CARRY;
	m.SourPos = 1;
	m.GridX = static_cast<unsigned short>(p.X());
	m.GridY = static_cast<unsigned short>(p.Y());
	p.Send(m);
	CHECK(p.SawText("dropar itens no ch"));
	CHECK(std::memcmp(&p.MOB().Carry[1], &before, sizeof(before)) == 0);
}

/// Pegar do chão: um item posto ao lado vai para a vaga pedida, e some do chão para quem vê.
SCENARIO(items_get_item_from_ground)
{
	Player& p = Login();
	Player& other = Login();
	other.Teleport(p.X() + 2, p.Y());
	STRUCT_ITEM it = Item(413, EF_AMOUNT, 4);
	REQUIRE(CreateItem(p.X() + 1, p.Y(), &it, 0, 1));
	int idx = 0;
	for (int i = 1; i < MAX_ITEM && !idx; i++)
		if (pItem[i].Mode && pItem[i].ITEM.sIndex == 413 && std::abs(pItem[i].PosX - p.X()) <= 2 && std::abs(pItem[i].PosY - p.Y()) <= 2)
			idx = i;
	REQUIRE_MSG(idx, "o item criado não está em pItem");
	const int slot = p.FreeCarry();
	MSG_GetItem m{};
	m.Type = _MSG_GetItem;
	m.DestType = ITEM_PLACE_CARRY;
	m.DestPos = slot;
	m.ItemID = static_cast<unsigned short>(10000 + idx);
	m.GridX = static_cast<unsigned short>(pItem[idx].PosX);
	m.GridY = static_cast<unsigned short>(pItem[idx].PosY);
	other.Clear();
	p.Send(m);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 413);
	CHECK_EQ(BASE_GetItemAmount(&p.MOB().Carry[slot]), 4);
	CHECK_EQ(pItem[idx].Mode, 0);
	CHECK(p.Got(_MSG_CNFGetItem));
	CHECK(other.Got(_MSG_DecayItem));
}

/// Vender na loja: o preço é um quarto do ItemList (com o imposto da cidade); poção não se vende.
/// O Hefesto, ao lado do campo de treino, fica fora de Armia: a venda a ele não fazia nada (o
/// _MSG_Sell lia o imposto de g_pGuildZone[5], além do fim da tabela).
SCENARIO(items_sell_to_shop)
{
	Player& p = Login();
	const int npc = FindNpc("Hefesto");
	REQUIRE_MSG(npc && pMob[npc].MOB.Merchant == 1, "sem a loja Hefesto");
	CHECK_EQ(BASE_GetVillage(pMob[npc].TargetX, pMob[npc].TargetY), MAX_GUILDZONE);
	p.Teleport(pMob[npc].TargetX + 1, pMob[npc].TargetY + 1);
	const int sword = ItemByName("Froggy_Sword");	// a que o Hefesto vende
	REQUIRE_MSG(sword > 0 && g_pItemList[sword].nPrice > 0, "sem a Froggy_Sword com preço no ItemList");
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(sword);
	const int coin = p.MOB().Coin;
	p.Clear();
	p.Sell(npc, slot);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
	const int got = p.MOB().Coin - coin;
	const int base = g_pItemList[sword].nPrice / 4;
	CHECK_MSG(got >= base * 70 / 100 && got <= base, "recebeu %d por %s (um quarto do preço: %d)", got, g_pItemList[sword].Name, base);
	CHECK(p.Got(_MSG_UpdateEtc));

	p.Clear();
	p.Sell(npc, 1);	// Healing_Potion
	CHECK(p.SawMessage(_NN_Cant_Sell_Potion));
	CHECK(p.MOB().Carry[1].sIndex > 0);
}

/// Dividir uma pilha: a nova vai para a primeira vaga livre; item que não empilha, nada.
SCENARIO(items_split_stack)
{
	Char c;
	c.emptyCarry = true;
	c.carry.push_back({ 5, Item(413, EF_AMOUNT, 10) });
	c.carry.push_back({ 6, Item(400) });
	Player& p = Login(c);
	MSG_SplitItem m{};
	m.Type = _MSG_SplitItem;
	m.Slot = 5;
	m.sIndex = 413;
	m.Num = 3;
	p.Clear();
	p.Send(m);
	CHECK_EQ(BASE_GetItemAmount(&p.MOB().Carry[5]), 7);
	CHECK_EQ(p.MOB().Carry[0].sIndex, 413);
	CHECK_EQ(BASE_GetItemAmount(&p.MOB().Carry[0]), 3);
	CHECK_EQ(static_cast<int>(p.All(_MSG_SendItem).size()), 2);

	m.Slot = 6;
	m.sIndex = 400;
	m.Num = 1;
	p.Send(m);
	CHECK_EQ(p.MOB().Carry[6].sIndex, 400);
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
}

/// A informação de cápsula vai ao DBSrv (_MSG_DBCapsuleInfo); o selo só sai com o item 3443.
SCENARIO(items_capsule_info_and_seal)
{
	Player& p = Login();
	const int info = CountDB(_MSG_DBCapsuleInfo);
	p.SendParm(_MSG_CapsuleInfo, 1);
	CHECK_EQ(CountDB(_MSG_DBCapsuleInfo), info + 1);

	MSG_PutoutSeal s{};
	s.Type = _MSG_PutoutSeal;
	s.SourType = ITEM_PLACE_CARRY;
	s.SourPos = 1;	// uma poção, não o selo
	s.DestType = ITEM_PLACE_CARRY;
	s.DestPos = 10;
	std::strncpy(s.MobName, "Selado", sizeof(s.MobName) - 1);
	const int out = CountDB(_MSG_DBOutCapsule);
	p.Send(s);
	CHECK_EQ(CountDB(_MSG_DBOutCapsule), out);
	CHECK_EQ(p.User().Mode, USER_PLAY);
}

/// O pergaminho de volta (EF_VOLATILE 11) leva o mortal novo ao campo de treino e gasta um.
SCENARIO(items_use_return_scroll)
{
	const int scroll = ItemWithVolatile(11);
	REQUIRE_MSG(scroll, "nenhum item com EF_VOLATILE 11");
	Player& p = Login();
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(scroll);
	p.Teleport(2150, 2100);
	p.Clear();
	p.UseItem(slot);
	CHECK_MSG(std::abs(p.X() - 2112) <= 3 && std::abs(p.Y() - 2042) <= 3, "%s levou para %d,%d", g_pItemList[scroll].Name, p.X(), p.Y());
	CHECK(p.Got(_MSG_Action, [](const Packet& a) { return a.As<MSG_Action>().Effect == 1; }));
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
}

/// A barra de prata 4026 vira 1 milhão de gold.
SCENARIO(items_use_silver_bar)
{
	Char c;
	c.coin = 5;
	Player& p = Login(c);
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(4026);
	p.Clear();
	p.UseItem(slot);
	CHECK_EQ(p.MOB().Coin, 1000005);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
	CHECK(p.Got(_MSG_UpdateEtc));
}

/// A bolsa 3467 abre as vagas 30 a 44 do inventário (Carry[60]).
SCENARIO(items_use_bag_unlocks_slots)
{
	Player& p = Login();
	REQUIRE(!BASE_CarryUsable(p.MOB().Carry, 30));
	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(3467);
	p.Clear();
	p.UseItem(slot);
	CHECK_EQ(p.MOB().Carry[60].sIndex, 3467);
	CHECK(BASE_CarryUsable(p.MOB().Carry, 30));
	CHECK(!BASE_CarryUsable(p.MOB().Carry, 45));
	CHECK(p.Got(_MSG_UpdateCarry));
}

/// Portões e portas (_MSG_UpdateItem): trancado pede a chave do EF_KEYID (um item de chave,
/// EF_VOLATILE 3) e a gasta, e quem está perto vê abrir. É o primeiro portão perto de Armia (o 458,
/// chave 451). Só abre o portão à vista (16 casas): de longe, nada, nem a chave sai.
SCENARIO(items_update_item_gates)
{
	int gate = 0, key = 0;
	for (int i = 1; i < MAX_ITEM && !key; i++)
	{
		if (!pItem[i].Mode || pItem[i].State != STATE_LOCKED)
			continue;
		const int id = BASE_GetItemAbility(&pItem[i].ITEM, EF_KEYID);
		for (int k = 1; k < MAX_ITEMLIST && id && !key; k++)
		{
			STRUCT_ITEM it = Item(k);
			if (BASE_GetItemAbility(&it, EF_VOLATILE) == 3 && BASE_GetItemAbility(&it, EF_KEYID) == id)
				gate = i, key = k;
		}
	}
	REQUIRE_MSG(gate, "nenhum portão trancado com item de chave no ItemList");

	Player& p = Login();
	MSG_UpdateItem m{};
	m.Type = _MSG_UpdateItem;
	m.ItemID = 10000 + gate;
	m.State = STATE_OPEN;
	const int farSlot = p.FreeCarry();
	p.MOB().Carry[farSlot] = Item(key);
	p.Teleport(pItem[gate].PosX + HALFGRIDX + 4, pItem[gate].PosY);
	p.Send(m);
	CHECK_EQ(pItem[gate].State, STATE_LOCKED);
	CHECK_EQ(p.MOB().Carry[farSlot].sIndex, key);
	p.MOB().Carry[farSlot] = STRUCT_ITEM{};

	p.Teleport(pItem[gate].PosX + 2, pItem[gate].PosY + 2);
	Player& other = Login();
	other.Teleport(pItem[gate].PosX - 2, pItem[gate].PosY - 2);
	p.Clear();
	p.Send(m);
	CHECK(p.SawMessage(_NN_No_Key));
	CHECK_EQ(pItem[gate].State, STATE_LOCKED);

	const int slot = p.FreeCarry();
	p.MOB().Carry[slot] = Item(key);
	other.Clear();
	p.Send(m);
	CHECK_EQ(pItem[gate].State, STATE_OPEN);
	CHECK_EQ(p.MOB().Carry[slot].sIndex, 0);
	CHECK(other.Got(_MSG_UpdateItem));

	// Já aberto: nada muda, ninguém recebe.
	other.Clear();
	p.Send(m);
	CHECK(!other.Got(_MSG_UpdateItem));
	Note("%s (%d) em %d,%d aberto com %s", g_pItemList[pItem[gate].ITEM.sIndex].Name, gate, pItem[gate].PosX, pItem[gate].PosY, g_pItemList[key].Name);
}
