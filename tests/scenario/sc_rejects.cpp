/// @file sc_rejects.cpp
/// @brief w2_tmsrv_rejects_total{handler,motivo} (core/Rejects.h, docs/TESTES.md T4): a recusa de um
///        pedido de cliente conta uma vez, no handler do pedido, com o motivo; sucesso não conta.
#include <cstring>
#include <string>

#include "Scenario.h"
#include "core/Language.h"
#include "core/Rejects.h"
#include "net/SendFunc.h"

using namespace sc;

namespace
{

std::string Render()
{
	static char out[1 << 16];
	const int n = TmRejectsRender(out, sizeof(out));
	return n < 0 ? std::string("(não coube)") : std::string(out, static_cast<size_t>(n));
}

void Message(int conn, int id)
{
	SendClientMessage(conn, g_pMessageStringTable[id]);
}

}  // namespace

/// Os pedidos reais: recusa com mensagem da tabela, recusa com texto fixo, recusa calada e tipo sem
/// handler.
SCENARIO(rejects_count_real_requests)
{
	TmRejectsReset();
	Player& p = Login();

	// O drop no chão desligado (texto fixo: TmReject no handler).
	MSG_DropItem drop{};
	drop.Type = _MSG_DropItem;
	drop.SourType = ITEM_PLACE_CARRY;
	drop.SourPos = 1;
	drop.GridX = static_cast<unsigned short>(p.X());
	drop.GridY = static_cast<unsigned short>(p.Y());
	p.Send(drop);
	CHECK_EQ(TmRejectCount("DropItem", "drop_desligado"), 1.0);

	// A pá fora do lugar: o uso não muda a vaga.
	const int shovel = ItemByName("Shovel");
	REQUIRE_MSG(shovel > 0, "sem a Shovel no ItemList");
	p.MOB().Carry[0] = Item(shovel);
	p.UseItem(0, ITEM_PLACE_CARRY, 0);
	CHECK_EQ(TmRejectCount("UseItem", nullptr), 1.0);

	// A Lindy sem a receita: a mensagem da tabela é o motivo.
	MSG_CombineItem lindy{};
	lindy.Type = _MSG_CombineItemLindy;
	std::memset(lindy.InvenPos, -1, sizeof(lindy.InvenPos));
	p.Send(lindy);
	CHECK_EQ(TmRejectCount("CombineItemLindy", "Wrong_Combination"), 1.0);

	// Um tipo que só o cliente Global manda (a combinação 0x2e6): nenhum handler.
	p.SendParm(0x2e6, 0);
	CHECK_EQ(TmRejectCount("sem_handler", "tipo_0x2e6"), 1.0);

	// Andar não é recusa.
	p.Clear();
	p.TryTeleport(p.X() + 1, p.Y());
	CHECK_EQ(TmRejectCount("Action", nullptr), 0.0);

	const std::string text = Render();
	CHECK(text.find("# TYPE w2_tmsrv_rejects_total counter\n") != std::string::npos);
	CHECK(text.find("w2_tmsrv_rejects_total{handler=\"DropItem\",motivo=\"drop_desligado\"} 1\n") != std::string::npos);
	CHECK(text.find("w2_tmsrv_rejects_total{handler=\"sem_handler\",motivo=\"tipo_0x2e6\"} 1\n") != std::string::npos);
}

