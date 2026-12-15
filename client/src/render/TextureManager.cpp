#include "core/pch.h"
#include "render/TextureManager.h"
#include "render/tmclient_assets_ffi.h"
#include "common/Basedef.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include <stdexcept>
#include <vector>

static_assert(
	sizeof(stTextureListInfo) == sizeof(TmTextureListInfo),
	"stTextureListInfo must match TmTextureListInfo C ABI layout");
static_assert(
	sizeof(ControlTextureCoord) == sizeof(TmTextureCoordRect),
	"ControlTextureCoord must match TmTextureCoordRect C ABI layout");

static bool ReadBinaryFileBytes(const char* szPath, std::vector<uint8_t>& outBytes)
{
	outBytes.clear();
	if (szPath == nullptr || szPath[0] == '\0')
		return false;

	int handle = _open(szPath, _O_BINARY);
	if (handle < 0)
		return false;

	const long nFileLength = _filelength(handle);
	if (nFileLength < 0)
	{
		_close(handle);
		return false;
	}

	if (nFileLength > 0)
	{
		outBytes.resize(static_cast<size_t>(nFileLength));
		const int nRead = _read(handle, outBytes.data(), static_cast<unsigned int>(nFileLength));
		if (nRead <= 0)
		{
			_close(handle);
			outBytes.clear();
			return false;
		}
		outBytes.resize(static_cast<size_t>(nRead));
	}

	_close(handle);
	return true;
}

static int IsWysTexturePath(const char* szFileName)
{
	if (szFileName == nullptr)
		return 0;

	const char* dot = strrchr(szFileName, '.');
	if (dot == nullptr)
		return 0;

	return _stricmp(dot, TextureList_FileFormat) == 0 ? 1 : 0;
}

static int LoadCategoryTextureD3D(
	uint8_t category,
	int nIndex,
	const char* szFormatFileName,
	const char* szSourcePath,
	char cAlphaTag,
	IDirect3DTexture9** ppOutTex,
	D3DXIMAGE_INFO* pSrcInfo = nullptr)
{
	if (ppOutTex == nullptr || g_pDevice == nullptr || g_pDevice->m_pd3dDevice == nullptr)
		return 0;

#if defined(__EMSCRIPTEN__)
	if (!tm_vfs::ensure_local_or_fetch_async(szSourcePath))
		return 0;
#endif

	std::vector<uint8_t> raw;
	if (!ReadBinaryFileBytes(szSourcePath, raw) || raw.empty())
		return 0;

	const int isWys = IsWysTexturePath(szFormatFileName);
	const size_t outCap = tmclient_assets_transcoded_tex_size(raw.size(), isWys);
	if (outCap == 0)
		return 0;

	std::vector<uint8_t> transcoded(outCap);
	const size_t outLen = tmclient_assets_transcode_texture(
		raw.data(),
		raw.size(),
		isWys,
		transcoded.data(),
		transcoded.size());
	if (outLen == 0)
		return 0;

	const int supportsHwDxt =
		(g_pDevice->m_bDXT1 == 1 && g_pDevice->m_bDXT3 == 1 && D3DDevice::m_bDxt == 1) ? 1 : 0;
	const int force16Bit =
		(g_pDevice->m_bVoodoo == 1 || g_pDevice->m_dwBitCount == 16) ? 1 : 0;

	const TmTextureLoadPolicy pol = tmclient_assets_eval_tex_policy(
		category,
		isWys,
		static_cast<uint8_t>(cAlphaTag),
		nIndex,
		static_cast<uint32_t>(g_pDevice->m_eFormat),
		supportsHwDxt,
		force16Bit,
		D3DDevice::m_nMipMap);

	if (FAILED(D3DXCreateTextureFromFileInMemoryEx(
		g_pDevice->m_pd3dDevice,
		transcoded.data(),
		static_cast<UINT>(outLen),
		D3DX_DEFAULT,
		D3DX_DEFAULT,
		pol.mip_levels,
		0,
		static_cast<D3DFORMAT>(pol.d3d_format),
		D3DPOOL::D3DPOOL_MANAGED,
		pol.filter,
		pol.filter,
		pol.color_key,
		pSrcInfo,
		nullptr,
		ppOutTex)))
	{
		SAFE_RELEASE(*ppOutTex);
		return 0;
	}

	return 1;
}

/// Le um arquivo de lista de textura no formato do WYD Global (registros de
/// TEXTURE_LIST_RECORD_SIZE bytes) via Safe Rust FFI para `pList`, ate `nMax` registros.
static int ReadTextureListFile(const char* szPath, stTextureListInfo* pList, int nMax)
{
	std::vector<uint8_t> raw;
	if (!ReadBinaryFileBytes(szPath, raw))
		return -1;

	return tmclient_assets_read_tex_list_bytes(
		raw.empty() ? nullptr : raw.data(),
		raw.size(),
		reinterpret_cast<TmTextureListInfo*>(pList),
		nMax);
}

int TextureManager::DYNAMIC_TEXTURE_WIDTH = 256;
int TextureManager::DYNAMIC_TEXTURE_HEIGHT = 256;

