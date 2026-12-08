#include "core/pch.h"
#include "skills/TMSkillMagicShield.h"
#include "scene/TMObject.h"
#include "entities/TMHuman.h"
#include "core/TMGlobal.h"
#include "render/TMMesh.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillMagicShield::TMSkillMagicShield(TMObject* pParent, int nType)
	:TMEffect()
{
	m_bView = 0;
	m_dwVisibleTime = 1000;
	m_fAngle = 0.0f;
	m_fProgress = 0.0f;
	m_fCancelScale = 1.0f;
	m_pOwner = pParent;

	float spawnPos[3]{};
	tmclient_vfx13_resolve_magic_shield_spawn_pos(
		(m_pOwner != nullptr) ? 1 : 0,
		(m_pOwner != nullptr) ? m_pOwner->m_vecPosition.x : 0.0f,
		(m_pOwner != nullptr) ? m_pOwner->m_vecPosition.y : 0.0f,
		(m_pOwner != nullptr) ? m_pOwner->m_fHeight : 0.0f,
		spawnPos);
	m_vecPosition = TMVector3{ spawnPos[0], spawnPos[1], spawnPos[2] };

	m_nType = nType;
	m_fVectorH = 0.0f;
	SetColor(0xFFFFFFFF);
	m_dwStartTime = g_pTimerManager->GetServerTime();
}

TMSkillMagicShield::~TMSkillMagicShield()
{
}

int TMSkillMagicShield::Render()
{
	if (g_bHideEffect == 1)
		return 1;

	if (m_fProgress < 0.050000001)
		return 1;

	if (!m_bView)
		return 1;

	if (!m_bVisible)
		return 1;

	if (m_nType == 4)
	{
		auto pMesh1 = g_pMeshManager->GetCommonMesh(501, 1, 180000u);
		auto pMesh2 = g_pMeshManager->GetCommonMesh(502, 1, 180000u);

		if (!pMesh1 || !pMesh2)
			return 0;

		pMesh2->m_nTextureIndex[0] = 202;
		pMesh1->m_nTextureIndex[0] = 202;

		g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
		g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);

		float fScale = m_fCancelScale;

		auto pOwner = static_cast<TMHuman*>(m_pOwner);
		if (m_pOwner && m_pOwner->m_dwObjType == 3 && pOwner->m_cMount == 1)
			fScale = 1.0f;

		pMesh1->m_fScaleH = 1.3f * fScale;
		pMesh2->m_fScaleH = 1.3f * fScale;

		pMesh1->Render(
			m_vecPosition.x - 0.5f,
			(m_fVectorH + 0.60000002f) * fScale + m_vecPosition.y,
			m_vecPosition.z,
			D3DXToRadian(-30),
			D3DXToRadian(-30),
			D3DXToRadian(180) - m_fAngle,
			0,
			0);

		pMesh2->Render(
			m_vecPosition.x,
			(m_fVectorH + 0.60000002f) * fScale + m_vecPosition.y,
			m_vecPosition.z,
			D3DXToRadian(-30),
			D3DXToRadian(-30),
			D3DXToRadian(180) - m_fAngle,
			0,
			0);

		g_pDevice->SetRenderState(D3DRS_FOGENABLE, g_pDevice->m_bFog);
		g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
	}
	else
	{
		auto pMesh1 = g_pMeshManager->GetCommonMesh(704, 1, 180000u);
		auto pMesh2 = g_pMeshManager->GetCommonMesh(705, 1, 180000u);

		if (!pMesh1 || !pMesh2)
			return 0;

		if (m_nType)
		{
			if (m_nType == 1)
			{
				pMesh2->m_nTextureIndex[0] = 45;
				pMesh1->m_nTextureIndex[0] = 45;
			}
			else if (m_nType == 2)
			{
				pMesh2->m_nTextureIndex[0] = 99;
				pMesh1->m_nTextureIndex[0] = 99;
			}
			else if (m_nType == 3)
			{
				pMesh2->m_nTextureIndex[0] = 99;
				pMesh1->m_nTextureIndex[0] = 99;
			}
		}
		else
		{
			pMesh2->m_nTextureIndex[0] = 57;
			pMesh1->m_nTextureIndex[0] = 57;
		}

		g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
		g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);

		float fScale = 1.0f;

		auto pOwner = static_cast<TMHuman*>(m_pOwner);
		if (m_pOwner && m_pOwner->m_dwObjType == 3 && pOwner->m_cMount == 1)
			fScale = 1.5f;

		pMesh1->m_fScaleH = 1.0f * fScale;
		pMesh2->m_fScaleH = 1.0f * fScale;

		pMesh1->Render(
			m_vecPosition.x,
			(float)(m_fVectorH * fScale) + m_vecPosition.y,
			m_vecPosition.z,
			-m_fAngle,
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh2->Render(
			m_vecPosition.x,
			m_fVectorH * fScale + m_vecPosition.y,
			m_vecPosition.z,
			-m_fAngle,
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh1->m_fScaleH = 1.5f * fScale;
		pMesh2->m_fScaleH = 1.5f * fScale;

		pMesh1->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.1f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle + D3DXToRadian(45),
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh2->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.1f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle + D3DXToRadian(45),
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh1->m_fScaleH = 2.0f * fScale;
		pMesh2->m_fScaleH = 2.0f* fScale;

		pMesh1->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.2f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle + D3DXToRadian(90),
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh2->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.2f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle + D3DXToRadian(90),
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh1->m_fScaleH = 2.0f * fScale;
		pMesh2->m_fScaleH = 2.0f * fScale;

		pMesh1->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.1f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle - D3DXToRadian(45),
			0,
			D3DXToRadian(90),
			0,
			0);
		pMesh2->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.1f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle - D3DXToRadian(45),
			0,
			D3DXToRadian(90),
			0,
			0);

		pMesh1->m_fScaleH = 1.5f * fScale;
		pMesh2->m_fScaleH = 1.5f * fScale;

		pMesh1->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.2f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle - D3DXToRadian(90),
			0,
			D3DXToRadian(90),
			0,
			0);
		pMesh2->Render(
			m_vecPosition.x,
			(m_vecPosition.y - 0.2f) + (m_fVectorH * fScale),
			m_vecPosition.z,
			-m_fAngle - D3DXToRadian(90),
			0,
			D3DXToRadian(90),
			0,
			0);

		g_pDevice->SetRenderState(D3DRS_FOGENABLE, g_pDevice->m_bFog);
		g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
	}

	return 1;
}