/// As regras da contagem, no pedido aberto à mão.
SCENARIO(rejects_counting_rules)
{
	TmRejectsReset();
	Player& p = Login();
	Player& other = Login();

	CHECK(std::strcmp(TmMessageName(_NN_Wrong_Combination), "Wrong_Combination") == 0);
	CHECK(std::strcmp(TmHandlerName(_MSG_AttackOne), "Attack") == 0);
	CHECK(TmHandlerName(0x2e6) == nullptr);
	CHECK(TmMessageIsRefusal(_NN_Not_Enough_Money));
	CHECK(!TmMessageIsRefusal(_NN_Refine_Success));
	CHECK(!TmMessageIsRefusal(_NN_CombineFailed));	// sorteio perdido: o pedido foi aceito

	{
		// Uma recusa por pedido: a primeira.
		TmRejectScope s(p.id, _MSG_Buy, TRUE);
		Message(p.id, _NN_Not_Enough_Money);
		Message(p.id, _NN_CarryFull);
		TmReject("depois");
	}
	CHECK_EQ(TmRejectCount("Buy", nullptr), 1.0);
	CHECK_EQ(TmRejectCount("Buy", "Not_Enough_Money"), 1.0);

	{
		// Sucesso não conta, e a recusa que vem depois dele no mesmo pedido conta.
		TmRejectScope s(p.id, _MSG_UseItem, TRUE);
		Message(p.id, _NN_Refine_Success);
		CHECK_EQ(TmRejectCount("UseItem", nullptr), 0.0);
		Message(p.id, _NN_Cant_Refine_More);
	}
	CHECK_EQ(TmRejectCount("UseItem", "Cant_Refine_More"), 1.0);

	{
		// A mensagem copiada para um buffer (sprintf(temp, "%s", ...)) é achada pelo texto.
		TmRejectScope s(p.id, _MSG_Sell, TRUE);
		char copy[128];
		std::strcpy(copy, g_pMessageStringTable[_NN_Only_Merchant_Buy_Yours]);
		SendClientMessage(p.id, copy);
	}
	CHECK_EQ(TmRejectCount("Sell", "Only_Merchant_Buy_Yours"), 1.0);

	{
		// A mensagem para outro jogador (o parceiro da troca) não é a recusa do pedido.
		TmRejectScope s(p.id, _MSG_Trade, TRUE);
		Message(other.id, _NN_Opponent_Havent_Money);
	}
	CHECK_EQ(TmRejectCount("Trade", nullptr), 0.0);

	{
		// Mensagem interna (isServer) não conta; o pedido de fora volta a contar depois da de dentro.
		TmRejectScope outer(p.id, _MSG_Quest, TRUE);
		{
			TmRejectScope inner(p.id, _MSG_Quest, FALSE);
			Message(p.id, _NN_Not_Enough_Money);
		}
		CHECK_EQ(TmRejectCount("Quest", nullptr), 0.0);
		Message(p.id, _NN_Need_Level);
	}
	CHECK_EQ(TmRejectCount("Quest", "Need_Level"), 1.0);

	// Fora de um pedido (timer, NPC) nada conta.
	Message(p.id, _NN_Not_Enough_Money);
	TmReject("fora");
	CHECK_EQ(TmRejectCount("Buy", nullptr), 1.0);

	{
		// O motivo vira snake_case.
		TmRejectScope s(p.id, _MSG_Deposit, TRUE);
		TmReject("a b\"c\\d{e}");
	}
	CHECK_EQ(TmRejectCount("Deposit", "a_b_c_d_e_"), 1.0);

	// Limite por handler: os motivos depois do W2_REJECT_PER_HANDLER - 1 caem em `outro`.
	for (int i = 0; i < W2_REJECT_PER_HANDLER + 8; i++)
	{
		TmRejectScope s(p.id, _MSG_Withdraw, TRUE);
		TmReject(("m" + std::to_string(i)).c_str());
	}
	CHECK_EQ(TmRejectCount("Withdraw", nullptr), static_cast<double>(W2_REJECT_PER_HANDLER + 8));
	CHECK_EQ(TmRejectCount("Withdraw", "outro"), 9.0);
	CHECK_EQ(TmRejectCount("Withdraw", "m30"), 1.0);
	CHECK_EQ(TmRejectCount("Withdraw", "m31"), 0.0);

	// Os tipos sem handler (um cliente adulterado manda todos) caem no limite do `sem_handler`.
	for (int t = 0x1000; t < 0x1100; t++)
	{
		TmRejectScope s(p.id, t, TRUE);
		TmReject(("tipo_" + std::to_string(t)).c_str());
	}
	CHECK_EQ(TmRejectCount("sem_handler", "outro"), static_cast<double>(0x100 - (W2_REJECT_PER_HANDLER - 1)));

	// Limite geral: todos os handlers com todos os motivos não passam de W2_REJECT_SLOTS séries.
	double sent = 0;
	for (int t = 0; t < 0x1000; t++)
		if (TmHandlerName(t) != nullptr)
			for (int i = 0; i < W2_REJECT_PER_HANDLER; i++)
			{
				TmRejectScope s(p.id, t, TRUE);
				TmReject(("g" + std::to_string(i)).c_str());
				sent++;
			}
	CHECK(TmRejectCount("outro", "outro") > 0);
	const std::string text = Render();
	int lines = 0;
	for (size_t at = text.find("\nw2_tmsrv_rejects_total{"); at != std::string::npos; at = text.find("\nw2_tmsrv_rejects_total{", at + 1))
		lines++;
	CHECK(lines <= W2_REJECT_SLOTS);
	Note("%d séries depois de %.0f recusas de teste", lines, sent);
}
