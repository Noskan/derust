/// @file Plan.cpp
/// @brief O plano dos bots e as contas de teste. Tudo inventado: nenhum dado de jogador.
#include "Plan.h"

#include <sys/stat.h>

#include <algorithm>
#include <climits>
#include <cstdio>
#include <cstring>
#include <random>

#include "common/Basedef.h"
#include "common/ItemEffect.h"

namespace lb
{

namespace
{

const char* const kClassFile[4] = { "TK", "FM", "BM", "HT" };

// Faixas de nível, uma por par de bots, em rodízio.
const int kTier[][2] = { { 1, 34 }, { 35, 99 }, { 100, 199 }, { 200, 299 }, { 300, 398 } };
constexpr int kTiers = sizeof(kTier) / sizeof(kTier[0]);

// Campo de treino (_MSG_DBCNFCharacterLogin): onde entra o mortal abaixo do FREEEXP.
constexpr int kCampX = 2112, kCampY = 2042;

int Dist(int x1, int y1, int x2, int y2)
{
	return std::max(std::abs(x1 - x2), std::abs(y1 - y2));
}

/// A área de caça: monstros na faixa de nível, que o personagem pode alcançar a pé, e de
/// preferência perto de uma cidade (ou do campo de treino, para quem nasce lá).
int ChooseSpot(const World& w, int level, bool daredevil, std::mt19937& rng)
{
	const bool camp = level - 1 < w.freeExp;
	const double lo = daredevil ? 1.0 : 0.25, hi = daredevil ? 1.6 : 0.7;
	std::vector<int> near, far;
	for (size_t i = 0; i < w.spots.size(); i++)
	{
		const Spot& s = w.spots[i];
		if (w.Forbidden(s.x, s.y, level - 1))
			continue;
		const double ratio = static_cast<double>(s.level) / std::max(level, 1);
		if (ratio < lo || ratio > hi)
			continue;
		int d = INT_MAX;
		if (camp)
			d = Dist(s.x, s.y, kCampX, kCampY);
		else
			for (int c = 0; c < 4; c++)
				d = std::min(d, Dist(s.x, s.y, w.cities[c].startX, w.cities[c].startY));
		(d <= (camp ? 250 : 600) ? near : far).push_back(static_cast<int>(i));
	}
	const std::vector<int>& pool = !near.empty() ? near : far;
	if (!pool.empty())
		return pool[rng() % pool.size()];
	// Nenhum na faixa: o de nível mais próximo que não seja proibido.
	int best = -1, bestDiff = INT_MAX;
	for (size_t i = 0; i < w.spots.size(); i++)
	{
		const Spot& s = w.spots[i];
		const int diff = std::abs(s.level - (daredevil ? level : level / 2));
		if (!w.Forbidden(s.x, s.y, level - 1) && diff < bestDiff)
		{
			bestDiff = diff;
			best = static_cast<int>(i);
		}
	}
	return best;
}

int NearestCity(const World& w, int x, int y)
{
	int best = 0, bestDist = INT_MAX;
	for (int c = 0; c < 4; c++)
	{
		const int d = Dist(x, y, w.cities[c].startX, w.cities[c].startY);
		if (d < bestDist)
		{
			bestDist = d;
			best = c;
		}
	}
	return best;
}

STRUCT_ITEM Single(int index)
{
	STRUCT_ITEM it{};
	it.sIndex = static_cast<short>(index);
	return it;
}

STRUCT_ITEM Stack(int index, int amount)
{
	STRUCT_ITEM it = Single(index);
	it.stEffect[0].cEffect = EF_AMOUNT;
	it.stEffect[0].cValue = static_cast<unsigned char>(amount);
	return it;
}

bool ReadBaseMob(const std::string& tree, int cls, STRUCT_MOB& mob)
{
	const std::string path = tree + "/DBSRV/Run/BaseMob/" + kClassFile[cls];
	FILE* fp = std::fopen(path.c_str(), "rb");
	if (!fp)
		return false;
	const bool ok = std::fread(&mob, sizeof(mob), 1, fp) == 1;
	std::fclose(fp);
	mob.BaseScore = mob.CurrentScore;	// como o DBSrv
	return ok;
}

/// Os pontos de status que o mortal ganha até `lvl` (BASE_GetBonusScorePoint).
int LevelPoints(int lvl)
{
	int p = lvl * 5;
	if (lvl >= 254)
		p += (lvl - 254) * 5;
	if (lvl >= 299)
		p += (lvl - 299) * 10;
	if (lvl >= 354)
		p += (lvl - 354) * -8;
	return p;
}

/// O personagem do plano, como o servidor o deixaria depois de subir de nível jogando
/// (CMob::CheckGetLevel): HP, MP, defesa e pontos por nível, gastos como um jogador da classe.
void LevelUp(STRUCT_MOB& mob, int level)
{
	const int cls = mob.Class;
	for (int lvl = 1; lvl < level; lvl++)
	{
		mob.BaseScore.Level++;
		mob.BaseScore.MaxHp += g_pIncrementHp[cls];
		mob.BaseScore.MaxMp += g_pIncrementMp[cls];
		mob.SkillBonus += mob.BaseScore.Level >= 200 ? 4 : 3;
		mob.SpecialBonus += 2;
		mob.BaseScore.Ac++;
	}
	// Str, Int, Dex e Con, em décimos.
	static const int kSplit[4][4] = { { 6, 0, 1, 3 }, { 0, 7, 0, 3 }, { 1, 5, 0, 4 }, { 1, 0, 6, 3 } };
	const int points = LevelPoints(mob.BaseScore.Level);
	int given = 0;
	short* stat[4] = { &mob.BaseScore.Str, &mob.BaseScore.Int, &mob.BaseScore.Dex, &mob.BaseScore.Con };
	for (int s = 0; s < 4; s++)
	{
		const int add = s == 3 ? points - given : points * kSplit[cls][s] / 10;
		*stat[s] = static_cast<short>(*stat[s] + add);
		given += add;
	}
	mob.ScoreBonus = 0;
}

}  // namespace

std::vector<Plan> MakePlans(const World& w, int first, int count, unsigned seed)
{
	std::vector<Plan> out;
	for (int i = first; i < first + count; i++)
	{
		// Cada par tira a sua sorte da semente e do número do par: o plano do bot 7 é o mesmo em
		// qualquer rodada com a mesma semente, com 10 ou com 1000 bots.
		const int pair = i / 2;
		std::mt19937 pairRng(seed * 2654435761u + static_cast<unsigned>(pair) * 40503u + 17u);
		std::mt19937 rng(seed * 2246822519u + static_cast<unsigned>(i) * 3266489917u + 5u);
		const int tier = pair % kTiers;
		const int baseLevel = kTier[tier][0] + static_cast<int>(pairRng() % (kTier[tier][1] - kTier[tier][0] + 1));
		Plan p;
		p.index = i;
		char buf[32];
		std::snprintf(buf, sizeof(buf), "LB%05d", i);
		p.account = buf;
		std::snprintf(buf, sizeof(buf), "carga%05d", i);
		p.password = buf;
		p.numeric = "1234";
		std::snprintf(buf, sizeof(buf), "Lb%05d", i);
		p.name = buf;
		p.cls = static_cast<int>(rng() % 4);
		p.level = std::clamp(baseLevel + static_cast<int>(rng() % 5) - 2, kTier[tier][0], kTier[tier][1]);
		p.buddy = (i % 2 == 0) ? i + 1 : i - 1;
		if (p.buddy >= first + count)
			p.buddy = -1;
		// Um par em cada dez caça acima do nível (morte e renascimento).
		p.daredevil = pairRng() % 10 == 0;
		// Os dois do par caçam na mesma área (o do índice par escolhe).
		std::mt19937 spotRng(seed * 97u + static_cast<unsigned>(pair) * 7919u);
		p.spot = ChooseSpot(w, baseLevel, p.daredevil, spotRng);
		p.city = p.spot >= 0 ? NearestCity(w, w.spots[p.spot].x, w.spots[p.spot].y) : 0;
		out.push_back(p);
	}
	return out;
}

bool WriteAccounts(const World& w, const std::vector<Plan>& plans, const std::string& tree, const std::string& run,
	std::string& error)
{
	STRUCT_MOB base[4];
	for (int c = 0; c < 4; c++)
		if (!ReadBaseMob(tree, c, base[c]))
		{
			error = "não li o BaseMob " + std::string(kClassFile[c]) + " em " + tree;
			return false;
		}
	mkdir((run + "/account").c_str(), 0755);
	for (const Plan& p : plans)
	{
		static STRUCT_ACCOUNTFILE f;
		std::memset(&f, 0, sizeof(f));
		std::strncpy(f.Info.AccountName, p.account.c_str(), ACCOUNTNAME_LENGTH - 1);
		std::strncpy(f.Info.AccountPass, p.password.c_str(), ACCOUNTPASS_LENGTH - 1);
		std::memcpy(f.Info.NumericToken, p.numeric.data(), std::min<size_t>(p.numeric.size(), sizeof(f.Info.NumericToken)));

		STRUCT_MOB& mob = f.Char[0];
		mob = base[p.cls];
		std::memset(mob.MobName, 0, NAME_LENGTH);
		std::strncpy(mob.MobName, p.name.c_str(), NAME_LENGTH - 1);
		mob.Merchant = static_cast<unsigned char>((mob.Merchant & 0x3F) | (p.city << 6));
		LevelUp(mob, p.level);
		mob.Exp = g_pNextLevel[p.level - 1];
		mob.CurrentScore = mob.BaseScore;
		mob.CurrentScore.Hp = mob.CurrentScore.MaxHp;
		mob.CurrentScore.Mp = mob.CurrentScore.MaxMp;
		mob.Coin = 300000 + (p.index * 7919) % 700000;

		// O inventário que os comportamentos usam (Bot.cpp, kSlot*).
		std::memset(mob.Carry, 0, sizeof(mob.Carry));
		mob.Carry[0] = Stack(w.potion, 60);
		mob.Carry[1] = Single(w.returnScroll);
		mob.Carry[2] = Single(w.returnScroll);
		for (int k = 3; k < 10; k++)
			mob.Carry[k] = Single(413);
		for (int k = 10; k < 13; k++)
			mob.Carry[k] = Single(2441);
		for (int k = 13; k < 16; k++)
			mob.Carry[k] = Single(412);
		for (int k = 16; k < 20; k++)
			mob.Carry[k] = Single(w.junk);
		// A arma da refinação, com o EF_SANC que o BASE_SetItemSanc precisa achar.
		if (mob.Equip[6].sIndex <= 0)
			mob.Equip[6] = Single(w.plainWeapon);
		bool sanc = false;
		for (const STRUCT_BONUSEFFECT& e : mob.Equip[6].stEffect)
			sanc |= e.cEffect == EF_SANC;
		for (STRUCT_BONUSEFFECT& e : mob.Equip[6].stEffect)
			if (!sanc && e.cEffect == 0)
			{
				e.cEffect = EF_SANC;
				e.cValue = 0;
				sanc = true;
			}

		BASE_ClearMobExtra(&f.mobExtra[0]);
		f.mobExtra[0].ClassMaster = MORTAL;
		f.mobExtra[0].MortalFace = mob.Equip[0].sIndex;
		BASE_GetBonusScorePoint(&mob, &f.mobExtra[0]);
		std::memset(f.ShortSkill, -1, sizeof(f.ShortSkill));

		const std::string dir = run + "/account/" + p.account.substr(0, 1);
		mkdir(dir.c_str(), 0755);
		const std::string path = dir + "/" + p.account;
		FILE* fp = std::fopen(path.c_str(), "wb");
		if (!fp || std::fwrite(&f, sizeof(f), 1, fp) != 1)
		{
			if (fp)
				std::fclose(fp);
			error = "não gravei " + path;
			return false;
		}
		std::fclose(fp);
	}
	return true;
}

}  // namespace lb