TextureManager::TextureManager()
{
	if (g_pTextureManager != nullptr)
		throw std::runtime_error("TextureManager already initialized");

	m_LastLoadTime = 0;
	sprintf(m_szTGAHeader, "TRUEVISION-XFILE");
	sprintf(m_szDDSHeader, "DDS");

	m_szTGAHeader[16] = 46;
	m_szTGAHeader[17] = 0;

	for (int nIndex = 0; nIndex < MAX_UI_TEXTURE; ++nIndex)
	{
		m_ppUITexture[nIndex] = nullptr;
		m_stUITextureList[nIndex].szFileName[0] = '\0';
		//sprintf(m_stUITextureList[nIndex].szFileName, "\0");

		m_stUITextureList[nIndex].cAlpha = 78;
		m_stUITextureList[nIndex].dwLastUsedTime = 0;
		m_stUITextureList[nIndex].dwShowTime = 0;
	}

	memset(m_UITextureSetList, 0, sizeof(m_UITextureSetList));
	for (int nIndex = 0; nIndex < MAX_EFFECT_TEXTURE; ++nIndex)
	{
		m_ppEffectTexture[nIndex] = nullptr;

		sprintf(m_stEffectTextureList[nIndex].szFileName, "\0");
		m_stEffectTextureList[nIndex].cAlpha = 78;
	}

	for (int nIndex = 0; nIndex < MAX_MODEL_TEXTURE; ++nIndex)
	{
		m_ppModelTexture[nIndex] = nullptr;

		sprintf(m_stModelTextureList[nIndex].szFileName, "\0");
		m_stModelTextureList[nIndex].cAlpha = 78;
	}

	for (int nIndex = 0; nIndex < MAX_ENV_TEXTURE; ++nIndex)
	{
		m_ppEnvTexture[nIndex] = nullptr;

		sprintf(m_stEnvTextureList[nIndex].szFileName, "\0");
		m_stEnvTextureList[nIndex].cAlpha = 78;
	}

	for (int nIndex = 0; nIndex < MAX_DYNAMIC_TEXTURE; ++nIndex)
		m_ppDynamicTexture[nIndex] = nullptr;

	memset(m_dwDynamicLastUsedTime, 0, sizeof(m_dwDynamicLastUsedTime));
	memset(m_ppItemIconTexture, 0, sizeof(m_ppItemIconTexture));
	memset(m_dwItemIconLastUsedTime, 0, sizeof(m_dwItemIconLastUsedTime));
	memset(m_dwItemIconShowTime, 0, sizeof(m_dwItemIconShowTime));
	memset(m_nItemIconSheetWidth, 0, sizeof(m_nItemIconSheetWidth));

	Initialize_GuildMarkList();

	g_pTextureManager = this;

	m_pAccumTexture = 0;
	m_pAccumSurface = 0;
	m_pRenderTexture = 0;
	m_pRenderSurface = 0;
	m_pOriginTexture = 0;
	m_pOriginSurface = 0;
	m_pOriginRTT = 0;
	m_pOriginGlowTexture = 0;
	m_pOriginGlowSurface = 0;

	memset(m_pBloomTexture, 0, sizeof(m_pBloomTexture));
	memset(m_pBloomSurface, 0, sizeof(m_pBloomSurface));
	memset(m_pBloomTexture1, 0, sizeof(m_pBloomTexture1));
	memset(m_pBloomSurface1, 0, sizeof(m_pBloomSurface1));
	memset(m_pGlowTexture, 0, sizeof(m_pGlowTexture));
	memset(m_pGlowSurface, 0, sizeof(m_pGlowSurface));
}

TextureManager::~TextureManager()
{
	ReleaseTexture();
	ReleaseUITextureSetList();
	Release_GuildMarkList();

	g_pTextureManager = nullptr;
}

int TextureManager::InitTextureManager()
{
	if (!InitUITextureList())
	{
		LOG_WRITELOG("Error in Init Dynamic Texture\r\n");
		return 0;
	}

	if (!InitUITextureSetList())
	{
		LOG_WRITELOG("Error in Init UI Texture Set\r\n");
		return 0;
	}

	if (!InitEffectTextureList())
	{
		LOG_WRITELOG("Error in Init Dynamic Texture\r\n");
		return 0;
	}

	if (!InitModelTextureList())
	{
		LOG_WRITELOG("Error in Init Model Texture\r\n");
		return 0;
	}

	if (!InitEnvTextureList())
	{
		LOG_WRITELOG("Error in Init Environment Texture\r\n");
		return 0;
	}

	return 1;
}

