/*
*   Copyright (C) {2015}  {VK, Charles TheHouse}
*
*   This program is free software: you can redistribute it and/or modify
*   it under the terms of the GNU General Public License as published by
*   the Free Software Foundation, either version 3 of the License, or
*   (at your option) any later version.
*
*   This program is distributed in the hope that it will be useful,
*   but WITHOUT ANY WARRANTY; without even the implied warranty of
*   MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
*   GNU General Public License for more details.
*
*   You should have received a copy of the GNU General Public License
*   along with this program.  If not, see [http://www.gnu.org/licenses/].
*
*/

/// @file w2pp_common_tests.cpp
/// @brief Suíte de testes unitários (CTest) para funções puras e travas ABI da biblioteca w2pp_common.

#include "common/Basedef.h"
#include "common/ItemEffect.h"
#include "common/RateLimit.h"
#include "common/Metrics.h"
#include "common/CPSock.h"

#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <fcntl.h>
#include <sys/socket.h>
#include <unistd.h>
#include <vector>

// O CPSock usa o relógio e o log que cada servidor define (core/Server.cpp).
unsigned int CurrentTime = 0;
unsigned int LastSendTime = 0;
void Log(char*, char*, unsigned int) {}

namespace
{

int g_failures = 0;

void CheckImpl(bool cond, const char* expr, const char* file, int line)
{
	if (!cond)
	{
		std::fprintf(stderr, "FALHA [%s:%d]: %s\n", file, line, expr);
		++g_failures;
	}
}

#define CHECK(expr) CheckImpl(static_cast<bool>(expr), #expr, __FILE__, __LINE__)

/// @brief Valida tamanhos binários das estruturas de rede e persistência em Win32.
void TestProtocolSizes()
{
	CHECK(sizeof(MSG_STANDARD) == 12);
	CHECK(sizeof(STRUCT_ITEM) == 8);
	CHECK(sizeof(STRUCT_SCORE) == 48);
	CHECK(sizeof(STRUCT_MOB) == 1024);
	CHECK(sizeof(STRUCT_MOBEXTRA) == 536);
	CHECK(sizeof(STRUCT_RANKING) == 52);
	CHECK(sizeof(STRUCT_ACCOUNTFILE) == 8640);
	CHECK(sizeof(STRUCT_GUILDZONE) == 84);
}

/// @brief Testa leitura e gravação de refinação (EF_SANC, +10..+15, tinturas 116..125 e montarias).
void TestItemSanc()
{
	STRUCT_ITEM item{};
	CHECK(BASE_GetItemSanc(&item) == 0);

	// Montarias na faixa 2330..2389 sempre retornam 0 em BASE_GetItemSanc.
	item.sIndex = 2330;
	item.stEffect[0].cEffect = EF_SANC;
	item.stEffect[0].cValue = 9;
	CHECK(BASE_GetItemSanc(&item) == 0);

	item.sIndex = 2389;
	CHECK(BASE_GetItemSanc(&item) == 0);

	// Item comum com EF_SANC padrão +0..+9 e módulo 10 para valores comuns >= 10.
	item = {};
	item.sIndex = 1200;
	item.stEffect[0].cEffect = EF_SANC;
	item.stEffect[0].cValue = 9;
	CHECK(BASE_GetItemSanc(&item) == 9);
	item.stEffect[0].cValue = 10;
	CHECK(BASE_GetItemSanc(&item) == 0);

	// Faixas de refinação celestial +10..+15.
	item.stEffect[0].cValue = 230;
	CHECK(BASE_GetItemSanc(&item) == REF_10);
	item.stEffect[0].cValue = 233;
	CHECK(BASE_GetItemSanc(&item) == REF_10);
	item.stEffect[0].cValue = 234;
	CHECK(BASE_GetItemSanc(&item) == REF_11);
	item.stEffect[0].cValue = 238;
	CHECK(BASE_GetItemSanc(&item) == REF_12);
	item.stEffect[0].cValue = 242;
	CHECK(BASE_GetItemSanc(&item) == REF_13);
	item.stEffect[0].cValue = 246;
	CHECK(BASE_GetItemSanc(&item) == REF_14);
	item.stEffect[0].cValue = 250;
	CHECK(BASE_GetItemSanc(&item) == REF_15);
	item.stEffect[0].cValue = 253;
	CHECK(BASE_GetItemSanc(&item) == REF_15);

	// Tinturas (cEffect 116..125) em qualquer um dos 3 slots de efeito.
	item = {};
	item.sIndex = 1200;
	item.stEffect[1].cEffect = 120;
	item.stEffect[1].cValue = 235;
	CHECK(BASE_GetItemSanc(&item) == REF_11);

	item = {};
	item.sIndex = 1200;
	item.stEffect[2].cEffect = 125;
	item.stEffect[2].cValue = 7;
	CHECK(BASE_GetItemSanc(&item) == 7);

	// BASE_SetItemSanc deve falhar sem slot EF_SANC/tintura e atualizar corretamente quando presente.
	STRUCT_ITEM noSlot{};
	noSlot.sIndex = 1200;
	CHECK(BASE_SetItemSanc(&noSlot, 7, 2) == FALSE);

	STRUCT_ITEM withSlot{};
	withSlot.sIndex = 1200;
	withSlot.stEffect[0].cEffect = EF_SANC;
	CHECK(BASE_SetItemSanc(&withSlot, 7, 2) == TRUE);
	CHECK(withSlot.stEffect[0].cValue == 27);
	CHECK(BASE_GetItemSanc(&withSlot) == 7);

	CHECK(BASE_SetItemSanc(&withSlot, 12, 1) == TRUE);
	CHECK(withSlot.stEffect[0].cValue == 239);
	CHECK(BASE_GetItemSanc(&withSlot) == REF_12);
}

/// @brief Testa leitura/atualização de quantidade (EF_AMOUNT) e limpeza de STRUCT_ITEM/STRUCT_MOB.
void TestItemAmountAndClear()
{
	STRUCT_ITEM item{};
	item.sIndex = 412;
	CHECK(BASE_GetItemAmount(&item) == 0);

	BASE_SetItemAmount(&item, 15);
	CHECK(item.stEffect[0].cEffect == EF_AMOUNT);
	CHECK(item.stEffect[0].cValue == 15);
	CHECK(BASE_GetItemAmount(&item) == 15);

	// Nova atualização deve reutilizar o slot EF_AMOUNT existente sem ocupar o slot seguinte.
	BASE_SetItemAmount(&item, 42);
	CHECK(item.stEffect[0].cValue == 42);
	CHECK(item.stEffect[1].cEffect == 0);
	CHECK(BASE_GetItemAmount(&item) == 42);

	BASE_ClearItem(&item);
	CHECK(item.sIndex == 0);
	CHECK(item.stEffect[0].cEffect == 0);
	CHECK(item.stEffect[0].cValue == 0);

	STRUCT_MOB mob{};
	mob.CurrentScore.Level = 123;
	mob.Exp = 999999;
	BASE_ClearMob(&mob);
	CHECK(mob.CurrentScore.Level == 0);
	CHECK(mob.Exp == 0);
}

/// @brief Testa cálculo de código visual ancestral (BASE_VisualAnctCode).
void TestVisualCodes()
{
	STRUCT_ITEM item{};
	item.sIndex = 1200;
	CHECK(BASE_VisualAnctCode(&item) == 0);

	item.stEffect[0].cEffect = EF_SANC;
	item.stEffect[0].cValue = 9;
	CHECK(BASE_VisualAnctCode(&item) == 43);

	// Refinação celestial: o código visual depende de (valor % 4): 0->0x30, 1->0x40, 2->0x10, 3->0x20.
	item.stEffect[0].cValue = 230;
	CHECK(BASE_VisualAnctCode(&item) == 0x10);
	item.stEffect[0].cValue = 231;
	CHECK(BASE_VisualAnctCode(&item) == 0x20);
	item.stEffect[0].cValue = 232;
	CHECK(BASE_VisualAnctCode(&item) == 0x30);
	item.stEffect[0].cValue = 233;
	CHECK(BASE_VisualAnctCode(&item) == 0x40);

	// Tintura (efeitos 115..126), como TMHuman::SetColorItem lê: até +9, o byte é o próprio efeito;
	// acima, nibble baixo = efeito - 115 e alto = tipo da refinação celestial. A refinação vem do
	// cValue da tintura (BASE_GetItemSanc do cliente).
	item = {};
	item.sIndex = 1200;
	item.stEffect[1].cEffect = 116;
	item.stEffect[1].cValue = 5;
	CHECK(BASE_VisualAnctCode(&item) == 116);
	CHECK(BASE_VisualItemCode(&item, 1) == (1200 | 5 * 0x1000));
	item.stEffect[1].cEffect = 118;
	item.stEffect[1].cValue = 230;
	CHECK(BASE_VisualAnctCode(&item) == 0x13);
	CHECK(BASE_VisualItemCode(&item, 1) == (1200 | 10 * 0x1000));
	item.stEffect[1].cEffect = 126;
	item.stEffect[1].cValue = 234;
	CHECK(BASE_VisualAnctCode(&item) == 0x1B);
	CHECK(BASE_VisualItemCode(&item, 1) == (1200 | 11 * 0x1000));

	// Montaria viva (HP em stEffect[0].sValue): refinação = stEffect[1].cEffect / 10 nos bits altos.
	item = {};
	item.sIndex = 2370;
	item.stEffect[0].sValue = 100;
	item.stEffect[1].cEffect = 100;
	CHECK(BASE_VisualItemCode(&item, 14) == (2370 | 10 * 0x1000));
	item.stEffect[0].sValue = 0;
	CHECK(BASE_VisualItemCode(&item, 14) == 0);
}

/// @brief Subguilda pelo GuildLevel, como no cliente.
void TestSubGuild()
{
	CHECK(BASE_GetSubGuild(0) == 0);
	CHECK(BASE_GetSubGuild(6) == 1);
	CHECK(BASE_GetSubGuild(7) == 2);
	CHECK(BASE_GetSubGuild(8) == 3);
	CHECK(BASE_GetSubGuild(9) == 0);
}

/// @brief Testa distância no grid, velocidade de movimento (AttackRun) e fórmula de dano base.
void TestCombatHelpers()
{
	CHECK(BASE_GetDistance(10, 10, 10, 10) == 0);
	CHECK(BASE_GetDistance(100, 200, 103, 204) == BASE_GetDistance(103, 204, 100, 200));
	CHECK(BASE_GetDistance(0, 0, 10, 3) == 11);

	STRUCT_SCORE score{};
	score.AttackRun = 0;
	CHECK(BASE_GetSpeed(&score) == 1);
	score.AttackRun = 3;
	CHECK(BASE_GetSpeed(&score) == 3);
	score.AttackRun = 15;
	CHECK(BASE_GetSpeed(&score) == 7); // regra do cliente: até 7 (o servidor limitava em 6)
	score.AttackRun = static_cast<unsigned char>(0xF4);
	CHECK(BASE_GetSpeed(&score) == 4);

	W2Srand(12345);
	CHECK(BASE_GetDamage(10, 1000, 0) >= 1);
	CHECK(BASE_GetDamage(500, 100, 10) > BASE_GetDamage(100, 100, 0));
}

/// @brief Testa a conferência de espaço na grade do inventário e do baú.
/// @details Os chamadores percorrem os slots com DestX = i % 9 e DestY = i / 9 e gravam o item no
/// slot i quando a função devolve TRUE. Até a correção, a conferência usava a altura da grade
/// (CARRYGRIDY/CARGOGRIDY) como largura da linha e olhava outra célula: com o slot 9 ocupado,
/// olhava a célula 7 (inventário) ou 14 (baú), devolvia TRUE e o item do slot 9 era sobrescrito.
void TestCarryCargoGrid()
{
	STRUCT_ITEM item{};
	item.sIndex = 1; // g_pItemList zerado neste teste: EF_GRID 0 = item de uma célula

	STRUCT_ITEM cargo[MAX_CARGO]{};
	cargo[9].sIndex = 1; // linha 1, coluna 0
	CHECK(BASE_CanCargo(&item, cargo, 0, 1) == FALSE); // slot 9 ocupado
	CHECK(BASE_CanCargo(&item, cargo, 5, 1) == TRUE);  // slot 14 livre
	CHECK(BASE_CanCargo(&item, cargo, 0, 0) == TRUE);  // slot 0 livre
	CHECK(BASE_CanCargo(&item, cargo, 8, 13) == TRUE); // último slot (125), dentro da grade 9x14
	CHECK(BASE_CanCargo(&item, cargo, 0, 14) == FALSE); // fora da grade

	STRUCT_ITEM carry[MAX_CARRY]{};
	carry[9].sIndex = 1;
	int error = 0;
	CHECK(BASE_CanCarry(&item, carry, 0, 1, &error) == FALSE);
	CHECK(error == 10); // devolve slot + 1
	error = 0;
	CHECK(BASE_CanCarry(&item, carry, 7, 0, &error) == TRUE); // slot 7 livre
	CHECK(BASE_CanCarry(&item, carry, 9, 0, &error) == FALSE && error == -1); // fora da grade
}

/// @brief Testa entradas fora do domínio do jogo que antes liam além do fim de uma tabela.
/// @details Ver a seção "Corrigidos" de docs/BUGS_LATENTES.md. Os valores conferidos são os
/// definidos pela correção; no código antigo o resultado dependia do que havia depois da tabela.
// Inventário pelas posições que cada bolsa libera (regra do cliente): 0..29 sempre, 30..44 com a
// bolsa em Carry[60], 45..59 com a bolsa em Carry[61]; 60..63 guardam as bolsas.
void TestCarryBags()
{
	STRUCT_ITEM carry[MAX_CARRY]{};
	auto walk = [&]() {
		int n = 0, last = -1, i = 0;
		for (i = 0; i < MAX_CARRY - 4; i = BASE_NextCarry(carry, i))
		{
			CHECK(BASE_CarryUsable(carry, i));
			++n;
			last = i;
		}
		CHECK(i == MAX_CARRY - 4);
		return n * 100 + last;
	};

	CHECK(walk() == 30 * 100 + 29);
	CHECK(BASE_CarryUsable(carry, 29) && !BASE_CarryUsable(carry, 30) && !BASE_CarryUsable(carry, 45));
	CHECK(!BASE_CarryUsable(carry, -1) && !BASE_CarryUsable(carry, 60) && !BASE_CarryUsable(carry, 63));

	carry[61].sIndex = 3467;	// só a segunda bolsa: o MaxCarry antigo (45) liberava 30..44 no lugar
	CHECK(walk() == 45 * 100 + 59);
	CHECK(BASE_NextCarry(carry, 29) == 45);
	CHECK(!BASE_CarryUsable(carry, 30) && !BASE_CarryUsable(carry, 44) && BASE_CarryUsable(carry, 45));

	carry[60].sIndex = 3467;
	CHECK(walk() == 60 * 100 + 59);
	carry[61].sIndex = 0;
	CHECK(walk() == 45 * 100 + 44);
	CHECK(BASE_NextCarry(carry, 44) == MAX_CARRY - 4);
}

void TestOutOfDomainInputs()
{
	// sIndex == MAX_ITEMLIST: a guarda era `idx > MAX_ITEMLIST` e lia g_pItemList[MAX_ITEMLIST].
	STRUCT_ITEM last{};
	last.sIndex = MAX_ITEMLIST;
	last.stEffect[0].cEffect = EF_DAMAGE;
	last.stEffect[0].cValue = 50;
	CHECK(BASE_GetItemAbility(&last, EF_DAMAGE) == 0);
	CHECK(BASE_GetItemAbilityNosanc(&last, EF_DAMAGE) == 0);
	CHECK(BASE_GetStaticItemAbility(&last, EF_DAMAGE) == 0);
	CHECK(BASE_GetBonusItemAbility(&last, EF_DAMAGE) == 0);
	CHECK(BASE_GetBonusItemAbilityNosanc(&last, EF_DAMAGE) == 0);

	// Montaria com nível >= 120: g_pSancRate[2] tem 12 colunas (níveis 0..119).
	STRUCT_ITEM mount{};
	mount.sIndex = 2365;
	mount.stEffect[1].cEffect = 115;
	CHECK(BASE_GetGrowthRate(&mount) == 5); // última coluna da tabela
	mount.stEffect[1].cEffect = 120;
	CHECK(BASE_GetGrowthRate(&mount) == 0);
	mount.stEffect[1].cEffect = 255;
	CHECK(BASE_GetGrowthRate(&mount) == 0);

	// EF_GRID fora de 0..7 (g_pItemGrid tem 8 formatos): vale como item de uma célula.
	STRUCT_ITEMLIST saved = g_pItemList[2];
	g_pItemList[2].stEffect[0].sEffect = EF_GRID;
	g_pItemList[2].stEffect[0].sValue = 200;
	STRUCT_ITEM bad{};
	bad.sIndex = 2;
	STRUCT_ITEM one{};
	one.sIndex = 1;

	STRUCT_ITEM cargo[MAX_CARGO]{};
	cargo[9] = bad;                                    // linha 1, coluna 0
	CHECK(BASE_CanCargo(&one, cargo, 0, 1) == FALSE);  // ocupa só a própria célula...
	CHECK(BASE_CanCargo(&one, cargo, 0, 2) == TRUE);   // ...e não a de baixo
	CHECK(BASE_CanCargo(&bad, cargo, 0, 0) == TRUE);
	CHECK(BASE_CanCargo(&bad, cargo, 0, 1) == FALSE);

	STRUCT_ITEM carry[MAX_CARRY]{};
	carry[9] = bad;
	int error = 0;
	CHECK(BASE_CanCarry(&one, carry, 0, 1, &error) == FALSE && error == 10);
	CHECK(BASE_CanCarry(&one, carry, 0, 2, &error) == TRUE);
	CHECK(BASE_CanCarry(&bad, carry, 1, 1, &error) == TRUE);
	g_pItemList[2] = saved;

	// Item 2390 no slot de montaria: g_pMountBonus tem 30 linhas (2360..2389), então 2390
	// não é montaria e não muda a velocidade (antes lia g_pMountBonus[30]).
	auto attackRun = [](short mountIndex) {
		STRUCT_MOB mob{};
		mob.Equip[14].sIndex = mountIndex;
		mob.Equip[14].stEffect[0].sValue = 100;
		STRUCT_AFFECT affect[MAX_AFFECT]{};
		STRUCT_MOBEXTRA extra{};
		int expBonus = 0, forceMob = 0, accuracy = 0, absHp = 0, forceDamage = 0;
		BASE_GetCurrentScore(mob, affect, &extra, &expBonus, &forceMob, 0, &accuracy, &absHp, &forceDamage);
		return (int)mob.CurrentScore.AttackRun;
	};
	CHECK(attackRun(2390) == attackRun(0));
}

/// @brief Testa utilitários de string, validação de nomes e checksum legado.
void TestStringAndChecksum()
{
	char text[64] = "Armia Field 1";
	BASE_SpaceToUnderBar(text);
	CHECK(std::strcmp(text, "Armia_Field_1") == 0);
	BASE_UnderBarToSpace(text);
	CHECK(std::strcmp(text, "Armia Field 1") == 0);

	char shortName[NAME_LENGTH] = "abc";
	// Regra do cliente: não há nomes reservados (o servidor recusava nomes de comandos como "king").
	char commandKing[NAME_LENGTH] = "king";
	char commandReino[NAME_LENGTH] = "Reino";
	char commandRelo[NAME_LENGTH] = "relo";
	char brokenWide[NAME_LENGTH] = "abc\xb0"; // primeiro byte de um caractere de dois bytes, sem o segundo
	char wide[NAME_LENGTH] = "abc\xb0\xa1";
	char invalidChar[NAME_LENGTH] = "Hero!1";
	char validHyphen[NAME_LENGTH] = "Guerreiro-1";
	char validAlphaNum[NAME_LENGTH] = "Test1234";

	CHECK(!BASE_CheckValidString(shortName));
	CHECK(BASE_CheckValidString(commandKing));
	CHECK(BASE_CheckValidString(commandReino));
	CHECK(BASE_CheckValidString(commandRelo));
	CHECK(!BASE_CheckValidString(brokenWide));
	CHECK(BASE_CheckValidString(wide));
	CHECK(!BASE_CheckValidString(invalidChar));
	CHECK(BASE_CheckValidString(validHyphen));
	CHECK(BASE_CheckValidString(validAlphaNum));

	char buf1[16] = "WYD_CHECK_SUM_1";
	char buf2[16] = "WYD_CHECK_SUM_2";
	CHECK(BASE_GetSum(buf1, 15) == BASE_GetSum(buf1, 15));
	CHECK(BASE_GetSum(buf1, 15) != BASE_GetSum(buf2, 15));
}

/// @brief Monta a data local `dia/mes/ano` (mês de 1 a 12) ao meio-dia.
struct tm MakeDay(int day, int month, int year)
{
	struct tm when{};
	when.tm_mday = day;
	when.tm_mon = month - 1;
	when.tm_year = year - 1900;
	when.tm_hour = 12;
	when.tm_isdst = -1;
	return when;
}

/// @brief Lê a validade gravada nos efeitos do item como ddmmaa (ano com dois dígitos).
int StoredDate(const STRUCT_ITEM& item)
{
	return item.stEffect[0].cValue * 10000 + item.stEffect[1].cValue * 100 + item.stEffect[2].cValue;
}

/// @brief Testa a validade dos itens temporários com datas fixas.
void TestItemDate()
{
	STRUCT_ITEM item{};

	// 30 dias a partir de 31/01/2026 dão 02/03/2026; a versão anterior gravava o dia 32.
	struct tm day31 = MakeDay(31, 1, 2026);
	BASE_SetItemDateAt(&item, 30, &day31);
	CHECK(item.stEffect[0].cEffect == EF_WDAY);
	CHECK(item.stEffect[1].cEffect == EF_WMONTH);
	CHECK(item.stEffect[2].cEffect == EF_YEAR);
	CHECK(StoredDate(item) == 20326);

	// Virada de ano e prazo curto: com menos de 30 dias a versão anterior não avançava o mês.
	struct tm dec15 = MakeDay(15, 12, 2026);
	BASE_SetItemDateAt(&item, 30, &dec15);
	CHECK(StoredDate(item) == 140127);
	struct tm jun28 = MakeDay(28, 6, 2026);
	BASE_SetItemDateAt(&item, 7, &jun28);
	CHECK(StoredDate(item) == 50726);

	// Vence a partir do próprio dia gravado (20/03/2026).
	BASE_ClearItem(&item);
	item.stEffect[0].cEffect = EF_WDAY;
	item.stEffect[0].cValue = 20;
	item.stEffect[1].cEffect = EF_WMONTH;
	item.stEffect[1].cValue = 3;
	item.stEffect[2].cEffect = EF_YEAR;
	item.stEffect[2].cValue = 26;

	struct tm before = MakeDay(19, 3, 2026);
	struct tm same = MakeDay(20, 3, 2026);
	struct tm nextMonth = MakeDay(1, 4, 2026); // a versão anterior só vencia em maio
	struct tm nextYear = MakeDay(25, 2, 2027);
	struct tm lastYear = MakeDay(25, 12, 2025);
	CHECK(BASE_CheckItemDateAt(&item, &before) == 0);
	CHECK(BASE_CheckItemDateAt(&item, &same) == 1);
	CHECK(BASE_CheckItemDateAt(&item, &nextMonth) == 1);
	CHECK(BASE_CheckItemDateAt(&item, &nextYear) == 1);
	CHECK(BASE_CheckItemDateAt(&item, &lastYear) == 0);

	// Item sem data conta como vencido, como antes.
	STRUCT_ITEM noDate{};
	CHECK(BASE_CheckItemDateAt(&noDate, &before) == 1);
}

} // namespace

