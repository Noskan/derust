/// @file sc_combine.cpp
/// @brief Cenários de composição (os NPCs de combine): receitas de taxa certa, recusas e sorteio.
///
/// O sorteio é `W2Rand() % 115` (acima de 100 tira 15) contra a taxa; receitas de taxa 100 sempre
/// saem. Nenhum handler confere o NPC: o tipo da mensagem escolhe a receita.
#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"

using namespace sc;

namespace
{

/// A composição com os itens das vagas `slots` do inventário, na ordem.
MSG_CombineItem Combine(short type, const Player& p, const std::vector<int>& slots)
{
	MSG_CombineItem m{};
	m.Type = type;
	std::memset(m.InvenPos, -1, sizeof(m.InvenPos));
	for (size_t i = 0; i < slots.size(); i++)
	{
		m.Item[i] = p.MOB().Carry[slots[i]];
		m.InvenPos[i] = static_cast<char>(slots[i]);
	}
	return m;
}

/// O Parm do último _MSG_CombineComplete (0 recusada, 1 saiu, 2 falhou), ou -1 sem resposta.
int Complete(const Player& p)
{
	const Packet* c = p.Last(_MSG_CombineComplete);
	return c ? c->As<MSG_STANDARDPARM>().Parm : -1;
}

/// Um personagem com os itens nas vagas 0, 1, 2... do inventário vazio.
Char WithItems(std::vector<STRUCT_ITEM> items, int cls = 0)
{
	Char c;
	c.cls = cls;
	c.emptyCarry = true;
	for (size_t i = 0; i < items.size(); i++)
		c.carry.push_back({ static_cast<int>(i), items[i] });
	return c;
}

std::vector<int> Slots(int n)
{
	std::vector<int> s;
	for (int i = 0; i < n; i++)
		s.push_back(i);
	return s;
}

}  // namespace

/// Odin: sete 413 viram o 5134 (taxa 100, a "Pista" do CompRate.txt).
SCENARIO(combine_odin_seven_413)
{
	Player& p = Login(WithItems(std::vector<STRUCT_ITEM>(7, Item(413))));
	MSG_CombineItem m = Combine(_MSG_CombineItemOdin, p, Slots(7));
	p.Send(m);
	CHECK_EQ(Complete(p), 1);
	CHECK_EQ(p.MOB().Carry[0].sIndex, 5134);
	for (int i = 1; i < 7; i++)
		CHECK_EQ(p.MOB().Carry[i].sIndex, 0);
	CHECK(p.SawMessage(_NN_Processing_Complete));
}

/// Ehre: três 2441 dão a alma (extra.Soul), sem item de resultado. O log desse caso lia Carry[-1].
SCENARIO(combine_ehre_soul)
{
	Player& p = Login(WithItems({ Item(2441), Item(2441), Item(2441) }));
	MSG_CombineItem m = Combine(_MSG_CombineItemEhre, p, Slots(3));
	p.Send(m);
	CHECK_EQ(Complete(p), 1);
	CHECK_EQ(p.Mob().extra.Soul, SOUL_FC);
	for (int i = 0; i < 3; i++)
		CHECK_EQ(p.MOB().Carry[i].sIndex, 0);
}

/// O item da mensagem tem de ser o do inventário, byte a byte: outro item, recusa sem gastar nada.
SCENARIO(combine_item_mismatch_refused)
{
	Player& p = Login(WithItems(std::vector<STRUCT_ITEM>(7, Item(413))));
	MSG_CombineItem m = Combine(_MSG_CombineItemOdin, p, Slots(7));
	m.Item[3] = Item(412);
	p.Send(m);
	CHECK_EQ(Complete(p), 0);
	for (int i = 0; i < 7; i++)
		CHECK_EQ(p.MOB().Carry[i].sIndex, 413);
}

