/// @file sw_items.cpp
/// @brief Varredura dos itens (docs/TESTES.md, T3): cada item do ItemList é criado e, quando der,
///        equipado, usado e vendido. Caso `<índice>`.
///
///   - criar: o PutItem (o caminho dos drops e das quests) põe o item no inventário e manda o
///     _MSG_SendItem;
///   - equipar (itens com nPos): alguma classe que o EF_CLASS deixa, mortal ou arch (rosto evoluído,
///     com o limite de alma), no nível máximo e com atributos de sobra, equipa o item na vaga do nPos
///     pelo _MSG_TradingItem. Item que ninguém equipa é dado sem uso. Os rostos (vaga 0) e as capas
///     (vaga 15) não se equipam pelo inventário (BASE_CanEquip, a regra do cliente);
///   - usar (itens sem nPos): o _MSG_UseItem não derruba o servidor, e se o item da vaga mudou, o
///     cliente recebeu a vaga nova (senão ele mostra um item que não existe mais);
///   - vender (o que sobrou na vaga): o NPC compra, com gold, ou a recusa vem com um aviso.
/// O personagem volta ao estado de antes depois de cada uso (um item de quest leva para longe, um
/// baú dá EXP).
#include <cstring>

#include "Scenario.h"
#include "common/ItemEffect.h"

using namespace sc;

namespace
{

const char* const kClassName[4] = { "TK", "FM", "BM", "HT" };

/// As classes que o EF_CLASS do ItemList deixa (bits 1 TK, 2 FM, 4 BM, 8 HT; sem o efeito, todas).
int ClassMask(int item)
{
	for (const auto& e : g_pItemList[item].stEffect)
		if (e.sEffect == EF_CLASS)
			return e.sValue & 0xF;
	return 0xF;
}

int EquipSlot(int nPos)
{
	for (int s = 0; s < MAX_EQUIP; s++)
		if (nPos & (1 << s))
			return s;
	return -1;
}

int NearestShop(int x, int y)
{
	int best = 0, bestDist = 1 << 30;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		if (pMob[i].Mode == MOB_EMPTY || pMob[i].MOB.Merchant != 1 || ClientClick(i) != Click::Shop)
			continue;
		const int d = std::abs(pMob[i].TargetX - x) + std::abs(pMob[i].TargetY - y);
		if (d < bestDist)
		{
			best = i;
			bestDist = d;
		}
	}
	return best;
}

struct Ref
{
	Player* p = nullptr;
	int x = 0, y = 0;
};

Ref g_ref[4];		// mortais: criam, usam e vendem
Ref g_arch[4];		// arch: equipam o que o mortal não pode
int g_shop = 0;

Player& Fresh(int cls, bool arch = false)
{
	Char c;
	c.cls = cls;
	c.level = MAX_LEVEL + 1;
	c.coin = 0;
	c.emptyCarry = true;
	c.edit = [arch](STRUCT_MOB& mob, STRUCT_MOBEXTRA& extra) {
		mob.BaseScore.Str = mob.BaseScore.Int = mob.BaseScore.Dex = mob.BaseScore.Con = 2000;
		for (int i = 0; i < 4; i++)
			mob.BaseScore.Special[i] = 320;
		for (STRUCT_ITEM& e : mob.Equip)
			if (&e != &mob.Equip[0])
				e = STRUCT_ITEM{};
		if (arch)
		{
			// O rosto evoluído (unidade acima de 5) e o limite de alma (bit 0x40000000).
			mob.Equip[0].sIndex = static_cast<short>(mob.Equip[0].sIndex + 5);
			mob.LearnedSkill[0] |= 0x40000000;
			extra.ClassMaster = ARCH;
		}
	};
	Player& p = Login(c);
	REQUIRE_MSG(p.TryTeleport(pMob[g_shop].TargetX + 1 + cls, pMob[g_shop].TargetY + (arch ? 3 : 1)), "sem casa ao lado da loja %s",
		pMob[g_shop].MOB.MobName);
	(arch ? g_arch : g_ref)[cls] = Ref{ &p, p.X(), p.Y() };
	return p;
}

