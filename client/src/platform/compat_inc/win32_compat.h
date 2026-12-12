#pragma once

#if !defined(_WIN32)

#include "platform/vfs.h"

#include <cctype>
#include <cerrno>
#include <climits>
#include <cmath>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <strings.h>

// ---------------------------------------------------------------------------
// Calling conventions & SAL annotations (no-ops on POSIX / Emscripten)
// ---------------------------------------------------------------------------
#ifndef WINAPI
#define WINAPI
#endif
#ifndef CALLBACK
#define CALLBACK
#endif
#ifndef APIENTRY
#define APIENTRY
#endif
#ifndef STDMETHODCALLTYPE
#define STDMETHODCALLTYPE
#endif
#ifndef __stdcall
#define __stdcall
#endif
#ifndef __cdecl
#define __cdecl
#endif
#ifndef __fastcall
#define __fastcall
#endif
#ifndef FAR
#define FAR
#endif
#ifndef NEAR
#define NEAR
#endif
#ifndef IN
#define IN
#endif
#ifndef OUT
#define OUT
#endif
#ifndef _In_
#define _In_
#endif
#ifndef _In_opt_
#define _In_opt_
#endif
#ifndef _Out_
#define _Out_
#endif
#ifndef _Inout_
#define _Inout_
#endif
#ifndef CONST
#define CONST const
#endif

// MSVC built-in integer keywords (macros so `unsigned __int16` etc. work identically)
#ifndef __int8
#define __int8 char
#endif
#ifndef __int16
#define __int16 short
#endif
#ifndef __int32
#define __int32 int
#endif
#ifndef __int64
#define __int64 long long
#endif

// ---------------------------------------------------------------------------
// Fixed-width Win32 scalar & handle types (LP64-safe and ILP32/WASM-safe)
// ---------------------------------------------------------------------------
typedef uint8_t BYTE;
typedef uint16_t WORD;
typedef uint32_t DWORD;
typedef uint32_t UINT;
typedef int32_t INT;
typedef int32_t LONG;
typedef uint32_t ULONG;
typedef int64_t LONGLONG;
typedef uint64_t ULONGLONG;
typedef uint64_t DWORDLONG;
typedef int BOOL;
typedef float FLOAT;
typedef double DOUBLE;
typedef char CHAR;
typedef unsigned char UCHAR;
typedef short SHORT;
typedef unsigned short USHORT;
typedef wchar_t WCHAR;
typedef char TCHAR;
typedef void VOID;
typedef void* PVOID;
typedef void* LPVOID;
typedef const void* LPCVOID;
typedef char* LPSTR;
typedef char* PSTR;
typedef const char* LPCSTR;
typedef const char* PCSTR;
typedef wchar_t* LPWSTR;
typedef const wchar_t* LPCWSTR;
typedef TCHAR* LPTSTR;
typedef const TCHAR* LPCTSTR;
typedef BYTE* LPBYTE;
typedef WORD* LPWORD;
typedef DWORD* LPDWORD;
typedef LONG* LPLONG;
typedef ULONG* PULONG;
typedef BOOL* LPBOOL;
typedef int32_t HRESULT;
typedef uintptr_t WPARAM;
typedef intptr_t LPARAM;
typedef intptr_t LRESULT;
typedef uintptr_t UINT_PTR;
typedef intptr_t INT_PTR;
typedef uintptr_t ULONG_PTR;
typedef intptr_t LONG_PTR;
typedef uintptr_t DWORD_PTR;
typedef size_t SIZE_T;

typedef void* HANDLE;
typedef void* HWND;
typedef void* HINSTANCE;
typedef void* HMODULE;
typedef void* HDC;
typedef void* HBITMAP;
typedef void* HFONT;
typedef void* HCURSOR;
typedef void* HICON;
typedef void* HBRUSH;
typedef void* HPEN;
typedef void* HGDIOBJ;
typedef void* HMENU;
typedef void* HACCEL;
typedef void* HIMC;
typedef void* HKL;
typedef void* HGLOBAL;
typedef void* HINTERNET;
typedef void* HRSRC;
typedef void* HMMIO;
typedef intptr_t OAHWND;
typedef intptr_t SOCKET;
typedef DWORD COLORREF;

#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif
#ifndef MAX_PATH
#define MAX_PATH 260
#endif
#ifndef INVALID_HANDLE_VALUE
#define INVALID_HANDLE_VALUE ((HANDLE)(intptr_t)-1)
#endif
#ifndef INVALID_SOCKET
#define INVALID_SOCKET ((SOCKET)-1)
#endif
#ifndef SOCKET_ERROR
#define SOCKET_ERROR (-1)
#endif
#ifndef INVALID_FILE_ATTRIBUTES
#define INVALID_FILE_ATTRIBUTES ((DWORD)0xFFFFFFFFu)
#endif
#ifndef FILE_ATTRIBUTE_DIRECTORY
#define FILE_ATTRIBUTE_DIRECTORY 0x00000010u
#endif
#ifndef FILE_ATTRIBUTE_NORMAL
#define FILE_ATTRIBUTE_NORMAL 0x00000080u
#endif

// HRESULT helpers
#ifndef S_OK
#define S_OK ((HRESULT)0)
#endif
#ifndef S_FALSE
#define S_FALSE ((HRESULT)1)
#endif
#ifndef E_FAIL
#define E_FAIL ((HRESULT)0x80004005)
#endif
#ifndef E_OUTOFMEMORY
#define E_OUTOFMEMORY ((HRESULT)0x8007000E)
#endif
#ifndef E_INVALIDARG
#define E_INVALIDARG ((HRESULT)0x80070057)
#endif
#ifndef E_NOTIMPL
#define E_NOTIMPL ((HRESULT)0x80004001)
#endif
#ifndef E_NOINTERFACE
#define E_NOINTERFACE ((HRESULT)0x80004002)
#endif
#ifndef SUCCEEDED
#define SUCCEEDED(hr) (((HRESULT)(hr)) >= 0)
#endif
#ifndef FAILED
#define FAILED(hr) (((HRESULT)(hr)) < 0)
#endif

