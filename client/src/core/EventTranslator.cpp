#include "core/pch.h"
#include "core/EventTranslator.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "scene/TMFieldScene.h"
#include "scene/tmclient_session_panels_ffi.h"
#include "entities/TMHuman.h"
#include "ui/ImGuiOverlay.h"
#if !defined(_WIN32)
#include "platform/sdl_host.h"
#endif

EventTranslator::EventTranslator()
{
    m_lpCandList = 0;
    for (int i = 0; i < 256; ++i)
        m_bKey[i] = 0;

    dx = 0;
    dy = 0;
    wheel = 0;
    viewchange = 0;
    memset(button, 0, sizeof(button));
    memset(lastButtonState, 0, sizeof(lastButtonState));
    m_bLock = 0;
    m_pDI = 0;
    m_pMouseDevice = 0;
    m_wParam = 0;
    m_bRBtn = 0;
    m_bCtrl = 0;
    memset(m_strComp, 0, sizeof(m_strComp));
    memset(m_szResultStr, 0, sizeof(m_szResultStr));
    memset(m_bCompAttr, 0, sizeof(m_bCompAttr));
    m_dwCompAttrLen = 0;

    g_pEventTranslator = this;

    m_bAlt = 0;
    m_bShift = 0;
}

EventTranslator::~EventTranslator()
{
    Finalize();
    FinalizeIME();
    g_pEventTranslator = nullptr;
}

BOOL EventTranslator::Initialize(HWND hWnd)
{
    m_hWnd = hWnd;

    return InitializeInputDevice(hWnd) != 0;
}

int EventTranslator::InitializeIME()
{
    if (m_lpCandList == nullptr)
        m_lpCandList = (LPCANDIDATELIST)GlobalAlloc(64, 28);

    HIMC hIMC = ImmCreateContext();
    m_hOldIMC = ImmAssociateContext(m_hWnd, hIMC);

    SetWindowLong(m_hWnd, 0, static_cast<LONG>(reinterpret_cast<intptr_t>(m_hOldIMC)));

    ImmReleaseContext(m_hWnd, hIMC);
    SendMessage(g_pApp->m_hWnd, 641, 0, 0x8000000E);

    HWND hWndIME = ImmGetDefaultIMEWnd(m_hWnd);

    char szName[128];
    GetWindowText(hWndIME, szName, 128);
    return 1;
}

int EventTranslator::InitializeInputDevice(HWND hWnd)
{
#if !defined(_WIN32)
    (void)hWnd;
    m_bLock = 1;
    return 1;
#else
    if (FAILED(DirectInput8Create(GetModuleHandle(0), DIRECTINPUT_VERSION, IID_IDirectInput8A, (LPVOID*)&m_pDI, 0)))
        return 0;
    if (FAILED(m_pDI->CreateDevice(GUID_SysMouse, &m_pMouseDevice, 0)))
        return 0;
    if (FAILED(m_pMouseDevice->SetDataFormat(&c_dfDIMouse2)))
        return 0;
    if (FAILED(m_pMouseDevice->SetCooperativeLevel(hWnd, 6)))
        return 0;

    m_pMouseDevice->Acquire();
    m_bLock = 1;

    return 1;
#endif
}

void EventTranslator::Finalize()
{
    if (m_pMouseDevice != nullptr)
    {
        m_pMouseDevice->Unacquire();
        m_bLock = 0;
    }

    SAFE_RELEASE(m_pMouseDevice);
    SAFE_RELEASE(m_pDI);
}

void EventTranslator::FinalizeIME()
{
    GlobalFree(m_lpCandList);
    m_lpCandList = nullptr;
    m_hOldIMC = (HIMC)GetWindowLong(m_hWnd, 0);

    HIMC hIMC = ImmAssociateContext(m_hWnd, m_hOldIMC);
    ImmDestroyContext(hIMC);
}

BOOL EventTranslator::IsNative()
{
    DWORD dwSent = 0;
    DWORD dwConv = 0;

    HIMC hIMC = ImmGetContext(m_hWnd);
    if (hIMC != nullptr)
    {
        ImmGetConversionStatus(hIMC, &dwConv, &dwSent);
        ImmReleaseContext(m_hWnd, hIMC);
    }

    return (dwConv & 1) != 0;
}

void EventTranslator::SetIMENative()
{
    HIMC hIMC = ImmGetContext(m_hWnd);
    if (hIMC != nullptr)
    {
        DWORD dwConv;
        DWORD dwSent;
        ImmGetConversionStatus(hIMC, &dwConv, &dwSent);
        dwConv = 1;
        ImmSetConversionStatus(hIMC, 1u, dwSent);
        ImmReleaseContext(m_hWnd, hIMC);
    }
}

void EventTranslator::SetIMEAlphaNumeric()
{
    HIMC hIMC = ImmGetContext(m_hWnd);
    if (hIMC != nullptr && IsIMEOpenStatus())
    {
        DWORD dwConv;
        DWORD dwSent;

        ImmGetConversionStatus(hIMC, &dwConv, &dwSent);
        if (dwConv & 3)
        {
            dwConv = 0;
            ImmSetConversionStatus(hIMC, 0, dwSent);
        }
        ImmReleaseContext(m_hWnd, hIMC);
    }
}

