/// @file sc_social.cpp
/// @brief Cenários sociais: chat, sussurro, comandos, GM, grupo, guilda, aliança, guerra, desafio.
#include "Scenario.h"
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

/// Dois jogadores lado a lado.
std::pair<Player*, Player*> Pair(const Char& ca = Char(), const Char& cb = Char())
{
	Player& a = Login(ca);
	Player& b = Login(cb);
	b.Teleport(a.X() + 1, a.Y());
	a.Clear();
	b.Clear();
	return { &a, &b };
}

bool GotWhisperFrom(const Player& p, const Player& from, const char* text)
{
	return p.Got(_MSG_MessageWhisper, [&](const Packet& m) {
		const MSG_MessageWhisper w = m.As<MSG_MessageWhisper>();
		return std::strncmp(w.MobName, from.MOB().MobName, NAME_LENGTH) == 0 && std::strstr(w.String, text);
	});
}

/// Um personagem mestre de guilda (GuildLevel 9) da guilda `guild`.
Char GuildMaster(int guild, int coin = 0)
{
	Char c;
	c.coin = coin;
	c.edit = [guild](STRUCT_MOB& m, STRUCT_MOBEXTRA&) {
		m.Guild = static_cast<unsigned short>(guild);
		m.GuildLevel = 9;
	};
	return c;
}

void SendParty(Player& leader, const Player& target)
{
	MSG_SendReqParty m{};
	m.Type = _MSG_SendReqParty;
	m.Leader.PartyID = static_cast<short>(leader.id);
	m.TargetID = target.id;
	leader.Send(m);
}

void AcceptParty(Player& member, const Player& leader)
{
	MSG_AcceptParty m{};
	m.Type = _MSG_AcceptParty;
	m.LeaderID = static_cast<short>(leader.id);
	std::strncpy(m.MobName, leader.MOB().MobName, NAME_LENGTH - 1);
	member.Send(m);
}

}  // namespace

/// O chat normal vai para quem está perto, não volta para quem falou; calado, não sai.
SCENARIO(social_chat_grid)
{
	auto pair = Pair();
	Player* a = pair.first;
	Player* b = pair.second;
	a->Say("ola do cenario");
	CHECK(b->Got(_MSG_MessageChat, [&](const Packet& m) {
		return m.As<MSG_MessageChat>().ID == a->id && std::strstr(m.As<MSG_MessageChat>().String, "ola do cenario");
	}));
	CHECK(!a->Got(_MSG_MessageChat));

	a->User().MuteChat = 1;
	b->Clear();
	a->Say("calado");
	CHECK(a->SawMessage(_NN_No_Speak));
	CHECK(!b->Got(_MSG_MessageChat));
}

/// O sussurro chega só ao destino, com o nome de quem mandou; ninguém com o nome, ou quem recusa
/// sussurros, dá o aviso.
SCENARIO(social_whisper)
{
	auto pair = Pair();
	Player* a = pair.first;
	Player* b = pair.second;
	Player& far = Login();
	far.Teleport(2300, 2300);
	far.Clear();
	a->Command(far.MOB().MobName, "segredo");
	CHECK(GotWhisperFrom(far, *a, "segredo"));
	CHECK(!b->Got(_MSG_MessageWhisper));

	a->Command("NinguemAqui", "oi");
	CHECK(a->SawMessage(_NN_Not_Connected));

	far.User().Whisper = 1;
	far.Clear();
	a->Clear();
	a->Command(far.MOB().MobName, "de novo");
	CHECK(a->SawMessage(_NN_Deny_Whisper));
	CHECK(!far.Got(_MSG_MessageWhisper));
}

/// Comando de jogador pelo sussurro: "day" responde o dia do evento.
SCENARIO(social_player_command_day)
{
	Player& p = Login();
	p.Command("day");
	CHECK(p.SawText("!#11"));
}

/// Os comandos de GM ("gm" no nome, o comando no texto) exigem o nível de GM: 1008 para o set,
/// e quem não é GM não muda nada. O GM (nível 999 em diante) entra com o Admin ligado.
SCENARIO(social_gm_commands)
{
	Player& normal = Login();
	const int coin = normal.MOB().Coin;
	normal.Command("gm", "+set coin 4321");
	CHECK_EQ(normal.MOB().Coin, coin);

	Char c;
	c.gm = true;
	c.edit = [](STRUCT_MOB& m, STRUCT_MOBEXTRA&) { m.BaseScore.Level = 1010; m.CurrentScore.Level = 1010; };
	Player& gm = Login(c);
	REQUIRE_MSG(gm.MOB().CurrentScore.Level >= 1008, "o GM entrou com nível %d", gm.MOB().CurrentScore.Level);
	CHECK_EQ(gm.User().Admin, 1);
	CHECK_EQ(normal.User().Admin, 0);
	gm.Command("gm", "+set coin 4321");
	CHECK_EQ(gm.MOB().Coin, 4321);
	CHECK(gm.SawText("set coin"));

	gm.Command("gm", "+teleport 2200 2210");
	CHECK_MSG(std::abs(gm.X() - 2200) <= 2 && std::abs(gm.Y() - 2210) <= 2, "o teleporte do GM levou para %d,%d", gm.X(), gm.Y());

	const int notices = CountDB(_MSG_DBNotice);
	gm.Command("gm", "+notice aviso do cenario");
	CHECK_EQ(CountDB(_MSG_DBNotice), notices + 1);
}