void TextureManager::ReleaseTexture()
{
	for (int nIndex = 0; nIndex < MAX_UI_TEXTURE; ++nIndex)
	{
		SAFE_RELEASE(m_ppUITexture[nIndex]);
	}

	for (int nIndex = 0; nIndex < MAX_EFFECT_TEXTURE; ++nIndex)
	{
		SAFE_RELEASE(m_ppEffectTexture[nIndex]);
	}

	for (int nIndex = 0; nIndex < MAX_MODEL_TEXTURE; ++nIndex)
	{
		SAFE_RELEASE(m_ppModelTexture[nIndex]);
	}

	for (int nIndex = 0; nIndex < MAX_ENV_TEXTURE; ++nIndex)
	{
		SAFE_RELEASE(m_ppEnvTexture[nIndex]);
	}

	for (int nIndex = 0; nIndex < MAX_DYNAMIC_TEXTURE; ++nIndex)
	{
		SAFE_RELEASE(m_ppDynamicTexture[nIndex]);
	}

	for (int nSheet = 0; nSheet < MAX_ITEM_ICON_SHEET; ++nSheet)
	{
		SAFE_RELEASE(m_ppItemIconTexture[nSheet]);
	}
}

void TextureManager::ReleaseNotUsingTexture()
{
	unsigned int dwCurrentTime = timeGetTime();
	if (m_LastLoadTime + 900 <= dwCurrentTime)
	{
		m_LastLoadTime = dwCurrentTime;
		for (int nIndex = 0; nIndex < MAX_UI_TEXTURE; ++nIndex)
		{
			// Índice 4 guarda a textura dinâmica composta do minimapa (512x512);
			// não pode ser despejada pelo LRU, senão GetUITexture(4) recarrega UI\minimap.wyt vazio (128x128).
			if (nIndex == 4)
				continue;
			if (m_ppUITexture[nIndex] != nullptr &&
				dwCurrentTime - m_stUITextureList[nIndex].dwLastUsedTime > m_stUITextureList[nIndex].dwShowTime)
			{
				SAFE_RELEASE(m_ppUITexture[nIndex]);
			}
		}

		for (int nIndex = 0; nIndex < MAX_EFFECT_TEXTURE; ++nIndex)
		{
			if (m_ppEffectTexture[nIndex] != nullptr && 
				dwCurrentTime - m_stEffectTextureList[nIndex].dwLastUsedTime > m_stEffectTextureList[nIndex].dwShowTime)
			{
				SAFE_RELEASE(m_ppEffectTexture[nIndex]);
			}
		}

		for (int nIndex = 0; nIndex < MAX_MODEL_TEXTURE; ++nIndex)
		{
			if (m_ppModelTexture[nIndex] != nullptr &&
				dwCurrentTime - m_stModelTextureList[nIndex].dwLastUsedTime > m_stModelTextureList[nIndex].dwShowTime)
			{
				SAFE_RELEASE(m_ppModelTexture[nIndex]);
			}			
		}

		for (int nIndex = 0; nIndex < MAX_ENV_TEXTURE; ++nIndex)
		{
			if (m_ppEnvTexture[nIndex] != nullptr &&
				dwCurrentTime - m_stEnvTextureList[nIndex].dwLastUsedTime > m_stEnvTextureList[nIndex].dwShowTime)
			{
				SAFE_RELEASE(m_ppEnvTexture[nIndex]);
			}
		}

		for (int nIndex = 0; nIndex < MAX_DYNAMIC_TEXTURE; ++nIndex)
		{
			if (m_ppDynamicTexture[nIndex] != nullptr
				&& dwCurrentTime - m_dwDynamicLastUsedTime[nIndex] > 1000)
			{
				SAFE_RELEASE(m_ppDynamicTexture[nIndex]);
			}
		}

		for (int nSheet = 0; nSheet < MAX_ITEM_ICON_SHEET; ++nSheet)
		{
			if (m_ppItemIconTexture[nSheet] != nullptr
				&& dwCurrentTime - m_dwItemIconLastUsedTime[nSheet] > m_dwItemIconShowTime[nSheet])
			{
				SAFE_RELEASE(m_ppItemIconTexture[nSheet]);
			}
		}
	}
}

int TextureManager::RestoreRenderTargetTexture()
{
	if (InitRenderTargetTexture())
		return 1;

	LOG_WRITELOG("Error in Init Render Target Texture\r\n");
	return 0;
}

int TextureManager::InitUITextureList()
{
	char szBin[128];
	sprintf(szBin, "%s", TextureListNList_Path);

	if (ReadTextureListFile(szBin, m_stUITextureList, MAX_UI_TEXTURE) < 0)
	{
		LOG_WRITELOG("Cannot init UI Texture List\n");
		return 0;
	}

	return 1;
}

int TextureManager::LoadUITexture(int nIndex, int nSrcIndex)
{
	if (nIndex < 0 || nIndex >= MAX_UI_TEXTURE)
		return 0;

	if (nSrcIndex < 0)
		nSrcIndex = nIndex;

	if (nSrcIndex < 0 || nSrcIndex >= MAX_UI_TEXTURE)
		return 0;

	if (m_ppUITexture[nIndex] != nullptr)
		return 0;

	return LoadCategoryTextureD3D(
		0,
		nIndex,
		m_stUITextureList[nIndex].szFileName,
		m_stUITextureList[nSrcIndex].szFileName,
		m_stUITextureList[nIndex].cAlpha,
		&m_ppUITexture[nIndex]);
}

