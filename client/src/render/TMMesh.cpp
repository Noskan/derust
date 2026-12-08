#include "core/pch.h"
#include "scene/TreeNode.h"
#include "render/TMMesh.h"
#include "render/tmclient_assets_ffi.h"
#include "core/TMGlobal.h"
#include "scene/TMObject.h"
#include "core/TMLog.h"
#include <vector>

TMMesh::TMMesh()
{
	m_pVB = 0;
	m_pIB = 0;
	m_bDummy = 0;
	m_bFirst = 1;
	m_sizeVertex = 0;
	m_dwFVF = 0;
	m_dwAttCount = 0;
	m_nMeshType = 0;
	m_dwLastUsedTime = 0;

	m_fScaleV = 1.0f;
	m_fScaleH = 1.0f;
	m_fRadius = 1.0f;

	m_fMaxX = 0.0f;
	m_fMinX = 0.0f;
	m_fMaxY = 0.0f;
	m_fMinY = 0.0f;
	m_fMaxZ = 0.0f;
	m_fMinZ = 0.0f;

	m_bEffect = 0;

	memset(m_AttRange, 0, sizeof(m_AttRange));
	memset(m_nTextureIndex, 0, sizeof(m_nTextureIndex));
}

TMMesh::~TMMesh()
{
	if (m_pVB != nullptr)
	{
		m_pVB->Release();
		m_pVB = nullptr;
	}

	if (m_pIB != nullptr)
	{
		m_pIB->Release();
		m_pIB = nullptr;
	}
}

int TMMesh::Render(char cMulti, int nTexOffset)
{
	if (!m_pVB || !m_pIB)
		return 1;

	if (g_pDevice->m_pd3dDevice->SetStreamSource(0, m_pVB, 0, m_sizeVertex) < 0)
		return 1;

	if (g_pDevice->m_pd3dDevice->SetIndices(m_pIB) < 0)
		return 1;

	if (g_pDevice->m_pd3dDevice->SetFVF(m_dwFVF) < 0)
		return 1;

	g_pDevice->SetRenderState(D3DRENDERSTATETYPE::D3DRS_FOGVERTEXMODE, 3);

	if (!cMulti || m_dwFVF != 530)
		return RenderDraw(nTexOffset);

	DWORD dwTime = g_pTimerManager->GetServerTime();
	D3DVERTEXBUFFER_DESC vbDesc{};
	if (FAILED(m_pVB->GetDesc(&vbDesc)) || vbDesc.Size < sizeof(RDVERTEX2))
		return 1;

	RDVERTEX2* pVertex = nullptr;
	if (FAILED(m_pVB->Lock(0, 0, (void**)&pVertex, 0)))
		return 1;

	const uint32_t vtxCap = static_cast<uint32_t>(vbDesc.Size / sizeof(RDVERTEX2));
	int32_t firstFlag = m_bFirst;
	tmclient_assets_step_msa_uv_scroll(
		reinterpret_cast<float*>(pVertex),
		vtxCap,
		m_dwFVF,
		reinterpret_cast<const TmMsaAttributeRange*>(m_AttRange),
		m_dwAttCount,
		static_cast<uint8_t>(cMulti),
		static_cast<uint32_t>(dwTime),
		&firstFlag);
	m_bFirst = firstFlag;

	if (FAILED(m_pVB->Unlock()))
		return 1;

	return RenderDraw(nTexOffset);
}

