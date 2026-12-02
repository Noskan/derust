#pragma once

/// @file Plan.h
/// @brief Quem é cada bot (docs/TESTES.md, B4): conta inventada, classe, nível, cidade, área de caça
///        e parceiro. O `prepare` (as contas) e o `run` (os bots) tiram o mesmo plano da semente.

#include <string>
#include <vector>

#include "World.h"

namespace lb
{

struct Plan
{
	int index = 0;
	std::string account, password, numeric, name;
	int cls = 0;
	int level = 1;
	int city = 0;			///< cidade de nascimento (bits 0xC0 do Merchant), perto da área de caça
	int spot = -1;			///< índice em World::spots
	int buddy = -1;			///< o par de troca, grupo e corridas (2k e 2k+1, do mesmo nível)
	bool daredevil = false;	///< caça monstros acima do nível: morre e renasce
};

/// @brief O plano dos bots `first` .. `first + count - 1`.
std::vector<Plan> MakePlans(const World& w, int first, int count, unsigned seed);

/// @brief Grava os arquivos de conta (`<run>/account/<letra>/<CONTA>`, o formato do DBSrv que o
///        `w2db import` lê). `tree` é a árvore do jogo (os BaseMob).
bool WriteAccounts(const World& w, const std::vector<Plan>& plans, const std::string& tree, const std::string& run,
	std::string& error);

}  // namespace lb
