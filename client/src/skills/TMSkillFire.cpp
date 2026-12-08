#include "core/pch.h"
#include "skills/TMSkillFire.h"
#include "effects/TMEffectBillBoard.h"
#include "scene/TMObject.h"
#include "entities/TMShade.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillFire::TMSkillFire(TMVector3 vecPosition, int nType, TMObject* pOwner, unsigned int dwColor, unsigned int dwColor2)
	: TMEffect()
{
	m_nType = nType;
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLastTime = 0;
	m_pOwner = pOwner;
	m_dwColor = dwColor;
	m_dwColor2 = dwColor2;
	m_fAngle = 0.0f;
	m_pLightMap = nullptr;

	int32_t shadeSize = 0;
	const uint8_t spawnShade = tmclient_vfx13_resolve_skill_fire_init(m_nType, &m_dwLifeTime, &shadeSize);
	if (spawnShade != 0)
	{
		m_pLightMap = new TMShade(shadeSize, 7, 1.0f);
		if (m_pLightMap)
		{
			m_pLightMap->SetColor(m_dwColor2);
			m_pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
			m_pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });
			m_pLightMap->m_dwLifeTime = m_dwLifeTime + 1000;
			g_pCurrentScene->m_pEffectContainer->AddChild(m_pLightMap);
		}
	}

	if (g_pSoundManager && g_pSoundManager->GetSoundData(155))
		g_pSoundManager->GetSoundData(155)->Play(0, 0);
}

TMSkillFire::~TMSkillFire()
{
}

int TMSkillFire::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();

	if (!IsVisible())
		return 0;

	TmVfx13SkillFireInput fireIn{};
	fireIn.server_time = dwServerTime;
	fireIn.start_time = m_dwStartTime;
	fireIn.life_time = m_dwLifeTime;
	fireIn.last_time = m_dwLastTime;
	fireIn.n_type = m_nType;
	fireIn.fps = g_pDevice->m_fFPS;

	TmVfx13SkillFireOutput fireOut{};
	tmclient_vfx13_step_skill_fire(&fireIn, &fireOut);

	if (fireOut.early_wait != 0)
		return 1;
	if (fireOut.detach_owner != 0 && m_pOwner)
		m_pOwner = nullptr;

	if (fireOut.expired != 0)
	{
		g_pObjectManager->DeleteObject(this);
		return 1;
	}

	if (fireOut.emit_now != 0)
	{
		if (m_pOwner)
		{
			m_vecPosition.x = m_pOwner->m_vecPosition.x;
			m_vecPosition.z = m_pOwner->m_vecPosition.y;
			m_vecPosition.y = m_pOwner->m_fHeight;

			if (m_pLightMap)
				m_pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });
		}

		if (!g_bHideEffect)
		{
			const int nRand = rand();
			auto pEffect = new TMEffectBillBoard(
				fireOut.tex_index,
				fireOut.bill_life,
				fireOut.scale_xyz[0],
				fireOut.scale_xyz[1],
				fireOut.scale_xyz[2],
				fireOut.scale_vel,
				fireOut.cycle_count,
				fireOut.cycle_time);

			if (!pEffect)
				return 0;

			pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
			pEffect->m_vecStartPos = { static_cast<float>(nRand % 5) * 0.0099999998f + m_vecPosition.x, m_vecPosition.y, static_cast<float>(nRand % 5) * 0.0099999998f + m_vecPosition.z };
			pEffect->m_vecPosition = pEffect->m_vecStartPos;
			pEffect->m_nParticleType = 1;
			pEffect->m_fParticleV = fireOut.particle_v;
			pEffect->SetColor(m_dwColor);
			g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
		}

		m_dwLastTime = dwServerTime;
	}

	return 1;
}