/// @brief Limite por chave em janela fixa (borda de rede do TMSrv).
void TestRateLimit()
{
	W2RateLimit limit(3, 1000);
	const unsigned ipA = 0x0100007F, ipB = 0x0200007F;

	CHECK(limit.Allow(ipA, 100));
	CHECK(limit.Allow(ipA, 200));
	CHECK(limit.Allow(ipA, 300));
	CHECK(!limit.Allow(ipA, 400));      // quarto evento na mesma janela
	CHECK(limit.Allow(ipB, 400));       // outra chave tem a própria contagem
	CHECK(!limit.Allow(ipA, 1099));     // ainda na janela que começou em 100
	CHECK(limit.Allow(ipA, 1100));      // janela nova

	// Volta do relógio de 32 bits: a janela continua medida pela diferença.
	W2RateLimit wrap(1, 1000);
	CHECK(wrap.Allow(ipA, 0xFFFFFF00u));
	CHECK(!wrap.Allow(ipA, 0x00000010u)); // 0x110 ms depois
	CHECK(wrap.Allow(ipA, 0x00000400u));  // 0x500 ms depois

	limit.Clear();
	CHECK(limit.Allow(ipA, 1200));
}

void TestMetrics()
{
	W2Metric table[] = {
		{ "w2_test_online", "gauge", "Online.", 3 },
		{ "w2_test_fail_total{reason=\"a\"}", "counter", "Falhas.", 5e9 },
		{ "w2_test_fail_total{reason=\"b\"}", "counter", "Falhas.", 0 },
		{ "w2_test_tick_seconds", "gauge", "Tick.", 0.0125 },
	};
	// Sem W2_METRICS_DIR não grava, mas o texto sai igual.
	unsetenv("W2_METRICS_DIR");
	CHECK(!W2MetricsInit("w2_test", table, 4, 15));
	CHECK(W2MetricsWrite());
	char out[2048];
	int n = W2MetricsRender(out, sizeof(out), 1700000000);
	CHECK(n > 0);
	const char* head =
		"# HELP w2_test_online Online.\n"
		"# TYPE w2_test_online gauge\n"
		"w2_test_online 3\n"
		"# HELP w2_test_fail_total Falhas.\n"
		"# TYPE w2_test_fail_total counter\n"
		"w2_test_fail_total{reason=\"a\"} 5000000000\n"
		"w2_test_fail_total{reason=\"b\"} 0\n"
		"# HELP w2_test_tick_seconds Tick.\n"
		"# TYPE w2_test_tick_seconds gauge\n"
		"w2_test_tick_seconds 0.0125\n";
	CHECK(std::strncmp(out, head, std::strlen(head)) == 0);
	CHECK(std::strstr(out, "\nw2_test_last_write_timestamp_seconds 1700000000\n") != nullptr);
	CHECK(std::strstr(out, "# TYPE w2_test_start_time_seconds gauge\n") != nullptr);
	CHECK(W2MetricsRender(out, 64, 0) == -1);	// não coube: não devolve um texto cortado

	// As métricas extras (as recusas do TMSrv) vão depois da tabela, antes das do processo.
	W2MetricsSetExtra([](char* o, int size) { return std::snprintf(o, (size_t)size, "w2_test_extra{a=\"b\"} 1\n"); });
	n = W2MetricsRender(out, sizeof(out), 1700000000);
	CHECK(n > 0 && std::strstr(out, "w2_test_tick_seconds 0.0125\nw2_test_extra{a=\"b\"} 1\n# HELP w2_test_start_time_seconds") != nullptr);
	CHECK(W2MetricsRender(out, (int)std::strlen(head) + 8, 0) == -1);	// a extra não coube
	W2MetricsSetExtra([](char*, int) { return -1; });
	CHECK(W2MetricsRender(out, sizeof(out), 0) == -1);
	W2MetricsSetExtra(nullptr);
	CHECK(W2MetricsRender(out, sizeof(out), 0) > 0);
	CHECK(!W2MetricsDue());

	// Com o diretório: grava <dir>/w2_test.prom inteiro, sem deixar o temporário.
	char dir[] = "/tmp/w2metricsXXXXXX";
	CHECK(mkdtemp(dir) != nullptr);
	setenv("W2_METRICS_DIR", dir, 1);
	CHECK(W2MetricsInit("w2_test", table, 4, 15));
	CHECK(W2MetricsWrite());
	char path[256];
	std::snprintf(path, sizeof(path), "%s/w2_test.prom", dir);
	FILE* fp = std::fopen(path, "rb");
	CHECK(fp != nullptr);
	if (fp != nullptr)
	{
		char got[2048] = { 0, };
		size_t len = std::fread(got, 1, sizeof(got) - 1, fp);
		std::fclose(fp);
		CHECK(len > std::strlen(head) && std::strncmp(got, head, std::strlen(head)) == 0);
	}
	std::remove(path);
	CHECK(rmdir(dir) == 0);	// vazio: o temporário foi renomeado
	unsetenv("W2_METRICS_DIR");
}