/// Alquimia (só HT): 413 + 2441 + 2442 dão o 3200. A taxa é (maestria 2 + 1) / 6 e o
/// GetCurrentScore limita a maestria (320 aqui, 53%): o cenário a põe em 700 logo antes, para a
/// taxa passar de 100 e o resultado não depender do sorteio.
SCENARIO(combine_alquimia_ht)
{
	Player& p = Login(WithItems({ Item(413), Item(2441), Item(2442) }, 3));
	MSG_CombineItem m = Combine(_MSG_CombineItemAlquimia, p, Slots(3));
	p.MOB().CurrentScore.Special[2] = 700;
	p.Send(m);
	CHECK_EQ(Complete(p), 1);
	CHECK_EQ(p.MOB().Carry[0].sIndex, 3200);
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
	CHECK_EQ(p.MOB().Carry[2].sIndex, 0);

	// Outra classe: recusa, os itens ficam.
	Player& tk = Login(WithItems({ Item(413), Item(2441), Item(2442) }, 0));
	MSG_CombineItem t = Combine(_MSG_CombineItemAlquimia, tk, Slots(3));
	tk.Send(t);
	CHECK_EQ(Complete(tk), 0);
	CHECK_EQ(tk.MOB().Carry[0].sIndex, 413);
}

/// O compositor (CombineItem): item de nUnique 41 a 49 com uma pedra 2441; taxa 1, então o
/// sorteio quase sempre falha, e os itens vão embora nos dois casos.
SCENARIO(combine_compositor_rolls)
{
	int base = 0;
	for (int i = 1; i < MAX_ITEMLIST && !base; i++)
	{
		STRUCT_ITEM it = Item(i);
		if (g_pItemList[i].nUnique >= 41 && g_pItemList[i].nUnique <= 49 && g_pItemList[i].nExtra > 0
			&& BASE_GetItemAbility(&it, EF_MOBTYPE) != 3)
			base = i;
	}
	REQUIRE_MSG(base, "nenhum item de compositor (nUnique 41-49 com nExtra) no ItemList");
	Player& p = Login(WithItems({ Item(base), Item(2441) }));
	MSG_CombineItem m = Combine(_MSG_CombineItem, p, Slots(2));
	p.Send(m);
	const int r = Complete(p);
	CHECK_MSG(r == 1 || r == 2, "%s + 2441: resposta %d", g_pItemList[base].Name, r);
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
	if (r == 1)
	{
		CHECK_EQ(p.MOB().Carry[0].sIndex, g_pItemList[base].nExtra);
		CHECK_EQ(BASE_GetItemSanc(&p.MOB().Carry[0]), 7);
	}
	else
		CHECK_EQ(p.MOB().Carry[0].sIndex, 0);
	Note("%s + 2441: %s", g_pItemList[base].Name, r == 1 ? "saiu" : "falhou");

	// Sem item válido na primeira vaga: a combinação errada.
	Player& q = Login(WithItems({ Item(413), Item(2441) }));
	MSG_CombineItem w = Combine(_MSG_CombineItem, q, Slots(2));
	q.Send(w);
	CHECK_EQ(Complete(q), 0);
	CHECK(q.SawMessage(_NN_Wrong_Combination));
	CHECK_EQ(q.MOB().Carry[1].sIndex, 2441);
}