// Bit & color macros
#ifndef LOWORD
#define LOWORD(l) ((WORD)(((uintptr_t)(l)) & 0xFFFFu))
#endif
#ifndef HIWORD
#define HIWORD(l) ((WORD)((((uintptr_t)(l)) >> 16) & 0xFFFFu))
#endif
#ifndef LOBYTE
#define LOBYTE(w) ((BYTE)(((uintptr_t)(w)) & 0xFFu))
#endif
#ifndef HIBYTE
#define HIBYTE(w) ((BYTE)((((uintptr_t)(w)) >> 8) & 0xFFu))
#endif
#ifndef MAKEWORD
#define MAKEWORD(a, b) ((WORD)(((BYTE)((a) & 0xFFu)) | (((WORD)((BYTE)((b) & 0xFFu))) << 8)))
#endif
#ifndef MAKELONG
#define MAKELONG(a, b) ((LONG)(((WORD)((a) & 0xFFFFu)) | (((DWORD)((WORD)((b) & 0xFFFFu))) << 16)))
#endif
#ifndef MAKELPARAM
#define MAKELPARAM(l, h) ((LPARAM)(DWORD)MAKELONG(l, h))
#endif
#ifndef MAKEINTRESOURCE
#define MAKEINTRESOURCE(i) ((LPCSTR)(uintptr_t)((WORD)(i)))
#endif
#ifndef MAKEINTRESOURCEA
#define MAKEINTRESOURCEA(i) MAKEINTRESOURCE(i)
#endif
#ifndef RGB
#define RGB(r, g, b) ((COLORREF)(((BYTE)(r) | ((WORD)((BYTE)(g)) << 8)) | (((DWORD)(BYTE)(b)) << 16)))
#endif
#ifndef GetRValue
#define GetRValue(rgb) ((BYTE)(rgb))
#define GetGValue(rgb) ((BYTE)(((WORD)(rgb)) >> 8))
#define GetBValue(rgb) ((BYTE)((rgb) >> 16))
#endif
#ifndef ZeroMemory
#define ZeroMemory(dst, len) std::memset((dst), 0, (len))
#endif
#ifndef CopyMemory
#define CopyMemory(dst, src, len) std::memcpy((dst), (src), (len))
#endif
#ifndef MoveMemory
#define MoveMemory(dst, src, len) std::memmove((dst), (src), (len))
#endif
#ifndef UNREFERENCED_PARAMETER
#define UNREFERENCED_PARAMETER(P) ((void)(P))
#endif
#ifndef CP_ACP
#define CP_ACP 0
#endif
#ifndef CP_UTF8
#define CP_UTF8 65001
#endif
#ifndef _stscanf
#define _stscanf std::sscanf
#endif
#ifndef _sntprintf
#define _sntprintf std::snprintf
#endif
#ifndef _tcsncpy
#define _tcsncpy std::strncpy
#endif
#ifndef _tcscpy
#define _tcscpy std::strcpy
#endif
#ifndef _tcslen
#define _tcslen std::strlen
#endif
#ifndef _tcscat
#define _tcscat std::strcat
#endif
#ifndef _tcscmp
#define _tcscmp std::strcmp
#endif
#ifndef _tcsicmp
#define _tcsicmp _stricmp
#endif
#ifndef _tcschr
#define _tcschr std::strchr
#endif
#ifndef _tcsrchr
#define _tcsrchr std::strrchr
#endif
#ifndef lstrcpy
#define lstrcpy std::strcpy
#endif
#ifndef lstrcpyA
#define lstrcpyA std::strcpy
#endif
#ifndef lstrlen
#define lstrlen std::strlen
#endif
#ifndef lstrlenA
#define lstrlenA std::strlen
#endif
#ifndef lstrcmp
#define lstrcmp std::strcmp
#endif
#ifndef lstrcmpi
#define lstrcmpi _stricmp
#endif
#ifndef wsprintf
#define wsprintf std::sprintf
#endif
#ifndef wsprintfA
#define wsprintfA std::sprintf
#endif
#ifndef lstrcat
#define lstrcat std::strcat
#endif
#ifndef lstrcatA
#define lstrcatA std::strcat
#endif
#ifndef HRESULT_FROM_WIN32
#define HRESULT_FROM_WIN32(x) ((HRESULT)(x) <= 0 ? ((HRESULT)(x)) : ((HRESULT)(((x) & 0x0000FFFF) | (7 << 16) | 0x80000000)))
#endif
#ifndef VER_SET_CONDITION
#define VER_SET_CONDITION(ConditionMask, TypeMask, Condition) ((ConditionMask) = VerSetConditionMask((ConditionMask), (TypeMask), (Condition)))
#endif
inline HMENU GetMenu(HWND) { return nullptr; }
inline BOOL SetMenu(HWND, HMENU) { return TRUE; }
inline int MultiByteToWideChar(UINT, DWORD, LPCSTR src, int cbSrc, LPWSTR dst, int cchDst)
{
	if (!src) return 0;
	int n = (cbSrc < 0) ? static_cast<int>(std::strlen(src)) + 1 : cbSrc;
	if (!dst || cchDst == 0) return n;
	int out = (n < cchDst) ? n : cchDst;
	for (int i = 0; i < out; ++i) dst[i] = static_cast<WCHAR>(static_cast<unsigned char>(src[i]));
	return out;
}
inline int WideCharToMultiByte(UINT, DWORD, LPCWSTR src, int cchSrc, LPSTR dst, int cbDst, LPCSTR, LPBOOL)
{
	if (!src) return 0;
	int n = 0;
	if (cchSrc < 0) { while (src[n]) ++n; ++n; } else { n = cchSrc; }
	if (!dst || cbDst == 0) return n;
	int out = (n < cbDst) ? n : cbDst;
	for (int i = 0; i < out; ++i) dst[i] = static_cast<char>(src[i] & 0xFF);
	return out;
}
#ifndef _T
#define _T(x) x
#endif
#ifndef TEXT
#define TEXT(x) x
#endif

// ---------------------------------------------------------------------------
// GUID / COM IUnknown
// ---------------------------------------------------------------------------
struct GUID
{
	DWORD Data1;
	WORD Data2;
	WORD Data3;
	BYTE Data4[8];
};
typedef GUID IID;
typedef const GUID& REFGUID;
typedef const IID& REFIID;

inline bool operator==(const GUID& a, const GUID& b)
{
	return std::memcmp(&a, &b, sizeof(GUID)) == 0;
}
inline bool operator!=(const GUID& a, const GUID& b)
{
	return !(a == b);
}

static constexpr GUID GUID_NULL = {0, 0, 0, {0, 0, 0, 0, 0, 0, 0, 0}};

struct IUnknown
{
	virtual ~IUnknown() = default;
	virtual HRESULT QueryInterface(REFIID riid, void** ppvObject)
	{
		(void)riid;
		if (ppvObject)
			*ppvObject = nullptr;
		return E_NOINTERFACE;
	}
	virtual ULONG AddRef() { return 1; }
	virtual ULONG Release() { return 0; }
};

// ---------------------------------------------------------------------------
// Common Win32 structs
// ---------------------------------------------------------------------------
struct POINT
{
	LONG x;
	LONG y;
};
typedef POINT* LPPOINT;

struct SIZE
{
	LONG cx;
	LONG cy;
};
typedef SIZE* LPSIZE;

struct RECT
{
	LONG left;
	LONG top;
	LONG right;
	LONG bottom;
};
typedef RECT* LPRECT;
typedef const RECT* LPCRECT;

struct MSG
{
	HWND hwnd;
	UINT message;
	WPARAM wParam;
	LPARAM lParam;
	DWORD time;
	POINT pt;
};
typedef MSG* LPMSG;

typedef struct _SYSTEMTIME
{
	WORD wYear;
	WORD wMonth;
	WORD wDayOfWeek;
	WORD wDay;
	WORD wHour;
	WORD wMinute;
	WORD wSecond;
	WORD wMilliseconds;
} SYSTEMTIME, *LPSYSTEMTIME;