/// @brief Testa predicados, empilhamento automático no Carry e consumo 1-a-1 de itens de quest.
void TestQuestItemStacking()
{
	// Predicados de empilhamento
	for (short id = 4038; id <= 4042; ++id)
	{
		CHECK(BASE_IsQuestStackItem(id) == TRUE);
		CHECK(BASE_IsStackableItem(id) == TRUE);
	}
	for (short id = 4117; id <= 4122; ++id)
	{
		CHECK(BASE_IsQuestStackItem(id) == TRUE);
		CHECK(BASE_IsStackableItem(id) == TRUE);
	}
	CHECK(BASE_IsQuestStackItem(4127) == TRUE);
	CHECK(BASE_IsStackableItem(4127) == TRUE);

	// Emblemas equipaveis e itens comuns nao auto-empilham; poeiras/amagos sao empilhaveis mas nao quest.
	CHECK(BASE_IsQuestStackItem(4080) == FALSE);
	CHECK(BASE_IsQuestStackItem(4081) == FALSE);
	CHECK(BASE_IsQuestStackItem(413) == FALSE);
	CHECK(BASE_IsQuestStackItem(0) == FALSE);
	CHECK(BASE_IsQuestStackItem(1200) == FALSE);
	CHECK(BASE_IsStackableItem(413) == TRUE);
	CHECK(BASE_IsStackableItem(2390) == TRUE);
	CHECK(BASE_IsStackableItem(4080) == FALSE);

	// Empilhamento em Carry sem bolsa 3/4 (apenas 30 slots desbloqueados)
	STRUCT_ITEM carry[MAX_CARRY]{};
	STRUCT_ITEM lagrima{};
	lagrima.sIndex = 4118;

	int modified[MAX_CARRY]{};
	int n = BASE_StackItemInCarry(carry, &lagrima, modified, MAX_CARRY);
	CHECK(n == 1 && modified[0] == 0);
	CHECK(carry[0].sIndex == 4118);
	CHECK(BASE_GetItemAmount(&carry[0]) == 0);
	CHECK(BASE_GetItemAmount(&lagrima) == 0);	// nao muta entrada

	// Segundo drop empilha no slot 0 para quantidade 2
	n = BASE_StackItemInCarry(carry, &lagrima, modified, MAX_CARRY);
	CHECK(n == 1 && modified[0] == 0);
	CHECK(BASE_GetItemAmount(&carry[0]) == 2);

	// Transborda de 120: 119 + 5 -> completa 120 no slot 0 e coloca 4 no slot 1 (preservando EF_SANC da Vela)
	STRUCT_ITEM carrySanc[MAX_CARRY]{};
	STRUCT_ITEM vela{};
	vela.sIndex = 4038;
	vela.stEffect[0].cEffect = EF_SANC;
	vela.stEffect[0].cValue = 9;
	BASE_SetItemAmount(&vela, 119);
	CHECK(BASE_StackItemInCarry(carrySanc, &vela, modified, MAX_CARRY) == 1);

	STRUCT_ITEM vela5{};
	vela5.sIndex = 4038;
	vela5.stEffect[0].cEffect = EF_SANC;
	vela5.stEffect[0].cValue = 9;
	BASE_SetItemAmount(&vela5, 5);
	n = BASE_StackItemInCarry(carrySanc, &vela5, modified, MAX_CARRY);
	CHECK(n == 2 && modified[0] == 0 && modified[1] == 1);
	CHECK(BASE_GetItemAmount(&carrySanc[0]) == 120);
	CHECK(BASE_GetItemSanc(&carrySanc[0]) == 9);
	CHECK(BASE_GetItemAmount(&carrySanc[1]) == 4);
	CHECK(BASE_GetItemSanc(&carrySanc[1]) == 9);

	// Com 30 slots preenchidos e bolsas 3/4 fechadas: ainda empilha em slot < 120, falha atomicamente se tudo = 120
	STRUCT_ITEM fullCarry[MAX_CARRY]{};
	for (int i = 0; i < 30; ++i)
	{
		fullCarry[i].sIndex = 4118;
		BASE_SetItemAmount(&fullCarry[i], i == 29 ? 119 : 120);
	}
	n = BASE_StackItemInCarry(fullCarry, &lagrima, modified, MAX_CARRY);
	CHECK(n == 1 && modified[0] == 29);
	CHECK(BASE_GetItemAmount(&fullCarry[29]) == 120);

	STRUCT_ITEM beforeFail[MAX_CARRY]{};
	std::memcpy(beforeFail, fullCarry, sizeof(beforeFail));
	CHECK(BASE_StackItemInCarry(fullCarry, &lagrima, modified, MAX_CARRY) == -1);
	CHECK(std::memcmp(beforeFail, fullCarry, sizeof(beforeFail)) == 0);

	// Consumo 1-a-1 preserva EF_SANC e limpa ao zerar
	STRUCT_ITEM stacked{};
	stacked.sIndex = 4038;
	stacked.stEffect[0].cEffect = EF_SANC;
	stacked.stEffect[0].cValue = 9;
	BASE_SetItemAmount(&stacked, 3);
	BASE_ConsumeItemAmount(&stacked, 1);
	CHECK(stacked.sIndex == 4038 && BASE_GetItemAmount(&stacked) == 2 && BASE_GetItemSanc(&stacked) == 9);
	BASE_ConsumeItemAmount(&stacked, 1);
	CHECK(stacked.sIndex == 4038 && BASE_GetItemAmount(&stacked) == 1 && BASE_GetItemSanc(&stacked) == 9);
	BASE_ConsumeItemAmount(&stacked, 1);
	CHECK(stacked.sIndex == 0);

	STRUCT_ITEM single{};
	single.sIndex = 4118;
	BASE_ConsumeItemAmount(&single, 1);
	CHECK(single.sIndex == 0);
}

