#pragma once

/// @file Bot.h
/// @brief Um jogador de mentira (docs/TESTES.md, B4): conecta no TMSrv como o cliente, com a cifra do
///        CPSock, e joga sozinho pelo que os pacotes contam. Muitos bots rodam num processo só, num
///        laço de poll (Main.cpp); o par de cada bot (Plan::buddy) é guiado pelo bot de índice par nas
///        ações a dois (troca, grupo, item disputado).

#include <deque>
#include <map>
#include <memory>
#include <random>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

#include "common/Basedef.h"
#include "common/CPSock.h"
#include "Plan.h"
#include "World.h"

namespace lb
{

using Ms = long long;

/// @brief Milissegundos de um relógio monotônico.
Ms NowMs();

struct Options
{
	std::string host = "127.0.0.1";
	int port = 8281;
	bool races = true;			///< provocar as corridas da B4
	bool sourceNet = true;		///< cada bot conecta de um IP de origem seu (127.10.x.y)
	bool verbose = false;
};

/// @brief O que um bot fez. O runner soma tudo no relatório.
struct Stats
{
	std::map<std::string, long long> count;		///< ações (logins, kills, buys, trades...)
	std::map<std::string, long long> races;		///< corridas provocadas, por tipo
	std::map<std::string, long long> refusals;	///< recusas que o bot viu na tela (nome _NN_)
	std::vector<std::string> notes;				///< as primeiras ocorrências estranhas, para depurar
	void Note(const std::string& s)
	{
		if (notes.size() < 40)
			notes.push_back(s);
	}
};

/// @brief Um mob ou jogador à vista (CreateMob).
struct Seen
{
	int x = 0, y = 0;
	std::string name;
	int hp = 0, maxHp = 0, level = 0;
};

/// @brief Um item no chão à vista (CreateItem).
struct Ground
{
	int x = 0, y = 0;
	STRUCT_ITEM item{};
};

class Fleet;

class Bot
{
public:
	Bot(const Plan& plan, const World& world, Fleet& fleet, const Options& opt, unsigned seed);
	~Bot();
	Bot(const Bot&) = delete;
	Bot& operator=(const Bot&) = delete;

	int Fd() const { return fd_; }
	short PollEvents() const;
	void OnPoll(short revents, Ms now);
	void Tick(Ms now);

	/// @brief Começa a sair: logout do personagem e fecha. Done() quando terminou.
	void BeginStop(Ms now);
	bool Done() const { return phase_ == Phase::Done; }
	/// @brief Quando conectar pela primeira vez (o runner espalha os logins).
	void StartAt(Ms t) { reconnectAt_ = t; }
	bool Playing() const { return phase_ == Phase::Playing; }

	const Plan& plan() const { return plan_; }
	Stats stats;

	/// @brief O inventário que o bot viu no fim (depois do 0x116 do logout final).
	bool snapshot = false;
	STRUCT_ITEM finalCarry[MAX_CARRY]{};
	STRUCT_ITEM finalEquip[MAX_EQUIP]{};
	int finalCoin = 0;

private:
	enum class Phase
	{
		Offline,
		Connecting,
		WaitAccount,
		WaitSecure,
		WaitChar,
		Playing,
		WaitLogout,
		SelChar,
		Done,
	};
	enum class Act
	{
		None,
		Hunt,
		Shop,
		Drop,
		Combine,
		Refine,
		Scroll,
		Chat,
		Joint,		///< o bot par guia a ação a dois
		Led,		///< o bot ímpar sendo guiado pelo par
	};
	enum class Joint
	{
		Trade,
		TradeConfirmCancel,
		TradeDisconnect,
		Party,
		PickupRace,
	};

	// Rede
	void Connect(Ms now);
	void Close(Ms now, Ms reconnectIn, bool deliberate);
	void Send(void* msg, int size, Ms now);
	void Flush();
	unsigned ServerTick(Ms now) const;
	void Handle(const char* msg, int size, Ms now);
	void HandlePlay(const MSG_STANDARD* h, const char* msg, int size, Ms now);
	void Refusal(const char* text);

	// Pacotes
	void SendAccountLogin(Ms now);
	void SendCharacterLogin(Ms now);
	void SendSignal(short type, Ms now);
	void SendMove(int x, int y, Ms now);
	void SendAttack(int target, Ms now);
	void SendUseItem(int slot, int destType, int destPos, Ms now);
	void SendTrade(int opponent, const std::vector<int>& slots, int money, bool check, Ms now);
	void SendGetItem(int itemId, const Ground& g, int slot, Ms now);
	void SendDrop(int slot, Ms now);
	void SendCombine(short type, const std::vector<int>& slots, Ms now);
	void SendChat(const std::string& text, Ms now);
	void SendWhisper(const std::string& to, const std::string& text, Ms now);