int TMMesh::Render(float fX, float fY, float fZ, float fAngle, float fAngle2, float fAngle3, char cMulti, int nTexOffset)
{
	D3DXMATRIX mat{};
	D3DXMATRIX matPosition{};
	D3DXMATRIX matScale{};

	SetTexture(nTexOffset + m_nTextureIndex[0]);

	D3DXMatrixScaling(&matScale, m_fScaleH, m_fScaleV, m_fScaleH);
	D3DXMatrixTranslation(&matPosition, fX, fY, fZ);
	D3DXMatrixRotationYawPitchRoll(&mat, fAngle, fAngle2 + -D3DXToRadian(90), fAngle3);
	D3DXMatrixMultiply(&mat, &g_pDevice->m_matWorld, &mat);
	D3DXMatrixMultiply(&mat, &mat, &matScale);
	D3DXMatrixMultiply(&mat, &mat, &matPosition);

	// In the original ER shows 256 value but this macro do the job according to arg
	g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLDMATRIX(0), &mat);

	Render(cMulti, nTexOffset);
	return 1;
}

int TMMesh::Render(float fX, float fY, float fZ, D3DXQUATERNION quat, char cMulti, int nTexOffset)
{
	D3DXMATRIX mat{};
	D3DXMATRIX matPosition{};
	D3DXMATRIX matScale{};
	D3DXMATRIX matQuat{};

	SetTexture(nTexOffset + m_nTextureIndex[0]);

	D3DXMatrixScaling(&matScale, m_fScaleH, m_fScaleV, m_fScaleH);
	D3DXMatrixTranslation(&matPosition, fX, fY, fZ);
	D3DXMatrixRotationQuaternion(&matQuat, &quat);
	D3DXMatrixMultiply(&mat, &matQuat, &g_pDevice->m_matWorld);
	D3DXMatrixMultiply(&mat, &mat, &matScale);
	D3DXMatrixMultiply(&mat, &mat, &matPosition);

	// In the original ER shows 256 value but this macro do the job according to arg
	g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLDMATRIX(0), &mat);

	Render(cMulti, nTexOffset);
	return 1;
}

void TMMesh::SetTexture(int nIndex)
{
	IDirect3DBaseTexture9* texture = nullptr;
	if (m_bEffect == 1)
		texture = g_pTextureManager->GetEffectTexture(nIndex, m_dwShowTime <= 5000u ? 5000u : m_dwShowTime);
	else
		texture = g_pTextureManager->GetModelTexture(nIndex, m_dwShowTime <= 10000 ? 10000u : m_dwShowTime);

	g_pDevice->SetTexture(0, texture);
}

HRESULT TMMesh::RenderDraw(int nTexOffset)
{
	for (size_t i = 0; i < m_dwAttCount; ++i)
	{
		SetTexture(nTexOffset + m_nTextureIndex[i]);

		if (FAILED(g_pDevice->m_pd3dDevice->DrawIndexedPrimitive(
			D3DPT_TRIANGLELIST,
			0,
			m_AttRange[i].VertexStart,
			m_AttRange[i].VertexCount,
			3 * m_AttRange[i].FaceStart,
			m_AttRange[i].FaceCount)))
			return 0;
	}

	return 1;
}

int TMMesh::RenderPick(float fX, float fY, float fZ, float fAngle, float fAngle2, float fAngle3, float cMulti, int nTexOffset)
{
	SetTexture(nTexOffset + m_nTextureIndex[0]);

	D3DMATERIAL9 bmaterials{};
	g_pDevice->m_pd3dDevice->GetMaterial(&bmaterials);

	D3DCOLORVALUE color{};
	color.r = 1.0f;
	color.g = 1.0f;
	color.b = 1.0f;

	D3DMATERIAL9 materials{};
	materials.Emissive.r = 1.0f;
	materials.Emissive.g = 1.0f;
	materials.Emissive.b = 1.0f;
	materials.Diffuse.r = 1.0f;
	materials.Diffuse.g = 1.0f;
	materials.Diffuse.b = 1.0f;
	materials.Diffuse.a = color.a;
	materials.Specular.r = 1.0f;
	materials.Specular.g = 1.0f;
	materials.Specular.b = 1.0f;
	materials.Specular.a = color.a;
	materials.Power = 0.0f;

	g_pDevice->m_pd3dDevice->SetMaterial(&materials);

	D3DXMATRIX matPosition{};
	D3DXMATRIX matScale{};
	D3DXMATRIX matQuat{};
	D3DXMATRIX mat{};

	D3DXMatrixScaling(&matScale, m_fScaleH, m_fScaleV, m_fScaleH);
	D3DXMatrixTranslation(&matPosition, fX, fY, fZ);
	D3DXMatrixRotationYawPitchRoll(&mat, fAngle, fAngle2 + -1.5707964f, fAngle3);
	D3DXMatrixMultiply(&mat, &g_pDevice->m_matWorld, &mat);
	D3DXMatrixMultiply(&mat, &mat, &matScale);
	D3DXMatrixMultiply(&mat, &mat, &matPosition);

	g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLDMATRIX(0), &mat);

	Render((char)cMulti, nTexOffset);

	g_pDevice->m_pd3dDevice->SetMaterial(&bmaterials);
	return 1;
}	