typedef union _LARGE_INTEGER
{
	struct
	{
		DWORD LowPart;
		LONG HighPart;
	};
	LONGLONG QuadPart;
} LARGE_INTEGER, *PLARGE_INTEGER;

#pragma pack(push, 2)
struct BITMAPFILEHEADER
{
	WORD bfType;
	DWORD bfSize;
	WORD bfReserved1;
	WORD bfReserved2;
	DWORD bfOffBits;
};
#pragma pack(pop)

struct IP_ADDR_STRING
{
	IP_ADDR_STRING* Next;
	char IpAddress[16];
	char IpMask[16];
	DWORD Context;
};

struct IP_ADAPTER_INFO
{
	IP_ADAPTER_INFO* Next;
	DWORD ComboIndex;
	char AdapterName[260];
	char Description[132];
	UINT AddressLength;
	BYTE Address[8];
	DWORD Index;
	UINT Type;
	UINT DhcpEnabled;
	IP_ADDR_STRING* CurrentIpAddress;
	IP_ADDR_STRING IpAddressList;
	IP_ADDR_STRING GatewayList;
	IP_ADDR_STRING DhcpServer;
	BOOL HaveWins;
	IP_ADDR_STRING PrimaryWinsServer;
	IP_ADDR_STRING SecondaryWinsServer;
	time_t LeaseObtained;
	time_t LeaseExpires;
};
typedef IP_ADAPTER_INFO* PIP_ADAPTER_INFO;

struct OSVERSIONINFOEXA
{
	DWORD dwOSVersionInfoSize;
	DWORD dwMajorVersion;
	DWORD dwMinorVersion;
	DWORD dwBuildNumber;
	DWORD dwPlatformId;
	char szCSDVersion[128];
	WORD wServicePackMajor;
	WORD wServicePackMinor;
	WORD wSuiteMask;
	BYTE wProductType;
	BYTE wReserved;
};
typedef OSVERSIONINFOEXA OSVERSIONINFOEX;
typedef OSVERSIONINFOEXA* LPOSVERSIONINFOEX;
#define VER_MAJORVERSION 0x0000002u
#define VER_MINORVERSION 0x0000001u
#define VER_GREATER_EQUAL 3
#define ERROR_SUCCESS 0u
#define ERROR_FILE_NOT_FOUND 2u
#define ERROR_BUFFER_OVERFLOW 111u
#define ERROR_NO_DATA 232u
#define HORZRES 8
#define VERTRES 10
#define BITSPIXEL 12
#define VREFRESH 116
#define sscanf_s std::sscanf

typedef DWORD(WINAPI* LPTHREAD_START_ROUTINE)(LPVOID lpThreadParameter);

struct RGBQUAD
{
	BYTE rgbBlue;
	BYTE rgbGreen;
	BYTE rgbRed;
	BYTE rgbReserved;
};

struct BITMAPINFOHEADER
{
	DWORD biSize;
	LONG biWidth;
	LONG biHeight;
	WORD biPlanes;
	WORD biBitCount;
	DWORD biCompression;
	DWORD biSizeImage;
	LONG biXPelsPerMeter;
	LONG biYPelsPerMeter;
	DWORD biClrUsed;
	DWORD biClrImportant;
};

struct BITMAPINFO
{
	BITMAPINFOHEADER bmiHeader;
	RGBQUAD bmiColors[1];
};

struct DEVMODE
{
	char dmDeviceName[32];
	WORD dmSpecVersion;
	WORD dmDriverVersion;
	WORD dmSize;
	WORD dmDriverExtra;
	DWORD dmFields;
	DWORD dmBitsPerPel;
	DWORD dmPelsWidth;
	DWORD dmPelsHeight;
	DWORD dmDisplayFlags;
	DWORD dmDisplayFrequency;
};
typedef DEVMODE* PDEVMODE;
typedef DEVMODE* LPDEVMODE;
typedef DEVMODE DEVMODEA;

struct DRAWITEMSTRUCT
{
	UINT CtlType;
	UINT CtlID;
	UINT itemID;
	UINT itemAction;
	UINT itemState;
	HWND hwndItem;
	HDC hDC;
	RECT rcItem;
	ULONG_PTR itemData;
};
typedef DRAWITEMSTRUCT* LPDRAWITEMSTRUCT;

struct CANDIDATELIST
{
	DWORD dwSize;
	DWORD dwStyle;
	DWORD dwCount;
	DWORD dwSelection;
	DWORD dwPageStart;
	DWORD dwPageSize;
	DWORD dwOffset[1];
};
typedef CANDIDATELIST* LPCANDIDATELIST;

struct WAVEFORMATEX
{
	WORD wFormatTag;
	WORD nChannels;
	DWORD nSamplesPerSec;
	DWORD nAvgBytesPerSec;
	WORD nBlockAlign;
	WORD wBitsPerSample;
	WORD cbSize;
};
typedef WAVEFORMATEX* LPWAVEFORMATEX;
typedef WAVEFORMATEX* PWAVEFORMATEX;

struct MMCKINFO
{
	DWORD ckid;
	DWORD cksize;
	DWORD fccType;
	DWORD dwDataOffset;
	DWORD dwFlags;
};

struct MMIOINFO
{
	DWORD dwFlags;
	DWORD fccIOProc;
	void* pIOProc;
	UINT wErrorRet;
	void* htask;
	LONG cchBuffer;
	char* pchBuffer;
	char* pchNext;
	char* pchEndRead;
	char* pchEndWrite;
	LONG lBufOffset;
	LONG lDiskOffset;
	DWORD adwInfo[3];
	DWORD dwReserved1;
	DWORD dwReserved2;
	HMMIO hmmio;
};

struct EXCEPTION_RECORD
{
	DWORD ExceptionCode;
	DWORD ExceptionFlags;
	EXCEPTION_RECORD* ExceptionRecord;
	PVOID ExceptionAddress;
};

struct CONTEXT
{
	DWORD Eip;
	DWORD Esp;
	DWORD Ebp;
	DWORD Eax;
};

struct EXCEPTION_POINTERS
{
	EXCEPTION_RECORD* ExceptionRecord;
	CONTEXT* ContextRecord;
};

typedef LONG(WINAPI* LPTOP_LEVEL_EXCEPTION_FILTER)(EXCEPTION_POINTERS*);
typedef BOOL(CALLBACK* WNDENUMPROC)(HWND, LPARAM);
typedef LRESULT(CALLBACK* WNDPROC)(HWND, UINT, WPARAM, LPARAM);

