#include "core/pch.h"
#include "entities/TMShade.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMGlobal.h"
#include "scene/TMObject.h"
#include "entities/TMHuman.h"
#include "render/TMCamera.h"
#include "effects/tmclient_vfx_ffi.h"

TMEffectBillBoard::TMEffectBillBoard(int nTextureIndex, unsigned int dwLifeTime, float fScaleX, float fScaleY, float fScaleZ, float fVelocity, int nCycleCount, int nCycleTime) :
	TMEffect(),
	m_vecScale{},
	m_vecStartPos{},
	m_vecDir{},
	m_vecRotAxis{}
{
	m_fAxisAngle = 0.0f;
	m_nParticleType = 0;
	m_dwCreateTime = 0;
	m_fProgress = 0.0f;
	m_bFrameMove = 1;
	m_dwLifeTime = dwLifeTime;
	m_vecScale.x = fScaleX;
	m_vecScale.y = fScaleY;
	m_vecScale.z = fScaleZ;
	m_fScaleVelX = fVelocity;
	m_fScaleVelY = fVelocity;
	m_fScaleVelZ = fVelocity;
	m_nTextureIndex = nTextureIndex;
	m_nCycleIndex = 0;
	m_nCycleCount = nCycleCount;
	m_nCycleTime = nCycleTime;
	m_nFade = 1;
	m_bLookCam = 1;
	m_bStickGround = 0;
	m_pOwner = 0;
	m_pLightMap = 0;
	m_fParticleH = 1.0f;
	m_fParticleV = 2.0f;
	m_fCircleSpeed = 6.0f;
	m_fBaseAlpha = 0.69999999f;

	m_vecPosition = TMVector3{ 0.0f, 0.0f, 0.0f };

	m_vertex[0].position = TMVector3{ -0.5f, -0.5f, 0.0f };
	m_vertex[1].position = TMVector3{ 0.5f, -0.5f, 0.0f };
	m_vertex[2].position = TMVector3{ 0.5f, 0.5f, 0.0f };
	m_vertex[3].position = TMVector3{ -0.5f, 0.5f, 0.0f };

	m_vertex[0].tu = 0.02f;
	m_vertex[0].tv = 0.98000002f;
	m_vertex[1].tu = 0.98000002f;
	m_vertex[1].tv = 0.98000002f;
	m_vertex[2].tu = 0.98000002f;
	m_vertex[2].tv = 0.02f;
	m_vertex[3].tu = 0.02f;
	m_vertex[3].tv = 0.02f;

	SetColor(0xFFFFFFFF);

	if (nTextureIndex == 33)
	{
		m_vertex[0].tu = 0.0f;
		m_vertex[0].tv = 1.0f;
		m_vertex[1].tu = 1.0f;
		m_vertex[1].tv = 1.0f;
		m_vertex[2].tu = 1.0f;
		m_vertex[2].tv = 0.0f;
		m_vertex[3].tu = 0.0f;
		m_vertex[3].tv = 0.0f;
	}

	m_nAnimationType = 0;
	m_bIsinit = 0;
}

TMEffectBillBoard::~TMEffectBillBoard()
{
	if (m_pLightMap)
	{
		delete m_pLightMap;

		m_pLightMap = nullptr;
	}
}

int TMEffectBillBoard::Render()
{
	if (g_bHideBackground == 1)
		return 0;

	if (!m_bIsinit)
		return 0;

	if (!strlen(g_pTextureManager->m_stEffectTextureList[m_nTextureIndex].szFileName))
		return 0;

	if (m_dwKey != static_cast<unsigned int>(-1) &&
		m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey1) &&
		m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey2) &&
		m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey3) &&
		m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey4))
	{
		return 0;
	}

	TMVector3 vec
	{
		g_pObjectManager->m_pCamera->m_cameraPos.x,
		0.0f,
		g_pObjectManager->m_pCamera->m_cameraPos.z
	};

	float fLen = m_vecPosition.DistanceFrom(vec);

	if (fLen > 45.0f)
		return 1;

	if (g_bHideEffect == 1 && m_nTextureIndex != 56 && m_nTextureIndex != 60 && m_nTextureIndex != 45)
		return 1;

	if (g_bHideEffect == 1 && m_nFade)
		return 1;

	if (m_dwLifeTime && m_fProgress < 0.050000001f)
		return 1;

	if (m_bVisible == 1)
	{
		g_pDevice->m_pd3dDevice->SetTransform((D3DTRANSFORMSTATETYPE)256, &m_matEffect);
		g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);

		if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
		{
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
			g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
		}
		else
		{
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
			g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 4u);
		}
		g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

		g_pDevice->m_pd3dDevice->SetFVF(322u);

		g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_nCycleIndex + m_nTextureIndex, 5000u));

		if (g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vertex, 24u) < 0) 
			return 0;

		g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);

		if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
		else
			g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
	}
	return 1;
}