int TMMesh::RenderForUI(int nX, int nY, float fAngle, float fScale, DWORD dwColor, int nMultiTex, int nTexOffset, short sLegend)
{
	float fWidthRatio = 6.3f;
	if (((float)g_pDevice->m_viewport.Width / (float)g_pDevice->m_viewport.Height) < 1.26f)
		fWidthRatio = 6.26f;

	float fX = (float)nX / (float)((float)g_pDevice->m_viewport.Width / fWidthRatio);
	float fY = (float)nY / (float)((float)g_pDevice->m_viewport.Height / 4.96f) - 2.48f;

	fX = fX - (float)(fWidthRatio / 2.0f);
	float fYaw = atan2f(fX, 50.0f);
	float fPitch = atan2f(fY, 50.0f);

	D3DXMATRIX matScale;
	D3DXMATRIX matPosition;
	D3DXMATRIX mat;

	D3DXMatrixScaling(&matScale, 0.51999998f * fScale, 0.51999998f * fScale, 0.51999998f * fScale);
	D3DXMatrixTranslation(&matPosition,
		-fX - ((m_vecCenter.x * 0.51999998f) * fScale),
		-fY - ((m_vecCenter.z * 0.51999998f) * fScale),
		(m_vecCenter.y * 0.51999998f) * fScale);

	D3DXMatrixRotationYawPitchRoll(&mat, fYaw + fAngle, fPitch + -1.5707964f, 0.0);
	D3DXMatrixMultiply(&mat, &g_pDevice->m_matWorld, &mat);
	D3DXMatrixMultiply(&mat, &mat, &matScale);
	D3DXMatrixMultiply(&mat, &mat, &matPosition);

	g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLDMATRIX(0), &mat);

	char cAlpha = g_pTextureManager->m_stModelTextureList[m_nTextureIndex[0]].cAlpha;

	D3DCOLORVALUE color{};
	color.r = (float)((dwColor >> 16) & 0xFF) / 256.0f;
	color.g = (float)((unsigned short)dwColor >> 8) / 256.0f;
	color.b = (float)((unsigned char)dwColor) / 256.0f;

	D3DMATERIAL9 materials{};
	materials.Emissive.r = (color.r * 0.30000001f) + 0.1f;
	materials.Emissive.g = (color.r * 0.30000001f) + 0.1f;
	materials.Emissive.b = (color.r * 0.30000001f) + 0.1f;
	materials.Diffuse.r = color.r;
	materials.Diffuse.g = color.g;
	materials.Diffuse.b = (float)((unsigned char)dwColor) / 256.0f;
	materials.Diffuse.a = color.a;
	materials.Specular.r = color.r;
	materials.Specular.g = color.g;
	materials.Specular.b = (float)((unsigned char)dwColor) / 256.0f;
	materials.Specular.a = color.a;
	materials.Power = 0;

	g_pDevice->m_pd3dDevice->SetMaterial(&materials);

	if (nMultiTex <= 0 && (sLegend < 4 || sLegend > 8))
	{
		g_pDevice->SetRenderState(D3DRENDERSTATETYPE::D3DRS_ALPHATESTENABLE, 0);
		Render(1, nTexOffset);
		return 1;	
	}

	g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_TEXCOORDINDEX, 1);

	if (sLegend == 4)
	{
		g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(nMultiTex + 179, 5000));
		g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400) ? 4 : 5);
		g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 4);
	}
	else if (sLegend > 4 && sLegend <= 8)
	{
		int texSum = 153;
		if (sLegend == 6)
			texSum = 166;
		if (sLegend == 7)
			texSum = 246;
		if (sLegend == 8)
			texSum = 260;

		g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(nMultiTex + texSum, 5000));
		g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 4);
		g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400) ? 7 : 11);
	}
	else if (sLegend > 9 && sLegend <= 12)
	{
		int texSum = 153;
		if (sLegend == 10)
			texSum = 166;
		if (sLegend == 11)
			texSum = 246;
		if (sLegend == 12)
			texSum = 440;

		g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(nMultiTex + texSum, 5000));

		if (cAlpha != 67 || g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400)
		{
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_ALPHAOP, 2);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_ALPHAOP, 1);
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_ALPHAARG1, 2);
		}
		else
		{
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLORARG1, 1);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLORARG2, 2);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 18);
		}

		if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400)
		{
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 4);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 7);
		}
		else
		{
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, nMultiTex < 7 ? 4 : 5);
			if (cAlpha != 67)
				g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 11);
		}
	}
	else if (sLegend > 116 && sLegend <= 125)
	{
		int texSum = 153;
		if (sLegend == 116)
			texSum = 275;
		if (sLegend == 117)
			texSum = 288;
		if (sLegend == 118)
			texSum = 301;
		if (sLegend == 119)
			texSum = 314;
		if (sLegend == 120)
			texSum = 327;
		if (sLegend == 121)
			texSum = 340;
		if (sLegend == 122)
			texSum = 353;
		if (sLegend == 123)
			texSum = 366;
		if (sLegend == 124)
			texSum = 425;
		if (sLegend == 125)
			texSum = 392;

		g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(nMultiTex + texSum - 1, 5000));

		if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400 || g_pDevice->m_bTNT)
		{
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 4);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 7);
		}
		else
		{
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLORARG2, 1);
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 24);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 6);
		}
	}
	else
	{
		g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(nMultiTex + 233, 5000));

		if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400 || g_pDevice->m_bTNT)
		{
			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 4);
			g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 7);
		}
		else
		{
			if (cAlpha == 67)
			{
				g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLORARG1, 1);
				g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLORARG2, 2);
				g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 18);
			}
			else
			{
				g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_ALPHAOP, 2);
				g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_ALPHAOP, 1);
				g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_ALPHAARG1, 2);
			}

			g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, nMultiTex < 7 ? 4 : 5);
			if (cAlpha != 67)
				g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 11);

			g_pDevice->SetRenderState(D3DRENDERSTATETYPE::D3DRS_FOGVERTEXMODE, 0);
		}
	}

	Render(1, nTexOffset);

	g_pDevice->SetTexture(1, nullptr);
	g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_TEXCOORDINDEX, 1);
	g_pDevice->SetTextureStageState(0, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 4);
	g_pDevice->SetTextureStageState(1, D3DTEXTURESTAGESTATETYPE::D3DTSS_COLOROP, 1);
	return 1;
}