#define EXCEPTION_EXECUTE_HANDLER 1
#define BI_RGB 0
#define DIB_RGB_COLORS 0
#define TRANSPARENT 1
#define OPAQUE 2
#define FW_NORMAL 400
#define FW_BOLD 700
#define DEFAULT_CHARSET 1
#define ANSI_CHARSET 0
#define HANGUL_CHARSET 129
#define OUT_DEFAULT_PRECIS 0
#define CLIP_DEFAULT_PRECIS 0
#define DEFAULT_QUALITY 0
#define ANTIALIASED_QUALITY 4
#define NONANTIALIASED_QUALITY 3
#define DEFAULT_PITCH 0
#define FF_DONTCARE 0
#define SRCCOPY 0x00CC0020u
#define CF_TEXT 1
#define GMEM_MOVEABLE 0x0002
#define GMEM_ZEROINIT 0x0040
#define MB_OK 0x00000000u
#define MB_OKCANCEL 0x00000001u
#define MB_YESNO 0x00000004u
#define MB_ICONERROR 0x00000010u
#define MB_ICONWARNING 0x00000030u
#define MB_SYSTEMMODAL 0x00001000u
#define IDOK 1
#define IDCANCEL 2
#define IDYES 6
#define IDNO 7
#define SW_HIDE 0
#define SW_SHOWNORMAL 1
#define SW_SHOWMINIMIZED 2
#define SW_SHOWMAXIMIZED 3
#define SW_SHOW 5
#define SW_RESTORE 9
#define PM_NOREMOVE 0x0000
#define PM_REMOVE 0x0001
#define WS_OVERLAPPED 0x00000000u
#define WS_POPUP 0x80000000u
#define WS_VISIBLE 0x10000000u
#define WS_CAPTION 0x00C00000u
#define WS_SYSMENU 0x00080000u
#define WS_MINIMIZEBOX 0x00020000u
#define WS_MAXIMIZEBOX 0x00010000u
#define WS_THICKFRAME 0x00040000u
#define WS_OVERLAPPEDWINDOW (WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
#define FILE_APPEND_DATA 0x0004u
#define FILE_SHARE_READ 0x0001u
#define FILE_SHARE_WRITE 0x0002u
#define OPEN_ALWAYS 4u
#define GENERIC_READ 0x80000000u
#define GENERIC_WRITE 0x40000000u
#define OPEN_EXISTING 3u
#define CREATE_ALWAYS 2u
#define SPI_SETSCREENSAVERRUNNING 97
#define CDS_FULLSCREEN 0x00000004u
#define DISP_CHANGE_SUCCESSFUL 0
#define ENUM_CURRENT_SETTINGS ((DWORD)-1)
#define DM_BITSPERPEL 0x00040000u
#define DM_PELSWIDTH 0x00080000u
#define DM_PELSHEIGHT 0x00100000u
#define DM_DISPLAYFREQUENCY 0x00400000u
#define GWL_STYLE (-16)
#define GWL_EXSTYLE (-20)
#define HWND_TOP ((HWND)0)
#define HWND_NOTOPMOST ((HWND)(intptr_t)-2)
#define HWND_TOPMOST ((HWND)(intptr_t)-1)
#define SWP_NOMOVE 0x0002u
#define SWP_NOSIZE 0x0001u
#define SWP_NOZORDER 0x0004u
#define SWP_NOACTIVATE 0x0010u
#define SWP_FRAMECHANGED 0x0020u
#define SWP_SHOWWINDOW 0x0040u
#define MK_LBUTTON 0x0001u
#define MK_RBUTTON 0x0002u
#define MK_SHIFT 0x0004u
#define MK_CONTROL 0x0008u
#define MK_MBUTTON 0x0010u
#define WHEEL_DELTA 120
#define FD_READ 0x01
#define FD_WRITE 0x02
#define FD_ACCEPT 0x08
#define FD_CONNECT 0x10
#define FD_CLOSE 0x20

// ---------------------------------------------------------------------------
// Win32 Window Messages (WM_*)
// ---------------------------------------------------------------------------
#define WM_NULL 0x0000
#define WM_CREATE 0x0001
#define WM_DESTROY 0x0002
#define WM_MOVE 0x0003
#define WM_SIZE 0x0005
#define WM_ACTIVATE 0x0006
#define WM_SETFOCUS 0x0007
#define WM_KILLFOCUS 0x0008
#define WM_PAINT 0x000F
#define WM_CLOSE 0x0010
#define WM_QUIT 0x0012
#define WM_ERASEBKGND 0x0014
#define WM_ACTIVATEAPP 0x001C
#define WM_SETCURSOR 0x0020
#define WM_GETMINMAXINFO 0x0024
#define WM_DRAWITEM 0x002B
#define WM_INPUTLANGCHANGE 0x0051
#define WM_KEYDOWN 0x0100
#define WM_KEYUP 0x0101
#define WM_CHAR 0x0102
#define WM_DEADCHAR 0x0103
#define WM_SYSKEYDOWN 0x0104
#define WM_SYSKEYUP 0x0105
#define WM_SYSCHAR 0x0106
#define WM_IME_STARTCOMPOSITION 0x010D
#define WM_IME_ENDCOMPOSITION 0x010E
#define WM_IME_COMPOSITION 0x010F
#define WM_COMMAND 0x0111
#define WM_SYSCOMMAND 0x0112
#define WM_TIMER 0x0113
#define WM_MOUSEMOVE 0x0200
#define WM_LBUTTONDOWN 0x0201
#define WM_LBUTTONUP 0x0202
#define WM_LBUTTONDBLCLK 0x0203
#define WM_RBUTTONDOWN 0x0204
#define WM_RBUTTONUP 0x0205
#define WM_RBUTTONDBLCLK 0x0206
#define WM_MBUTTONDOWN 0x0207
#define WM_MBUTTONUP 0x0208
#define WM_MBUTTONDBLCLK 0x0209
#define WM_MOUSEWHEEL 0x020A
#define WM_IME_SETCONTEXT 0x0281
#define WM_IME_NOTIFY 0x0282
#define WM_CUT 0x0300
#define WM_COPY 0x0301
#define WM_PASTE 0x0302
#define WM_USER 0x0400

