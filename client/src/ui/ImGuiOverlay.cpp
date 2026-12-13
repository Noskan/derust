#include "core/pch.h"
#include "ui/ImGuiOverlay.h"

#if !defined(TM_BACKEND_WEBGPU)
namespace ImGuiOverlay
{
	void Initialize(HWND, IDirect3DDevice9*) {}
	void Shutdown() {}
	void OnInvalidateDevice() {}
	void OnRestoreDevice() {}
	void RenderFrame(unsigned int) {}
	LRESULT WndProc(HWND, UINT, WPARAM, LPARAM) { return 0; }
	bool IsInitialized() { return false; }
	bool WantCaptureMouse() { return false; }
	bool WantTextInput() { return false; }
}
#endif