int TMMesh::LoadMsa(const char* szFileName)
{
	if (!szFileName || !szFileName[0])
		return 0;

	FILE* fp = nullptr;
	fopen_s(&fp, szFileName, "rb");
	if (!fp)
	{
		LOG_WRITELOG("ReadingError : %s\n", szFileName);
		return 0;
	}

	fseek(fp, 0, SEEK_END);
	const long fileLen = ftell(fp);
	fseek(fp, 0, SEEK_SET);
	if (fileLen <= 0)
	{
		fclose(fp);
		return 0;
	}

	std::vector<uint8_t> raw(static_cast<size_t>(fileLen));
	const size_t nRead = fread(raw.data(), 1, raw.size(), fp);
	fclose(fp);
	if (nRead != raw.size())
		return 0;

	TmMsaParsedMeta meta{};
	if (!tmclient_assets_begin_parse_msa(szFileName, raw.data(), raw.size(), &meta))
	{
		LOG_WRITELOG("Invalid .msa binary : %s\n", szFileName);
		return 0;
	}

	m_dwFVF = meta.dst_fvf;
	m_sizeVertex = meta.dst_vertex_size;
	m_dwAttCount = meta.att_count;
	memcpy(m_AttRange, meta.attributes, sizeof(m_AttRange));

	char szTex[96]{};
	const char* fmtPath = (meta.is_effect_namespace != 0)
		? EffectTexture_FileFormat_Path
		: MeshTexture_FileFormat_Path;

	for (uint32_t i = 0; i < m_dwAttCount; ++i)
	{
		snprintf(szTex, sizeof(szTex), fmtPath, reinterpret_cast<const char*>(meta.texture_stems[i]));
		m_nTextureIndex[i] = (meta.is_effect_namespace != 0)
			? g_pTextureManager->GetEffectTextureIndex(szTex)
			: g_pTextureManager->GetModelTextureIndex(szTex);

		if (m_nTextureIndex[i] == -1)
		{
			snprintf(szTex, sizeof(szTex), fmtPath, reinterpret_cast<const char*>(meta.fallback_stem));
			m_nTextureIndex[i] = (meta.is_effect_namespace != 0)
				? g_pTextureManager->GetEffectTextureIndex(szTex)
				: g_pTextureManager->GetModelTextureIndex(szTex);

			if (m_nTextureIndex[i] == -1)
			{
				LOG_WRITELOG("%s , %s \r\n", szFileName, szTex);
				return 0;
			}
		}
	}

	uint8_t* pIndex = nullptr;
	if (meta.index_byte_size > 0)
	{
		g_pDevice->m_pd3dDevice->CreateIndexBuffer(
			meta.index_byte_size,
			8,
			D3DFORMAT::D3DFMT_INDEX16,
			D3DPOOL::D3DPOOL_MANAGED,
			&m_pIB,
			nullptr);
		if (!m_pIB)
			return 0;
		if (FAILED(m_pIB->Lock(0, 0, reinterpret_cast<void**>(&pIndex), 0)))
			return 0;
	}

	float* pVertex = nullptr;
	if (meta.vertex_byte_size > 0)
	{
		g_pDevice->m_pd3dDevice->CreateVertexBuffer(
			meta.vertex_byte_size,
			8,
			m_dwFVF,
			D3DPOOL::D3DPOOL_MANAGED,
			&m_pVB,
			nullptr);
		if (!m_pVB)
		{
			if (m_pIB && pIndex)
				m_pIB->Unlock();
			return 0;
		}
		if (FAILED(m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0)))
		{
			if (m_pIB && pIndex)
				m_pIB->Unlock();
			return 0;
		}
	}

	const int32_t copied = tmclient_assets_copy_parsed_msa(
		pIndex,
		static_cast<size_t>(meta.index_byte_size),
		pVertex,
		static_cast<size_t>(meta.vertex_byte_size / 4u));

	if (m_pIB && pIndex)
		m_pIB->Unlock();
	if (m_pVB && pVertex)
		m_pVB->Unlock();

	if (!copied)
		return 0;

	m_fMinX = meta.bounds.min_x;
	m_fMaxX = meta.bounds.max_x;
	m_fMinY = meta.bounds.min_y;
	m_fMaxY = meta.bounds.max_y;
	m_fMinZ = meta.bounds.min_z;
	m_fMaxZ = meta.bounds.max_z;
	m_fRadius = meta.bounds.radius;
	m_vecCenter = TMVector3(meta.bounds.center[0], meta.bounds.center[1], meta.bounds.center[2]);

	return 1;
}