// ---------------------------------------------------------------------------
// Win32 Virtual Keys (VK_*)
// ---------------------------------------------------------------------------
#define VK_LBUTTON 0x01
#define VK_RBUTTON 0x02
#define VK_CANCEL 0x03
#define VK_MBUTTON 0x04
#define VK_BACK 0x08
#define VK_TAB 0x09
#define VK_CLEAR 0x0C
#define VK_RETURN 0x0D
#define VK_SHIFT 0x10
#define VK_CONTROL 0x11
#define VK_MENU 0x12
#define VK_PAUSE 0x13
#define VK_CAPITAL 0x14
#define VK_KANA 0x15
#define VK_HANGUL 0x15
#define VK_HANJA 0x19
#define VK_ESCAPE 0x1B
#define VK_SPACE 0x20
#define VK_PRIOR 0x21
#define VK_NEXT 0x22
#define VK_END 0x23
#define VK_HOME 0x24
#define VK_LEFT 0x25
#define VK_UP 0x26
#define VK_RIGHT 0x27
#define VK_DOWN 0x28
#define VK_SELECT 0x29
#define VK_PRINT 0x2A
#define VK_EXECUTE 0x2B
#define VK_SNAPSHOT 0x2C
#define VK_INSERT 0x2D
#define VK_DELETE 0x2E
#define VK_HELP 0x2F
#define VK_LWIN 0x5B
#define VK_RWIN 0x5C
#define VK_APPS 0x5D
#define VK_NUMPAD0 0x60
#define VK_NUMPAD1 0x61
#define VK_NUMPAD2 0x62
#define VK_NUMPAD3 0x63
#define VK_NUMPAD4 0x64
#define VK_NUMPAD5 0x65
#define VK_NUMPAD6 0x66
#define VK_NUMPAD7 0x67
#define VK_NUMPAD8 0x68
#define VK_NUMPAD9 0x69
#define VK_MULTIPLY 0x6A
#define VK_ADD 0x6B
#define VK_SEPARATOR 0x6C
#define VK_SUBTRACT 0x6D
#define VK_DECIMAL 0x6E
#define VK_DIVIDE 0x6F
#define VK_F1 0x70
#define VK_F2 0x71
#define VK_F3 0x72
#define VK_F4 0x73
#define VK_F5 0x74
#define VK_F6 0x75
#define VK_F7 0x76
#define VK_F8 0x77
#define VK_F9 0x78
#define VK_F10 0x79
#define VK_F11 0x7A
#define VK_F12 0x7B
#define VK_NUMLOCK 0x90
#define VK_SCROLL 0x91
#define VK_LSHIFT 0xA0
#define VK_RSHIFT 0xA1
#define VK_LCONTROL 0xA2
#define VK_RCONTROL 0xA3
#define VK_LMENU 0xA4
#define VK_RMENU 0xA5
#define VK_OEM_1 0xBA
#define VK_OEM_PLUS 0xBB
#define VK_OEM_COMMA 0xBC
#define VK_OEM_MINUS 0xBD
#define VK_OEM_PERIOD 0xBE
#define VK_OEM_2 0xBF
#define VK_OEM_3 0xC0
#define VK_OEM_4 0xDB
#define VK_OEM_5 0xDC
#define VK_OEM_6 0xDD
#define VK_OEM_7 0xDE

// ---------------------------------------------------------------------------
// MSVC CRT flags & VFS-backed file I/O shims
// ---------------------------------------------------------------------------
#ifndef _O_RDONLY
#define _O_RDONLY 0x0000
#endif
#ifndef _O_WRONLY
#define _O_WRONLY 0x0001
#endif
#ifndef _O_RDWR
#define _O_RDWR 0x0002
#endif
#ifndef _O_APPEND
#define _O_APPEND 0x0008
#endif
#ifndef _O_CREAT
#define _O_CREAT 0x0100
#endif
#ifndef _O_TRUNC
#define _O_TRUNC 0x0200
#endif
#ifndef _O_BINARY
#define _O_BINARY 0x8000
#endif
#ifndef _O_TEXT
#define _O_TEXT 0x4000
#endif
#ifndef _S_IREAD
#define _S_IREAD 0400
#endif
#ifndef _S_IWRITE
#define _S_IWRITE 0200
#endif

inline int fopen_s(FILE** fp, const char* path, const char* mode)
{
	return tm_vfs::fopen_s_vfs(fp, path, mode);
}
inline int _open(const char* path, int oflag, int pmode = 0644)
{
	return tm_vfs::open_vfs(path, oflag, pmode);
}
inline int32_t _filelength(int fd)
{
	return tm_vfs::filelength_vfs(fd);
}
inline int _read(int fd, void* dst, unsigned int count)
{
	return tm_vfs::read_vfs(fd, dst, count);
}
inline int _write(int fd, const void* src, unsigned int count)
{
	return tm_vfs::write_vfs(fd, src, count);
}
inline int _close(int fd)
{
	return tm_vfs::close_vfs(fd);
}
inline int _commit(int fd)
{
	return tm_vfs::commit_vfs(fd);
}

// ---------------------------------------------------------------------------
// MSVC string / memory helpers
// ---------------------------------------------------------------------------
inline int _stricmp(const char* a, const char* b)
{
	return strcasecmp(a ? a : "", b ? b : "");
}
inline int stricmp(const char* a, const char* b)
{
	return _stricmp(a, b);
}
inline int _strnicmp(const char* a, const char* b, size_t n)
{
	return strncasecmp(a ? a : "", b ? b : "", n);
}
inline int strnicmp(const char* a, const char* b, size_t n)
{
	return _strnicmp(a, b, n);
}
inline char* _strupr(char* s)
{
	if (!s)
		return nullptr;
	for (char* p = s; *p; ++p)
		*p = static_cast<char>(std::toupper(static_cast<unsigned char>(*p)));
	return s;
}
inline char* strupr(char* s) { return _strupr(s); }
inline char* _strlwr(char* s)
{
	if (!s)
		return nullptr;
	for (char* p = s; *p; ++p)
		*p = static_cast<char>(std::tolower(static_cast<unsigned char>(*p)));
	return s;
}
inline char* strlwr(char* s) { return _strlwr(s); }

inline char* _itoa(int value, char* dst, int radix)
{
	if (!dst)
		return nullptr;
	if (radix == 16)
		std::snprintf(dst, 32, "%x", value);
	else
		std::snprintf(dst, 32, "%d", value);
	return dst;
}
inline char* itoa(int value, char* dst, int radix) { return _itoa(value, dst, radix); }

inline int sprintf_s(char* buf, size_t buf_size, const char* fmt, ...)
{
	if (!buf || buf_size == 0)
		return -1;
	va_list ap;
	va_start(ap, fmt);
	int r = std::vsnprintf(buf, buf_size, fmt, ap);
	va_end(ap);
	return r;
}

template <size_t N>
inline int sprintf_s(char (&buf)[N], const char* fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	int r = std::vsnprintf(buf, N, fmt, ap);
	va_end(ap);
	return r;
}

inline int _snprintf(char* buf, size_t buf_size, const char* fmt, ...)
{
	if (!buf || buf_size == 0)
		return -1;
	va_list ap;
	va_start(ap, fmt);
	int r = std::vsnprintf(buf, buf_size, fmt, ap);
	va_end(ap);
	return r;
}

inline int vsprintf_s(char* buf, size_t buf_size, const char* fmt, va_list ap)
{
	if (!buf || buf_size == 0)
		return -1;
	return std::vsnprintf(buf, buf_size, fmt, ap);
}

template <size_t N>
inline int vsprintf_s(char (&buf)[N], const char* fmt, va_list ap)
{
	return std::vsnprintf(buf, N, fmt, ap);
}

inline int strcpy_s(char* dst, size_t dst_size, const char* src)
{
	if (!dst || dst_size == 0)
		return EINVAL;
	if (!src)
	{
		dst[0] = '\0';
		return EINVAL;
	}
	std::snprintf(dst, dst_size, "%s", src);
	return 0;
}

template <size_t N>
inline int strcpy_s(char (&dst)[N], const char* src)
{
	return strcpy_s(dst, N, src);
}

inline int strncpy_s(char* dst, size_t dst_size, const char* src, size_t count)
{
	if (!dst || dst_size == 0)
		return EINVAL;
	if (!src)
	{
		dst[0] = '\0';
		return EINVAL;
	}
	size_t n = std::strlen(src);
	if (count < n)
		n = count;
	if (n >= dst_size)
		n = dst_size - 1;
	std::memcpy(dst, src, n);
	dst[n] = '\0';
	return 0;
}

