/// @file sc_account.cpp
/// @brief Cenários de conta: login, personagens, saída, senha numérica, transferência, restart.
#include "Scenario.h"
#include "common/ItemEffect.h"
#include "core/Language.h"

using namespace sc;

namespace
{

/// Uma conta nova, conectada e com o login da conta feito (USER_SELCHAR).
Player& AtCharacterSelect()
{
	Player& p = Connect(NewAccount().c_str());
	SendAccountLogin(p);
	REQUIRE_MSG(p.User().Mode == USER_SELCHAR, "o login da conta não chegou a USER_SELCHAR (Mode %d)", p.User().Mode);
	return p;
}

int CountDB(short type)
{
	int n = 0;
	for (const Packet& r : DBRequests())
		n += r.Type() == type;
	return n;
}

void CreateCharacter(Player& p, int slot, const char* name, int cls)
{
	MSG_CreateCharacter m{};
	m.Type = _MSG_CreateCharacter;
	m.Slot = slot;
	std::strncpy(m.MobName, name, NAME_LENGTH - 1);
	m.MobClass = cls;
	p.Send(m);
}

void DeleteCharacter(Player& p, int slot, const char* name, const char* pass = "senha")
{
	MSG_DeleteCharacter m{};
	m.Type = _MSG_DeleteCharacter;
	m.Slot = slot;
	std::strncpy(m.MobName, name, NAME_LENGTH - 1);
	std::strncpy(m.Password, pass, ACCOUNTPASS_LENGTH - 1);
	p.Send(m);
}

void SendNumeric(Player& p, const char* token, bool change = false)
{
	MSG_AccountSecure m{};
	m.Type = _MSG_AccountSecure;
	std::strncpy(m.NumericToken, token, sizeof(m.NumericToken) - 1);
	m.ChangeNumeric = change ? 1 : 0;
	p.Send(m);
}

void SendSignal(Player& p, short type)
{
	MSG_STANDARD m{};
	m.Type = type;
	p.Send(m);
}

}  // namespace

SCENARIO(account_wrong_password_closes)
{
	Player& p = Connect(NewAccount().c_str());
	SendAccountLogin(p, "errada");
	CHECK(p.SawMessage(_NN_Wrong_Password));
	CHECK(!p.Online());
}

SCENARIO(account_unknown_account_closes)
{
	Player& p = Connect("NAOEXISTE");
	SendAccountLogin(p);
	CHECK(p.SawMessage(_NN_No_Account_With_That_Name));
	CHECK(!p.Online());
}

/// A mesma conta de novo, com o personagem em jogo: a segunda conexão é recusada e fechada, a
/// primeira continua.
SCENARIO(account_already_playing_refused)
{
	Player& p = Login();
	Player& q = Connect(p.account.c_str());
	SendAccountLogin(q);
	CHECK(q.Got(_MSG_AlreadyPlaying));
	CHECK(!q.Online());
	CHECK_EQ(p.User().Mode, USER_PLAY);
}

/// O ciclo da tela de personagens: criar (com as recusas do nome e da vaga ocupada), entrar no
/// campo de treino, sair para a tela (grava pelo _MSG_DBSaveMob) e apagar.
SCENARIO(account_create_login_logout_delete)
{
	Player& p = AtCharacterSelect();

	const int before = CountDB(_MSG_DBCreateCharacter);
	CreateCharacter(p, 0, "ab", 2);	// nome curto: recusado no TMSrv, sem ir ao DBSrv
	CHECK(p.Got(_MSG_NewCharacterFail));
	CHECK_EQ(CountDB(_MSG_DBCreateCharacter), before);
	CHECK_EQ(p.User().Mode, USER_SELCHAR);

	p.Clear();
	CreateCharacter(p, 0, "CenNovo", 2);
	const Packet* cnf = p.Last(_MSG_CNFNewCharacter);
	REQUIRE_MSG(cnf, "sem _MSG_CNFNewCharacter");
	CHECK(std::strncmp(cnf->As<MSG_CNFNewCharacter>().SelChar.MobName[0], "CenNovo", NAME_LENGTH) == 0);
	CHECK_EQ(p.User().Mode, USER_SELCHAR);

	p.Clear();
	CreateCharacter(p, 0, "CenOutro", 1);	// vaga ocupada: o DBSrv recusa
	CHECK(p.Got(_MSG_NewCharacterFail));
	CHECK_EQ(p.User().Mode, USER_SELCHAR);

	SendCharacterLogin(p, 0);
	REQUIRE_MSG(p.User().Mode == USER_PLAY, "o personagem criado não entrou (Mode %d)", p.User().Mode);
	CHECK_EQ(p.MOB().Class, 2);
	CHECK(std::abs(p.X() - 2112) <= 3 && std::abs(p.Y() - 2042) <= 3);

	const int saves = CountDB(_MSG_DBSaveMob);
	p.Clear();
	SendSignal(p, _MSG_CharacterLogout);
	CHECK(p.Got(_MSG_CNFCharacterLogout));
	CHECK_EQ(p.User().Mode, USER_SELCHAR);
	CHECK_EQ(CountDB(_MSG_DBSaveMob), saves + 1);

	p.Clear();
	DeleteCharacter(p, 0, "OutroNome");	// nome que não é o da vaga
	CHECK(p.Got(_MSG_DeleteCharacterFail));
	p.Clear();
	DeleteCharacter(p, 0, "CenNovo");
	const Packet* del = p.Last(_MSG_CNFDeleteCharacter);
	REQUIRE_MSG(del, "sem _MSG_CNFDeleteCharacter");
	CHECK_EQ(del->As<MSG_CNFDeleteCharacter>().SelChar.MobName[0][0], 0);
	CHECK_EQ(p.User().Mode, USER_SELCHAR);
}