IDirect3DTexture9* TextureManager::GetUITexture(int nIndex, DWORD showTime)
{
	if (nIndex < 0 || nIndex >= MAX_UI_TEXTURE)
		return nullptr;

	if (m_ppUITexture[nIndex] != nullptr || LoadUITexture(nIndex, -1))
	{
		m_stUITextureList[nIndex].dwLastUsedTime = timeGetTime();
		m_stUITextureList[nIndex].dwShowTime = showTime;
		return m_ppUITexture[nIndex];
	}

	return nullptr;
}

int TextureManager::LoadItemIconTexture(int nSheet)
{
	if (nSheet < 1 || nSheet >= MAX_ITEM_ICON_SHEET)
		return 0;

	if (m_ppItemIconTexture[nSheet] != nullptr)
		return 1;

	char szPath[64]{};
	sprintf_s(szPath, "UI\\itemicon%02d.wyt", nSheet);

	D3DXIMAGE_INFO srcInfo{};
	if (!LoadCategoryTextureD3D(0, nSheet, szPath, szPath, 'A', &m_ppItemIconTexture[nSheet], &srcInfo))
	{
		sprintf_s(szPath, "UI\\ItemIcon%02d.wyt", nSheet);
		if (!LoadCategoryTextureD3D(0, nSheet, szPath, szPath, 'A', &m_ppItemIconTexture[nSheet], &srcInfo))
			return 0;
	}

	m_nItemIconSheetWidth[nSheet] = srcInfo.Width > 0 ? static_cast<int>(srcInfo.Width) : 1000;
	return 1;
}

IDirect3DTexture9* TextureManager::GetItemIconTexture(int nIconIndex, DWORD showTime, ControlTextureCoord* pOutCoord)
{
	int nSheet = 0;
	int nStartX = 0;
	int nStartY = 0;
	int nSize = 0;
	if (!GetItemIconSheetCoord(nIconIndex, 1000, &nSheet, &nStartX, &nStartY, &nSize))
		return nullptr;

	if (m_ppItemIconTexture[nSheet] == nullptr && !LoadItemIconTexture(nSheet))
		return nullptr;

	GetItemIconSheetCoord(nIconIndex, m_nItemIconSheetWidth[nSheet], &nSheet, &nStartX, &nStartY, &nSize);
	if (pOutCoord)
	{
		pOutCoord->nTextureIndex = -1;
		pOutCoord->nStartX = nStartX;
		pOutCoord->nStartY = nStartY;
		pOutCoord->nWidth = nSize;
		pOutCoord->nHeight = nSize;
		pOutCoord->nDestX = 0;
		pOutCoord->nDestY = 0;
	}

	m_dwItemIconLastUsedTime[nSheet] = timeGetTime();
	m_dwItemIconShowTime[nSheet] = showTime;
	return m_ppItemIconTexture[nSheet];
}

int TextureManager::InitUITextureSetList()
{
	ReleaseUITextureSetList();
	memset(m_UITextureSetList, 0, sizeof(m_UITextureSetList));

	std::vector<uint8_t> raw;
	if (!ReadBinaryFileBytes(TextureSetList_Path, raw))
		return 0;

	if (tmclient_assets_parse_ui_atlas(raw.empty() ? nullptr : raw.data(), raw.size()) < 0)
		return 0;

	for (int nSetIndex = 0; nSetIndex < MAX_UI_TEXTURE_SET_LIST; ++nSetIndex)
	{
		const int nItemCount = tmclient_assets_copy_ui_atlas_set(nSetIndex, nullptr, 0);
		if (nItemCount < 0)
			continue;

		m_UITextureSetList[nSetIndex].nCount = nItemCount;
		if (nItemCount > 0)
		{
			m_UITextureSetList[nSetIndex].pTextureCoord = new ControlTextureCoord[nItemCount];
			tmclient_assets_copy_ui_atlas_set(
				nSetIndex,
				reinterpret_cast<TmTextureCoordRect*>(m_UITextureSetList[nSetIndex].pTextureCoord),
				static_cast<size_t>(nItemCount));
		}
	}

	return 1;
}

void TextureManager::ReleaseUITextureSetList()
{
	for (int nIndex = 0; nIndex < MAX_UI_TEXTURE_SET_LIST; ++nIndex)
	{
		if (m_UITextureSetList[nIndex].pTextureCoord != nullptr)
		{
			delete[] m_UITextureSetList[nIndex].pTextureCoord;
			m_UITextureSetList[nIndex].pTextureCoord = nullptr;
		}
	}
}

ControlTextureSet* TextureManager::GetUITextureSet(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_UI_TEXTURE_SET_LIST)
		return nullptr;

	return &m_UITextureSetList[nIndex];
}

int TextureManager::GetUITextureIndex(char* szTextureName)
{
	return tmclient_assets_find_tex_index_by_stem(
		reinterpret_cast<const TmTextureListInfo*>(m_stUITextureList),
		MAX_UI_TEXTURE,
		szTextureName);
}