template <size_t N>
inline int strncpy_s(char (&dst)[N], const char* src, size_t count)
{
	return strncpy_s(dst, N, src, count);
}

inline int strcat_s(char* dst, size_t dst_size, const char* src)
{
	if (!dst || !src || dst_size == 0)
		return EINVAL;
	size_t cur = std::strlen(dst);
	if (cur >= dst_size)
		return EINVAL;
	std::snprintf(dst + cur, dst_size - cur, "%s", src);
	return 0;
}

template <size_t N>
inline int strcat_s(char (&dst)[N], const char* src)
{
	return strcat_s(dst, N, src);
}

inline void* _aligned_malloc(size_t size, size_t alignment)
{
	if (alignment < sizeof(void*))
		alignment = sizeof(void*);
	void* p = nullptr;
	if (posix_memalign(&p, alignment, size == 0 ? alignment : size) != 0)
		return nullptr;
	return p;
}
inline void _aligned_free(void* ptr)
{
	std::free(ptr);
}

// ---------------------------------------------------------------------------
// Platform functions implemented in platform/sdl_host.cpp (or harmless stubs)
// ---------------------------------------------------------------------------
DWORD timeGetTime();
DWORD GetTickCount();
void Sleep(DWORD dwMilliseconds);
BOOL QueryPerformanceFrequency(LARGE_INTEGER* lpFrequency);
BOOL QueryPerformanceCounter(LARGE_INTEGER* lpPerformanceCount);
void GetLocalTime(LPSYSTEMTIME lpSystemTime);
void GetSystemTime(LPSYSTEMTIME lpSystemTime);

