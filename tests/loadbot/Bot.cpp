/// @file Bot.cpp
/// @brief O jogador de mentira da B4 (Bot.h).
#include "Bot.h"

#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <climits>
#include <cstddef>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>

#include "common/ItemEffect.h"
#include "core/Rejects.h"
#include "core/Server.h"

namespace lb
{

namespace
{

constexpr int kStep = 5;					// casas por movimento (o TMSrv aceita até VIEWGRIDX)
constexpr Ms kMoveGap = 1000;				// o _MSG_Action recusa movimentos a menos de 900 ms
constexpr Ms kAttackGap = 1100;				// o _MSG_Attack recusa ataques a menos de 800 ms
constexpr Ms kLoginTimeout = 30000;

/// As recusas da tabela de mensagens, pelo maior trecho literal de cada uma (como o harness).
struct RefusalText
{
	std::string literal;
	const char* name;
};

const std::vector<RefusalText>& RefusalTexts()
{
	static std::vector<RefusalText> out;
	if (!out.empty())
		return out;
	const int n = static_cast<int>(sizeof(g_pMessageStringTable) / sizeof(g_pMessageStringTable[0]));
	for (int id = 0; id < n; id++)
	{
		const char* name = TmMessageName(id);
		if (!name || !TmMessageIsRefusal(id))
			continue;
		const std::string text = g_pMessageStringTable[id];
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
			if (i < text.size())
				while (++i < text.size() && !std::isalpha(static_cast<unsigned char>(text[i])) && text[i] != '%')
					;
		}
		if (want.size() >= 4)
			out.push_back({ want, name });
	}
	return out;
}

int Sign(int v)
{
	return (v > 0) - (v < 0);
}

}  // namespace

Ms NowMs()
{
	timespec ts{};
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return static_cast<Ms>(ts.tv_sec) * 1000 + ts.tv_nsec / 1000000;
}

Bot::Bot(const Plan& plan, const World& world, Fleet& fleet, const Options& opt, unsigned seed)
	: plan_(plan), world_(world), fleet_(fleet), opt_(opt), rng_(seed * 1000003u + static_cast<unsigned>(plan.index) * 7919u + 1u)
{
}

Bot::~Bot()
{
	if (fd_ >= 0)
		close(fd_);
	sock_.Sock = 0;
}

// ---------------------------------------------------------------------------------------------
// Rede
// ---------------------------------------------------------------------------------------------

short Bot::PollEvents() const
{
	if (fd_ < 0)
		return 0;
	if (phase_ == Phase::Connecting)
		return POLLOUT;
	short ev = POLLIN;
	if (sock_.nSendPosition > sock_.nSentPosition)
		ev |= POLLOUT;
	return ev;
}

void Bot::Connect(Ms now)
{
	const int fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
	if (fd < 0)
	{
		Count("connect_fail");
		reconnectAt_ = now + 5000;
		return;
	}
	if (opt_.sourceNet)
	{
		// Um IP de origem por bot (127.10.x.y, todos do loopback): o NetGuard do TMSrv limita
		// conexões e logins por IP, como para jogadores de verdade, cada um na sua casa.
		sockaddr_in src{};
		src.sin_family = AF_INET;
		src.sin_addr.s_addr = htonl((127u << 24) | (10u << 16) | (static_cast<unsigned>(plan_.index / 250) << 8) |
			static_cast<unsigned>(2 + plan_.index % 250));
		if (bind(fd, reinterpret_cast<sockaddr*>(&src), sizeof(src)) != 0)
		{
			close(fd);
			Count("bind_fail");
			reconnectAt_ = now + 5000;
			return;
		}
	}
	sockaddr_in a{};
	a.sin_family = AF_INET;
	a.sin_port = htons(static_cast<unsigned short>(opt_.port));
	inet_pton(AF_INET, opt_.host.c_str(), &a.sin_addr);
	if (connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) != 0 && errno != EINPROGRESS)
	{
		close(fd);
		Count("connect_fail");
		reconnectAt_ = now + 5000 + Rand(5000);
		return;
	}
	const int one = 1;
	setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
	fd_ = fd;
	sock_.Sock = static_cast<unsigned>(fd);
	sock_.Init = 1;	// o lado do cliente não recebe o INITCODE
	sock_.nSendPosition = sock_.nSentPosition = sock_.nRecvPosition = sock_.nProcPosition = 0;
	phase_ = Phase::Connecting;
	phaseDeadline_ = now + 10000;
	clockSynced_ = false;
}

void Bot::Close(Ms now, Ms reconnectIn, bool deliberate)
{
	if (!deliberate && phase_ == Phase::Playing)
		Count("dropped");
	if (fd_ >= 0)
		close(fd_);
	fd_ = -1;
	sock_.Sock = 0;
	sock_.Init = 0;
	sock_.nSendPosition = sock_.nSentPosition = sock_.nRecvPosition = sock_.nProcPosition = 0;
	Release();
	phase_ = stopping_ ? Phase::Done : Phase::Offline;
	reconnectAt_ = now + reconnectIn;
	id_ = 0;
	mobs_.clear();
	ground_.clear();
	route_.clear();
	target_ = 0;
	act_ = Act::None;
	partyLeader_ = partyInvite_ = tradeFrom_ = 0;
	tradeCheck_ = tradeClosed_ = shopOpen_ = false;
	dead_ = false;
}

unsigned Bot::ServerTick(Ms now) const
{
	return static_cast<unsigned>(clockSynced_ ? now + clockDelta_ : now);
}

void Bot::Send(void* msg, int size, Ms now)
{
	if (fd_ < 0)
		return;
	MSG_STANDARD* h = static_cast<MSG_STANDARD*>(msg);
	if (id_)
		h->ID = static_cast<short>(id_);
	// O AddMessage do servidor escreve o CurrentTime no ClientTick: o relógio do bot, sincronizado
	// com o do TMSrv no 0x114 como o cliente faz.
	CurrentTime = ServerTick(now);
	Trace("->", h, size, now);
	if (!sock_.AddMessage(static_cast<char*>(msg), size))
	{
		Count("send_overflow");
		Close(now, 5000, false);
		return;
	}
	std::memmove(lastSent_ + 1, lastSent_, sizeof(lastSent_) - sizeof(lastSent_[0]));
	lastSent_[0] = h->Type;
	Count("packets_sent");
	Flush();
}

void Bot::Flush()
{
	if (fd_ >= 0 && sock_.nSendPosition > sock_.nSentPosition)
		sock_.SendMessage();
}

