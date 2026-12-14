#include "core/pch.h"
#include "core/EventTranslator.h"
#include "render/RenderDevice.h"
#include "audio/dsutil.h"
#include "audio/DirShow.h"
#include "audio/TMVideoWnd.h"
#include "render/JBlur.h"
#include "core/TimerManager.h"
#include "scene/ObjectManager.h"
#include "net/CPSock.h"
#include "core/NewApp.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "common/Basedef.h"
#include "common/tmclient_common_ffi.h"
#include "render/TMCamera.h"
#include <WinInet.h>
#include "render/TMSkinMesh.h"
#include "resources/Resource.h"
#include "entities/TMHuman.h"
#include "scene/TMFieldScene.h"
#include "scene/tmclient_session_panels_ffi.h"
#include "ui/ImGuiOverlay.h"
#include "ui/SControlContainer.h"
#if !defined(_WIN32)
#include "platform/sdl_host.h"
#if defined(__EMSCRIPTEN__)
#include <emscripten/emscripten.h>
#else
#include <thread>
#endif
#endif

const char ClassName[4] = "WYD";

namespace
{
constexpr int MAX_CLIENT_INSTANCES = 5;

BOOL CALLBACK CountClientWindowProc(HWND hwnd, LPARAM lParam)
{
	char szClass[16]{};
	if (GetClassNameA(hwnd, szClass, sizeof(szClass)) > 0 && strcmp(szClass, ClassName) == 0)
	{
		int* pCount = reinterpret_cast<int*>(lParam);
		++(*pCount);
	}
	return TRUE;
}

int CountClientWindows()
{
	int count = 0;
	EnumWindows(CountClientWindowProc, reinterpret_cast<LPARAM>(&count));
	return count;
}

void WriteRawCrashLog(const char* buf, size_t len)
{
	if (!buf || len == 0)
		return;
	if (g_hLogFile >= 0)
	{
		_write(g_hLogFile, buf, static_cast<unsigned int>(len));
		_commit(g_hLogFile);
		return;
	}
	HANDLE hFile = CreateFileA(
		LogFile_Path,
		FILE_APPEND_DATA,
		FILE_SHARE_READ | FILE_SHARE_WRITE,
		nullptr,
		OPEN_ALWAYS,
		FILE_ATTRIBUTE_NORMAL,
		nullptr);
	if (hFile != INVALID_HANDLE_VALUE)
	{
		DWORD written = 0;
		WriteFile(hFile, buf, static_cast<DWORD>(len), &written, nullptr);
		FlushFileBuffers(hFile);
		CloseHandle(hFile);
	}
}

extern "C" void WydRustPanicSink(const uint8_t* ptr, size_t len)
{
	WriteRawCrashLog(reinterpret_cast<const char*>(ptr), len);
}

LONG WINAPI WydUnhandledExceptionFilter(EXCEPTION_POINTERS* ep)
{
	char line[1024]{};
	const DWORD code = (ep && ep->ExceptionRecord) ? ep->ExceptionRecord->ExceptionCode : 0;
	const uintptr_t addr = (ep && ep->ExceptionRecord)
		? reinterpret_cast<uintptr_t>(ep->ExceptionRecord->ExceptionAddress)
		: 0;
	const uintptr_t base = reinterpret_cast<uintptr_t>(GetModuleHandleA(nullptr));
	const uintptr_t rva = (addr >= base) ? (addr - base) : addr;
	const int sceneType = g_pCurrentScene ? static_cast<int>(g_pCurrentScene->m_eSceneType) : -1;

#if defined(_M_IX86) || defined(__i386__)
	const DWORD eip = (ep && ep->ContextRecord) ? ep->ContextRecord->Eip : 0;
	const DWORD esp = (ep && ep->ContextRecord) ? ep->ContextRecord->Esp : 0;
	const DWORD ebp = (ep && ep->ContextRecord) ? ep->ContextRecord->Ebp : 0;
	const DWORD eax = (ep && ep->ContextRecord) ? ep->ContextRecord->Eax : 0;
	int n = snprintf(
		line,
		sizeof(line),
		"[WIN32 CRASH] code=0x%08lX addr=0x%08lX base=0x%08lX rva=0x%08lX eip=0x%08lX esp=0x%08lX ebp=0x%08lX eax=0x%08lX scene=%d lastPkt=0x%04X\r\n",
		static_cast<unsigned long>(code),
		static_cast<unsigned long>(addr),
		static_cast<unsigned long>(base),
		static_cast<unsigned long>(rva),
		static_cast<unsigned long>(eip),
		static_cast<unsigned long>(esp),
		static_cast<unsigned long>(ebp),
		static_cast<unsigned long>(eax),
		sceneType,
		static_cast<unsigned int>(g_usLastPacketType));
	if (n > 0)
		WriteRawCrashLog(line, static_cast<size_t>(n < static_cast<int>(sizeof(line)) ? n : sizeof(line) - 1));

	uintptr_t frame = static_cast<uintptr_t>(ebp);
	for (int depth = 0; depth < 12 && frame != 0 && (frame & 3u) == 0; ++depth)
	{
		if (IsBadReadPtr(reinterpret_cast<const void*>(frame), 2 * sizeof(uintptr_t)))
			break;
		const uintptr_t nextFrame = *reinterpret_cast<const uintptr_t*>(frame);
		const uintptr_t retAddr = *reinterpret_cast<const uintptr_t*>(frame + sizeof(uintptr_t));
		if (retAddr == 0)
			break;
		const uintptr_t retRva = (retAddr >= base) ? (retAddr - base) : retAddr;
		int fn = snprintf(
			line,
			sizeof(line),
			"  [FRAME %02d] ret=0x%08lX rva=0x%08lX\r\n",
			depth,
			static_cast<unsigned long>(retAddr),
			static_cast<unsigned long>(retRva));
		if (fn > 0)
			WriteRawCrashLog(line, static_cast<size_t>(fn < static_cast<int>(sizeof(line)) ? fn : sizeof(line) - 1));
		if (nextFrame <= frame || nextFrame - frame > 0x40000u)
			break;
		frame = nextFrame;
	}
#else
	int n = snprintf(
		line,
		sizeof(line),
		"[WIN32 CRASH] code=0x%08lX addr=0x%p base=0x%p rva=0x%p scene=%d lastPkt=0x%04X\r\n",
		static_cast<unsigned long>(code),
		reinterpret_cast<void*>(addr),
		reinterpret_cast<void*>(base),
		reinterpret_cast<void*>(rva),
		sceneType,
		static_cast<unsigned int>(g_usLastPacketType));
	if (n > 0)
		WriteRawCrashLog(line, static_cast<size_t>(n < static_cast<int>(sizeof(line)) ? n : sizeof(line) - 1));
#endif
	return EXCEPTION_EXECUTE_HANDLER;
}
}

