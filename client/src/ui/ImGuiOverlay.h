#pragma once

#include <Windows.h>

struct IDirect3DDevice9;

/// Camada de integracao do Dear ImGui (Win32 + DirectX 9) sobre o RenderDevice do cliente.
namespace ImGuiOverlay
{
	void Initialize(HWND hWnd, IDirect3DDevice9* pDevice);
	void Shutdown();

	void OnInvalidateDevice();
	void OnRestoreDevice();

	void RenderFrame(unsigned int dwServerTime);

	LRESULT WndProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);

	bool IsInitialized();
	bool WantCaptureMouse();
	bool WantTextInput();
}