void Bot::OnPoll(short revents, Ms now)
{
	if (fd_ < 0)
		return;
	if (phase_ == Phase::Connecting)
	{
		int err = 0;
		socklen_t len = sizeof(err);
		getsockopt(fd_, SOL_SOCKET, SO_ERROR, &err, &len);
		if (err != 0 || (revents & (POLLERR | POLLHUP)))
		{
			Count("connect_fail");
			Close(now, 5000 + Rand(5000), true);
			return;
		}
		if (!(revents & POLLOUT))
			return;
		const unsigned init = INITCODE;
		if (send(fd_, &init, sizeof(init), MSG_NOSIGNAL) != sizeof(init))
		{
			Count("connect_fail");
			Close(now, 5000 + Rand(5000), true);
			return;
		}
		SendAccountLogin(now);
		phase_ = Phase::WaitAccount;
		phaseDeadline_ = now + kLoginTimeout;
		return;
	}
	if (revents & POLLIN)
	{
		const int before = sock_.nRecvPosition;
		errno = 0;
		const BOOL ok = sock_.Receive();
		if ((!ok && errno != EAGAIN && errno != EWOULDBLOCK) || (ok && sock_.nRecvPosition == before))
		{
			if (!stopping_ || phase_ != Phase::WaitLogout)
				Count(phase_ == Phase::Playing ? "server_closed_playing" : "server_closed");
			Close(now, 5000 + Rand(5000), false);
			return;
		}
		int err = 0, errType = 0;
		while (char* msg = sock_.ReadMessage(&err, &errType))
		{
			const MSG_STANDARD* h = reinterpret_cast<const MSG_STANDARD*>(msg);
			Count("packets_recv");
			Handle(msg, h->Size, now);
			if (fd_ < 0)
				return;
		}
		if (err)
		{
			Count("protocol_error");
			stats.Note(plan_.account + ": erro " + std::to_string(err) + " na leitura");
			Close(now, 5000, false);
			return;
		}
		sock_.RefreshRecvBuffer();
	}
	else if (revents & (POLLERR | POLLHUP))
	{
		Count(phase_ == Phase::Playing ? "server_closed_playing" : "server_closed");
		Close(now, 5000 + Rand(5000), false);
		return;
	}
	if (revents & POLLOUT)
		Flush();
}

void Bot::Refusal(const char* text)
{
	const RefusalText* best = nullptr;
	for (const RefusalText& r : RefusalTexts())
		if (std::strstr(text, r.literal.c_str()) && (!best || r.literal.size() > best->literal.size()))
			best = &r;
	if (!best)
		return;
	stats.refusals[best->name]++;
	char buf[256];
	std::snprintf(buf, sizeof(buf), "%s: recusa %s depois de 0x%X 0x%X 0x%X", plan_.account.c_str(), best->name,
		static_cast<unsigned short>(lastSent_[0]), static_cast<unsigned short>(lastSent_[1]), static_cast<unsigned short>(lastSent_[2]));
	stats.Note(buf);
	if (opt_.verbose)
		std::fprintf(stderr, "%s\n", buf);
}

// ---------------------------------------------------------------------------------------------
// Pacotes
// ---------------------------------------------------------------------------------------------

void Bot::SendAccountLogin(Ms now)
{
	MSG_AccountLogin m{};
	m.Type = _MSG_AccountLogin;
	m.Version = APP_VERSION;
	m.Force = 1;
	std::strncpy(m.AccountName, plan_.account.c_str(), sizeof(m.AccountName) - 1);
	std::strncpy(m.AccountPass, plan_.password.c_str(), sizeof(m.AccountPass) - 1);
	// Um "computador" por conta (o TMSrv limita contas por MAC).
	unsigned h = 2166136261u;
	for (char c : plan_.account)
		h = (h ^ static_cast<unsigned char>(c)) * 16777619u;
	m.Mac[0] = static_cast<int>(h);
	Send(&m, sizeof(m), now);
}

void Bot::SendCharacterLogin(Ms now)
{
	MSG_CharacterLogin m{};
	m.Type = _MSG_CharacterLogin;
	m.Slot = 0;
	Send(&m, sizeof(m), now);
}

void Bot::SendSignal(short type, Ms now)
{
	MSG_STANDARD m{};
	m.Type = type;
	Send(&m, sizeof(m), now);
}

void Bot::SendMove(int x, int y, Ms now)
{
	MSG_Action m{};
	m.Type = _MSG_Action;
	m.PosX = static_cast<short>(x_);
	m.PosY = static_cast<short>(y_);
	m.Effect = 0;
	m.Speed = speed_;
	m.TargetX = static_cast<short>(x);
	m.TargetY = static_cast<short>(y);
	Send(&m, sizeof(m), now);
	x_ = x;
	y_ = y;
	Count("moves");
}

void Bot::SendAttack(int target, Ms now)
{
	const Seen& t = mobs_[target];
	MSG_AttackOne m{};
	m.Type = _MSG_AttackOne;
	m.PosX = static_cast<unsigned short>(x_);
	m.PosY = static_cast<unsigned short>(y_);
	m.TargetX = static_cast<unsigned short>(t.x);
	m.TargetY = static_cast<unsigned short>(t.y);
	m.AttackerID = static_cast<unsigned short>(id_);
	m.Motion = 4;
	m.SkillIndex = -1;
	m.Dam[0].TargetID = static_cast<unsigned short>(target);
	m.Dam[0].Damage = -2;
	Send(&m, sizeof(m), now);
	Count("attacks");
}

void Bot::SendUseItem(int slot, int destType, int destPos, Ms now)
{
	MSG_UseItem m{};
	m.Type = _MSG_UseItem;
	m.SourType = ITEM_PLACE_CARRY;
	m.SourPos = slot;
	m.DestType = destType;
	m.DestPos = destPos;
	m.GridX = static_cast<unsigned short>(x_);
	m.GridY = static_cast<unsigned short>(y_);
	Send(&m, sizeof(m), now);
	// Como o cliente (TMFieldScene_Items.cpp): gasta uma unidade na hora; se o uso não mexer no item,
	// o TMSrv devolve a vaga com o _MSG_SendItem.
	STRUCT_ITEM& it = carry_[slot];
	const int amount = BASE_GetItemAmount(&it);
	if (amount > 1)
		BASE_SetItemAmount(&it, amount - 1);
	else
		it = STRUCT_ITEM{};
}

void Bot::SendTrade(int opponent, const std::vector<int>& slots, int money, bool check, Ms now)
{
	MSG_Trade m{};
	m.Type = _MSG_Trade;
	std::memset(m.CarryPos, -1, sizeof(m.CarryPos));
	for (size_t i = 0; i < slots.size() && i < MAX_TRADE; i++)
	{
		m.Item[i] = carry_[slots[i]];
		m.CarryPos[i] = static_cast<char>(slots[i]);
	}
	m.TradeMoney = money;
	m.MyCheck = check ? 1 : 0;
	m.OpponentID = static_cast<unsigned short>(opponent);
	Send(&m, sizeof(m), now);
}

void Bot::SendGetItem(int itemId, const Ground& g, int slot, Ms now)
{
	MSG_GetItem m{};
	m.Type = _MSG_GetItem;
	m.DestType = ITEM_PLACE_CARRY;
	m.DestPos = slot;
	m.ItemID = static_cast<unsigned short>(itemId);
	m.GridX = static_cast<unsigned short>(g.x);
	m.GridY = static_cast<unsigned short>(g.y);
	Send(&m, sizeof(m), now);
}

void Bot::SendDrop(int slot, Ms now)
{
	MSG_DropItem m{};
	m.Type = _MSG_DropItem;
	m.SourType = ITEM_PLACE_CARRY;
	m.SourPos = slot;
	m.Rotate = 0;
	m.GridX = static_cast<unsigned short>(x_);
	m.GridY = static_cast<unsigned short>(y_);
	dropSlot_ = slot;
	Send(&m, sizeof(m), now);
}