/// Recusas de quem não pode: Shany e Lindy pedem personagem além de mortal, Ailyn 50 milhões,
/// Tiny 100 milhões, Agatha a receita.
SCENARIO(combine_npc_refusals)
{
	const std::vector<STRUCT_ITEM> items(7, Item(413));

	Player& shany = Login(WithItems(items));
	MSG_CombineItem m = Combine(_MSG_CombineItemShany, shany, Slots(7));
	shany.Send(m);
	CHECK_EQ(Complete(shany), 0);
	CHECK(shany.SawMessage(_NN_Wrong_Combination));
	CHECK_EQ(shany.MOB().Carry[0].sIndex, 413);

	Char poor = WithItems(items);
	poor.coin = 1000;
	Player& ailyn = Login(poor);
	m = Combine(_MSG_CombineItemAilyn, ailyn, Slots(7));
	ailyn.Send(m);
	CHECK_EQ(Complete(ailyn), 0);
	CHECK_EQ(ailyn.MOB().Coin, 1000);
	CHECK_EQ(ailyn.MOB().Carry[0].sIndex, 413);

	Player& tiny = Login(poor);
	m = Combine(_MSG_CombineItemTiny, tiny, Slots(7));
	tiny.Send(m);
	CHECK_EQ(Complete(tiny), 0);
	CHECK_EQ(tiny.MOB().Coin, 1000);

	Player& agatha = Login(WithItems(items));
	m = Combine(_MSG_CombineItemAgatha, agatha, Slots(7));
	agatha.Send(m);
	CHECK_EQ(Complete(agatha), 0);
	CHECK(agatha.SawMessage(_NN_Wrong_Combination));

	Player& lindy = Login(WithItems(items));
	m = Combine(_MSG_CombineItemLindy, lindy, Slots(7));
	lindy.Clear();
	lindy.Send(m);
	CHECK_EQ(Complete(lindy), 0);	// era calada: o painel do cliente ficava esperando (sw_combine.cpp)
	CHECK(lindy.SawMessage(_NN_Wrong_Combination));
	CHECK_EQ(lindy.MOB().Carry[0].sIndex, 413);
}

/// Extração: equipamento +9 de nível abaixo de 5 vira a pedra da peça (3021 + a peça), gastando
/// um 1774 do inventário; sem o 1774, nada. A taxa é a da Alquimia (maestria 2, posta em 700).
SCENARIO(combine_extracao)
{
	int armor = 0;
	for (int i = 1; i < MAX_ITEMLIST && !armor; i++)
	{
		STRUCT_ITEM it = Item(i);
		if (g_pItemList[i].nPos == 4 && BASE_GetItemAbility(&it, EF_MOBTYPE) == 0 && BASE_GetItemAbility(&it, EF_ITEMLEVEL) < 5
			&& BASE_GetItemAbility(&it, EF_ITEMLEVEL) > 0)
			armor = i;
	}
	REQUIRE_MSG(armor, "nenhuma armadura (nPos 4) de nível 1 a 4 no ItemList");
	const STRUCT_ITEM plus9 = Item(armor, EF_SANC, 9);
	REQUIRE(BASE_GetItemSanc(const_cast<STRUCT_ITEM*>(&plus9)) == 9);

	Char c = WithItems({ plus9 });
	Player& none = Login(c);
	MSG_Sell s{};
	s.Type = _MSG_CombineItemExtracao;
	s.MyPos = 0;
	none.Send(s);
	CHECK_EQ(none.MOB().Carry[0].sIndex, armor);

	c.carry.push_back({ 5, Item(1774) });
	Player& p = Login(c);
	p.Clear();
	p.MOB().CurrentScore.Special[2] = 700;
	p.Send(s);
	CHECK_EQ(p.MOB().Carry[5].sIndex, 0);
	CHECK_MSG(p.MOB().Carry[0].sIndex == 3022, "%s (peça 4) virou o item %d", g_pItemList[armor].Name, p.MOB().Carry[0].sIndex);
	CHECK(p.Got(_MSG_SendItem));
	Note("%s +9 -> %s", g_pItemList[armor].Name, g_pItemList[p.MOB().Carry[0].sIndex].Name);
}

