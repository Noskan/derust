/// @file sw_map.cpp
/// @brief Varredura do mapa (docs/TESTES.md, T3): cada ponto de nascimento, rota, teleporte e cidade
///        cai em casa andável. Andável é a regra do servidor: `pHeightGrid != 127` (GetEmptyMobGrid).
///
///   - teleporte (`tp.<x>,<y>`, o bloco de 4x4 da origem): o GetTeleportPosition é sondado em todo o
///     mapa (com o ticket de Kefra, a Kefra viva e o item do vale, que abrem os portais
///     condicionais); a origem tem casa andável, o personagem parado nela pede o _MSG_ReqTeleport e
///     vai parar perto do destino, e cada destino sorteado tem casa livre e andável a até 4 casas (o
///     DoTeleport usa o GetEmptyMobGrid, que procura em volta; sem casa, o teleporte não acontece);
///   - gerador (`<nome>.<gerador>.s<trecho>`): o ponto de nascimento (trecho 0) e cada ponto da rota
///     têm casa andável na área que o MobSpawnSystem sorteia (`ponto - alcance` até o ponto);
///   - cidade (`cidade.<nome>.<ponto>`): o retorno da guilda dona, o retorno da cidade (a área de
///     15x15 que o ProcessDBMessage sorteia) e as entradas da guerra.
#include <algorithm>
#include <set>

#include "Scenario.h"
#include "net/GetFunc.h"

using namespace sc;


namespace
{

bool Walkable(int x, int y)
{
	return x >= 0 && y >= 0 && x < MAX_GRIDX && y < MAX_GRIDY && pHeightGrid[y][x] != 127;
}

/// Casas andáveis no retângulo (inclusivo).
int WalkableIn(int x1, int y1, int x2, int y2, int& total)
{
	int n = 0;
	total = 0;
	for (int y = y1; y <= y2; y++)
		for (int x = x1; x <= x2; x++)
		{
			total++;
			n += Walkable(x, y);
		}
	return n;
}

const char* const kCity[MAX_GUILDZONE] = { "Armia", "Azran", "Erion", "Nippleheim", "Noatum" };

std::string Clean(const char* name)
{
	std::string n = name;
	while (!n.empty() && (n.back() == ' ' || n.back() == '_'))
		n.pop_back();
	for (char& ch : n)
		if (ch == ' ' || ch == '\t' || ch == '/')
			ch = '_';
	return n;
}

}  // namespace

