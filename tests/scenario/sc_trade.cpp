/// @file sc_trade.cpp
/// @brief Cenários de troca: mover e equipar itens, troca entre jogadores, loja pessoal, Deprivate.
#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"

using namespace sc;

namespace
{

int CountDB(short type)
{
	int n = 0;
	for (const Packet& r : DBRequests())
		n += r.Type() == type;
	return n;
}

/// Uma oferta da janela de troca: os itens das vagas `slots` do inventário e o dinheiro.
MSG_Trade Offer(const Player& p, int opponent, std::vector<int> slots, int money, bool check)
{
	MSG_Trade m{};
	m.Type = _MSG_Trade;
	std::memset(m.CarryPos, -1, sizeof(m.CarryPos));
	for (size_t i = 0; i < slots.size(); i++)
	{
		m.Item[i] = p.MOB().Carry[slots[i]];
		m.CarryPos[i] = static_cast<char>(slots[i]);
	}
	m.TradeMoney = money;
	m.MyCheck = check ? 1 : 0;
	m.OpponentID = static_cast<unsigned short>(opponent);
	return m;
}

}  // namespace

/// Equipar a arma do inventário (Carry[0] -> Equip[6]) e devolver: o eco do movimento, o placar
/// novo para quem equipou e o equipamento novo para quem está perto.
SCENARIO(trade_equip_weapon_from_carry)
{
	// A arma do BaseMob TK (Equip[6]) começa no inventário.
	Char c;
	c.edit = [](STRUCT_MOB& m, STRUCT_MOBEXTRA&) {
		m.Carry[0] = m.Equip[6];
		m.Equip[6] = STRUCT_ITEM{};
	};
	Player& p = Login(c);
	Player& other = Login();
	other.Teleport(p.X() + 2, p.Y());
	const STRUCT_ITEM blade = p.MOB().Carry[0];
	REQUIRE_MSG(blade.sIndex > 0, "o BaseMob TK sem arma em Equip[6]");
	p.Clear();
	other.Clear();
	p.MoveItem(ITEM_PLACE_CARRY, 0, ITEM_PLACE_EQUIP, 6);
	CHECK_EQ(p.MOB().Equip[6].sIndex, blade.sIndex);
	CHECK_EQ(p.MOB().Carry[0].sIndex, 0);
	CHECK(p.Got(_MSG_TradingItem));
	CHECK(p.Got(_MSG_UpdateScore));
	CHECK(other.Got(_MSG_UpdateEquip));

	p.MoveItem(ITEM_PLACE_EQUIP, 6, ITEM_PLACE_CARRY, 0);
	CHECK_EQ(p.MOB().Carry[0].sIndex, blade.sIndex);
	CHECK_EQ(p.MOB().Equip[6].sIndex, 0);

	// Para uma vaga trancada (sem a bolsa), nada acontece.
	p.Clear();
	p.MoveItem(ITEM_PLACE_CARRY, 0, ITEM_PLACE_CARRY, 35);
	CHECK_EQ(p.MOB().Carry[0].sIndex, blade.sIndex);
	CHECK_EQ(p.MOB().Carry[35].sIndex, 0);
	CHECK(!p.Got(_MSG_TradingItem));
}

/// O baú (Cargo) só abre perto do NPC do baú (Merchant 2): longe, o servidor recusa.
SCENARIO(trade_cargo_needs_storage_npc)
{
	Player& p = Login();
	int keeper = 0;
	for (int i = MAX_USER; i < MAX_MOB && !keeper; i++)
		if (pMob[i].Mode == MOB_PEACE && pMob[i].MOB.Merchant == 2)
			keeper = i;
	REQUIRE_MSG(keeper, "nenhum NPC de baú (Merchant 2) no mundo");
	const STRUCT_ITEM potion = p.MOB().Carry[1];

	MSG_TradingItem m{};
	m.Type = _MSG_TradingItem;
	m.SrcPlace = ITEM_PLACE_CARRY;
	m.SrcSlot = 1;
	m.DestPlace = ITEM_PLACE_CARGO;
	m.DestSlot = 0;
	m.WarpID = static_cast<unsigned short>(keeper);
	p.Send(m);	// longe do NPC
	CHECK_EQ(p.User().Cargo[0].sIndex, 0);

	p.Teleport(pMob[keeper].TargetX + 1, pMob[keeper].TargetY + 1);
	p.Send(m);
	CHECK_EQ(p.User().Cargo[0].sIndex, potion.sIndex);
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
	Note("baú: %s em %d,%d", pMob[keeper].MOB.MobName, pMob[keeper].TargetX, pMob[keeper].TargetY);
}

