#include "core/pch.h"
#include "skills/TMSkillSnow.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillSnow::TMSkillSnow(TMVector3 vecTarget)
{
	(void)vecTarget;
}

TMSkillSnow::~TMSkillSnow()
{
}

int TMSkillSnow::Render()
{
	return 0;
}

int TMSkillSnow::IsVisible()
{
	return 0;
}

int TMSkillSnow::FrameMove(unsigned int dwServerTime)
{
	return tmclient_vfx13_step_skill_snow(dwServerTime);
}