void TMEffectBillBoard::SetColor(unsigned int dwColor)
{
	for (int i = 0; i < 4; ++i)
		m_vertex[i].diffuse = dwColor;

	m_dwA = (dwColor & 0xFF000000) >> 24;
	m_dwR = (dwColor & 0xFF0000) >> 16;
	m_dwG = (dwColor & 0xFF00) >> 8;
	m_dwB = static_cast<unsigned char>(dwColor);
}

int TMEffectBillBoard::FrameMove(unsigned int dwServerTime)
{
	if (!m_bFrameMove && dwServerTime)
		return 1;

	m_bIsinit = 1;

	dwServerTime = g_pTimerManager->GetServerTime();

	if (m_pOwner && m_nParticleType != 9)
	{
		if (m_pOwner->m_dwObjType == 3 && static_cast<TMHuman*>(m_pOwner)->m_cMount == 1)
		{
			m_vecPosition = m_pOwner->m_vecSkinPos;
			m_vecPosition.y += (m_vecScale.y / 2.0f);
		}
		else
		{
			m_vecPosition.x = m_pOwner->m_vecPosition.x;
			m_vecPosition.z = m_pOwner->m_vecPosition.y;
			m_vecPosition.y = (m_vecScale.y / 2.0f) + m_pOwner->m_fHeight;
		}
	}

	TmVfxBillboardStepInput stepIn{};
	stepIn.server_time = dwServerTime;
	stepIn.create_time = m_dwCreateTime;
	stepIn.life_time = m_dwLifeTime;
	stepIn.phase_mod_100 = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(this) % 100u);
	stepIn.prev_progress = m_fProgress;
	stepIn.base_alpha = m_fBaseAlpha;
	stepIn.cycle_count = m_nCycleCount;
	stepIn.cycle_time = m_nCycleTime;
	stepIn.fade_mode = m_nFade;
	stepIn.particle_type = m_nParticleType;
	stepIn.animation_type = m_nAnimationType;
	stepIn.look_cam = m_bLookCam;
	stepIn.stick_ground = m_bStickGround;
	stepIn.has_owner = m_pOwner ? 1 : 0;
	stepIn.rgba[0] = m_dwA;
	stepIn.rgba[1] = m_dwR;
	stepIn.rgba[2] = m_dwG;
	stepIn.rgba[3] = m_dwB;
	stepIn.current_diffuse = m_vertex[0].diffuse;
	stepIn.pos[0] = m_vecPosition.x;
	stepIn.pos[1] = m_vecPosition.y;
	stepIn.pos[2] = m_vecPosition.z;
	stepIn.start_pos[0] = m_vecStartPos.x;
	stepIn.start_pos[1] = m_vecStartPos.y;
	stepIn.start_pos[2] = m_vecStartPos.z;
	stepIn.dir[0] = m_vecDir.x;
	stepIn.dir[1] = m_vecDir.y;
	stepIn.dir[2] = m_vecDir.z;
	if (m_pOwner)
	{
		if (m_pOwner->m_dwObjType == 3 && static_cast<TMHuman*>(m_pOwner)->m_cMount == 1)
		{
			stepIn.owner_target_pos[0] = m_pOwner->m_vecSkinPos.x;
			stepIn.owner_target_pos[1] = m_pOwner->m_vecSkinPos.y + 1.0f;
			stepIn.owner_target_pos[2] = m_pOwner->m_vecSkinPos.y;
		}
		else
		{
			stepIn.owner_target_pos[0] = m_pOwner->m_vecPosition.x;
			stepIn.owner_target_pos[1] = m_pOwner->m_fHeight + 1.0f;
			stepIn.owner_target_pos[2] = m_pOwner->m_vecPosition.y;
		}
	}
	stepIn.scale[0] = m_vecScale.x;
	stepIn.scale[1] = m_vecScale.y;
	stepIn.scale[2] = m_vecScale.z;
	stepIn.scale_vel[0] = m_fScaleVelX;
	stepIn.scale_vel[1] = m_fScaleVelY;
	stepIn.scale_vel[2] = m_fScaleVelZ;
	stepIn.particle_h = m_fParticleH;
	stepIn.particle_v = m_fParticleV;
	stepIn.circle_speed = m_fCircleSpeed;
	stepIn.rot_axis_angle = m_fRotAxisAngle;

	TmVfxBillboardStepOutput stepOut{};
	tmclient_vfx_step_billboard(&stepIn, &stepOut);
	m_dwCreateTime = stepOut.create_time;

	if (stepOut.expired)
	{
		m_bVisible = 0;
		g_pObjectManager->DeleteObject(static_cast<TreeNode*>(this));

		return 1;
	}

	m_nCycleIndex = stepOut.cycle_index;
	m_fProgress = stepOut.progress;
	m_dwA = stepOut.rgba[0];
	m_dwR = stepOut.rgba[1];
	m_dwG = stepOut.rgba[2];
	m_dwB = stepOut.rgba[3];
	for (int i = 0; i < 4; ++i)
		m_vertex[i].diffuse = stepOut.diffuse;

	m_vecPosition = TMVector3{ stepOut.pos[0], stepOut.pos[1], stepOut.pos[2] };
	m_fRotAxisAngle = stepOut.rot_axis_angle;
	m_nAnimationType = stepOut.animation_type;

	if (m_nParticleType == 9 && m_pLightMap)
		m_pLightMap->SetPosition(TMVector2{ m_vecPosition.x, m_vecPosition.z });

	if (IsVisible() == 1)
	{
		D3DXMATRIX matTrans{};
		D3DXMATRIX matScale{};
		D3DXMatrixIdentity(&m_matEffect);
		D3DXMatrixScaling(&matScale, stepOut.effective_scale[0], stepOut.effective_scale[1], stepOut.effective_scale[2]);
		D3DXMatrixTranslation(&matTrans, m_vecPosition.x, stepOut.translated_y, m_vecPosition.z);

		if (m_bLookCam == 1)
		{
			if (!stepIn.animation_type)
			{
				float fAngle = -g_pObjectManager->m_pCamera->m_fVerticalAngle;
				float fHAngle = g_pObjectManager->m_pCamera->m_fHorizonAngle;
				D3DXMatrixRotationX(&m_matEffect, fAngle);
				D3DXMatrixRotationYawPitchRoll(&m_matEffect, (1.5707964f - fHAngle), fAngle, m_fAxisAngle);
			}
		}
		else
		{
			D3DXMatrixRotationY(&m_matEffect, m_fAxisAngle);

			if (m_nParticleType == 14 || m_nParticleType == 15)
			{
				D3DXMATRIX matAxisRot{};
				D3DXMatrixRotationAxis(&matAxisRot, (D3DXVECTOR3*)&m_vecRotAxis, m_fRotAxisAngle);
				D3DXMatrixMultiply(&m_matEffect, &m_matEffect, &matAxisRot);
			}
		}

		D3DXMatrixMultiply(&m_matEffect, &m_matEffect, &matScale);
		D3DXMatrixMultiply(&m_matEffect, &m_matEffect, &matTrans);
	}

	return 1;
}

void TMEffectBillBoard::SetLifeTime(unsigned int dwLifeTime)
{
	m_dwLifeTime = dwLifeTime;
}

void TMEffectBillBoard::SetLightMap(unsigned int dwColor, int nSize)
{
	if (m_pLightMap)
	{
		delete m_pLightMap;

		m_pLightMap = nullptr;
	}

	m_pLightMap = new TMShade(nSize, 7, 1.0f);

	if (m_pLightMap)
	{
		m_pLightMap->SetColor(dwColor);
		m_pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;

		g_pCurrentScene->m_pEffectContainer->AddChild(static_cast<TreeNode*>(m_pLightMap));
	}
}
