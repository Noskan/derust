#pragma once

/// @file World.h
/// @brief O que o bot sabe do mundo (docs/TESTES.md, B4): lido da árvore do jogo com o próprio código
///        do TMSrv (`tmsrv_core`), só para consulta. Nada daqui roda como servidor.

#include <string>
#include <utility>
#include <vector>

namespace lb
{

/// @brief Um gerador de monstros do NPCGener.txt: onde nasce e o nível do líder.
struct Spot
{
	int x = 0, y = 0;
	int level = 0;
	std::string mob;
};

/// @brief Um NPC com loja (Merchant 1).
struct Shop
{
	int x = 0, y = 0;
	std::string name;
	int city = -1;							///< índice em g_pGuildZone, ou -1 fora das cidades
	std::vector<std::pair<int, int>> items;	///< (vaga no Carry do NPC, item), como o _MSG_Buy pede
};

/// @brief Uma cidade (g_pGuildZone): ponto de volta e limites.
struct City
{
	std::string name;
	int startX = 0, startY = 0;
	int x1 = 0, y1 = 0, x2 = 0, y2 = 0;
};

class World
{
public:
	/// @brief Carrega a árvore (`<tree>/TMSRV/Run`, como o TMSrv). Muda o diretório atual para lá.
	bool Load(const std::string& tree, std::string& error);

	std::vector<Spot> spots;
	std::vector<Shop> shops;
	std::vector<City> cities;
	int freeExp = 0;			///< FREEEXP do gameconfig: abaixo dele o mortal entra no Campo de Treino
	int potion = 0;				///< item de cura (EF_VOLATILE 1) mais barato à venda numa cidade
	int returnScroll = 0;		///< item com EF_VOLATILE 11 (pergaminho de retorno)
	int plainWeapon = 0;		///< arma refinável sem nível de item (a da varredura de refinação)
	int junk = 0;				///< item avulso barato que as lojas compram (para vender e largar)

	/// @brief A loja de cidade mais perto que vende `item`, ou -1; `pos` recebe a vaga.
	int ShopSelling(int item, int x, int y, int& pos) const;

	/// @brief Nomes de monstro (Clan 1, 2, 4 e 5, Merchant 0): o bot só ataca esses.
	bool Huntable(const char* name) const;

	/// @brief Casa em que o servidor mandaria o personagem de volta à cidade: zona de novato
	///        (atributo 0x80) para quem tem nível >= FREEEXP e zona de guilda (0x20).
	bool Forbidden(int x, int y, int level) const;

	/// @brief Cidade que contém a casa, ou -1.
	int CityAt(int x, int y) const;

	/// @brief Caminho de (x0, y0) a (x1, y1) sem passar pelas casas proibidas: pontos a no máximo
	///        `step` casas um do outro. Vazio se não houver caminho.
	std::vector<std::pair<int, int>> Route(int x0, int y0, int x1, int y1, int level, int step) const;

private:
	std::vector<std::string> huntable_;
	std::vector<unsigned char> blockedLow_, blockedHigh_;	///< por célula de kCell casas
};

}  // namespace lb