/// @brief BASE_InitializeMessage zera a tabela antes de ler (o memset tinha os argumentos trocados
///        e deixava a mensagem 0 com 0xD0, sem terminador) e recusa o índice MAX_STRING, que
///        gravava uma linha além do fim (o ASan do CI pega a escrita).
void TestMessageTable()
{
	std::memset(g_pMessageStringTable, 0x41, sizeof(g_pMessageStringTable));
	char dir[] = "/tmp/w2messageXXXXXX";
	CHECK(mkdtemp(dir) != nullptr);
	char path[256];
	std::snprintf(path, sizeof(path), "%s/Language.txt", dir);
	FILE* fp = std::fopen(path, "wt");
	CHECK(fp != nullptr);
	if (fp == nullptr)
		return;
	std::fprintf(fp, "5 _NN_Cinco\tcinco\n");
	std::fprintf(fp, "%d _NN_Ultima\tultima\n", MAX_STRING - 1);
	std::fprintf(fp, "%d _NN_Alem\talem\n", MAX_STRING);
	std::fclose(fp);

	BASE_InitializeMessage(path);
	CHECK(g_pMessageStringTable[0][0] == 0 && g_pMessageStringTable[0][127] == 0);
	CHECK(g_pMessageStringTable[1][0] == 0);
	CHECK(std::strcmp(g_pMessageStringTable[5], "cinco") == 0);
	CHECK(std::strcmp(g_pMessageStringTable[MAX_STRING - 1], "ultima") == 0);
	std::remove(path);
	CHECK(rmdir(dir) == 0);
	std::memset(g_pMessageStringTable, 0, sizeof(g_pMessageStringTable));
}