/// Tiny: os adicionais de uma arma Unique +9 passam para a arch Ancient +9 do mesmo tipo (a regra
/// das vagas é a do cliente), que fica +7; a doadora e a terceira peça vão embora, e saem 100
/// milhões. Antes a receita nunca casava. O LOCALSERVER tira o sorteio (taxa 45).
SCENARIO(combine_tiny_ancient)
{
	const int arch = ItemByName("Balmung_Axe(Ancient)");
	const int donor = ItemByName("Unique_Axe");
	REQUIRE_MSG(arch > 0 && donor > 0, "sem a Balmung_Axe(Ancient) ou a Unique_Axe no ItemList");
	const STRUCT_ITEM gift = Item(donor, EF_SANC, 9, EF_DAMAGE, 27, EF_CRITICAL, 30);
	Char c = WithItems({ Item(arch, EF_SANC, 9), gift, Item(donor, EF_SANC, 9) });
	c.coin = 150000000;

	// Uma arma sem ser Ancient na vaga 0: a receita não casa, nada sai.
	Char wrong = WithItems({ Item(ItemByName("Balmung_Axe"), EF_SANC, 9), gift, Item(donor, EF_SANC, 9) });
	wrong.coin = 150000000;
	Player& w = Login(wrong);
	MSG_CombineItem m = Combine(_MSG_CombineItemTiny, w, Slots(3));
	w.Send(m);
	CHECK_EQ(Complete(w), 0);
	CHECK(w.SawMessage(_NN_Wrong_Combination));
	CHECK_EQ(w.MOB().Coin, 150000000);

	Player& p = Login(c);
	m = Combine(_MSG_CombineItemTiny, p, Slots(3));
	LOCALSERVER = 1;
	p.Send(m);
	LOCALSERVER = 0;
	CHECK_EQ(Complete(p), 1);
	STRUCT_ITEM& out = p.MOB().Carry[0];
	CHECK_EQ(out.sIndex, arch);
	CHECK_EQ(BASE_GetItemSanc(&out), 7);
	bool damage = false, critical = false;
	for (const auto& e : out.stEffect)
	{
		damage |= e.cEffect == EF_DAMAGE && e.cValue == 27;
		critical |= e.cEffect == EF_CRITICAL && e.cValue == 30;
	}
	CHECK_MSG(damage && critical, "a arch não recebeu os adicionais da Unique");
	CHECK_EQ(p.MOB().Carry[1].sIndex, 0);
	CHECK_EQ(p.MOB().Carry[2].sIndex, 0);
	CHECK_EQ(p.MOB().Coin, 50000000);
}

/// Ailyn: dois itens iguais de grau 5, o 1774 e quatro 2441 dão o item +10 com os adicionais de um
/// deles. Saem 50 milhões uma vez só, antes do sorteio: antes a combinação que saía cobrava de
/// novo. O LOCALSERVER tira o sorteio.
SCENARIO(combine_ailyn_charges_once)
{
	int base = 0;
	for (int i = 1; i < MAX_ITEMLIST && !base; i++)
		if (g_pItemList[i].nGrade == 5 && g_pItemList[i].nPos == 64)
			base = i;
	REQUIRE_MSG(base, "nenhuma arma (nPos 64) de grau 5 no ItemList");
	Char c = WithItems({ Item(base, EF_SANC, 9, EF_DAMAGE, 18), Item(base, EF_SANC, 9, EF_DAMAGE, 18), Item(1774), Item(2441), Item(2441),
		Item(2441), Item(2441) });
	c.coin = 120000000;
	Player& p = Login(c);
	MSG_CombineItem m = Combine(_MSG_CombineItemAilyn, p, Slots(7));
	LOCALSERVER = 1;
	p.Send(m);
	LOCALSERVER = 0;
	CHECK_EQ(Complete(p), 1);
	CHECK_EQ(p.MOB().Coin, 70000000);
	const int kept = p.MOB().Carry[0].sIndex ? 0 : 1;
	CHECK_EQ(p.MOB().Carry[kept].sIndex, base);
	CHECK_EQ(p.MOB().Carry[1 - kept].sIndex, 0);
	CHECK_EQ(BASE_GetItemSanc(&p.MOB().Carry[kept]), 10);
	for (int i = 2; i < 7; i++)
		CHECK_EQ(p.MOB().Carry[i].sIndex, 0);
	Note("%s +9 x2 -> +10", g_pItemList[base].Name);
}
