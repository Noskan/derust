/// @file Main.cpp
/// @brief loadbot: os bots de carga da B4 (docs/TESTES.md).
///
///   loadbot selftest --tree T
///   loadbot plan     --tree T --count N [--seed S] [--first F]
///   loadbot prepare  --tree T --run DBSRV/Run --count N [--seed S] [--first F]
///   loadbot run      --tree T --count N [--seed S] [--first F] [--host H] [--port P]
///                    [--duration SEG] [--login-rate POR_SEG] [--ramp-step N --ramp-interval SEG]
///                    [--no-races] [--same-source] [--report arquivo.json] [--verbose]
///
/// `T` é a árvore do jogo (a de build/<preset>/game-tree, só leitura: o bot carrega o mundo dela
/// com o código do TMSrv). O `run` termina no fim da duração ou no SIGTERM/SIGINT: cada bot faz
/// logout, e o relatório leva as contagens e o inventário que cada um viu no fim.
#include <poll.h>
#include <signal.h>
#include <sys/stat.h>
#include <unistd.h>

#include <climits>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <vector>

#include "Bot.h"
#include "Plan.h"
#include "World.h"
#include "common/Basedef.h"
#include "common/ItemEffect.h"

namespace
{

volatile sig_atomic_t g_stop = 0;

void OnSignal(int)
{
	g_stop = 1;
}

struct Args
{
	std::string mode, tree, run, report;
	int count = 10, first = 0;
	unsigned seed = 1;
	double duration = 60, loginRate = 5;
	int rampStep = 0;
	double rampInterval = 300;
	lb::Options opt;
};

int Usage()
{
	std::fprintf(stderr,
		"uso: loadbot selftest|plan|prepare|run --tree ÁRVORE [--count N] [--seed S] [--first F]\n"
		"     prepare: --run DBSRV/Run\n"
		"     run: [--host H] [--port P] [--duration SEG] [--login-rate N] [--ramp-step N --ramp-interval SEG]\n"
		"          [--no-races] [--same-source] [--report arquivo.json] [--verbose]\n");
	return 2;
}

bool Parse(int argc, char** argv, Args& a)
{
	if (argc < 2)
		return false;
	a.mode = argv[1];
	for (int i = 2; i < argc; i++)
	{
		const std::string k = argv[i];
		auto val = [&]() -> const char* { return i + 1 < argc ? argv[++i] : ""; };
		if (k == "--tree")
			a.tree = val();
		else if (k == "--run")
			a.run = val();
		else if (k == "--report")
			a.report = val();
		else if (k == "--count")
			a.count = std::atoi(val());
		else if (k == "--first")
			a.first = std::atoi(val());
		else if (k == "--seed")
			a.seed = static_cast<unsigned>(std::strtoul(val(), nullptr, 10));
		else if (k == "--duration")
			a.duration = std::atof(val());
		else if (k == "--login-rate")
			a.loginRate = std::atof(val());
		else if (k == "--ramp-step")
			a.rampStep = std::atoi(val());
		else if (k == "--ramp-interval")
			a.rampInterval = std::atof(val());
		else if (k == "--host")
			a.opt.host = val();
		else if (k == "--port")
			a.opt.port = std::atoi(val());
		else if (k == "--no-races")
			a.opt.races = false;
		else if (k == "--same-source")
			a.opt.sourceNet = false;
		else if (k == "--verbose")
			a.opt.verbose = true;
		else
		{
			std::fprintf(stderr, "opção desconhecida: %s\n", k.c_str());
			return false;
		}
	}
	return !a.tree.empty() && a.count > 0;
}

std::string Absolute(const std::string& p)
{
	if (p.empty() || p[0] == '/')
		return p;
	char cwd[PATH_MAX];
	if (!getcwd(cwd, sizeof(cwd)))
		return p;
	return std::string(cwd) + "/" + p;
}

std::string Json(const std::string& s)
{
	std::string o = "\"";
	for (unsigned char c : s)
	{
		if (c == '"' || c == '\\')
		{
			o += '\\';
			o += static_cast<char>(c);
		}
		else if (c < 0x20)
		{
			char b[8];
			std::snprintf(b, sizeof(b), "\\u%04x", c);
			o += b;
		}
		else
			o += static_cast<char>(c);
	}
	return o + "\"";
}

void WriteMap(FILE* f, const char* name, const std::map<std::string, long long>& m, bool comma)
{
	std::fprintf(f, "  %s: {", Json(name).c_str());
	bool first = true;
	for (const auto& [k, v] : m)
	{
		std::fprintf(f, "%s%s: %lld", first ? "" : ", ", Json(k).c_str(), v);
		first = false;
	}
	std::fprintf(f, "}%s\n", comma ? "," : "");
}

void WriteItems(FILE* f, const STRUCT_ITEM* items, int n)
{
	std::fprintf(f, "[");
	bool first = true;
	for (int i = 0; i < n; i++)
	{
		const STRUCT_ITEM& it = items[i];
		if (it.sIndex == 0)
			continue;
		std::fprintf(f, "%s[%d, %d, %d, %d, %d, %d, %d, %d]", first ? "" : ", ", i, it.sIndex, it.stEffect[0].cEffect,
			it.stEffect[0].cValue, it.stEffect[1].cEffect, it.stEffect[1].cValue, it.stEffect[2].cEffect, it.stEffect[2].cValue);
		first = false;
	}
	std::fprintf(f, "]");
}

bool WriteReport(const std::string& path, const lb::Fleet& fleet, double seconds, int seed)
{
	std::map<std::string, long long> count, races, refusals;
	std::vector<std::string> notes;
	for (const auto& b : fleet.bots)
	{
		for (const auto& [k, v] : b->stats.count)
			count[k] += v;
		for (const auto& [k, v] : b->stats.races)
			races[k] += v;
		for (const auto& [k, v] : b->stats.refusals)
			refusals[k] += v;
		for (const std::string& n : b->stats.notes)
			if (notes.size() < 300)
				notes.push_back(n);
	}
	FILE* f = path.empty() ? stdout : std::fopen(path.c_str(), "w");
	if (!f)
		return false;
	std::fprintf(f, "{\n  \"bots\": %zu,\n  \"seconds\": %.1f,\n  \"seed\": %d,\n", fleet.bots.size(), seconds, seed);
	WriteMap(f, "count", count, true);
	WriteMap(f, "races", races, true);
	WriteMap(f, "refusals", refusals, true);
	std::fprintf(f, "  \"notes\": [");
	for (size_t i = 0; i < notes.size(); i++)
		std::fprintf(f, "%s\n    %s", i ? "," : "", Json(notes[i]).c_str());
	std::fprintf(f, "\n  ],\n  \"final\": [");
	bool first = true;
	for (const auto& b : fleet.bots)
	{
		if (!b->snapshot)
			continue;
		std::fprintf(f, "%s\n    {\"account\": %s, \"name\": %s, \"coin\": %d, \"carry\": ", first ? "" : ",",
			Json(b->plan().account).c_str(), Json(b->plan().name).c_str(), b->finalCoin);
		WriteItems(f, b->finalCarry, MAX_CARRY);
		std::fprintf(f, ", \"equip\": ");
		WriteItems(f, b->finalEquip, MAX_EQUIP);
		std::fprintf(f, "}");
		first = false;
	}
	std::fprintf(f, "\n  ]\n}\n");
	if (f != stdout)
		std::fclose(f);
	return true;
}

int Selftest(const lb::World& w, const Args& a)
{
	std::printf("mundo: %zu áreas de caça, %zu lojas, FREEEXP %d, poção %d (%s), pergaminho %d, arma %d, avulso %d\n", w.spots.size(),
		w.shops.size(), w.freeExp, w.potion, g_pItemList[w.potion].Name, w.returnScroll, w.plainWeapon, w.junk);
	std::printf("avulso: %s, arma: %s, pergaminho: %s\n", g_pItemList[w.junk].Name, g_pItemList[w.plainWeapon].Name,
		g_pItemList[w.returnScroll].Name);
	if (std::getenv("LOADBOT_LIST_POTIONS"))
		for (const lb::Shop& s : w.shops)
			for (const auto& [pos, item] : s.items)
				for (const STRUCT_STATICEFFECT& e : g_pItemList[item].stEffect)
					if (e.sEffect == EF_VOLATILE && e.sValue == 1)
						std::printf("  %s (cidade %d): %d %s preço %d\n", s.name.c_str(), s.city, item, g_pItemList[item].Name,
							g_pItemList[item].nPrice);
	int failures = 0;
	const auto plans = lb::MakePlans(w, 0, 50, a.seed);
	for (const lb::Plan& p : plans)
	{
		if (p.spot < 0)
		{
			std::printf("FALHA: %s (nível %d) sem área de caça\n", p.account.c_str(), p.level);
			failures++;
			continue;
		}
		const lb::Spot& s = w.spots[p.spot];
		const bool camp = p.level - 1 < w.freeExp;
		const int sx = camp ? 2112 : w.cities[p.city].startX + 7, sy = camp ? 2042 : w.cities[p.city].startY + 7;
		const auto route = w.Route(sx, sy, s.x, s.y, p.level - 1, 5);
		if (route.empty() && (sx != s.x || sy != s.y))
		{
			std::printf("FALHA: %s sem caminho de %d,%d até %s em %d,%d\n", p.account.c_str(), sx, sy, s.mob.c_str(), s.x, s.y);
			failures++;
		}
		for (const auto& [x, y] : route)
			if (w.Forbidden(x, y, p.level - 1) && !w.Forbidden(s.x, s.y, p.level - 1))
			{
				std::printf("FALHA: %s passa por casa proibida %d,%d\n", p.account.c_str(), x, y);
				failures++;
				break;
			}
		if (p.index < 10)
			std::printf("%s: classe %d nível %d cidade %s, caça %s (nível %d) em %d,%d, %zu passos%s\n", p.account.c_str(), p.cls,
				p.level, w.cities[p.city].name.c_str(), s.mob.c_str(), s.level, s.x, s.y, route.size(), p.daredevil ? ", ousado" : "");
	}
	// As contas: grava e relê uma.
	char dir[] = "/tmp/loadbot-selftest-XXXXXX";
	if (!mkdtemp(dir))
		return 1;
	std::string error;
	if (!lb::WriteAccounts(w, plans, a.tree, dir, error))
	{
		std::printf("FALHA: %s\n", error.c_str());
		return 1;
	}
	const std::string path = std::string(dir) + "/account/L/LB00007";
	static STRUCT_ACCOUNTFILE acc;
	FILE* fp = std::fopen(path.c_str(), "rb");
	struct stat st{};
	if (!fp || stat(path.c_str(), &st) != 0 || st.st_size != static_cast<off_t>(sizeof(acc)) || std::fread(&acc, sizeof(acc), 1, fp) != 1)
	{
		std::printf("FALHA: conta %s não relida\n", path.c_str());
		failures++;
	}
	else
	{
		const STRUCT_MOB& m = acc.Char[0];
		if (std::strcmp(m.MobName, "Lb00007") != 0 || m.BaseScore.Level != plans[7].level - 1 || m.Carry[0].sIndex != w.potion)
		{
			std::printf("FALHA: conta %s com %s nível %d\n", path.c_str(), m.MobName, m.BaseScore.Level);
			failures++;
		}
	}
	if (fp)
		std::fclose(fp);
	std::string rm = std::string("rm -rf ") + dir;
	if (std::system(rm.c_str()) != 0)
		std::printf("aviso: não apaguei %s\n", dir);
	std::printf("%s\n", failures ? "selftest: FALHOU" : "selftest: ok");
	return failures ? 1 : 0;
}

int Run(const lb::World& w, const Args& a)
{
	signal(SIGPIPE, SIG_IGN);
	signal(SIGTERM, OnSignal);
	signal(SIGINT, OnSignal);
	lb::Fleet fleet;
	fleet.first = a.first;
	const auto plans = lb::MakePlans(w, a.first, a.count, a.seed);
	const lb::Ms t0 = lb::NowMs();
	const double rate = a.loginRate > 0 ? a.loginRate : 5;
	for (size_t i = 0; i < plans.size(); i++)
	{
		fleet.bots.push_back(std::make_unique<lb::Bot>(plans[i], w, fleet, a.opt, a.seed));
		lb::Ms at = t0 + 1;
		if (a.rampStep > 0)
			at += static_cast<lb::Ms>(i / a.rampStep) * static_cast<lb::Ms>(a.rampInterval * 1000) +
				static_cast<lb::Ms>((i % a.rampStep) * 1000 / rate);
		else
			at += static_cast<lb::Ms>(i * 1000 / rate);
		fleet.bots.back()->StartAt(at);
	}
	std::printf("loadbot: %d bots (%d..%d), semente %u, %s:%d, %.0f s\n", a.count, a.first, a.first + a.count - 1, a.seed,
		a.opt.host.c_str(), a.opt.port, a.duration);
	std::fflush(stdout);

	std::vector<pollfd> fds;
	std::vector<lb::Bot*> owners;
	bool stopping = false;
	lb::Ms stopAt = 0, nextStatus = t0 + 10000;
	for (;;)
	{
		lb::Ms now = lb::NowMs();
		if (!stopping && (g_stop || now - t0 >= static_cast<lb::Ms>(a.duration * 1000)))
		{
			stopping = true;
			stopAt = now;
			for (auto& b : fleet.bots)
				b->BeginStop(now);
			std::printf("loadbot: saindo (logout de todos)\n");
			std::fflush(stdout);
		}
		if (stopping)
		{
			bool all = true;
			for (auto& b : fleet.bots)
				all &= b->Done();
			if (all || now - stopAt > 45000)
				break;
		}
		fds.clear();
		owners.clear();
		for (auto& b : fleet.bots)
		{
			const short ev = b->PollEvents();
			if (b->Fd() >= 0 && ev)
			{
				fds.push_back({ b->Fd(), ev, 0 });
				owners.push_back(b.get());
			}
		}
		poll(fds.data(), fds.size(), 20);
		now = lb::NowMs();
		for (size_t i = 0; i < fds.size(); i++)
			if (fds[i].revents)
				owners[i]->OnPoll(fds[i].revents, now);
		for (auto& b : fleet.bots)
			b->Tick(now);
		if (now >= nextStatus)
		{
			nextStatus = now + 10000;
			int playing = 0;
			long long kills = 0, deaths = 0, logins = 0;
			for (auto& b : fleet.bots)
			{
				playing += b->Playing();
				auto get = [&](const char* k) {
					auto it = b->stats.count.find(k);
					return it == b->stats.count.end() ? 0LL : it->second;
				};
				kills += get("kills");
				deaths += get("deaths");
				logins += get("logins");
			}
			std::printf("loadbot: %.0f s, %d jogando, %lld logins, %lld kills, %lld mortes\n", (now - t0) / 1000.0, playing, logins, kills, deaths);
			std::fflush(stdout);
		}
	}
	const double seconds = (lb::NowMs() - t0) / 1000.0;
	int snap = 0;
	for (auto& b : fleet.bots)
		snap += b->snapshot;
	std::printf("loadbot: fim, %.0f s, %d de %zu com inventário final\n", seconds, snap, fleet.bots.size());
	if (!WriteReport(a.report, fleet, seconds, static_cast<int>(a.seed)))
	{
		std::fprintf(stderr, "loadbot: não gravei %s\n", a.report.c_str());
		return 1;
	}
	return 0;
}

}  // namespace

