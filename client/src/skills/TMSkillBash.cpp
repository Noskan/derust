#include "core/pch.h"
#include "skills/TMSkillBash.h"
#include "skills/TMSkillExplosion2.h"
#include "skills/TMSkillSpeedUp.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillBash::TMSkillBash(TMVector3 vecPosition, int nType)
{
	m_vecPosition = vecPosition;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLifeTime = 700;
	m_dwLastTime = 0;
	m_nType = nType;
}

TMSkillBash::~TMSkillBash()
{
	auto pSkillExplosion2 = new TMSkillExplosion2(m_vecPosition, 0, 0.5f, 250, 0xFFFFFFFF);
	if (pSkillExplosion2 != nullptr)
		g_pCurrentScene->m_pEffectContainer->AddChild(pSkillExplosion2);
}

int TMSkillBash::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();

    if (!IsVisible())
        return 0;

    if (!g_pCurrentScene)
        return 0;

    const int rx = rand() % 3;
    const int ry = rand() % 3;
    const float basePos[3]{ m_vecPosition.x, m_vecPosition.y, m_vecPosition.z };
    float spawnPos[3]{};
    uint8_t emitNow = 0;

    if (tmclient_vfx13_step_skill_bash(dwServerTime, m_dwStartTime, m_dwLifeTime, m_dwLastTime, basePos, rx, ry, spawnPos, &emitNow) != 0)
    {
        g_pObjectManager->DeleteObject(this);
    }
    else if (emitNow != 0)
    {
        auto pSkillSpeedUp = new TMSkillSpeedUp(TMVector3{ spawnPos[0], spawnPos[1], spawnPos[2] }, 1);
        if (pSkillSpeedUp != nullptr)
            g_pCurrentScene->m_pEffectContainer->AddChild(pSkillSpeedUp);

        m_dwLastTime = dwServerTime;
    }
    return 1;
}
