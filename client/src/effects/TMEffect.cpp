#include "core/pch.h"
#include "effects/TMEffect.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffect::TMEffect() : TreeNode(0),
	m_matEffect{},
	m_vecPosition{}
{
	m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
	m_bVisible = 1;
	m_bShow = 1;
	m_fRadius = 1.0f;
}

TMEffect::~TMEffect()
{
}

int TMEffect::Render()
{
	return 1;
}

int TMEffect::FrameMove(unsigned int dwServerTime)
{
	return 1;
}

int TMEffect::IsVisible()
{
	const auto* pCamera = (g_pObjectManager != nullptr) ? g_pObjectManager->m_pCamera : nullptr;
	TmVfx13FrustumInput input{};
	input.scene_is_field = (g_pCurrentScene != nullptr &&
		g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD) ? 1 : 0;
	input.show = m_bShow;
	input.cam_method = (pCamera != nullptr) ? pCamera->m_nMethod : 1;
	input.pos_xz[0] = m_vecPosition.x;
	input.pos_xz[1] = m_vecPosition.z;
	if (pCamera != nullptr)
	{
		input.cam_cx_cy[0] = pCamera->m_fCX;
		input.cam_cx_cy[1] = pCamera->m_fCY;
		input.cam_rect[0] = pCamera->m_fX1;
		input.cam_rect[1] = pCamera->m_fX2;
		input.cam_rect[2] = pCamera->m_fY1;
		input.cam_rect[3] = pCamera->m_fY2;
	}
	m_bVisible = tmclient_vfx13_eval_frustum_visible(&input);
	return m_bVisible;
}