void Bot::SendCombine(short type, const std::vector<int>& slots, Ms now)
{
	MSG_CombineItem m{};
	m.Type = type;
	std::memset(m.InvenPos, -1, sizeof(m.InvenPos));
	for (size_t i = 0; i < slots.size() && i < MAX_COMBINE; i++)
	{
		m.Item[i] = carry_[slots[i]];
		m.InvenPos[i] = static_cast<char>(slots[i]);
	}
	Send(&m, sizeof(m), now);
}

void Bot::SendChat(const std::string& text, Ms now)
{
	MSG_MessageChat m{};
	m.Type = _MSG_MessageChat;
	std::strncpy(m.String, text.c_str(), sizeof(m.String) - 1);
	Send(&m, sizeof(m), now);
}

void Bot::SendWhisper(const std::string& to, const std::string& text, Ms now)
{
	MSG_MessageWhisper m{};
	m.Type = _MSG_MessageWhisper;
	std::strncpy(m.MobName, to.c_str(), sizeof(m.MobName) - 1);
	std::strncpy(m.String, text.c_str(), sizeof(m.String) - 1);
	Send(&m, sizeof(m), now);
}

// ---------------------------------------------------------------------------------------------
// O que chega
// ---------------------------------------------------------------------------------------------

void Bot::Trace(const char* dir, const MSG_STANDARD* h, int size, Ms now) const
{
	static const char* const only = std::getenv("LOADBOT_TRACE");
	if (!only || plan_.account != only)
		return;
	std::fprintf(stderr, "%s %8lld %s 0x%03X id %5d tam %4d eu %d,%d\n", plan_.account.c_str(), static_cast<long long>(now),
		dir, static_cast<unsigned short>(h->Type), h->ID, size, x_, y_);
	if (h->Type == _MSG_CreateMob || h->Type == _MSG_CreateMobTrade)
	{
		const MSG_CreateMob* m = reinterpret_cast<const MSG_CreateMob*>(h);
		std::fprintf(stderr, "    mob %d %.16s em %d,%d\n", m->MobID, m->MobName, m->PosX, m->PosY);
	}
	else if (h->Type == _MSG_Action || h->Type == _MSG_Action2 || h->Type == _MSG_Action3)
	{
		const MSG_Action* m = reinterpret_cast<const MSG_Action*>(h);
		std::fprintf(stderr, "    ação de %d,%d para %d,%d vel %d efeito %d\n", m->PosX, m->PosY, m->TargetX, m->TargetY,
			m->Speed, m->Effect);
	}
}

void Bot::Handle(const char* msg, int size, Ms now)
{
	const MSG_STANDARD* h = reinterpret_cast<const MSG_STANDARD*>(msg);
	Trace("<-", h, size, now);
	if (h->Type == _MSG_MessagePanel)
	{
		MSG_MessagePanel p{};
		std::memcpy(&p, msg, std::min<size_t>(size, sizeof(p)));
		p.String[sizeof(p.String) - 1] = 0;
		Refusal(p.String);
		return;
	}
	switch (phase_)
	{
	case Phase::WaitAccount:
		if (h->Type == _MSG_CNFAccountLogin)
		{
			MSG_AccountSecure m{};
			m.Type = _MSG_AccountSecure;
			std::strncpy(m.NumericToken, plan_.numeric.c_str(), 6);
			m.ChangeNumeric = 0;
			Send(&m, sizeof(m), now);
			phase_ = Phase::WaitSecure;
			phaseDeadline_ = now + kLoginTimeout;
		}
		return;
	case Phase::WaitSecure:
		if (h->Type == _MSG_AccountSecure)
		{
			SendCharacterLogin(now);
			phase_ = Phase::WaitChar;
			phaseDeadline_ = now + kLoginTimeout;
		}
		else if (h->Type == _MSG_AccountSecureFail)
		{
			Count("numeric_fail");
			Close(now, 20000, false);
		}
		return;
	case Phase::WaitChar:
		if (h->Type == _MSG_CNFCharacterLogin)
		{
			static MSG_CNFClientCharacterLogin m;
			std::memset(&m, 0, sizeof(m));
			std::memcpy(&m, msg, std::min<size_t>(size, sizeof(m)));
			id_ = m.ClientID;
			x_ = m.PosX;
			y_ = m.PosY;
			std::memcpy(carry_, m.mob.Carry, sizeof(carry_));
			std::memcpy(equip_, m.mob.Equip, sizeof(equip_));
			coin_ = m.mob.Coin;
			hp_ = m.mob.CurrentScore.Hp;
			maxHp_ = std::max(1, m.mob.CurrentScore.MaxHp);
			level_ = m.mob.CurrentScore.Level;
			speed_ = std::max(1, m.mob.CurrentScore.AttackRun & 0xF);
			// Como o cliente: o relógio do TMSrv vem no ClientTick do 0x114 (+100).
			clockDelta_ = static_cast<long long>(h->ClientTick) + 100 - now;
			clockSynced_ = true;
			mobs_.clear();
			ground_.clear();
			route_.clear();
			target_ = 0;
			dead_ = hp_ <= 0;
			partyLeader_ = partyInvite_ = tradeFrom_ = 0;
			phase_ = Phase::Playing;
			act_ = Act::None;
			nextChoice_ = now + 1000 + Rand(2000);
			nextMove_ = nextAttack_ = now + 1000;
			Count("logins");
		}
		return;
	case Phase::Playing:
		HandlePlay(h, msg, size, now);
		return;
	case Phase::WaitLogout:
		if (h->Type == _MSG_CNFCharacterLogout)
		{
			if (stopping_)
			{
				std::memcpy(finalCarry, carry_, sizeof(finalCarry));
				std::memcpy(finalEquip, equip_, sizeof(finalEquip));
				finalCoin = coin_;
				snapshot = true;
				Close(now, 0, true);
				phase_ = Phase::Done;
			}
			else
			{
				phase_ = Phase::SelChar;
				phaseDeadline_ = now + 2000 + Rand(3000);
				id_ = 0;
			}
			return;
		}
		HandlePlay(h, msg, size, now);
		return;
	default:
		return;
	}
}