	// Jogo
	void Play(Ms now);
	void ChooseActivity(Ms now);
	void Hunt(Ms now);
	void Shop(Ms now);
	void Drop(Ms now);
	void Combine(Ms now);
	void Refine(Ms now);
	void Scroll(Ms now);
	void Chat(Ms now);
	void RunJoint(Ms now);
	void EndJoint(Ms now, const char* outcome);
	void Lead(Bot& follower, Ms now);
	void Release();
	void GoTo(int x, int y);
	void Halt();
	bool Walking() const { return !route_.empty(); }
	int Dist(int x, int y) const;
	int FindCarry(int index, int from = 0) const;
	std::vector<int> FindCarryAll(int index) const;
	int FreeCarry(int skip = -1) const;
	int FreeCarryCount() const;
	int SellableLoot() const;
	int UnsellableLoot() const;
	int CountCarry(int index) const;
	int Rand(int n) { return n > 0 ? static_cast<int>(rng_() % static_cast<unsigned>(n)) : 0; }
	void Count(const char* what, long long n = 1) { stats.count[what] += n; }
	/// O pacote, se a conta é a de LOADBOT_TRACE (para depurar um bot só; vai para o stderr).
	void Trace(const char* dir, const MSG_STANDARD* h, int size, Ms now) const;
	void Finish(Ms now) { act_ = Act::None; nextChoice_ = now + 300 + Rand(700); }
	const char* ActName() const
	{
		static const char* const kNames[] = { "nada", "caça", "loja", "chão", "composição", "refino", "pergaminho",
			"chat", "a dois (guia)", "a dois (guiado)" };
		return kNames[static_cast<int>(act_)];
	}

	const Plan plan_;
	const World& world_;
	Fleet& fleet_;
	const Options& opt_;
	std::mt19937 rng_;

	// Conexão
	CPSock sock_;
	int fd_ = -1;
	Phase phase_ = Phase::Offline;
	Ms phaseDeadline_ = 0;
	Ms reconnectAt_ = 0;
	long long clockDelta_ = 0;
	bool clockSynced_ = false;
	bool stopping_ = false;
	short lastSent_[4]{};

	// Personagem
	int id_ = 0;
	int x_ = 0, y_ = 0;
	int hp_ = 1, maxHp_ = 1, level_ = 1;
	int coin_ = 0;
	int speed_ = 1;
	bool dead_ = false;
	Ms deadAt_ = 0, restartAt_ = 0;
	STRUCT_ITEM carry_[MAX_CARRY]{};
	STRUCT_ITEM equip_[MAX_EQUIP]{};
	std::unordered_map<int, Seen> mobs_;
	std::unordered_map<int, Ground> ground_;
	int partyLeader_ = 0;		///< id do líder do grupo em que o bot está (0: nenhum)
	int partyInvite_ = 0;		///< o último convite recebido (id do líder)
	int tradeFrom_ = 0;			///< quem abriu troca com o bot
	bool tradeCheck_ = false;	///< recebeu o _MSG_CNFCheck
	bool tradeClosed_ = false;	///< recebeu o _MSG_QuitTrade
	int combineResult_ = -1;	///< Parm do último _MSG_CombineComplete
	bool shopOpen_ = false;
	int dropSlot_ = -1;			///< vaga do último item largado (até o CNFDropItem)
	int dropItem_ = 0;			///< item largado esperando aparecer no chão

	// Movimento e combate
	std::deque<std::pair<int, int>> route_;
	Ms nextMove_ = 0, nextAttack_ = 0, nextPotion_ = 0;
	int target_ = 0;
	Ms targetSince_ = 0;
	std::unordered_map<int, Ms> ignore_;	///< alvos abandonados até a hora

	// Atividade
	Act act_ = Act::None;
	int step_ = 0;
	Ms stepAt_ = 0;			///< quando o passo atual começou
	Ms actUntil_ = 0;		///< fim da atividade (caça)
	Ms nextChoice_ = 0;
	int shop_ = -1, shopPos_ = 0, shopNpc_ = 0, buys_ = 0;
	int sellSlot_ = -1, soldThisVisit_ = 0;
	int groundId_ = 0;
	Ground groundItem_{};
	bool racing_ = false;

	// Ação a dois
	Bot* led_ = nullptr;	///< no par: o ímpar guiado; no ímpar: o par que guia
	Joint joint_ = Joint::Trade;
};

/// @brief Os bots do processo, para o par achar o outro.
class Fleet
{
public:
	std::vector<std::unique_ptr<Bot>> bots;
	int first = 0;
	Bot* Get(int index)
	{
		const int i = index - first;
		return i >= 0 && i < static_cast<int>(bots.size()) ? bots[i].get() : nullptr;
	}
};

}  // namespace lb
