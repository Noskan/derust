#pragma once

/// @file Scenario.h
/// @brief Harness de cenários do TMSrv (docs/TESTES.md, T1): o servidor inteiro (`tmsrv_core`)
///        dentro do processo de teste, com o mundo real da árvore montada de data/.
///
/// O jogador entra por um socket local de verdade (CUser::AcceptUser) e manda os pacotes que o
/// cliente mandaria; o que o servidor envia é decifrado pelo próprio CPSock::ReadMessage e fica na
/// caixa de entrada do jogador. O DBSrv é um socketpair: os pedidos do TMSrv (login, entrada do
/// personagem, criação, gravação) são respondidos por uma base em memória, que guarda o personagem
/// entre a saída e a volta. O relógio é virtual (W2ClockSetVirtual): `Step` anda o relógio e dispara
/// os timers do laço de eventos (meio segundo e 12 segundos) na mesma ordem do servidor. O sorteio
/// (W2Rand) é o do servidor, com a semente fixada por cenário.
///
/// Cada cenário roda num processo filho (fork) do mundo carregado, então nada do que um cenário
/// faz chega ao outro.

#include <cstdint>
#include <cstring>
#include <functional>
#include <string>
#include <vector>

#include "common/Basedef.h"
#include "core/Server.h"

namespace sc
{

// ---------------------------------------------------------------------------------------------
// Pacotes
// ---------------------------------------------------------------------------------------------

/// @brief Uma mensagem decifrada que o servidor mandou (ao jogador ou ao DBSrv).
struct Packet
{
	std::vector<char> bytes;

	short Type() const;
	int Size() const { return static_cast<int>(bytes.size()); }

	/// @brief A mensagem como `T`. Uma mensagem menor que `T` (pacote de tamanho variável) vem
	///        completada com zeros.
	template <class T> T As() const
	{
		T out{};
		std::memcpy(&out, bytes.data(), bytes.size() < sizeof(T) ? bytes.size() : sizeof(T));
		return out;
	}
};

using PacketFilter = std::function<bool(const Packet&)>;

// ---------------------------------------------------------------------------------------------
// Personagens
// ---------------------------------------------------------------------------------------------

/// @brief Personagem montado para o DBSrv falso entregar no login, a partir do BaseMob da classe
///        (como o DBSrv cria um personagem novo).
struct Char
{
	int cls = 0;			///< 0 TK, 1 FM, 2 BM, 3 HT
	int level = 1;			///< nível mostrado no jogo (BaseScore.Level + 1); a EXP é a do início do nível
	int x = -1, y = -1;		///< posição depois do login (-1: onde o servidor põe)
	int coin = -1;			///< -1: o do BaseMob
	bool gm = false;		///< nível 1000 (os comandos de GM conferem CurrentScore.Level >= 1000)
	bool emptyCarry = false;///< começa com o inventário vazio (fora o que vem em `carry`)
	std::string name;		///< vazio: nome gerado a partir da conta
	std::vector<std::pair<int, STRUCT_ITEM>> equip;	///< (vaga, item) por cima do BaseMob
	std::vector<std::pair<int, STRUCT_ITEM>> carry;	///< (vaga, item) por cima do BaseMob
	/// Ajuste final no STRUCT_MOB e no STRUCT_MOBEXTRA antes de ir para o "DBSrv".
	std::function<void(STRUCT_MOB&, STRUCT_MOBEXTRA&)> edit;
};

/// @brief Um item simples: índice, e até três efeitos (efeito, valor).
STRUCT_ITEM Item(int index, int ef1 = 0, int ev1 = 0, int ef2 = 0, int ev2 = 0, int ef3 = 0, int ev3 = 0);

/// @brief Índice do item pelo nome no ItemList do servidor (-1 se não há). Nomes repetidos: o
///        primeiro.
int ItemByName(const char* name);

// ---------------------------------------------------------------------------------------------
// Jogador
// ---------------------------------------------------------------------------------------------

class Player
{
public:
	int id = 0;					///< índice em pUser/pMob (o ClientID do jogador)
	std::string account;
	int fd = -1;				///< a ponta do "cliente" da conexão