void Bot::HandlePlay(const MSG_STANDARD* h, const char* msg, int size, Ms now)
{
	auto as = [&](auto& out) {
		std::memset(&out, 0, sizeof(out));
		std::memcpy(&out, msg, std::min<size_t>(size, sizeof(out)));
	};
	switch (h->Type)
	{
	case _MSG_CreateMob:
	case _MSG_CreateMobTrade:
	{
		static MSG_CreateMob m;
		as(m);
		if (m.MobID == id_)
		{
			x_ = m.PosX;
			y_ = m.PosY;
			hp_ = m.Score.Hp;
			maxHp_ = std::max(1, m.Score.MaxHp);
			break;
		}
		Seen& s = mobs_[m.MobID];
		s.x = m.PosX;
		s.y = m.PosY;
		s.name.assign(m.MobName, strnlen(m.MobName, NAME_LENGTH));
		for (char& c : s.name)
			if (c == '_')
				c = ' ';
		if (h->Type == _MSG_CreateMob)
		{
			s.hp = m.Score.Hp;
			s.maxHp = m.Score.MaxHp;
			s.level = m.Score.Level;
		}
		break;
	}
	case _MSG_RemoveMob:
		mobs_.erase(h->ID);
		if (h->ID == target_)
			target_ = 0;
		break;
	case _MSG_Action:
	case _MSG_Action2:
	case _MSG_Action3:
	{
		MSG_Action m;
		as(m);
		if (h->ID == id_)
		{
			const int fromX = x_, fromY = y_;
			x_ = m.TargetX;
			y_ = m.TargetY;
			// O GetAction do TMSrv sempre põe Effect 1: o teleporte (DoTeleport) e a correção de
			// posição (_MSG_Action3, quando o movimento foi recusado) chegam iguais.
			if (m.Effect == 1)
			{
				route_.clear();
				target_ = 0;
				const bool fix = h->Type == _MSG_Action3;
				Count(fix ? "position_fixed" : "teleported");
				char buf[200];
				std::snprintf(buf, sizeof(buf), "%s: %s de %d,%d para %d,%d (%s; tipo 0x%X vel %d de %d,%d; "
					"enviados 0x%X 0x%X 0x%X; hp %d)", plan_.account.c_str(), fix ? "posição corrigida" : "teleporte",
					fromX, fromY, x_, y_, ActName(), static_cast<unsigned short>(h->Type), m.Speed, m.PosX, m.PosY,
					static_cast<unsigned short>(lastSent_[0]), static_cast<unsigned short>(lastSent_[1]),
					static_cast<unsigned short>(lastSent_[2]), hp_);
				stats.Note(buf);
			}
			else if (!route_.empty() && Dist(route_.front().first, route_.front().second) > kStep * 2)
			{
				route_.clear();
			}
		}
		else
		{
			auto it = mobs_.find(h->ID);
			if (it != mobs_.end())
			{
				it->second.x = m.TargetX;
				it->second.y = m.TargetY;
			}
		}
		break;
	}
	case _MSG_CreateItem:
	{
		MSG_CreateItem m;
		as(m);
		Ground& g = ground_[m.ItemID];
		g.x = m.GridX;
		g.y = m.GridY;
		g.item = m.Item;
		if (dropItem_ && m.Item.sIndex == dropItem_ && Dist(g.x, g.y) <= 4)
		{
			groundId_ = m.ItemID;
			groundItem_ = g;
			dropItem_ = 0;
		}
		break;
	}
	case _MSG_DecayItem:
	{
		MSG_DecayItem m;
		as(m);
		ground_.erase(m.ItemID);
		break;
	}
	case _MSG_CNFGetItem:
	{
		MSG_CNFGetItem m;
		as(m);
		if (m.DestType == ITEM_PLACE_CARRY && m.DestPos >= 0 && m.DestPos < MAX_CARRY)
			carry_[m.DestPos] = m.Item;
		Count("pickups");
		break;
	}
	case _MSG_CNFDropItem:
	{
		MSG_CNFDropItem m;
		as(m);
		if (m.SourType == ITEM_PLACE_CARRY && m.SourPos >= 0 && m.SourPos < MAX_CARRY)
			carry_[m.SourPos] = STRUCT_ITEM{};
		Count("drops");
		break;
	}
	case _MSG_Sell:
	{
		// O eco da venda ao NPC: o cliente tira o item da vaga (TMFieldScene::OnPacketSell).
		MSG_Sell m;
		as(m);
		if (m.MyType == ITEM_PLACE_CARRY && m.MyPos >= 0 && m.MyPos < MAX_CARRY)
			carry_[m.MyPos] = STRUCT_ITEM{};
		else if (m.MyType == ITEM_PLACE_EQUIP && m.MyPos >= 0 && m.MyPos < MAX_EQUIP)
			equip_[m.MyPos] = STRUCT_ITEM{};
		Count("sold");
		break;
	}
	case _MSG_SendItem:
	{
		MSG_SendItem m;
		as(m);
		if (m.DestType == ITEM_PLACE_CARRY && m.DestPos >= 0 && m.DestPos < MAX_CARRY)
			carry_[m.DestPos] = m.Item;
		else if (m.DestType == ITEM_PLACE_EQUIP && m.DestPos >= 0 && m.DestPos < MAX_EQUIP)
			equip_[m.DestPos] = m.Item;
		break;
	}
	case _MSG_UpdateCarry:
	{
		static MSG_UpdateCarry m;
		as(m);
		std::memcpy(carry_, m.Carry, sizeof(carry_));
		coin_ = m.Coin;
		break;
	}
	case _MSG_UpdateEtc:
	{
		MSG_UpdateEtc m;
		as(m);
		coin_ = m.Coin;
		break;
	}
	case _MSG_UpdateScore:
	{
		static MSG_UpdateScore m;
		as(m);
		if (h->ID == id_)
		{
			hp_ = m.Score.Hp;
			maxHp_ = std::max(1, m.Score.MaxHp);
			level_ = m.Score.Level;
			if (hp_ > 0 && dead_)
				dead_ = false;
		}
		else
		{
			auto it = mobs_.find(h->ID);
			if (it != mobs_.end())
				it->second.hp = m.Score.Hp;
		}
		break;
	}
	case _MSG_SetHpMp:
	{
		MSG_SetHpMp m;
		as(m);
		hp_ = m.Hp;
		if (hp_ > 0 && dead_)
			dead_ = false;
		break;
	}
	case _MSG_SetHpDam:
	{
		MSG_SetHpDam m;
		as(m);
		if (h->ID == id_)
			hp_ = m.Hp;
		else if (mobs_.count(h->ID))
			mobs_[h->ID].hp = m.Hp;
		break;
	}
	case _MSG_AttackOne:
	case _MSG_AttackTwo:
	case _MSG_Attack:
	{
		// O dano em cada alvo; o cliente desconta do HP que mostra.
		const size_t off = offsetof(MSG_AttackOne, Dam);
		if (static_cast<size_t>(size) <= off)
			break;
		const int n = std::min<int>((size - static_cast<int>(off)) / static_cast<int>(sizeof(STRUCT_DAM)), MAX_TARGET);
		for (int i = 0; i < n; i++)
		{
			STRUCT_DAM d;
			std::memcpy(&d, msg + off + i * sizeof(STRUCT_DAM), sizeof(d));
			if (d.Damage <= 0)
				continue;
			if (d.TargetID == id_)
				hp_ = std::max(0, hp_ - d.Damage);
			else
			{
				auto it = mobs_.find(d.TargetID);
				if (it != mobs_.end())
					it->second.hp = std::max(0, it->second.hp - d.Damage);
			}
		}
		break;
	}
	case _MSG_CNFMobKill:
	{
		MSG_CNFMobKill m;
		as(m);
		if (m.KilledMob == id_)
		{
			if (!dead_)
				Count("deaths");
			dead_ = true;
			hp_ = 0;
			deadAt_ = now;
			restartAt_ = now + 3000 + Rand(3000);
			route_.clear();
			target_ = 0;
		}
		else
		{
			if (m.Killer == id_)
				Count("kills");
			if (m.KilledMob == target_)
				target_ = 0;
			mobs_.erase(m.KilledMob);
		}
		break;
	}
	case _MSG_Trade:
	{
		static MSG_Trade m;
		as(m);
		tradeFrom_ = m.OpponentID;
		break;
	}
	case _MSG_CNFCheck:
		tradeCheck_ = true;
		break;
	case _MSG_QuitTrade:
		tradeClosed_ = true;
		tradeFrom_ = 0;
		break;
	case _MSG_SendReqParty:
	{
		MSG_SendReqParty m;
		as(m);
		partyInvite_ = m.Leader.PartyID;
		break;
	}
	case _MSG_CNFAddParty:
		partyLeader_ = 1;
		break;
	case _MSG_RemoveParty:
		partyLeader_ = 0;
		break;
	case _MSG_CombineComplete:
	{
		MSG_STANDARDPARM m;
		as(m);
		combineResult_ = m.Parm;
		break;
	}
	case _MSG_ShopList:
		shopOpen_ = true;
		break;
	case _MSG_CloseShop:
		shopOpen_ = false;
		break;
	case _MSG_MessageChat:
	case _MSG_MessageWhisper:
		Count("chat_recv");
		break;
	default:
		break;
	}
}