/// @brief O ReadMessage devolve cada mensagem num endereço alinhado. No buffer de recepção a
/// mensagem começa onde a anterior terminou: depois de uma de 12 bytes, a seguinte ficava num
/// múltiplo de 4, e os handlers a leem como struct (o MSG_CNFCharacterLogin tem `long long`; o
/// UBSan acusou no TMSrv com 30 jogadores entrando).
void TestReadMessageAligned()
{
	CPSock out;
	out.Sock = 1;	// o AddMessage recusa socket inválido; nada é enviado
	MSG_STANDARD a{};
	a.Type = 0x101;
	MSG_STANDARDPARM b{};
	b.Type = 0x102;
	b.Parm = 0x12345678;
	CHECK(out.AddMessage(reinterpret_cast<char*>(&a), sizeof(a)));
	CHECK(out.AddMessage(reinterpret_cast<char*>(&b), sizeof(b)));

	CPSock in;
	in.Init = 1;
	std::memcpy(in.pRecvBuffer, out.pSendBuffer, out.nSendPosition);
	in.nRecvPosition = out.nSendPosition;
	int error = 0, errorType = 0;
	const char* first = in.ReadMessage(&error, &errorType);
	CHECK(first != nullptr && error == 0);
	CHECK(first != nullptr && reinterpret_cast<const MSG_STANDARD*>(first)->Type == 0x101);
	const char* second = in.ReadMessage(&error, &errorType);
	CHECK(second != nullptr && error == 0);
	CHECK(reinterpret_cast<uintptr_t>(second) % alignof(long long) == 0);
	CHECK(second != nullptr && reinterpret_cast<const MSG_STANDARDPARM*>(second)->Type == 0x102);
	CHECK(second != nullptr && reinterpret_cast<const MSG_STANDARDPARM*>(second)->Parm == 0x12345678);
	CHECK(in.ReadMessage(&error, &errorType) == nullptr);
	out.Sock = 0;
}

