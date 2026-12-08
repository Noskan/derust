#include "core/pch.h"
#include "effects/TMEffectBillBoard3.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectBillBoard3::TMEffectBillBoard3(TMVector3 vecStart, TMVector3 vecEnd, int nTextureIndex, unsigned int dwColor, unsigned int dwLifeTime, float fScaleH, float fScaleV) :
	m_vecStartPos{},
	m_vecEndPos{}
{
	m_fScaleH = fScaleH;
	m_fScaleV = fScaleV;
	m_nTextureIndex = nTextureIndex;
	m_dwLifeTime = dwLifeTime;
	m_nFade = 0;

	m_vertex1[0].position = TMVector3{ vecStart.x, vecStart.y - m_fScaleV, vecStart.z };
	m_vertex1[1].position = TMVector3{ vecEnd.x, vecEnd.y - m_fScaleV, vecEnd.z };
	m_vertex1[2].position = TMVector3{ vecEnd.x, vecEnd.y + m_fScaleV, vecEnd.z };
	m_vertex1[3].position = TMVector3{ vecStart.x, vecStart.y + m_fScaleV, vecStart.z };

	m_vertex1[0].tu = 0.02f;
	m_vertex1[0].tv = 0.98000002f;
	m_vertex1[1].tu = 0.98000002f;
	m_vertex1[1].tv = 0.98000002f;
	m_vertex1[2].tu = 0.98000002f;
	m_vertex1[2].tv = 0.02f;
	m_vertex1[3].tu = 0.02f;
	m_vertex1[3].tv = 0.02f;

	m_vertex2[0].position = TMVector3{ vecStart.x - m_fScaleV, vecStart.y, vecStart.z };
	m_vertex2[1].position = TMVector3{ vecEnd.x - m_fScaleV, vecEnd.y, vecEnd.z };
	m_vertex2[2].position = TMVector3{ vecEnd.x + m_fScaleV, vecEnd.y, vecEnd.z };
	m_vertex2[3].position = TMVector3{ vecStart.x + m_fScaleV, vecStart.y, vecStart.z };

	m_vertex2[0].tu = 0.02f;
	m_vertex2[0].tv = 0.98000002f;
	m_vertex2[1].tu = 0.98000002f;
	m_vertex2[1].tv = 0.98000002f;
	m_vertex2[2].tu = 0.98000002f;
	m_vertex2[2].tv = 0.02f;
	m_vertex2[3].tu = 0.02f;
	m_vertex2[3].tv = 0.02f;
	SetColor(dwColor);
	m_dwShortTime = 0;
	m_dwCreateTime = g_pTimerManager->GetServerTime();
}

TMEffectBillBoard3::~TMEffectBillBoard3()
{
}

int TMEffectBillBoard3::Render()
{
	if (g_bHideEffect == 1)
		return 1;

	if (!m_bVisible)
		return 0;

	if (!strlen(g_pTextureManager->m_stEffectTextureList[m_nTextureIndex].szFileName))
		return 0;

	D3DXMatrixIdentity(&m_matEffect);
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

	g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
	g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
	g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
	g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
	g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
	g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
	g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
	g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
	g_pDevice->m_pd3dDevice->SetFVF(322u);
	
	g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_nTextureIndex, 5000));
	g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vertex1, 24u);
	g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vertex2, 24u);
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

	return 1;
}

void TMEffectBillBoard3::SetColor(unsigned int dwColor)
{
	for (int i = 0; i < 4; ++i)
	{
		m_vertex1[i].diffuse = dwColor;
		m_vertex2[i].diffuse = dwColor;
	}
	m_dwA = (dwColor & 0xFF000000) >> 24;
	m_dwR = (dwColor & 0xFF0000) >> 16;
	m_dwG = (dwColor & 0xFF00) >> 8;
	m_dwB = static_cast<unsigned char>(dwColor);
}

int TMEffectBillBoard3::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();
	m_vecPosition = m_vertex1[0].position;
	IsVisible();

	TmVfx13Billboard3Input bbIn{};
	bbIn.server_time = dwServerTime;
	bbIn.create_time = m_dwCreateTime;
	bbIn.life_time = m_dwLifeTime;
	bbIn.short_time = m_dwShortTime;
	bbIn.fade_mode = m_nFade;
	bbIn.scale_v = m_fScaleV;
	bbIn.cur_diffuse = m_vertex1[0].diffuse;
	bbIn.v0_pos[0] = m_vecPosition.x;
	bbIn.v0_pos[1] = m_vecPosition.y;
	bbIn.v0_pos[2] = m_vecPosition.z;
	bbIn.v1_pos[0] = m_vertex1[1].position.x;
	bbIn.v1_pos[1] = m_vertex1[1].position.y;
	bbIn.v1_pos[2] = m_vertex1[1].position.z;
	bbIn.rgba[0] = m_dwA;
	bbIn.rgba[1] = m_dwR;
	bbIn.rgba[2] = m_dwG;
	bbIn.rgba[3] = m_dwB;

	TmVfx13Billboard3Output bbOut{};
	tmclient_vfx13_step_billboard3(&bbIn, &bbOut);

	if (bbOut.expired != 0)
	{
		m_bVisible = 0;
		g_pObjectManager->DeleteObject(this);
	}

	if (bbOut.update_diffuse != 0)
	{
		for (int i = 0; i < 4; ++i)
		{
			m_vertex1[i].diffuse = bbOut.diffuse;
			m_vertex2[i].diffuse = bbOut.diffuse;
		}
	}

	if (bbOut.update_positions != 0)
	{
		SetPosition(
			TMVector3{ bbOut.new_start[0], bbOut.new_start[1], bbOut.new_start[2] },
			TMVector3{ bbOut.new_end[0], bbOut.new_end[1], bbOut.new_end[2] });
	}
	return 1;
}

void TMEffectBillBoard3::SetPosition(TMVector3 vecStart, TMVector3 vecEnd)
{
	m_vertex1[0].position = TMVector3{ vecStart.x, vecStart.y - m_fScaleV, vecStart.z };
	m_vertex1[1].position = TMVector3{ vecEnd.x, vecEnd.y - m_fScaleV, vecEnd.z };
	m_vertex1[2].position = TMVector3{ vecEnd.x, vecEnd.y + m_fScaleV, vecEnd.z };
	m_vertex1[3].position = TMVector3{ vecStart.x, vecStart.y + m_fScaleV, vecStart.z };
	m_vertex2[0].position = TMVector3{ vecStart.x - m_fScaleV, vecStart.y, vecStart.z };
	m_vertex2[1].position = TMVector3{ vecEnd.x - m_fScaleV, vecEnd.y, vecEnd.z };
	m_vertex2[2].position = TMVector3{ vecEnd.x + m_fScaleV, vecEnd.y, vecEnd.z };
	m_vertex2[3].position = TMVector3{ vecStart.x + m_fScaleV, vecStart.y, vecStart.z };
}

void TMEffectBillBoard3::SetShort(unsigned int dwTime)
{
	m_dwShortTime = dwTime;
}
