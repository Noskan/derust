#include "core/pch.h"
#include "effects/TMEffectGold.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectGold::TMEffectGold(TMVector3 vecStart, float vecLiveTime)
	: TMEffect(),
	m_dwStartTime(0),
	m_dwLifeTime(0),
	m_vecStartPos(vecStart),
	m_vecEndPos(vecStart),
	m_LiveTime(vecLiveTime),
	m_Hight(1.0f),
	m_Meshidx(0)
{
	m_vecPosition = vecStart;
}

TMEffectGold::~TMEffectGold()
{
}

int TMEffectGold::FrameMove(unsigned int dwServerTime)
{
	if (m_dwLifeTime == 0)
		return 0;

	const float progress = static_cast<float>(dwServerTime - m_dwStartTime) / static_cast<float>(m_dwLifeTime);
	const float startPos[3]{ m_vecStartPos.x, m_vecStartPos.y, m_vecStartPos.z };
	const float endPos[3]{ m_vecEndPos.x, m_vecEndPos.y, m_vecEndPos.z };
	float outPos[3]{};
	tmclient_vfx13_step_gold_arc(startPos, endPos, m_Hight, progress, outPos);
	m_vecPosition = TMVector3{ outPos[0], outPos[1], outPos[2] };
	return 1;
}

int TMEffectGold::Render()
{
	return 0;
}