/// @brief Valida RefreshRecvBuffer/RefreshSendBuffer (inclusive com sobreposição) e Receive()
/// enchendo os 128 KiB sem descartar o lote nem corromper mensagens na fronteira do buffer.
void TestSockBufferCompactionAndFullReceive()
{
	// Compactação de recepção e envio: sobreposta (left > offset), disjunta e vazia.
	{
		CPSock s;
		for (int i = 0; i < 120; i++)
		{
			s.pRecvBuffer[i] = static_cast<char>(i);
			s.pSendBuffer[i] = static_cast<char>(i ^ 0x55);
		}
		s.nProcPosition = 10;
		s.nRecvPosition = 100;
		s.RefreshRecvBuffer();
		CHECK(s.nProcPosition == 0);
		CHECK(s.nRecvPosition == 90);
		for (int i = 0; i < 90; i++)
			CHECK(s.pRecvBuffer[i] == static_cast<char>(i + 10));

		s.nProcPosition = 80;
		s.nRecvPosition = 90;
		s.RefreshRecvBuffer();
		CHECK(s.nProcPosition == 0);
		CHECK(s.nRecvPosition == 10);
		for (int i = 0; i < 10; i++)
			CHECK(s.pRecvBuffer[i] == static_cast<char>(i + 90));

		s.nProcPosition = 10;
		s.nRecvPosition = 10;
		s.RefreshRecvBuffer();
		CHECK(s.nProcPosition == 0);
		CHECK(s.nRecvPosition == 0);

		s.nSentPosition = 10;
		s.nSendPosition = 100;
		s.RefreshSendBuffer();
		CHECK(s.nSentPosition == 0);
		CHECK(s.nSendPosition == 90);
		for (int i = 0; i < 90; i++)
			CHECK(s.pSendBuffer[i] == static_cast<char>((i + 10) ^ 0x55));

		s.nSentPosition = 80;
		s.nSendPosition = 90;
		s.RefreshSendBuffer();
		CHECK(s.nSentPosition == 0);
		CHECK(s.nSendPosition == 10);
		for (int i = 0; i < 10; i++)
			CHECK(s.pSendBuffer[i] == static_cast<char>((i + 90) ^ 0x55));

		s.nSentPosition = 10;
		s.nSendPosition = 10;
		s.RefreshSendBuffer();
		CHECK(s.nSentPosition == 0);
		CHECK(s.nSendPosition == 0);
	}

	// Leitura cheia de 128 KiB em non-blocking socketpair (48 * 3352 = 160.896 B > RECV_BUFFER_SIZE).
	int sv[2] = { -1, -1 };
	CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
	if (sv[0] < 0 || sv[1] < 0)
		return;

	int buf = 256 * 1024;
	setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &buf, sizeof(buf));
	setsockopt(sv[1], SOL_SOCKET, SO_RCVBUF, &buf, sizeof(buf));
	fcntl(sv[0], F_SETFL, O_NONBLOCK);
	fcntl(sv[1], F_SETFL, O_NONBLOCK);

	struct alignas(8) BigPacket
	{
		HEADER hdr;
		int seq;
		char pad[3352 - sizeof(HEADER) - sizeof(int)];
	};
	static_assert(sizeof(BigPacket) == 3352);

	CPSock out;
	out.Sock = 1;
	std::vector<char> wire;
	const int kCount = 48;
	wire.reserve(static_cast<size_t>(kCount) * sizeof(BigPacket));
	for (int i = 0; i < kCount; i++)
	{
		BigPacket pkt{};
		pkt.hdr.Type = 0x806;
		pkt.hdr.ID = static_cast<short>(i + 1);
		pkt.seq = i;
		out.nSendPosition = 0;
		out.nSentPosition = 0;
		CHECK(out.AddMessage(reinterpret_cast<char*>(&pkt), sizeof(pkt)));
		wire.insert(wire.end(), out.pSendBuffer, out.pSendBuffer + out.nSendPosition);
	}
	out.Sock = 0;

	CPSock in;
	in.Sock = static_cast<unsigned int>(sv[1]);
	in.Init = 1;

	size_t written = 0;
	int decoded = 0;
	bool sawFullRecv = false;
	for (int guard = 0; guard < 1000 && (written < wire.size() || decoded < kCount); guard++)
	{
		while (written < wire.size())
		{
			ssize_t n = send(sv[0], wire.data() + written, wire.size() - written, 0);
			if (n > 0)
				written += static_cast<size_t>(n);
			else
				break;
		}
		if (in.Receive() == FALSE)
		{
			CHECK(errno == EAGAIN || errno == EWOULDBLOCK);
			break;
		}
		if (in.nRecvPosition == RECV_BUFFER_SIZE)
			sawFullRecv = true;

		int error = 0, errorType = 0;
		while (char* msg = in.ReadMessage(&error, &errorType))
		{
			CHECK(error == 0);
			const auto* pkt = reinterpret_cast<const BigPacket*>(msg);
			CHECK(pkt->hdr.Size == sizeof(BigPacket));
			CHECK(pkt->hdr.Type == 0x806);
			CHECK(pkt->seq == decoded);
			decoded++;
		}
		CHECK(error == 0);
	}
	CHECK(written == wire.size());
	CHECK(sawFullRecv);
	CHECK(decoded == kCount);

	in.Sock = 0;
	close(sv[0]);
	close(sv[1]);
}