NewApp::NewApp()
{
	m_hWnd = 0;
	m_bActive = 0;
	m_dwScreenWidth = 800;
	m_dwScreenHeight = 600;
	m_pRenderDevice = 0;
	m_pSoundManager = 0;
	m_pAviPlayer = 0;
	m_pBGMManager = 0;
	m_pEventTranslator = 0;
	m_pTimerManager = 0;
	m_pObjectManager = 0;
	m_pSocketManager = 0;
	g_pApp = this;
	BASE_InitModuleDir();
	BASE_InitializeHitRate();
	BASE_ReadMessageBin();
	LOG_INITIALIZELOG(LogFile_Path);
	sprintf(m_strWindowTitle, GameWindow_Title);
	m_Winstate = 1;
	china_bWrite = 0;
	china_Playtime = -1;
	m_binactive = 1;
}

NewApp::~NewApp()
{
	if (m_bwFullScreen && m_pRenderDevice)
		m_pRenderDevice->RestoreWindowMode();

	LOG_FINALIZELOG();
}

void InitServerName2()
{
	memset(g_szServerName, 0, sizeof(g_szServerName));
	FILE* fpBin = nullptr;
	fopen_s(&fpBin, ServerName2_Path, "rb");
	if (fpBin)
	{
		fread(g_szServerName, sizeof(g_szServerName), 1u, fpBin);
		fclose(fpBin);
	}
}

LRESULT CALLBACK WndProc(HWND hWnd, UINT message, WPARAM wParam, LPARAM lParam)
{
	return g_pApp->MsgProc(hWnd, message, wParam, lParam);
}

HRESULT NewApp::Initialize(HINSTANCE hInstance, int nFull)
{
	m_dwColorBit = 16;
	m_bwFullScreen = nFull;
	g_hInstance = hInstance;
	m_dwScreenWidth = 800;
	m_dwScreenHeight = 600;
	m_nSound = 0;
	BASE_InitEffectString();

	uint8_t rawCfgBytes[sizeof(SaveUpdatAndConfig)]{};
	size_t nCfgBytesRead = 0;

	FILE* fp = nullptr;
	fopen_s(&fp, ConfigFile_Path, "rb");
	if (fp)
	{
		nCfgBytesRead = fread(rawCfgBytes, 1, sizeof(rawCfgBytes), fp);
		fclose(fp);
		fp = nullptr;
	}

	TmW11AppConfig w11Cfg{};
	tmclient_w11_decode_app_config(
		rawCfgBytes,
		(nCfgBytesRead == sizeof(rawCfgBytes)) ? nCfgBytesRead : 0,
		nFull,
		&w11Cfg);

	g_bHideEffect = 0;
	g_bHideSkillBuffEffect = 0;
	g_bHideSkillBuffEffect2 = 0;

	m_nSound = w11Cfg.sound_level;
	m_nMusic = w11Cfg.music_level;
	g_nPlayDemo = w11Cfg.play_demo;
	m_bwFullScreen = w11Cfg.fullscreen;
	g_nKeyType = w11Cfg.key_type;
	m_nCameraView = 1;
	g_UIVer = 2;
	D3DDevice::m_bDxt = w11Cfg.dxt_enabled;
	RenderDevice::m_bCameraRot = w11Cfg.camera_rot;
	D3DDevice::m_nMipMap = 30;
	RenderDevice::m_nBright = w11Cfg.bright;
	TMSkinMesh::m_nSmooth = 1;

	SCursor::m_nCursorType = w11Cfg.cursor_type;
	if (w11Cfg.cursor_type == 2)
	{
		SCursor::m_hCursor1 = LoadCursor(hInstance, MAKEINTRESOURCE(IDC_CURSOR1));
		SCursor::m_hCursor2 = LoadCursor(hInstance, MAKEINTRESOURCE(IDC_CURSOR2));
		if (SCursor::m_hCursor1)
			SetCursor(SCursor::m_hCursor1);
	}

	m_dwScreenWidth = w11Cfg.screen_width;
	m_dwScreenHeight = w11Cfg.screen_height;
	m_dwColorBit = w11Cfg.color_bit;
	if (!CheckResolution(m_dwScreenWidth, m_dwScreenHeight, m_dwColorBit))
	{
		tmclient_w11_resolve_resolution(2, &m_dwScreenWidth, &m_dwScreenHeight, &m_dwColorBit);
	}

#if !defined(_WIN32)
	if (tm_host::window_width() > 0 && tm_host::window_height() > 0)
	{
		m_dwScreenWidth = static_cast<unsigned int>(tm_host::window_width());
		m_dwScreenHeight = static_cast<unsigned int>(tm_host::window_height());
	}
#endif

	if (m_dwScreenWidth <= 640)
		RenderDevice::m_nFontSize = 10;
	else if (m_dwScreenWidth <= 800)
		RenderDevice::m_nFontSize = 12;
	else if (m_dwScreenWidth <= 1024)
		RenderDevice::m_nFontSize = 14;
	else if (m_dwScreenWidth <= 1280)
		RenderDevice::m_nFontSize = 18;
	else if (m_dwScreenWidth <= 1440)
		RenderDevice::m_nFontSize = 20;
	else
		RenderDevice::m_nFontSize = 22;

	RenderDevice::m_nFontTextureSize = (m_dwScreenWidth >= 1280) ? 1024 : 512;
	RenderDevice::m_nFontTextureSizeY = RenderDevice::m_nFontTextureSize / 8;
	InitServerName2();
	InitServerName();

	if (m_hWnd == nullptr)
	{
#if !defined(_WIN32)
		if (!tm_host::create_window(m_strWindowTitle, static_cast<int>(m_dwScreenWidth), static_cast<int>(m_dwScreenHeight), m_bwFullScreen != 0))
			return 0;
		m_hWnd = static_cast<HWND>(tm_host::sdl_window());
#else
		WNDCLASS wndClass;
		wndClass.style = 8;
		wndClass.lpfnWndProc = WndProc;
		wndClass.cbClsExtra = 0;
		wndClass.cbWndExtra = 0;
		wndClass.hInstance = hInstance;
		wndClass.hIcon = LoadIcon(hInstance, MAKEINTRESOURCE(IDI_TMPROJECT));
		wndClass.hCursor = LoadCursor(nullptr, IDC_ARROW);
		wndClass.hbrBackground = (HBRUSH)GetStockObject(4);
		wndClass.lpszMenuName = 0;
		wndClass.lpszClassName = ClassName;

		RegisterClass(&wndClass);

		DWORD dwCreationFlags = 0;

		if (m_bwFullScreen)
			dwCreationFlags = 0x80000000;
		else
			dwCreationFlags = 0x0CA0000; // check what flag is this

		m_dwWindowStyle = dwCreationFlags | 0x10000000;

		RECT rc;
		SetRect(&rc, 0, 0, m_dwScreenWidth, m_dwScreenHeight);
		AdjustWindowRect(&rc, m_dwWindowStyle, 0);

		int nWinW = rc.right - rc.left;
		int nWinH = rc.bottom - rc.top;
		int nWinX = 0;
		int nWinY = 0;
		if (!m_bwFullScreen)
		{
			int nExisting = CountClientWindows();
			if (nExisting > 0)
			{
				int nMaxX = GetSystemMetrics(SM_CXSCREEN) - nWinW;
				int nMaxY = GetSystemMetrics(SM_CYSCREEN) - nWinH;
				nWinX = nExisting * 28;
				nWinY = nExisting * 28;
				if (nMaxX > 0 && nWinX > nMaxX)
					nWinX = nMaxX;
				if (nMaxY > 0 && nWinY > nMaxY)
					nWinY = nMaxY;
			}
		}

		m_hWnd = CreateWindowEx(
			0,
			ClassName,
			m_strWindowTitle,
			m_dwWindowStyle,
			nWinX,
			nWinY,
			nWinW,
			nWinH,
			0,
			0,
			hInstance,
			0);
#endif
	}

	hWndMain = m_hWnd;

	if (!BASE_InitializeBaseDef())
	{
		MessageBoxA(m_hWnd, "Initialize Data Failed", "Error", 0);
		LOG_WRITELOGSTRING("Initialize Data Failed\r\n");
		return 0;
	}

	ReadItemicon();
	ReadItemName();
	ReadUIString();
	BASE_ReadItemPrice();

	m_pAviPlayer = new TMVideoWnd(m_bwFullScreen);

	if (m_pAviPlayer != nullptr)
	{
		if (!m_pAviPlayer->OpenClip(VideoClipFile_Path))
		{
			SAFE_DELETE(m_pAviPlayer);
		}
	}

	memset(g_pItemHelp, 0, sizeof(g_pItemHelp));
	char szItemHelpFile[128];
	sprintf(szItemHelpFile, ItemHelp_Path);

	MixHelp();

	fopen_s(&fp, szItemHelpFile, "rt");

	if (fp == nullptr)
	{
		MessageBoxA(m_hWnd, "Can't open itemhelp.dat", "Error", 0);
		return 0;
	}

	ReadItemHelpStream(fp, g_pItemHelp, MAX_ITEMLIST);

	fclose(fp);

	if (m_pAviPlayer)
		return 1;
	else
		return InitDevice();

	return 0;
 }