/// O grupo: convite, aceite (os dois recebem os membros), chat de grupo ("=") e saída.
SCENARIO(social_party)
{
	auto pair = Pair();
	Player* a = pair.first;
	Player* b = pair.second;
	SendParty(*a, *b);
	const Packet* req = b->Last(_MSG_SendReqParty);
	REQUIRE_MSG(req, "o convite de grupo não chegou");
	CHECK_EQ(req->As<MSG_SendReqParty>().Leader.PartyID, a->id);
	CHECK_EQ(b->Mob().LastReqParty, a->id);

	AcceptParty(*b, *a);
	CHECK_EQ(b->Mob().Leader, a->id);
	CHECK_EQ(a->Mob().PartyList[0], b->id);
	CHECK(a->Got(_MSG_CNFAddParty));
	CHECK(b->Got(_MSG_CNFAddParty));

	Player& out = Login();
	out.Clear();
	b->Clear();
	a->Command("", "=reuniao");
	CHECK(GotWhisperFrom(*b, *a, "reuniao"));
	CHECK(!out.Got(_MSG_MessageWhisper));

	a->Clear();
	b->SendParm(_MSG_RemoveParty, 0);
	CHECK_EQ(b->Mob().Leader, 0);
	CHECK_EQ(a->Mob().PartyList[0], 0);
	CHECK(a->Got(_MSG_RemoveParty));

	// Aceitar sem convite é recusado (a vaga do líder não muda).
	AcceptParty(out, *a);
	CHECK_EQ(out.Mob().Leader, 0);
}

/// O convite de guilda: o mestre paga 4 milhões e o convidado entra; não aos domingos. O chat da
/// guilda ("-") chega a quem é da guilda.
SCENARIO(social_guild_invite_and_chat)
{
	auto pair = Pair(GuildMaster(321, 10000000));
	Player* a = pair.first;
	Player* b = pair.second;
	Player& out = Login();
	out.Teleport(a->X() - 1, a->Y());
	a->SendParm2(_MSG_InviteGuild, b->id, 0);
	CHECK_EQ(b->MOB().Guild, 321);
	CHECK_EQ(b->MOB().GuildLevel, 0);
	CHECK_EQ(a->MOB().Coin, 6000000);
	CHECK(b->SawMessage(_SN_JOINGUILD));

	out.Clear();
	b->Clear();
	a->Command("", "-reuniao da guilda");
	CHECK(GotWhisperFrom(*b, *a, "reuniao da guilda"));
	CHECK(!out.Got(_MSG_MessageWhisper));

	// Domingo, 6 de dezembro de 2026, ao meio-dia (UTC).
	SetWallClock(1796558400);
	a->Clear();
	a->SendParm2(_MSG_InviteGuild, out.id, 0);
	CHECK(a->SawMessage(_NN_NotEquip_Saturday));
	CHECK_EQ(out.MOB().Guild, 0);
}

/// Aliança e guerra de guilda só saem do mestre da própria guilda, e vão para o DBSrv.
SCENARIO(social_guild_ally_and_war)
{
	Player& master = Login(GuildMaster(321));
	MSG_GuildAlly ally{};
	ally.Type = _MSG_GuildAlly;
	ally.Guild = 321;
	ally.Ally = 654;
	const int allies = CountDB(_MSG_GuildAlly);
	master.Send(ally);
	CHECK_EQ(CountDB(_MSG_GuildAlly), allies + 1);

	const int wars = CountDB(_MSG_War);
	master.SendParm2(_MSG_War, 321, 654);
	CHECK_EQ(CountDB(_MSG_War), wars + 1);

	// De outra guilda, ou sem ser mestre: nada vai.
	master.SendParm2(_MSG_War, 999, 654);
	Player& member = Login();
	member.MOB().Guild = 321;
	member.MOB().GuildLevel = 1;
	member.SendParm2(_MSG_War, 321, 654);
	CHECK_EQ(CountDB(_MSG_War), wars + 1);
}

/// O desafio pela cidade: o NPC da zona diz quem desafia (ou que ninguém), no sábado pede o lance;
/// confirmar exige ser mestre de guilda.
SCENARIO(social_city_challenge)
{
	int npc = 0;
	for (int i = MAX_USER; i < MAX_MOB && !npc; i++)
		if (pMob[i].Mode != MOB_EMPTY && pMob[i].MOB.Merchant == 6 && pMob[i].MOB.BaseScore.Level == 0)
			npc = i;
	REQUIRE_MSG(npc, "sem o NPC da zona de Armia (Merchant 6, nível 0)");
	Player& p = Login();
	p.Teleport(pMob[npc].TargetX + 1, pMob[npc].TargetY + 1);

	WeekMode = 0;
	g_pGuildZone[0].ChallangeGuild = 0;
	p.Clear();
	p.SendParm(_MSG_Challange, npc);
	CHECK(p.SawMessage(_SN_No_Challanger));

	WeekMode = 5;
	p.Clear();
	p.SendParm(_MSG_Challange, npc);
	CHECK(p.Got(_MSG_ReqChallange));

	p.Clear();
	p.SendParm2(_MSG_ChallangeConfirm, npc, 0);
	CHECK(p.SawMessage(_NN_Only_Guild_Master_can));
	Note("NPC da zona: %s em %d,%d", pMob[npc].MOB.MobName, pMob[npc].TargetX, pMob[npc].TargetY);
}
