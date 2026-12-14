#if !defined(_WIN32)

#include "platform/sdl_host.h"
#include "platform/audio_sdl.h"
#include "platform/compat_inc/d3dx9.h"
#include "platform/net_transport.h"
#include "platform/vfs.h"
#if defined(TM_BACKEND_WEBGPU)
#include "platform/d3d9_wgpu/d3d9_wgpu.h"
#endif

#include "core/NewApp.h"
#include "core/TMGlobal.h"
#include "net/CPSock.h"

#include <SDL2/SDL.h>
#if defined(__EMSCRIPTEN__)
#include <emscripten/emscripten.h>
#endif

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <filesystem>
#include <queue>
#include <string>
#include <thread>
#include <vector>

namespace
{
SDL_Window* g_window = nullptr;
int g_win_w = 0;
int g_win_h = 0;
bool g_quit = false;
int g_smoke_frames = -1;
bool g_headless_smoke = false;
tm_host::SdlEventHook g_event_hook = nullptr;

uint8_t g_vk_down[256]{};
int g_mouse_x = 0;
int g_mouse_y = 0;
int32_t g_mouse_dx = 0;
int32_t g_mouse_dy = 0;
int32_t g_mouse_wheel = 0;
uint8_t g_mouse_btns[3]{};

std::queue<MSG> g_msg_queue;
DWORD g_last_error = 0;
std::string g_cmdline;
std::string g_clipboard_buf;

int sdl_scancode_to_vk(SDL_Scancode sc)
{
	if (sc >= SDL_SCANCODE_A && sc <= SDL_SCANCODE_Z)
		return 'A' + (sc - SDL_SCANCODE_A);
	if (sc >= SDL_SCANCODE_1 && sc <= SDL_SCANCODE_9)
		return '1' + (sc - SDL_SCANCODE_1);
	if (sc == SDL_SCANCODE_0)
		return '0';
	if (sc >= SDL_SCANCODE_F1 && sc <= SDL_SCANCODE_F12)
		return VK_F1 + (sc - SDL_SCANCODE_F1);
	if (sc >= SDL_SCANCODE_KP_1 && sc <= SDL_SCANCODE_KP_9)
		return VK_NUMPAD1 + (sc - SDL_SCANCODE_KP_1);
	if (sc == SDL_SCANCODE_KP_0)
		return VK_NUMPAD0;
	switch (sc)
	{
	case SDL_SCANCODE_RETURN:
	case SDL_SCANCODE_KP_ENTER: return VK_RETURN;
	case SDL_SCANCODE_ESCAPE: return VK_ESCAPE;
	case SDL_SCANCODE_BACKSPACE: return VK_BACK;
	case SDL_SCANCODE_TAB: return VK_TAB;
	case SDL_SCANCODE_SPACE: return VK_SPACE;
	case SDL_SCANCODE_MINUS: return VK_OEM_MINUS;
	case SDL_SCANCODE_EQUALS: return VK_OEM_PLUS;
	case SDL_SCANCODE_LEFTBRACKET: return VK_OEM_4;
	case SDL_SCANCODE_RIGHTBRACKET: return VK_OEM_6;
	case SDL_SCANCODE_BACKSLASH: return VK_OEM_5;
	case SDL_SCANCODE_SEMICOLON: return VK_OEM_1;
	case SDL_SCANCODE_APOSTROPHE: return VK_OEM_7;
	case SDL_SCANCODE_GRAVE: return VK_OEM_3;
	case SDL_SCANCODE_COMMA: return VK_OEM_COMMA;
	case SDL_SCANCODE_PERIOD: return VK_OEM_PERIOD;
	case SDL_SCANCODE_SLASH: return VK_OEM_2;
	case SDL_SCANCODE_CAPSLOCK: return VK_CAPITAL;
	case SDL_SCANCODE_PRINTSCREEN: return VK_SNAPSHOT;
	case SDL_SCANCODE_SCROLLLOCK: return VK_SCROLL;
	case SDL_SCANCODE_PAUSE: return VK_PAUSE;
	case SDL_SCANCODE_INSERT: return VK_INSERT;
	case SDL_SCANCODE_HOME: return VK_HOME;
	case SDL_SCANCODE_PAGEUP: return VK_PRIOR;
	case SDL_SCANCODE_DELETE: return VK_DELETE;
	case SDL_SCANCODE_END: return VK_END;
	case SDL_SCANCODE_PAGEDOWN: return VK_NEXT;
	case SDL_SCANCODE_RIGHT: return VK_RIGHT;
	case SDL_SCANCODE_LEFT: return VK_LEFT;
	case SDL_SCANCODE_DOWN: return VK_DOWN;
	case SDL_SCANCODE_UP: return VK_UP;
	case SDL_SCANCODE_NUMLOCKCLEAR: return VK_NUMLOCK;
	case SDL_SCANCODE_KP_DIVIDE: return VK_DIVIDE;
	case SDL_SCANCODE_KP_MULTIPLY: return VK_MULTIPLY;
	case SDL_SCANCODE_KP_MINUS: return VK_SUBTRACT;
	case SDL_SCANCODE_KP_PLUS: return VK_ADD;
	case SDL_SCANCODE_KP_PERIOD: return VK_DECIMAL;
	case SDL_SCANCODE_LCTRL: return VK_LCONTROL;
	case SDL_SCANCODE_RCTRL: return VK_RCONTROL;
	case SDL_SCANCODE_LSHIFT: return VK_LSHIFT;
	case SDL_SCANCODE_RSHIFT: return VK_RSHIFT;
	case SDL_SCANCODE_LALT: return VK_LMENU;
	case SDL_SCANCODE_RALT: return VK_RMENU;
	default: return 0;
	}
}

uint8_t unicode_to_cp1252(uint32_t cp)
{
	if (cp < 0x80 || (cp >= 0xA0 && cp <= 0xFF))
		return static_cast<uint8_t>(cp);
	switch (cp)
	{
	case 0x20AC: return 0x80;
	case 0x201A: return 0x82;
	case 0x0192: return 0x83;
	case 0x201E: return 0x84;
	case 0x2026: return 0x85;
	case 0x2020: return 0x86;
	case 0x2021: return 0x87;
	case 0x02C6: return 0x88;
	case 0x2030: return 0x89;
	case 0x0160: return 0x8A;
	case 0x2039: return 0x8B;
	case 0x0152: return 0x8C;
	case 0x017D: return 0x8E;
	case 0x2018: return 0x91;
	case 0x2019: return 0x92;
	case 0x201C: return 0x93;
	case 0x201D: return 0x94;
	case 0x2022: return 0x95;
	case 0x2013: return 0x96;
	case 0x2014: return 0x97;
	case 0x02DC: return 0x98;
	case 0x2122: return 0x99;
	case 0x0161: return 0x9A;
	case 0x203A: return 0x9B;
	case 0x0153: return 0x9C;
	case 0x017E: return 0x9E;
	case 0x0178: return 0x9F;
	default: return '?';
	}
}

WPARAM current_mouse_wparam()
{
	WPARAM w = 0;
	if (g_mouse_btns[0]) w |= MK_LBUTTON;
	if (g_mouse_btns[1]) w |= MK_RBUTTON;
	if (g_mouse_btns[2]) w |= MK_MBUTTON;
	if (g_vk_down[VK_SHIFT]) w |= MK_SHIFT;
	if (g_vk_down[VK_CONTROL]) w |= MK_CONTROL;
	return w;
}

void dispatch_to_app(UINT msg, WPARAM wp, LPARAM lp)
{
	if (g_pApp)
		g_pApp->MsgProc(g_pApp->m_hWnd, static_cast<DWORD>(msg), static_cast<DWORD>(wp), static_cast<int>(lp));
}

void update_modifier_keys()
{
	SDL_Keymod mod = SDL_GetModState();
	g_vk_down[VK_SHIFT] = (mod & KMOD_SHIFT) ? 1 : 0;
	g_vk_down[VK_LSHIFT] = (mod & KMOD_LSHIFT) ? 1 : 0;
	g_vk_down[VK_RSHIFT] = (mod & KMOD_RSHIFT) ? 1 : 0;
	g_vk_down[VK_CONTROL] = (mod & KMOD_CTRL) ? 1 : 0;
	g_vk_down[VK_LCONTROL] = (mod & KMOD_LCTRL) ? 1 : 0;
	g_vk_down[VK_RCONTROL] = (mod & KMOD_RCTRL) ? 1 : 0;
	g_vk_down[VK_MENU] = (mod & KMOD_ALT) ? 1 : 0;
	g_vk_down[VK_LMENU] = (mod & KMOD_LALT) ? 1 : 0;
	g_vk_down[VK_RMENU] = (mod & KMOD_RALT) ? 1 : 0;
}

void poll_game_sockets()
{
	if (!g_pApp)
		return;
	if (g_LoginSocket && g_LoginSocket->Sock != 0)
	{
		int st = tm_net::poll_state(g_LoginSocket->Sock);
		if (st & 1)
			dispatch_to_app(WM_USER + 1, 0, FD_READ);
		else if (st & 2)
			dispatch_to_app(WM_USER + 1, 0, FD_CLOSE);
	}
	if (g_pApp->m_pSocketManager && g_pApp->m_pSocketManager->Sock != 0)
	{
		int st = tm_net::poll_state(g_pApp->m_pSocketManager->Sock);
		if (st & 1)
			dispatch_to_app(WM_USER + 100, 0, FD_READ);
		else if (st & 2)
			dispatch_to_app(WM_USER + 100, 0, FD_CLOSE);
	}
}
} // namespace