void EventTranslator::SetIMEOpenStatus(int bOpen)
{
    HIMC hIMC = ImmGetContext(m_hWnd);
    ImmSetOpenStatus(hIMC, bOpen);
    ImmReleaseContext(m_hWnd, hIMC);
}

int EventTranslator::IsIMEOpenStatus()
{
    HIMC hIMC = ImmGetContext(this->m_hWnd);
    if (hIMC == nullptr)
        return 0;

    int bRet = ImmGetOpenStatus(hIMC);
    ImmReleaseContext(m_hWnd, hIMC);
    return bRet;
}

void EventTranslator::SetVisibleCandidateList(int lParam, int bVisible)
{
}

void EventTranslator::Lock()
{
    if (!m_bLock && m_pMouseDevice != nullptr)
    {
        m_pMouseDevice->Acquire();
        m_bLock = 1;
    }
}

void EventTranslator::Unlock()
{
    if (m_bLock && m_pMouseDevice != nullptr)
    {
        m_pMouseDevice->Unacquire();
        m_bLock = 0;
    }
}

int EventTranslator::ReadInputEventData()
{
    DIMOUSESTATE2 dims2{};
#if !defined(_WIN32)
    int32_t rx = 0, ry = 0, rz = 0;
    uint8_t btns[3]{};
    tm_host::read_mouse_sample(rx, ry, rz, btns);
    dims2.lX = rx;
    dims2.lY = ry;
    dims2.lZ = rz;
    dims2.rgbButtons[0] = btns[0];
    dims2.rgbButtons[1] = btns[1];
    dims2.rgbButtons[2] = btns[2];
#else
    if (m_pMouseDevice == nullptr)
        return 1;

    if (FAILED(m_pMouseDevice->GetDeviceState(20, &dims2)))
    {
        for (HRESULT hr = m_pMouseDevice->Acquire();
             static_cast<unsigned int>(hr) == 0x8007001Eu;
             hr = m_pMouseDevice->Acquire())
        {
        }
        return 1;
    }
#endif

    TmW11MouseSampleInput msIn{};
    msIn.raw_lx = dims2.lX;
    msIn.raw_ly = dims2.lY;
    msIn.raw_lz = dims2.lZ;
    msIn.last_buttons[0] = lastButtonState[0];
    msIn.last_buttons[1] = lastButtonState[1];
    msIn.last_buttons[2] = lastButtonState[2];
    msIn.raw_rgb_buttons[0] = dims2.rgbButtons[0];
    msIn.raw_rgb_buttons[1] = dims2.rgbButtons[1];
    msIn.raw_rgb_buttons[2] = dims2.rgbButtons[2];
    msIn.camera_rot = static_cast<uint8_t>(RenderDevice::m_bCameraRot != 0);
    msIn.imgui_capture_mouse = static_cast<uint8_t>(ImGuiOverlay::WantCaptureMouse() ? 1 : 0);
    msIn.alt_down = static_cast<uint8_t>(m_bAlt == 1 ? 1 : 0);
    msIn.active_wb = static_cast<uint8_t>(g_bActiveWB != 0 ? 1 : 0);

    TmW11MouseSampleOutput msOut{};
    tmclient_w11_normalize_mouse_sample(&msIn, &msOut);

    dx = msOut.dx;
    dy = msOut.dy;
    wheel = msOut.wheel;
    viewchange = msOut.viewchange;
    button[0] = msOut.buttons[0];
    button[1] = msOut.buttons[1];
    button[2] = msOut.buttons[2];

    if (msOut.l_pressed)
        OnLMousePressed();
    if (msOut.l_released)
        OnLMouseReleased();
    if (msOut.r_pressed)
        OnRMousePressed();
    if (msOut.r_released)
        OnRMouseReleased();

    memcpy(lastButtonState, button, sizeof(button));
    return 1;
}