int TMSkillMagicShield::IsVisible()
{
	auto pMesh = g_pMeshManager->GetCommonMesh(704, 1, 180000u);

	if (pMesh)
		m_fRadius = pMesh->m_fRadius;
	else
		m_fRadius = 1.0f;

	return TMEffect::IsVisible();
}

void TMSkillMagicShield::SetColor(unsigned int dwColor)
{
	m_dwA = (dwColor & 0xFF000000) >> 24;
	m_dwR = ((unsigned int)0xFF0000 & dwColor) >> 16;
	m_dwG = (dwColor & 0xFF00) >> 8;
	m_dwB = (unsigned char)dwColor;
}

int TMSkillMagicShield::FrameMove(unsigned int dwServerTime)
{
	if (!m_bView)
		return 1;

	if (!IsVisible())
		return 0;

	dwServerTime = g_pTimerManager->GetServerTime();

	TmVfx13MagicShieldInput msIn{};
	msIn.server_time = dwServerTime;
	msIn.start_time = m_dwStartTime;
	msIn.visible_time = m_dwVisibleTime;
	msIn.n_type = m_nType;
	msIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
	msIn.cur_pos[0] = m_vecPosition.x;
	msIn.cur_pos[1] = m_vecPosition.y;
	msIn.cur_pos[2] = m_vecPosition.z;
	if (m_pOwner != nullptr)
	{
		if (m_pOwner->m_dwObjType == 3 && static_cast<TMHuman*>(m_pOwner)->m_cMount == 1)
		{
			const auto* pHuman = static_cast<TMHuman*>(m_pOwner);
			msIn.owner_pos[0] = pHuman->m_vecSkinPos.x;
			msIn.owner_pos[1] = pHuman->m_vecSkinPos.y;
			msIn.owner_pos[2] = pHuman->m_vecSkinPos.z;
		}
		else
		{
			msIn.owner_pos[0] = m_pOwner->m_vecPosition.x;
			msIn.owner_pos[1] = m_pOwner->m_fHeight;
			msIn.owner_pos[2] = m_pOwner->m_vecPosition.y;
		}
	}
	msIn.rgba[0] = m_dwA;
	msIn.rgba[1] = m_dwR;
	msIn.rgba[2] = m_dwG;
	msIn.rgba[3] = m_dwB;

	TmVfx13MagicShieldOutput msOut{};
	tmclient_vfx13_step_magic_shield(&msIn, &msOut);
	m_fProgress = msOut.progress;

	if (msOut.hide_now != 0)
	{
		m_bView = 0;
		m_bVisible = 0;
		return 1;
	}

	m_vecPosition = TMVector3{ msOut.pos[0], msOut.pos[1], msOut.pos[2] };
	IsVisible();

	const int meshIds[2]{ msOut.mesh_idx1, msOut.mesh_idx2 };
	for (int i = 0; i < 2; ++i)
	{
		auto pMesh = g_pMeshManager->GetCommonMesh(meshIds[i], 1, 180000u);
		if (!pMesh || !pMesh->m_pVB)
			return 0;

		D3DVERTEXBUFFER_DESC vDesc{};
		RDLVERTEX* pVertex = nullptr;
		pMesh->m_pVB->GetDesc(&vDesc);
		if (SUCCEEDED(pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0)) && pVertex != nullptr)
		{
			const size_t nCount = vDesc.Size / sizeof(RDLVERTEX);
			for (size_t v = 0; v < nCount; ++v)
				pVertex[v].diffuse = msOut.diffuse;
			pMesh->m_pVB->Unlock();
		}
	}

	m_fAngle = msOut.angle;
	return 1;
}

void TMSkillMagicShield::StartVisible(unsigned int dwServerTime)
{
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_bView = 1;
}