namespace tm_host
{
bool create_window(const char* title, int width, int height, bool fullscreen)
{
	g_win_w = std::max(640, width);
	g_win_h = std::max(480, height);
	if (g_window)
	{
		SDL_SetWindowSize(g_window, g_win_w, g_win_h);
		SDL_SetWindowTitle(g_window, title ? title : "WYD");
		return true;
	}
	if (g_headless_smoke)
	{
		SDL_SetHint(SDL_HINT_VIDEODRIVER, "dummy");
	}
	if ((SDL_WasInit(SDL_INIT_VIDEO | SDL_INIT_TIMER) & SDL_INIT_VIDEO) == 0)
	{
		if (SDL_Init(SDL_INIT_VIDEO | SDL_INIT_TIMER | SDL_INIT_EVENTS) != 0)
		{
			std::fprintf(stderr, "[tm_host] SDL_Init failed: %s\n", SDL_GetError());
			return false;
		}
	}
	Uint32 flags = SDL_WINDOW_SHOWN;
	if (fullscreen && !g_headless_smoke)
		flags |= SDL_WINDOW_FULLSCREEN_DESKTOP;
	g_window = SDL_CreateWindow(
	    title ? title : "WYD",
	    SDL_WINDOWPOS_CENTERED,
	    SDL_WINDOWPOS_CENTERED,
	    g_win_w,
	    g_win_h,
	    flags);
	if (!g_window)
	{
		std::fprintf(stderr, "[tm_host] SDL_CreateWindow failed: %s\n", SDL_GetError());
		return false;
	}
	SDL_StartTextInput();
	return true;
}

void destroy_window()
{
	if (g_window)
	{
		SDL_StopTextInput();
		SDL_DestroyWindow(g_window);
		g_window = nullptr;
	}
}

SDL_Window* sdl_window() { return g_window; }
int window_width() { return g_win_w; }
int window_height() { return g_win_h; }

void read_mouse_sample(int32_t& out_dx, int32_t& out_dy, int32_t& out_wheel, uint8_t out_buttons[3])
{
	out_dx = g_mouse_dx;
	out_dy = g_mouse_dy;
	out_wheel = g_mouse_wheel;
	g_mouse_dx = 0;
	g_mouse_dy = 0;
	g_mouse_wheel = 0;
	out_buttons[0] = g_mouse_btns[0] ? 0x80u : 0u;
	out_buttons[1] = g_mouse_btns[1] ? 0x80u : 0u;
	out_buttons[2] = g_mouse_btns[2] ? 0x80u : 0u;
}

void set_sdl_event_hook(SdlEventHook hook) { g_event_hook = hook; }
bool should_quit() { return g_quit; }
void request_quit() { g_quit = true; }
int smoke_max_frames() { return g_smoke_frames; }
bool is_headless_smoke() { return g_headless_smoke; }

void pump_events()
{
	SDL_Event ev;
	while (SDL_PollEvent(&ev))
	{
		if (g_event_hook)
			g_event_hook(&ev);

		switch (ev.type)
		{
		case SDL_QUIT:
			dispatch_to_app(WM_CLOSE, 0, 0);
			g_quit = true;
			break;
		case SDL_WINDOWEVENT:
			if (ev.window.event == SDL_WINDOWEVENT_SIZE_CHANGED)
			{
				g_win_w = ev.window.data1;
				g_win_h = ev.window.data2;
				dispatch_to_app(WM_SIZE, 0, MAKELPARAM(g_win_w, g_win_h));
			}
			else if (ev.window.event == SDL_WINDOWEVENT_FOCUS_GAINED)
			{
				dispatch_to_app(WM_ACTIVATE, 1, 0);
			}
			else if (ev.window.event == SDL_WINDOWEVENT_FOCUS_LOST)
			{
				dispatch_to_app(WM_ACTIVATE, 0, 0);
			}
			break;
		case SDL_MOUSEMOTION:
			g_mouse_x = ev.motion.x;
			g_mouse_y = ev.motion.y;
			g_mouse_dx += ev.motion.xrel;
			g_mouse_dy += ev.motion.yrel;
			dispatch_to_app(WM_MOUSEMOVE, current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			break;
		case SDL_MOUSEBUTTONDOWN:
			g_mouse_x = ev.button.x;
			g_mouse_y = ev.button.y;
			if (ev.button.button == SDL_BUTTON_LEFT)
			{
				g_mouse_btns[0] = 1;
				dispatch_to_app(ev.button.clicks >= 2 ? WM_LBUTTONDBLCLK : WM_LBUTTONDOWN,
				                current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			}
			else if (ev.button.button == SDL_BUTTON_RIGHT)
			{
				g_mouse_btns[1] = 1;
				dispatch_to_app(ev.button.clicks >= 2 ? WM_RBUTTONDBLCLK : WM_RBUTTONDOWN,
				                current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			}
			else if (ev.button.button == SDL_BUTTON_MIDDLE)
			{
				g_mouse_btns[2] = 1;
				dispatch_to_app(WM_MBUTTONDOWN, current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			}
			break;
		case SDL_MOUSEBUTTONUP:
			g_mouse_x = ev.button.x;
			g_mouse_y = ev.button.y;
			if (ev.button.button == SDL_BUTTON_LEFT)
			{
				g_mouse_btns[0] = 0;
				dispatch_to_app(WM_LBUTTONUP, current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			}
			else if (ev.button.button == SDL_BUTTON_RIGHT)
			{
				g_mouse_btns[1] = 0;
				dispatch_to_app(WM_RBUTTONUP, current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			}
			else if (ev.button.button == SDL_BUTTON_MIDDLE)
			{
				g_mouse_btns[2] = 0;
				dispatch_to_app(WM_MBUTTONUP, current_mouse_wparam(), MAKELPARAM(g_mouse_x, g_mouse_y));
			}
			break;
		case SDL_MOUSEWHEEL:
			g_mouse_wheel += ev.wheel.y * WHEEL_DELTA;
			break;
		case SDL_KEYDOWN:
		{
			update_modifier_keys();
			int vk = sdl_scancode_to_vk(ev.key.keysym.scancode);
			if (vk > 0 && vk < 256)
			{
				g_vk_down[vk] = 1;
				if (vk == VK_LMENU || vk == VK_RMENU)
					dispatch_to_app(WM_SYSKEYDOWN, VK_MENU, 0);
				else if (vk == VK_F10)
					dispatch_to_app(WM_SYSKEYDOWN, VK_F10, 0);
				else
					dispatch_to_app(WM_KEYDOWN, static_cast<WPARAM>(vk), 0);

				// Control characters that WYD edit boxes expect via WM_CHAR
				if (vk == VK_BACK || vk == VK_RETURN || vk == VK_TAB || vk == VK_ESCAPE)
					dispatch_to_app(WM_CHAR, static_cast<WPARAM>(vk), 0);
			}
		}
		break;
		case SDL_KEYUP:
		{
			update_modifier_keys();
			int vk = sdl_scancode_to_vk(ev.key.keysym.scancode);
			if (vk > 0 && vk < 256)
			{
				g_vk_down[vk] = 0;
				if (vk == VK_LMENU || vk == VK_RMENU)
					dispatch_to_app(WM_SYSKEYUP, VK_MENU, 0);
				else if (vk == VK_F10)
					dispatch_to_app(WM_SYSKEYUP, VK_F10, 0);
				else
					dispatch_to_app(WM_KEYUP, static_cast<WPARAM>(vk), 0);
			}
		}
		break;
		case SDL_TEXTINPUT:
		{
			const uint8_t* p = reinterpret_cast<const uint8_t*>(ev.text.text);
			while (*p)
			{
				uint32_t cp = 0;
				if ((*p & 0x80u) == 0) { cp = *p++; }
				else if ((*p & 0xE0u) == 0xC0u && p[1]) { cp = ((*p & 0x1Fu) << 6) | (p[1] & 0x3Fu); p += 2; }
				else if ((*p & 0xF0u) == 0xE0u && p[1] && p[2]) { cp = ((*p & 0x0Fu) << 12) | ((p[1] & 0x3Fu) << 6) | (p[2] & 0x3Fu); p += 3; }
				else { ++p; continue; }
				uint8_t ch = unicode_to_cp1252(cp);
				dispatch_to_app(WM_CHAR, static_cast<WPARAM>(ch), 0);
			}
		}
		break;
		default:
			break;
		}
	}

	// Drain posted Win32 messages (e.g., WM_CLOSE, WM_COMMAND)
	while (!g_msg_queue.empty())
	{
		MSG m = g_msg_queue.front();
		g_msg_queue.pop();
		if (m.message == WM_QUIT)
		{
			g_quit = true;
			break;
		}
		dispatch_to_app(m.message, m.wParam, m.lParam);
	}

	poll_game_sockets();
}
} // namespace tm_host

// ---------------------------------------------------------------------------
// Win32 compatibility API implementations backed by SDL2 / POSIX
// ---------------------------------------------------------------------------
DWORD timeGetTime()
{
	static const auto kStart = std::chrono::steady_clock::now();
	auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - kStart).count();
	return static_cast<DWORD>(ms);
}
DWORD GetTickCount() { return timeGetTime(); }
void Sleep(DWORD dwMilliseconds)
{
#if !defined(__EMSCRIPTEN__)
	std::this_thread::sleep_for(std::chrono::milliseconds(dwMilliseconds));
#else
	(void)dwMilliseconds;
#endif
}
BOOL QueryPerformanceFrequency(LARGE_INTEGER* lpFrequency)
{
	if (lpFrequency) lpFrequency->QuadPart = 1000000000LL;
	return TRUE;
}
BOOL QueryPerformanceCounter(LARGE_INTEGER* lpPerformanceCount)
{
	if (lpPerformanceCount)
		lpPerformanceCount->QuadPart = std::chrono::steady_clock::now().time_since_epoch().count();
	return TRUE;
}
void GetLocalTime(LPSYSTEMTIME st)
{
	if (!st) return;
	std::time_t t = std::time(nullptr);
	std::tm lt{};
	localtime_r(&t, &lt);
	st->wYear = static_cast<WORD>(lt.tm_year + 1900);
	st->wMonth = static_cast<WORD>(lt.tm_mon + 1);
	st->wDayOfWeek = static_cast<WORD>(lt.tm_wday);
	st->wDay = static_cast<WORD>(lt.tm_mday);
	st->wHour = static_cast<WORD>(lt.tm_hour);
	st->wMinute = static_cast<WORD>(lt.tm_min);
	st->wSecond = static_cast<WORD>(lt.tm_sec);
	st->wMilliseconds = static_cast<WORD>(timeGetTime() % 1000);
}
void GetSystemTime(LPSYSTEMTIME st) { GetLocalTime(st); }

SHORT GetKeyState(int nVirtKey)
{
	if (nVirtKey >= 0 && nVirtKey < 256 && g_vk_down[nVirtKey])
		return static_cast<SHORT>(0x8000);
	return 0;
}
SHORT GetAsyncKeyState(int vKey) { return GetKeyState(vKey); }

BOOL GetCursorPos(LPPOINT lpPoint)
{
	if (!lpPoint) return FALSE;
	lpPoint->x = g_mouse_x;
	lpPoint->y = g_mouse_y;
	return TRUE;
}
BOOL SetCursorPos(int x, int y)
{
	g_mouse_x = x;
	g_mouse_y = y;
	if (g_window)
		SDL_WarpMouseInWindow(g_window, x, y);
	return TRUE;
}
BOOL ScreenToClient(HWND, LPPOINT) { return TRUE; }
BOOL ClientToScreen(HWND, LPPOINT) { return TRUE; }
HCURSOR SetCursor(HCURSOR hCursor)
{
	SDL_ShowCursor(hCursor ? SDL_ENABLE : SDL_DISABLE);
	return hCursor;
}
int ShowCursor(BOOL bShow)
{
	SDL_ShowCursor(bShow ? SDL_ENABLE : SDL_DISABLE);
	return bShow ? 0 : -1;
}
BOOL GetClientRect(HWND, LPRECT lpRect)
{
	if (!lpRect) return FALSE;
	lpRect->left = 0;
	lpRect->top = 0;
	lpRect->right = g_win_w;
	lpRect->bottom = g_win_h;
	return TRUE;
}
BOOL GetWindowRect(HWND hWnd, LPRECT lpRect) { return GetClientRect(hWnd, lpRect); }
BOOL AdjustWindowRect(LPRECT, DWORD, BOOL) { return TRUE; }
BOOL SetWindowPos(HWND, HWND, int, int, int cx, int cy, UINT uFlags)
{
	if (!(uFlags & SWP_NOSIZE) && cx > 0 && cy > 0)
	{
		g_win_w = cx;
		g_win_h = cy;
		if (g_window)
			SDL_SetWindowSize(g_window, cx, cy);
	}
	return TRUE;
}
BOOL MoveWindow(HWND h, int x, int y, int w, int ht, BOOL) { return SetWindowPos(h, nullptr, x, y, w, ht, 0); }
BOOL ShowWindow(HWND, int) { return TRUE; }
BOOL UpdateWindow(HWND) { return TRUE; }
BOOL DestroyWindow(HWND) { tm_host::destroy_window(); return TRUE; }
BOOL SetWindowTextA(HWND, LPCSTR lpString)
{
	if (g_window && lpString)
		SDL_SetWindowTitle(g_window, lpString);
	return TRUE;
}
int GetWindowTextA(HWND, LPSTR lpString, int nMaxCount)
{
	if (lpString && nMaxCount > 0) lpString[0] = '\0';
	return 0;
}
int GetClassNameA(HWND, LPSTR lpClassName, int nMaxCount)
{
	if (lpClassName && nMaxCount > 0) lpClassName[0] = '\0';
	return 0;
}
BOOL EnumWindows(WNDENUMPROC, LPARAM) { return TRUE; }
HWND GetFocus() { return g_pApp ? g_pApp->m_hWnd : nullptr; }
HWND SetFocus(HWND hWnd) { return hWnd; }
HWND GetActiveWindow() { return GetFocus(); }
HWND GetForegroundWindow() { return GetFocus(); }
BOOL SetForegroundWindow(HWND) { return TRUE; }
BOOL IsIconic(HWND) { return FALSE; }
BOOL IsZoomed(HWND) { return FALSE; }
LONG GetWindowLongA(HWND, int) { return 0; }
LONG SetWindowLongA(HWND, int, LONG) { return 0; }

BOOL PostMessageA(HWND hWnd, UINT Msg, WPARAM wParam, LPARAM lParam)
{
	MSG m{};
	m.hwnd = hWnd;
	m.message = Msg;
	m.wParam = wParam;
	m.lParam = lParam;
	g_msg_queue.push(m);
	return TRUE;
}
LRESULT SendMessageA(HWND hWnd, UINT Msg, WPARAM wParam, LPARAM lParam)
{
	if (g_pApp)
		return g_pApp->MsgProc(hWnd, static_cast<DWORD>(Msg), static_cast<DWORD>(wParam), static_cast<int>(lParam));
	return 0;
}
LRESULT DefWindowProcA(HWND, UINT, WPARAM, LPARAM) { return 0; }
void PostQuitMessage(int) { g_quit = true; }
BOOL PeekMessageA(LPMSG lpMsg, HWND, UINT, UINT, UINT)
{
	if (lpMsg) std::memset(lpMsg, 0, sizeof(MSG));
	return FALSE;
}
BOOL GetMessageA(LPMSG lpMsg, HWND, UINT, UINT)
{
	if (lpMsg) std::memset(lpMsg, 0, sizeof(MSG));
	return FALSE;
}
BOOL TranslateMessage(const MSG*) { return TRUE; }
LRESULT DispatchMessageA(const MSG*) { return 0; }
HACCEL LoadAcceleratorsA(HINSTANCE, LPCSTR) { return nullptr; }
int TranslateAcceleratorA(HWND, HACCEL, LPMSG) { return 0; }
BOOL DestroyAcceleratorTable(HACCEL) { return TRUE; }
int MessageBoxA(HWND, LPCSTR lpText, LPCSTR lpCaption, UINT)
{
	std::fprintf(stderr, "[MessageBox:%s] %s\n", lpCaption ? lpCaption : "WYD", lpText ? lpText : "");
	return IDOK;
}
void OutputDebugStringA(LPCSTR lpOutputString)
{
	if (lpOutputString)
		std::fprintf(stderr, "%s", lpOutputString);
}
DWORD GetLastError() { return g_last_error; }
void SetLastError(DWORD dwErrCode) { g_last_error = dwErrCode; }
HMODULE GetModuleHandleA(LPCSTR) { return nullptr; }
DWORD GetModuleFileNameA(HMODULE, LPSTR lpFilename, DWORD nSize)
{
	if (!lpFilename || nSize == 0) return 0;
	std::string p = tm_vfs::root_dir() + "/TMProject";
	std::snprintf(lpFilename, nSize, "%s", p.c_str());
	return static_cast<DWORD>(std::strlen(lpFilename));
}
DWORD GetCurrentDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)
{
	if (!lpBuffer || nBufferLength == 0) return 0;
	std::snprintf(lpBuffer, nBufferLength, "%s", tm_vfs::root_dir().c_str());
	return static_cast<DWORD>(std::strlen(lpBuffer));
}
BOOL SetCurrentDirectoryA(LPCSTR) { return TRUE; }
DWORD GetWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)
{
	if (lpBuffer && uSize > 0) lpBuffer[0] = '\0';
	return 0;
}
DWORD GetFileAttributesA(LPCSTR lpFileName)
{
	if (!lpFileName) return INVALID_FILE_ATTRIBUTES;
	std::string p = tm_vfs::resolve_read(lpFileName);
	std::error_code ec;
	if (!std::filesystem::exists(p, ec))
		return INVALID_FILE_ATTRIBUTES;
	return std::filesystem::is_directory(p, ec) ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL;
}
BOOL CreateDirectoryA(LPCSTR lpPathName, void*)
{
	if (!lpPathName) return FALSE;
	std::error_code ec;
	std::filesystem::create_directories(tm_vfs::resolve_write(lpPathName), ec);
	return !ec;
}
BOOL DeleteFileA(LPCSTR lpFileName)
{
	if (!lpFileName) return FALSE;
	std::error_code ec;
	return std::filesystem::remove(tm_vfs::resolve_read(lpFileName), ec) ? TRUE : FALSE;
}
LPCSTR GetCommandLineA() { return g_cmdline.c_str(); }
BOOL GetKeyboardLayoutNameA(LPSTR pwszKLID)
{
	if (pwszKLID) std::strcpy(pwszKLID, "00000409");
	return TRUE;
}
HKL GetKeyboardLayout(DWORD) { return nullptr; }
BOOL EnumDisplaySettingsA(LPCSTR, DWORD iModeNum, LPDEVMODE lpDevMode)
{
	static constexpr DWORD kModes[][2] = {{800, 600}, {1024, 768}, {1280, 720}, {1280, 960}, {1280, 1024}, {1440, 1080}, {1600, 900}, {1920, 1080}};
	if (!lpDevMode) return FALSE;
	if (iModeNum == ENUM_CURRENT_SETTINGS)
	{
		lpDevMode->dmPelsWidth = static_cast<DWORD>(g_win_w);
		lpDevMode->dmPelsHeight = static_cast<DWORD>(g_win_h);
		lpDevMode->dmBitsPerPel = 32;
		lpDevMode->dmDisplayFrequency = 60;
		return TRUE;
	}
	if (iModeNum >= sizeof(kModes) / sizeof(kModes[0]))
		return FALSE;
	lpDevMode->dmPelsWidth = kModes[iModeNum][0];
	lpDevMode->dmPelsHeight = kModes[iModeNum][1];
	lpDevMode->dmBitsPerPel = 32;
	lpDevMode->dmDisplayFrequency = 60;
	return TRUE;
}
LONG ChangeDisplaySettingsA(LPDEVMODE, DWORD) { return DISP_CHANGE_SUCCESSFUL; }
int GetSystemMetrics(int nIndex)
{
	if (nIndex == SM_CXSCREEN) return 1920;
	if (nIndex == SM_CYSCREEN) return 1080;
	return 0;
}
BOOL SystemParametersInfoA(UINT, UINT, PVOID, UINT) { return TRUE; }
LPTOP_LEVEL_EXCEPTION_FILTER SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER) { return nullptr; }
BOOL IsBadReadPtr(const void*, UINT_PTR) { return FALSE; }
HANDLE CreateFileA(LPCSTR lpFileName, DWORD, DWORD, void*, DWORD, DWORD, HANDLE)
{
	FILE* fp = tm_vfs::fopen_vfs(lpFileName, "ab");
	return fp ? static_cast<HANDLE>(fp) : INVALID_HANDLE_VALUE;
}
BOOL WriteFile(HANDLE hFile, LPCVOID lpBuffer, DWORD nNumberOfBytesToWrite, LPDWORD lpNumberOfBytesWritten, void*)
{
	if (hFile == INVALID_HANDLE_VALUE || !hFile) return FALSE;
	size_t n = std::fwrite(lpBuffer, 1, nNumberOfBytesToWrite, static_cast<FILE*>(hFile));
	if (lpNumberOfBytesWritten) *lpNumberOfBytesWritten = static_cast<DWORD>(n);
	return TRUE;
}
BOOL FlushFileBuffers(HANDLE hFile)
{
	if (hFile && hFile != INVALID_HANDLE_VALUE)
		std::fflush(static_cast<FILE*>(hFile));
	return TRUE;
}
BOOL CloseHandle(HANDLE hHandle)
{
	if (hHandle && hHandle != INVALID_HANDLE_VALUE)
		std::fclose(static_cast<FILE*>(hHandle));
	return TRUE;
}
void* GlobalAlloc(UINT, SIZE_T dwBytes) { return std::calloc(1, dwBytes ? dwBytes : 1); }
void* GlobalFree(void* hMem) { std::free(hMem); return nullptr; }
void* GlobalLock(HGLOBAL hMem) { return hMem; }
BOOL GlobalUnlock(HGLOBAL) { return TRUE; }
BOOL OpenClipboard(HWND) { return TRUE; }
BOOL CloseClipboard() { return TRUE; }
BOOL EmptyClipboard() { g_clipboard_buf.clear(); return TRUE; }
BOOL IsClipboardFormatAvailable(UINT format) { return format == CF_TEXT && SDL_HasClipboardText(); }
HANDLE GetClipboardData(UINT format)
{
	if (format != CF_TEXT) return nullptr;
	char* txt = SDL_GetClipboardText();
	if (!txt) return nullptr;
	g_clipboard_buf = txt;
	SDL_free(txt);
	return static_cast<HANDLE>(g_clipboard_buf.data());
}
HANDLE SetClipboardData(UINT format, HANDLE hMem)
{
	if (format == CF_TEXT && hMem)
		SDL_SetClipboardText(static_cast<const char*>(hMem));
	return hMem;
}
HCURSOR LoadCursorFromFileA(LPCSTR) { return reinterpret_cast<HCURSOR>(1); }
HCURSOR LoadCursorA(HINSTANCE, LPCSTR) { return reinterpret_cast<HCURSOR>(1); }
HBITMAP LoadBitmapA(HINSTANCE, LPCSTR) { return nullptr; }
BOOL SetRect(LPRECT lprc, int xLeft, int yTop, int xRight, int yBottom)
{
	if (!lprc) return FALSE;
	lprc->left = xLeft; lprc->top = yTop; lprc->right = xRight; lprc->bottom = yBottom;
	return TRUE;
}
BOOL PtInRect(const RECT* lprc, POINT pt)
{
	if (!lprc) return FALSE;
	return pt.x >= lprc->left && pt.x < lprc->right && pt.y >= lprc->top && pt.y < lprc->bottom;
}

// ---------------------------------------------------------------------------
// Portable main() entrypoint (Desktop Linux & Emscripten)
// ---------------------------------------------------------------------------
extern int APIENTRY wWinMain(HINSTANCE, HINSTANCE, LPWSTR, int);

#if defined(__EMSCRIPTEN__)
namespace
{
void on_browser_wgpu_ready(bool ok)
{
	if (!ok)
	{
		std::fprintf(stderr, "[tm_host] WebGPU initialization failed in browser\n");
		EM_ASM({
			if (typeof window.onDerustError === 'function')
				window.onDerustError('WebGPU nao disponivel neste navegador. Use Chrome/Edge/Firefox moderno com WebGPU habilitado.');
		});
		return;
	}
	EM_ASM({
		if (typeof window.onDerustBooting === 'function')
			window.onDerustBooting();
	});
	static char win_arg[] = "/w";
	wWinMain(nullptr, nullptr, reinterpret_cast<LPWSTR>(win_arg), SW_SHOWNORMAL);
}
} // namespace

extern "C" EMSCRIPTEN_KEEPALIVE void tm_web_start(const char* root_dir, const char* ws_url, int width, int height)
{
	if (width >= 640 && height >= 480)
	{
		g_win_w = width;
		g_win_h = height;
	}
	else
	{
		g_win_w = 800;
		g_win_h = 600;
	}
	if (ws_url && ws_url[0])
		tm_net::set_ws_url(ws_url);
	tm_vfs::init((root_dir && root_dir[0]) ? root_dir : "/wyd");
	std::fprintf(stderr, "[tm_host] tm_web_start root=%s ws=%s size=%dx%d\n",
	             tm_vfs::root_dir().c_str(), ws_url ? ws_url : "(auto)", g_win_w, g_win_h);
	tm_wgpu::async_init_browser(on_browser_wgpu_ready);
}

int main(int, char**)
{
	std::fprintf(stderr, "[tm_host] Derust WASM module loaded — waiting for tm_web_start()\n");
	return 0;
}
#else
int main(int argc, char** argv)
{
	std::string root_dir = ".";
	bool windowed = true;
	for (int i = 1; i < argc; ++i)
	{
		if (std::strcmp(argv[i], "--dir") == 0 && i + 1 < argc)
		{
			root_dir = argv[++i];
		}
		else if (std::strcmp(argv[i], "--connect") == 0 && i + 1 < argc)
		{
			std::string ep = argv[++i];
			auto colon = ep.rfind(':');
			if (colon != std::string::npos)
			{
				tm_net::set_connect_override(ep.substr(0, colon).c_str(), std::atoi(ep.substr(colon + 1).c_str()));
			}
		}
		else if (std::strcmp(argv[i], "--width") == 0 && i + 1 < argc)
		{
			g_win_w = std::max(640, std::atoi(argv[++i]));
		}
		else if (std::strcmp(argv[i], "--height") == 0 && i + 1 < argc)
		{
			g_win_h = std::max(480, std::atoi(argv[++i]));
		}
		else if (std::strcmp(argv[i], "--smoke-frames") == 0 && i + 1 < argc)
		{
			g_smoke_frames = std::atoi(argv[++i]);
		}
		else if (std::strcmp(argv[i], "--screenshot") == 0 && i + 1 < argc)
		{
#if defined(TM_BACKEND_WEBGPU)
			const char* spath = argv[++i];
			int sframe = (g_smoke_frames > 2) ? (g_smoke_frames - 2) : 10;
			tm_wgpu::request_screenshot(spath, sframe);
#else
			++i;
#endif
		}
		else if (std::strcmp(argv[i], "--headless") == 0)
		{
			g_headless_smoke = true;
		}
		else if (std::strcmp(argv[i], "--fullscreen") == 0)
		{
			windowed = false;
		}
		if (!g_cmdline.empty())
			g_cmdline.push_back(' ');
		g_cmdline += argv[i];
	}

	tm_vfs::init(root_dir.c_str());
	std::fprintf(stderr, "[tm_host] VFS root=%s size=%dx%d smoke_frames=%d\n",
	             tm_vfs::root_dir().c_str(), g_win_w, g_win_h, g_smoke_frames);

	char win_arg[] = "/w";
	char empty_arg[] = "";
	int rc = wWinMain(nullptr, nullptr, reinterpret_cast<LPWSTR>(windowed ? win_arg : empty_arg), SW_SHOWNORMAL);
	tm_audio::shutdown();
	tm_host::destroy_window();
	SDL_Quit();
	return rc;
}
#endif

#endif // !defined(_WIN32)