// ---------------------------------------------------------------------------------------------
// Laço
// ---------------------------------------------------------------------------------------------

void Bot::Tick(Ms now)
{
	switch (phase_)
	{
	case Phase::Offline:
		if (!stopping_ && reconnectAt_ && now >= reconnectAt_)
			Connect(now);
		return;
	case Phase::Connecting:
	case Phase::WaitAccount:
	case Phase::WaitSecure:
	case Phase::WaitChar:
	case Phase::WaitLogout:
		if (now > phaseDeadline_)
		{
			static const char* const kName[] = { "", "timeout_connect", "timeout_account", "timeout_numeric", "timeout_char", "",
				"timeout_logout" };
			Count(kName[static_cast<int>(phase_)]);
			stats.Note(plan_.account + ": " + kName[static_cast<int>(phase_)]);
			Close(now, 5000 + Rand(5000), true);
		}
		return;
	case Phase::SelChar:
		if (now >= phaseDeadline_)
		{
			SendCharacterLogin(now);
			phase_ = Phase::WaitChar;
			phaseDeadline_ = now + kLoginTimeout;
		}
		return;
	case Phase::Playing:
		Play(now);
		return;
	case Phase::Done:
		return;
	}
}

void Bot::BeginStop(Ms now)
{
	stopping_ = true;
	Release();
	if (act_ == Act::Led)
		act_ = Act::None;
	if (phase_ == Phase::Playing)
	{
		Halt();
		act_ = Act::None;
		SendSignal(_MSG_CharacterLogout, now);
		phase_ = Phase::WaitLogout;
		phaseDeadline_ = now + 30000;
	}
	else if (phase_ != Phase::WaitLogout)
	{
		Close(now, 0, true);
		phase_ = Phase::Done;
	}
}

void Bot::GoTo(int x, int y)
{
	route_.clear();
	for (const auto& p : world_.Route(x_, y_, x, y, level_, kStep))
		route_.push_back(p);
}

void Bot::Halt()
{
	route_.clear();
}

int Bot::Dist(int x, int y) const
{
	return std::max(std::abs(x - x_), std::abs(y - y_));
}

int Bot::FindCarry(int index, int from) const
{
	for (int i = from; i < MAX_CARRY - 4; i++)
		if (carry_[i].sIndex == index)
			return i;
	return -1;
}

std::vector<int> Bot::FindCarryAll(int index) const
{
	std::vector<int> out;
	for (int i = 0; i < MAX_CARRY - 4; i++)
		if (carry_[i].sIndex == index)
			out.push_back(i);
	return out;
}

int Bot::FreeCarry(int skip) const
{
	STRUCT_ITEM tmp[MAX_CARRY];
	std::memcpy(tmp, carry_, sizeof(tmp));
	for (int i = 0; i < MAX_CARRY - 4; i++)
		if (i != skip && carry_[i].sIndex == 0 && BASE_CarryUsable(tmp, i))
			return i;
	return -1;
}

int Bot::FreeCarryCount() const
{
	STRUCT_ITEM tmp[MAX_CARRY];
	std::memcpy(tmp, carry_, sizeof(tmp));
	int n = 0;
	for (int i = 0; i < MAX_CARRY - 4; i++)
		if (carry_[i].sIndex == 0 && BASE_CarryUsable(tmp, i))
			n++;
	return n;
}

namespace
{

int PickLoot(const STRUCT_ITEM* carry, const World& w, bool wantSellable)
{
	STRUCT_ITEM tmp[MAX_CARRY];
	std::memcpy(tmp, carry, sizeof(tmp));
	int junkSeen = 0;
	for (int i = 0; i < MAX_CARRY - 4; i++)
	{
		if (!BASE_CarryUsable(tmp, i))
			continue;
		const int idx = carry[i].sIndex;
		if (idx <= 0 || idx >= MAX_ITEMLIST)
			continue;
		if (idx == w.potion || idx == w.returnScroll || idx == 412 || idx == 413 || idx == 2441)
			continue;
		if (idx == w.junk && ++junkSeen <= 4)
			continue;
		STRUCT_ITEM it = carry[i];
		const bool sellable = idx != 3193 && idx != 3194 && idx != 747 &&
			g_pItemList[idx].nPrice >= 0 && BASE_GetItemAbility(&it, EF_VOLATILE) != 1;
		if (sellable == wantSellable)
			return i;
	}
	return -1;
}

}  // namespace

int Bot::SellableLoot() const { return PickLoot(carry_, world_, true); }

int Bot::UnsellableLoot() const { return PickLoot(carry_, world_, false); }

int Bot::CountCarry(int index) const
{
	int n = 0;
	for (int i = 0; i < MAX_CARRY - 4; i++)
		if (carry_[i].sIndex == index)
		{
			STRUCT_ITEM tmp = carry_[i];
			n += std::max(1, BASE_GetItemAmount(&tmp));
		}
	return n;
}

void Bot::Play(Ms now)
{
	if (dead_)
	{
		if (now >= restartAt_)
		{
			SendSignal(_MSG_Restart, now);
			Count("restarts");
			restartAt_ = now + 10000;	// de novo, se o renascimento não chegar
		}
		return;
	}

	// O passo seguinte do caminho.
	if (!route_.empty() && now >= nextMove_)
	{
		const auto [x, y] = route_.front();
		route_.pop_front();
		SendMove(x, y, now);
		nextMove_ = now + kMoveGap + Rand(250);
	}

	// Poção quando o HP cai (menos no meio de uma troca: o _MSG_UseItem a desfaz).
	if (act_ != Act::Led && act_ != Act::Joint && hp_ * 100 < maxHp_ * 45 && now >= nextPotion_)
	{
		const int s = FindCarry(world_.potion);
		if (s >= 0)
		{
			SendUseItem(s, 0, 0, now);
			Count("potions");
			nextPotion_ = now + 1500 + Rand(500);
		}
	}

	switch (act_)
	{
	case Act::None:
		ChooseActivity(now);
		break;
	case Act::Hunt:
		Hunt(now);
		break;
	case Act::Shop:
		Shop(now);
		break;
	case Act::Drop:
		Drop(now);
		break;
	case Act::Combine:
		Combine(now);
		break;
	case Act::Refine:
		Refine(now);
		break;
	case Act::Scroll:
		Scroll(now);
		break;
	case Act::Chat:
		Chat(now);
		break;
	case Act::Joint:
		RunJoint(now);
		break;
	case Act::Led:
		break;	// o par guia
	}
}

