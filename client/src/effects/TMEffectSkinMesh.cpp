#include "core/pch.h"
#include "effects/TMEffectSkinMesh.h"
#include "render/DXUtil.h"
#include "entities/TMHuman.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard.h"
#include "skills/TMSkillFire.h"
#include "skills/TMSkillPoison.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectSkinMesh::TMEffectSkinMesh(int nSkinMeshType, TMVector3 vecStart, TMVector3 vecTarget, int nLevel, TMObject* pOwner)
	: TMObject()
{
	m_dwObjType = 331;
	m_pSkinMesh = 0;
	m_pSkinMesh2 = 0;
	m_nSkinMeshType = nSkinMeshType;
	m_nSkinMeshType2 = -1;
	m_fScale2 = 1.0f;
	m_dwStartTime = 0;
	m_dwLifeTime = 0;
	m_nMotionType = 0;
	m_fAngle = 0.0;
	m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
	m_StartColor.r = 1.0f;
	m_StartColor.g = 1.0f;
	m_StartColor.b = 1.0f;
	m_EndColor.r = 1.0f;
	m_EndColor.g = 1.0f;
	m_EndColor.b = 1.0f;
	m_color.r = 1.0f;
	m_color.g = 1.0f;
	m_color.b = 1.0f;
	m_nFade = 0;
	m_nLevel = nLevel;
	m_pOwner = pOwner;

	m_vecStartPos = vecStart;
	m_vecTargetPos = vecTarget;

	m_dwLastSpeedUp = 0;
	const float startArr[3]{ vecStart.x, vecStart.y, vecStart.z };
	const float targetArr[3]{ vecTarget.x, vecTarget.y, vecTarget.z };
	m_dwLifeTime = tmclient_vfx13_calc_distance_lifetime(startArr, targetArr, 200u, 5000u);

	m_stLookInfo = {};
	m_stSancInfo = {};
	m_stLookInfo2 = {};
	m_bMirror = 0;
}

TMEffectSkinMesh::~TMEffectSkinMesh()
{
	SAFE_DELETE(m_pSkinMesh2);

	if (!m_nLevel && m_nMotionType == 2)
	{
		TMSkillFire* pFire = new TMSkillFire(m_vecTargetPos, 0, nullptr, 0xFFFFFFFF, 0x22331100);

		if (pFire)
			g_pCurrentScene->m_pEffectContainer->AddChild(pFire);
	}
	else
	{
		TMEffectSkinMesh* pEffect = nullptr;
		if (m_nLevel == 1)
			pEffect = new TMEffectSkinMesh(20, m_vecTargetPos, {}, 0, m_pOwner);

		if (pEffect)
		{
			pEffect->m_stLookInfo = m_stLookInfo;
			pEffect->InitObject(0);
			pEffect->m_dwLifeTime = 3000;
			pEffect->m_pSkinMesh->m_vScale.x = 0.2f;
			pEffect->m_pSkinMesh->m_vScale.y = 0.2f;
			pEffect->m_pSkinMesh->m_vScale.z = 0.2f;
			pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
			pEffect->m_StartColor.r = 1.0f;
			pEffect->m_StartColor.g = 1.0f;
			pEffect->m_StartColor.b = 1.0f;
			pEffect->m_nFade = 0;
			pEffect->m_fStartAngle = m_fAngle;
			pEffect->m_nMotionType = 3;

			g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
		}
	}
}

int TMEffectSkinMesh::InitObject(int bExpand)
{
	if (m_nSkinMeshType2 >= 0)
	{
		if (!m_pSkinMesh)
		{
			m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);

			if (m_pSkinMesh)
			{
				m_pSkinMesh->RestoreDeviceObjects();

				// this is not a TMHuman object. We cannot use static_cast.
				// Maybe this is wrong or some class was decompiled with the wrong inheritance
				// This will crash...
				m_pSkinMesh->m_pOwner = (TMHuman*)this;
				m_pSkinMesh->m_dwFPS = 80;
				m_pSkinMesh->m_bBaseMat = 0;
			}
		}

		if (m_nMotionType == 10 && m_pSkinMesh)
		{
			m_pSkinMesh->m_dwStartTime = 0;
			m_pSkinMesh->m_dwStartOffset = g_pTimerManager->GetServerTime();
		}

		if (!m_pSkinMesh2)
		{
			m_pSkinMesh2 = new TMSkinMesh(&m_stLookInfo2, &m_stSancInfo, m_nSkinMeshType2, bExpand, nullptr, 0, 0, 0);

			if (m_pSkinMesh2)
			{
				m_pSkinMesh2->RestoreDeviceObjects();
				m_pSkinMesh2->m_dwFPS = 80;
				m_pSkinMesh2->SetVecMantua(
					tmclient_vfx13_resolve_skin_mantua(m_nSkinMeshType, m_stLookInfo2.Mesh0),
					m_nSkinMeshType);
			}
		}

		return 1;
	}

	if (!m_pSkinMesh)
	{
		m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, bExpand, nullptr, 0, 0, 0);

		if (m_pSkinMesh)
		{
			m_pSkinMesh->RestoreDeviceObjects();
			m_pSkinMesh->m_vScale.x = m_fScale;
			m_pSkinMesh->m_vScale.y = m_fScale;
			m_pSkinMesh->m_vScale.z = m_fScale;
			m_pSkinMesh->m_dwFPS = 80;
		}
	}

	if (m_nMotionType == 10 && m_pSkinMesh)
	{
		m_pSkinMesh->m_dwStartTime = 0;
		m_pSkinMesh->m_dwStartOffset = g_pTimerManager->GetServerTime();
	}

	return 1;
}