/// @brief Valida que o limite padrão de 128 KiB é preservado nos sockets comuns e que
/// SetMaxSendBuffer permite absorver rajadas de 1.000 saves (~3,35 MiB) sob contrapressão sem
/// perder pacotes até o escoamento completo.
void TestSendBufferGrowthAndDrain()
{
	struct alignas(8) BigPacket
	{
		HEADER hdr;
		int seq;
		char pad[3352 - sizeof(HEADER) - sizeof(int)];
	};
	static_assert(sizeof(BigPacket) == 3352);

	// Sem SetMaxSendBuffer: recusa assim que enche 128 KiB sob contrapressão.
	{
		int sv[2] = { -1, -1 };
		CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
		if (sv[0] < 0 || sv[1] < 0)
			return;
		int small = 16 * 1024;
		setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &small, sizeof(small));
		setsockopt(sv[1], SOL_SOCKET, SO_RCVBUF, &small, sizeof(small));
		fcntl(sv[0], F_SETFL, O_NONBLOCK);
		fcntl(sv[1], F_SETFL, O_NONBLOCK);

		CPSock out;
		out.Sock = static_cast<unsigned int>(sv[0]);
		bool rejected = false;
		for (int i = 0; i < 200; i++)
		{
			BigPacket pkt{};
			pkt.hdr.Type = 0x806;
			pkt.hdr.ID = 1;
			pkt.seq = i;
			if (!out.SendOneMessage(reinterpret_cast<char*>(&pkt), sizeof(pkt)))
			{
				rejected = true;
				break;
			}
		}
		CHECK(rejected);
		CHECK(out.nSendBufferSize == SEND_BUFFER_SIZE);
		out.Sock = 0;
		close(sv[0]);
		close(sv[1]);
	}

	// Com SetMaxSendBuffer(8 MiB): aceita 1.000 pacotes (~3,35 MiB) e escoa todos em ordem.
	int sv[2] = { -1, -1 };
	CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
	if (sv[0] < 0 || sv[1] < 0)
		return;
	int small = 16 * 1024;
	setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &small, sizeof(small));
	setsockopt(sv[1], SOL_SOCKET, SO_RCVBUF, &small, sizeof(small));
	fcntl(sv[0], F_SETFL, O_NONBLOCK);
	fcntl(sv[1], F_SETFL, O_NONBLOCK);

	CPSock out;
	out.Sock = static_cast<unsigned int>(sv[0]);
	out.SetMaxSendBuffer(8 * 1024 * 1024);

	const int kCount = 1000;
	for (int i = 0; i < kCount; i++)
	{
		BigPacket pkt{};
		pkt.hdr.Type = 0x806;
		pkt.hdr.ID = static_cast<short>((i % 1000) + 1);
		pkt.seq = i;
		CHECK(out.SendOneMessage(reinterpret_cast<char*>(&pkt), sizeof(pkt)));
	}
	CHECK(out.nSendBufferSize > SEND_BUFFER_SIZE);
	CHECK(out.nSendPosition > out.nSentPosition);

	CPSock in;
	in.Sock = static_cast<unsigned int>(sv[1]);
	in.Init = 1;

	int decoded = 0;
	for (int guard = 0; guard < 20000 && decoded < kCount; guard++)
	{
		if (out.nSendPosition > out.nSentPosition)
			CHECK(out.SendMessage());

		errno = 0;
		if (in.Receive() == FALSE)
			CHECK(errno == EAGAIN || errno == EWOULDBLOCK);

		int error = 0, errorType = 0;
		while (char* msg = in.ReadMessage(&error, &errorType))
		{
			CHECK(error == 0);
			const auto* pkt = reinterpret_cast<const BigPacket*>(msg);
			CHECK(pkt->hdr.Size == sizeof(BigPacket));
			CHECK(pkt->hdr.Type == 0x806);
			CHECK(pkt->seq == decoded);
			decoded++;
		}
		CHECK(error == 0);
	}
	CHECK(decoded == kCount);
	CHECK(out.nSendPosition == 0 && out.nSentPosition == 0);

	out.Sock = 0;
	in.Sock = 0;
	close(sv[0]);
	close(sv[1]);
}

int main()
{
	TestProtocolSizes();
	TestItemSanc();
	TestItemAmountAndClear();
	TestVisualCodes();
	TestSubGuild();
	TestCombatHelpers();
	TestCarryCargoGrid();
	TestCarryBags();
	TestOutOfDomainInputs();
	TestStringAndChecksum();
	TestItemDate();
	TestRateLimit();
	TestMetrics();
	TestQuestItemStacking();
	TestMessageTable();
	TestReadMessageAligned();
	TestSockBufferCompactionAndFullReceive();
	TestSendBufferGrowthAndDrain();

	if (g_failures != 0)
	{
		std::fprintf(stderr, "w2pp_common_tests: %d falha(s).\n", g_failures);
		return 1;
	}

	std::printf("w2pp_common_tests: todos os testes passaram com sucesso.\n");
	return 0;
}