int TextureManager::InitEffectTextureList()
{
	char szBin[128];
	sprintf(szBin, "%s", EffectTextureList_Path);

	if (ReadTextureListFile(szBin, m_stEffectTextureList, MAX_EFFECT_TEXTURE) < 0)
	{
		LOG_WRITELOG("Cannot init Effect Textur List\n");
		return 0;
	}

	return 1;
}

int TextureManager::LoadEffectTexture(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_EFFECT_TEXTURE || m_ppEffectTexture[nIndex] != nullptr)
		return 0;

	return LoadCategoryTextureD3D(
		1,
		nIndex,
		m_stEffectTextureList[nIndex].szFileName,
		m_stEffectTextureList[nIndex].szFileName,
		m_stEffectTextureList[nIndex].cAlpha,
		&m_ppEffectTexture[nIndex]);
}

IDirect3DTexture9* TextureManager::GetEffectTexture(int nIndex, DWORD showTime)
{
	if (nIndex < 0 || nIndex >= MAX_EFFECT_TEXTURE)
		return nullptr;

	if (m_ppEffectTexture[nIndex] != nullptr || LoadEffectTexture(nIndex))
	{
		m_stEffectTextureList[nIndex].dwLastUsedTime = timeGetTime();
		m_stEffectTextureList[nIndex].dwShowTime = showTime;

		return m_ppEffectTexture[nIndex];
	}

	return nullptr;
}

int TextureManager::GetEffectTextureIndex(char* szTextureName)
{
	return tmclient_assets_find_tex_index_by_stem(
		reinterpret_cast<const TmTextureListInfo*>(m_stEffectTextureList),
		MAX_EFFECT_TEXTURE,
		szTextureName);
}

int TextureManager::InitModelTextureList()
{
	char szBin[128];
	sprintf(szBin, "%s", MeshTextureList_Path);

	if (ReadTextureListFile(szBin, m_stModelTextureList, MAX_MODEL_TEXTURE) < 0)
	{
		LOG_WRITELOG("Cannot init model texture list \n");
		return 0;
	}
	return 1;
}

int TextureManager::LoadModelTexture(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_MODEL_TEXTURE || m_ppModelTexture[nIndex] != nullptr)
		return 0;

	return LoadCategoryTextureD3D(
		2,
		nIndex,
		m_stModelTextureList[nIndex].szFileName,
		m_stModelTextureList[nIndex].szFileName,
		m_stModelTextureList[nIndex].cAlpha,
		&m_ppModelTexture[nIndex]);
}

int TextureManager::IsValidModelTexture(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_MODEL_TEXTURE)
		return 0;

	return m_ppModelTexture[nIndex] != nullptr;
}

IDirect3DTexture9* TextureManager::GetModelTexture(int nIndex, DWORD showTime)
{
	if (nIndex < 0 || nIndex >= MAX_MODEL_TEXTURE)
		return nullptr;

	if (m_ppModelTexture[nIndex] != nullptr || LoadModelTexture(nIndex))
	{
		m_stModelTextureList[nIndex].dwLastUsedTime = timeGetTime();
		m_stModelTextureList[nIndex].dwShowTime = showTime;
		return m_ppModelTexture[nIndex];
	}

	return nullptr;
}

IDirect3DTexture9* TextureManager::GetModelTexture(char* szTextureName, DWORD showTime)
{
	if (szTextureName == nullptr)
		return nullptr;

	int nIndex = 0;
	bool bFind = false;

	for (int i = 0; i < MAX_MODEL_TEXTURE; ++i)
	{
		if (!strcmp(szTextureName, m_stModelTextureList[i].szFileName))
		{
			nIndex = i;
			bFind = true;
			break;
		}
	}

	if (nIndex < 0 || nIndex >= MAX_MODEL_TEXTURE || !bFind)
		return nullptr;

	if (m_ppModelTexture[nIndex] != nullptr || LoadModelTexture(nIndex))
	{
		m_stModelTextureList[nIndex].dwLastUsedTime = timeGetTime();
		m_stModelTextureList[nIndex].dwShowTime = showTime;
		return m_ppModelTexture[nIndex];
	}

	return nullptr;
}

int TextureManager::GetModelTextureIndex(char* szTextureName)
{
	return tmclient_assets_find_tex_index_by_stem(
		reinterpret_cast<const TmTextureListInfo*>(m_stModelTextureList),
		MAX_MODEL_TEXTURE,
		szTextureName);
}

int TextureManager::IsModelTextureAlpha(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_MODEL_TEXTURE)
		return 0;

	return m_stModelTextureList[nIndex].cAlpha == 'A' || m_stModelTextureList[nIndex].cAlpha == 'a';
}

int TextureManager::InitEnvTextureList()
{
	char szBin[128];
	sprintf(szBin, "%s", EnvTextureList_Path);

	if (ReadTextureListFile(szBin, m_stEnvTextureList, MAX_ENV_TEXTURE) < 0)
	{
		LOG_WRITELOG("Cannot init env texture list \n");
		return 0;
	}
	return 1;
}