void Bot::ChooseActivity(Ms now)
{
	if (now < nextChoice_ || stopping_)
		return;
	step_ = 0;
	stepAt_ = now;
	racing_ = false;

	// Sem poção ou com o inventário quase cheio: loja.
	if ((CountCarry(world_.potion) < 10 && FreeCarry() >= 0 && coin_ > 2000) || FreeCarryCount() <= 4)
	{
		act_ = Act::Shop;
		return;
	}

	// Ação a dois, guiada pelo bot par quando o ímpar está livre.
	Bot* buddy = plan_.buddy >= 0 && plan_.index % 2 == 0 ? fleet_.Get(plan_.buddy) : nullptr;
	if (buddy && buddy->Playing() && !buddy->dead_ && !buddy->stopping_ && buddy->act_ != Act::Led &&
		buddy->FreeCarryCount() > 4 && Rand(100) < 18)
	{
		const int r = Rand(100);
		if (!opt_.races || r < 45)
			joint_ = Rand(2) ? Joint::Trade : Joint::Party;
		else if (r < 65)
			joint_ = Joint::PickupRace;
		else if (r < 85)
			joint_ = Joint::TradeConfirmCancel;
		else
			joint_ = Joint::TradeDisconnect;
		Lead(*buddy, now);
		return;
	}

	const int sanc = equip_[6].sIndex > 0 ? BASE_GetItemSanc(&equip_[6]) : 99;
	struct Choice
	{
		Act act;
		int weight;
	};
	const Choice choices[] = {
		{ Act::Hunt, plan_.daredevil ? 75 : 55 },
		{ Act::Shop, 5 },
		{ Act::Drop, FindCarry(world_.junk) >= 0 ? 6 : 0 },
		{ Act::Combine, (CountCarry(413) >= 7 || CountCarry(2441) >= 3) ? 4 : 0 },
		{ Act::Refine, (FindCarry(412) >= 0 && sanc < 6) ? 4 : 0 },
		{ Act::Scroll, FindCarry(world_.returnScroll) >= 0 ? 2 : 0 },
		{ Act::Chat, 6 },
		{ Act::None, 4 },	// relogin ou reconexão
	};
	int total = 0;
	for (const Choice& c : choices)
		total += c.weight;
	int r = Rand(total);
	Act pick = Act::Hunt;
	for (const Choice& c : choices)
	{
		if (r < c.weight)
		{
			pick = c.act;
			break;
		}
		r -= c.weight;
	}
	if (pick == Act::None)
	{
		if (Rand(3))
		{
			// Logout do personagem e volta pela seleção.
			Halt();
			SendSignal(_MSG_CharacterLogout, now);
			phase_ = Phase::WaitLogout;
			phaseDeadline_ = now + 20000;
			Count("relogs");
		}
		else
		{
			Count("reconnects");
			Close(now, 3000 + Rand(4000), true);
		}
		return;
	}
	act_ = pick;
	if (pick == Act::Hunt)
		actUntil_ = now + 60000 + Rand(120000);
}

void Bot::Hunt(Ms now)
{
	if (plan_.spot < 0 || now >= actUntil_)
	{
		Finish(now);
		return;
	}
	if (FreeCarryCount() <= 4)
	{
		Halt();
		Finish(now);
		return;
	}
	const Spot& spot = world_.spots[plan_.spot];
	if (target_ == 0 && Dist(spot.x, spot.y) > 25)
	{
		// A caminho da área: a caça só conta o tempo lá.
		actUntil_ = std::max(actUntil_, now + 60000);
		if (!Walking())
		{
			GoTo(spot.x + Rand(9) - 4, spot.y + Rand(9) - 4);
			if (!Walking())
			{
				Count("no_route");
				Finish(now);
			}
		}
		return;
	}

	if (target_)
	{
		auto it = mobs_.find(target_);
		if (it == mobs_.end() || now - targetSince_ > 45000)
		{
			ignore_[target_] = now + 60000;
			target_ = 0;
			Halt();
		}
	}
	if (!target_)
	{
		int best = 0, bestDist = INT_MAX;
		for (const auto& [id, s] : mobs_)
		{
			if (id < MAX_USER || s.hp <= 0 || !world_.Huntable(s.name.c_str()))
				continue;
			auto ig = ignore_.find(id);
			if (ig != ignore_.end() && ig->second > now)
				continue;
			const int d = Dist(s.x, s.y);
			if (d <= 14 && d < bestDist)
			{
				best = id;
				bestDist = d;
			}
		}
		if (!best)
		{
			if (!Walking() && Rand(40) == 0)
				GoTo(spot.x + Rand(21) - 10, spot.y + Rand(21) - 10);
			return;
		}
		target_ = best;
		targetSince_ = now;
		Halt();
	}

	const Seen& t = mobs_[target_];
	if (Dist(t.x, t.y) > 1)
	{
		if (!Walking())
		{
			const int dx = Sign(x_ - t.x), dy = Sign(y_ - t.y);
			GoTo(t.x + (dx || dy ? dx : 1), t.y + dy);
		}
		return;
	}
	Halt();
	if (now >= nextAttack_ && now >= nextMove_ - kMoveGap + 300)
	{
		SendAttack(target_, now);
		nextAttack_ = now + kAttackGap + Rand(300);
	}
}