/// A troca entre dois jogadores: abrir dos dois lados, A oferece item e dinheiro, os dois
/// confirmam, e os inventários e o dinheiro trocam; cada um grava na base.
SCENARIO(trade_two_players_exchange)
{
	Char ca;
	ca.coin = 5000;
	ca.carry.push_back({ 10, Item(413, EF_AMOUNT, 4) });
	Player& a = Login(ca);
	Char cb;
	cb.coin = 100;
	Player& b = Login(cb);
	b.Teleport(a.X() + 1, a.Y());

	MSG_Trade m = Offer(a, b.id, {}, 0, false);
	a.Send(m);
	REQUIRE_MSG(b.Got(_MSG_Trade), "o pedido de troca não chegou a B");
	MSG_Trade r = Offer(b, a.id, {}, 0, false);
	b.Send(r);
	REQUIRE_MSG(a.Got(_MSG_Trade, [&](const Packet& p) { return p.As<MSG_Trade>().OpponentID == b.id; }), "a resposta de B não chegou a A");

	m = Offer(a, b.id, { 10 }, 1500, false);
	a.Send(m);
	CHECK_EQ(b.Last(_MSG_Trade)->As<MSG_Trade>().TradeMoney, 1500);
	m.MyCheck = 1;
	a.Clear();
	a.Send(m);
	CHECK(a.Got(_MSG_CNFCheck));

	const int saves = CountDB(_MSG_DBSaveMob);
	r.MyCheck = 1;
	b.Send(r);
	CHECK_EQ(a.MOB().Carry[10].sIndex, 0);
	CHECK_EQ(a.MOB().Coin, 3500);
	CHECK_EQ(b.MOB().Coin, 1600);
	const int got = b.FindCarry(413);
	CHECK_MSG(got >= 0 && BASE_GetItemAmount(&b.MOB().Carry[got]) == 4, "B não recebeu a pilha");
	CHECK(a.Got(_MSG_UpdateCarry));
	CHECK(b.Got(_MSG_UpdateCarry));
	CHECK(a.Got(_MSG_QuitTrade));
	CHECK_EQ(CountDB(_MSG_DBSaveMob), saves + 2);
	CHECK_EQ(a.User().Trade.OpponentID, 0);
}

/// Desistir da troca fecha dos dois lados; mudar o item já oferecido também desfaz a troca.
SCENARIO(trade_quit_and_tamper)
{
	Char ca;
	ca.carry.push_back({ 10, Item(413, EF_AMOUNT, 4) });
	ca.carry.push_back({ 11, Item(413, EF_AMOUNT, 9) });
	Player& a = Login(ca);
	Player& b = Login();
	b.Teleport(a.X() + 1, a.Y());
	MSG_Trade m = Offer(a, b.id, {}, 0, false);
	a.Send(m);
	MSG_Trade r = Offer(b, a.id, {}, 0, false);
	b.Send(r);
	REQUIRE(a.User().Trade.OpponentID == b.id);
	a.Clear();
	b.Clear();
	MSG_STANDARD q{};
	q.Type = _MSG_QuitTrade;
	a.Send(q);
	CHECK(a.Got(_MSG_QuitTrade));
	CHECK(b.Got(_MSG_QuitTrade));
	CHECK_EQ(a.User().Trade.OpponentID, 0);
	CHECK_EQ(b.User().Trade.OpponentID, 0);

	// De novo, e A troca o item oferecido depois de oferecer: a troca acaba.
	Step(1000);
	m = Offer(a, b.id, {}, 0, false);
	a.Send(m);
	b.Send(r);
	MSG_Trade offered = Offer(a, b.id, { 10 }, 0, false);
	a.Send(offered);
	b.Clear();
	MSG_Trade swapped = Offer(a, b.id, { 11 }, 0, false);
	a.Send(swapped);
	CHECK(b.Got(_MSG_QuitTrade));
	CHECK_EQ(a.User().Trade.OpponentID, 0);
	CHECK_EQ(a.MOB().Carry[10].sIndex, 413);
	CHECK_EQ(a.MOB().Carry[11].sIndex, 413);
}