int EventTranslator::CameraEventData()
{
    if (g_pObjectManager == nullptr || g_pObjectManager->m_pCamera == nullptr || g_pCurrentScene == nullptr)
        return 1;

    TMCamera* pCamera = g_pObjectManager->m_pCamera;
    TMHuman* pMyHuman = g_pCurrentScene->m_pMyHuman;

    TmW11CameraStepInput camIn{};
    camIn.scene_type = static_cast<int32_t>(g_pCurrentScene->m_eSceneType);
    camIn.play_demo = g_pCurrentScene->m_sPlayDemo;
    camIn.has_my_human = static_cast<uint8_t>(pMyHuman != nullptr ? 1 : 0);
    camIn.mount = (pMyHuman != nullptr) ? pMyHuman->m_cMount : 0;
    camIn.has_ground = static_cast<uint8_t>(g_pCurrentScene->m_pGround != nullptr ? 1 : 0);
    camIn.alt_down = static_cast<uint8_t>(m_bAlt == 1 ? 1 : 0);
    camIn.btn1_down = static_cast<uint8_t>(button[1] != 0 ? 1 : 0);
    camIn.btn2_down = static_cast<uint8_t>(button[2] != 0 ? 1 : 0);
    camIn.con_stat = (pMyHuman != nullptr) ? pMyHuman->m_stScore.Con : 0;
    camIn.mount_skin_mesh_type = (pMyHuman != nullptr) ? pMyHuman->m_nMountSkinMeshType : 0;
    camIn.mount_index = (pMyHuman != nullptr) ? pMyHuman->m_sMountIndex : 0;
    camIn.quater_view = pCamera->m_nQuaterView;
    camIn.earth_level = pCamera->m_nEarthLevel;
    camIn.dx = dx;
    camIn.dy = dy;
    camIn.wheel = wheel;
    camIn.server_time = (g_pTimerManager != nullptr) ? g_pTimerManager->GetServerTime() : 0;
    camIn.set_time = pCamera->m_dwSetTime;
    camIn.vertical_angle = pCamera->m_fVerticalAngle;
    camIn.horizon_angle = pCamera->m_fHorizonAngle;
    camIn.back_vertical_angle = pCamera->m_fBackVerticalAngle;
    camIn.back_horizon_angle = pCamera->m_fBackHorizonAngle;
    camIn.sight_length = pCamera->m_fSightLength;
    camIn.want_length = pCamera->m_fWantLength;
    camIn.max_cam_len = pCamera->m_fMaxCamLen;

    TmW11CameraStepOutput camOut{};
    if (tmclient_w11_step_camera(&camIn, &camOut))
    {
        pCamera->m_fVerticalAngle = camOut.vertical_angle;
        pCamera->m_fHorizonAngle = camOut.horizon_angle;
        pCamera->m_fBackVerticalAngle = camOut.back_vertical_angle;
        pCamera->m_fBackHorizonAngle = camOut.back_horizon_angle;
        pCamera->m_fSightLength = camOut.sight_length;
        pCamera->m_fWantLength = camOut.want_length;
    }

    return 1;
}

void EventTranslator::OnKeyDown(unsigned int iKeyCode)
{
    if (tmclient_w11_apply_key_transition(m_bKey, 256, iKeyCode, 1, g_pObjectManager != nullptr ? 1 : 0))
    {
        g_pObjectManager->OnKeyDownEvent(iKeyCode);
    }
}

void EventTranslator::OnKeyUp(unsigned int iKeyCode)
{
    if (tmclient_w11_apply_key_transition(m_bKey, 256, iKeyCode, 0, g_pObjectManager != nullptr ? 1 : 0))
    {
        g_pObjectManager->OnKeyUpEvent(iKeyCode);
    }
}

void EventTranslator::OnChar(char iCharCode, int lParam)
{
    if (g_pObjectManager != nullptr)
        g_pObjectManager->OnCharEvent(iCharCode, lParam);
}

void EventTranslator::OnIME(char iCharCode, int lParam)
{
}

void EventTranslator::OnIME2()
{
}

void EventTranslator::UpdateCompositionPos()
{
}

void EventTranslator::OnLMousePressed()
{
    if (g_pCursor != nullptr && g_pDevice != nullptr && g_pCurrentScene != nullptr)
    {
        if (g_pCursor->m_nPosX > 0.0f && (float)g_pDevice->m_dwScreenWidth > g_pCursor->m_nPosX
            && g_pCursor->m_nPosY > 0.0f && (float)g_pDevice->m_dwScreenHeight > g_pCursor->m_nPosY)
        {
            g_pCurrentScene->OnMouseEvent(
                513,
                m_wParam,
                static_cast<int>(g_pCursor->m_nPosX),
                static_cast<int>(g_pCursor->m_nPosY));
        }
    }
}

void EventTranslator::OnLMouseReleased()
{
}

void EventTranslator::OnRMousePressed()
{
    if (g_pCursor != nullptr && g_pDevice != nullptr && g_pCurrentScene != nullptr)
    {
        if (g_pCursor->m_nPosX > 0.0f && (float)(g_pDevice->m_dwScreenWidth - g_pDevice->m_nWidthShift) > g_pCursor->m_nPosX
            && g_pCursor->m_nPosY > 0.0f && (float)(g_pDevice->m_dwScreenHeight - g_pDevice->m_nHeightShift) > g_pCursor->m_nPosY)
        {
            g_pCurrentScene->OnMouseEvent(
                516,
                m_wParam,
                static_cast<int>(g_pCursor->m_nPosX),
                static_cast<int>(g_pCursor->m_nPosY));
        }
    }
}

void EventTranslator::OnRMouseReleased()
{
    m_bRBtn = 0;
}

void EventTranslator::OnMouseEvent(unsigned int nFlags, unsigned int wParam, int ix, int iy)
{
    m_wParam = wParam;
    if (g_pCursor != nullptr)
        g_pCursor->SetPosition(ix, iy);

    if (g_pObjectManager != nullptr)
        g_pObjectManager->OnMouseEvent(nFlags, wParam, ix, iy);
}