	CUser& User() const;
	CMob& Mob() const;
	STRUCT_MOB& MOB() const;
	int X() const;
	int Y() const;
	bool Online() const;		///< ainda conectado (pUser[id].Mode != USER_EMPTY)

	/// @brief Manda um pacote do cliente: preenche Size, ID e ClientTick (o relógio do cliente é
	///        o virtual) e entrega ao ProcessClientMessage, como o NET_READ do laço de eventos.
	///        Depois, Pump(). O Type é o do pacote.
	void Send(void* msg, int size);
	template <class T> void Send(T& msg) { Send(&msg, static_cast<int>(sizeof(T))); }
	/// @brief Um MSG_STANDARDPARM (Parm) ou MSG_STANDARDPARM2 (Parm1, Parm2).
	void SendParm(short type, int parm);
	void SendParm2(short type, int parm1, int parm2);

	// Caixa de entrada: tudo o que o servidor mandou a este jogador, na ordem.
	std::vector<Packet> inbox;
	void Clear() { inbox.clear(); }
	/// @brief As mensagens do tipo (e do filtro), na ordem; não tira da caixa.
	std::vector<Packet> All(short type, const PacketFilter& f = nullptr) const;
	/// @brief A última mensagem do tipo (e do filtro); nullptr se não há.
	const Packet* Last(short type, const PacketFilter& f = nullptr) const;
	bool Got(short type, const PacketFilter& f = nullptr) const { return Last(type, f) != nullptr; }
	/// @brief Os textos recebidos, na ordem: _MSG_MessagePanel (SendClientMessage) e
	///        _MSG_MessageChat (a fala de NPC do SendSay e o chat dos outros).
	std::vector<std::string> Texts() const;
	/// @brief Algum texto recebido contém `part`.
	bool SawText(const char* part) const;
	/// @brief Algum texto recebido é a mensagem `index` do Language.txt (com %s/%d, confere o
	///        maior trecho literal entre eles).
	bool SawMessage(int index) const;

	// Ações do cliente (os pacotes como o cliente monta).
	/// @brief Anda até (x, y) em passos de até 4 casas, cada um 1 s depois do anterior (o TMSrv
	///        recusa movimento a menos de 900 ms). Devolve false se o servidor corrigiu a posição.
	bool Walk(int x, int y);
	/// @brief Um ataque corpo a corpo (0x39D) no mob `target`; o relógio anda 1050 ms antes (com
	///        `wait` false, não anda: quem chama já esperou).
	void Attack(int target, int skill = -1, bool wait = true);
	/// @brief Ataca `target` até ele morrer (até `maxRounds` voltas), chegando perto antes.
	///        Devolve se o _MSG_CNFMobKill do abate chegou (e o copia em `kill`).
	bool Kill(int target, Packet* kill = nullptr, int maxRounds = 90);
	/// @brief Chat normal (_MSG_MessageChat).
	void Say(const char* text);
	/// @brief Comando de chat/GM (_MSG_MessageWhisper com o nome do comando e o argumento).
	void Command(const char* name, const char* arg = "");
	/// @brief Usa o item da vaga do inventário (`slot` 0..63, tipo 1) no alvo da vaga `dest`.
	void UseItem(int slot, int destType = 0, int destPos = 0, int x = 0, int y = 0);
	/// @brief Move um item entre vagas (_MSG_TradingItem). Tipos: 0 Equip, 1 Carry, 2 Cargo.
	void MoveItem(int srcType, int srcPos, int dstType, int dstPos);
	/// @brief Clique num NPC (_MSG_Quest) com Parm2.
	void ClickNpc(int npc, int parm2 = 0);
	/// @brief Abre a loja do NPC (_MSG_REQShopList).
	void OpenShop(int npc);
	/// @brief Compra da loja do NPC o item da vaga `shopSlot` para a vaga `carryPos`.
	void Buy(int npc, int shopSlot, int carryPos);
	/// @brief Vende ao NPC o item da vaga `carryPos`.
	void Sell(int npc, int carryPos);
	/// @brief Teleporta pelo DoTeleport do servidor (o que um portal ou /tele fazem) para (x, y) ou,
	///        se lá não houver casa livre, para a mais perto até 8 casas; senão interrompe o cenário.
	void Teleport(int x, int y);
	/// @brief O mesmo, sem interromper: devolve se chegou.
	bool TryTeleport(int x, int y);