HRESULT NewApp::InitDevice()
{
	m_pRenderDevice = new RenderDevice(m_dwScreenWidth, m_dwScreenHeight, m_dwColorBit, m_bwFullScreen);

	if (m_bwFullScreen)
		m_pRenderDevice->SetWindowedFullScreen();

	if (!m_pRenderDevice->Initialize(m_hWnd))
	{
		MessageBoxA(m_hWnd, "Initialize Render Failed.", "Error", 0);
		LOG_WRITELOGSTRING("Initialize Render Failed\r\n");
		// todo: release the m_prenderdevice?
		return 0;
	}

	ImGuiOverlay::Initialize(m_hWnd, m_pRenderDevice->m_pd3dDevice);

	if (m_nSound > 0)
	{
		InitMusicList();

		m_pSoundManager = new CSoundManager();

		if (FAILED(m_pSoundManager->Initialize(m_hWnd, 2, 2, 0x5622, 0x10)))
		{
			LOG_WRITELOG("Initialize Sound Failed\r\n");
			SAFE_DELETE(m_pSoundManager);
		}

		if (m_pSoundManager != nullptr)
		{
			m_pSoundManager->SetSoundVolume(tmclient_w11_sound_volume_db(m_nSound));
			m_pSoundManager->LoadSoundData();
		}
	}

	if (m_nMusic > 0)
	{
		m_pBGMManager = new DS_SOUND_MANAGER(1, tmclient_w11_bgm_volume_db(m_nMusic));
		g_pApp->m_pBGMManager->SetVolume(0, g_pApp->m_pBGMManager->m_lBGMVolume);
	}

	m_pEventTranslator = new EventTranslator();
	if (!m_pEventTranslator->Initialize(m_hWnd))
	{
		LOG_WRITELOG("Initialize Interface Failed");
		return 0;
	}

	if (!m_pEventTranslator->InitializeIME())
	{
		LOG_WRITELOG("Initialize IME Failed");
		return 0;
	}

	m_pTimerManager = new TimerManager();

	m_pObjectManager = new ObjectManager();
	if (m_pObjectManager != nullptr)
	{
		m_pObjectManager->InvalidateDeviceObjects();
		m_pObjectManager->RestoreDeviceObjects();
	}

	if (m_pTimerManager != nullptr)
		m_pTimerManager->StartTimer();

	m_pSocketManager = new CPSock();

	if (!m_pSocketManager->WSAInitialize())
	{
		LOG_WRITELOG("Initialize Socket Failed");
		return 0;
	}
	g_pSocketManager = m_pSocketManager;
	g_LoginSocket = new CPSock();
	g_pTimerManager->SetServerTime(0);

	m_bActive = 1;

	D3DDevice::m_nMipMap = tmclient_w11_adjust_mipmap_vram(
		m_pRenderDevice->m_pd3dDevice->GetAvailableTextureMem(),
		D3DDevice::m_nMipMap);

	m_pBlur = new JBlur();

	return m_pBlur->InitObject() != 0;
}

void NewApp::InitServerName()
{
	int nTempList[11];
	memset(g_szServerNameList, 0, sizeof(g_szServerNameList));
	memset(g_nServerCountList, 0, sizeof(g_nServerCountList));
	memset(nTempList, 0, sizeof(nTempList));

	FILE* fpBin = nullptr;
	fopen_s(&fpBin, ServerName_Path, "rb");
	if (fpBin)
	{
		fread(g_szServerNameList, 1, sizeof(g_szServerNameList), fpBin);
		fread(g_nServerCountList, 1, sizeof(g_nServerCountList), fpBin);
		fclose(fpBin);
	}
}

