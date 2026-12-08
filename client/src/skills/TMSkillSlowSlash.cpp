#include "core/pch.h"
#include "skills/TMSkillSlowSlash.h"
#include "scene/TMObject.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillSlowSlash::TMSkillSlowSlash(TMVector3 vecStart, TMVector3 vecTarget, int nType, TMObject* pOwner)
	: TMEffect()
{
	m_nType = nType;
	m_vecStartPos = vecStart;
	m_vecPosition = vecStart;
	m_vecTargetPos = vecTarget;

	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLifeTime = 2000;
	m_dwLastTime = 0;
	m_pOwner = pOwner;
	m_nTextureIndex = 2;

	if (!nType && g_pSoundManager)
	{
		if (g_pSoundManager->GetSoundData(167))
			g_pSoundManager->GetSoundData(167)->Play(0, 0);
	}
}

TMSkillSlowSlash::~TMSkillSlowSlash()
{
}

int TMSkillSlowSlash::FrameMove(unsigned int dwServerTime)
{
	if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELECT_SERVER)
		m_pOwner = nullptr;

	dwServerTime = g_pTimerManager->GetServerTime();

	if (!IsVisible())
		return 0;

	TmVfx13SlowSlashInput ssIn{};
	ssIn.server_time = dwServerTime;
	ssIn.start_time = m_dwStartTime;
	ssIn.life_time = m_dwLifeTime;
	ssIn.last_time = m_dwLastTime;
	ssIn.n_type = m_nType;
	ssIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
	ssIn.cur_pos[0] = m_vecPosition.x;
	ssIn.cur_pos[1] = m_vecPosition.y;
	ssIn.cur_pos[2] = m_vecPosition.z;
	ssIn.start_pos[0] = m_vecStartPos.x;
	ssIn.start_pos[1] = m_vecStartPos.y;
	ssIn.start_pos[2] = m_vecStartPos.z;
	ssIn.target_pos[0] = m_vecTargetPos.x;
	ssIn.target_pos[1] = m_vecTargetPos.y;
	ssIn.target_pos[2] = m_vecTargetPos.z;
	if (m_pOwner != nullptr)
	{
		ssIn.owner_pos[0] = m_pOwner->m_vecPosition.x;
		ssIn.owner_pos[1] = m_pOwner->m_fHeight;
		ssIn.owner_pos[2] = m_pOwner->m_vecPosition.y;
	}

	TmVfx13SlowSlashOutput ssOut{};
	tmclient_vfx13_step_slow_slash(&ssIn, &ssOut);

	if (ssOut.detach_owner != 0)
		m_pOwner = nullptr;

	if (ssOut.expired != 0)
	{
		g_pObjectManager->DeleteObject(this);
		return 1;
	}

	if (ssOut.emit_now != 0)
	{
		m_vecPosition = TMVector3{ ssOut.pos[0], ssOut.pos[1], ssOut.pos[2] };

		if (!g_bHideEffect)
		{
			const int nRand = rand();
			auto pEffect = new TMEffectBillBoard(m_nTextureIndex, 2000u, ssOut.size, ssOut.size, ssOut.size, 0.000099999997f, 1, 80);
			if (!pEffect)
				return 1;

			pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
			pEffect->m_vecStartPos = { static_cast<float>(nRand % 5 + 1) * 0.1f + m_vecPosition.x, m_vecPosition.y, static_cast<float>(nRand % 5) * 0.1f + m_vecPosition.z };
			pEffect->m_vecPosition = pEffect->m_vecStartPos;
			pEffect->SetColor(ssOut.color);
			pEffect->m_nParticleType = nRand % 3 + 1;
			pEffect->m_fParticleV = 1.5f;
			pEffect->m_fParticleH = ssOut.particle_h;
			pEffect->m_fCircleSpeed = 3.0f;

			g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
		}

		m_dwLastTime = dwServerTime;
	}

	return 1;
}