/// Sair e voltar: o que mudou em jogo volta da base (o _MSG_SavingQuit do CloseUser).
SCENARIO(account_relogin_keeps_state)
{
	Char c;
	c.coin = 12345;
	c.carry.push_back({ 5, Item(413, EF_AMOUNT, 3) });
	Player& p = Login(c);
	p.MOB().Coin = 777;
	p.MOB().Carry[5].stEffect[0].cValue = 2;
	Player& q = Relogin(p);
	CHECK_EQ(q.MOB().Coin, 777);
	CHECK_EQ(q.MOB().Carry[5].sIndex, 413);
	CHECK_EQ(BASE_GetItemAmount(&q.MOB().Carry[5]), 2);
}

/// A senha numérica: a primeira define, a errada é recusada, a certa passa; trocar depois de
/// conferida. O TMSrv só repassa ao DBSrv e devolve o sinal.
SCENARIO(account_numeric_password)
{
	Player& p = AtCharacterSelect();
	SendNumeric(p, "123456");
	CHECK(p.Got(_MSG_AccountSecure));
	p.Clear();
	SendNumeric(p, "999999");
	CHECK(p.Got(_MSG_AccountSecureFail));
	CHECK(!p.Got(_MSG_AccountSecure));
	p.Clear();
	SendNumeric(p, "123456");
	CHECK(p.Got(_MSG_AccountSecure));
	p.Clear();
	SendNumeric(p, "654321", true);
	CHECK(p.Got(_MSG_AccountSecure));
	p.Clear();
	SendNumeric(p, "123456");
	CHECK(p.Got(_MSG_AccountSecureFail));
}

/// A transferência de personagem: com o TransperCharacter ligado o pedido vai ao DBSrv e a resposta
/// volta ao cliente, com a tela de personagens de novo; desligado, nada sai.
SCENARIO(account_transfer_request)
{
	Player& p = AtCharacterSelect();
	MSG_ReqTransper m{};
	m.Type = _MSG_ReqTransper;
	m.Slot = 0;
	std::strncpy(m.OldName, "Velho", NAME_LENGTH - 1);
	std::strncpy(m.NewName, "Novo", NAME_LENGTH - 1);

	TransperCharacter = 0;
	const int before = CountDB(_MSG_ReqTransper);
	p.Send(m);
	CHECK_EQ(CountDB(_MSG_ReqTransper), before);
	CHECK(!p.Got(_MSG_ReqTransper));

	TransperCharacter = 1;
	p.Send(m);
	CHECK_EQ(CountDB(_MSG_ReqTransper), before + 1);
	const Packet* r = p.Last(_MSG_ReqTransper);
	REQUIRE_MSG(r, "a resposta da transferência não voltou ao cliente");
	CHECK_EQ(r->As<MSG_ReqTransper>().Result, 4);
	CHECK_EQ(p.User().Mode, USER_SELCHAR);
}

/// O log do cliente só vai para o log do servidor: sem resposta, e o jogador continua.
SCENARIO(account_message_log_is_silent)
{
	Player& p = Login();
	MSG_MessageLog m{};
	m.Type = _MSG_MessageLog;
	std::strncpy(m.String, "teste\x01\x02 do cenario", sizeof(m.String) - 1);
	p.Clear();
	p.Send(m);
	CHECK_EQ(static_cast<int>(p.inbox.size()), 0);
	CHECK_EQ(p.User().Mode, USER_PLAY);
}

/// Morto, o restart volta com HP 2 ao ponto de volta (o campo de treino, para o mortal novo).
SCENARIO(account_restart_after_death)
{
	Player& p = Login();
	p.Teleport(2150, 2100);
	p.MOB().CurrentScore.Hp = 0;
	p.Clear();
	SendSignal(p, _MSG_Restart);
	CHECK_EQ(p.MOB().CurrentScore.Hp, 2);
	CHECK(p.Got(_MSG_Action, [](const Packet& a) { return a.As<MSG_Action>().Effect == 1; }));
	CHECK_MSG(std::abs(p.X() - 2112) <= 3 && std::abs(p.Y() - 2042) <= 3, "voltou para %d,%d", p.X(), p.Y());
	CHECK(p.Got(_MSG_UpdateScore));
}