void NewApp::InitMusicList()
{
	FILE* fp = nullptr;
	fopen_s(&fp, MusicConfig_Path, "rt");

	if (fp == nullptr)
		return;

	char szTemp1[256]{};
	for (int i = 0; i < 15 && fgets(szTemp1, sizeof(szTemp1), fp); ++i)
	{
		char szTemp2[256]{};
		tmclient_w11_trim_music_line(
			reinterpret_cast<const uint8_t*>(szTemp1),
			strlen(szTemp1),
			reinterpret_cast<uint8_t*>(szTemp2),
			sizeof(szTemp2));

		snprintf(DS_SOUND_MANAGER::m_szMusicPath[i], sizeof(DS_SOUND_MANAGER::m_szMusicPath[i]), "%s", szTemp2);
	}

	fclose(fp);

	snprintf(DS_SOUND_MANAGER::m_szMusicPathOrigin[14], sizeof(DS_SOUND_MANAGER::m_szMusicPathOrigin[14]), "%s", DSSound_1_Path);
	snprintf(DS_SOUND_MANAGER::m_szMusicPathOrigin[13], sizeof(DS_SOUND_MANAGER::m_szMusicPathOrigin[13]), "%s", DSSound_2_Path);
}

HRESULT NewApp::Finalize()
{
	for (int nCount = 0; nCount < 100; ++nCount)
	{
		if (MeshManager::m_BoneAnimationList[nCount].pBone)
		{
			free(MeshManager::m_BoneAnimationList[nCount].pBone);
			MeshManager::m_BoneAnimationList[nCount].pBone = nullptr;
		}
		if (MeshManager::m_BoneAnimationList[nCount].matAnimation)
		{
			free(MeshManager::m_BoneAnimationList[nCount].matAnimation);
			MeshManager::m_BoneAnimationList[nCount].matAnimation = nullptr;
		}
		if (MeshManager::m_BoneAnimationList[nCount].matQuaternion)
		{
			free(MeshManager::m_BoneAnimationList[nCount].matQuaternion);
			MeshManager::m_BoneAnimationList[nCount].matQuaternion = nullptr;
		}
	}

	ImGuiOverlay::Shutdown();
	SAFE_DELETE(g_pObjectManager);
	m_pObjectManager = nullptr;
	SAFE_DELETE(m_pTimerManager);
	SAFE_DELETE(m_pRenderDevice);
	SAFE_DELETE(m_pSoundManager);
	SAFE_DELETE(m_pSocketManager);
	SAFE_DELETE(m_pBGMManager);
	SAFE_DELETE(m_pAviPlayer);
	SAFE_DELETE(m_pEventTranslator);

	g_pSocketManager = nullptr;
	if (m_hBMBtnBG)
	{
		DeleteObject(m_hBMBtnBG);
		m_hBMBtnBG = nullptr;
	}

	return 1;
}

#if defined(__EMSCRIPTEN__)
namespace
{
struct EmLoopCtx
{
	NewApp* app;
	bool (*step)(NewApp*, bool);
};
EmLoopCtx g_em_loop_ctx{};
} // namespace

extern "C" EMSCRIPTEN_KEEPALIVE void tm_web_background_tick()
{
	if (g_em_loop_ctx.app && g_em_loop_ctx.step && !tm_host::should_quit())
	{
		g_em_loop_ctx.step(g_em_loop_ctx.app, false);
	}
}
#endif

DWORD NewApp::Run()
{
#if !defined(_WIN32)
	auto step_one_frame = [](NewApp* app, bool do_render) -> bool {
		static bool s_in_step = false;
		if (s_in_step)
			return true;
		if (!app || tm_host::should_quit())
			return false;
		s_in_step = true;
		struct StepGuard { bool& f; ~StepGuard() { f = false; } } guard{ s_in_step };

		tm_host::pump_events();
		if (tm_host::should_quit())
			return false;

		if (app->m_bActive == 1)
		{
			unsigned int dwServerTime = app->m_pTimerManager->GetServerTime();
			if (do_render)
			{
				app->m_pEventTranslator->ReadInputEventData();
				app->m_pEventTranslator->CameraEventData();
			}
			app->m_pObjectManager->FrameMove(dwServerTime);

			if (do_render && (app->m_pAviPlayer == nullptr || (app->m_pAviPlayer != nullptr && app->m_pAviPlayer->m_psCurrent != PLAYSTATE::Running)))
			{
				app->RenderScene();
			}
			if (do_render &&
				(app->m_pAviPlayer == nullptr || (app->m_pAviPlayer != nullptr && app->m_pAviPlayer->m_psCurrent != PLAYSTATE::Running)) &&
				app->m_pRenderDevice->m_pMeshManager == nullptr)
			{
				if (!app->m_pRenderDevice->InitMeshManager())
				{
					MessageBoxA(app->m_hWnd, "Game data crashed. Install game again.", "Error", MB_SYSTEMMODAL);
					PostMessageA(app->m_hWnd, WM_CLOSE, 0, 0);
				}
				SAFE_DELETE(app->m_pAviPlayer);
				app->m_pObjectManager->SetCurrentState(ObjectManager::TM_GAME_STATE::TM_SELECTSERVER_STATE);
			}
			if (app->m_pObjectManager->m_bCleanUp)
				app->m_pObjectManager->CleanUp();
		}
		return true;
	};

#if defined(__EMSCRIPTEN__)
	g_em_loop_ctx.app = this;
	g_em_loop_ctx.step = +step_one_frame;
	emscripten_set_main_loop_arg(
		[](void* arg) {
			auto* ctx = static_cast<EmLoopCtx*>(arg);
			if (!ctx->step(ctx->app, true))
				emscripten_cancel_main_loop();
		},
		&g_em_loop_ctx,
		0,
		0);
	return 0;
#else
	int frameCount = 0;
	const int maxSmoke = tm_host::smoke_max_frames();
	while (step_one_frame(this, true))
	{
		++frameCount;
		if (maxSmoke > 0 && frameCount >= maxSmoke)
		{
			std::fprintf(stderr, "[tm_host] smoke-frames=%d reached cleanly (scene=%d)\n",
			             frameCount, g_pCurrentScene ? static_cast<int>(g_pCurrentScene->m_eSceneType) : -1);
			break;
		}
		std::this_thread::sleep_for(std::chrono::milliseconds(1));
	}
	// Guarantee WebGPU surface/device & scene teardown happens before SDL_DestroyWindow/SDL_Quit
	Finalize();
	return 0;
#endif
#else
	HACCEL hAccel = LoadAccelerators(0, MAKEINTRESOURCE(IDC_TMPROJECT));

	MSG msg;
	PeekMessage(&msg, 0, 0, 0, 0);
	while (msg.message != WM_QUIT)
	{
		int bGotMsg = 0;
		if (!m_bActive)
			bGotMsg = GetMessage(&msg, 0, 0, 0);
		else
			bGotMsg = PeekMessage(&msg, 0, 0, 0, PM_REMOVE);

		if (bGotMsg == 1)
		{
			if (!hAccel || !m_hWnd || TranslateAccelerator(m_hWnd, hAccel, &msg) == 0)
			{
				TranslateMessage(&msg);
				DispatchMessage(&msg);
			}
		}
		else
		{
			if (m_bActive == 1)
			{
				unsigned int dwServerTime = m_pTimerManager->GetServerTime();

				m_pEventTranslator->ReadInputEventData();
				m_pEventTranslator->CameraEventData();

				m_pObjectManager->FrameMove(dwServerTime);

				if (g_dwStartPlayTime != 0 && g_dwPausedTime == 0)
				{
					if (g_nDumpPacketSize > g_nCurrentPos)
					{
						unsigned int dwTermTime = 0;
						memcpy((char*)&dwTermTime, &g_pDumpPacket[g_nCurrentPos], 4);
						if (dwServerTime > g_dwStartPlayTime + dwTermTime)
						{
							g_nCurrentPos += 4;
							MSG_STANDARD* pStd = (MSG_STANDARD*)&g_pDumpPacket[g_nCurrentPos];
							m_pObjectManager->OnPacketEvent(
								*(unsigned short*)&g_pDumpPacket[g_nCurrentPos + 4],
								&g_pDumpPacket[g_nCurrentPos]);
							g_nCurrentPos += pStd->Size;
						}
					}
					else
					{
						g_dwStartPlayTime = 0;
						g_pCurrentScene->m_pMessagePanel->SetMessage("End Replay", 4000);
						g_pCurrentScene->m_pMessagePanel->SetVisible(1, 1);
						g_pCurrentScene->m_pMyHuman->m_cHide = 0;
					}
				}
				if (m_pAviPlayer == nullptr || (m_pAviPlayer != nullptr && m_pAviPlayer->m_psCurrent != PLAYSTATE::Running))
				{
					RenderScene();
				}
				if ((m_pAviPlayer == nullptr || (m_pAviPlayer != nullptr && m_pAviPlayer->m_psCurrent != PLAYSTATE::Running)) &&
					m_pRenderDevice->m_pMeshManager == nullptr)
				{
					if (!m_pRenderDevice->InitMeshManager())
					{
						MessageBoxA(m_hWnd, "Game data crashed. Install game again.", "Error", MB_SYSTEMMODAL);
						PostMessageA(m_hWnd, WM_CLOSE, 0, 0);
					}

					SAFE_DELETE(m_pAviPlayer);

					m_pObjectManager->SetCurrentState(ObjectManager::TM_GAME_STATE::TM_SELECTSERVER_STATE);
				}
				if (m_pObjectManager->m_bCleanUp)
					m_pObjectManager->CleanUp();
			}
		}		
	}

	if (hAccel)
		DestroyAcceleratorTable(hAccel);

	return msg.wParam;
#endif
}

