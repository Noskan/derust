#include "core/pch.h"
#include "effects/TMEffectFirework.h"
#include "effects/tmclient_vfx_wave13_ffi.h"
#include <cstring>

TMEffectFireWork::TMEffectFireWork(TMVector3 vecPositiont, int nType) : TreeNode(0),
	m_nType(nType),
	m_dwColor(0xFFFFFFFFu),
	m_vertex{},
	m_Particle{},
	m_dwStartTime(0),
	m_bBomb(0),
	m_vAddFireWork{},
	m_nColorType(0),
	m_ArrCustomShape{}
{
	m_vAddFireWork[0] = vecPositiont;
}

TMEffectFireWork::~TMEffectFireWork()
{
}

int TMEffectFireWork::FrameMove(unsigned int dwServerTime)
{
	if (m_dwStartTime == 0)
		return 0;

	const float elapsedS = static_cast<float>(dwServerTime - m_dwStartTime) * 0.001f;
	for (auto& pt : m_Particle)
	{
		if (pt.fLifetime <= 0.0f)
			continue;
		const float initPos[3]{ pt.vInitialPosition.x, pt.vInitialPosition.y, pt.vInitialPosition.z };
		const float initVel[3]{ pt.vInitialVelocity.x, pt.vInitialVelocity.y, pt.vInitialVelocity.z };
		float outPos[3]{};
		tmclient_vfx13_step_firework_particle(initPos, initVel, elapsedS, pt.fLifetime, outPos, &pt.fMaturity);
		pt.vPosition = TMVector3{ outPos[0], outPos[1], outPos[2] };
	}
	return 1;
}

int TMEffectFireWork::Render()
{
	return 0;
}

Particle* TMEffectFireWork::SetParticle(Particle* result, unsigned short wType, float fLifeTime, TMVector3 vBasePosition, TMVector3 vBaseVelocity)
{
	if (result == nullptr)
		return nullptr;

	result->vInitialPosition = vBasePosition;
	result->vInitialVelocity = vBaseVelocity;
	result->vLaunchVelocity = vBaseVelocity;
	result->fLifetime = fLifeTime;
	result->wType = wType;
	result->fSize = 1.0f;

	const float initPos[3]{ vBasePosition.x, vBasePosition.y, vBasePosition.z };
	const float initVel[3]{ vBaseVelocity.x, vBaseVelocity.y, vBaseVelocity.z };
	float outPos[3]{};
	tmclient_vfx13_step_firework_particle(initPos, initVel, 0.0f, fLifeTime, outPos, &result->fMaturity);
	result->vPosition = TMVector3{ outPos[0], outPos[1], outPos[2] };
	return result;
}

void TMEffectFireWork::SetCustomFireWork(char* pBuffer)
{
	if (pBuffer != nullptr)
		std::memcpy(m_ArrCustomShape, pBuffer, sizeof(m_ArrCustomShape));
}
