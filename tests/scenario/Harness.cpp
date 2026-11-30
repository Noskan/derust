/// @file Harness.cpp
/// @brief Implementação do harness de cenários (Scenario.h): mundo, jogadores, DBSrv falso,
///        relógio virtual e as ações do cliente.
#include "Scenario.h"

#include <arpa/inet.h>
#include <fcntl.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#include <algorithm>
#include <cstdarg>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <memory>

#include "common/CPSock.h"
#include "common/EventLoop.h"
#include "core/CReadFiles.h"
#include "net/GetFunc.h"
#include "net/NetGuard.h"
#include "net/ProcessClientMessage.h"
#include "net/ProcessDBMessage.h"
#include "net/SendFunc.h"
#include "systems/CCastleZakum.h"

namespace sc
{

namespace
{

// O relógio começa acima do SKIPCHECKTICK (235543242), para o ClientTick de um pacote nunca cair
// nele, e longe das contas com `CurrentTime - 120000` do _MSG_Action e do _MSG_Attack.
constexpr unsigned int kStartTick = 300000000u;
// Segunda-feira, 2026-11-30 10:00 UTC: fora da guerra de castelo e dos eventos de domingo.
constexpr time_t kStartWall = 1796032800;
constexpr unsigned kSecTimerMs = 500;		// TIMER_SEC (core/Main.cpp)
constexpr unsigned kMinTimerMs = 12000;		// TIMER_MIN

const char* const kClassFile[4] = { "TK", "FM", "BM", "HT" };

/// Lê e decifra o que chega por um socket com o CPSock do servidor (Init = 1: sem o INITCODE).
struct Reader
{
	CPSock sock;
	bool closed = false;

	explicit Reader(int fd)
	{
		sock.Sock = static_cast<unsigned int>(fd);
		sock.Init = 1;
	}
	~Reader() { sock.Sock = 0; }	// o fd é do harness; o destrutor do CPSock só libera os buffers