SWEEP(map)
{
	Char c;
	c.level = MAX_LEVEL + 1;
	c.coin = 2000000000;
	c.emptyCarry = true;
	c.equip.push_back({ 13, Item(3916) });	// o portal de Azran para o vale pede o item
	c.edit = [](STRUCT_MOB&, STRUCT_MOBEXTRA& extra) { extra.KefraTicket = 30000; };
	Player& p = Login(c);

	// Teleportes: as origens (blocos de 4x4) e os destinos sorteados.
	const int kefra = KefraLive;
	KefraLive = 1;
	std::vector<std::pair<int, int>> sources;
	for (int y = 0; y < MAX_GRIDY; y += 4)
		for (int x = 0; x < MAX_GRIDX; x += 4)
		{
			int tx = x, ty = y;
			GetTeleportPosition(p.id, &tx, &ty);
			if (tx != x || ty != y)
				sources.push_back({ x, y });
		}
	for (const auto& [sx, sy] : sources)
	{
		const std::string key = "tp." + std::to_string(sx) + "," + std::to_string(sy);
		CaseRan();
		std::set<std::pair<int, int>> dests;
		for (int t = 0; t < 64; t++)
		{
			int tx = sx, ty = sy;
			GetTeleportPosition(p.id, &tx, &ty);
			dests.insert({ tx, ty });
		}
		for (const auto& [dx, dy] : dests)
		{
			int fx = dx, fy = dy;
			const bool empty = GetEmptyMobGrid(p.id, &fx, &fy);
			CASE_CHECK(key, empty, "o portal em %d,%d leva a %d,%d (altura %d), sem casa livre e andável a até 4 casas", sx, sy, dx, dy,
				dx >= 0 && dy >= 0 && dx < MAX_GRIDX && dy < MAX_GRIDY ? pHeightGrid[dy][dx] : -1);
		}
		// O personagem numa casa andável da origem pede o teleporte, como o cliente.
		bool onPortal = false;
		for (int cy = sy; cy < sy + 4 && !onPortal; cy++)
			for (int cx = sx; cx < sx + 4 && !onPortal; cx++)
			{
				if (!Walkable(cx, cy))
					continue;
				DoTeleport(p.id, cx, cy);
				Pump();
				onPortal = (p.X() & ~3) == sx && (p.Y() & ~3) == sy;
			}
		if (!onPortal)
		{
			CaseFail(key, "o portal em %d,%d não tem casa andável e livre para pisar (o DoTeleport deixou o personagem em %d,%d)", sx, sy, p.X(), p.Y());
			continue;
		}
		p.MOB().Coin = 2000000000;
		p.Mob().extra.KefraTicket = 30000;
		p.Clear();
		p.SendParm(_MSG_ReqTeleport, 0);
		int best = 1 << 30;
		for (const auto& [dx, dy] : dests)
			best = std::min(best, BASE_GetDistance(p.X(), p.Y(), dx, dy));
		CASE_CHECK(key, best <= 4, "o _MSG_ReqTeleport no portal %d,%d deixou o personagem em %d,%d, longe do destino (%d,%d)", sx, sy, p.X(), p.Y(),
			dests.begin()->first, dests.begin()->second);
	}
	KefraLive = kefra;
	Note("%zu portais", sources.size());

	// Geradores: o nascimento e a rota.
	int segments = 0, partial = 0;
	for (int g = 0; g < mNPCGen.NumList; g++)
	{
		const NPCGENLIST& gen = mNPCGen.pList[g];
		if (!gen.Leader.MobName[0])
			continue;
		for (int s = 0; s < MAX_SEGMENT; s++)
		{
			const int x = gen.SegmentListX[s], y = gen.SegmentListY[s], r = std::max(0, gen.SegmentRange[s]);
			if (!x)
				continue;	// o MobSpawnSystem ignora o trecho sem X
			const std::string key = Clean(gen.Leader.MobName) + "." + std::to_string(g) + ".s" + std::to_string(s);
			CaseRan();
			segments++;
			int total = 0;
			const int n = WalkableIn(x - r, y - r, x, y, total);
			if (n && n < total)
				partial++;
			CASE_CHECK(key, n > 0, "%s (gerador %d), %s %d em %d,%d (alcance %d): nenhuma casa andável na área %d,%d-%d,%d", gen.Leader.MobName, g,
				s ? "ponto da rota" : "nascimento", s, x, y, r, x - r, y - r, x, y);
		}
	}
	Note("%d pontos de geradores, %d com parte da área fora do andável", segments, partial);

	// Cidades.
	for (int i = 0; i < MAX_GUILDZONE; i++)
	{
		const STRUCT_GUILDZONE& z = g_pGuildZone[i];
		const std::string city = std::string("cidade.") + kCity[i];
		CaseRan();
		CASE_CHECK(city + ".guilda", Walkable(z.GuildStartX, z.GuildStartY), "%s: o retorno da guilda dona (%d,%d) não é andável", kCity[i], z.GuildStartX,
			z.GuildStartY);
		int total = 0;
		const int n = WalkableIn(z.Start.X, z.Start.Y, z.Start.X + 14, z.Start.Y + 14, total);
		Note("%s: retorno da cidade em %d,%d, %d de %d casas andáveis", kCity[i], z.Start.X, z.Start.Y, n, total);
		CaseRan();
		CASE_CHECK(city + ".retorno", n * 2 >= total, "%s: o retorno da cidade (%d,%d + 15x15) tem só %d de %d casas andáveis", kCity[i], z.Start.X,
			z.Start.Y, n, total);
		CaseRan();
		CASE_CHECK(city + ".guerra", Walkable(z.hx, z.hy) && Walkable(z.gx, z.gy), "%s: entradas da guerra %d,%d (dona) e %d,%d (desafiante): %s e %s",
			kCity[i], z.hx, z.hy, z.gx, z.gy, Walkable(z.hx, z.hy) ? "andável" : "não andável", Walkable(z.gx, z.gy) ? "andável" : "não andável");
	}
	Logout(p);
}