	/// @brief Primeira vaga livre do inventário (-1 se cheio), contando as bolsas.
	int FreeCarry() const;
	/// @brief Vaga do inventário com o item `index` (-1 se não há).
	int FindCarry(int index) const;
};

// ---------------------------------------------------------------------------------------------
// Mundo
// ---------------------------------------------------------------------------------------------

/// @brief Entra com um personagem: conta nova na base falsa, login da conta, login do personagem
///        (os pedidos ao DBSrv passam pelo servidor de verdade) e, com `c.x`/`c.y`, teleporte.
///        Falha o cenário se não chegar a USER_PLAY.
Player& Login(const Char& c = Char());

/// @brief Só a conexão aceita, antes do login (para os cenários de conta).
Player& Connect(const char* account = nullptr);

/// @brief Uma conta nova na base falsa, sem personagem (senha "senha"); devolve o nome. Para os
///        cenários de conta, com Connect, SendAccountLogin e SendCharacterLogin.
std::string NewAccount();

/// @brief O _MSG_AccountLogin da conta do jogador (o Login faz este passo e o seguinte).
void SendAccountLogin(Player& p, const char* pass = "senha");

/// @brief O _MSG_CharacterLogin da vaga.
void SendCharacterLogin(Player& p, int slot = 0);

/// @brief Sai pelo CloseUser (grava pelo _MSG_SavingQuit na base falsa, como a saída do cliente).
void Logout(Player& p);

/// @brief Sai e entra de novo com o mesmo personagem, como volta da base falsa.
Player& Relogin(Player& p);

/// @brief Anda o relógio virtual `ms` milissegundos, disparando os timers do servidor no caminho,
///        e depois Pump().
void Step(unsigned ms);

/// @brief Esvazia os buffers de envio do servidor e lê tudo o que chegou aos jogadores e ao DBSrv
///        (que responde aos pedidos).
void Pump();

/// @brief Mobs vivos com o nome (MOB.MobName) até `radius` casas de (x, y), do mais perto ao mais
///        longe. `radius` < 0: o mapa todo.
std::vector<int> FindMobs(const char* name, int x = 0, int y = 0, int radius = -1);
/// @brief O mob mais perto com o nome, ou 0.
int FindMob(const char* name, int x = 0, int y = 0, int radius = -1);
/// @brief NPC (Merchant != 0) com o nome, ou 0.
int FindNpc(const char* name);
/// @brief O que o cliente faz ao clicar no NPC (TMFieldScene::MouseClick_NPC).
enum class Click
{
	None,		// o cliente não manda nada ao servidor (ou só abre uma janela dele)
	Shop,
	Cargo,
	SkillMaster,
	Quest,
	Challenge,
	Panel,		// janela do próprio cliente (composição, missão, voo)
};

/// @brief O clique do cliente no NPC, pelo tipo que ele vê (`Score.Merchant & 0xF` do CreateMob), pela
///        cabeça e pela região do mapa (a do jogador ao lado do NPC).
Click ClientClick(int npc);

/// @brief Chave estável de um mob para os casos das varreduras: o nome (espaços viram _) e o
///        índice do gerador do NPCGener (`Hefesto.1203`). O índice do pMob muda entre rodadas.
std::string MobKey(int mob);

/// @brief Os pedidos que o TMSrv mandou ao DBSrv, na ordem.
const std::vector<Packet>& DBRequests();

/// @brief Fixa a hora de parede do relógio virtual (segundos desde 1970, UTC).
void SetWallClock(time_t wall);

/// @brief Semente do W2Rand.
void Seed(unsigned int seed);

// ---------------------------------------------------------------------------------------------
// Execução (Runner.cpp)
// ---------------------------------------------------------------------------------------------

using ScenarioFn = void (*)();

struct Registrar
{
	Registrar(const char* name, const char* file, ScenarioFn fn, bool sweep = false);
};

/// @brief Falha do cenário (continua até o fim, como o CHECK dos outros testes).
void Fail(const char* file, int line, const char* fmt, ...) W2_PRINTF_FORMAT(3, 4);
/// @brief Falha que interrompe o cenário (o processo filho sai).
[[noreturn]] void Abort(const char* file, int line, const char* fmt, ...) W2_PRINTF_FORMAT(3, 4);
/// @brief Linha de registro do cenário (sai no relatório só se o cenário falhar, ou com -v).
void Note(const char* fmt, ...) W2_PRINTF_FORMAT(1, 2);

/// @brief Falha de um caso da varredura (SWEEP). O `id` é estável entre rodadas (o índice do item,
///        o nome e a posição do NPC...), sem espaços: `<varredura>/<id>` é o que o
///        tests/scenario/known_failures.txt lista. A varredura continua.
void CaseFail(const std::string& id, const char* fmt, ...) W2_PRINTF_FORMAT(2, 3);
/// @brief Conta um caso conferido (o relatório mostra quantos).
void CaseRan();

/// @brief Usado pelo harness (Harness.cpp): carrega o mundo uma vez, no processo do runner.
void InitWorld();
/// @brief Usado pelo runner no processo filho, antes do cenário.
void BeginScenario(const char* name);

}  // namespace sc