void ClearCarry(Player& p)
{
	for (int s = 0; s < MAX_CARRY; s++)
		p.MOB().Carry[s] = STRUCT_ITEM{};
}

/// O último _MSG_SendItem da vaga do inventário (nullptr se não veio).
const Packet* LastSlotUpdate(const Player& p, int slot)
{
	return p.Last(_MSG_SendItem, [&](const Packet& e) {
		const MSG_SendItem s = e.As<MSG_SendItem>();
		return s.DestType == ITEM_PLACE_CARRY && s.DestPos == slot;
	});
}

}  // namespace

SWEEP(items)
{
	{
		Char probe;
		probe.emptyCarry = true;
		Player& p = Login(probe);
		g_shop = NearestShop(p.X(), p.Y());
		Logout(p);
	}
	REQUIRE_MSG(g_shop, "nenhuma loja no mundo");
	for (int cls = 0; cls < 4; cls++)
	{
		Fresh(cls);
		Fresh(cls, true);
	}

	int equipped = 0, used = 0, sold = 0;
	for (int item = 1; item < MAX_ITEMLIST; item++)
	{
		const STRUCT_ITEMLIST& def = g_pItemList[item];
		if (!def.Name[0])
			continue;
		const std::string key = std::to_string(item);
		CaseRan();
		const int mask = ClassMask(item);
		int cls = 0;
		while (cls < 3 && !(mask & (1 << cls)))
			cls++;

		// Criar.
		Player* p = g_ref[cls].p;
		ClearCarry(*p);
		STRUCT_ITEM it{};
		it.sIndex = static_cast<short>(item);
		// Os cavalos com prazo saem com a data (a quest do Perzen grava 30 dias); sem ela, o
		// _MSG_TradingItem os apaga como vencidos.
		if (item >= 3980 && item <= 3989)
			BASE_SetItemDate(&it, 30);
		p->Clear();
		PutItem(p->id, &it);
		Pump();
		int slot = p->FindCarry(item);
		if (slot < 0)
		{
			CaseFail(key, "%s: o PutItem não pôs no inventário", def.Name);
			continue;
		}
		CASE_CHECK(key, LastSlotUpdate(*p, slot), "%s: o PutItem não mandou o _MSG_SendItem", def.Name);

		// Equipar.
		if (def.nPos != 0)
		{
			const int eq = EquipSlot(def.nPos);
			if (eq == 0 || eq == 15)
			{
				ClearCarry(*p);
				continue;
			}
			bool ok = false;
			std::string why;
			for (int c = 0; c < 8 && !ok; c++)
			{
				if (!(mask & (1 << (c % 4))))
					continue;
				Player& q = *(c < 4 ? g_ref[c] : g_arch[c - 4]).p;
				if (&q != p)
				{
					ClearCarry(*p);
					ClearCarry(q);
					q.MOB().Carry[0] = it;
					slot = 0;
				}
				q.MOB().Equip[eq] = STRUCT_ITEM{};
				q.Clear();
				q.MoveItem(ITEM_PLACE_CARRY, slot, ITEM_PLACE_EQUIP, eq);
				ok = q.MOB().Equip[eq].sIndex == item;
				if (!ok)
					why += std::string(kClassName[c % 4]) + (c < 4 ? "" : " arch") + ": " + (q.Texts().empty() ? "recusa calada" : q.Texts().back()) + "; ";
				q.MOB().Equip[eq] = STRUCT_ITEM{};
				ClearCarry(q);
				q.Mob().GetCurrentScore(q.id);
			}
			if (ok)
				equipped++;
			CASE_CHECK(key, ok, "%s (nPos %d, vaga %d, nível %d, classes %x): ninguém equipa. %s", def.Name, def.nPos, eq, def.nReqLvl, mask, why.c_str());
			continue;
		}

		// Usar.
		{
			const STRUCT_MOB mob = p->MOB();
			const STRUCT_MOBEXTRA extra = p->Mob().extra;
			const STRUCT_ITEM before = p->MOB().Carry[slot];
			p->Clear();
			p->UseItem(slot, ITEM_PLACE_CARRY, slot, p->X(), p->Y());
			used++;
			if (!p->Online() || p->User().Mode != USER_PLAY)
			{
				Note("%d %s: o uso tirou o personagem do jogo", item, def.Name);
				if (p->Online())
					Logout(*p);
				p = &Fresh(cls);
				continue;
			}
			const STRUCT_ITEM after = p->MOB().Carry[slot];
			// O cliente gasta uma unidade sozinho quando manda o uso (TMFieldScene_Items.cpp): o que ele
			// mostra é essa previsão, a não ser que o servidor mande a vaga.
			STRUCT_ITEM predicted = before;
			const int amount = BASE_GetItemAmount(&predicted);
			if (amount > 1 && !(item >= 2330 && item < 2390))
				BASE_SetItemAmount(&predicted, amount - 1);
			else
				predicted = STRUCT_ITEM{};
			const Packet* up = LastSlotUpdate(*p, slot);
			const MSG_SendItem sent = up ? up->As<MSG_SendItem>() : MSG_SendItem{};
			const STRUCT_ITEM shown = up ? sent.Item : predicted;
			const bool same = std::memcmp(&shown, &after, sizeof(STRUCT_ITEM)) == 0;
			const bool changed = std::memcmp(&before, &after, sizeof(STRUCT_ITEM)) != 0;
			if (changed)
				CASE_CHECK(key, same, "%s: o uso deixou a vaga %d com %d (quantidade %d) e o cliente mostra %d (quantidade %d)", def.Name, slot, after.sIndex,
					BASE_GetItemAmount(const_cast<STRUCT_ITEM*>(&after)), shown.sIndex, BASE_GetItemAmount(const_cast<STRUCT_ITEM*>(&shown)));
			else if (BASE_GetItemAbility(const_cast<STRUCT_ITEM*>(&before), EF_VOLATILE) > 0)
				CASE_CHECK(key, same, "%s (consumível): o uso foi recusado sem reenviar a vaga %d, e o cliente já tirou o item (%s)", def.Name, slot,
					p->Texts().empty() ? "sem aviso" : p->Texts().back().c_str());
			const STRUCT_ITEM left = p->MOB().Carry[slot];
			p->MOB() = mob;
			p->Mob().extra = extra;
			p->MOB().Carry[slot] = left;
			if (p->X() != g_ref[cls].x || p->Y() != g_ref[cls].y)
				p->TryTeleport(g_ref[cls].x, g_ref[cls].y);
		}

		// Vender o que sobrou.
		if (p->MOB().Carry[slot].sIndex > 0)
		{
			const int idx = p->MOB().Carry[slot].sIndex;
			p->MOB().Coin = 0;
			p->Clear();
			p->Sell(g_shop, slot);
			const bool gone = p->MOB().Carry[slot].sIndex == 0;
			if (gone)
				sold++;
			CASE_CHECK(key, gone || !p->Texts().empty() || idx == 3193 || idx == 3194 || idx == 747,
				"%s: a loja %s recusou a compra sem aviso", g_pItemList[idx].Name, pMob[g_shop].MOB.MobName);
			if (gone)
				CASE_CHECK(key, p->MOB().Coin > 0 || g_pItemList[idx].nPrice / 4 == 0, "%s: vendido sem gold (nPrice %d)", g_pItemList[idx].Name,
					g_pItemList[idx].nPrice);
		}
		ClearCarry(*p);
	}
	Note("%d equipados, %d usados, %d vendidos", equipped, used, sold);
}