int main(int argc, char** argv)
{
	Args a;
	if (!Parse(argc, argv, a))
		return Usage();
	a.tree = Absolute(a.tree);
	a.run = Absolute(a.run);
	a.report = Absolute(a.report);
	lb::World world;
	std::string error;
	if (!world.Load(a.tree, error))
	{
		std::fprintf(stderr, "loadbot: %s\n", error.c_str());
		return 1;
	}
	if (a.mode == "selftest")
		return Selftest(world, a);
	if (a.mode == "plan")
	{
		for (const lb::Plan& p : lb::MakePlans(world, a.first, a.count, a.seed))
		{
			const lb::Spot* s = p.spot >= 0 ? &world.spots[p.spot] : nullptr;
			std::printf("%s %s classe %d nível %d cidade %d par %d%s caça %s %d,%d\n", p.account.c_str(), p.name.c_str(), p.cls, p.level,
				p.city, p.buddy, p.daredevil ? " ousado" : "", s ? s->mob.c_str() : "-", s ? s->x : 0, s ? s->y : 0);
		}
		return 0;
	}
	if (a.mode == "prepare")
	{
		if (a.run.empty())
			return Usage();
		if (!lb::WriteAccounts(world, lb::MakePlans(world, a.first, a.count, a.seed), a.tree, a.run, error))
		{
			std::fprintf(stderr, "loadbot: %s\n", error.c_str());
			return 1;
		}
		std::printf("loadbot: %d contas em %s/account\n", a.count, a.run.c_str());
		return 0;
	}
	if (a.mode == "run")
		return Run(world, a);
	return Usage();
}