void Bot::Shop(Ms now)
{
	switch (step_)
	{
	case 0:
		shop_ = world_.ShopSelling(world_.potion, x_, y_, shopPos_);
		if (shop_ < 0)
		{
			Finish(now);
			return;
		}
		GoTo(world_.shops[shop_].x + Rand(5) - 2, world_.shops[shop_].y + 2 + Rand(2));
		step_ = 1;
		stepAt_ = now;
		return;
	case 1:
	{
		if (Walking())
		{
			if (now - stepAt_ > 15 * 60000)
			{
				Count("shop_too_far");
				Halt();
				Finish(now);
			}
			return;
		}
		const ::lb::Shop& s = world_.shops[shop_];
		shopNpc_ = 0;
		for (const auto& [id, m] : mobs_)
			if (id >= MAX_USER && m.name == s.name && Dist(m.x, m.y) <= 8)
				shopNpc_ = id;
		if (!shopNpc_)
		{
			if (Dist(s.x, s.y) > 3 && now - stepAt_ < 20 * 60000)
			{
				GoTo(s.x + 1, s.y + 1);
				return;
			}
			Count("shop_npc_missing");
			std::string near;
			for (const auto& [id, m] : mobs_)
				if (id >= MAX_USER && Dist(m.x, m.y) <= 12)
					near += " " + m.name + "@" + std::to_string(m.x) + "," + std::to_string(m.y);
			char buf[96];
			std::snprintf(buf, sizeof(buf), " (loja em %d,%d, eu em %d,%d; perto:", s.x, s.y, x_, y_);
			stats.Note(plan_.account + ": não vi " + s.name + buf + near.substr(0, 300) + ")");
			Finish(now);
			return;
		}
		shopOpen_ = false;
		MSG_REQShopList m{};
		m.Type = _MSG_REQShopList;
		m.TargetID = static_cast<unsigned short>(shopNpc_);
		Send(&m, sizeof(m), now);
		step_ = 2;
		stepAt_ = now;
		return;
	}
	case 2:
		if (shopOpen_ || now - stepAt_ > 3000)
		{
			sellSlot_ = -1;
			soldThisVisit_ = 0;
			buys_ = 1 + Rand(3);
			step_ = 3;
			stepAt_ = now - 2000;
		}
		return;
	case 3:
	{
		if (sellSlot_ >= 0)
		{
			if (carry_[sellSlot_].sIndex != 0 && now - stepAt_ <= 2500)
				return;
			sellSlot_ = -1;
			if (now - stepAt_ < 300)
				return;
		}
		const int s = SellableLoot();
		if (s >= 0 && soldThisVisit_ < 15)
		{
			MSG_Sell m{};
			m.Type = _MSG_Sell;
			m.TargetID = static_cast<unsigned short>(shopNpc_);
			m.MyType = ITEM_PLACE_CARRY;
			m.MyPos = static_cast<short>(s);
			Send(&m, sizeof(m), now);
			Count("sells");
			sellSlot_ = s;
			soldThisVisit_++;
			stepAt_ = now;
			return;
		}
		if (FreeCarryCount() <= 4)
		{
			const int u = UnsellableLoot();
			if (u >= 0)
			{
				MSG_DeleteItem m{};
				m.Type = _MSG_DeleteItem;
				m.Slot = u;
				m.sIndex = carry_[u].sIndex;
				Send(&m, sizeof(m), now);
				carry_[u] = STRUCT_ITEM{};
				Count("deleted");
				stepAt_ = now;
				return;
			}
		}
		step_ = 4;
		stepAt_ = now - 2000;
		return;
	}
	case 4:
	{
		if (now - stepAt_ < 1200)
			return;
		stepAt_ = now;
		const int slot = FreeCarry();
		const int price = g_pItemList[world_.potion].nPrice;
		if (buys_ <= 0 || slot < 0 || FreeCarryCount() <= 4 || coin_ < price * 2)
		{
			step_ = 5;
			return;
		}
		MSG_Buy m{};
		m.Type = _MSG_Buy;
		m.TargetID = static_cast<unsigned short>(shopNpc_);
		m.TargetCarryPos = static_cast<short>(shopPos_);
		m.MyCarryPos = static_cast<short>(slot);
		Send(&m, sizeof(m), now);
		Count("buys");
		buys_--;
		if (opt_.races && Rand(10) == 0)
		{
			// Corrida: a compra e a queda da conexão juntas.
			stats.races["buy_disconnect"]++;
			Close(now, 5000 + Rand(4000), true);
		}
		return;
	}
	default:
	{
		if (soldThisVisit_ == 0)
		{
			const int j = FindCarry(world_.junk);
			if (j >= 0 && Rand(2) == 0)
			{
				MSG_Sell m{};
				m.Type = _MSG_Sell;
				m.TargetID = static_cast<unsigned short>(shopNpc_);
				m.MyType = ITEM_PLACE_CARRY;
				m.MyPos = static_cast<short>(j);
				Send(&m, sizeof(m), now);
				Count("sells");
			}
		}
		Finish(now);
		return;
	}
	}
}

void Bot::Drop(Ms now)
{
	switch (step_)
	{
	case 0:
	{
		const int slot = FindCarry(world_.junk);
		if (slot < 0)
		{
			Finish(now);
			return;
		}
		Halt();
		dropItem_ = world_.junk;
		groundId_ = 0;
		SendDrop(slot, now);
		step_ = 1;
		stepAt_ = now;
		return;
	}
	case 1:
		if (groundId_)
		{
			step_ = 2;
			stepAt_ = now;
		}
		else if (now - stepAt_ > 5000)
		{
			dropItem_ = 0;
			Count("drop_unseen");
			Finish(now);
		}
		return;
	default:
		if (now - stepAt_ < 1200)
			return;
		{
			const int slot = FreeCarry();
			if (slot >= 0 && ground_.count(groundId_))
				SendGetItem(groundId_, groundItem_, slot, now);
		}
		Finish(now);
		return;
	}
}

void Bot::Combine(Ms now)
{
	if (step_ == 0)
	{
		std::vector<int> slots = FindCarryAll(413);
		short type = _MSG_CombineItemOdin;
		if (slots.size() >= 7)
			slots.resize(7);
		else
		{
			slots = FindCarryAll(2441);
			type = _MSG_CombineItemEhre;
			if (slots.size() < 3)
			{
				Finish(now);
				return;
			}
			slots.resize(3);
		}
		Halt();
		combineResult_ = -1;
		SendCombine(type, slots, now);
		Count(type == _MSG_CombineItemOdin ? "combine_odin" : "combine_ehre");
		if (opt_.races && Rand(3) == 0)
		{
			// Corrida: a mesma composição duas vezes seguidas.
			SendCombine(type, slots, now);
			stats.races["double_combine"]++;
		}
		step_ = 1;
		stepAt_ = now;
		return;
	}
	if (now - stepAt_ > 2000)
		Finish(now);
}

void Bot::Refine(Ms now)
{
	if (step_ == 0)
	{
		const int s = FindCarry(412);
		if (s < 0 || equip_[6].sIndex <= 0 || BASE_GetItemSanc(&equip_[6]) >= 6)
		{
			Finish(now);
			return;
		}
		SendUseItem(s, ITEM_PLACE_EQUIP, 6, now);
		Count("refines");
		step_ = 1;
		stepAt_ = now;
		return;
	}
	if (now - stepAt_ > 1500)
		Finish(now);
}

void Bot::Scroll(Ms now)
{
	if (step_ == 0)
	{
		const int s = FindCarry(world_.returnScroll);
		if (s < 0)
		{
			Finish(now);
			return;
		}
		Halt();
		target_ = 0;
		SendUseItem(s, 0, 0, now);
		Count("scrolls");
		step_ = 1;
		stepAt_ = now;
		return;
	}
	if (now - stepAt_ > 2000)
		Finish(now);
}

void Bot::Chat(Ms now)
{
	char text[64];
	std::snprintf(text, sizeof(text), "ola de %s (%d)", plan_.name.c_str(), Rand(1000));
	if (plan_.buddy >= 0 && Rand(2))
	{
		Bot* b = fleet_.Get(plan_.buddy);
		if (b && b->Playing())
			SendWhisper(b->plan_.name, text, now);
		else
			SendChat(text, now);
	}
	else
		SendChat(text, now);
	Count("chats");
	Finish(now);
}