int TextureManager::LoadEnvTexture(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_ENV_TEXTURE || m_ppEnvTexture[nIndex] != nullptr)
		return 0;

	return LoadCategoryTextureD3D(
		3,
		nIndex,
		m_stEnvTextureList[nIndex].szFileName,
		m_stEnvTextureList[nIndex].szFileName,
		m_stEnvTextureList[nIndex].cAlpha,
		&m_ppEnvTexture[nIndex]);
}

IDirect3DTexture9* TextureManager::GetEnvTexture(int nIndex, DWORD showTime)
{
	if (nIndex < 0 || nIndex >= MAX_ENV_TEXTURE)
		return nullptr;

	if (m_ppEnvTexture[nIndex] != nullptr || LoadEnvTexture(nIndex))
	{
		m_stEnvTextureList[nIndex].dwLastUsedTime = timeGetTime();
		m_stEnvTextureList[nIndex].dwShowTime = showTime;
		return m_ppEnvTexture[nIndex];
	}

	return nullptr;
}

int TextureManager::InitDynamicTextureList()
{
	for (int nIndex = 0; nIndex < MAX_DYNAMIC_TEXTURE; ++nIndex)
		m_ppDynamicTexture[nIndex] = nullptr;

	return 1;
}

int TextureManager::IsValidDynamicTexture(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_DYNAMIC_TEXTURE)
		return 0;

	return m_ppDynamicTexture[nIndex] != nullptr;
}