SHORT GetKeyState(int nVirtKey);
SHORT GetAsyncKeyState(int vKey);
BOOL GetCursorPos(LPPOINT lpPoint);
BOOL SetCursorPos(int x, int y);
BOOL ScreenToClient(HWND hWnd, LPPOINT lpPoint);
BOOL ClientToScreen(HWND hWnd, LPPOINT lpPoint);
HCURSOR SetCursor(HCURSOR hCursor);
int ShowCursor(BOOL bShow);
BOOL GetClientRect(HWND hWnd, LPRECT lpRect);
BOOL GetWindowRect(HWND hWnd, LPRECT lpRect);
BOOL AdjustWindowRect(LPRECT lpRect, DWORD dwStyle, BOOL bMenu);
BOOL SetWindowPos(HWND hWnd, HWND hWndInsertAfter, int X, int Y, int cx, int cy, UINT uFlags);
BOOL MoveWindow(HWND hWnd, int X, int Y, int nWidth, int nHeight, BOOL bRepaint);
BOOL ShowWindow(HWND hWnd, int nCmdShow);
BOOL UpdateWindow(HWND hWnd);
BOOL DestroyWindow(HWND hWnd);
BOOL SetWindowTextA(HWND hWnd, LPCSTR lpString);
#define SetWindowText SetWindowTextA
int GetWindowTextA(HWND hWnd, LPSTR lpString, int nMaxCount);
#define GetWindowText GetWindowTextA
int GetClassNameA(HWND hWnd, LPSTR lpClassName, int nMaxCount);
BOOL EnumWindows(WNDENUMPROC lpEnumFunc, LPARAM lParam);
HWND GetFocus();
HWND SetFocus(HWND hWnd);
HWND GetActiveWindow();
HWND GetForegroundWindow();
BOOL SetForegroundWindow(HWND hWnd);
BOOL IsIconic(HWND hWnd);
BOOL IsZoomed(HWND hWnd);
LONG GetWindowLongA(HWND hWnd, int nIndex);
LONG SetWindowLongA(HWND hWnd, int nIndex, LONG dwNewLong);
#define GetWindowLong GetWindowLongA
#define SetWindowLong SetWindowLongA
BOOL PostMessageA(HWND hWnd, UINT Msg, WPARAM wParam, LPARAM lParam);
LRESULT SendMessageA(HWND hWnd, UINT Msg, WPARAM wParam, LPARAM lParam);
#define PostMessage PostMessageA
#define SendMessage SendMessageA
LRESULT DefWindowProcA(HWND hWnd, UINT Msg, WPARAM wParam, LPARAM lParam);
#define DefWindowProc DefWindowProcA
void PostQuitMessage(int nExitCode);
BOOL PeekMessageA(LPMSG lpMsg, HWND hWnd, UINT wMsgFilterMin, UINT wMsgFilterMax, UINT wRemoveMsg);
BOOL GetMessageA(LPMSG lpMsg, HWND hWnd, UINT wMsgFilterMin, UINT wMsgFilterMax);
BOOL TranslateMessage(const MSG* lpMsg);
LRESULT DispatchMessageA(const MSG* lpMsg);
#define PeekMessage PeekMessageA
#define GetMessage GetMessageA
#define DispatchMessage DispatchMessageA
HACCEL LoadAcceleratorsA(HINSTANCE hInstance, LPCSTR lpTableName);
#define LoadAccelerators LoadAcceleratorsA
int TranslateAcceleratorA(HWND hWnd, HACCEL hAccTable, LPMSG lpMsg);
#define TranslateAccelerator TranslateAcceleratorA
BOOL DestroyAcceleratorTable(HACCEL hAccel);
int MessageBoxA(HWND hWnd, LPCSTR lpText, LPCSTR lpCaption, UINT uType);
#define MessageBox MessageBoxA
void OutputDebugStringA(LPCSTR lpOutputString);
#define OutputDebugString OutputDebugStringA
DWORD GetLastError();
void SetLastError(DWORD dwErrCode);
HMODULE GetModuleHandleA(LPCSTR lpModuleName);
#define GetModuleHandle GetModuleHandleA
DWORD GetModuleFileNameA(HMODULE hModule, LPSTR lpFilename, DWORD nSize);
#define GetModuleFileName GetModuleFileNameA
DWORD GetCurrentDirectoryA(DWORD nBufferLength, LPSTR lpBuffer);
#define GetCurrentDirectory GetCurrentDirectoryA
BOOL SetCurrentDirectoryA(LPCSTR lpPathName);
#define SetCurrentDirectory SetCurrentDirectoryA
DWORD GetWindowsDirectoryA(LPSTR lpBuffer, UINT uSize);
DWORD GetFileAttributesA(LPCSTR lpFileName);
BOOL CreateDirectoryA(LPCSTR lpPathName, void* lpSecurityAttributes);
#define CreateDirectory CreateDirectoryA
BOOL DeleteFileA(LPCSTR lpFileName);
#define DeleteFile DeleteFileA
LPCSTR GetCommandLineA();
#define GetCommandLine GetCommandLineA
BOOL GetKeyboardLayoutNameA(LPSTR pwszKLID);
#define GetKeyboardLayoutName GetKeyboardLayoutNameA
HKL GetKeyboardLayout(DWORD idThread);
BOOL EnumDisplaySettingsA(LPCSTR lpszDeviceName, DWORD iModeNum, LPDEVMODE lpDevMode);
#define EnumDisplaySettings EnumDisplaySettingsA
LONG ChangeDisplaySettingsA(LPDEVMODE lpDevMode, DWORD dwFlags);
#define ChangeDisplaySettings ChangeDisplaySettingsA
int GetSystemMetrics(int nIndex);
#define SM_CXSCREEN 0
#define SM_CYSCREEN 1
BOOL SystemParametersInfoA(UINT uiAction, UINT uiParam, PVOID pvParam, UINT fWinIni);
#define SystemParametersInfo SystemParametersInfoA
LPTOP_LEVEL_EXCEPTION_FILTER SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER lpTopLevelExceptionFilter);
BOOL IsBadReadPtr(const void* lp, UINT_PTR ucb);
HANDLE CreateFileA(LPCSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode, void* lpSecurityAttributes, DWORD dwCreationDisposition, DWORD dwFlagsAndAttributes, HANDLE hTemplateFile);
BOOL WriteFile(HANDLE hFile, LPCVOID lpBuffer, DWORD nNumberOfBytesToWrite, LPDWORD lpNumberOfBytesWritten, void* lpOverlapped);
BOOL FlushFileBuffers(HANDLE hFile);
BOOL CloseHandle(HANDLE hHandle);
void* GlobalAlloc(UINT uFlags, SIZE_T dwBytes);
void* GlobalFree(void* hMem);
void* GlobalLock(HGLOBAL hMem);
BOOL GlobalUnlock(HGLOBAL hMem);
BOOL OpenClipboard(HWND hWndNewOwner);
BOOL CloseClipboard();
BOOL EmptyClipboard();
HANDLE GetClipboardData(UINT uFormat);
HANDLE SetClipboardData(UINT uFormat, HANDLE hMem);
BOOL IsClipboardFormatAvailable(UINT format);
HCURSOR LoadCursorFromFileA(LPCSTR lpFileName);
#define LoadCursorFromFile LoadCursorFromFileA
HCURSOR LoadCursorA(HINSTANCE hInstance, LPCSTR lpCursorName);
#define LoadCursor LoadCursorA
HBITMAP LoadBitmapA(HINSTANCE hInstance, LPCSTR lpBitmapName);
#define LoadBitmap LoadBitmapA
BOOL DeleteObject(HGDIOBJ ho);
HDC CreateCompatibleDC(HDC hdc);
BOOL DeleteDC(HDC hdc);
HGDIOBJ SelectObject(HDC hdc, HGDIOBJ h);
BOOL StretchBlt(HDC hdcDest, int xDest, int yDest, int wDest, int hDest, HDC hdcSrc, int xSrc, int ySrc, int wSrc, int hSrc, DWORD rop);
int FillRect(HDC hDC, const RECT* lprc, HBRUSH hbr);
BOOL TextOutA(HDC hdc, int x, int y, LPCSTR lpString, int c);
#define TextOut TextOutA
BOOL GetTextExtentPoint32A(HDC hdc, LPCSTR lpString, int c, LPSIZE psizl);
#define GetTextExtentPoint32 GetTextExtentPoint32A
HFONT CreateFontA(int cHeight, int cWidth, int cEscapement, int cOrientation, int cWeight, DWORD bItalic, DWORD bUnderline, DWORD bStrikeOut, DWORD iCharSet, DWORD iOutPrecision, DWORD iClipPrecision, DWORD iQuality, DWORD iPitchAndFamily, LPCSTR pszFaceName);
#define CreateFont CreateFontA
HBITMAP CreateDIBSection(HDC hdc, const BITMAPINFO* pbmi, UINT usage, void** ppvBits, HANDLE hSection, DWORD offset);
int SetBkMode(HDC hdc, int mode);
COLORREF SetTextColor(HDC hdc, COLORREF color);
COLORREF SetBkColor(HDC hdc, COLORREF color);
BOOL SetMapMode(HDC hdc, int mode);
#define MM_TEXT 1
BOOL SetTextAlign(HDC hdc, UINT align);
#define TA_TOP 0
#define TA_LEFT 0
BOOL SetRect(LPRECT lprc, int xLeft, int yTop, int xRight, int yBottom);
BOOL PtInRect(const RECT* lprc, POINT pt);
inline BOOL IntersectRect(LPRECT lprcDst, const RECT* lprcSrc1, const RECT* lprcSrc2)
{
	if (!lprcDst || !lprcSrc1 || !lprcSrc2) return FALSE;
	LONG l = (lprcSrc1->left > lprcSrc2->left) ? lprcSrc1->left : lprcSrc2->left;
	LONG t = (lprcSrc1->top > lprcSrc2->top) ? lprcSrc1->top : lprcSrc2->top;
	LONG r = (lprcSrc1->right < lprcSrc2->right) ? lprcSrc1->right : lprcSrc2->right;
	LONG b = (lprcSrc1->bottom < lprcSrc2->bottom) ? lprcSrc1->bottom : lprcSrc2->bottom;
	if (l >= r || t >= b) { lprcDst->left = lprcDst->top = lprcDst->right = lprcDst->bottom = 0; return FALSE; }
	lprcDst->left = l; lprcDst->top = t; lprcDst->right = r; lprcDst->bottom = b;
	return TRUE;
}
inline BOOL IsDBCSLeadByte(BYTE) { return FALSE; }
inline LPSTR CharPrevA(LPCSTR lpszStart, LPCSTR lpszCurrent)
{
	return const_cast<LPSTR>((lpszCurrent && lpszStart && lpszCurrent > lpszStart) ? (lpszCurrent - 1) : lpszStart);
}
#define CharPrev CharPrevA
inline HDC GetDC(HWND) { return nullptr; }
inline int ReleaseDC(HWND, HDC) { return 1; }
inline HDC CreateDCA(LPCSTR, LPCSTR, LPCSTR, const void*) { return nullptr; }
inline int GetDeviceCaps(HDC, int index)
{
	if (index == HORZRES) return 1920;
	if (index == VERTRES) return 1080;
	if (index == BITSPIXEL) return 32;
	if (index == VREFRESH) return 60;
	return 0;
}
inline BOOL SetDeviceGammaRamp(HDC, LPVOID) { return TRUE; }
inline BOOL GetDeviceGammaRamp(HDC, LPVOID) { return FALSE; }
inline ULONG GetAdaptersInfo(PIP_ADAPTER_INFO, PULONG) { return ERROR_NO_DATA; }
inline ULONGLONG VerSetConditionMask(ULONGLONG mask, DWORD, BYTE) { return mask; }
inline BOOL VerifyVersionInfoA(LPOSVERSIONINFOEX, DWORD, DWORDLONG) { return TRUE; }
#define VerifyVersionInfo VerifyVersionInfoA
inline HANDLE CreateThread(void*, SIZE_T, LPTHREAD_START_ROUTINE, LPVOID, DWORD, LPDWORD) { return nullptr; }