void NewApp::OnCreate(HWND hWnd, DWORD wParam, int lParam)
{
	m_hBMBtnBG = LoadBitmap(g_hInstance, (LPCSTR)0xAB);
}

HRESULT NewApp::RenderScene()
{
	HRESULT hr = m_pRenderDevice->m_pd3dDevice->TestCooperativeLevel();
	if (FAILED(hr) && hr == D3DERR_DEVICELOST)
		return 1;

	m_pRenderDevice->SetViewPort(0, 0, m_dwScreenWidth, m_dwScreenHeight);

	m_pRenderDevice->Lock(1);

	TMCamera* pCamera = m_pObjectManager->m_pCamera;
	TMVector3 vecLookAt = pCamera->GetCameraLookatPos();

	m_pRenderDevice->SetViewVector(pCamera->m_cameraPos, vecLookAt);
	m_pRenderDevice->SetRenderStateBlock(1);
	m_pObjectManager->RenderObject();
	m_pRenderDevice->SetRenderStateBlock(3);
	m_pObjectManager->RenderControl();
	m_pRenderDevice->Unlock(1);

	if (g_pTextureManager)
		g_pTextureManager->ReleaseNotUsingTexture();
	if (g_pMeshManager)
		g_pMeshManager->ReleaseNotUsingMesh();

	return 1;
}

void NewApp::SetObjectManager(ObjectManager* pManager)
{
	m_pObjectManager = pManager;
	g_pObjectManager = m_pObjectManager;
}

EventTranslator* NewApp::GetEventTranslator()
{
	return m_pEventTranslator;
}

HWND NewApp::GetSafeHwnd()
{
	return m_hWnd;
}

void NewApp::SwitchWebBrowserState(int nEmptyCargo)
{
}

void NewApp::SwitchWebBoard()
{
}

DWORD NewApp::GetHttpRequest(char* httpname, char* Request, int MaxBuffer)
{
	if (!Request || MaxBuffer <= 0)
		return 0;

	HINTERNET m_Session = InternetOpen("DerustClient/1.0", 0, 0, 0, 0);
	if (!m_Session)
		return 0;

	HINTERNET hHttpFile = InternetOpenUrl(m_Session, httpname, 0, 0, 0x4000000, 0);

	if (hHttpFile)
	{
		DWORD dwBytesRead = 0;
		InternetReadFile(hHttpFile, Request, MaxBuffer - 1, &dwBytesRead);
		InternetCloseHandle(hHttpFile);
		if (dwBytesRead >= static_cast<DWORD>(MaxBuffer))
			dwBytesRead = static_cast<DWORD>(MaxBuffer - 1);
		Request[dwBytesRead] = 0;
		InternetCloseHandle(m_Session);
		return 1;
	}
	else
	{
		GetLastError();
		InternetCloseHandle(m_Session);
	}

	return 0;
}

void NewApp::MixHelp()
{
	memset(g_pItemMixHelp, 0, sizeof(g_pItemMixHelp));
	char szItemHelpFile[128];
	sprintf(szItemHelpFile, MixHelp_Path);

	FILE* fp = nullptr;
	fopen_s(&fp, szItemHelpFile, "rt");

	if (fp == nullptr)
		return;

	ReadMixHelpStream(fp, g_pItemMixHelp, 11500);

	fclose(fp);
}

int NewApp::BASE_Initialize_NewServerList()
{
	return 1;
}