int TextureManager::GenerateTexture(int nDestUIIndex, int nSrcUIIndex, int nDestX, int nDestY, int nSrcX, int nSrcY, int nWidth, int nHeight)
{
	if (nDestUIIndex < 0 || nDestUIIndex >= MAX_UI_TEXTURE ||
		nSrcUIIndex < 0 || nSrcUIIndex >= MAX_UI_TEXTURE ||
		TextureManager::DYNAMIC_TEXTURE_WIDTH <= 0 ||
		TextureManager::DYNAMIC_TEXTURE_HEIGHT <= 0)
	{
		return 0;
	}

	if (!m_ppUITexture[nSrcUIIndex])
	{
		TextureManager::LoadUITexture(nSrcUIIndex, -1);
		if (!m_ppUITexture[nSrcUIIndex])
			return 0;
	}

	LPDIRECT3DSURFACE9 lpSrcSurface = nullptr;
	LPDIRECT3DSURFACE9 lpDestSurface = nullptr;
	if (FAILED(m_ppUITexture[nSrcUIIndex]->GetSurfaceLevel(0, &lpSrcSurface)) || lpSrcSurface == nullptr)
		return 0;

	D3DSURFACE_DESC SrcDesc{};
	D3DSURFACE_DESC DestDesc{};
	D3DLOCKED_RECT srcRect3d{};
	D3DLOCKED_RECT destRect3d{};

	lpSrcSurface->GetDesc(&SrcDesc);
	if (FAILED(lpSrcSurface->LockRect(&srcRect3d, nullptr, D3DLOCK_READONLY)))
	{
		SAFE_RELEASE(lpSrcSurface);
		return 0;
	}

	if (m_ppUITexture[nDestUIIndex] == nullptr)
	{
		if (FAILED(D3DXCreateTexture(
			g_pDevice->m_pd3dDevice,
			TextureManager::DYNAMIC_TEXTURE_WIDTH,
			TextureManager::DYNAMIC_TEXTURE_HEIGHT,
			1,
			0,
			SrcDesc.Format,
			D3DPOOL::D3DPOOL_MANAGED,
			&m_ppUITexture[nDestUIIndex])))
		{
			m_ppUITexture[nDestUIIndex] = nullptr;
			lpSrcSurface->UnlockRect();
			SAFE_RELEASE(lpSrcSurface);
			return 0;
		}
		if (FAILED(m_ppUITexture[nDestUIIndex]->GetSurfaceLevel(0, &lpDestSurface)) || lpDestSurface == nullptr)
		{
			lpSrcSurface->UnlockRect();
			SAFE_RELEASE(lpSrcSurface);
			return 0;
		}
	}
	else
	{
		if (FAILED(m_ppUITexture[nDestUIIndex]->GetSurfaceLevel(0, &lpDestSurface)) || lpDestSurface == nullptr)
		{
			lpSrcSurface->UnlockRect();
			SAFE_RELEASE(lpSrcSurface);
			return 0;
		}
		lpDestSurface->GetDesc(&DestDesc);

		if (SrcDesc.Format != DestDesc.Format ||
			static_cast<int>(DestDesc.Width) != TextureManager::DYNAMIC_TEXTURE_WIDTH ||
			static_cast<int>(DestDesc.Height) != TextureManager::DYNAMIC_TEXTURE_HEIGHT)
		{
			SAFE_RELEASE(lpDestSurface);
			SAFE_RELEASE(m_ppUITexture[nDestUIIndex]);

			if (FAILED(D3DXCreateTexture(
				g_pDevice->m_pd3dDevice,
				TextureManager::DYNAMIC_TEXTURE_WIDTH,
				TextureManager::DYNAMIC_TEXTURE_HEIGHT,
				1,
				0,
				SrcDesc.Format,
				D3DPOOL::D3DPOOL_MANAGED,
				&m_ppUITexture[nDestUIIndex])) ||
				FAILED(m_ppUITexture[nDestUIIndex]->GetSurfaceLevel(0, &lpDestSurface)) ||
				lpDestSurface == nullptr)
			{
				SAFE_RELEASE(m_ppUITexture[nDestUIIndex]);
				lpSrcSurface->UnlockRect();
				SAFE_RELEASE(lpSrcSurface);
				SAFE_RELEASE(lpDestSurface);
				return 0;
			}
		}
	}

	if (FAILED(lpDestSurface->LockRect(&destRect3d, nullptr, 0)))
	{
		lpSrcSurface->UnlockRect();
		SAFE_RELEASE(lpSrcSurface);
		SAFE_RELEASE(lpDestSurface);
		return 0;
	}

	TmDynamicBlitParams blitParams{};
	blitParams.src_surface_w = static_cast<size_t>(SrcDesc.Width);
	blitParams.src_surface_h = static_cast<size_t>(SrcDesc.Height);
	blitParams.dst_surface_w = static_cast<size_t>(TextureManager::DYNAMIC_TEXTURE_WIDTH);
	blitParams.dst_surface_h = static_cast<size_t>(TextureManager::DYNAMIC_TEXTURE_HEIGHT);
	blitParams.dst_x = nDestX;
	blitParams.dst_y = nDestY;
	blitParams.src_x = nSrcX;
	blitParams.src_y = nSrcY;
	blitParams.width = nWidth;
	blitParams.height = nHeight;

	const bool is16BitFormat =
		SrcDesc.Format == D3DFMT_A4R4G4B4 ||
		SrcDesc.Format == D3DFMT_X4R4G4B4 ||
		SrcDesc.Format == D3DFMT_A1R5G5B5 ||
		SrcDesc.Format == D3DFMT_X1R5G5B5 ||
		SrcDesc.Format == D3DFMT_R5G6B5;

	if (is16BitFormat)
	{
		const size_t srcPitch = srcRect3d.Pitch > 0
			? static_cast<size_t>(srcRect3d.Pitch) / sizeof(uint16_t)
			: static_cast<size_t>(SrcDesc.Width);
		const size_t dstPitch = destRect3d.Pitch > 0
			? static_cast<size_t>(destRect3d.Pitch) / sizeof(uint16_t)
			: static_cast<size_t>(TextureManager::DYNAMIC_TEXTURE_WIDTH);
		tmclient_assets_blit_dynamic_16(
			static_cast<const uint16_t*>(srcRect3d.pBits),
			srcPitch,
			static_cast<uint16_t*>(destRect3d.pBits),
			dstPitch,
			blitParams);
	}
	else
	{
		const size_t srcPitch = srcRect3d.Pitch > 0
			? static_cast<size_t>(srcRect3d.Pitch) / sizeof(uint32_t)
			: static_cast<size_t>(SrcDesc.Width);
		const size_t dstPitch = destRect3d.Pitch > 0
			? static_cast<size_t>(destRect3d.Pitch) / sizeof(uint32_t)
			: static_cast<size_t>(TextureManager::DYNAMIC_TEXTURE_WIDTH);
		tmclient_assets_blit_dynamic_32(
			static_cast<const uint32_t*>(srcRect3d.pBits),
			srcPitch,
			static_cast<uint32_t*>(destRect3d.pBits),
			dstPitch,
			blitParams);
	}

	lpSrcSurface->UnlockRect();
	lpDestSurface->UnlockRect();

	SAFE_RELEASE(lpSrcSurface);
	SAFE_RELEASE(lpDestSurface);

	m_stUITextureList[nDestUIIndex].dwLastUsedTime = timeGetTime();
	m_stUITextureList[nDestUIIndex].dwShowTime = 60000;

	return 1;
}

IDirect3DTexture9* TextureManager::GetDynamicTexture(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_DYNAMIC_TEXTURE)
		return nullptr;

	if (m_ppDynamicTexture[nIndex] != nullptr)
	{
		m_dwDynamicLastUsedTime[nIndex] = timeGetTime();

		return m_ppDynamicTexture[nIndex];
	}

	return nullptr;
}

int TextureManager::LoadGuildTexture(int nIndex, char* szMarkBuffer)
{
	if (nIndex < 0 || nIndex >= MAX_GUILD_MARK)
		return 0;

	if (!szMarkBuffer || m_stGuildMark[nIndex].pTexture)
		return 0;

	return SUCCEEDED(D3DXCreateTextureFromFileInMemoryEx(
		g_pDevice->m_pd3dDevice,
		szMarkBuffer,
		632,
		GUILD_MARK_WIDTH,
		GUILD_MARK_HEIGHT,
		0,
		0,
		g_pDevice->m_eFormat,
		D3DPOOL::D3DPOOL_MANAGED,
		1,
		1,
		0,
		nullptr,
		nullptr,
		&m_stGuildMark[nIndex].pTexture));
}