int TMEffectSkinMesh::Render()
{
	if (g_bHideEffect == 1 && m_nLevel != 3 && m_nLevel != 4 && m_nLevel != 5 && m_nLevel != 6)
		return 1;

	if (m_pSkinMesh && IsVisible() == 1)
	{
		m_pSkinMesh->m_materials.Diffuse.r = m_color.r;
		m_pSkinMesh->m_materials.Diffuse.g = m_color.g;
		m_pSkinMesh->m_materials.Diffuse.b = m_color.b;
		m_pSkinMesh->m_materials.Diffuse.a = m_color.a;

		m_pSkinMesh->m_materials.Specular.r = 1.0f;
		m_pSkinMesh->m_materials.Specular.g = 1.0f;
		m_pSkinMesh->m_materials.Specular.b = 1.0f;

		g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);

		if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
		{
			g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
			g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);

			m_pSkinMesh->m_materials.Emissive.r = 0.3f;
			m_pSkinMesh->m_materials.Emissive.g = 0.3f;
			m_pSkinMesh->m_materials.Emissive.b = 0.3f;
		}
		else if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_NONEBRIGHT)
		{
			g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
			g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);

			m_pSkinMesh->m_materials.Emissive.r = 0.69f * m_pSkinMesh->m_materials.Diffuse.r;
			m_pSkinMesh->m_materials.Emissive.g = 0.69f * m_pSkinMesh->m_materials.Diffuse.g;
			m_pSkinMesh->m_materials.Emissive.b = 0.69f * m_pSkinMesh->m_materials.Diffuse.b;
		}
		else
		{
			if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_DEFAULT)
			{
				g_pDevice->SetRenderState(D3DRS_FOGENABLE, 1u);
				g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
				g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
				g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
			}
			else
			{
				g_pDevice->SetRenderState(D3DRS_DESTBLEND, 9u);
				g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
			}

			m_pSkinMesh->m_materials.Emissive.r = 0.0f;
			m_pSkinMesh->m_materials.Emissive.g = 0.0f;
			m_pSkinMesh->m_materials.Emissive.b = 0.0f;
		}

		if (m_pSkinMesh2)
			m_pSkinMesh2->m_materials = m_pSkinMesh->m_materials;

		m_pSkinMesh->Render(0.0f, 1.0f, 0.0f);
		if (m_pSkinMesh2)
		{
			TMVector3 vecPosScale{ -0.37f * m_fScale2, 1.0f / m_fScale2, 0.2f * m_fScale2 };
			m_pSkinMesh2->m_BaseMatrix = m_pSkinMesh->m_OutMatrix;
			m_pSkinMesh2->Render(vecPosScale.x, vecPosScale.y, vecPosScale.z);
		}

		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
	}

	return 1;
}