void NewApp::InitServerNameMR()
{
}

HRESULT NewApp::MsgProc(HWND hWnd, DWORD uMsg, DWORD wParam, int lParam)
{
	ImGuiOverlay::WndProc(hWnd, uMsg, wParam, lParam);

	switch (uMsg)
	{
	case WM_SETCURSOR:
			return 0;
	case WM_MOUSEMOVE:
	case WM_LBUTTONUP:
	case WM_RBUTTONUP:
	{
		if (SCursor::m_nCursorType == 0)
		{
			SetCursor(0);
		}
		else if (SCursor::m_nCursorType == 2 && g_pCursor)
		{
			if (g_pCursor->m_GCPanel.nTextureIndex == 0)
				SetCursor(SCursor::m_hCursor1);
			else if(g_pCursor->m_GCPanel.nTextureIndex == 1)
				SetCursor(SCursor::m_hCursor2);
		}

		if (g_pCursor != nullptr)
			g_pCursor->SetPosition(LOWORD(lParam), HIWORD(lParam));

		if (m_pEventTranslator != nullptr && !ImGuiOverlay::WantCaptureMouse())
			m_pEventTranslator->OnMouseEvent(uMsg, wParam, LOWORD(lParam), HIWORD(lParam));		
	}
	break;
	case WM_DRAWITEM:
	{
		LPDRAWITEMSTRUCT lpdis = (LPDRAWITEMSTRUCT)lParam;
		HDC hdcMem = CreateCompatibleDC(lpdis->hDC);

		HBITMAP hOldBitMap = nullptr;
		hOldBitMap = (HBITMAP)SelectObject(hdcMem, m_hBMBtnBG);

		StretchBlt(
			lpdis->hDC,
			lpdis->rcItem.left,
			lpdis->rcItem.top,
			lpdis->rcItem.right - lpdis->rcItem.left,
			lpdis->rcItem.bottom - lpdis->rcItem.top,
			hdcMem,
			0,
			0,
			86,
			21,
			0x0CC0020);

		SelectObject(hdcMem, hOldBitMap);
		DeleteDC(hdcMem);
	}
	break;
	case WM_INPUTLANGCHANGE:
	{
		char szDesc[256]{};
		GetKeyboardLayoutName(szDesc);

		if (!strncmp(szDesc, "0000", 4))
		{
			if (g_pCurrentScene != nullptr)
			{
				static_cast<TMFieldScene*>(g_pCurrentScene)->m_pAlphaNative->SetText((char*)"EN", 0);
				static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextIMEDesc->SetVisible(0);
			}
		}
		else if (m_pEventTranslator != nullptr)
		{
			if (g_pCurrentScene->m_pControlContainer->m_pFocusControl != nullptr &&
				g_pCurrentScene->m_pControlContainer->m_pFocusControl->m_eCtrlType == CONTROL_TYPE::CTRL_TYPE_EDITABLETEXT)
			{
				m_pEventTranslator->SetIMENative();
				int bNative = m_pEventTranslator->IsNative();

				if (g_pCurrentScene != nullptr)
				{
					if (bNative != 0)
					{
						static_cast<TMFieldScene*>(g_pCurrentScene)->m_pAlphaNative->SetText((char*)"Ch", 0);
						HKL hkl = GetKeyboardLayout(0);

						char dst[256]{};
						ImmGetDescription(hkl, dst, 256);

						static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextIMEDesc->SetText(dst, 0);
						static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextIMEDesc->SetSize((float)(strlen(dst) * 8), 16.0f);
						static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextIMEDesc->SetVisible(1);
					}
					else
					{
						static_cast<TMFieldScene*>(g_pCurrentScene)->m_pAlphaNative->SetText((char*)"EN", 0);
						static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextIMEDesc->SetVisible(0);
					}
				}

				if (!strcmp(static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextIMEDesc->GetText(), "\xCE"))
					SendMessage(hWnd, 0x281, 0, -1073741809);
				else
					SendMessage(hWnd, 0x281u, 0, -1);
			}
		}
	}
	break;
	case WM_KEYDOWN:
	{
		if (m_pAviPlayer != nullptr && m_pAviPlayer->m_psCurrent == PLAYSTATE::Running)
		{
			m_pAviPlayer->CloseClip();
			SAFE_DELETE(m_pAviPlayer);
			InitDevice();
		}

		if (m_pEventTranslator == nullptr)
			break;

		// Quando um campo de texto do Dear ImGui esta ativo (ex.: busca no Teleporte),
		// consome as teclas de digitacao sem acionar hotkeys ou o chat do jogo.
		if (ImGuiOverlay::WantTextInput() && wParam != VK_F5 && wParam != VK_ESCAPE)
			break;

		WORD sVal = GetKeyState(VK_CONTROL);
		m_pEventTranslator->m_bCtrl = (int)sVal >> 8 > 0;
		WORD sVal2 = GetKeyState(VK_SHIFT);
		m_pEventTranslator->m_bShift = (int)sVal2 >> 8 > 0;

		if (wParam != VK_CONTROL && g_pCurrentScene != nullptr)
		{
			const int32_t accelCmd = tmclient_w11_resolve_ctrl_accel(static_cast<uint32_t>(wParam), m_pEventTranslator->m_bCtrl);
			if (accelCmd != 0)
			{
				g_pCurrentScene->OnAccel(accelCmd);
				break;
			}
		}

		m_pEventTranslator->OnKeyDown(wParam);
	}
	break;
	case WM_KEYUP:
	{
		if (m_pEventTranslator == nullptr)
			break;

		// Quando um campo de texto do Dear ImGui esta ativo (ex.: busca no Teleporte),
		// consome as teclas de digitacao sem acionar hotkeys ou o chat do jogo.
		if (ImGuiOverlay::WantTextInput() && wParam != VK_F5 && wParam != VK_ESCAPE)
			break;

		if (wParam == VK_SNAPSHOT)
			m_pRenderDevice->CaptureScreen();

		WORD sVal = GetKeyState(VK_CONTROL);
		m_pEventTranslator->m_bCtrl = (int)sVal >> 8 > 0;
		WORD sVal2 = GetKeyState(VK_SHIFT);
		m_pEventTranslator->m_bShift = (int)sVal2 >> 8 > 0;

		m_pEventTranslator->OnKeyUp(wParam);
	}
	break;
	case WM_CHAR:
	{
		if (m_pEventTranslator != nullptr && !m_pEventTranslator->m_bCtrl && !ImGuiOverlay::WantTextInput())
			m_pEventTranslator->OnChar(static_cast<char>(wParam), static_cast<char>(lParam));
	}
	break;
	case WM_SYSKEYDOWN:
	{
		if (wParam == VK_MENU)
		{
			if (!g_nKeyType && m_pEventTranslator != nullptr)
				m_pEventTranslator->m_bAlt = 1;
		}
		else if (wParam == VK_F10 && m_pEventTranslator != nullptr)
		{
			m_pEventTranslator->OnKeyDown(VK_F10);
		}
	}
	break;
	case WM_SYSKEYUP:
	{
		if (wParam == VK_MENU && !g_nKeyType && m_pEventTranslator != nullptr)
		{
			m_pEventTranslator->m_bAlt = 0;
		}
		else if (wParam == VK_F10 && m_pEventTranslator != nullptr)
		{
			m_pEventTranslator->OnKeyUp(VK_F10);
		}
	}
	break;
	case WM_IME_ENDCOMPOSITION:
	{
		if (m_pEventTranslator == nullptr)
			break;

		// Quando um campo de texto do Dear ImGui esta ativo (ex.: busca no Teleporte),
		// consome as teclas de digitacao sem acionar hotkeys ou o chat do jogo.
		if (ImGuiOverlay::WantTextInput() && wParam != VK_F5 && wParam != VK_ESCAPE)
			break;

		m_pEventTranslator->SetVisibleCandidateList(lParam, 0);
		static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextCompose->SetVisible(0);
		static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTextComposeB->SetVisible(0);
	}
	break;
	case WM_IME_COMPOSITION:
	{
		if (m_pEventTranslator == nullptr)
			break;

		// Quando um campo de texto do Dear ImGui esta ativo (ex.: busca no Teleporte),
		// consome as teclas de digitacao sem acionar hotkeys ou o chat do jogo.
		if (ImGuiOverlay::WantTextInput() && wParam != VK_F5 && wParam != VK_ESCAPE)
			break;

		m_pEventTranslator->OnIME(static_cast<char>(wParam), static_cast<char>(lParam));
	}
	break;
	case WM_COMMAND:
	{
		if (wParam == 999)
		{
			// SwitchWebBrowserState
			break;
		}

		int msg = wParam;
		HWND hWndFocus = GetFocus();

		if (hWndFocus != g_pApp->m_hWnd)
		{
			switch (msg)
			{
			case 40086:
				PostMessageA(hWndFocus, 0x301, 0, 0);
				return 1;
			case 40100:
				PostMessageA(hWndFocus, 0x302, 0, 0);
				return 1;
			case 40102:
				PostMessageA(hWndFocus, 0x300, 0, 0);
				return 1;
			}
		}

		if (g_pCurrentScene != nullptr)
			g_pCurrentScene->OnAccel(msg);
	}
	break;
	case WM_SYSCOMMAND:
	{
		switch (wParam)
		{
		case 0xF100u:
			SendMessageA(hWnd, 0x100, 0xA4, 0);
			return 0;
		case 0xF020u:
			g_pApp->m_Winstate = 0;
			break;
		case 0xF030u:
			g_pApp->m_Winstate = 1;
			break;
		}
	}
	break;
	case WM_IME_SETCONTEXT:
	{
		return DefWindowProc(hWnd, uMsg, lParam == -1, -2147483634);
	}
	break;
	case WM_LBUTTONDOWN:
	case WM_LBUTTONDBLCLK:
	case WM_RBUTTONDOWN:
	case WM_RBUTTONDBLCLK:
	{
		if (m_pAviPlayer != nullptr && m_pAviPlayer->m_psCurrent == PLAYSTATE::Running)
		{
			m_pAviPlayer->CloseClip();
			SAFE_DELETE(m_pAviPlayer);
			InitDevice();
		}
	}
	break;
	case WM_USER + 13:
	{
		if (m_pAviPlayer == nullptr)
			break;

		if (m_pAviPlayer->HandleGraphEvent() == 1)
		{
			SAFE_DELETE(m_pAviPlayer);
			InitDevice();
		}
		if (!m_bwFullScreen && m_pAviPlayer != nullptr)
			m_pAviPlayer->MoveVideoWindow();
	}
	break;
	case WM_IME_NOTIFY:
	{
		// stuffs for china
	}
	break;
	case WM_USER + 1:
	{
		if (g_LoginSocket == nullptr)
			break;

		if (lParam != 1)
		{
			g_LoginSocket->CloseSocket();
			m_pObjectManager->OnPacketEvent(0, nullptr);
			break;
		}

		if (!g_LoginSocket->Receive())
		{
			g_LoginSocket->CloseSocket();
			break;
		}

		int Error = 0;
		int nType = 0;
		while (1)
		{
			char* Msg = g_LoginSocket->ReadMessage(&Error, &nType);

			if (Msg == nullptr || Error != 0)
				break;

			MSG_STANDARD* pStd = (MSG_STANDARD*)Msg;

			unsigned int dwServerTime = m_pTimerManager->GetServerTime();
			g_dwServerTime = pStd->Tick;
			g_dwClientTime = dwServerTime / 1000;

			if (g_hPacketDump != nullptr)
			{
				unsigned int dwTermTime = dwServerTime - g_dwStartPacketTime;
				fwrite(&dwTermTime, 4, 1, g_hPacketDump);
				fwrite(pStd, pStd->Size, 1, g_hPacketDump);
			}

			if (dwServerTime > g_pLastFixTime + 10000)
			{
				if (g_pCurrentScene != nullptr && g_pCurrentScene->m_nAdjustTime != 0)
				{
					if (g_dwServerTime > dwServerTime + 500)
					{
						m_pTimerManager->SetServerTime(dwServerTime + 85);
					}
					else if (g_dwServerTime < dwServerTime - 500)
					{
						m_pTimerManager->SetServerTime(dwServerTime - 85);
					}
				}
				g_pLastFixTime = dwServerTime;
			}
			m_pObjectManager->OnPacketEvent(pStd->Type, Msg);
		}
	}
	break;
	case WM_USER + 100:
	{
		if (m_pSocketManager == nullptr)
			break;

		if (lParam != 1)
		{
			m_pSocketManager->CloseSocket();
			m_pObjectManager->OnPacketEvent(0, nullptr);
			break;
		}
		if (!m_pSocketManager->Receive())
		{
			m_pSocketManager->CloseSocket();
			break;
		}

		int ErrorCode = 0;
		int ErrorType = 0;
		while (1)
		{
			char* Msg = m_pSocketManager->ReadMessage(&ErrorCode, &ErrorType);

			if (Msg == nullptr || ErrorCode != 0)
				break;

			MSG_STANDARD* pStd = (MSG_STANDARD*)Msg;

			unsigned int dwServerTime = m_pTimerManager->GetServerTime();
			g_dwServerTime = pStd->Tick;
			g_dwClientTime = dwServerTime / 1000;

			if (g_hPacketDump != nullptr)
			{
				unsigned int dwTermTime = dwServerTime - g_dwStartPacketTime;
				fwrite(&dwTermTime, 4, 1, g_hPacketDump);
				fwrite(pStd, pStd->Size, 1, g_hPacketDump);
			}

			if (dwServerTime > g_pLastFixTime + 10000)
			{
				if (g_pCurrentScene != nullptr && g_pCurrentScene->m_nAdjustTime != 0)
				{
					if (g_dwServerTime > dwServerTime + 500)
					{
						m_pTimerManager->SetServerTime(dwServerTime + 85);
					}
					else if (g_dwServerTime < dwServerTime - 500)
					{
						m_pTimerManager->SetServerTime(dwServerTime - 85);
					}
				}
				g_pLastFixTime = dwServerTime;
			}
			m_pObjectManager->OnPacketEvent(pStd->Type, Msg);
		}
	}
	break;
	case WM_USER + 101:
	{
		m_pBGMManager->OnEvent();
	}
	break;
	case WM_CREATE:
	{
		OnCreate(hWnd, wParam, lParam);
	}
	break;
	case WM_DESTROY:
	case 4:
		break;
	case WM_MOVE:
	case WM_SIZE:
	{
		if (m_pAviPlayer != nullptr)
			m_pAviPlayer->MoveVideoWindow();
	}
	break;
	case WM_ACTIVATE:
	{
		if (g_pCurrentScene != nullptr)
		{
			if (strcmp(g_pCurrentScene->m_pTextIMEDesc->GetText(), "\xCE"))
				SendMessageA(hWnd, 0x281, 0, -1073741809);
			else
				SendMessageA(hWnd, 0x281, 0, -1);
		}
		if (wParam != 0)
		{
			if (m_pEventTranslator != nullptr)
				m_pEventTranslator->m_bAlt = 0;
			if (m_pBGMManager != nullptr)
				m_pBGMManager->SetVolume(0, m_pBGMManager->m_lBGMVolume);

			g_pApp->m_binactive = 1;
		}
		else if (!g_bEndGame && m_pRenderDevice != nullptr && m_bwFullScreen == 1)
		{
			ShowWindow(hWnd, 3);
		}
		else
		{
			if (m_pEventTranslator)
				m_pEventTranslator->m_bAlt = 0;
			if (m_pBGMManager)
				m_pBGMManager->SetVolume(0, -10000);
			g_pApp->m_binactive = 0;
		}
	}
	break;
	case WM_CLOSE:
	{
		if (g_pCurrentScene != nullptr && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
		{
			if (g_dwStartQuitGameTime == 0)
			{
				g_dwStartQuitGameTime = m_pTimerManager->GetServerTime();
				MSG_STANDARDPARM stDelayStart{};
				stDelayStart.Header.ID = g_pCurrentScene->m_pMyHuman->m_dwID;
				stDelayStart.Header.Type = MSG_DelayStart_Opcode;
				stDelayStart.Parm = 0;

				g_pSocketManager->SendOneMessage((char*)&stDelayStart, sizeof(stDelayStart));
				return 0;
			}

			if (m_pTimerManager->GetServerTime() < g_dwStartQuitGameTime + 3000)
				return 0;
		}

		Finalize();
		if (g_hPacketDump != nullptr)
		{
			fclose(g_hPacketDump);
			g_hPacketDump = nullptr;
		}

		LOG_FINALIZELOG(); //Added this to finalize log file write?
		g_bEndGame = 1;
		EnableSysKey();
		DestroyWindow(hWnd);
		PostQuitMessage(0);
		g_dwStartQuitGameTime = 0;
		return 0;
	}
	break;
	default:
		break;
	}

	if (m_pAviPlayer != nullptr)
	{
		if (m_pAviPlayer->m_pVW != nullptr)
			m_pAviPlayer->m_pVW->NotifyOwnerMessage((OAHWND)hWnd, uMsg, wParam, lParam);
	}

	return DefWindowProc(hWnd, uMsg, wParam, lParam);
}

bool NewApp::CheckResolution(DWORD x, DWORD y, DWORD bpp)
{
	int iModeNum = 0;
	DEVMODE devMode;
	for (int bResult = EnumDisplaySettings(0, 0, &devMode); bResult; bResult = EnumDisplaySettings(0, iModeNum, &devMode))
	{
		if (devMode.dmPelsWidth == x && devMode.dmPelsHeight == y && devMode.dmBitsPerPel == bpp)
			return true;

		++iModeNum;
	}

	return false;
}

char NewApp::base_chinaTid(char* TID, char* Id)
{
	return 0;
}

int APIENTRY wWinMain(_In_ HINSTANCE hInstance,
	_In_opt_ HINSTANCE hPrevInstance,
	_In_ LPWSTR    lpCmdLine,
	_In_ int       nCmdShow)
{
#if !defined(_DEBUG)
	if (CountClientWindows() >= MAX_CLIENT_INSTANCES)
		return 0;
#endif

	(void)GetCommandLine();
	if (CheckOS())
		sprintf(g_szOS, "98");
	else
		sprintf(g_szOS, "NT");

	SetUnhandledExceptionFilter(WydUnhandledExceptionFilter);
	tmclient_install_panic_hook(&WydRustPanicSink);

	NewApp* newApp = new NewApp();
	SetUnhandledExceptionFilter(WydUnhandledExceptionFilter);

	int nFull = 1;
	char szDesc[256]{};
	GetKeyboardLayoutName(szDesc);
	
	if (!strcmp((const char*)lpCmdLine, "/w"))
		nFull = 0;

	// ?:????????????? KKKKKKKKKKKKKKKKKKKKKKKK
	//if (j___stricmp(lpCmdLine, "China No.1 It is TM Launcher"))
		//return 0;

	if (!ReadNameFiltraDataBase())
	{
		MessageBoxA(0, "Need System File", "WYD", 0);
		return 0;
	}
	else if (!ReadChatFiltraDataBase())
	{
		MessageBoxA(0, "Need System File", "WYD", 0);
		return 0;
	}
	else if (newApp->Initialize(hInstance, nFull))
	{
		DisableSysKey();

		int nResult = newApp->Run();
#if !defined(__EMSCRIPTEN__)
		if (newApp)
			delete newApp;
#endif
		return nResult;
	}

	return 0;
}
