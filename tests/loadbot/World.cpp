/// @file World.cpp
/// @brief Leitura do mundo pelo código do TMSrv (a mesma sequência do main, sem rede nem timers).
#include "World.h"

#include <fcntl.h>
#include <unistd.h>

#include <algorithm>
#include <climits>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <queue>

#include "common/Basedef.h"
#include "common/EventLoop.h"
#include "common/ItemEffect.h"
#include "core/Server.h"
#include "net/GetFunc.h"
#include "systems/CCastleZakum.h"

namespace lb
{

namespace
{

constexpr int kCell = 4;						// o atributo do mapa vale para blocos de 4x4 casas
constexpr int kCells = MAX_GRIDX / kCell;		// 1024

const char* const kCityName[] = { "Armia", "Azran", "Erion", "Nippleheim", "Noatum" };

std::string Clean(const char* name)
{
	std::string out(name, strnlen(name, NAME_LENGTH));
	for (char& c : out)
		if (c == '_')
			c = ' ';
	return out;
}

}  // namespace

bool World::Load(const std::string& tree, std::string& error)
{
	const std::string run = tree + "/TMSRV/Run";
	if (chdir(run.c_str()) != 0)
	{
		error = "não achei " + run;
		return false;
	}
	setenv("TZ", "UTC", 1);
	tzset();
	// Como o main do TMSrv (core/Main.cpp) até o Reboot: configuração, nomes, NPCGener, mapa de
	// alturas e atributos, ItemList e Language.txt. Sem StartLog, o Log não grava nada.
	// O Reboot reclama no stderr de cada montaria (o mSummon lê o BaseSummon depois de um
	// BASE_InitModuleDir, que muda para a pasta do executável): o bot não usa montarias, fica calado.
	std::fflush(stdout);
	std::fflush(stderr);
	const int savedOut = dup(STDOUT_FILENO), savedErr = dup(STDERR_FILENO);
	const int null = open("/dev/null", O_WRONLY | O_CLOEXEC);
	if (null >= 0)
	{
		dup2(null, STDOUT_FILENO);
		dup2(null, STDERR_FILENO);
		close(null);
	}
	W2LoopInit();
	BASE_InitializeHitRate();
	ReadConfig();
	Reboot();
	std::fflush(stdout);
	std::fflush(stderr);
	if (savedOut >= 0)
	{
		dup2(savedOut, STDOUT_FILENO);
		close(savedOut);
	}
	if (savedErr >= 0)
	{
		dup2(savedErr, STDERR_FILENO);
		close(savedErr);
	}
	freeExp = FREEEXP;

	for (int i = 0; i < MAX_GUILDZONE; i++)
	{
		const STRUCT_GUILDZONE& z = g_pGuildZone[i];
		City c;
		c.name = i < 5 ? kCityName[i] : "cidade" + std::to_string(i);
		c.startX = z.Start.X;
		c.startY = z.Start.Y;
		c.x1 = z.vx1;
		c.y1 = z.vy1;
		c.x2 = z.vx2;
		c.y2 = z.vy2;
		cities.push_back(c);
	}

	for (int i = 0; i < mNPCGen.NumList; i++)
	{
		const NPCGENLIST& g = mNPCGen.pList[i];
		const STRUCT_MOB& m = g.Leader;
		if (m.MobName[0] == 0)
			continue;
		const int x = g.SegmentListX[0], y = g.SegmentListY[0];
		if (x <= 0 || y <= 0 || x >= MAX_GRIDX || y >= MAX_GRIDY)
			continue;
		if (m.Merchant == 1)
		{
			Shop s;
			s.x = x;
			s.y = y;
			s.name = Clean(m.MobName);
			s.city = CityAt(x, y);
			for (int k = 0; k < MAX_CARRY; k++)
				if (m.Carry[k].sIndex > 0 && m.Carry[k].sIndex < MAX_ITEMLIST)
					s.items.push_back({ k, m.Carry[k].sIndex });
			if (!s.items.empty())
				shops.push_back(s);
			continue;
		}
		const bool monster = m.Merchant == 0 && (m.Clan == 1 || m.Clan == 2 || m.Clan == 4 || m.Clan == 5) &&
			m.CurrentScore.Hp > 0 && m.CurrentScore.Level > 0 && (m.CurrentScore.Merchant & 0xF) == 0;
		if (!monster)
			continue;
		Spot s;
		s.x = x;
		s.y = y;
		s.level = m.CurrentScore.Level;
		s.mob = Clean(m.MobName);
		spots.push_back(s);
		if (std::find(huntable_.begin(), huntable_.end(), s.mob) == huntable_.end())
			huntable_.push_back(s.mob);
	}
	std::sort(huntable_.begin(), huntable_.end());

	// O que as lojas de cidade vendem: a poção é a de cura mais barata; o item avulso, a peça de
	// armadura mais barata (vale ao menos 4: a loja paga um quarto).
	std::vector<char> sold(MAX_ITEMLIST, 0);
	for (const Shop& s : shops)
		if (s.city >= 0)
			for (const auto& [pos, item] : s.items)
				sold[item] = 1;
	int bestPotion = INT_MAX, bestJunk = INT_MAX;
	for (int i = 1; i < MAX_ITEMLIST; i++)
	{
		const STRUCT_ITEMLIST& it = g_pItemList[i];
		int vol = 0;
		bool stack = false;
		for (const STRUCT_STATICEFFECT& e : it.stEffect)
		{
			if (e.sEffect == EF_VOLATILE)
				vol = e.sValue;
			stack |= e.sEffect == EF_AMOUNT;
		}
		if (vol == 11 && !returnScroll)
			returnScroll = i;
		if (!sold[i] || it.nPrice <= 0)
			continue;
		if (vol == 1 && it.nPrice < bestPotion)
		{
			bestPotion = it.nPrice;
			potion = i;
		}
		// Peça de armadura (elmo, peito, calça, luva, bota): vende, troca e cai sem regra especial.
		const bool armor = it.nPos == 2 || it.nPos == 4 || it.nPos == 8 || it.nPos == 16 || it.nPos == 32;
		if (vol == 0 && !stack && armor && it.nReqLvl <= 1 && it.nPrice >= 4 && it.nPrice < bestJunk)
		{
			bestJunk = it.nPrice;
			junk = i;
		}
	}
	for (int i = 1; i < MAX_ITEMLIST && !plainWeapon; i++)
	{
		const STRUCT_ITEMLIST& d = g_pItemList[i];
		if (!d.Name[0] || d.nPos != 64 || d.nReqLvl > 100)
			continue;
		STRUCT_ITEM it{};
		it.sIndex = static_cast<short>(i);
		if (BASE_GetItemAbility(&it, EF_ITEMLEVEL) || BASE_GetStaticItemAbility(&it, EF_NOSANC) || BASE_GetItemAbility(&it, EF_MOBTYPE))
			continue;
		plainWeapon = i;
	}

	// Células proibidas, por faixa de nível.
	blockedLow_.assign(kCells * kCells, 0);
	blockedHigh_.assign(kCells * kCells, 0);
	for (int cy = 0; cy < kCells; cy++)
		for (int cx = 0; cx < kCells; cx++)
		{
			const unsigned char a = GetAttribute(cx * kCell, cy * kCell);
			// As salas do castelo do Zakum só deixam entrar o grupo da quest (CCastleZakum::CheckMove).
			bool castle = false;
			for (int dy = 0; dy < kCell && !castle; dy++)
				for (int dx = 0; dx < kCell && !castle; dx++)
					castle = CCastleZakum::InCastleRoom(cx * kCell + dx, cy * kCell + dy);
			blockedLow_[cy * kCells + cx] = (a & 0x20) != 0 || castle;
			blockedHigh_[cy * kCells + cx] = (a & 0x20) != 0 || (a & 0x80) != 0 || castle;
		}
	if (spots.empty() || shops.empty() || !potion || !returnScroll || !plainWeapon || !junk)
	{
		error = "faltou algo no mundo: " + std::to_string(spots.size()) + " áreas, " + std::to_string(shops.size()) +
			" lojas, poção " + std::to_string(potion) + ", pergaminho " + std::to_string(returnScroll) + ", arma " +
			std::to_string(plainWeapon) + ", avulso " + std::to_string(junk);
		return false;
	}
	return true;
}

bool World::Huntable(const char* name) const
{
	return std::binary_search(huntable_.begin(), huntable_.end(), Clean(name));
}

bool World::Forbidden(int x, int y, int level) const
{
	if (x < 0 || y < 0 || x >= MAX_GRIDX || y >= MAX_GRIDY)
		return true;
	const auto& b = level >= freeExp ? blockedHigh_ : blockedLow_;
	return b[(y / kCell) * kCells + x / kCell] != 0;
}

int World::ShopSelling(int item, int x, int y, int& pos) const
{
	int best = -1, bestDist = INT_MAX;
	for (size_t i = 0; i < shops.size(); i++)
	{
		const Shop& s = shops[i];
		if (s.city < 0)
			continue;
		for (const auto& [k, it] : s.items)
		{
			if (it != item)
				continue;
			const int d = std::max(std::abs(s.x - x), std::abs(s.y - y));
			if (d < bestDist)
			{
				bestDist = d;
				best = static_cast<int>(i);
				pos = k;
			}
		}
	}
	return best;
}

int World::CityAt(int x, int y) const
{
	for (size_t i = 0; i < cities.size(); i++)
	{
		const City& c = cities[i];
		if (x >= c.x1 && x <= c.x2 && y >= c.y1 && y <= c.y2)
			return static_cast<int>(i);
	}
	return -1;
}

std::vector<std::pair<int, int>> World::Route(int x0, int y0, int x1, int y1, int level, int step) const
{
	std::vector<std::pair<int, int>> out;
	auto walkableTile = [&](int x, int y) {
		return x >= 1 && y >= 1 && x < MAX_GRIDX - 1 && y < MAX_GRIDY - 1 && pHeightGrid[y][x] != 127;
	};
	const int sx0 = std::clamp(x0, 1, MAX_GRIDX - 2), sy0 = std::clamp(y0, 1, MAX_GRIDY - 2);
	int gx = std::clamp(x1, 1, MAX_GRIDX - 2), gy = std::clamp(y1, 1, MAX_GRIDY - 2);
	if (!walkableTile(gx, gy))
	{
		bool snapped = false;
		for (int r = 1; r <= 6 && !snapped; r++)
			for (int dy = -r; dy <= r && !snapped; dy++)
				for (int dx = -r; dx <= r && !snapped; dx++)
					if (std::max(std::abs(dx), std::abs(dy)) == r && walkableTile(gx + dx, gy + dy) &&
						!Forbidden(gx + dx, gy + dy, level))
					{
						gx += dx;
						gy += dy;
						snapped = true;
					}
	}
	if (sx0 == gx && sy0 == gy)
		return out;

	auto compress = [&](const std::vector<std::pair<int, int>>& path) {
		size_t cur = 0;
		while (cur + 1 < path.size())
		{
			size_t best = cur + 1;
			const size_t limit = std::min(path.size() - 1, cur + static_cast<size_t>(step));
			for (size_t k = limit; k > cur + 1; k--)
			{
				int rx = path[k].first, ry = path[k].second;
				char dummy[MAX_ROUTE]{};
				if (BASE_GetRoute(path[cur].first, path[cur].second, &rx, &ry, dummy, step, (char*)pHeightGrid, MH) &&
					rx == path[k].first && ry == path[k].second)
				{
					best = k;
					break;
				}
			}
			out.push_back(path[best]);
			cur = best;
		}
	};

	// Caminho rápido para trechos curtos que o BASE_GetRoute resolve sem desviar em A*.
	const int dist = std::max(std::abs(gx - sx0), std::abs(gy - sy0));
	if (walkableTile(sx0, sy0) && dist <= 20)
	{
		int rx = gx, ry = gy;
		char route[MAX_ROUTE]{};
		if (BASE_GetRoute(sx0, sy0, &rx, &ry, route, 20, (char*)pHeightGrid, MH) && rx == gx && ry == gy)
		{
			std::vector<std::pair<int, int>> path;
			path.push_back({ sx0, sy0 });
			int px = sx0, py = sy0;
			bool ok = true;
			for (int i = 0; route[i]; i++)
			{
				const int code = route[i] - '1';
				if (code < 0 || code >= 9)
				{
					ok = false;
					break;
				}
				px += (code % 3) - 1;
				py += (code / 3) - 1;
				if (Forbidden(px, py, level) && !(px == gx && py == gy))
				{
					ok = false;
					break;
				}
				path.push_back({ px, py });
			}
			if (ok && px == gx && py == gy)
			{
				compress(path);
				return out;
			}
		}
	}

	// A* exato 1x1 dentro da caixa do trecho, seguindo pHeightGrid e as regras do BASE_GetRoute.
	{
		const int margin = std::clamp(dist / 2 + 48, 64, 224);
		const int minX = std::max(1, std::min(sx0, gx) - margin);
		const int maxX = std::min(MAX_GRIDX - 2, std::max(sx0, gx) + margin);
		const int minY = std::max(1, std::min(sy0, gy) - margin);
		const int maxY = std::min(MAX_GRIDY - 2, std::max(sy0, gy) + margin);
		const int w = maxX - minX + 1, h = maxY - minY + 1;
		std::vector<int> cost(w * h, INT_MAX), from(w * h, -1);
		using Node = std::pair<int, int>;
		std::priority_queue<Node, std::vector<Node>, std::greater<Node>> open;
		auto heur = [&](int idx) {
			const int x = minX + idx % w, y = minY + idx / w;
			const int dx = std::abs(x - gx), dy = std::abs(y - gy);
			return 10 * std::max(dx, dy) + 4 * std::min(dx, dy);
		};
		const int start = (sy0 - minY) * w + (sx0 - minX);
		const int goal = (gy - minY) * w + (gx - minX);
		cost[start] = 0;
		open.push({ heur(start), start });
		int expanded = 0;
		while (!open.empty() && expanded < 250000)
		{
			const auto [f, c] = open.top();
			open.pop();
			if (c == goal)
				break;
			if (f - heur(c) > cost[c])
				continue;
			expanded++;
			const int x = minX + c % w, y = minY + c / w;
			const int hc = pHeightGrid[y][x];
			for (int dy = -1; dy <= 1; dy++)
				for (int dx = -1; dx <= 1; dx++)
				{
					if (!dx && !dy)
						continue;
					const int nx = x + dx, ny = y + dy;
					if (nx < minX || nx > maxX || ny < minY || ny > maxY)
						continue;
					if (pHeightGrid[ny][nx] == 127)
						continue;
					if (Forbidden(nx, ny, level) && !(nx == gx && ny == gy))
						continue;
					if (!(x == sx0 && y == sy0 && hc == 127))
					{
						if (std::abs(pHeightGrid[ny][nx] - hc) >= MH)
							continue;
						if (dx != 0 && dy != 0)
						{
							const bool okH = pHeightGrid[y][nx] != 127 && std::abs(pHeightGrid[y][nx] - hc) < MH;
							const bool okV = pHeightGrid[ny][x] != 127 && std::abs(pHeightGrid[ny][x] - hc) < MH;
							if (!okH && !okV)
								continue;
						}
					}
					const int n = (ny - minY) * w + (nx - minX);
					const int nc = cost[c] + (dx && dy ? 14 : 10);
					if (nc < cost[n])
					{
						cost[n] = nc;
						from[n] = c;
						open.push({ nc + heur(n), n });
					}
				}
		}
		if (from[goal] >= 0)
		{
			std::vector<std::pair<int, int>> path;
			for (int c = goal; c != start; c = from[c])
				path.push_back({ minX + c % w, minY + c / w });
			path.push_back({ sx0, sy0 });
			std::reverse(path.begin(), path.end());
			compress(path);
			return out;
		}
	}

	// Fallback em células 4x4 (apenas zonas proibidas) para áreas desconectadas (ex.: masmorras).
	const auto& blocked = level >= freeExp ? blockedHigh_ : blockedLow_;
	const int sx = std::clamp(x0 / kCell, 0, kCells - 1), sy = std::clamp(y0 / kCell, 0, kCells - 1);
	const int tx = std::clamp(x1 / kCell, 0, kCells - 1), ty = std::clamp(y1 / kCell, 0, kCells - 1);
	auto straight = [&]() {
		const int n = std::max(std::abs(tx - sx), std::abs(ty - sy));
		for (int i = 0; i <= n; i++)
		{
			const int cx = sx + (tx - sx) * i / std::max(n, 1), cy = sy + (ty - sy) * i / std::max(n, 1);
			if (blocked[cy * kCells + cx] && !(cx == sx && cy == sy))
				return false;
		}
		const int dx = x1 - x0, dy = y1 - y0;
		const int d = std::max(std::abs(dx), std::abs(dy));
		const int steps = std::max(1, (d + step - 1) / step);
		for (int s = 1; s < steps; s++)
		{
			const int nx = x0 + dx * s / steps, ny = y0 + dy * s / steps;
			if (Forbidden(nx, ny, level))
				return false;
		}
		return !Forbidden(x1, y1, level);
	};
	std::vector<std::pair<int, int>> cells;
	if (straight())
	{
		cells.push_back({ x1, y1 });
	}
	else
	{
		std::vector<int> cost(kCells * kCells, INT_MAX), from(kCells * kCells, -1);
		using Node = std::pair<int, int>;
		std::priority_queue<Node, std::vector<Node>, std::greater<Node>> open;
		auto h = [&](int c) {
			const int dx = std::abs(c % kCells - tx), dy = std::abs(c / kCells - ty);
			return 10 * std::max(dx, dy) + 4 * std::min(dx, dy);
		};
		const int start = sy * kCells + sx, goal = ty * kCells + tx;
		cost[start] = 0;
		open.push({ h(start), start });
		int expanded = 0;
		while (!open.empty() && expanded < 600000)
		{
			const auto [f, c] = open.top();
			open.pop();
			if (c == goal)
				break;
			if (f - h(c) > cost[c])
				continue;
			expanded++;
			const int cx = c % kCells, cy = c / kCells;
			for (int dy = -1; dy <= 1; dy++)
				for (int dx = -1; dx <= 1; dx++)
				{
					const int nx = cx + dx, ny = cy + dy;
					if ((!dx && !dy) || nx < 0 || ny < 0 || nx >= kCells || ny >= kCells)
						continue;
					const int n = ny * kCells + nx;
					if (blocked[n] && n != goal)
						continue;
					const int nc = cost[c] + (dx && dy ? 14 : 10);
					if (nc < cost[n])
					{
						cost[n] = nc;
						from[n] = c;
						open.push({ nc + h(n), n });
					}
				}
		}
		if (from[goal] < 0)
			return out;
		for (int c = goal; c != start; c = from[c])
			cells.push_back({ (c % kCells) * kCell + kCell / 2, (c / kCells) * kCell + kCell / 2 });
		std::reverse(cells.begin(), cells.end());
		cells.back() = { x1, y1 };
	}

	int px = x0, py = y0;
	for (const auto& [cx, cy] : cells)
	{
		const int dx = cx - px, dy = cy - py;
		const int d = std::max(std::abs(dx), std::abs(dy));
		if (d > step)
		{
			const int steps = (d + step - 1) / step;
			for (int s = 1; s < steps; s++)
				out.push_back({ px + dx * s / steps, py + dy * s / steps });
		}
		if (cx != px || cy != py)
		{
			px = cx;
			py = cy;
			out.push_back({ px, py });
		}
	}
	return out;
}

}  // namespace lb