int TMEffectSkinMesh::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();

	TmVfx13SkinMeshInput smIn{};
	smIn.server_time = dwServerTime;
	smIn.start_time = m_dwStartTime;
	smIn.life_time = m_dwLifeTime;
	smIn.motion_type = m_nMotionType;
	smIn.fade_mode = m_nFade;
	smIn.level = m_nLevel;
	smIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
	smIn.cur_pos_2d[0] = m_vecPosition.x;
	smIn.cur_pos_2d[1] = m_vecPosition.y;
	smIn.cur_height = m_fHeight;
	smIn.cur_angle = m_fAngle;
	smIn.start_angle = m_fStartAngle;
	smIn.start_pos[0] = m_vecStartPos.x;
	smIn.start_pos[1] = m_vecStartPos.y;
	smIn.start_pos[2] = m_vecStartPos.z;
	smIn.target_pos[0] = m_vecTargetPos.x;
	smIn.target_pos[1] = m_vecTargetPos.y;
	smIn.target_pos[2] = m_vecTargetPos.z;
	smIn.start_rgb[0] = m_StartColor.r;
	smIn.start_rgb[1] = m_StartColor.g;
	smIn.start_rgb[2] = m_StartColor.b;
	smIn.end_rgb[0] = m_EndColor.r;
	smIn.end_rgb[1] = m_EndColor.g;
	smIn.end_rgb[2] = m_EndColor.b;
	smIn.cur_rgb[0] = m_color.r;
	smIn.cur_rgb[1] = m_color.g;
	smIn.cur_rgb[2] = m_color.b;
	smIn.cur_skin_scale = (m_pSkinMesh != nullptr) ? m_pSkinMesh->m_vScale.x : m_fScale;
	if (m_pOwner != nullptr)
	{
		smIn.owner_xy[0] = m_pOwner->m_vecPosition.x;
		smIn.owner_xy[1] = m_pOwner->m_vecPosition.y;
		smIn.owner_height = m_pOwner->m_fHeight;
		smIn.owner_angle = m_pOwner->m_fAngle;
		smIn.owner_scale = m_pOwner->m_fScale;
		smIn.owner_temp1[0] = m_pOwner->m_vecTempPos[1].x;
		smIn.owner_temp1[1] = m_pOwner->m_vecTempPos[1].y;
		smIn.owner_temp1[2] = m_pOwner->m_vecTempPos[1].z;
		smIn.owner_temp2[0] = m_pOwner->m_vecTempPos[2].x;
		smIn.owner_temp2[1] = m_pOwner->m_vecTempPos[2].y;
		smIn.owner_temp2[2] = m_pOwner->m_vecTempPos[2].z;
	}

	TmVfx13SkinMeshOutput smOut{};
	tmclient_vfx13_step_skin_mesh(&smIn, &smOut);
	m_dwStartTime = smOut.start_time;

	if (smOut.waiting_delay != 0)
		return 1;
	if (smOut.expired != 0)
	{
		g_pObjectManager->DeleteObject(this);
		return 1;
	}

	m_vecPosition = TMVector2{ smOut.pos_2d[0], smOut.pos_2d[1] };
	m_fHeight = smOut.height;
	m_fAngle = smOut.angle;
	m_vecTargetPos = TMVector3{ smOut.target_pos[0], smOut.target_pos[1], smOut.target_pos[2] };
	m_color.r = smOut.color_rgb[0];
	m_color.g = smOut.color_rgb[1];
	m_color.b = smOut.color_rgb[2];

	if (m_pSkinMesh != nullptr)
	{
		if (smOut.update_skin_scale != 0)
		{
			m_pSkinMesh->m_vScale.x = smOut.skin_scale;
			m_pSkinMesh->m_vScale.y = smOut.skin_scale;
			m_pSkinMesh->m_vScale.z = smOut.skin_scale;
		}
		if (smOut.skin_fps != 0)
			m_pSkinMesh->m_dwFPS = smOut.skin_fps;
		if (smOut.ani_slot >= 0)
			m_pSkinMesh->SetAnimation(g_MobAniTable[m_nSkinMeshType].dwAniTable[smOut.ani_slot]);
	}

	if (smOut.spawn_poison != 0)
	{
		auto pPoison = new TMSkillPoison({ m_vecPosition.x, m_fHeight, m_vecPosition.y }, smOut.poison_color, 2, 1, 0);
		if (pPoison)
			g_pCurrentScene->m_pEffectContainer->AddChild(pPoison);
	}

	const float fProgress = (m_dwLifeTime != 0)
		? (static_cast<float>(dwServerTime - m_dwStartTime) / static_cast<float>(m_dwLifeTime))
		: 1.0f;

	if (fProgress >= 0.01f && !g_bHideEffect)
	{
		if ((m_nMotionType == 5 || m_nMotionType == 7) && m_pOwner != nullptr)
		{
			const int nRand = rand() % 5;
			if (m_nMotionType == 5)
			{
				const float fSize = (m_nLevel == 4 || m_nLevel == 5 || m_nLevel == 6) ? 2.0f : 1.0f;
				TMEffectBillBoard* mpBill = nullptr;
				if (m_nLevel == 5)
					mpBill = new TMEffectBillBoard(2, 2500u, 0.029999999f * fSize, 0.029999999f * fSize, 0.029999999f * fSize, 0.0f, 1, 80);
				else if (m_nLevel == 6)
					mpBill = new TMEffectBillBoard(200, 1500u, 0.02f * fSize, 0.02f * fSize, 0.02f * fSize, 0.0f, 1, 80);
				else
				{
					mpBill = new TMEffectBillBoard(0, 1500,
						(static_cast<float>(nRand) * 0.00999998f) + (0.00999998f * fSize),
						(static_cast<float>(nRand) * 0.1f) + (0.00999998f * fSize),
						(static_cast<float>(nRand) * 0.00999998f) + (0.00999998f * fSize),
						0.000099999997f,
						1,
						80);
				}

				if (mpBill)
				{
					mpBill->m_vecPosition = { (static_cast<float>(rand() % 10 - 5) * 0.02f) + m_vecPosition.x, m_fHeight, (static_cast<float>(rand() % 10 - 5) * 0.02f) + m_vecPosition.y };
					mpBill->m_vecStartPos = mpBill->m_vecPosition;
					mpBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
					mpBill->m_bStickGround = 0;
					mpBill->m_nParticleType = 1;
					mpBill->m_fParticleV = (m_nLevel == 5) ? -1.5f : -0.5f;

					if (m_nLevel == 3)
						mpBill->SetColor(0xFFFFAAFF);
					else if (m_nLevel == 4)
						mpBill->SetColor(0xFFAAFFEE);
					else if (m_nLevel == 5)
						mpBill->SetColor(0xFFEEEEFF);

					g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
				}
			}
			else
			{
				auto pEffect = new TMEffectBillBoard(0, 1500u, static_cast<float>(nRand) * 0.00999998f + 0.02f, 0.00999998f * 0.1f + 0.2f, static_cast<float>(nRand) * 0.00999998f + 0.02f, 0.000099999997f, 1, 80);
				if (pEffect)
				{
					pEffect->m_vecPosition = { static_cast<float>(rand() % 10 - 5) * 0.02f + m_vecPosition.x, m_fHeight, static_cast<float>(rand() % 10 - 5) * 0.02f + m_vecPosition.y };
					pEffect->m_vecStartPos = pEffect->m_vecPosition;
					pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
					pEffect->m_bStickGround = 0;
					pEffect->m_nParticleType = 1;
					pEffect->m_fParticleV = 0.5f;

					if (m_nLevel == 3)
						pEffect->SetColor(0xFFFF0000);

					g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
				}
			}
		}
		else if (m_nMotionType == 6)
		{
			const int randScale = rand() % 5;
			auto pEffect = new TMEffectBillBoard(0, 1500u, static_cast<float>(randScale) * 0.05f + 0.02f, static_cast<float>(randScale) * 0.1f + 0.02f, static_cast<float>(randScale) * 0.05f + 0.02f);

			if (pEffect)
			{
				pEffect->m_vecPosition = { static_cast<float>(rand() % 10 - 5) * 0.02f + m_vecPosition.x, m_fHeight, static_cast<float>(rand() % 10 - 5) * 0.02f + m_vecPosition.y };
				pEffect->m_vecStartPos = pEffect->m_vecPosition;
				pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
				pEffect->m_bStickGround = 0;
				pEffect->m_nParticleType = 1;
				pEffect->m_fParticleV = 1.0f;
				pEffect->SetColor(0xFFAA8877);

				g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
			}
		}
	}

	SetPosition(m_vecPosition.x, m_fHeight, m_vecPosition.y);
	SetAngle(0, m_fAngle, 0);

	if (m_pSkinMesh && IsVisible() == 1)
	{
		m_pSkinMesh->FrameMove(dwServerTime);

		if (m_pSkinMesh2)
			m_pSkinMesh2->FrameMove(dwServerTime);
	}

	return 1;
}

void TMEffectSkinMesh::RestoreDeviceObjects()
{
	if (!m_pSkinMesh)
	{
		m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);

		if (m_pSkinMesh)
			m_pSkinMesh->RestoreDeviceObjects();
	}

	if (m_nSkinMeshType2 > 0 && !m_pSkinMesh2)
		m_pSkinMesh2 = new TMSkinMesh(&m_stLookInfo2, &m_stSancInfo, m_nSkinMeshType2, 0, nullptr, 0, 0, 0);

	if (m_pSkinMesh2)
		m_pSkinMesh2->RestoreDeviceObjects();
}

void TMEffectSkinMesh::InvalidateDeviceObjects()
{
	if (m_pSkinMesh)
		m_pSkinMesh->InvalidateDeviceObjects();

	if (m_pSkinMesh2)
		m_pSkinMesh2->InvalidateDeviceObjects();
}

void TMEffectSkinMesh::InitPosition(float fX, float fY, float fZ)
{
	m_vecStartPos.x = fX;
	m_vecStartPos.z = fZ;
	m_vecStartPos.y = fY;

	TMObject::InitPosition(fX, fY, fZ);
}