// Minimal Win32 compat stubs for headless Linux CLI tools/tests
// (tmproject_characterization_tests and LoginClient) without linking SDL2 or WebGPU.

#include "platform/compat_inc/d3dx9.h"
#include "platform/compat_inc/win32_compat.h"
#include "platform/vfs.h"

#include <chrono>
#include <cstdio>
#include <cstring>
#include <ctime>
#include <filesystem>
#include <string>
#include <thread>

namespace
{
const auto g_start_time = std::chrono::steady_clock::now();
DWORD g_last_error = 0;
unsigned int g_msvcrt_rand_state = 1u;
} // namespace

// Deterministic MSVCRT-compatible rand()/srand() so golden characterization hashes
// (CaseCombat -> BASE_GetSkillDamage) remain bit-for-bit identical across host libcs.
extern "C" void srand(unsigned int seed)
{
	g_msvcrt_rand_state = seed;
}

extern "C" int rand()
{
	g_msvcrt_rand_state = g_msvcrt_rand_state * 214013u + 2531011u;
	return static_cast<int>((g_msvcrt_rand_state >> 16) & 0x7FFFu);
}

DWORD timeGetTime()
{
	auto now = std::chrono::steady_clock::now();
	auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(now - g_start_time).count();
	return static_cast<DWORD>(ms);
}

DWORD GetTickCount()
{
	return timeGetTime();
}

void Sleep(DWORD dwMilliseconds)
{
	std::this_thread::sleep_for(std::chrono::milliseconds(dwMilliseconds));
}

BOOL QueryPerformanceFrequency(LARGE_INTEGER* lpFrequency)
{
	if (!lpFrequency) return FALSE;
	lpFrequency->QuadPart = 1000000000LL;
	return TRUE;
}

BOOL QueryPerformanceCounter(LARGE_INTEGER* lpPerformanceCount)
{
	if (!lpPerformanceCount) return FALSE;
	auto ns = std::chrono::duration_cast<std::chrono::nanoseconds>(
		std::chrono::steady_clock::now().time_since_epoch()).count();
	lpPerformanceCount->QuadPart = ns;
	return TRUE;
}

void GetLocalTime(LPSYSTEMTIME lpSystemTime)
{
	if (!lpSystemTime) return;
	std::memset(lpSystemTime, 0, sizeof(SYSTEMTIME));
	std::time_t t = std::time(nullptr);
	std::tm lt{};
	localtime_r(&t, &lt);
	lpSystemTime->wYear = static_cast<WORD>(lt.tm_year + 1900);
	lpSystemTime->wMonth = static_cast<WORD>(lt.tm_mon + 1);
	lpSystemTime->wDayOfWeek = static_cast<WORD>(lt.tm_wday);
	lpSystemTime->wDay = static_cast<WORD>(lt.tm_mday);
	lpSystemTime->wHour = static_cast<WORD>(lt.tm_hour);
	lpSystemTime->wMinute = static_cast<WORD>(lt.tm_min);
	lpSystemTime->wSecond = static_cast<WORD>(lt.tm_sec);
}

void GetSystemTime(LPSYSTEMTIME lpSystemTime)
{
	if (!lpSystemTime) return;
	std::memset(lpSystemTime, 0, sizeof(SYSTEMTIME));
	std::time_t t = std::time(nullptr);
	std::tm gt{};
	gmtime_r(&t, &gt);
	lpSystemTime->wYear = static_cast<WORD>(gt.tm_year + 1900);
	lpSystemTime->wMonth = static_cast<WORD>(gt.tm_mon + 1);
	lpSystemTime->wDayOfWeek = static_cast<WORD>(gt.tm_wday);
	lpSystemTime->wDay = static_cast<WORD>(gt.tm_mday);
	lpSystemTime->wHour = static_cast<WORD>(gt.tm_hour);
	lpSystemTime->wMinute = static_cast<WORD>(gt.tm_min);
	lpSystemTime->wSecond = static_cast<WORD>(gt.tm_sec);
}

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

DWORD GetModuleFileNameA(HMODULE, LPSTR lpFilename, DWORD nSize)
{
	if (!lpFilename || nSize == 0) return 0;
	std::error_code ec;
	std::string p = (std::filesystem::current_path(ec) / "TMProject").string();
	std::snprintf(lpFilename, nSize, "%s", p.c_str());
	return static_cast<DWORD>(std::strlen(lpFilename));
}

DWORD GetCurrentDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)
{
	if (!lpBuffer || nBufferLength == 0) return 0;
	std::error_code ec;
	std::string cwd = std::filesystem::current_path(ec).string();
	std::snprintf(lpBuffer, nBufferLength, "%s", cwd.c_str());
	return static_cast<DWORD>(std::strlen(lpBuffer));
}

BOOL SetCurrentDirectoryA(LPCSTR lpPathName)
{
	if (!lpPathName) return FALSE;
	std::error_code ec;
	std::filesystem::current_path(lpPathName, ec);
	return !ec ? TRUE : FALSE;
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
	return !ec ? TRUE : FALSE;
}

BOOL DeleteFileA(LPCSTR lpFileName)
{
	if (!lpFileName) return FALSE;
	std::error_code ec;
	return std::filesystem::remove(tm_vfs::resolve_read(lpFileName), ec) ? TRUE : FALSE;
}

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

BOOL PostMessageA(HWND, UINT, WPARAM, LPARAM) { return TRUE; }
LRESULT SendMessageA(HWND, UINT, WPARAM, LPARAM) { return 0; }

D3DXVECTOR3* D3DXVec3TransformCoord(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM)
{
	if (!pOut || !pV || !pM) return pOut;
	float x = pV->x * pM->_11 + pV->y * pM->_21 + pV->z * pM->_31 + pM->_41;
	float y = pV->x * pM->_12 + pV->y * pM->_22 + pV->z * pM->_32 + pM->_42;
	float z = pV->x * pM->_13 + pV->y * pM->_23 + pV->z * pM->_33 + pM->_43;
	float w = pV->x * pM->_14 + pV->y * pM->_24 + pV->z * pM->_34 + pM->_44;
	if (w != 0.0f) { x /= w; y /= w; z /= w; }
	pOut->x = x; pOut->y = y; pOut->z = z;
	return pOut;
}