// ---------------------------------------------------------------------------------------------
// Ação a dois: o bot par guia, o ímpar obedece
// ---------------------------------------------------------------------------------------------

void Bot::Lead(Bot& follower, Ms now)
{
	follower.Halt();
	follower.target_ = 0;
	follower.act_ = Act::Led;
	follower.led_ = this;
	led_ = &follower;
	act_ = Act::Joint;
	step_ = 0;
	stepAt_ = now;
	Halt();
	target_ = 0;
}

void Bot::Release()
{
	if (!led_)
		return;
	Bot* other = led_;
	led_ = nullptr;
	if (other->led_ == this)
	{
		other->led_ = nullptr;
		if (other->act_ == Act::Led)
		{
			other->act_ = Act::None;
			other->nextChoice_ = 0;
		}
		if (other->act_ == Act::Joint)
			other->act_ = Act::None;
	}
}

void Bot::EndJoint(Ms now, const char* outcome)
{
	static const char* const kName[] = { "trade", "trade_confirm_cancel", "trade_disconnect", "party", "pickup_race" };
	stats.count[std::string("joint_") + kName[static_cast<int>(joint_)] + "_" + outcome]++;
	Release();
	Finish(now);
}

void Bot::RunJoint(Ms now)
{
	Bot* f = led_;
	if (!f || !f->Playing() || f->dead_ || dead_)
	{
		EndJoint(now, "parceiro_saiu");
		return;
	}
	const Ms since = now - stepAt_;
	auto next = [&](int s) {
		step_ = s;
		stepAt_ = now;
	};

	if (step_ == 0)
	{
		// O encontro: o ímpar vem para o lado do par.
		if (Dist(f->x_, f->y_) <= 2)
		{
			if (!f->Walking())
				next(1);
			return;
		}
		if (since > 90000)
		{
			EndJoint(now, "sem_encontro");
			return;
		}
		if (!f->Walking())
		{
			f->GoTo(x_ + 1, y_);
			if (!f->Walking())
			{
				EndJoint(now, "sem_caminho");
				return;
			}
		}
		return;
	}

	switch (joint_)
	{
	case Joint::Trade:
	case Joint::TradeConfirmCancel:
	case Joint::TradeDisconnect:
		switch (step_)
		{
		case 1:
			tradeFrom_ = f->tradeFrom_ = 0;
			tradeCheck_ = f->tradeCheck_ = false;
			tradeClosed_ = f->tradeClosed_ = false;
			SendTrade(f->id_, {}, 0, false, now);
			next(2);
			return;
		case 2:
			if (f->tradeFrom_ == id_)
			{
				f->SendTrade(id_, {}, 0, false, now);
				next(3);
			}
			else if (since > 5000)
				EndJoint(now, "pedido_perdido");
			return;
		case 3:
		{
			if (since < 800)
				return;
			const int j = FindCarry(world_.junk);
			std::vector<int> slots;
			if (j >= 0)
				slots.push_back(j);
			groundId_ = 100 + Rand(900);	// o dinheiro da oferta (reaproveita o campo)
			SendTrade(f->id_, slots, std::min(groundId_, coin_), false, now);
			if (joint_ == Joint::TradeDisconnect)
			{
				// Corrida: quem ofereceu cai com a troca aberta.
				stats.races["trade_disconnect"]++;
				f->Halt();
				Close(now, 4000 + Rand(3000), true);
				return;
			}
			next(4);
			return;
		}
		case 4:
		{
			if (since < 800)
				return;
			const int j = FindCarry(world_.junk);
			std::vector<int> slots;
			if (j >= 0)
				slots.push_back(j);
			SendTrade(f->id_, slots, std::min(groundId_, coin_), true, now);
			if (joint_ == Joint::TradeConfirmCancel)
			{
				// Corrida: um confirma e o outro desiste no mesmo instante.
				f->SendSignal(_MSG_QuitTrade, now);
				stats.races["trade_confirm_cancel"]++;
				next(6);
				return;
			}
			next(5);
			return;
		}
		case 5:
			if (tradeCheck_ || since > 2000)
			{
				f->SendTrade(id_, {}, 0, true, now);
				next(6);
			}
			return;
		default:
			if (tradeClosed_ || f->tradeClosed_ || since > 3000)
			{
				if (joint_ == Joint::Trade)
					Count(tradeClosed_ || f->tradeClosed_ ? "trades" : "trade_no_close");
				EndJoint(now, "ok");
			}
			return;
		}
	case Joint::Party:
		switch (step_)
		{
		case 1:
		{
			f->partyInvite_ = 0;
			MSG_SendReqParty m{};
			m.Type = _MSG_SendReqParty;
			m.Leader.PartyID = static_cast<short>(id_);
			m.Leader.Class = static_cast<char>(plan_.cls);
			m.Leader.Level = static_cast<short>(level_);
			std::strncpy(m.Leader.MobName, plan_.name.c_str(), NAME_LENGTH - 1);
			m.TargetID = f->id_;
			Send(&m, sizeof(m), now);
			next(2);
			return;
		}
		case 2:
			if (f->partyInvite_ == id_)
			{
				MSG_AcceptParty m{};
				m.Type = _MSG_AcceptParty;
				m.LeaderID = static_cast<short>(id_);
				std::strncpy(m.MobName, plan_.name.c_str(), NAME_LENGTH - 1);
				f->Send(&m, sizeof(m), now);
				next(3);
			}
			else if (since > 5000)
				EndJoint(now, "convite_perdido");
			return;
		case 3:
			if (since < 1500)
				return;
			SendWhisper("", "=vamos", now);
			f->SendWhisper("", "=bora", now);
			Count("party_chats");
			next(4);
			return;
		default:
		{
			if (since < 3000)
				return;
			MSG_RemoveParty m{};
			m.Type = _MSG_RemoveParty;
			m.Leaderconn = 0;
			f->Send(&m, sizeof(m), now);
			Count("parties");
			EndJoint(now, "ok");
			return;
		}
		}
	case Joint::PickupRace:
		switch (step_)
		{
		case 1:
		{
			const int slot = FindCarry(world_.junk);
			if (slot < 0)
			{
				EndJoint(now, "sem_item");
				return;
			}
			dropItem_ = world_.junk;
			groundId_ = 0;
			SendDrop(slot, now);
			next(2);
			return;
		}
		case 2:
			if (groundId_ && f->ground_.count(groundId_))
				next(3);
			else if (since > 5000)
			{
				dropItem_ = 0;
				EndJoint(now, "item_sumiu");
			}
			return;
		case 3:
		{
			// Corrida: os dois pegam o mesmo item no mesmo instante.
			const int a = FreeCarry(), b = f->FreeCarry();
			if (a >= 0)
				SendGetItem(groundId_, groundItem_, a, now);
			if (b >= 0)
				f->SendGetItem(groundId_, groundItem_, b, now);
			stats.races["pickup_race"]++;
			next(4);
			return;
		}
		default:
			if (since > 2000)
				EndJoint(now, "ok");
			return;
		}
	}
}

}  // namespace lb