/// A loja pessoal: só com o NewbieEventServer e dentro de vila; aberta, outro jogador vê a lista e
/// compra (o item sai do baú do vendedor, o dinheiro vai para o baú dele).
SCENARIO(trade_personal_shop)
{
	Player& seller = Login();
	seller.User().Cargo[3] = Item(413, EF_AMOUNT, 5);
	MSG_SendAutoTrade shop{};
	shop.Type = _MSG_SendAutoTrade;
	std::strncpy(shop.Title, "Loja do cenario", sizeof(shop.Title) - 1);
	shop.Item[0] = seller.User().Cargo[3];
	shop.CarryPos[0] = 3;
	shop.Coin[0] = 1000;

	NewbieEventServer = 0;
	seller.Send(shop);
	CHECK(seller.SawMessage(_NN_NEWBIEEVENTSERVER));

	NewbieEventServer = 1;
	seller.Clear();
	seller.Send(shop);	// no campo de treino, fora de vila
	CHECK(seller.SawMessage(_NN_OnlyVillage));
	CHECK_EQ(seller.User().TradeMode, 0);

	seller.Teleport(2100, 2100);	// Armia
	seller.Clear();
	seller.Send(shop);
	REQUIRE_MSG(seller.User().TradeMode == 1, "a loja não abriu em Armia");
	CHECK(seller.Got(_MSG_SendAutoTrade));

	Char cb;
	cb.coin = 5000;
	Player& buyer = Login(cb);
	buyer.Teleport(2102, 2100);
	buyer.Clear();
	buyer.SendParm(_MSG_ReqTradeList, seller.id);
	const Packet* list = buyer.Last(_MSG_SendAutoTrade);
	REQUIRE_MSG(list, "a lista da loja pessoal não chegou");
	CHECK_EQ(list->As<MSG_SendAutoTrade>().Item[0].sIndex, 413);
	CHECK_EQ(list->As<MSG_SendAutoTrade>().Coin[0], 1000);

	MSG_ReqBuy b{};
	b.Type = _MSG_ReqBuy;
	b.Pos = 0;
	b.TargetID = static_cast<unsigned short>(seller.id);
	b.Price = 999;	// preço diferente do anunciado: nada
	b.Tax = seller.User().AutoTrade.Tax;
	b.item = shop.Item[0];
	buyer.Send(b);
	CHECK_EQ(buyer.MOB().Coin, 5000);

	b.Price = 1000;
	const int sellerCargoCoin = seller.User().Coin;
	seller.Clear();
	buyer.Send(b);
	CHECK_EQ(buyer.MOB().Coin, 4000);
	CHECK(buyer.FindCarry(413) >= 0);
	CHECK_EQ(seller.User().Cargo[3].sIndex, 0);
	CHECK_EQ(seller.User().Coin, sellerCargoCoin + 1000);
	CHECK(seller.SawMessage(_NN_ItemSold));
}

/// Expulsar da guilda exige ser mestre dela; sem guilda, a recusa.
SCENARIO(trade_deprivate_needs_guild_master)
{
	Player& a = Login();
	Player& b = Login();
	a.SendParm(_MSG_Deprivate, b.id);
	CHECK(a.SawMessage(_NN_Only_Guild_Master_Can));
	a.Clear();
	a.SendParm(_MSG_Deprivate, MAX_USER - 1);	// ninguém conectado
	CHECK(a.SawMessage(_NN_Not_Connected));
}