void TextureManager::Initialize_GuildMarkList()
{
	for (int nIndex = 0; nIndex < MAX_GUILD_MARK; ++nIndex)
	{
		m_stGuildMark[nIndex].pTexture = 0;
		m_stGuildMark[nIndex].nGuild = -1;
		m_stGuildMark[nIndex].dwLastRenderTime = 0;
	}
}

void TextureManager::Release_GuildMarkList()
{
	for (int nIndex = 0; nIndex < MAX_GUILD_MARK; ++nIndex)
	{
		SAFE_RELEASE(m_stGuildMark[nIndex].pTexture)

		m_stGuildMark[nIndex].pTexture = nullptr;
		m_stGuildMark[nIndex].nGuild = -1;
		m_stGuildMark[nIndex].dwLastRenderTime = 0;
	}
}

int TextureManager::InitRenderTargetTexture()
{
	RenderDevice* pRenderDevice = g_pApp->m_pRenderDevice;
	if (FAILED(D3DXCreateTexture(
		pRenderDevice->m_pd3dDevice,
		pRenderDevice->m_d3dsdBackBuffer.Width,
		pRenderDevice->m_d3dsdBackBuffer.Height,
		1,
		1,
		D3DFORMAT::D3DFMT_X8R8G8B8,
		D3DPOOL::D3DPOOL_MANAGED,
		&m_pOriginTexture)))
	{
		return 0;
	}

	m_pOriginTexture->GetSurfaceLevel(0, &m_pOriginSurface);
	D3DSURFACE_DESC desc;
	m_pOriginSurface->GetDesc(&desc);

	if (pRenderDevice->m_nAntiAliasLevel > 0)
	{
		if (FAILED(pRenderDevice->m_pd3dDevice->CreateRenderTarget(
			pRenderDevice->m_d3dsdBackBuffer.Width,
			pRenderDevice->m_d3dsdBackBuffer.Height,
			pRenderDevice->m_d3dsdBackBuffer.Format,
			(D3DMULTISAMPLE_TYPE)pRenderDevice->m_nAntiAliasLevel,
			0,
			0,
			&m_pOriginRTT,
			0)))
		{
			return 0;
		}
	}

	if (FAILED(D3DXCreateTexture(
		pRenderDevice->m_pd3dDevice,
		pRenderDevice->m_d3dsdBackBuffer.Width,
		pRenderDevice->m_d3dsdBackBuffer.Height,
		1,
		1,
		D3DFORMAT::D3DFMT_X8R8G8B8,
		D3DPOOL::D3DPOOL_MANAGED,
		&m_pOriginTexture)))
	{
		return 0;
	}

	m_pOriginTexture->GetSurfaceLevel(0, &m_pOriginSurface);
	m_pOriginSurface->GetDesc(&desc);
	if (FAILED(D3DXCreateTexture(
		pRenderDevice->m_pd3dDevice,
		pRenderDevice->m_d3dsdBackBuffer.Width,
		pRenderDevice->m_d3dsdBackBuffer.Height,
		1,
		1,
		D3DFORMAT::D3DFMT_X8R8G8B8,
		D3DPOOL::D3DPOOL_MANAGED,
		&m_pAccumTexture)))
	{
		return 0;
	}

	m_pAccumTexture->GetSurfaceLevel(0, &m_pAccumSurface);
	pRenderDevice->m_pd3dDevice->ColorFill(m_pAccumSurface, 0, 0);
	if (FAILED(D3DXCreateTexture(
		pRenderDevice->m_pd3dDevice,
		pRenderDevice->m_d3dsdBackBuffer.Width,
		pRenderDevice->m_d3dsdBackBuffer.Height,
		1,
		1,
		D3DFORMAT::D3DFMT_X8R8G8B8,
		D3DPOOL::D3DPOOL_MANAGED,
		&m_pRenderTexture)))
	{
		return 0;
	}

	m_pRenderTexture->GetSurfaceLevel(0, &m_pRenderSurface);
	pRenderDevice->m_pd3dDevice->ColorFill(m_pRenderSurface, 0, 0);

	for (int i = 0; i < 2; ++i)
	{
		if (FAILED(D3DXCreateTexture(
			g_pApp->m_pRenderDevice->m_pd3dDevice,
			desc.Width >> 2,
			desc.Height >> 2,
			1,
			1,
			D3DFORMAT::D3DFMT_X8R8G8B8,
			D3DPOOL::D3DPOOL_MANAGED,
			&m_pBloomTexture[i])))
		{
			return 0;
		}

		m_pBloomTexture[i]->GetSurfaceLevel(0, &m_pBloomSurface[i]);
		if (FAILED(D3DXCreateTexture(
			g_pApp->m_pRenderDevice->m_pd3dDevice,
			desc.Width >> 1,
			desc.Height >> 1,
			1,
			1,
			D3DFORMAT::D3DFMT_X8R8G8B8,
			D3DPOOL::D3DPOOL_MANAGED,
			&m_pBloomTexture1[i])))
		{
			return 0;
		}

		m_pBloomTexture1[i]->GetSurfaceLevel(0, &m_pBloomSurface1[i]);
	}

	return 1;
}