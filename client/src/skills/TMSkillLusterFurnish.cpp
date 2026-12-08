#include "core/pch.h"
#include "skills/TMSkillLusterFurnish.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSKillLusterFurnish::TMSKillLusterFurnish(TMVector3 vecStart, TMVector3 vecEnd)
	: TMEffect()
{
	m_vecStartPos = vecStart;
	m_vecEndPos = vecEnd;

	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_dwLifeTime = 2000;
}

TMSKillLusterFurnish::~TMSKillLusterFurnish()
{
}

int TMSKillLusterFurnish::FrameMove(unsigned int dwServerTime)
{
	if (!IsVisible())
		return 0;

	dwServerTime = g_pTimerManager->GetServerTime();
	const float startArr[3]{ m_vecStartPos.x, m_vecStartPos.y, m_vecStartPos.z };
	const float endArr[3]{ m_vecEndPos.x, m_vecEndPos.y, m_vecEndPos.z };
	float posOut[3]{};

	if (tmclient_vfx13_step_luster_furnish(dwServerTime, m_dwStartTime, m_dwLifeTime, startArr, endArr, posOut) != 0)
		g_pObjectManager->DeleteObject(this);
	else
		m_vecPosition = TMVector3{ posOut[0], posOut[1], posOut[2] };

	return 1;
}

int TMSKillLusterFurnish::Render()
{
	return 1;
}
