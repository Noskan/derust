#include "core/pch.h"
#include "render/TMMesh.h"
#include "render/MeshManager.h"
#include "render/tmclient_assets_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "core/TMPaths.h"
#include <vector>

int g_nMaxSizeOffset[MAX_BONE_ANIMATION_LIST];

stAniSoundTable2 g_MobAniTableEx[4][2];
stAniSoundTable g_MobAniTable[60];

stBoneAni MeshManager::m_BoneAnimationList[MAX_BONE_ANIMATION_LIST]{};
short MeshManager::m_sAnimationArray[MAX_ANI_CLASS][MAX_ANI_TYPE][MAX_ANI_MOTION]{};
char MeshManager::m_aObjectMask[MAX_OBJECT_MASK][MAX_MASK_X][MAX_MASK_Y]{};
int MeshManager::m_nFullCount{0};

MeshManager::MeshManager()
{
	memset(m_stCommonMesh, 0, sizeof(m_stCommonMesh));
	memset(m_stSkinMeshList, 0, sizeof(m_stSkinMeshList));
	memset(m_stValidAniList, 0, sizeof(m_stValidAniList));

	for (int nClass = 0; nClass < MAX_ANI_CLASS; ++nClass)
	{
		for (int nAniTypeNum = 0; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
		{
			for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
			{
				MeshManager::m_sAnimationArray[nClass][nAniTypeNum][nAniMotionNum] = 0;
			}
		}
	}

	g_pMeshManager = this;
	m_LastLoadTime = 0;
}

MeshManager::~MeshManager()
{
	ReleaseMesh();
	g_pMeshManager = nullptr;
}

int MeshManager::InitMeshManager()
{
	if (!InitBoneAnimation())
	{
		LOG_WRITELOG("Initialize Bone Animation Failed\r\n");
		return 0;
	}

	FILE* fp = nullptr;
	fopen_s(&fp, MeshList_Path, "rt");

	if (fp == nullptr)
		return 0;

	int nIndex = 0;
	char szMeshName[255]{};

	while (fscanf(fp, "%d %254s\r\n", &nIndex, szMeshName) != -1)
	{
		if (nIndex < 0 || nIndex >= MAX_COMMON_MESH)
		{
			LOG_WRITELOG("MeshList: indice %d fora da tabela (%s)\r\n", nIndex, szMeshName);
			continue;
		}

		snprintf(m_stCommonMesh[nIndex].szFileName, sizeof(m_stCommonMesh[nIndex].szFileName), "%s", szMeshName);
	}

	fclose(fp);

	return ReadObjectMask();
}

int MeshManager::InitBoneAnimation()
{
	memset(MeshManager::m_BoneAnimationList, 0, sizeof(MeshManager::m_BoneAnimationList));

	char szFileName[128]{};
	sprintf(szFileName, BoneAni4_Path);

	FILE* fpList = nullptr;
	fopen_s(&fpList, szFileName, "rt");

	// TODO: add a message box here
	if (fpList == nullptr)
		return 0;

	FILE* fpValidAni = nullptr;
	fopen_s(&fpValidAni, ValidIndex_Path, "rb");

	// TODO: add a message box here if fails
	if (fpValidAni != nullptr)
	{
		fread(m_stValidAniList, sizeof(m_stValidAniList), 1, fpValidAni);
		fclose(fpValidAni);
	}

	int nCount = 0;
	int nAniTypeCount = 0;
	int nParts = 0;

	char temp[256]{};
	for (int Count = 0; Count < MAX_BONE_ANIMATION_LIST; ++Count)
	{
		int nFullTickCount = 0;
		if (fscanf(fpList, "%d %d %d %255s\r\n", &nCount, &nAniTypeCount, &nParts, temp) == -1)
			break;

		if (nCount < 0 || nCount >= MAX_BONE_ANIMATION_LIST || nAniTypeCount < 0 || nParts < 0)
			continue;

		const unsigned int cappedAniTypeCount =
			static_cast<unsigned int>(nAniTypeCount > 186 ? 186 : nAniTypeCount);
		MeshManager::m_BoneAnimationList[nCount].numAniTypeCount = cappedAniTypeCount;
		MeshManager::m_BoneAnimationList[nCount].numParts = static_cast<unsigned int>(nParts);

		snprintf(
			MeshManager::m_BoneAnimationList[nCount].szAniName,
			sizeof(MeshManager::m_BoneAnimationList[nCount].szAniName),
			"%s",
			temp);

		char szTemp[256]{};
		snprintf(szTemp, sizeof(szTemp), "%s.bon", MeshManager::m_BoneAnimationList[nCount].szAniName);

		int handle = _open(szTemp, _O_BINARY);
		if (handle < 0)
			continue;

		const int sz = _filelength(handle);
		if (sz <= 0)
		{
			_close(handle);
			continue;
		}

		MeshManager::m_BoneAnimationList[nCount].pBone = (unsigned int*)malloc(static_cast<size_t>(sz));
		if (MeshManager::m_BoneAnimationList[nCount].pBone == nullptr)
		{
			_close(handle);
			continue;
		}

		_read(handle, MeshManager::m_BoneAnimationList[nCount].pBone, sz);
		_close(handle);

		MeshManager::m_BoneAnimationList[nCount].numBone = static_cast<unsigned int>(sz / 8);
		unsigned int dwFileIndex = 0;
		for (size_t nFI = 0; nFI < MeshManager::m_BoneAnimationList[nCount].numAniTypeCount; ++nFI)
		{
			snprintf(
				szTemp,
				sizeof(szTemp),
				"%s%04d.ani",
				MeshManager::m_BoneAnimationList[nCount].szAniName,
				m_stValidAniList[nCount][nFI].nI + 1);
			handle = _open(szTemp, _O_BINARY, 0);

			if (handle >= 0)
			{
				int numAniTick = 0;
				_read(handle, &numAniTick, 4);
				_read(handle, &MeshManager::m_BoneAnimationList[nCount].numAniFrame, 4);
				_close(handle);
				if (numAniTick > 0)
					nFullTickCount += numAniTick;
				++dwFileIndex;
			}
		}

		MeshManager::m_nFullCount = nFullTickCount;
		const size_t totalMatrixCount =
			static_cast<size_t>(MeshManager::m_BoneAnimationList[nCount].numAniFrame) *
			static_cast<size_t>(nFullTickCount > 0 ? nFullTickCount : 0);
		if (totalMatrixCount == 0)
			continue;

		MeshManager::m_BoneAnimationList[nCount].matAnimation =
			(LPD3DXMATRIX)malloc(totalMatrixCount * sizeof(D3DXMATRIX));
		if (MeshManager::m_BoneAnimationList[nCount].matAnimation == nullptr)
			continue;

		// This is used on characters animation/bone read. (ch01/02)
		if (nCount == 0 || nCount == 1)
		{
			MeshManager::m_BoneAnimationList[nCount].matQuaternion =
				(LPD3DXQUATERNION)malloc(totalMatrixCount * sizeof(D3DXQUATERNION));
		}

		dwFileIndex = 0;
		int nOffset = 0;

		// This loop is related with weapon animations
		for (size_t nFI = 0; nFI < MeshManager::m_BoneAnimationList[nCount].numAniTypeCount; ++nFI)
		{
			snprintf(
				szTemp,
				sizeof(szTemp),
				"%s%04d.ani",
				MeshManager::m_BoneAnimationList[nCount].szAniName,
				m_stValidAniList[nCount][nFI].nI + 1);
			handle = _open(szTemp, _O_BINARY, 0);

			if (handle < 0)
				continue;

			unsigned int buffer = 0;
			_read(handle, &buffer, 4);
			_read(handle, &MeshManager::m_BoneAnimationList[nCount].numAniFrame, 4);
			if (dwFileIndex < 186)
				MeshManager::m_BoneAnimationList[nCount].numAniCut[dwFileIndex] = buffer;

			const size_t clipMatrices =
				static_cast<size_t>(MeshManager::m_BoneAnimationList[nCount].numAniFrame) *
				static_cast<size_t>(buffer);
			if (static_cast<size_t>(nOffset) + clipMatrices <= totalMatrixCount && clipMatrices > 0)
			{
				_read(
					handle,
					&MeshManager::m_BoneAnimationList[nCount].matAnimation[nOffset],
					static_cast<unsigned int>(clipMatrices * sizeof(D3DXMATRIX)));

				if ((nCount == 0 || nCount == 1) &&
					MeshManager::m_BoneAnimationList[nCount].matQuaternion != nullptr)
				{
					tmclient_assets_quat_batch_from_matrices(
						reinterpret_cast<const float*>(
							&MeshManager::m_BoneAnimationList[nCount].matAnimation[nOffset]),
						reinterpret_cast<float*>(
							&MeshManager::m_BoneAnimationList[nCount].matQuaternion[nOffset]),
						clipMatrices);
				}
			}

			nOffset += static_cast<int>(clipMatrices);
			_close(handle);

			const auto writeAniSlot = [&](int cls, int wpn, int mot, short val) {
				if (cls >= 0 && cls < MAX_ANI_CLASS &&
					wpn >= 0 && wpn < MAX_ANI_TYPE &&
					mot >= 0 && mot < MAX_ANI_MOTION)
				{
					MeshManager::m_sAnimationArray[cls][wpn][mot] = val;
				}
			};

			if (nCount == 0 || nCount == 1)
			{
				int nArrayIndex = m_stValidAniList[nCount][nFI].nI + 1;
				int nWeapon = nArrayIndex / 100 - 1;
				int nAnimation = nArrayIndex % 100 - 1;
				writeAniSlot(nCount, nWeapon, nAnimation, static_cast<short>(dwFileIndex));

				// TK-BM
				if (nCount == 0 && nWeapon >= 0 && nWeapon < MAX_ANI_TYPE)
				{
					if (nAnimation >= 4 && nAnimation < 9)
					{
						for (int nRemainIndex = nAnimation + 1; nRemainIndex < 10; ++nRemainIndex)
							MeshManager::m_sAnimationArray[nCount][nWeapon][nRemainIndex] = MeshManager::m_sAnimationArray[nCount][nWeapon][nAnimation];
					}
					if (nAnimation >= 25 && nAnimation < 29)
					{
						for (int nRemainIndex = nAnimation + 1; nRemainIndex < 30; ++nRemainIndex)
							MeshManager::m_sAnimationArray[nCount][nWeapon][nRemainIndex] = MeshManager::m_sAnimationArray[nCount][nWeapon][nAnimation];
					}
					if (nWeapon >= 12)
					{
						MeshManager::m_sAnimationArray[0][nWeapon][11] = MeshManager::m_sAnimationArray[nCount][11][11];
						MeshManager::m_sAnimationArray[0][nWeapon][12] = MeshManager::m_sAnimationArray[nCount][11][12];
						MeshManager::m_sAnimationArray[0][nWeapon][14] = MeshManager::m_sAnimationArray[nCount][11][14];
					}
					if (nArrayIndex == 138)
					{
						for (int nAniTypeNum = 1; nAniTypeNum < 60; ++nAniTypeNum)
						{
							for (int nAniMotionNum = 0; nAniMotionNum < 56; ++nAniMotionNum)
								MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
						}
					}
				}
				else if (nCount == 1 && nWeapon >= 0 && nWeapon < MAX_ANI_TYPE)
				{
					if (nAnimation >= 4 && nAnimation < 9)
					{
						for (int nRemainIndex = nAnimation + 1; nRemainIndex < 10; ++nRemainIndex)
							MeshManager::m_sAnimationArray[nCount][nWeapon][nRemainIndex] = MeshManager::m_sAnimationArray[nCount][nWeapon][nAnimation];
					}
					if (nAnimation >= 25 && nAnimation < 29)
					{
						for (int nRemainIndex = nAnimation + 1; nRemainIndex < 30; ++nRemainIndex)
							MeshManager::m_sAnimationArray[nCount][nWeapon][nRemainIndex] = MeshManager::m_sAnimationArray[nCount][nWeapon][nAnimation];
					}
					if (nWeapon == 2 && nAnimation == 4)
					{
						for (int nRemainIndex = 0; nRemainIndex < 4; ++nRemainIndex)
							MeshManager::m_sAnimationArray[nCount][nWeapon][nRemainIndex] = MeshManager::m_sAnimationArray[nCount][1][nRemainIndex];
					}
					if (nArrayIndex == 137)
					{
						for (int nAniTypeNum = 1; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
						{
							for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
								MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
						}
					}
				}
			}
			else if (nCount == 2)
			{
				int nArrayIndex = m_stValidAniList[2][nFI].nI + 1;
				int nWeapon = nArrayIndex / 100 - 1;
				int nAnimation = nArrayIndex % 100 - 1;
				writeAniSlot(2, nWeapon, nAnimation, static_cast<short>(dwFileIndex));

				if (nAnimation == 3 && nWeapon >= 0 && nWeapon < MAX_ANI_TYPE)
				{
					for (int i = 4; i < 5; ++i)
						MeshManager::m_sAnimationArray[nCount][nWeapon][i] = MeshManager::m_sAnimationArray[nCount][nWeapon][nAnimation];
				}
				if (nArrayIndex == 307)
				{
					for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
						MeshManager::m_sAnimationArray[nCount][3][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][2][nAniMotionNum];
				}
				if (nArrayIndex == 107)
				{
					for (int nAniTypeNum = 1; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
					{
						for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
							MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
					}
				}
			}
			else if (nCount == 5)
			{
				int nArrayIndex = m_stValidAniList[5][nFI].nI + 1;
				int nWeapon = nArrayIndex / 100 - 1;
				int nAnimation = nArrayIndex % 100 - 1;
				writeAniSlot(5, nWeapon, nAnimation, static_cast<short>(dwFileIndex));
				if (nArrayIndex == 111)
				{
					for (int nAniTypeNum = 1; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
					{
						for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
							MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
					}
				}
			}
			else if (nCount == 3)
			{
				int nArrayIndex = m_stValidAniList[3][nFI].nI + 1;
				int nWeapon = nArrayIndex / 100 - 1;
				int nAnimation = nArrayIndex % 100 - 1;
				writeAniSlot(3, nWeapon, nAnimation, static_cast<short>(dwFileIndex));
				if (nArrayIndex == 108)
				{
					for (int nAniTypeNum = 1; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
					{
						for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
							MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
					}
				}
			}
			else if (nCount == 4)
			{
				int nArrayIndex = m_stValidAniList[4][nFI].nI + 1;
				int nWeapon = nArrayIndex / 100 - 1;
				int nAnimation = nArrayIndex % 100 - 1;
				writeAniSlot(4, nWeapon, nAnimation, static_cast<short>(dwFileIndex));

				if (nAnimation == 3 && nWeapon >= 0 && nWeapon < MAX_ANI_TYPE)
				{
					for (int ll = 4; ll < 5; ++ll)
						MeshManager::m_sAnimationArray[nCount][nWeapon][ll] = MeshManager::m_sAnimationArray[nCount][nWeapon][nAnimation];
				}
				if (nArrayIndex == 108)
				{
					for (int nAniTypeNum = 1; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
					{
						for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
							MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
					}
				}
			}
			else if (nCount == 28 || nCount == 7)
			{
				if (m_stValidAniList[nCount][nFI].nI == 107)
				{
					for (int nAniTypeNum = 1; nAniTypeNum < MAX_ANI_TYPE; ++nAniTypeNum)
					{
						for (int nAniMotionNum = 0; nAniMotionNum < MAX_ANI_MOTION; ++nAniMotionNum)
							MeshManager::m_sAnimationArray[nCount][nAniTypeNum][nAniMotionNum] = MeshManager::m_sAnimationArray[nCount][0][nAniMotionNum];
					}
				}
			}

			if (++dwFileIndex >= MeshManager::m_BoneAnimationList[nCount].numAniTypeCount)
			{
				g_nMaxSizeOffset[nCount] = nOffset * sizeof(D3DXMATRIX);
				break;
			}
		}
	}

	fclose(fpList);
	return 1;
}

HRESULT MeshManager::RestoreDeviceObjects()
{
	return S_OK;
}

void MeshManager::ReleaseMesh()
{
	for (int nIndex = 0; nIndex < MAX_COMMON_MESH; ++nIndex)
	{
		SAFE_DELETE(m_stCommonMesh[nIndex].pMesh);
	}

	for (int nIndex = 0; nIndex < MAX_SKIN_MESH_LIST; ++nIndex)
	{
		memset(m_stSkinMeshList[nIndex].szFileName, 0, sizeof(m_stSkinMeshList[nIndex].szFileName));
		
		SAFE_DELETE(m_stSkinMeshList[nIndex].pMesh);

		if (m_stSkinMeshList[nIndex].m_pBoneMatrix != nullptr)
		{
			free(m_stSkinMeshList[nIndex].m_pBoneMatrix);
			m_stSkinMeshList[nIndex].m_pBoneMatrix = nullptr;
		}
		if (m_stSkinMeshList[nIndex].m_dwNames != nullptr)
		{
			free(m_stSkinMeshList[nIndex].m_dwNames);
			m_stSkinMeshList[nIndex].m_dwNames = nullptr;
		}
	}
}

void MeshManager::ReleaseNotUsingMesh()
{
	unsigned int dwCurrentTime = timeGetTime();
	if (m_LastLoadTime + 1200 <= dwCurrentTime)
	{
		m_LastLoadTime = dwCurrentTime;

		for (int nIndex = 0; nIndex < MAX_COMMON_MESH; ++nIndex)
		{
			if (m_stCommonMesh[nIndex].pMesh != nullptr)
			{
				if (dwCurrentTime - m_stCommonMesh[nIndex].pMesh->m_dwLastUsedTime > m_stCommonMesh[nIndex].pMesh->m_dwShowTime)
				{
					SAFE_DELETE(m_stCommonMesh[nIndex].pMesh);
				}
			}
		}
	}
}

int MeshManager::ReadObjectMask()
{
	FILE* fp = nullptr;
	fopen_s(&fp, ObjectMask_Path, "rb");

	if (fp == nullptr)
	{
		MessageBox(0, "Can't read object.bin", "ERROR", MB_OK);
		return 0;
	}

	fseek(fp, 0, SEEK_END);
	const long nFileLen = ftell(fp);
	fseek(fp, 0, SEEK_SET);
	if (nFileLen <= 0)
	{
		fclose(fp);
		MessageBox(0, "Can't read object.bin", "ERROR", MB_OK);
		return 0;
	}

	std::vector<uint8_t> raw(static_cast<size_t>(nFileLen));
	const size_t nRead = fread(raw.data(), 1, raw.size(), fp);
	fclose(fp);
	raw.resize(nRead);

	if (!tmclient_assets_decrypt_object_mask(
		raw.empty() ? nullptr : raw.data(),
		raw.size(),
		MAX_OBJECT_MASK,
		reinterpret_cast<uint8_t*>(MeshManager::m_aObjectMask)))
	{
		MessageBoxA(0, "Object.bin File Crashed", "CheckSum Error", MB_OK);
		return 0;
	}

	return 1;
}

int MeshManager::LoadCommonMesh(int nIndex, int bEffect)
{
	if (nIndex < 0 || nIndex >= MAX_COMMON_MESH)
		return 0;

	Sleep(0);

	if (m_stCommonMesh[nIndex].pMesh != nullptr)
		return 0;

#if defined(__EMSCRIPTEN__)
	if (!tm_vfs::ensure_local_or_fetch_async(m_stCommonMesh[nIndex].szFileName))
		return 0;
#endif

	m_stCommonMesh[nIndex].pMesh = new TMMesh();

	if (m_stCommonMesh[nIndex].pMesh == nullptr)
		return 0;

	if (bEffect == 1)
		m_stCommonMesh[nIndex].pMesh->m_bEffect = 1;

	if (!m_stCommonMesh[nIndex].pMesh->LoadMsa(m_stCommonMesh[nIndex].szFileName))
		m_stCommonMesh[nIndex].pMesh->m_bEffect = 0;

	return 1;
}

TMMesh* MeshManager::GetCommonMesh(int nIndex, int bEffect, DWORD showTime)
{
	if (nIndex < 0 || nIndex >= MAX_COMMON_MESH)
		return 0;

	if (m_stCommonMesh[nIndex].pMesh == nullptr)
		LoadCommonMesh(nIndex, bEffect);

	if (m_stCommonMesh[nIndex].pMesh == nullptr)
		return 0;

	if (m_stCommonMesh[nIndex].pMesh->m_bEffect != bEffect)
		m_stCommonMesh[nIndex].pMesh->m_bEffect = bEffect;

	m_stCommonMesh[nIndex].pMesh->m_dwLastUsedTime = timeGetTime();
	m_stCommonMesh[nIndex].pMesh->m_dwShowTime = showTime;
	return m_stCommonMesh[nIndex].pMesh;
}

int MeshManager::GetSkinMeshIndex(char* szSkinMeshName)
{
	if (szSkinMeshName == nullptr)
		return -1;

	for (int nIndex = 0; nIndex < MAX_SKIN_MESH_LIST; ++nIndex)
	{
		if (m_stSkinMeshList[nIndex].pMesh != nullptr)
		{
			if (!strcmp(m_stSkinMeshList[nIndex].szFileName, szSkinMeshName))
				return nIndex;
		}
	}

	return -1;
}

int MeshManager::GetAvailableSkinMeshIndex()
{
	for (int nIndex = 0; nIndex < MAX_SKIN_MESH_LIST; ++nIndex)
	{
		if (m_stSkinMeshList[nIndex].pMesh == nullptr)
			return nIndex;
	}

	return -1;
}