// IME stubs (handled via SDL_TEXTINPUT on non-Windows)
inline HIMC ImmCreateContext() { return nullptr; }
inline HIMC ImmAssociateContext(HWND, HIMC) { return nullptr; }
inline BOOL ImmReleaseContext(HWND, HIMC) { return TRUE; }
inline BOOL ImmDestroyContext(HIMC) { return TRUE; }
inline HIMC ImmGetContext(HWND) { return nullptr; }
inline HWND ImmGetDefaultIMEWnd(HWND) { return nullptr; }
inline BOOL ImmGetConversionStatus(HIMC, LPDWORD c, LPDWORD s) { if (c) *c = 0; if (s) *s = 0; return FALSE; }
inline BOOL ImmSetConversionStatus(HIMC, DWORD, DWORD) { return FALSE; }
inline BOOL ImmSetOpenStatus(HIMC, BOOL) { return FALSE; }
inline BOOL ImmGetOpenStatus(HIMC) { return FALSE; }
inline UINT ImmGetDescriptionA(HKL, LPSTR dst, UINT len) { if (dst && len) dst[0] = '\0'; return 0; }
#define ImmGetDescription ImmGetDescriptionA

// WinInet stubs (unused in offline/modern client)
inline HINTERNET InternetOpenA(LPCSTR, DWORD, LPCSTR, LPCSTR, DWORD) { return nullptr; }
inline HINTERNET InternetOpenUrlA(HINTERNET, LPCSTR, LPCSTR, DWORD, DWORD, DWORD_PTR) { return nullptr; }
inline BOOL InternetReadFile(HINTERNET, LPVOID, DWORD, LPDWORD out) { if (out) *out = 0; return FALSE; }
inline BOOL InternetCloseHandle(HINTERNET) { return TRUE; }
#define InternetOpen InternetOpenA
#define InternetOpenUrl InternetOpenUrlA

// DirectInput minimal types for EventTranslator.h
#define DIRECTINPUT_VERSION 0x0800
struct DIMOUSESTATE2
{
	LONG lX;
	LONG lY;
	LONG lZ;
	BYTE rgbButtons[8];
};
struct DIDATAFORMAT { int dummy; };
static const DIDATAFORMAT c_dfDIMouse2 = {0};
static constexpr GUID IID_IDirectInput8A = {1, 0, 0, {0}};
static constexpr GUID GUID_SysMouse = {2, 0, 0, {0}};

struct IDirectInputDevice8 : public IUnknown
{
	virtual HRESULT SetDataFormat(const DIDATAFORMAT*) { return S_OK; }
	virtual HRESULT SetCooperativeLevel(HWND, DWORD) { return S_OK; }
	virtual HRESULT Acquire() { return S_OK; }
	virtual HRESULT Unacquire() { return S_OK; }
	virtual HRESULT GetDeviceState(DWORD, LPVOID) { return E_FAIL; }
};
struct IDirectInput8 : public IUnknown
{
	virtual HRESULT CreateDevice(REFGUID, IDirectInputDevice8** out, IUnknown*)
	{
		if (out)
			*out = nullptr;
		return E_FAIL;
	}
};
inline HRESULT DirectInput8Create(HINSTANCE, DWORD, REFIID, LPVOID* out, IUnknown*)
{
	if (out)
		*out = nullptr;
	return E_FAIL;
}

// DirectSound / DirectShow minimal types for dsutil.h & DirShow.h
#define DSBPLAY_LOOPING 0x00000001u
#define DSBSTATUS_PLAYING 0x00000001u
#define DSBSTATUS_BUFFERLOST 0x00000002u
#define DSBSTATUS_LOOPING 0x00000004u
#define DSSCL_PRIORITY 0x00000002u
#define DSBCAPS_CTRLVOLUME 0x00000080u
#define DSBCAPS_CTRLFREQUENCY 0x00000020u
#define DSBCAPS_CTRLPAN 0x00000040u
#define DSBCAPS_CTRL3D 0x00000010u
#define DSBCAPS_PRIMARYBUFFER 0x00000001u
#define DSBCAPS_STATIC 0x00000002u
#define DSBCAPS_LOCSOFTWARE 0x00000008u
#define DSBCAPS_GLOBALFOCUS 0x00008000u
#define DSBLOCK_ENTIREBUFFER 0x00000002u
#define DS3DMODE_NORMAL 0
#define DS3D_IMMEDIATE 0
#define DS_OK S_OK
#define DSERR_BUFFERLOST ((HRESULT)0x88780096)
#define WAVE_FORMAT_PCM 1

struct D3DVECTOR
{
	float x;
	float y;
	float z;
};

struct DS3DLISTENER
{
	DWORD dwSize;
	D3DVECTOR vPosition;
	D3DVECTOR vVelocity;
	D3DVECTOR vOrientFront;
	D3DVECTOR vOrientTop;
	float flDistanceFactor;
	float flRolloffFactor;
	float flDopplerFactor;
};
struct DS3DBUFFER
{
	DWORD dwSize;
	D3DVECTOR vPosition;
	D3DVECTOR vVelocity;
	DWORD dwInsideConeAngle;
	DWORD dwOutsideConeAngle;
	D3DVECTOR vConeOrientation;
	LONG lConeOutsideVolume;
	float flMinDistance;
	float flMaxDistance;
	DWORD dwMode;
};
typedef DS3DBUFFER* LPDS3DBUFFER;

struct IDirectSound3DListener : public IUnknown {};
typedef IDirectSound3DListener* LPDIRECTSOUND3DLISTENER;
struct IDirectSound3DBuffer : public IUnknown {};
typedef IDirectSound3DBuffer* LPDIRECTSOUND3DBUFFER;
struct IDirectSoundBuffer : public IUnknown
{
	virtual HRESULT GetStatus(LPDWORD pdwStatus) { if (pdwStatus) *pdwStatus = 0; return S_OK; }
	virtual HRESULT SetVolume(LONG) { return S_OK; }
	virtual HRESULT SetCurrentPosition(DWORD) { return S_OK; }
	virtual HRESULT Play(DWORD, DWORD, DWORD) { return S_OK; }
	virtual HRESULT Stop() { return S_OK; }
};
typedef IDirectSoundBuffer* LPDIRECTSOUNDBUFFER;
struct IDirectSound8 : public IUnknown {};
typedef IDirectSound8* LPDIRECTSOUND8;

enum FILTER_STATE
{
	State_Stopped = 0,
	State_Paused = 1,
	State_Running = 2
};
struct IBaseFilter : public IUnknown {};
struct IGraphBuilder : public IUnknown {};
struct IMediaControl : public IUnknown {};
struct IMediaSeeking : public IUnknown {};
struct IBasicAudio : public IUnknown {};
struct IMediaEventEx : public IUnknown {};
struct IVideoWindow : public IUnknown
{
	virtual HRESULT NotifyOwnerMessage(OAHWND, LONG, WPARAM, LPARAM) { return S_OK; }
};
struct IBasicVideo : public IUnknown {};

#endif // !defined(_WIN32)