#define SC_CAT2(a, b) a##b
#define SC_CAT(a, b) SC_CAT2(a, b)

/// Um cenário: `SCENARIO(nome) { ... }`. O nome aparece no relatório e no filtro da linha de comando.
#define SCENARIO(name)                                                         \
	static void SC_CAT(scenario_, name)();                                       \
	static ::sc::Registrar SC_CAT(registrar_, name)(#name, __FILE__, &SC_CAT(scenario_, name)); \
	static void SC_CAT(scenario_, name)()

/// Uma varredura (docs/TESTES.md, T3): `SWEEP(nome) { ... }`, um caso por entrada dos dados, com
/// CASE_CHECK. Roda só com --sweep, e as falhas dos casos são comparadas com as conhecidas.
#define SWEEP(name)                                                            \
	static void SC_CAT(sweep_, name)();                                          \
	static ::sc::Registrar SC_CAT(registrar_, name)(#name, __FILE__, &SC_CAT(sweep_, name), true); \
	static void SC_CAT(sweep_, name)()

#define CASE_CHECK(id, cond, ...) \
	do { if (!(cond)) ::sc::CaseFail(id, __VA_ARGS__); } while (0)

#define CHECK(cond) \
	do { if (!(cond)) ::sc::Fail(__FILE__, __LINE__, "%s", #cond); } while (0)
#define CHECK_MSG(cond, ...) \
	do { if (!(cond)) ::sc::Fail(__FILE__, __LINE__, __VA_ARGS__); } while (0)
#define REQUIRE(cond) \
	do { if (!(cond)) ::sc::Abort(__FILE__, __LINE__, "%s", #cond); } while (0)
#define REQUIRE_MSG(cond, ...) \
	do { if (!(cond)) ::sc::Abort(__FILE__, __LINE__, __VA_ARGS__); } while (0)
#define CHECK_EQ(a, b)                                                                              \
	do {                                                                                            \
		const long long sc_a_ = static_cast<long long>(a), sc_b_ = static_cast<long long>(b);       \
		if (sc_a_ != sc_b_) ::sc::Fail(__FILE__, __LINE__, "%s == %s (%lld != %lld)", #a, #b, sc_a_, sc_b_); \
	} while (0)