	void Drain(std::vector<Packet>& out, const char* who)
	{
		for (;;)
		{
			const int rest = RECV_BUFFER_SIZE - sock.nRecvPosition;
			if (rest <= 0)
				break;
			const ssize_t n = recv(static_cast<int>(sock.Sock), sock.pRecvBuffer + sock.nRecvPosition, rest, MSG_DONTWAIT);
			if (n == 0)
				closed = true;
			if (n <= 0)
				break;
			sock.nRecvPosition += static_cast<int>(n);
			for (;;)
			{
				int error = 0, errorType = 0;
				char* msg = sock.ReadMessage(&error, &errorType);
				if (error == 2)
					Abort(__FILE__, __LINE__, "%s: cabeçalho inválido no que o servidor mandou (%d)", who, errorType);
				if (!msg)
					break;
				if (error == 1)
					Abort(__FILE__, __LINE__, "%s: checksum errado numa mensagem do servidor", who);
				unsigned short size;
				std::memcpy(&size, msg, sizeof(size));
				Packet p;
				p.bytes.assign(msg, msg + size);
				out.push_back(std::move(p));
			}
			sock.RefreshRecvBuffer();
		}
	}
};

/// Personagem guardado na base falsa.
struct StoredChar
{
	bool used = false;
	STRUCT_MOB mob{};
	STRUCT_MOBEXTRA extra{};
	STRUCT_AFFECT affect[MAX_AFFECT]{};
	unsigned char shortSkill[16]{};
};

struct StoredAccount
{
	std::string pass = "senha";
	std::string numeric;	///< a senha numérica (vazia: ainda não definida)
	bool numericOk = false;	///< SecurePass do CFileDB: a numérica já foi conferida nesta sessão
	StoredChar chars[MOB_PER_ACCOUNT];
	STRUCT_ITEM cargo[MAX_CARGO]{};
	int cargoCoin = 0;
	bool playing = false;
	unsigned int mac[4]{};	///< o do último login
};

struct State
{
	int listenFd = -1;
	sockaddr_un listenAddr{};
	int dbPeerFd = -1;
	std::unique_ptr<Reader> db;
	std::vector<Packet> dbRequests;
	std::map<std::string, StoredAccount> accounts;
	std::vector<std::unique_ptr<Player>> players;
	std::map<int, std::unique_ptr<Reader>> clients;	// conn -> leitor
	unsigned long long nowMs = 0, nextSec = kSecTimerMs, nextMin = kMinTimerMs;
	unsigned int nextIp = 0;
	int accountSerial = 0;
	STRUCT_MOB baseMob[4]{};
	bool inScenario = false;
};

State g;

void SetBuffers(int fd)
{
	int size = 4 << 20;
	setsockopt(fd, SOL_SOCKET, SO_SNDBUF, &size, sizeof(size));
	setsockopt(fd, SOL_SOCKET, SO_RCVBUF, &size, sizeof(size));
	fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
}

/// O socket de escuta e o socketpair do DBSrv são de cada processo: os cenários rodam em paralelo
/// em processos filhos, e um socket herdado do pai levaria a conexão de um para o outro.
void OpenSockets()
{
	if (g.listenFd >= 0)
		close(g.listenFd);
	if (g.dbPeerFd >= 0)
		close(g.dbPeerFd);
	if (DBServerSocket.Sock)
		close(static_cast<int>(DBServerSocket.Sock));

	int db[2];
	if (socketpair(AF_UNIX, SOCK_STREAM, 0, db) != 0)
		Abort(__FILE__, __LINE__, "socketpair do DBSrv");
	SetBuffers(db[0]);
	SetBuffers(db[1]);
	DBServerSocket.Sock = static_cast<unsigned int>(db[0]);
	DBServerSocket.nSendPosition = DBServerSocket.nSentPosition = 0;
	g.dbPeerFd = db[1];
	g.db = std::make_unique<Reader>(db[1]);

	// Socket Unix abstrato, um por processo.
	g.listenFd = socket(AF_UNIX, SOCK_STREAM, 0);
	g.listenAddr = sockaddr_un{};
	g.listenAddr.sun_family = AF_UNIX;
	std::snprintf(g.listenAddr.sun_path + 1, sizeof(g.listenAddr.sun_path) - 1, "w2scenario-%d", static_cast<int>(getpid()));
	if (bind(g.listenFd, reinterpret_cast<sockaddr*>(&g.listenAddr), sizeof(g.listenAddr)) != 0 || listen(g.listenFd, 16) != 0)
		Abort(__FILE__, __LINE__, "socket de escuta");
}

void ReplyDB(void* msg, int size)
{
	MSG_STANDARD* h = static_cast<MSG_STANDARD*>(msg);
	h->Size = static_cast<short>(size);
	ProcessDBMessage(static_cast<char*>(msg));
}

void ReplySignal(short type, int id, int parm = 0, bool withParm = false)
{
	MSG_STANDARDPARM m{};
	m.Type = type;
	m.ID = static_cast<short>(id);
	m.Parm = parm;
	ReplyDB(&m, withParm ? sizeof(MSG_STANDARDPARM) : sizeof(MSG_STANDARD));
}

void FillSel(STRUCT_SELCHAR& sel, const StoredAccount& acc)
{
	// Como o CFileDB::DBGetSelChar (sem o HomeTownY trocado pelo HomeTownX).
	sel = STRUCT_SELCHAR{};
	for (int i = 0; i < MOB_PER_ACCOUNT; i++)
	{
		if (!acc.chars[i].used)
			continue;
		const STRUCT_MOB& mob = acc.chars[i].mob;
		std::memcpy(sel.MobName[i], mob.MobName, NAME_LENGTH);
		std::memcpy(sel.Equip[i], mob.Equip, sizeof(mob.Equip));
		sel.Guild[i] = mob.Guild;
		sel.HomeTownX[i] = mob.HomeTownX;
		sel.HomeTownY[i] = mob.HomeTownY;
		sel.Score[i] = mob.CurrentScore;
		sel.Coin[i] = mob.Coin;
		sel.Exp[i] = mob.Exp;
	}
}

StoredAccount* AccountOf(const char* name)
{
	std::string key(name, strnlen(name, ACCOUNTNAME_LENGTH));
	auto it = g.accounts.find(key);
	return it == g.accounts.end() ? nullptr : &it->second;
}

StoredChar NewChar(int cls, const char* name)
{
	// Como o _MSG_DBCreateCharacter do DBSrv: BaseMob da classe, extra limpo, MORTAL.
	StoredChar c;
	c.used = true;
	c.mob = g.baseMob[cls];
	BASE_ClearMobExtra(&c.extra);
	c.extra.ClassMaster = MORTAL;
	c.extra.MortalFace = c.mob.Equip[0].sIndex;
	std::memset(c.shortSkill, -1, sizeof(c.shortSkill));
	std::memset(c.mob.MobName, 0, NAME_LENGTH);
	std::strncpy(c.mob.MobName, name, NAME_LENGTH - 1);
	return c;
}

/// Responde a um pedido do TMSrv ao DBSrv, como o CFileDB.
void AnswerDB(const Packet& p)
{
	const short type = p.Type();
	const int id = p.As<MSG_STANDARD>().ID;
	if (type == _MSG_DBAccountLogin)
	{
		const MSG_AccountLogin m = p.As<MSG_AccountLogin>();
		StoredAccount* acc = AccountOf(m.AccountName);
		if (!acc)
		{
			ReplySignal(_MSG_DBAccountLoginFail_Account, id);
			return;
		}
		if (acc->pass != std::string(m.AccountPass, strnlen(m.AccountPass, ACCOUNTPASS_LENGTH)))
		{
			ReplySignal(_MSG_DBAccountLoginFail_Pass, id);
			return;
		}
		if (acc->playing)
		{
			ReplySignal(_MSG_DBAlreadyPlaying, id);
			return;
		}
		static MSG_DBCNFAccountLogin cnf;
		cnf = MSG_DBCNFAccountLogin{};
		cnf.Type = _MSG_DBCNFAccountLogin;
		cnf.ID = static_cast<short>(id);
		FillSel(cnf.sel, *acc);
		std::memcpy(cnf.Cargo, acc->cargo, sizeof(cnf.Cargo));
		cnf.Coin = acc->cargoCoin;
		std::strncpy(cnf.AccountName, m.AccountName, ACCOUNTNAME_LENGTH - 1);
		acc->playing = true;
		std::memcpy(acc->mac, m.Mac, sizeof(acc->mac));
		ReplyDB(&cnf, sizeof(cnf));

		// Como o CFileDB: com uma conta só neste MAC, ela é a principal (sem isso o TMSrv deixa a
		// conta em OnlyTrade, que recusa ataque e drop).
		int sameMac = 0;
		for (auto& [key, other] : g.accounts)
			if (other.playing && std::memcmp(other.mac, m.Mac, sizeof(other.mac)) == 0)
				sameMac++;
		if (sameMac <= 1)
		{
			static MSG_DBCheckPrimaryAccount pa;
			pa = MSG_DBCheckPrimaryAccount{};
			pa.Type = _MSG_DBCheckPrimaryAccount;
			pa.ID = 0;
			std::memcpy(pa.Mac, m.Mac, sizeof(pa.Mac));
			std::strncpy(pa.AccountName, m.AccountName, ACCOUNTNAME_LENGTH - 1);
			ReplyDB(&pa, sizeof(pa));
		}
	}
	else if (type == _MSG_DBCharacterLogin)
	{
		const MSG_CharacterLogin m = p.As<MSG_CharacterLogin>();
		StoredAccount* acc = AccountOf(pUser[id].AccountName);
		if (!acc || m.Slot < 0 || m.Slot >= MOB_PER_ACCOUNT || !acc->chars[m.Slot].used)
		{
			ReplySignal(_MSG_DBCharacterLoginFail, id);
			return;
		}
		const StoredChar& c = acc->chars[m.Slot];
		static MSG_CNFCharacterLogin cnf;
		cnf = MSG_CNFCharacterLogin{};
		cnf.Type = _MSG_DBCNFCharacterLogin;
		cnf.ID = static_cast<short>(id);
		cnf.mob = c.mob;
		cnf.Slot = static_cast<unsigned short>(m.Slot);
		std::memcpy(cnf.ShortSkill, c.shortSkill, sizeof(cnf.ShortSkill));
		std::memcpy(cnf.affect, c.affect, sizeof(cnf.affect));
		cnf.mobExtra = c.extra;
		ReplyDB(&cnf, sizeof(cnf));
	}
	else if (type == _MSG_DBCreateCharacter)
	{
		const MSG_CreateCharacter m = p.As<MSG_CreateCharacter>();
		StoredAccount* acc = AccountOf(pUser[id].AccountName);
		char name[NAME_LENGTH + 1] = {};
		std::memcpy(name, m.MobName, NAME_LENGTH);
		bool taken = false;
		for (auto& [key, other] : g.accounts)
			for (auto& c : other.chars)
				if (c.used && strncasecmp(c.mob.MobName, name, NAME_LENGTH) == 0)
					taken = true;
		if (!acc || m.Slot < 0 || m.Slot >= MOB_PER_ACCOUNT || acc->chars[m.Slot].used || taken || m.MobClass < 0 || m.MobClass > 3)
		{
			ReplySignal(_MSG_DBNewCharacterFail, id);
			return;
		}
		acc->chars[m.Slot] = NewChar(m.MobClass, name);
		static MSG_CNFNewCharacter cnf;
		cnf = MSG_CNFNewCharacter{};
		cnf.Type = _MSG_DBCNFNewCharacter;
		cnf.ID = static_cast<short>(id);
		FillSel(cnf.SelChar, *acc);
		ReplyDB(&cnf, sizeof(cnf));
	}
	else if (type == _MSG_DBDeleteCharacter)
	{
		const MSG_DeleteCharacter m = p.As<MSG_DeleteCharacter>();
		StoredAccount* acc = AccountOf(pUser[id].AccountName);
		if (!acc || m.Slot < 0 || m.Slot >= MOB_PER_ACCOUNT || !acc->chars[m.Slot].used
			|| strncmp(acc->chars[m.Slot].mob.MobName, m.MobName, NAME_LENGTH) != 0)
		{
			ReplySignal(_MSG_DBDeleteCharacterFail, id);
			return;
		}
		acc->chars[m.Slot] = StoredChar{};
		static MSG_CNFDeleteCharacter cnf;
		cnf = MSG_CNFDeleteCharacter{};
		cnf.Type = _MSG_DBCNFDeleteCharacter;
		cnf.ID = static_cast<short>(id);
		FillSel(cnf.SelChar, *acc);
		ReplyDB(&cnf, sizeof(cnf));
	}
	else if (type == _MSG_SavingQuit || type == _MSG_DBSaveMob)
	{
		const MSG_SavingQuit* q = reinterpret_cast<const MSG_SavingQuit*>(p.bytes.data());
		if (p.Size() < static_cast<int>(sizeof(MSG_DBSaveMob)) && type == _MSG_DBSaveMob)
			Abort(__FILE__, __LINE__, "_MSG_DBSaveMob curto (%d)", p.Size());
		const MSG_DBSaveMob sv = p.As<MSG_DBSaveMob>();
		StoredAccount* acc = AccountOf(type == _MSG_SavingQuit ? q->AccountName : sv.AccountName);
		const int slot = type == _MSG_SavingQuit ? q->Slot : sv.Slot;
		if (acc && slot >= 0 && slot < MOB_PER_ACCOUNT && acc->chars[slot].used)
		{
			StoredChar& c = acc->chars[slot];
			if (type == _MSG_SavingQuit)
			{
				const MSG_SavingQuit s = p.As<MSG_SavingQuit>();
				c.mob = s.MOB;
				c.extra = s.extra;
				std::memcpy(c.affect, s.affect, sizeof(c.affect));
				std::memcpy(c.shortSkill, s.ShortSkill, sizeof(c.shortSkill));
				std::memcpy(acc->cargo, s.Cargo, sizeof(acc->cargo));
				acc->cargoCoin = s.Coin;
			}
			else
			{
				c.mob = sv.MOB;
				c.extra = sv.extra;
				std::memcpy(c.affect, sv.affect, sizeof(c.affect));
				std::memcpy(c.shortSkill, sv.ShortSkill, sizeof(c.shortSkill));
				std::memcpy(acc->cargo, sv.Cargo, sizeof(acc->cargo));
				acc->cargoCoin = sv.Coin;
			}
		}
		if (type == _MSG_SavingQuit)
		{
			if (acc)
				acc->playing = false;
			ReplySignal(_MSG_DBCNFAccountLogOut, id);
		}
	}
	else if (type == _MSG_AccountSecure)
	{
		// Como o CFileDB (CFileDB_AccountPackets.cpp): a primeira define, depois confere; trocar
		// só depois de conferida.
		const MSG_AccountSecure m = p.As<MSG_AccountSecure>();
		StoredAccount* acc = AccountOf(pUser[id].AccountName);
		const std::string token(m.NumericToken, strnlen(m.NumericToken, 6));
		bool ok = false;
		if (acc && acc->numeric.empty() && !m.ChangeNumeric)
			acc->numeric = token, ok = true;
		else if (acc && !m.ChangeNumeric)
			ok = acc->numeric == token;
		else if (acc && m.ChangeNumeric && acc->numericOk)
			acc->numeric = token, ok = true;
		if (acc)
			acc->numericOk = ok;
		ReplySignal(ok ? _MSG_AccountSecure : _MSG_AccountSecureFail, id);
	}
	else if (type == _MSG_ReqTransper)
	{
		// A base falsa não transfere: a resposta de recusa do CFileDB (Result 4).
		MSG_ReqTransper m = p.As<MSG_ReqTransper>();
		m.Result = 4;
		ReplyDB(&m, sizeof(m));
	}
	else if (type == _MSG_DBNoNeedSave)
	{
		if (StoredAccount* acc = AccountOf(pUser[id].AccountName))
			acc->playing = false;
	}
}

void ReadPlayers()
{
	for (auto& p : g.players)
	{
		auto it = g.clients.find(p->id);
		if (it == g.clients.end() || p->fd < 0)
			continue;
		it->second->Drain(p->inbox, p->account.c_str());
	}
}

void Flush()
{
	for (int i = 1; i < MAX_USER; i++)
		if (pUser[i].Mode && pUser[i].cSock.nSendPosition)
			pUser[i].cSock.SendMessage();
	if (DBServerSocket.nSendPosition)
		DBServerSocket.SendMessage();
}

STRUCT_MOB ReadBaseMob(int cls)
{
	char path[64];
	std::snprintf(path, sizeof(path), "../../DBSRV/Run/BaseMob/%s", kClassFile[cls]);
	STRUCT_MOB mob{};
	FILE* fp = std::fopen(path, "rb");
	if (!fp || std::fread(&mob, sizeof(mob), 1, fp) != 1)
		Abort(__FILE__, __LINE__, "não leu %s (o cenário roda dentro de TMSRV/Run da árvore)", path);
	std::fclose(fp);
	mob.BaseScore = mob.CurrentScore;	// como o DBSrv (core/Server.cpp)
	return mob;
}

Player& Accept(const std::string& account)
{
	Player* p = new Player();
	p->account = account;
	p->fd = socket(AF_UNIX, SOCK_STREAM, 0);
	if (connect(p->fd, reinterpret_cast<sockaddr*>(&g.listenAddr), sizeof(g.listenAddr)) != 0)
		Abort(__FILE__, __LINE__, "connect");
	SetBuffers(p->fd);
	// Como o NET_ACCEPT (core/Server_Window.cpp).
	const int conn = GetEmptyUser();
	REQUIRE_MSG(conn > 0, "sem vaga em pUser");
	REQUIRE_MSG(pUser[conn].AcceptUser(g.listenFd), "AcceptUser");
	// O accept de um socket Unix não traz endereço IPv4: um IP por conexão (10.x.x.x), para o
	// limite por IP (net/NetGuard.h) contar cada jogador à parte.
	pUser[conn].IP = htonl(0x0A000000u | (++g.nextIp & 0x00FFFFFFu));
	SetBuffers(static_cast<int>(pUser[conn].cSock.Sock));
	REQUIRE_MSG(NetGuardAccept(conn), "NetGuardAccept recusou a conexão");
	p->id = conn;
	g.clients[conn] = std::make_unique<Reader>(p->fd);
	g.players.emplace_back(p);
	return *p;
}

std::string NextAccount()
{
	char name[ACCOUNTNAME_LENGTH];
	std::snprintf(name, sizeof(name), "CENARIO%02d", ++g.accountSerial);
	return name;
}

void AccountLogin(Player& p, const char* pass)
{
	MSG_AccountLogin m{};
	m.Type = _MSG_AccountLogin;
	m.Version = APP_VERSION;
	std::strncpy(m.AccountName, p.account.c_str(), sizeof(m.AccountName) - 1);
	std::strncpy(m.AccountPass, pass, sizeof(m.AccountPass) - 1);
	// Um MAC por conta (o hash do nome): cada jogador é a conta principal do seu "computador".
	unsigned int h = 2166136261u;
	for (char c : p.account)
		h = (h ^ static_cast<unsigned char>(c)) * 16777619u;
	m.Mac[0] = h;
	p.Send(m);
}

void CharacterLogin(Player& p, int slot)
{
	MSG_CharacterLogin m{};
	m.Type = _MSG_CharacterLogin;
	m.Slot = slot;
	p.Send(m);
}

int Distance(int x1, int y1, int x2, int y2)
{
	return std::max(std::abs(x1 - x2), std::abs(y1 - y2));
}

}  // namespace

// ---------------------------------------------------------------------------------------------

short Packet::Type() const
{
	short t = 0;
	if (bytes.size() >= 6)
		std::memcpy(&t, bytes.data() + 4, sizeof(t));
	return t;
}

STRUCT_ITEM Item(int index, int ef1, int ev1, int ef2, int ev2, int ef3, int ev3)
{
	STRUCT_ITEM it{};
	it.sIndex = static_cast<short>(index);
	it.stEffect[0].cEffect = static_cast<unsigned char>(ef1);
	it.stEffect[0].cValue = static_cast<unsigned char>(ev1);
	it.stEffect[1].cEffect = static_cast<unsigned char>(ef2);
	it.stEffect[1].cValue = static_cast<unsigned char>(ev2);
	it.stEffect[2].cEffect = static_cast<unsigned char>(ef3);
	it.stEffect[2].cValue = static_cast<unsigned char>(ev3);
	return it;
}

int ItemByName(const char* name)
{
	for (int i = 1; i < MAX_ITEMLIST; i++)
		if (strncmp(g_pItemList[i].Name, name, sizeof(g_pItemList[i].Name)) == 0)
			return i;
	return -1;
}

// --- Player ----------------------------------------------------------------------------------

CUser& Player::User() const { return pUser[id]; }
CMob& Player::Mob() const { return pMob[id]; }
STRUCT_MOB& Player::MOB() const { return pMob[id].MOB; }
int Player::X() const { return pMob[id].TargetX; }
int Player::Y() const { return pMob[id].TargetY; }
bool Player::Online() const { return pUser[id].Mode != USER_EMPTY; }

void Player::Send(void* msg, int size)
{
	MSG_STANDARD* h = static_cast<MSG_STANDARD*>(msg);
	h->Size = static_cast<short>(size);
	h->ID = static_cast<short>(id);
	h->ClientTick = W2TickCount();
	// O handler pode mexer no pacote (o login o reaproveita para o DBSrv): uma cópia, do tamanho
	// exato, para o ASan acusar leitura além do que o cliente mandou.
	std::vector<char> copy(static_cast<const char*>(msg), static_cast<const char*>(msg) + size);
	ProcessClientMessage(id, copy.data(), FALSE);
	Pump();
}

void Player::SendParm(short type, int parm)
{
	MSG_STANDARDPARM m{};
	m.Type = type;
	m.Parm = parm;
	Send(m);
}

void Player::SendParm2(short type, int parm1, int parm2)
{
	MSG_STANDARDPARM2 m{};
	m.Type = type;
	m.Parm1 = parm1;
	m.Parm2 = parm2;
	Send(m);
}

std::vector<Packet> Player::All(short type, const PacketFilter& f) const
{
	std::vector<Packet> out;
	for (const Packet& p : inbox)
		if (p.Type() == type && (!f || f(p)))
			out.push_back(p);
	return out;
}

const Packet* Player::Last(short type, const PacketFilter& f) const
{
	for (auto it = inbox.rbegin(); it != inbox.rend(); ++it)
		if (it->Type() == type && (!f || f(*it)))
			return &*it;
	return nullptr;
}

std::vector<std::string> Player::Texts() const
{
	std::vector<std::string> out;
	for (const Packet& p : inbox)
	{
		if (p.Type() == _MSG_MessagePanel)
		{
			const MSG_MessagePanel m = p.As<MSG_MessagePanel>();
			out.emplace_back(m.String, strnlen(m.String, sizeof(m.String)));
		}
		else if (p.Type() == _MSG_MessageChat)
		{
			const MSG_MessageChat m = p.As<MSG_MessageChat>();
			out.emplace_back(m.String, strnlen(m.String, sizeof(m.String)));
		}
	}
	return out;
}

bool Player::SawText(const char* part) const
{
	for (const std::string& t : Texts())
		if (t.find(part) != std::string::npos)
			return true;
	return false;
}

bool Player::SawMessage(int index) const
{
	// O maior trecho literal entre os %s/%d do texto: o resto depende dos argumentos.
	const std::string text = g_pMessageStringTable[index];
	std::string want, piece;
	for (size_t i = 0; i <= text.size(); i++)
	{
		if (i < text.size() && text[i] != '%')
		{
			piece += text[i];
			continue;
		}
		if (piece.size() > want.size())
			want = piece;
		piece.clear();
		if (i < text.size())	// pula o especificador (%s, %d, %I64d, %%)
			while (++i < text.size() && !std::isalpha(static_cast<unsigned char>(text[i])) && text[i] != '%')
				;
	}
	if (want.empty())
		Abort(__FILE__, __LINE__, "mensagem %d sem texto literal no Language.txt", index);
	return SawText(want.c_str());
}

bool Player::Walk(int x, int y)
{
	for (int guard = 0; guard < 200 && (X() != x || Y() != y); guard++)
	{
		const int dx = std::clamp(x - X(), -4, 4), dy = std::clamp(y - Y(), -4, 4);
		Step(1000);	// o TMSrv recusa um movimento a menos de 900 ms do anterior
		MSG_Action m{};
		m.Type = _MSG_Action;
		m.PosX = static_cast<short>(X());
		m.PosY = static_cast<short>(Y());
		m.TargetX = static_cast<short>(X() + dx);
		m.TargetY = static_cast<short>(Y() + dy);
		m.Speed = MOB().CurrentScore.AttackRun & 0xF;
		const int wantX = m.TargetX, wantY = m.TargetY;
		Send(m);
		if (X() != wantX || Y() != wantY)
			return false;
	}
	return X() == x && Y() == y;
}

void Player::Attack(int target, int skill, bool wait)
{
	if (wait)
		Step(1050);	// o _MSG_Attack recusa ataques a menos de 800 ms um do outro
	MSG_AttackOne m{};
	m.Type = _MSG_AttackOne;
	m.PosX = static_cast<unsigned short>(X());
	m.PosY = static_cast<unsigned short>(Y());
	m.TargetX = static_cast<unsigned short>(pMob[target].TargetX);
	m.TargetY = static_cast<unsigned short>(pMob[target].TargetY);
	m.AttackerID = static_cast<unsigned short>(id);
	m.Motion = 4;
	m.SkillIndex = static_cast<short>(skill);
	m.Dam[0].TargetID = static_cast<unsigned short>(target);
	m.Dam[0].Damage = -2;
	Send(m);
}

bool Player::Kill(int target, Packet* kill, int maxRounds)
{
	auto killed = [&]() {
		return Last(_MSG_CNFMobKill, [&](const Packet& p) { return p.As<MSG_CNFMobKill>().KilledMob == target; });
	};
	for (int round = 0; round < maxRounds && !killed(); round++)
	{
		if (pMob[target].Mode == MOB_EMPTY)
			break;
		const int tx = pMob[target].TargetX, ty = pMob[target].TargetY;
		if (Distance(X(), Y(), tx, ty) > 1)
		{
			// Para a casa ao lado do alvo; se o servidor corrigir o passo, a volta seguinte recalcula.
			Walk(tx + (X() >= tx ? 1 : -1), ty);
			continue;
		}
		const size_t before = inbox.size();
		Attack(target);
		if (std::getenv("SC_TRACE"))
		{
			const Packet* echo = Last(_MSG_AttackOne, [&](const Packet& e) { return e.As<MSG_AttackOne>().AttackerID == id; });
			std::printf("Kill: eu %d,%d alvo %d,%d hp %d; eco %s dano %d; %zu pacotes\n", X(), Y(), pMob[target].TargetX,
				pMob[target].TargetY, pMob[target].MOB.CurrentScore.Hp, echo ? "sim" : "não",
				echo ? echo->As<MSG_AttackOne>().Dam[0].Damage : 0, inbox.size() - before);
			for (size_t i = before; i < inbox.size(); i++)
				if (inbox[i].Type() == _MSG_MessagePanel)
					std::printf("Kill: texto %s\n", inbox[i].As<MSG_MessagePanel>().String);
		}
	}
	Step(1000);
	const Packet* k = killed();
	if (k && kill)
		*kill = *k;
	return k != nullptr;
}

void Player::Say(const char* text)
{
	MSG_MessageChat m{};
	m.Type = _MSG_MessageChat;
	std::strncpy(m.String, text, sizeof(m.String) - 1);
	Send(m);
}

void Player::Command(const char* name, const char* arg)
{
	MSG_MessageWhisper m{};
	m.Type = _MSG_MessageWhisper;
	std::strncpy(m.MobName, name, sizeof(m.MobName) - 1);
	std::strncpy(m.String, arg, sizeof(m.String) - 1);
	Send(m);
}

void Player::UseItem(int slot, int destType, int destPos, int x, int y)
{
	MSG_UseItem m{};
	m.Type = _MSG_UseItem;
	m.SourType = 1;
	m.SourPos = slot;
	m.DestType = destType;
	m.DestPos = destPos;
	m.GridX = static_cast<unsigned short>(x ? x : X());
	m.GridY = static_cast<unsigned short>(y ? y : Y());
	Send(m);
}

void Player::MoveItem(int srcType, int srcPos, int dstType, int dstPos)
{
	MSG_TradingItem m{};
	m.Type = _MSG_TradingItem;
	m.SrcPlace = static_cast<unsigned char>(srcType);
	m.SrcSlot = static_cast<unsigned char>(srcPos);
	m.DestPlace = static_cast<unsigned char>(dstType);
	m.DestSlot = static_cast<unsigned char>(dstPos);
	Send(m);
}

void Player::ClickNpc(int npc, int parm2)
{
	SendParm2(_MSG_Quest, npc, parm2);
}

void Player::OpenShop(int npc)
{
	MSG_REQShopList m{};
	m.Type = _MSG_REQShopList;
	m.TargetID = static_cast<unsigned short>(npc);
	Send(m);
}

void Player::Buy(int npc, int shopSlot, int carryPos)
{
	MSG_Buy m{};
	m.Type = _MSG_Buy;
	m.TargetID = static_cast<unsigned short>(npc);
	m.TargetCarryPos = static_cast<short>(shopSlot);
	m.MyCarryPos = static_cast<short>(carryPos);
	Send(m);
}

void Player::Sell(int npc, int carryPos)
{
	MSG_Sell m{};
	m.Type = _MSG_Sell;
	m.TargetID = static_cast<unsigned short>(npc);
	m.MyType = 1;
	m.MyPos = static_cast<short>(carryPos);
	Send(m);
}

bool Player::TryTeleport(int x, int y)
{
	// O DoTeleport não faz nada quando o GetEmptyMobGrid não acha casa livre (parede, prédio):
	// tenta as casas em volta, em anéis.
	for (int r = 0; r <= 8; r++)
		for (int dy = -r; dy <= r; dy++)
			for (int dx = -r; dx <= r; dx++)
			{
				if (std::max(std::abs(dx), std::abs(dy)) != r)
					continue;
				DoTeleport(id, x + dx, y + dy);
				Pump();
				if (Distance(X(), Y(), x, y) <= r + 2)
					return true;
			}
	return false;
}

void Player::Teleport(int x, int y)
{
	if (!TryTeleport(x, y))
		Abort(__FILE__, __LINE__, "%s: teleporte para %d,%d falhou (ficou em %d,%d)", account.c_str(), x, y, X(), Y());
}

int Player::FreeCarry() const
{
	for (int i = 0; i < MAX_CARRY - 4; i++)
		if (BASE_CarryUsable(MOB().Carry, i) && MOB().Carry[i].sIndex == 0)
			return i;
	return -1;
}

int Player::FindCarry(int index) const
{
	for (int i = 0; i < MAX_CARRY; i++)
		if (MOB().Carry[i].sIndex == index)
			return i;
	return -1;
}

// --- Mundo ----------------------------------------------------------------------------------

Player& Connect(const char* account)
{
	std::string name = account ? account : NextAccount();
	return Accept(name);
}

std::string NewAccount()
{
	const std::string account = NextAccount();
	g.accounts[account];
	return account;
}

void SendAccountLogin(Player& p, const char* pass)
{
	AccountLogin(p, pass);
}

void SendCharacterLogin(Player& p, int slot)
{
	CharacterLogin(p, slot);
}

Player& Login(const Char& c)
{
	REQUIRE_MSG(c.cls >= 0 && c.cls < 4, "classe %d", c.cls);
	const std::string account = NextAccount();
	StoredAccount& acc = g.accounts[account];
	char name[NAME_LENGTH];
	if (c.name.empty())
		std::snprintf(name, sizeof(name), "Cen%02d", g.accountSerial);
	else
		std::snprintf(name, sizeof(name), "%s", c.name.c_str());
	StoredChar ch = NewChar(c.cls, name);
	STRUCT_MOB& mob = ch.mob;
	if (c.gm)
	{
		mob.BaseScore.Level = 1000;
	}
	else
	{
		REQUIRE_MSG(c.level >= 1 && c.level <= MAX_LEVEL + 1, "nível %d", c.level);
		mob.BaseScore.Level = static_cast<short>(c.level - 1);
		mob.Exp = g_pNextLevel[c.level - 1];
	}
	mob.CurrentScore.Level = mob.BaseScore.Level;
	if (c.coin >= 0)
		mob.Coin = c.coin;
	if (c.emptyCarry)
		std::memset(mob.Carry, 0, sizeof(mob.Carry));
	for (const auto& [slot, item] : c.equip)
		mob.Equip[slot] = item;
	for (const auto& [slot, item] : c.carry)
		mob.Carry[slot] = item;
	if (c.edit)
		c.edit(mob, ch.extra);
	acc.chars[0] = ch;

	Player& p = Accept(account);
	AccountLogin(p, acc.pass.c_str());
	REQUIRE_MSG(pUser[p.id].Mode == USER_SELCHAR, "%s: o login da conta não chegou a USER_SELCHAR (Mode %d)", account.c_str(), pUser[p.id].Mode);
	CharacterLogin(p, 0);
	REQUIRE_MSG(pUser[p.id].Mode == USER_PLAY, "%s: o login do personagem não chegou a USER_PLAY (Mode %d)", account.c_str(), pUser[p.id].Mode);
	if (c.x >= 0 && c.y >= 0)
		p.Teleport(c.x, c.y);
	return p;
}

void Logout(Player& p)
{
	if (pUser[p.id].Mode != USER_EMPTY)
		CloseUser(p.id);
	Pump();
	g.clients.erase(p.id);
	if (p.fd >= 0)
		close(p.fd);
	p.fd = -1;
	REQUIRE_MSG(pUser[p.id].Mode == USER_EMPTY, "%s: a saída não voltou a USER_EMPTY (Mode %d)", p.account.c_str(), pUser[p.id].Mode);
}

Player& Relogin(Player& p)
{
	const std::string account = p.account;
	Logout(p);
	Step(1000);
	StoredAccount* acc = AccountOf(account.c_str());
	REQUIRE(acc);
	Player& q = Accept(account);
	AccountLogin(q, acc->pass.c_str());
	REQUIRE_MSG(pUser[q.id].Mode == USER_SELCHAR, "%s: a volta não chegou a USER_SELCHAR", account.c_str());
	CharacterLogin(q, 0);
	REQUIRE_MSG(pUser[q.id].Mode == USER_PLAY, "%s: a volta não chegou a USER_PLAY", account.c_str());
	return q;
}

void Pump()
{
	// Cada resposta do DBSrv pode gerar pedidos novos: até nada mais chegar.
	for (int round = 0; round < 16; round++)
	{
		Flush();
		ReadPlayers();
		std::vector<Packet> reqs;
		g.db->Drain(reqs, "DBSrv");
		if (reqs.empty())
			break;
		for (const Packet& r : reqs)
		{
			g.dbRequests.push_back(r);
			AnswerDB(r);
		}
	}
}

void Step(unsigned ms)
{
	const unsigned long long target = g.nowMs + ms;
	for (;;)
	{
		const unsigned long long next = std::min(g.nextSec, g.nextMin);
		if (next > target)
			break;
		W2ClockAdvance(static_cast<unsigned>(next - g.nowMs));
		g.nowMs = next;
		if (next == g.nextSec)
		{
			ProcessSecTimer();
			g.nextSec += kSecTimerMs;
		}
		if (next == g.nextMin)
		{
			ProcessMinTimer();
			g.nextMin += kMinTimerMs;
		}
		Pump();
	}
	W2ClockAdvance(static_cast<unsigned>(target - g.nowMs));
	g.nowMs = target;
	Pump();
}

std::vector<int> FindMobs(const char* name, int x, int y, int radius)
{
	std::vector<std::pair<int, int>> found;
	for (int i = MAX_USER; i < MAX_MOB; i++)
	{
		if (pMob[i].Mode == MOB_EMPTY || pMob[i].MOB.CurrentScore.Hp <= 0)
			continue;
		if (strncmp(pMob[i].MOB.MobName, name, NAME_LENGTH) != 0)
			continue;
		const int d = Distance(pMob[i].TargetX, pMob[i].TargetY, x, y);
		if (radius >= 0 && d > radius)
			continue;
		found.emplace_back(d, i);
	}
	std::sort(found.begin(), found.end());
	std::vector<int> out;
	for (const auto& f : found)
		out.push_back(f.second);
	return out;
}

int FindMob(const char* name, int x, int y, int radius)
{
	const std::vector<int> all = FindMobs(name, x, y, radius);
	return all.empty() ? 0 : all.front();
}

namespace
{
/// O tipo que o cliente vê e a cabeça (m_sHeadIndex), como o CreateMob manda.
void VisibleNpc(int npc, int& type, int& head)
{
	MSG_CreateMob sm{};
	GetCreateMob(npc, &sm);
	type = sm.Score.Merchant & 0xF;
	head = pMob[npc].MOB.Equip[0].sIndex;
}

}  // namespace

/// O que o TMFieldScene::MouseClick_NPC faz com o NPC (a parte que depende só do NPC e da região
/// do mapa em que ele está, que é a do jogador ao lado dele).
Click ClientClick(int npc)
{
	int type = 0, head = 0;
	VisibleNpc(npc, type, head);
	const int rx = pMob[npc].TargetX >> 7, ry = pMob[npc].TargetY >> 7;
	if (type == 1)
		return Click::Shop;
	if (type == 2 && head != 51)
		return Click::Cargo;
	if (type == 3)
		return Click::SkillMaster;
	const int tx = pMob[npc].TargetX, ty = pMob[npc].TargetY;
	if (tx >= 2148 && tx <= 2156 && ty >= 2067 && ty <= 2076 && head == 51 && rx == 16 && ry == 16)
		return Click::Panel;	// caixa 437, que leva a outro pacote
	if (head == 67 && rx == 16 && ry == 16)
		return Click::Panel;	// missões
	// MouseClick_MixNPC: as janelas de composição.
	if ((head == 67 && ((rx == 13 && ry == 13) || (rx == 28 && ry == 24) || (type == 8 && rx == 25 && ry == 13))) ||
		(head == 54 && ry == 13 && (rx == 19 || rx == 25)) || head == 55 || head == 56 || (head == 66 && rx == 25 && ry == 13) || head == 68)
		return Click::Panel;
	if (head == 57)
		return Click::Panel;	// premium (vazio no cliente)
	if (head == 63 && type == 7 && rx == 16 && ry == 16)
		return Click::Panel;	// voo
	if (type == 4 || (type >= 8 && type <= 15))
	{
		// MouseClick_QuestNPC: o 9 com a cabeça 51 abre o pedido de gold (outro pacote).
		if (type == 9 && head == 51)
			return Click::Panel;
		return Click::Quest;
	}
	if (type >= 6 && type <= 8)
		return Click::Challenge;
	return Click::None;
}

std::string MobKey(int mob)
{
	std::string key = pMob[mob].MOB.MobName;
	for (char& c : key)
		if (c == ' ' || c == '\t' || c == '/')
			c = '_';
	return key + "." + std::to_string(pMob[mob].GenerateIndex);
}

int FindNpc(const char* name)
{
	for (int i = MAX_USER; i < MAX_MOB; i++)
		if (pMob[i].Mode != MOB_EMPTY && pMob[i].MOB.Merchant != 0 && strncmp(pMob[i].MOB.MobName, name, NAME_LENGTH) == 0)
			return i;
	return 0;
}

const std::vector<Packet>& DBRequests()
{
	return g.dbRequests;
}

void SetWallClock(time_t wall)
{
	W2ClockSetVirtual(W2TickCount(), wall);
	g.nowMs = 0;
	g.nextSec = kSecTimerMs;
	g.nextMin = kMinTimerMs;
}

void Seed(unsigned int seed)
{
	W2Srand(seed);
}

void InitWorld()
{
	setenv("TZ", "UTC", 1);
	tzset();
	W2ClockSetVirtual(kStartTick, kStartWall);

	// A mesma sequência de main() (core/Main.cpp), sem as conexões de rede e sem o
	// BASE_InitModuleDir (que muda para o diretório do executável): o executor já está em TMSRV/Run.
	W2LoopInit();
	BASE_InitializeHitRate();
	StartLog();
	StartChatLog();
	std::memset(&g_pTreasure, 0, sizeof(g_pTreasure));
	ReadConfig();
	ReadLevelItemConfig();
	ConfigReady = 1;
	std::memset(g_pGuildWar, 0, sizeof(g_pGuildWar));
	std::memset(g_pGuildAlly, 0, sizeof(g_pGuildAlly));
	std::memset(GuildInfo, 0, sizeof(GuildInfo));
	std::memset(pMac, 0, sizeof(pMac));
	std::memset(pMobMerc, 0, sizeof(pMobMerc));
	Reboot();
	SetCastleDoor(1);
	NumServerInGroup = 1;
	SetColoseumDoor(1);
	SetColoseumDoor2(3);
	std::memset(FailAccount, 0, sizeof(FailAccount));
	CurrentTime = W2TickCount();
	CReadFiles();	// o construtor lê SancRate, QuestsRate, CompRate, Admin, Mac, Chall e Guild
	CCastleZakum::ReadCastleQuest();

	for (int cls = 0; cls < 4; cls++)
		g.baseMob[cls] = ReadBaseMob(cls);

	OpenSockets();
	// Como o DBSrv quando o TMSrv conecta (dbsrv/core/Server.cpp): grupo 0, Sapphire 8, o primeiro
	// TMSrv (índice 0). Sem isso o ServerIndex fica -1 e as contas com `ServerIndex << 12` (medalha
	// e estandarte de guilda) deslocam um negativo.
	MSG_STANDARDPARM3 index{};
	index.Type = _MSG_DBSetIndex;
	index.Parm1 = 0;
	index.Parm2 = 8;
	index.Parm3 = 0;
	ReplyDB(&index, sizeof(index));
	REQUIRE_MSG(ServerIndex == 0, "o _MSG_DBSetIndex não definiu o ServerIndex (%d)", ServerIndex);
	// Um minuto de servidor no ar antes dos cenários: o NPCGener põe os monstros no mapa.
	Step(60000);
	std::fflush(nullptr);
}

void BeginScenario(const char* name)
{
	g.inScenario = true;
	OpenSockets();
	// Semente por nome: o cenário sorteia igual qualquer que seja a ordem ou o paralelismo.
	unsigned int h = 2166136261u;
	for (const char* c = name; *c; c++)
		h = (h ^ static_cast<unsigned char>(*c)) * 16777619u;
	W2Srand(h);
}

}  // namespace sc
